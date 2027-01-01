// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-validate.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    marker::PhantomData,
    rc::Rc,
};

use crate::{
    artifact_desc_util::ArtifactDesc,
    compiler_options::{CompilerOptionName, CompilerOptionSet},
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_util::{
        can_relax_inst_order_rule, get_block, get_global_var_value_type, get_root_addr,
        is_first_block, is_resource_global_candidate_for_per_invocation_replacement,
        struct_field_types, struct_fields,
    },
    legalize_types::{is_opaque_type, is_resource_type, is_unsized_type},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
    source_loc::SourceLoc,
    type_system_shared::AddressSpace,
    type_text_util::compile_target as target,
};

type Validation<T = ()> = Result<T, IrDiagnosticError>;

thread_local! {
    static VALIDATE_INSERT: Cell<bool> = const { Cell::new(false) };
}

/// A guard restores the previous insertion policy on the creating thread.
#[must_use]
pub struct IrValidationScope {
    previous: bool,
    thread: PhantomData<Rc<()>>,
}

impl IrValidationScope {
    pub fn new(enabled: bool) -> Self {
        Self {
            previous: VALIDATE_INSERT.with(|current| current.replace(enabled)),
            thread: PhantomData,
        }
    }
}
impl Drop for IrValidationScope {
    fn drop(&mut self) {
        VALIDATE_INSERT.with(|current| current.set(self.previous));
    }
}

fn matched(module: &IrModule, id: Option<InstId>, op: IrOp) -> Result<Option<InstId>, IrError> {
    module.match_id_through_attributed_type(id, |candidate| candidate.main_op() == op)
}

fn code_inst(module: &IrModule, id: Option<InstId>) -> Result<Option<InstId>, IrError> {
    module.match_id_through_attributed_type(id, |op| {
        op.is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        )
    })
}

struct ValidationContext<'a> {
    module: &'a IrModule,
    sink: Option<&'a mut DiagnosticSink>,
    seen: HashSet<InstId>,
    tree: Option<DominatorTree>,
}

impl<'a> ValidationContext<'a> {
    fn new(module: &'a IrModule, sink: Option<&'a mut DiagnosticSink>) -> Self {
        Self {
            module,
            sink,
            seen: HashSet::new(),
            tree: None,
        }
    }

    fn check(&mut self, condition: bool, id: InstId, message: &[u8]) -> Validation {
        if !condition {
            let Some(sink) = &mut self.sink else {
                panic!(
                    "IR validation failed at {id:?}: {}",
                    String::from_utf8_lossy(message)
                )
            };
            emit_generated(
                sink,
                b"irValidationFailed",
                &[
                    ("message", Value::Bytes(message)),
                    (
                        "location",
                        Value::Location(self.module.require(id)?.source_loc),
                    ),
                ],
            )?;
        }
        Ok(())
    }

    fn operand(&mut self, id: InstId, value: InstId) -> Validation {
        let m = self.module;
        let inst = m.require(id)?;
        let parent = m.require(value)?.parent();
        if let Some(block) = get_block(m, Some(id))?
            && let Some(other) = matched(m, parent, IrOp::Block)?
        {
            if block == other {
                if self.sink.is_some() {
                    self.check(
                        self.seen.contains(&value) || can_relax_inst_order_rule(m, value, id)?,
                        id,
                        b"def must come before use in same block",
                    )?;
                }
                return Ok(());
            }
            if m.require(block)?.parent() == m.require(other)?.parent() {
                if let Some(tree) = &self.tree {
                    self.check(tree.dominates(other, block), id, b"def must dominate use")?;
                }
                return Ok(());
            }
        }
        if let (Some(start), Some(ancestor)) = (inst.parent(), parent)
            && m.reaches_ancestor(start, ancestor)
        {
            return Ok(());
        }
        if let Some(p) = inst.parent()
            && m.require(p)?.op() == IrOp::ModuleInst
        {
            let mut global = true;
            for op in inst.operands().flatten() {
                if let Some(owner) = m.require(op)?.parent()
                    && m.require(owner)?.op() != IrOp::ModuleInst
                {
                    global = false;
                    break;
                }
            }
            if global {
                return Ok(());
            }
        }
        self.check(
            matches!(
                inst.op(),
                IrOp::DifferentiableTypeDictionaryItem | IrOp::DebugScope
            ),
            id,
            b"def must be ancestor of use",
        )
    }

