// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-use-uninitialized-values.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InstId, InstPayload, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot,
        is_ir_type_op,
    },
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_reachability::ReachabilityContext,
    ir_util::{
        KnownBuiltinDeclName as Builtin, does_inst_only_depend_on_operand_types,
        find_call_argument_parameter_type, get_builtin_func_enum, get_param_at,
        get_param_index_in_block, is_child_inst_of, is_debug_info_inst, struct_fields,
    },
    profile::Stage,
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use indexmap::IndexSet;
use std::collections::HashSet;

type ResultIr<T> = Result<T, IrError>;
type Checked = Result<(), IrDiagnosticError>;
type Set = HashSet<InstId>;

fn arg(m: &IrModule, id: InstId, index: usize) -> ResultIr<InstId> {
    m.require(id)?.required_operand(index)
}
fn has(m: &IrModule, id: InstId, op: IrOp) -> ResultIr<bool> {
    Ok(m.find_decoration(id, op)?.is_some())
}
fn block_of(m: &IrModule, id: InstId) -> ResultIr<Option<InstId>> {
    m.match_id_through_attributed_type(m.require(id)?.parent(), |op| op == IrOp::Block)
}
fn is_pointer(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    Ok(m.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    .is_some())
}
fn uninitialized(m: &IrModule, id: InstId) -> ResultIr<bool> {
    Ok(m.require(id)?.op() == IrOp::Var
        || m.match_through_attributed_type(Some(id), |op| {
            op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
        })?
        .is_some())
}

enum Check {
    Never,
    Out,
    InOut,
}
fn parameter_check(m: &IrModule, p: InstId, stage: Stage, index: usize) -> ResultIr<Check> {
    let ty = m.require(p)?.full_type();
    if let Some(out) = m.match_through_attributed_type(ty, |op| op == IrOp::OutParamType)? {
        return Ok(match m.require(out.required_operand(0)?)?.op() {
            IrOp::VerticesType | IrOp::IndicesType | IrOp::PrimitivesType => Check::Never,
            _ => Check::Out,
        });
    }
    if let Some(borrow) =
        m.match_through_attributed_type(ty, |op| op == IrOp::BorrowInOutParamType)?
    {
        if m.match_through_attributed_type(borrow.operand(0), |op| {
            op == IrOp::DifferentialPairType
        })?
        .is_some()
            || matches!(
                (stage, index),
                (Stage::AnyHit | Stage::ClosestHit, 0) | (Stage::Geometry, 1)
            )
        {
            return Ok(Check::Never);
        }
        return Ok(Check::InOut);
    }
    Ok(Check::Never)
}

fn can_ignore(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    fn visit(m: &IrModule, ty: Option<InstId>, active: &mut Set) -> ResultIr<bool> {
        let Some(ty) = ty else {
            return Ok(true);
        };
        let Some(id) = m.match_id_through_attributed_type(Some(ty), |op| {
            matches!(
                op,
                IrOp::VoidType
                    | IrOp::StructType
                    | IrOp::InterfaceType
                    | IrOp::Param
                    | IrOp::PtrType
                    | IrOp::Specialize
            )
        })?
        else {
            return Ok(false);
        };
        match m.require(id)?.op() {
            IrOp::StructType => {
                if !active.insert(id) {
                    return Ok(false);
                }
                let mut empty = true;
                for field in struct_fields(m, id)? {
                    if !visit(m, field?.1, active)? {
                        empty = false;
                        break;
                    }
                }
                active.remove(&id);
                Ok(empty)
            }
            IrOp::PtrType => {
                let pointee = m.require(id)?.operand(0);
                let resolved = m.get_resolved_inst_for_decorations(pointee, false)?;
                let inner = m.match_id_through_attributed_type(resolved, is_ir_type_op)?;
                visit(m, inner.or(pointee), active)
            }
            IrOp::Specialize => visit(
                m,
                m.get_resolved_inst_for_decorations(Some(id), false)?,
                active,
            ),
            _ => Ok(true),
        }
    }
    visit(m, ty, &mut Set::new())
}

