// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-resource-globals.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilitySet,
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot,
        is_ir_type_op,
    },
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_use_uninitialized_values::{
        GeneratedResourceLocalUseEffect as Effect,
        check_for_using_uninitialized_generated_resource_local,
    },
    ir_util::{
        does_inst_only_depend_on_operand_types,
        does_user_result_transfer_storage_access_from_use as transfers,
        find_call_argument_parameter_type, get_block, get_global_var_value_type,
        has_generic_assembly_implementation, is_child_inst_of, is_debug_info_inst,
        is_resource_global_candidate_for_per_invocation_replacement,
        is_shader_or_cuda_kernel_entry_point,
    },
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use std::collections::{HashMap, HashSet, VecDeque};
type ResultIr<T> = Result<T, IrError>;
type Checked<T = ()> = Result<T, IrDiagnosticError>;
type Set = HashSet<InstId>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Access(u8);
impl Access {
    const NONE: Self = Self(0);
    const READ: Self = Self(1);
    const WRITE: Self = Self(2);
    const BOTH: Self = Self(3);
    fn reads(self) -> bool {
        self.0 & Self::READ.0 != 0
    }
    fn writes(self) -> bool {
        self.0 & Self::WRITE.0 != 0
    }
    fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
    fn merge(&mut self, other: Self) -> bool {
        let old = *self;
        self.0 |= other.0;
        old != *self
    }
    fn through_cast(self, op: IrOp) -> Self {
        if op == IrOp::OutImplicitCast {
            self.intersect(Self::WRITE)
        } else {
            self
        }
    }
    fn through_parameter(self, op: IrOp) -> Self {
        if op == IrOp::OutParamType {
            self.intersect(Self::WRITE)
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relation {
    Whole,
    Subobject,
    Unknown,
    Unsupported,
}
#[derive(Clone, Copy)]
struct Path {
    whole: bool,
    subobject: bool,
    access: Access,
}
struct Function {
    id: InstId,
    first: Option<InstId>,
    dom: Option<DominatorTree>,
    entry: bool,
    exposed: bool,
}
#[derive(Default)]
struct Info {
    access: Access,
    assigns: bool,
    reads_input: bool,
    writes_part: bool,
    direct: bool,
    local: Option<InstId>,
    param: Option<InstId>,
    effects: Vec<Effect>,
}
impl Info {
    fn needs_input(&self) -> bool {
        self.reads_input || (self.access.writes() && !self.assigns)
    }
    fn address(&self) -> ResultIr<InstId> {
        self.local.ok_or(IrError::InvalidInstruction)
    }
}
struct Terminal {
    edge: UseId,
    function: usize,
    access: Access,
    assigns: bool,
}
struct Global {
    id: InstId,
    ty: InstId,
    info: Vec<Info>,
    roots: Vec<(UseId, Option<usize>)>,
    terminals: Vec<Terminal>,
    arguments: Vec<(UseId, Access)>,
    unsupported: Vec<UseId>,
}
#[derive(Clone, Copy)]
struct Call {
    site: InstId,
    caller: usize,
    callee: usize,
}

struct Pass<'a> {
    caps: &'a CapabilitySet,
    functions: Vec<Function>,
    indices: HashMap<InstId, usize>,
    globals: Vec<Global>,
    calls: Vec<Call>,
}

fn first(edge: UseId) -> bool {
    edge.slot == UseSlot::Operand(0)
}
fn runtime(m: &IrModule, id: InstId) -> ResultIr<bool> {
    let node = m.require(id)?;
    let op = node.op();
    Ok(!node.is_decoration()
        && op != IrOp::Annotation
        && !op.is_in(IrOp::FirstAttr, IrOp::LastAttr)
        && !is_ir_type_op(op)
        && !is_debug_info_inst(m, id)?
        && !does_inst_only_depend_on_operand_types(m, id)?)
}
fn in_body(m: &IrModule, id: InstId) -> ResultIr<bool> {
    let mut current = m.require(id)?.parent();
    while let Some(parent) = current {
        let node = m.require(parent)?;
        match node.op() {
            IrOp::Block => return Ok(m.parent_func(parent)?.is_some()),
            IrOp::Func => return Ok(false),
            _ => current = node.parent(),
        }
    }
    Ok(false)
}
fn attached(m: &IrModule, global: InstId, id: InstId) -> ResultIr<bool> {
    let mut current = Some(id);
    while let Some(inst) = current {
        let node = m.require(inst)?;
        if node.parent() == Some(global) {
            return Ok(node.is_decoration() || node.op() == IrOp::Annotation);
        }
        current = node.parent();
    }
    Ok(false)
}
fn external_metadata_use(m: &IrModule, global: InstId) -> ResultIr<Option<InstId>> {
    let mut work: Vec<_> = m.decorations_and_children(global)?.collect();
    for &id in &work {
        let node = m.require(id)?;
        if !(node.is_decoration() || node.op() == IrOp::Annotation) {
            return Err(IrError::InvalidInstruction);
        }
    }
    while let Some(id) = work.pop() {
        for edge in m.uses(id)? {
            if !is_child_inst_of(m, edge.user, global)? {
                return Ok(Some(edge.user));
            }
        }
        work.extend(m.decorations_and_children(id)?);
    }
    Ok(None)
}
fn unrewritable(m: &IrModule, func: InstId, entry: bool) -> ResultIr<bool> {
    for edge in m.uses(func)? {
        let op = m.require(edge.user)?.op();
        if op == IrOp::Call && first(edge) {
            if m.parent_func(edge.user)?.is_none() {
                return Ok(true);
            }
            continue;
        }
        if entry && first(edge) && matches!(op, IrOp::DispatchKernel | IrOp::CudaKernelLaunch) {
            continue;
        }
        if matches!(
            op,
            IrOp::PatchConstantFuncDecoration
                | IrOp::DispatchFuncDecoration
                | IrOp::CudaKernelForwardDerivativeDecoration
                | IrOp::CudaKernelBackwardDerivativeDecoration
        ) || runtime(m, edge.user)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn exposed(m: &IrModule, id: InstId, global: bool) -> ResultIr<bool> {
    for decor in m.decorations(id)? {
        let op = m.require(decor)?.op();
        if matches!(
            op,
            IrOp::KeepAliveDecoration
                | IrOp::PublicDecoration
                | IrOp::HLSLExportDecoration
                | IrOp::DllExportDecoration
                | IrOp::ExternCDecoration
                | IrOp::ExternCppDecoration
                | IrOp::CudaDeviceExportDecoration
                | IrOp::DownstreamModuleExportDecoration
                | IrOp::DownstreamModuleImportDecoration
        ) || global
            && matches!(
                op,
                IrOp::ImportDecoration | IrOp::UserExternDecoration | IrOp::DllImportDecoration
            )
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn ptr(op: IrOp) -> bool {
    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
}
fn pointee(m: &IrModule, address: InstId) -> ResultIr<InstId> {
    let ty = m
        .unwrap_attributed_type(m.data_type(address)?)?
        .ok_or(IrError::InvalidPayload)?;
    if !ptr(m.require(ty)?.op()) {
        return Err(IrError::InvalidPayload);
    }
    let value = m
        .unwrap_attributed_type(m.require(ty)?.operand(0))?
        .ok_or(IrError::InvalidPayload)?;
    if !is_ir_type_op(m.require(value)?.op()) {
        return Err(IrError::InvalidPayload);
    }
    Ok(value)
}
fn relation(m: &IrModule, edge: UseId) -> ResultIr<Relation> {
    let node = m.require(edge.user)?;
    Ok(match node.op() {
        IrOp::FieldAddress
        | IrOp::GetElementPtr
        | IrOp::RWStructuredBufferGetElementPtr
        | IrOp::NodeOutputRecordGetElementPtr => Relation::Subobject,
        IrOp::GetOffsetPtr => {
            if m.int_literal_value(node.operand(1))? == Some(0) {
                Relation::Whole
            } else {
                Relation::Unsupported
            }
        }
        IrOp::GetAddress
        | IrOp::AssumeAddress
        | IrOp::OutImplicitCast
        | IrOp::InOutImplicitCast => Relation::Whole,
        IrOp::BitCast | IrOp::Reinterpret | IrOp::PtrCast => {
            let src = pointee(m, node.required_operand(0)?)?;
            let dst = pointee(m, edge.user)?;
            if m.is_type_equal(Some(src), Some(dst))? {
                Relation::Whole
            } else {
                Relation::Unknown
            }
        }
        _ => return Err(IrError::InvalidInstruction),
    })
}
fn direct_parameter(m: &IrModule, edge: UseId) -> ResultIr<Option<InstId>> {
    let UseSlot::Operand(slot) = edge.slot else {
        return Ok(None);
    };
    let Some(index) = slot.checked_sub(1) else {
        return Ok(None);
    };
    let Some(callee) = m
        .match_id_through_attributed_type(m.require(edge.user)?.operand(0), |op| {
            op == IrOp::Func
        })?
    else {
        return Ok(None);
    };
    Ok(m.entry_params(callee)?.nth(index as usize))
}
fn directional(op: IrOp) -> bool {
    op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
        || matches!(
            op,
            IrOp::OutParamType | IrOp::BorrowInOutParamType | IrOp::RefParamType
        )
}

#[derive(Default)]
struct AddressAnalysis {
    access: Access,
    unsupported: bool,
}

fn atomic(op: IrOp) -> bool {
    op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
}
fn store(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::Store | IrOp::SwizzledStore | IrOp::MatrixSwizzleStore | IrOp::AtomicStore
    )
}
fn access_at_address(op: IrOp) -> Option<Access> {
    if matches!(op, IrOp::Load | IrOp::AtomicLoad) {
        Some(Access::READ)
    } else if store(op) {
        Some(Access::WRITE)
    } else if atomic(op) {
        Some(Access::BOTH)
    } else {
        None
    }
}

// Follow parameter forwarding as well as pointer projections. An out
// parameter may send writes back without carrying reads in the other direction.
fn analyze_address(
    m: &IrModule,
    caps: &CapabilitySet,
    root: InstId,
    access: Access,
) -> ResultIr<AddressAnalysis> {
    let mut result = AddressAnalysis::default();
    let mut work = VecDeque::from([(root, access)]);
    let mut visited = HashSet::new();
    while let Some((address, access)) = work.pop_front() {
        if !visited.insert((address, access)) {
            continue;
        }
        if m.require(address)?.op() == IrOp::Param {
            let func = m.parent_func(address)?.ok_or(IrError::InvalidInstruction)?;
            if has_generic_assembly_implementation(m, func)?
                || m.find_best_target_intrinsic_decoration(func, caps)?
                    .is_some()
            {
                result.unsupported = true;
                return Ok(result);
            }
        }
        for edge in m.uses(address)? {
            let id = edge.user;
            if !runtime(m, id)? {
                continue;
            }
            let op = m.require(id)?.op();
            if transfers(m, edge)? {
                if relation(m, edge)? == Relation::Unsupported {
                    result.unsupported = true;
                    return Ok(result);
                }
                let next = access.through_cast(op);
                if next != Access::NONE {
                    work.push_back((id, next));
                }
                continue;
            }
            if let Some(effect) = access_at_address(op) {
                if effect != Access::READ && !first(edge) {
                    result.unsupported = true;
                    return Ok(result);
                }
                result.access.merge(effect.intersect(access));
                continue;
            }
            if op == IrOp::Call
                && let Some(p) = direct_parameter(m, edge)?
                && let Some(ty) = m.unwrap_attributed_type(m.data_type(p)?)?
                && directional(m.require(ty)?.op())
            {
                let next = access.through_parameter(m.require(ty)?.op());
                if next != Access::NONE {
                    work.push_back((p, next));
                }
                continue;
            }
            result.unsupported = true;
            return Ok(result);
        }
    }
    Ok(result)
}

struct UseAnalysis {
    access: Access,
    unsupported: bool,
    out: bool,
}
fn analyze_call(m: &IrModule, caps: &CapabilitySet, edge: UseId) -> ResultIr<UseAnalysis> {
    let formal = find_call_argument_parameter_type(m, edge.user, edge)?;
    let Some(ty) = formal else {
        return Ok(UseAnalysis {
            access: Access::BOTH,
            unsupported: true,
            out: false,
        });
    };
    let op = m
        .match_through_attributed_type(Some(ty), ptr)?
        .map(|node| node.op());
    let out = op == Some(IrOp::OutParamType);
    let mut access = match op {
        Some(IrOp::OutParamType) => Access::WRITE,
        Some(op) if !op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType) => {
            Access::BOTH
        }
        _ => Access::READ,
    };
    let unsupported = if let Some(p) = direct_parameter(m, edge)? {
        let transfer = if out { Access::WRITE } else { Access::BOTH };
        let body = analyze_address(m, caps, p, transfer)?;
        access.merge(body.access);
        body.unsupported
    } else {
        true
    };
    Ok(UseAnalysis {
        access,
        unsupported,
        out,
    })
}

fn analyze_terminal(m: &IrModule, caps: &CapabilitySet, edge: UseId) -> ResultIr<UseAnalysis> {
    let op = m.require(edge.user)?.op();
    if op == IrOp::Call {
        return analyze_call(m, caps, edge);
    }
    if let Some(access) = access_at_address(op) {
        let unsupported = access != Access::READ && !first(edge);
        return Ok(UseAnalysis {
            access: if unsupported { Access::BOTH } else { access },
            unsupported,
            out: false,
        });
    }
    let both = m
        .match_through_attributed_type(m.data_type(edge.user)?, ptr)?
        .is_some()
        || matches!(
            op,
            IrOp::Return | IrOp::UnconditionalBranch | IrOp::Loop | IrOp::IfElse | IrOp::Switch
        );
    Ok(UseAnalysis {
        access: if both { Access::BOTH } else { Access::READ },
        unsupported: true,
        out: false,
    })
}

impl Global {
    fn new(m: &IrModule, id: InstId, count: usize) -> ResultIr<Self> {
        Ok(Self {
            id,
            ty: get_global_var_value_type(m, id)?,
            info: (0..count).map(|_| Info::default()).collect(),
            roots: Vec::new(),
            terminals: Vec::new(),
            arguments: Vec::new(),
            unsupported: Vec::new(),
        })
    }
    fn collect(
        &mut self,
        m: &IrModule,
        indices: &HashMap<InstId, usize>,
        caps: &CapabilitySet,
    ) -> ResultIr<()> {
        for edge in m.uses(self.id)? {
            let function = m
                .parent_func(edge.user)?
                .and_then(|f| indices.get(&f).copied());
            if let Some(i) = function {
                self.info[i].direct = true;
            }
            self.roots.push((edge, function));
        }
        let mut visited = Set::from([self.id]);
        let root = Path {
            whole: true,
            subobject: false,
            access: Access::BOTH,
        };
        let mut work: Vec<_> = self
            .roots
            .iter()
            .rev()
            .map(|&(edge, _)| (edge, root))
            .collect();
        while let Some((edge, path)) = work.pop() {
            let id = edge.user;
            if !runtime(m, id)? {
                continue;
            }
            let node = m.require(id)?;
            if transfers(m, edge)? {
                let rel = relation(m, edge)?;
                if rel == Relation::Unsupported {
                    self.unsupported.push(edge);
                    continue;
                }
                let access = path.access.through_cast(node.op());
                if access == Access::NONE || !visited.insert(id) {
                    continue;
                }
                let next = Path {
                    access,
                    whole: path.whole && rel == Relation::Whole,
                    subobject: path.subobject || rel == Relation::Subobject,
                };
                let start = work.len();
                work.extend(m.uses(id)?.map(|use_id| (use_id, next)));
                work[start..].reverse();
                continue;
            }
            let index = m
                .parent_func(id)?
                .and_then(|f| indices.get(&f).copied())
                .ok_or(IrError::InvalidInstruction)?;
            let analysis = analyze_terminal(m, caps, edge)?;
            let access = analysis.access.intersect(path.access);
            if access == Access::NONE {
                continue;
            }
            if node.op() == IrOp::Call {
                self.arguments.push((edge, analysis.access));
            }
            if analysis.unsupported {
                self.unsupported.push(edge);
            }
            let info = &mut self.info[index];
            info.access.merge(access);
            info.writes_part |= path.subobject && access.writes();
            let assigns = path.whole
                && (analysis.out
                    || (node.op() == IrOp::Store && node.operand(0) == m.used_value(edge)?));
            self.terminals.push(Terminal {
                edge,
                function: index,
                access,
                assigns,
            });
        }
        Ok(())
    }

    fn propagate(&mut self, calls: &[Call]) {
        loop {
            let mut changed = false;
            for edge in calls {
                let access = self.info[edge.callee].access;
                let part = self.info[edge.callee].writes_part;
                let caller = &mut self.info[edge.caller];
                changed |= caller.access.merge(access);
                if part && !caller.writes_part {
                    caller.writes_part = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    fn guarantees(&self, i: usize, calls: &[Call]) -> Set {
        let mut set: Set = self
            .terminals
            .iter()
            .filter(|t| t.function == i && t.assigns)
            .map(|t| t.edge.user)
            .collect();
        set.extend(
            calls
                .iter()
                .filter(|e| e.caller == i && self.info[e.callee].assigns)
                .map(|e| e.site),
        );
        set
    }

    // Start with all writers and remove each function for which a return
    // is reachable without a whole-value store or a qualifying call.
    fn determine_inputs(
        &mut self,
        m: &IrModule,
        functions: &mut [Function],
        calls: &[Call],
    ) -> ResultIr<()> {
        for info in &mut self.info {
            info.assigns = info.access.writes();
        }
        loop {
            let mut changed = false;
            for (i, function) in functions.iter_mut().enumerate() {
                if !self.info[i].assigns {
                    continue;
                }
                let stops = self.guarantees(i, calls);
                for block in m.children(function.id)? {
                    if function.dominators(m)?.is_unreachable(block) {
                        continue;
                    }
                    if let Some(ret) = m.block_terminator(block)?
                        && m.require(ret)?.op() == IrOp::Return
                        && function.reaches_before_assignment(m, ret, &stops)?
                    {
                        self.info[i].assigns = false;
                        changed = true;
                        break;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let mut cache: Vec<Option<Set>> = (0..functions.len()).map(|_| None).collect();
        for t in &self.terminals {
            if !t.access.reads() {
                continue;
            }
            let i = t.function;
            let stops = cache[i].get_or_insert_with(|| self.guarantees(i, calls));
            if functions[i].can_observe_entry(m, t.edge.user, stops)? {
                self.info[i].reads_input = true;
            }
        }
        loop {
            let mut changed = false;
            for edge in calls {
                let i = edge.caller;
                if !self.info[edge.callee].reads_input || self.info[i].reads_input {
                    continue;
                }
                let stops = cache[i].get_or_insert_with(|| self.guarantees(i, calls));
                if functions[i].can_observe_entry(m, edge.site, stops)? {
                    self.info[i].reads_input = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(())
    }

    fn record_effects(&mut self, functions: &[Function]) {
        for t in &self.terminals {
            if functions[t.function].entry {
                self.info[t.function].effects.push(Effect {
                    pointer_use: t.edge,
                    reads_value: t.access.reads(),
                    may_write_value: t.access.writes(),
                    stops_uninitialized_state_propagation: t.assigns,
                });
            }
        }
    }
}

impl Function {
    fn dominators(&mut self, m: &IrModule) -> ResultIr<&DominatorTree> {
        if self.dom.is_none() {
            self.dom = compute_dominator_tree(m, self.id)?;
        }
        self.dom.as_ref().ok_or(IrError::InvalidControlFlow)
    }
    fn reaches_before_assignment(
        &self,
        m: &IrModule,
        target: InstId,
        stops: &Set,
    ) -> ResultIr<bool> {
        let mut work: Vec<_> = m.children(self.id)?.next().into_iter().collect();
        let mut seen = Set::new();
        'blocks: while let Some(block) = work.pop() {
            if !seen.insert(block) {
                continue;
            }
            for id in m.children(block)? {
                if id == target {
                    return Ok(true);
                }
                if stops.contains(&id) {
                    continue 'blocks;
                }
            }
            work.extend(m.block_successors(block)?.flatten());
        }
        Ok(false)
    }
    fn can_observe_entry(&mut self, m: &IrModule, site: InstId, stops: &Set) -> ResultIr<bool> {
        let block = get_block(m, Some(site))?.ok_or(IrError::InvalidControlFlow)?;
        if self.dominators(m)?.is_unreachable(block) {
            return Ok(false);
        }
        Ok(stops.is_empty() || self.reaches_before_assignment(m, site, stops)?)
    }
}

fn diagnose(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    diag: &[u8],
    location: InstId,
    variable: Option<InstId>,
    function: Option<InstId>,
) -> Checked {
    let var = variable.map(|id| m.diagnostic_subject(id)).transpose()?;
    let func = function.map(|id| m.diagnostic_subject(id)).transpose()?;
    let mut fields = Vec::with_capacity(3);
    if let Some(subject) = &var {
        fields.push(("variable", Value::IrInst(subject)));
    }
    if let Some(subject) = &func {
        fields.push(("function", Value::IrInst(subject)));
    }
    fields.push(("location", Value::Location(m.require(location)?.source_loc)));
    emit_generated(sink, diag, &fields)?;
    Ok(())
}

impl<'a> Pass<'a> {
    fn collect(m: &IrModule, caps: &'a CapabilitySet) -> ResultIr<Self> {
        let mut functions = Vec::new();
        let mut indices = HashMap::new();
        let mut globals = Vec::new();
        let mut calls = Vec::new();
        let mut work: Vec<_> = m.children(m.root())?.collect();
        work.reverse();
        while let Some(id) = work.pop() {
            if m.require(id)?.op() != IrOp::Func {
                let start = work.len();
                work.extend(m.children(id)?);
                work[start..].reverse();
                continue;
            }
            let entry = is_shader_or_cuda_kernel_entry_point(m, id)?;
            let nested = m.require(id)?.parent() != Some(m.root());
            if entry && nested {
                return Err(IrError::InvalidInstruction);
            }
            let exposed =
                !entry && (nested || exposed(m, id, false)? || unrewritable(m, id, false)?);
            let first = match m.children(id)?.next() {
                Some(block) => m.first_ordinary_inst(block)?,
                None => None,
            };
            indices.insert(id, functions.len());
            functions.push(Function {
                id,
                entry,
                exposed,
                first,
                dom: None,
            });
        }
        for id in m.children(m.root())? {
            if m.require(id)?.op() == IrOp::GlobalVar
                && is_resource_global_candidate_for_per_invocation_replacement(m, id)?
            {
                globals.push(Global::new(m, id, functions.len())?);
            }
        }
        for (caller, f) in functions.iter().enumerate() {
            for block in m.children(f.id)? {
                for site in m.children(block)? {
                    let node = m.require(site)?;
                    if node.op() == IrOp::Call
                        && let Some(func) = m
                            .match_id_through_attributed_type(node.operand(0), |op| {
                                op == IrOp::Func
                            })?
                        && let Some(&callee) = indices.get(&func)
                    {
                        calls.push(Call {
                            site,
                            caller,
                            callee,
                        });
                    }
                }
            }
        }
        Ok(Self {
            caps,
            functions,
            indices,
            globals,
            calls,
        })
    }

    fn validate_globals(&self, m: &IrModule, sink: &mut DiagnosticSink) -> Checked<bool> {
        let mut valid = true;
        for g in &self.globals {
            if exposed(m, g.id, true)? {
                diagnose(
                    m,
                    sink,
                    b"mutableResourceRequiresModuleScopeStorage",
                    g.id,
                    Some(g.id),
                    None,
                )?;
                valid = false;
            }
        }
        for g in &self.globals {
            for edge in m.uses(g.id)? {
                if in_body(m, edge.user)? || attached(m, g.id, edge.user)? {
                    continue;
                }
                let diag: &[u8] = if runtime(m, edge.user)? {
                    b"mutableResourceUsedOutsideFunction"
                } else {
                    b"mutableResourceHasReferenceOutsideFunctionBody"
                };
                diagnose(m, sink, diag, edge.user, Some(g.id), None)?;
                valid = false;
            }
        }
        for g in &self.globals {
            if let Some(user) = external_metadata_use(m, g.id)? {
                diagnose(
                    m,
                    sink,
                    b"mutableResourceAttachedMetadataHasExternalReference",
                    user,
                    Some(g.id),
                    None,
                )?;
                valid = false;
            }
        }
        Ok(valid)
    }

    fn validate_functions(&self, m: &IrModule, sink: &mut DiagnosticSink) -> Checked<bool> {
        let mut valid = true;
        if self.calls.iter().any(|e| self.functions[e.callee].entry) {
            return Err(IrError::InvalidInstruction.into());
        }
        let used: Vec<_> = self
            .functions
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                self.globals
                    .iter()
                    .any(|g| g.info[i].access != Access::NONE)
                    .then_some(f)
            })
            .collect();
        for &f in &used {
            let diag: &[u8] = if f.entry && unrewritable(m, f.id, true)? {
                b"mutableResourceUsedByEntryPointWithUnrewritableInvocation"
            } else if f.exposed {
                b"mutableResourceUsedByFunctionWithoutRewritableCall"
            } else {
                continue;
            };
            diagnose(m, sink, diag, f.id, None, Some(f.id))?;
            valid = false;
        }
        for f in used {
            let diag: &[u8] = if m
                .find_best_target_intrinsic_decoration(f.id, self.caps)?
                .is_some()
            {
                b"mutableResourceUsedByTargetIntrinsicFunction"
            } else if has_generic_assembly_implementation(m, f.id)? {
                b"mutableResourceUsedByGenericAssemblyFunction"
            } else {
                continue;
            };
            diagnose(m, sink, diag, f.id, None, Some(f.id))?;
            valid = false;
        }
        Ok(valid)
    }

    fn validate_accesses(&mut self, m: &IrModule, sink: &mut DiagnosticSink) -> Checked<bool> {
        let mut valid = true;
        for g in &self.globals {
            if m.match_through_attributed_type(m.unwrap_attributed_type(Some(g.ty))?, |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            })?
            .is_some()
                && self
                    .functions
                    .iter()
                    .zip(&g.info)
                    .any(|(f, info)| f.entry && info.writes_part && info.reads_input)
            {
                diagnose(
                    m,
                    sink,
                    b"mutableResourceArrayCompleteInitializationNotProven",
                    g.id,
                    Some(g.id),
                    None,
                )?;
                valid = false;
            }
        }
        if !valid {
            return Ok(false);
        }
        for g in &mut self.globals {
            g.record_effects(&self.functions);
            for edge in &g.unsupported {
                diagnose(
                    m,
                    sink,
                    b"mutableResourceAddressHasUnsupportedUse",
                    edge.user,
                    Some(g.id),
                    None,
                )?;
                valid = false;
            }
        }
        if !valid {
            return Ok(false);
        }
        for g in &self.globals {
            let mut diagnosed = Set::new();
            for &(edge, explicit) in &g.arguments {
                let Some(func) = m
                    .match_id_through_attributed_type(m.require(edge.user)?.operand(0), |op| {
                        op == IrOp::Func
                    })?
                else {
                    continue;
                };
                let Some(&index) = self.indices.get(&func) else {
                    continue;
                };
                let implicit = g.info[index].access;
                if implicit == Access::NONE
                    || (implicit == Access::READ && explicit == Access::READ)
                    || !diagnosed.insert(edge.user)
                {
                    continue;
                }
                diagnose(
                    m,
                    sink,
                    b"mutableResourceHasConflictingCallAliases",
                    edge.user,
                    Some(g.id),
                    Some(func),
                )?;
                valid = false;
            }
        }
        Ok(valid)
    }

    fn allocate(&mut self, b: &mut IrBuilder<'_>) -> ResultIr<()> {
        for g in &mut self.globals {
            let loc = b.module().require(g.id)?.source_loc;
            let name = b.module().name_hint(g.id)?.map(<[u8]>::to_vec);
            for (f, info) in self.functions.iter().zip(&mut g.info) {
                if info.access == Access::NONE && !info.direct {
                    continue;
                }
                let entry = b
                    .module()
                    .children(f.id)?
                    .next()
                    .ok_or(IrError::InvalidControlFlow)?;
                let start = f
                    .first
                    .map_or(InsertLocation::AtEnd(entry), InsertLocation::Before);
                b.set_insert_location(start);
                if !f.entry && info.access != Access::NONE {
                    let ty = if !info.access.writes() {
                        g.ty
                    } else {
                        let op = if info.needs_input() {
                            IrOp::BorrowInOutParamType
                        } else {
                            IrOp::OutParamType
                        };
                        b.get_type(op, &[Some(g.ty)])?
                    };
                    let p = b.emit_param(Some(ty))?;
                    b.set_inst_source_loc(p, loc)?;
                    if let Some(name) = &name {
                        b.add_name_hint_decoration(p, name)?;
                    }
                    info.param = Some(p);
                }
                let local = b.emit_var(g.ty, None)?;
                b.set_inst_source_loc(local, loc)?;
                if let Some(name) = &name {
                    b.add_name_hint_decoration(local, name)?;
                }
                info.local = Some(local);
                let Some(p) = info.param else {
                    continue;
                };
                if !info.access.writes() || info.needs_input() {
                    let value = if info.access.writes() {
                        b.emit_load_as(Some(g.ty), p)?
                    } else {
                        p
                    };
                    b.emit_store(local, value)?;
                }
                if info.access.writes() {
                    let blocks = b.module().children(f.id)?.collect::<Vec<_>>();
                    for block in blocks {
                        let Some(ret) = b.module().block_terminator(block)? else {
                            continue;
                        };
                        if b.module().require(ret)?.op() != IrOp::Return {
                            continue;
                        }
                        b.set_insert_location(InsertLocation::Before(ret));
                        let value = b.emit_load_as(Some(g.ty), local)?;
                        b.emit_store(p, value)?;
                    }
                }
            }
        }
        for (i, f) in self.functions.iter().enumerate() {
            if self.globals.iter().any(|g| g.info[i].param.is_some()) {
                b.fix_up_func_type(f.id)?;
                b.fix_up_debug_func_type(f.id)?;
            }
        }
        Ok(())
    }

    fn replace_uses(&self, b: &mut IrBuilder<'_>) -> ResultIr<()> {
        for g in &self.globals {
            for &(edge, function) in &g.roots {
                if let Some(index) = function {
                    b.set_use_exact(edge, Some(g.info[index].address()?))?;
                } else if !attached(b.module(), g.id, edge.user)? {
                    return Err(IrError::InvalidInstruction);
                }
            }
        }
        Ok(())
    }

    fn rewrite_calls(&mut self, b: &mut IrBuilder<'_>) -> ResultIr<()> {
        for &Call {
            site,
            caller,
            callee,
        } in &self.calls
        {
            if !self.globals.iter().any(|g| g.info[callee].param.is_some()) {
                continue;
            }
            let old = b.module().require(site)?;
            let loc = old.source_loc;
            let ty = old.full_type();
            let func = old.required_operand(0)?;
            let mut args: Vec<_> = old.operands().skip(1).collect();
            let original = args.len();
            let entry = self.functions[caller].entry;
            b.set_insert_location(InsertLocation::Before(site));
            for g in &mut self.globals {
                if g.info[callee].param.is_none() {
                    continue;
                }
                let local = g.info[caller].address()?;
                let value = if g.info[callee].access == Access::READ {
                    let load = b.emit_load_as(Some(g.ty), local)?;
                    b.set_inst_source_loc(load, loc)?;
                    if entry {
                        g.info[caller].effects.push(Effect {
                            pointer_use: UseId {
                                user: load,
                                slot: UseSlot::Operand(0),
                            },
                            reads_value: true,
                            may_write_value: false,
                            stops_uninitialized_state_propagation: false,
                        });
                    }
                    load
                } else {
                    local
                };
                args.push(Some(value));
            }
            let new = b.emit_call(ty, func, &args)?;
            b.set_inst_source_loc(new, loc)?;
            b.transfer_decorations(site, new)?;
            if entry {
                let mut index = original;
                for g in &mut self.globals {
                    // Existing argument effects retain their slot on the rebuilt
                    // call. New writable resource arguments follow all old ones.
                    for effect in &mut g.info[caller].effects {
                        let edge = &mut effect.pointer_use;
                        if edge.user == site
                            && let UseSlot::Operand(slot) = edge.slot
                            && slot > 0
                            && slot as usize <= original
                        {
                            edge.user = new;
                        }
                    }
                    let info = &g.info[callee];
                    if info.param.is_none() {
                        continue;
                    }
                    index += 1;
                    if info.access.writes() {
                        let effect = Effect {
                            pointer_use: UseId {
                                user: new,
                                slot: UseSlot::Operand(
                                    u32::try_from(index).map_err(|_| IrError::Capacity)?,
                                ),
                            },
                            reads_value: info.reads_input,
                            may_write_value: true,
                            stops_uninitialized_state_propagation: info.assigns,
                        };
                        g.info[caller].effects.push(effect);
                    }
                }
            }
            b.replace_uses(site, new)?;
            b.retire_siblings(&[site])?;
        }
        Ok(())
    }

    fn check_reads(&self, m: &IrModule, sink: &mut DiagnosticSink) -> Checked {
        for g in &self.globals {
            if !g.info.iter().any(|i| i.access.writes())
                && m.find_decoration(
                    g.id,
                    IrOp::UninitializedGlobalCheckFoundPossibleWriteDecoration,
                )?
                .is_none()
            {
                continue;
            }
            for (f, info) in self.functions.iter().zip(&g.info) {
                if f.entry
                    && let Some(local) = info.local
                {
                    check_for_using_uninitialized_generated_resource_local(
                        m,
                        f.id,
                        local,
                        &info.effects,
                        sink,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn run(mut self, b: &mut IrBuilder<'_>, check: bool, sink: &mut DiagnosticSink) -> Checked {
        let m = b.module();
        if self.globals.is_empty() || !self.validate_globals(m, sink)? {
            return Ok(());
        }
        for g in &mut self.globals {
            g.collect(m, &self.indices, self.caps)?;
            g.propagate(&self.calls);
            g.determine_inputs(m, &mut self.functions, &self.calls)?;
        }
        if !self.validate_functions(m, sink)? || !self.validate_accesses(m, sink)? {
            return Ok(());
        }
        self.allocate(b)?;
        self.replace_uses(b)?;
        self.rewrite_calls(b)?;
        if check {
            self.check_reads(b.module(), sink)?;
        }
        for g in &self.globals {
            let m = b.module();
            for edge in m.uses(g.id)? {
                if !attached(m, g.id, edge.user)? {
                    return Err(IrError::LiveUse.into());
                }
            }
            if external_metadata_use(m, g.id)?.is_some() {
                return Err(IrError::LiveUse.into());
            }
            b.retire_siblings(&[g.id])?;
        }
        Ok(())
    }
}

/// Move per-invocation mutable resource globals into entry-point locals.
/// Run after initializer and entry-point call rewriting and before resource
/// specialization. The pre-link uninitialized-value check supplies the marker
/// for globals whose writers were removed during linking.
pub fn legalize_resource_global_vars(
    m: &mut IrModule,
    caps: &CapabilitySet,
    should_diagnose_uninitialized_values: bool,
    sink: &mut DiagnosticSink,
) -> Checked {
    IrBuilder::new(m).transact_result(|b| {
        Pass::collect(b.module(), caps)?.run(b, should_diagnose_uninitialized_values, sink)
    })
}