    fn operands(&mut self, id: InstId) -> Validation {
        let m = self.module;
        let inst = m.require(id)?;
        if let Some(ty) = inst.full_type() {
            self.operand(id, ty)?;
        }
        if m.match_through_attributed_type(Some(id), |op| {
            op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
        })?
        .is_none()
        {
            // Initialized slots always belong to this instruction, including null uses.
            for (index, value) in inst.operands().enumerate() {
                self.check(inst.operand_is_initialized(index), id, b"operand user")?;
                if let Some(value) = value {
                    self.operand(id, value)?;
                }
            }
        }
        Ok(())
    }

    fn code_body(&mut self, code: InstId) -> Validation {
        let m = self.module;
        let blocks = m.children(code)?.collect::<HashSet<_>>();
        for block in m.children(code)? {
            let Some(term) = m.block_terminator(block)? else {
                self.check(false, block, b"block must have valid terminator inst.")?;
                continue;
            };
            let inst = m.require(term)?;
            let mut target = |index: usize| -> Validation {
                let destination = inst.operands().nth(index).flatten();
                self.check(
                    destination.is_some_and(|b| blocks.contains(&b)),
                    term,
                    b"branch inst must have a valid target block that is defined within the same scope.",
                )
            };
            match inst.op() {
                IrOp::ConditionalBranch => {
                    target(1)?;
                    target(2)?;
                }
                IrOp::Loop | IrOp::UnconditionalBranch => target(0)?,
                IrOp::Switch => {
                    for index in (4..inst.operands().len()).step_by(2) {
                        target(index)?;
                    }
                    target(2)?;
                    target(1)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn debug_scope(&mut self, id: InstId) -> Validation {
        let m = self.module;
        let inst = m.require(id)?;
        let count = inst.operand_count();
        let slot = match inst.op() {
            IrOp::DebugLexicalBlock | IrOp::DebugVar | IrOp::DebugInlinedAt => {
                let valid = count == 4 || (inst.op() != IrOp::DebugLexicalBlock && count == 5);
                self.check(valid, id, b"invalid debug declaration operand count")?;
                if !valid {
                    return Ok(());
                }
                3
            }
            IrOp::DebugScope => {
                self.check(
                    matches!(count, 1 | 2),
                    id,
                    b"invalid DebugScope operand count",
                )?;
                if count == 0 {
                    return Ok(());
                }
                0
            }
            IrOp::DebugLocationDecoration if count == 4 => 3,
            _ => return Ok(()),
        };
        let mut scope = inst.operand(slot);
        self.check(
            matched(m, scope, IrOp::DebugFunction)?.is_some()
                || matched(m, scope, IrOp::DebugLexicalBlock)?.is_some(),
            id,
            b"debug scope must be a function or lexical block",
        )?;
        if inst.op() == IrOp::DebugLexicalBlock {
            self.check(
                matched(m, inst.operand(0), IrOp::DebugSource)?.is_some()
                    && matched(m, inst.operand(1), IrOp::IntLit)?.is_some()
                    && matched(m, inst.operand(2), IrOp::IntLit)?.is_some(),
                id,
                b"lexical block requires source, line and column",
            )?;
            let mut parents = HashSet::from([id]);
            while let Some(block) = matched(m, scope, IrOp::DebugLexicalBlock)? {
                let lexical = m.require(block)?;
                if !parents.insert(block) || lexical.operand_count() != 4 {
                    return self.check(false, id, b"invalid lexical parent chain");
                }
                scope = lexical.operand(3);
            }
            self.check(
                matched(m, scope, IrOp::DebugFunction)?.is_some(),
                id,
                b"lexical parent chain must end at a function",
            )?;
        }
        Ok(())
    }

    fn instruction(&mut self, root: InstId) -> Validation {
        // Children are validated before their position in the parent's instruction list.
        #[derive(Clone, Copy, PartialEq, PartialOrd)]
        enum Stage {
            Initial,
            Decoration,
            Param,
            Ordinary,
        }
        struct Frame {
            parent: InstId,
            child: InstId,
            stage: Stage,
            saw_terminator: bool,
        }
        let m = self.module;
        let mut stack = Vec::<Frame>::new();
        let mut id = root;
        'enter: loop {
            self.operands(id)?;
            self.seen.insert(id);
            if let Some(code) = code_inst(m, Some(id))? {
                // The Rust dominator builder requires valid successor edges. Diagnose
                // invalid branch targets at their source before building the tree.
                self.code_body(code)?;
                self.tree = compute_dominator_tree(m, code)?;
            }
            if let Some(child) = m.require(id)?.first_decoration_or_child() {
                self.child_links(id, child, None)?;
                stack.push(Frame {
                    parent: id,
                    child,
                    stage: Stage::Initial,
                    saw_terminator: false,
                });
                id = child;
                continue;
            }
            loop {
                if code_inst(m, Some(id))?.is_some() {
                    self.tree = None;
                }
                self.debug_scope(id)?;
                let Some(mut frame) = stack.pop() else {
                    return Ok(());
                };
                let child = m.require(frame.child)?;
                let parent = m.require(frame.parent)?;
                if m.match_through_attributed_type(Some(frame.child), |op| {
                    op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
                })?
                .is_some()
                {
                    self.check(
                        frame.stage <= Stage::Decoration,
                        id,
                        b"decorations must come before other child instructions",
                    )?;
                    frame.stage = Stage::Decoration;
                } else if child.op().main_op() == IrOp::Param {
                    self.check(
                        frame.stage <= Stage::Param,
                        id,
                        b"parameters must come before ordinary instructions",
                    )?;
                    frame.stage = Stage::Param;
                } else {
                    frame.stage = Stage::Ordinary;
                }
                let terminator = m
                    .match_through_attributed_type(Some(id), |op| {
                        op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
                    })?
                    .is_some();
                if matched(m, Some(frame.parent), IrOp::Block)?.is_some()
                    && parent.last_decoration_or_child() == Some(id)
                {
                    self.check(
                        terminator,
                        id,
                        b"last instruction in block must be terminator",
                    )?;
                } else {
                    self.check(
                        !terminator,
                        id,
                        b"terminator must be last instruction in a block",
                    )?;
                }
                if terminator {
                    self.check(
                        !frame.saw_terminator,
                        id,
                        b"block must not contain more than one terminator",
                    )?;
                    frame.saw_terminator = true;
                }
                if let Some(next) = child.next() {
                    self.child_links(frame.parent, next, Some(id))?;
                    frame.child = next;
                    stack.push(frame);
                    id = next;
                    continue 'enter;
                }
                id = frame.parent;
            }
        }
    }

    fn child_links(
        &mut self,
        parent: InstId,
        child: InstId,
        previous: Option<InstId>,
    ) -> Validation {
        let inst = self.module.require(child)?;
        self.check(inst.parent() == Some(parent), child, b"parent link")?;
        self.check(inst.prev() == previous, child, b"next/prev link")
    }
}

#[cfg(debug_assertions)]
pub(crate) fn validate_ir_inst_operands(module: &IrModule, id: InstId) {
    if !VALIDATE_INSERT.with(Cell::get) {
        return;
    }
    if matches!(
        module.inst(id).unwrap().op(),
        IrOp::Loop
            | IrOp::IfElse
            | IrOp::UnconditionalBranch
            | IrOp::ConditionalBranch
            | IrOp::Switch
    ) {
        return;
    }
    ValidationContext::new(module, None)
        .operands(id)
        .expect("IR operand validation");
}

pub fn validate_ir_inst(module: &IrModule, id: InstId) -> Validation {
    let mut sink = DiagnosticSink::default();
    ValidationContext::new(module, Some(&mut sink)).instruction(id)
}

pub fn validate_ir_module(module: &IrModule, sink: &mut DiagnosticSink) -> Validation {
    let mut context = ValidationContext::new(module, Some(sink));
    let root = module.root();
    let inst = module.require(root)?;
    context.check(inst.parent().is_none(), root, b"module instruction parent")?;
    context.check(inst.prev().is_none(), root, b"module instruction prev")?;
    context.check(inst.next().is_none(), root, b"module instruction next")?;
    context.instruction(root)
}

pub fn validate_ir_module_for_request(
    options: &CompilerOptionSet,
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Validation {
    validate_ir_module_if_enabled(
        options.get_bool_option(CompilerOptionName::ValidateIr),
        module,
        sink,
    )
}

pub fn validate_ir_module_if_enabled(
    enabled: bool,
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Validation {
    if enabled {
        validate_ir_module(module, sink)?;
    }
    Ok(())
}

pub fn enable_ir_validation_scope() -> IrValidationScope {
    IrValidationScope::new(true)
}
pub fn disable_ir_validation_scope() -> IrValidationScope {
    IrValidationScope::new(false)
}

fn visit_children_preorder(
    module: &IrModule,
    root: InstId,
    mut visit: impl FnMut(InstId) -> Validation,
) -> Validation {
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        visit(id)?;
        let start = pending.len();
        pending.extend(module.children(id)?);
        pending[start..].reverse();
    }
    Ok(())
}

fn valid_atomic_destination(
    m: &IrModule,
    skip_func_params: bool,
    mut dst: InstId,
) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(dst) {
            return Err(IrError::CyclicDependency);
        }
        if matched(m, m.rate(dst)?, IrOp::GroupSharedRate)?.is_some()
            || m.match_through_attributed_type(Some(dst), |op| {
                matches!(
                    op.main_op(),
                    IrOp::RWStructuredBufferGetElementPtr
                        | IrOp::ImageSubscript
                        | IrOp::SPIRVLoadTexelPointerFromHeap
                )
            })?
            .is_some()
        {
            return Ok(true);
        }
        let ty = m.data_type(dst)?;
        if let Some(ptr) = matched(m, ty, IrOp::PtrType)? {
            let ptr = m.require(ptr)?;
            let (space, _) = m.pointer_type_address_and_layout(ptr)?;
            if [
                AddressSpace::Global,
                AddressSpace::GroupShared,
                AddressSpace::StorageBuffer,
                AddressSpace::UserPointer,
            ]
            .iter()
            .any(|&s| s as u64 == space)
            {
                return Ok(true);
            }
            if space == AddressSpace::Uniform as u64
                && let Some(structure) = matched(
                    m,
                    ptr.operands().next().ok_or(IrError::InvalidOperand)?,
                    IrOp::StructType,
                )?
                && m.find_decoration(structure, IrOp::SPIRVBufferBlockDecoration)?
                    .is_some()
            {
                return Ok(true);
            }
        }
        if matched(m, Some(dst), IrOp::GlobalParam)?.is_some() {
            return Ok(matches!(
                m.require(ty.ok_or(IrError::InvalidOperand)?)?.op(),
                IrOp::GLSLShaderStorageBufferType | IrOp::TextureType
            ));
        }
        if let Some(param) = matched(m, Some(dst), IrOp::Param)?
            && let Some(out) = m.match_through_attributed_type(m.data_type(param)?, |op| {
                op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
            })?
            && (m.pointer_type_address_and_layout(out)?.0 == AddressSpace::GroupShared as u64
                || skip_func_params)
        {
            return Ok(true);
        }
        let Some(access) = m.match_through_attributed_type(Some(dst), |op| {
            matches!(
                op.main_op(),
                IrOp::GetElementPtr | IrOp::GetOffsetPtr | IrOp::FieldAddress
            )
        })?
        else {
            return Ok(false);
        };
        dst = access.required_operand(0)?;
    }
}

pub fn validate_atomic_operations_from(
    module: &IrModule,
    root: InstId,
    skip_func_param_validation: bool,
    sink: &mut DiagnosticSink,
) -> Validation {
    visit_children_preorder(module, root, |id| {
        let inst = module.require(id)?;
        if inst
            .op()
            .is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
            && !valid_atomic_destination(
                module,
                skip_func_param_validation,
                inst.required_operand(0)?,
            )?
        {
            emit_generated(
                sink,
                b"invalidAtomicDestinationPointer",
                &[("location", Value::Location(inst.source_loc))],
            )?;
        }
        Ok(())
    })
}

pub fn validate_atomic_operations(
    module: &IrModule,
    skip_func_param_validation: bool,
    sink: &mut DiagnosticSink,
) -> Validation {
    validate_atomic_operations_from(module, module.root(), skip_func_param_validation, sink)
}

fn diagnose_type(
    module: &IrModule,
    sink: &mut DiagnosticSink,
    name: &[u8],
    ty: impl Into<Option<InstId>>,
    location: SourceLoc,
) -> Validation {
    let subject = module.diagnostic_subject(ty)?;
    emit_generated(
        sink,
        name,
        &[
            ("type", Value::IrInst(&subject)),
            ("location", Value::Location(location)),
        ],
    )?;
    Ok(())
}

pub fn validate_vectors_and_matrices(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    target: i32,
    target_pointer_size: u32,
) -> Validation {
    let d3d = matches!(
        target,
        target::HLSL | target::DXBC | target::DXBC_ASM | target::DXIL | target::DXIL_ASM
    );
    let wgpu = crate::ir_missing_return::is_wgpu_target(target);
    for global in m.children(m.root())? {
        if let Some(matrix) = matched(m, Some(global), IrOp::MatrixType)? {
            if !d3d {
                let matrix = m.require(matrix)?;
                for index in [1, 2] {
                    if let Some(count) = matched(
                        m,
                        matrix
                            .operands()
                            .nth(index)
                            .ok_or(IrError::InvalidOperand)?,
                        IrOp::IntLit,
                    )? && m.int_value(count)? == 1
                    {
                        emit_generated(
                            sink,
                            b"matrixColumnOrRowCountIsOne",
                            &[("location", Value::Location(matrix.source_loc))],
                        )?;
                        break;
                    }
                }
            }
        } else if let Some(vector) = matched(m, Some(global), IrOp::VectorType)? {
            let vector = m.require(vector)?;
            let element = vector.operands().next().ok_or(IrError::InvalidOperand)?;
            let valid = if m.is_floating_type(element)? || m.is_packed_float_type(element)? {
                true
            } else if m.is_integral_type(element)? {
                let width = m
                    .int_type_info(element.ok_or(IrError::InvalidOperand)?, target_pointer_size)?
                    .width;
                if wgpu {
                    width == 32
                } else {
                    matches!(width, 8 | 16 | 32 | 64)
                }
            } else {
                matched(m, element, IrOp::BoolType)?.is_some()
            };
            if !valid {
                diagnose_type(
                    m,
                    sink,
                    b"vectorWithDisallowedElementTypeEncountered",
                    element,
                    vector.source_loc,
                )?;
            }
            let count = matched(m, Some(vector.required_operand(1)?), IrOp::IntLit)?
                .ok_or(IrError::InvalidOperand)?;
            let count = m.int_value(count)?;
            // Slang accepts zero here, although the diagnostic describes a minimum of one.
            if !(0..=4).contains(&count) {
                emit_generated(
                    sink,
                    b"vectorWithInvalidElementCountEncountered",
                    &[
                        ("count", Value::Bytes(count.to_string().as_bytes())),
                        ("min", Value::Bytes(b"1")),
                        ("max", Value::Bytes(b"4")),
                        ("location", Value::Location(vector.source_loc)),
                    ],
                )?;
            }
        }
    }
    Ok(())
}

/// Run on linked globals after specialization and before resource legalization.
pub fn validate_mutable_global_variable_types(
    m: &IrModule,
    sink: &mut DiagnosticSink,
) -> Validation<bool> {
    let mut valid = true;
    for id in m.children(m.root())? {
        let Some(global) = matched(m, Some(id), IrOp::GlobalVar)? else {
            continue;
        };
        if m.find_decoration_matching(global, |op| {
            op.main_op() == IrOp::FileOrNamespaceScopeMutableVarDecoration
        })?
        .is_none()
        {
            continue;
        }
        let candidate = is_resource_global_candidate_for_per_invocation_replacement(m, global)?;
        let ty = m
            .unwrap_attributed_type(Some(get_global_var_value_type(m, global)?))?
            .ok_or(IrError::InvalidOperand)?;
        let loc = m.require(global)?.source_loc;
        if is_unsized_type(m, ty)? {
            diagnose_type(m, sink, b"unsizedTypeInMutableGlobalStorage", ty, loc)?;
            valid = false;
        } else if let Some(opaque) = is_opaque_type(m, ty)?
            && !candidate
        {
            diagnose_type(
                m,
                sink,
                b"opaqueTypeNotSupportedForMutableGlobalStorage",
                opaque,
                loc,
            )?;
            valid = false;
        }
    }
    Ok(valid)
}

fn array_or_pointer(op: IrOp) -> bool {
    op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        || op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
}

fn contains_opaque_handle(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let mut stack = vec![ty];
    let mut visited = HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if is_resource_type(m, Some(id))? {
            return Ok(true);
        }
        if let Some(structure) = matched(m, Some(id), IrOp::StructType)? {
            let start = stack.len();
            for field in struct_field_types(m, structure)? {
                stack.extend(field?);
            }
            stack[start..].reverse();
        } else if let Some(wrapper) = m.match_through_attributed_type(Some(id), array_or_pointer)? {
            stack.extend(wrapper.operands().next().ok_or(IrError::InvalidOperand)?);
        }
    }
    Ok(false)
}

struct StructuredBufferValidationContext<'a> {
    module: &'a IrModule,
    sink: &'a mut DiagnosticSink,
    valid: bool,
    // Cache whole queries only. An edge back to a visited type cannot determine
    // the answer for a different starting point in the same recursive type.
    cache: HashMap<InstId, bool>,
}
impl StructuredBufferValidationContext<'_> {
    fn variable(&mut self, mut ty: Option<InstId>, location: SourceLoc) -> Validation {
        let m = self.module;
        let mut visited = HashSet::new();
        while let Some(id) = ty {
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency.into());
            }
            if let Some(buffer) = m.structured_buffer_type(ty)? {
                let Some(element) = buffer.operands().next().ok_or(IrError::InvalidOperand)? else {
                    break;
                };
                let opaque = match self.cache.entry(element) {
                    std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        *entry.insert(contains_opaque_handle(m, element)?)
                    }
                };
                if opaque {
                    diagnose_type(
                        m,
                        self.sink,
                        b"cannotUseResourceTypeInStructuredBuffer",
                        element,
                        location,
                    )?;
                    self.valid = false;
                }
                break;
            }
            let Some(wrapper) = m.match_through_attributed_type(ty, |op| {
                array_or_pointer(op)
                    || op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType)
            })?
            else {
                break;
            };
            ty = wrapper.operands().next().ok_or(IrError::InvalidOperand)?;
        }
        Ok(())
    }
}