fn aliasable(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::FieldExtract
            | IrOp::FieldAddress
            | IrOp::GetElement
            | IrOp::GetElementPtr
            | IrOp::InOutImplicitCast
    )
}
fn branch_argument(
    m: &IrModule,
    block: InstId,
    index: usize,
) -> ResultIr<Option<(InstId, InstId)>> {
    let Some(term) = m.block_terminator(block)? else {
        return Ok(None);
    };
    if !m.require(term)?.op().is_in(
        IrOp::FirstUnconditionalBranch,
        IrOp::LastUnconditionalBranch,
    ) {
        return Ok(None);
    }
    Ok(m.branch_arguments(term)?
        .nth(index)
        .flatten()
        .map(|v| (term, v)))
}
fn phi_parameter(m: &IrModule, edge: UseId) -> ResultIr<Option<InstId>> {
    let UseSlot::Operand(slot) = edge.slot else {
        return Ok(None);
    };
    let inst = m.require(edge.user)?;
    if !inst.op().is_in(
        IrOp::FirstUnconditionalBranch,
        IrOp::LastUnconditionalBranch,
    ) {
        return Ok(None);
    }
    let first = inst.operand_count() as usize - m.branch_arguments(edge.user)?.len();
    let Some(index) = (slot as usize).checked_sub(first) else {
        return Ok(None);
    };
    Ok(Some(get_param_at(m, inst.required_operand(0)?, index)?))
}

// Preserve native depth-first use order for diagnostic ordering.
fn aliases(m: &IrModule, root: InstId) -> ResultIr<IndexSet<InstId>> {
    let mut out = IndexSet::new();
    let mut work = vec![root];
    while let Some(id) = work.pop() {
        if !out.insert(id) {
            continue;
        }
        let start = work.len();
        for edge in m.uses(id)? {
            if does_inst_only_depend_on_operand_types(m, edge.user)? {
                continue;
            }
            if aliasable(m.require(edge.user)?.op()) {
                work.push(edge.user);
            } else if let Some(param) = phi_parameter(m, edge)? {
                work.push(param);
            }
        }
        work[start..].reverse();
    }
    Ok(out)
}
fn depends_on_alias(m: &IrModule, root: InstId, aliases: &IndexSet<InstId>) -> ResultIr<bool> {
    let mut seen = Set::new();
    let mut work = vec![root];
    while let Some(id) = work.pop() {
        if aliases.contains(&id) {
            return Ok(true);
        }
        let inst = m.require(id)?;
        if seen.insert(id) && inst.op() != IrOp::Param {
            work.extend(inst.operands().flatten());
        }
    }
    Ok(false)
}
fn phi_writes(m: &IrModule, aliases: &IndexSet<InstId>, writes: &mut Vec<InstId>) -> ResultIr<()> {
    for &p in aliases {
        if m.require(p)?.op() != IrOp::Param {
            continue;
        }
        let Some(block) = block_of(m, p)? else {
            continue;
        };
        let Ok(index) = usize::try_from(get_param_index_in_block(m, p)?) else {
            continue;
        };
        for pred in m.block_predecessors(block)? {
            let Some(pred) = pred? else {
                continue;
            };
            if let Some((branch, value)) = branch_argument(m, pred, index)?
                && !depends_on_alias(m, value, aliases)?
            {
                writes.push(branch);
            }
        }
    }
    Ok(())
}

enum Access {
    Ignored,
    Read,
    Write(InstId),
}
fn classify(m: &IrModule, edge: UseId) -> ResultIr<Access> {
    let id = edge.user;
    let user = m.require(id)?;
    let op = user.op();
    if does_inst_only_depend_on_operand_types(m, id)? || is_debug_info_inst(m, id)? || aliasable(op)
    {
        return Ok(Access::Ignored);
    }
    let writes = match op {
        IrOp::Loop | IrOp::UnconditionalBranch => return Ok(Access::Ignored),
        IrOp::Call => {
            if edge.slot == UseSlot::Operand(0) {
                return Ok(Access::Read);
            }
            let callee = user.required_operand(0)?;
            m.match_through_attributed_type(Some(callee), |op| {
                op.is_in(IrOp::FirstTranslateBase, IrOp::LastTranslateBase)
            })?
            .is_some()
                || m.match_through_attributed_type(
                    find_call_argument_parameter_type(m, id, edge)?,
                    |op| {
                        matches!(
                            op,
                            IrOp::OutParamType | IrOp::BorrowInOutParamType | IrOp::RefParamType
                        )
                    },
                )?
                .is_some()
        }
        IrOp::Store | IrOp::AtomicStore | IrOp::SwizzledStore | IrOp::MatrixSwizzleStore => {
            edge.slot != UseSlot::Operand(1)
                || is_pointer(m, m.data_type(user.required_operand(1)?)?)?
        }
        IrOp::SPIRVAsmOperandInst => {
            return Ok(Access::Write(
                user.parent().ok_or(IrError::InvalidInstruction)?,
            ));
        }
        IrOp::SPIRVAsm
        | IrOp::MakeExistential
        | IrOp::MakeExistentialWithRTTI
        | IrOp::ManagedPtrAttach
        | IrOp::Unmodified => true,
        _ => is_pointer(m, m.data_type(id)?)?,
    };
    Ok(if writes {
        Access::Write(id)
    } else {
        Access::Read
    })
}

#[derive(Default)]
struct Effects {
    reads: Vec<InstId>,
    writes: Vec<InstId>,
}
fn collect(m: &IrModule, id: InstId, merge_writes: bool) -> ResultIr<Effects> {
    let aliases = aliases(m, id)?;
    let mut effects = Effects::default();
    for &alias in &aliases {
        for edge in m.uses(alias)? {
            match classify(m, edge)? {
                Access::Write(write) => effects.writes.push(write),
                Access::Read => effects.reads.push(edge.user),
                Access::Ignored => (),
            }
        }
    }
    if merge_writes {
        phi_writes(m, &aliases, &mut effects.writes)?;
    }
    Ok(effects)
}

// Native fastRemoveAt swaps the last read into the removed slot. Match
// that order even when several diagnostics are attached to one variable.
fn remove_where(
    reads: &mut Vec<InstId>,
    mut predicate: impl FnMut(InstId) -> ResultIr<bool>,
) -> ResultIr<()> {
    let mut i = 0;
    while i < reads.len() {
        if predicate(reads[i])? {
            reads.swap_remove(i);
        } else {
            i += 1;
        }
    }
    Ok(())
}
fn no_prior_write(
    m: &IrModule,
    reach: &ReachabilityContext,
    writes: &[InstId],
    reads: &mut Vec<InstId>,
) -> ResultIr<()> {
    for &write in writes {
        remove_where(reads, |read| reach.is_inst_reachable(m, write, read))?;
    }
    Ok(())
}
fn boolean(m: &IrModule, id: Option<InstId>) -> ResultIr<Option<bool>> {
    let literal = m.match_through_attributed_type(id, |op| op == IrOp::BoolLit)?;
    Ok(match literal.map(|v| v.payload()) {
        Some(InstPayload::Integer(n)) => Some(*n != 0),
        _ => None,
    })
}

fn infeasible(m: &IrModule, block: InstId, pred: InstId) -> ResultIr<Option<InstId>> {
    let Some(term) = m.block_terminator(block)? else {
        return Ok(None);
    };
    let branch = m.require(term)?;
    if branch.op() != IrOp::IfElse {
        return Ok(None);
    }
    let Some(param) =
        m.match_id_through_attributed_type(branch.operand(0), |op| op == IrOp::Param)?
    else {
        return Ok(None);
    };
    if m.require(param)?.parent() != Some(block) {
        return Ok(None);
    }
    let Ok(index) = usize::try_from(get_param_index_in_block(m, param)?) else {
        return Ok(None);
    };
    let Some((_, v)) = branch_argument(m, pred, index)? else {
        return Ok(None);
    };
    Ok(boolean(m, Some(v))?.and_then(|truth| branch.operand(if truth { 2 } else { 1 })))
}