fn resources_are_bindless(target: i32) -> bool {
    ArtifactDesc::for_compile_target(target).is_cpu_like_target()
        || matches!(
            target,
            target::CUDA_SOURCE
                | target::CUDA_HEADER
                | target::PTX
                | target::METAL
                | target::METAL_LIB
                | target::METAL_LIB_ASM
        )
}

pub fn validate_structured_buffer_resource_types(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    target: Option<i32>,
) -> Validation<bool> {
    if target.is_some_and(resources_are_bindless) {
        return Ok(true);
    }
    let mut context = StructuredBufferValidationContext {
        module: m,
        sink,
        valid: true,
        cache: HashMap::new(),
    };
    for id in m.children(m.root())? {
        if let Some(global) = matched(m, Some(id), IrOp::GlobalParam)? {
            context.variable(m.data_type(global)?, m.require(global)?.source_loc)?;
        } else if let Some(structure) = matched(m, Some(id), IrOp::StructType)? {
            for field in struct_fields(m, structure)? {
                let (id, ty) = field?;
                context.variable(ty, m.require(id)?.source_loc)?;
            }
        } else if let Some(func) = matched(m, Some(id), IrOp::Func)? {
            for param in m.entry_params(func)? {
                context.variable(m.data_type(param)?, m.require(param)?.source_loc)?;
            }
        }
    }
    Ok(context.valid)
}