fn is_call_to(m: &IrModule, id: InstId, builtin: Builtin) -> ResultIr<bool> {
    let node = m.require(id)?;
    Ok(node.op() == IrOp::Call && get_builtin_func_enum(m, node.required_operand(0)?)? == builtin)
}
fn first_lane_read(m: &IrModule, id: InstId) -> ResultIr<bool> {
    if is_call_to(m, id, Builtin::WaveReadLaneFirst)? {
        return Ok(true);
    }
    let mut only = None;
    for edge in m.uses(id)? {
        if does_inst_only_depend_on_operand_types(m, edge.user)? {
            continue;
        }
        if only.replace(edge.user).is_some() {
            return Ok(false);
        }
    }
    match only {
        Some(call) => is_call_to(m, call, Builtin::WaveReadLaneFirst),
        None => Ok(false),
    }
}

// Test the destination before cutting off traversal at the boundary, so
// a write in the merge block itself cannot qualify as a guarded write.
fn reaches(m: &IrModule, start: InstId, target: InstId, stop: Option<&Set>) -> ResultIr<bool> {
    let mut visited = Set::from([start]);
    let mut work = vec![start];
    while let Some(block) = work.pop() {
        if block == target {
            return Ok(true);
        }
        if stop.is_some_and(|s| s.contains(&block)) {
            continue;
        }
        for succ in m.block_successors(block)?.flatten() {
            if visited.insert(succ) {
                work.push(succ);
            }
        }
    }
    Ok(false)
}

#[derive(Default)]
struct Election {
    guards: Vec<(InstId, InstId)>,
    dom: Option<DominatorTree>,
}
impl Election {
    fn new(m: &IrModule, func: InstId) -> ResultIr<Self> {
        let mut result = Self::default();
        for block in m.children(func)? {
            let Some(t) = m.block_terminator(block)? else {
                continue;
            };
            let node = m.require(t)?;
            if node.op() == IrOp::IfElse
                && let Some(test) = node.operand(0)
                && is_call_to(m, test, Builtin::WaveIsFirstLane)?
            {
                result
                    .guards
                    .push((node.required_operand(1)?, node.required_operand(3)?));
            }
        }
        if !result.guards.is_empty() {
            result.dom = compute_dominator_tree(m, func)?;
        }
        Ok(result)
    }
    fn remove_guarded(
        &self,
        m: &IrModule,
        boundaries: &Set,
        reads: &mut Vec<InstId>,
    ) -> ResultIr<()> {
        for &(yes, merge) in &self.guards {
            if !reaches(m, yes, merge, None)? || reaches(m, yes, merge, Some(boundaries))? {
                continue;
            }
            let dom = self.dom.as_ref().ok_or(IrError::InvalidControlFlow)?;
            remove_where(reads, |read| {
                Ok(block_of(m, read)?.is_some_and(|b| dom.dominates(merge, b))
                    && first_lane_read(m, read)?)
            })?;
        }
        Ok(())
    }
}