fn invalid_address(m: &IrModule, addr: InstId) -> Result<bool, IrError> {
    let root = get_root_addr(m, addr)?;
    let inst = m.require(root)?;
    let ty = m.data_type(root)?;
    let ptr = m.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?;
    let stored = if inst.op() == IrOp::Var {
        let Some(ptr) = ptr else { return Ok(true) };
        ptr.operands().next().ok_or(IrError::InvalidOperand)?
    } else if let Some(param) = matched(m, Some(root), IrOp::Param)? {
        let parent = m.require(param)?.parent();
        if ptr.is_some()
            || !is_first_block(m, parent)?
            || code_inst(
                m,
                m.require(parent.ok_or(IrError::InvalidInstruction)?)?
                    .parent(),
            )?
            .is_none()
        {
            return Ok(false);
        }
        ty
    } else {
        return Ok(false);
    };
    Ok(m.structured_buffer_type(stored)?.is_none()
        && m.match_through_attributed_type(stored, |op| {
            op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                || op.is_in(
                    IrOp::FirstByteAddressBufferTypeBase,
                    IrOp::LastByteAddressBufferTypeBase,
                )
        })?
        .is_none())
}

/// Diagnose all original addresses before replacing any of their uses.
pub fn validate_and_remove_assume_address(
    m: &mut IrModule,
    validate: bool,
    sink: &mut DiagnosticSink,
) -> Validation {
    let mut addresses = Vec::new();
    visit_children_preorder(m, m.root(), |id| {
        if m.require(id)?.op() == IrOp::AssumeAddress {
            addresses.push(id)
        }
        Ok(())
    })?;
    if validate {
        for &id in &addresses {
            let inst = m.require(id)?;
            if invalid_address(m, inst.required_operand(0)?)? {
                emit_generated(
                    sink,
                    b"invalidAddressOf",
                    &[("location", Value::Location(inst.source_loc))],
                )?;
            }
        }
    }
    IrBuilder::new(m).transact(|builder| {
        for id in addresses {
            let operand = builder.module().require(id)?.required_operand(0)?;
            builder.replace_uses(id, operand)?;
            builder.retire_siblings(&[id])?;
        }
        Ok(())
    })?;
    Ok(())
}