fn loop_exits(m: &IrModule, func: InstId, boundaries: &Set) -> ResultIr<Set> {
    let mut exits = Set::new();
    for block in m.children(func)? {
        let Some(term) = m.block_terminator(block)? else {
            continue;
        };
        let node = m.require(term)?;
        if node.op() != IrOp::Loop {
            continue;
        }
        let exit = node.required_operand(1)?;
        let mut visited = Set::from([exit]);
        let mut work: Vec<_> = node.operand(0).into_iter().collect();
        while let Some(current) = work.pop() {
            if !visited.insert(current) {
                continue;
            }
            if boundaries.contains(&current) {
                exits.insert(exit);
                break;
            }
            work.extend(m.block_successors(current)?.flatten());
        }
    }
    Ok(exits)
}
fn reachable_before_assignment(
    m: &IrModule,
    func: InstId,
    boundaries: &Set,
    exits: &Set,
) -> ResultIr<Set> {
    let mut reached = Set::new();
    let mut seen = HashSet::new();
    let mut work = Vec::new();
    if let Some(entry) = m.children(func)?.next() {
        work.push((None, entry));
    }
    // Record incoming edges separately. Each can feed a different literal
    // into a branch condition that is a parameter of the destination.
    while let Some((pred, block)) = work.pop() {
        if exits.contains(&block) || !seen.insert((pred, block)) {
            continue;
        }
        reached.insert(block);
        if boundaries.contains(&block) {
            continue;
        }
        let skip = match pred {
            Some(pred) => infeasible(m, block, pred)?,
            None => None,
        };
        for succ in m.block_successors(block)?.flatten() {
            if Some(succ) != skip {
                work.push((Some(block), succ));
            }
        }
    }
    Ok(reached)
}

struct Analysis<'a> {
    m: &'a IrModule,
    func: InstId,
    reach: ReachabilityContext,
    election: Election,
}
struct ReadSets {
    definite: Vec<InstId>,
    possible: Vec<InstId>,
}
impl Analysis<'_> {
    fn read_sets(
        &self,
        effects: &Effects,
        definite_writes: Option<&[InstId]>,
    ) -> ResultIr<ReadSets> {
        let m = self.m;
        let mut definite = effects.reads.clone();
        no_prior_write(m, &self.reach, &effects.writes, &mut definite)?;
        let mut possible = Vec::new();
        if effects.writes.is_empty() || effects.reads.is_empty() {
            return Ok(ReadSets { definite, possible });
        }
        let mut blocks = Set::new();
        let mut instructions = Set::new();
        // Generated resource locals have explicit propagation boundaries.
        // The module warning pass treats every possible write as a boundary.
        for &boundary in definite_writes.unwrap_or(&effects.writes) {
            if let Some(block) = block_of(m, boundary)? {
                blocks.insert(block);
                instructions.insert(boundary);
            }
        }
        possible.clone_from(&effects.reads);
        self.election.remove_guarded(m, &blocks, &mut possible)?;
        if !possible.is_empty() {
            let exits = if definite_writes.is_some() {
                Set::new()
            } else {
                loop_exits(m, self.func, &blocks)?
            };
            let reached = reachable_before_assignment(m, self.func, &blocks, &exits)?;
            remove_where(&mut possible, |read| {
                let Some(block) = block_of(m, read)? else {
                    return Ok(true);
                };
                if !reached.contains(&block) {
                    return Ok(true);
                }
                Ok(blocks.contains(&block)
                    && m.children(block)?
                        .take_while(|&id| id != read)
                        .any(|id| instructions.contains(&id)))
            })?;
            let already: Set = definite.iter().copied().collect();
            remove_where(&mut possible, |id| Ok(already.contains(&id)))?;
        }
        Ok(ReadSets { definite, possible })
    }
}

fn name(m: &IrModule, id: Option<InstId>) -> ResultIr<Vec<u8>> {
    let mut bytes = Vec::new();
    m.append_diagnostic_arg(id, &mut bytes)?;
    Ok(bytes)
}

fn report(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    inst: InstId,
    ty: Option<InstId>,
    sets: ReadSets,
) -> Checked {
    if sets.definite.is_empty() && sets.possible.is_empty() {
        return Ok(());
    }
    let named = has(m, inst, IrOp::NameHintDecoration)?
        || m.find_decoration_matching(inst, |op| {
            op.is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
        })?
        .is_some();
    let (field, label, definite, possible): (_, _, &[u8], &[u8]) = if named {
        (
            "varName",
            name(m, Some(inst))?,
            b"usingUninitializedVariable",
            b"possiblyUsingUninitializedVariable",
        )
    } else {
        (
            "typeName",
            name(m, ty)?,
            b"usingUninitializedValue",
            b"possiblyUsingUninitializedValue",
        )
    };
    for (diag, sites) in [(definite, sets.definite), (possible, sets.possible)] {
        for site in sites {
            emit_generated(
                sink,
                diag,
                &[
                    (field, Value::Bytes(&label)),
                    ("location", Value::Location(m.require(site)?.source_loc)),
                ],
            )?;
        }
    }
    Ok(())
}

fn returned(m: &IrModule, id: InstId) -> ResultIr<bool> {
    let mut work = vec![id];
    let mut seen = Set::new();
    while let Some(value) = work.pop() {
        if !seen.insert(value) {
            continue;
        }
        for edge in m.uses(value)? {
            match m.require(edge.user)?.op() {
                IrOp::Return => return Ok(true),
                IrOp::Load => work.push(edge.user),
                _ => (),
            }
        }
    }
    Ok(false)
}

impl Analysis<'_> {
    fn fields_at_exit(&self, ret: InstId, ty: InstId) -> ResultIr<Vec<Option<InstId>>> {
        let m = self.m;
        let Some(mut origin) = m.require(ret)?.operand(0) else {
            return Ok(Vec::new());
        };
        while m.require(origin)?.op() == IrOp::Load {
            origin = arg(m, origin, 0)?;
        }
        if !uninitialized(m, origin)? {
            return Ok(Vec::new());
        }
        for edge in m.uses(origin)? {
            if matches!(classify(m, edge)?, Access::Write(_)) {
                return Ok(Vec::new());
            }
        }
        let mut used = HashSet::new();
        for edge in m.uses(origin)? {
            let field = edge.user;
            if m.require(field)?.op() != IrOp::FieldAddress {
                continue;
            }
            for write in collect(m, field, false)?.writes {
                if self.reach.is_inst_reachable(m, write, ret)? {
                    used.insert(
                        m.match_id_through_attributed_type(m.require(field)?.operand(1), |op| {
                            op == IrOp::StructKey
                        })?,
                    );
                    break;
                }
            }
        }
        let mut missing = Vec::new();
        for field in struct_fields(m, ty)? {
            let (field, field_ty) = field?;
            if can_ignore(m, field_ty)? {
                continue;
            }
            let key = m.require(field)?.checked_operand(0)?;
            if !used.contains(&key) {
                missing.push(key);
            }
        }
        Ok(missing)
    }
    fn constructor(&self, sink: &mut DiagnosticSink, decor: InstId) -> Checked {
        let m = self.m;
        let Some(ty) = m
            .match_id_through_attributed_type(m.function_result_type(self.func)?, |op| {
                op == IrOp::StructType
            })?
        else {
            return Ok(());
        };
        let synthesized =
            boolean(m, m.require(decor)?.operand(0))?.ok_or(IrError::InvalidPayload)?;
        if synthesized && !m.inst_has_uses(self.func)? {
            return Ok(());
        }
        for block in m.children(self.func)? {
            for ret in m.children(block)? {
                if m.require(ret)?.op() != IrOp::Return {
                    continue;
                }
                for key in self.fields_at_exit(ret, ty)? {
                    let field = name(m, key)?;
                    if synthesized {
                        let mut loc = m.require(key.ok_or(IrError::InvalidOperand)?)?.source_loc;
                        if !loc.is_valid() {
                            loc = m.require(ty)?.source_loc;
                        }
                        if !loc.is_valid() {
                            loc = m.require(self.func)?.source_loc;
                        }
                        emit_generated(
                            sink,
                            b"fieldNotDefaultInitialized",
                            &[
                                ("typeName", Value::Bytes(&name(m, Some(ty))?)),
                                ("fieldName", Value::Bytes(&field)),
                                ("location", Value::Location(loc)),
                            ],
                        )?;
                    } else {
                        emit_generated(
                            sink,
                            b"constructorUninitializedField",
                            &[
                                ("fieldName", Value::Bytes(&field)),
                                ("location", Value::Location(m.require(ret)?.source_loc)),
                            ],
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
    fn out_parameter(&self, sink: &mut DiagnosticSink, p: InstId) -> Checked {
        let m = self.m;
        let Effects {
            mut reads,
            mut writes,
        } = collect(m, p, true)?;
        for block in m.children(self.func)? {
            for id in m.children(block)? {
                if m.require(id)?.op() == IrOp::GenericAsm {
                    writes.push(id);
                }
            }
            if let Some(term) = m.block_terminator(block)?
                && m.require(term)?.op() == IrOp::Return
            {
                reads.push(term);
            }
        }
        no_prior_write(m, &self.reach, &writes, &mut reads)?;
        for site in reads {
            let node = m.require(site)?;
            let diag: &[u8] = if node
                .op()
                .is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
            {
                b"returningWithUninitializedOut"
            } else {
                b"usingUninitializedOut"
            };
            emit_generated(
                sink,
                diag,
                &[
                    ("paramName", Value::Bytes(&name(m, Some(p))?)),
                    ("location", Value::Location(node.source_loc)),
                ],
            )?;
        }
        Ok(())
    }
}

fn check_function(m: &IrModule, func: InstId, sink: &mut DiagnosticSink) -> Checked {
    let Some(entry) = m.children(func)?.next() else {
        return Ok(());
    };
    let analysis = Analysis {
        m,
        func,
        reach: ReachabilityContext::new(m, func)?,
        election: Election::new(m, func)?,
    };
    let constructor = m.find_decoration(func, IrOp::ConstructorDecoration)?;
    let stage = m
        .entry_point_profile(func)?
        .map_or(Stage::Unknown, |p| p.stage());
    let unmodifying = if let Some(decor) = m.find_decoration(func, IrOp::IntrinsicOpDecoration)? {
        IrOp::from_raw(m.int_value(arg(m, decor, 0)?)? as i32) == IrOp::Unmodified
    } else {
        false
    };
    if !unmodifying {
        for (index, p) in m.block_params(entry)?.enumerate() {
            if matches!(parameter_check(m, p, stage, index)?, Check::Out) {
                analysis.out_parameter(sink, p)?;
            }
        }
    }
    for block in m.children(func)? {
        for id in m.children(block)? {
            if !uninitialized(m, id)? || constructor.is_some() && returned(m, id)? {
                continue;
            }
            let ty = m.require(id)?.full_type();
            if can_ignore(m, ty)? {
                continue;
            }
            let sets = analysis.read_sets(&collect(m, id, true)?, None)?;
            report(m, sink, id, ty, sets)?;
        }
    }
    if let Some(decor) = constructor {
        analysis.constructor(sink, decor)?;
    }
    Ok(())
}

fn check_global(b: &mut IrBuilder<'_>, variable: InstId, sink: &mut DiagnosticSink) -> Checked {
    let m = b.module();
    if can_ignore(m, m.require(variable)?.full_type())?
        || has(m, variable, IrOp::SemanticDecoration)?
        || has(m, variable, IrOp::GlobalInputDecoration)?
        || has(m, variable, IrOp::VulkanHitAttributesDecoration)?
        || (has(m, variable, IrOp::ExternCppDecoration)?
            && (has(m, variable, IrOp::ExportDecoration)?
                || has(m, variable, IrOp::HLSLExportDecoration)?
                || has(m, variable, IrOp::PublicDecoration)?))
    {
        return Ok(());
    }
    for child in m.children(variable)? {
        if m.require(child)?.op() == IrOp::Block {
            return Ok(());
        }
    }
    let mut reads = Vec::new();
    let mut written = false;
    'aliases: for alias in aliases(m, variable)? {
        for edge in m.uses(alias)? {
            match classify(m, edge)? {
                Access::Write(_) => {
                    written = true;
                    break 'aliases;
                }
                Access::Read => reads.push(edge.user),
                Access::Ignored => (),
            }
        }
    }
    if written {
        if has(m, variable, IrOp::FileOrNamespaceScopeMutableVarDecoration)? {
            b.add_decoration(
                variable,
                IrOp::UninitializedGlobalCheckFoundPossibleWriteDecoration,
                &[],
            )?;
        }
        return Ok(());
    }
    for read in reads {
        emit_generated(
            sink,
            b"usingUninitializedGlobalVariable",
            &[
                ("varName", Value::Bytes(&name(m, Some(variable))?)),
                ("location", Value::Location(m.require(read)?.source_loc)),
            ],
        )?;
    }
    Ok(())
}

/// Access through a single pointer operand of a generated resource local.
/// A propagation boundary fully initializes the local or cannot return.
#[derive(Clone, Copy, Debug)]
pub struct GeneratedResourceLocalUseEffect {
    pub pointer_use: UseId,
    pub reads_value: bool,
    pub may_write_value: bool,
    pub stops_uninitialized_state_propagation: bool,
}

/// Each runtime access must have exactly one record per pointer operand.
/// No effects are inferred, even for a loop that may execute zero times.
pub fn check_for_using_uninitialized_generated_resource_local(
    m: &IrModule,
    func: InstId,
    variable: InstId,
    effects: &[GeneratedResourceLocalUseEffect],
    sink: &mut DiagnosticSink,
) -> Checked {
    if m.require(func)?.op() != IrOp::Func
        || m.require(variable)?.op() != IrOp::Var
        || !is_child_inst_of(m, variable, func)?
        || m.parent_func(variable)? != Some(func)
    {
        return Err(IrError::InvalidInstruction.into());
    }
    let mut seen = HashSet::new();
    let mut reads = IndexSet::new();
    let mut writes = IndexSet::new();
    let mut boundaries = IndexSet::new();
    for effect in effects {
        let edge = effect.pointer_use;
        let user = edge.user;
        let addr = m.used_value(edge)?.ok_or(IrError::InvalidOperand)?;
        if !seen.insert(edge)
            || m.parent_func(user)? != Some(func)
            || block_of(m, user)?.is_none()
            || (addr != variable && m.parent_func(addr)? != Some(func))
            || !is_pointer(m, m.unwrap_attributed_type(m.data_type(addr)?)?)?
            || !(effect.reads_value
                || effect.may_write_value
                || effect.stops_uninitialized_state_propagation)
        {
            return Err(IrError::InvalidOperand.into());
        }
        if effect.reads_value {
            reads.insert(user);
        }
        if effect.may_write_value || effect.stops_uninitialized_state_propagation {
            writes.insert(user);
        }
        if effect.stops_uninitialized_state_propagation {
            boundaries.insert(user);
        }
    }
    let collected = Effects {
        reads: reads.into_iter().collect(),
        writes: writes.into_iter().collect(),
    };
    let analysis = Analysis {
        m,
        func,
        reach: ReachabilityContext::new(m, func)?,
        election: Election::default(),
    };
    let boundaries: Vec<_> = boundaries.into_iter().collect();
    let sets = analysis.read_sets(&collected, Some(&boundaries))?;
    let ptr = m.data_type(variable)?.ok_or(IrError::InvalidPayload)?;
    report(m, sink, variable, m.require(ptr)?.checked_operand(0)?, sets)
}

/// Diagnose uses throughout the module, recording inconclusive writes
/// on mutable globals for subsequent resource-global legalization.
pub fn check_for_using_uninitialized_values(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Checked {
    IrBuilder::new(m).transact_result(|b| {
        let globals: Vec<_> = b.module().children(b.module().root())?.collect();
        for id in globals {
            let m = b.module();
            match m.require(id)?.op() {
                IrOp::Func => check_function(m, id, sink)?,
                IrOp::Generic => {
                    if let Some(func) = m
                        .match_id_through_attributed_type(m.generic_return_value(id)?, |op| {
                            op == IrOp::Func
                        })?
                    {
                        check_function(m, func, sink)?;
                    }
                }
                IrOp::GlobalVar => check_global(b, id, sink)?,
                _ => (),
            }
        }
        Ok(())
    })
}
