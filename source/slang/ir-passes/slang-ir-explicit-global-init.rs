// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-explicit-global-init.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    artifact_desc_util::{ArtifactDesc, ArtifactStyle},
    capability::CapabilitySet,
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule,
        SideEffectAnalysisOptions, UseId, UseSlot,
    },
    ir_insts_info::IrOp,
    ir_util::{
        does_op_produce_resource_content_address, does_op_read_resource_contents,
        does_user_result_transfer_storage_access_from_use, get_global_var_value_type,
        get_param_index_in_block, has_generic_assembly_implementation, is_debug_info_inst,
        is_pointer_to_immutable_location,
        is_resource_global_candidate_for_per_invocation_replacement,
        is_resource_value_or_array_type_supported_for_per_invocation_replacement,
        is_shader_or_cuda_kernel_entry_point,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_text_util::compile_target as t,
};
use std::collections::HashSet;

fn required_by_target(m: &IrModule, global: InstId, target: i32) -> Result<bool, IrError> {
    if ArtifactDesc::for_compile_target(target).style != ArtifactStyle::Kernel {
        return Ok(false);
    }
    if !matches!(
        target,
        t::HLSL | t::DXBC | t::DXBC_ASM | t::DXIL | t::DXIL_ASM
    ) {
        return Ok(true);
    }
    let ty = get_global_var_value_type(m, global)?;
    Ok(m.match_through_attributed_type(Some(ty), |op| {
        matches!(op.main_op(), IrOp::ArrayType | IrOp::CoopVectorType)
    })?
    .is_some())
}

// A back edge can execute indefinitely. Only reachable, acyclic paths ending
// in a return constitute a proof that moving the computation is safe.
fn returning_blocks(m: &IrModule, code: InstId) -> Result<Option<HashSet<InstId>>, IrError> {
    let Some(entry) = m.children(code)?.next() else {
        return Ok(None);
    };
    let mut active = HashSet::new();
    let mut proven = HashSet::new();
    let mut stack = vec![(entry, false)];
    while let Some((block, finish)) = stack.pop() {
        if finish {
            active.remove(&block);
            proven.insert(block);
            continue;
        }
        if proven.contains(&block) {
            continue;
        }
        if !active.insert(block) {
            return Ok(None);
        }
        let successors = m.block_successors(block)?;
        if successors.len() == 0
            && m.match_through_attributed_type(m.block_terminator(block)?, |op| {
                op.main_op() == IrOp::Return
            })?
            .is_none()
        {
            return Ok(None);
        }
        stack.push((block, true));
        for successor in successors.rev() {
            stack.push((successor.ok_or(IrError::InvalidOperand)?, false));
        }
    }
    Ok(Some(proven))
}

#[derive(Clone, Copy)]
struct Provenance {
    local: bool,
    mutable: bool,
    resource: bool,
    explicit_group: bool,
}

impl Provenance {
    const LOCAL: Self = Self {
        local: true,
        mutable: false,
        resource: false,
        explicit_group: false,
    };
    const UNKNOWN: Self = Self {
        local: false,
        mutable: true,
        resource: false,
        explicit_group: false,
    };
    fn merge(&mut self, other: Self) {
        self.local &= other.local;
        self.mutable |= other.mutable;
        self.resource |= other.resource;
        self.explicit_group |= other.explicit_group;
    }
}

fn provenance(m: &IrModule, address: InstId) -> Result<Provenance, IrError> {
    let mut result = Provenance::LOCAL;
    let mut visited = HashSet::new();
    let mut work = vec![address];
    while let Some(id) = work.pop() {
        let Some(ty) = m.unwrap_attributed_type(m.data_type(id)?)? else {
            result.merge(Provenance::UNKNOWN);
            continue;
        };
        let ty = m.require(ty)?;
        let op = ty.op();
        let group = op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType);
        let storage = op.main_op() == IrOp::GLSLShaderStorageBufferType
            || op.is_in(
                IrOp::FirstHLSLStructuredBufferTypeBase,
                IrOp::LastHLSLStructuredBufferTypeBase,
            );
        if !group && !storage && !op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase) {
            result.merge(Provenance::UNKNOWN);
            continue;
        }
        if !visited.insert(id) {
            continue;
        }
        let node = m.require(id)?;
        let op = node.op();
        if op.main_op() == IrOp::Var {
            continue;
        }
        if op.main_op() == IrOp::GlobalVar {
            result.merge(Provenance::UNKNOWN);
            continue;
        }
        if storage || group || does_op_produce_resource_content_address(op) {
            let explicit = group
                && !storage
                && match ty.checked_operand(0)? {
                    Some(element) => m
                        .find_decoration_matching(element, |op| {
                            op.main_op() == IrOp::SynthesizedParameterGroupDecoration
                        })?
                        .is_none(),
                    None => true,
                };
            result.merge(Provenance {
                local: false,
                mutable: !is_pointer_to_immutable_location(m, id)?,
                resource: storage || !group,
                explicit_group: explicit,
            });
            continue;
        }
        if op.main_op() == IrOp::GlobalConstant {
            if let Some(value) = node.operands().next().flatten() {
                work.push(value);
            } else {
                result.merge(Provenance::UNKNOWN);
            }
            continue;
        }
        if op.main_op() == IrOp::Param {
            let Some(bb) = m.match_id_through_attributed_type(node.parent(), |op| {
                op.main_op() == IrOp::Block
            })?
            else {
                result.merge(Provenance::UNKNOWN);
                continue;
            };
            let Some(code) = m.match_id_through_attributed_type(m.require(bb)?.parent(), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })?
            else {
                result.merge(Provenance::UNKNOWN);
                continue;
            };
            let index = get_param_index_in_block(m, id)?;
            if m.children(code)?.next() == Some(bb) || index < 0 {
                result.merge(Provenance::UNKNOWN);
                continue;
            }
            let mut any = false;
            for pred in m.block_predecessors(bb)? {
                any = true;
                let term = m.block_terminator(pred?.ok_or(IrError::InvalidOperand)?)?;
                let Some(branch) = m.match_id_through_attributed_type(term, |op| {
                    op.is_in(
                        IrOp::FirstUnconditionalBranch,
                        IrOp::LastUnconditionalBranch,
                    )
                })?
                else {
                    result.merge(Provenance::UNKNOWN);
                    break;
                };
                let Some(value) = m.branch_arguments(branch)?.nth(index as usize).flatten() else {
                    result.merge(Provenance::UNKNOWN);
                    break;
                };
                work.push(value);
            }
            if !any {
                result.merge(Provenance::UNKNOWN);
            }
            continue;
        }
        if node.operand_count() != 0
            && does_user_result_transfer_storage_access_from_use(
                m,
                UseId {
                    user: id,
                    slot: UseSlot::Operand(0),
                },
            )?
        {
            work.push(node.required_operand(0)?);
        } else if op.main_op() == IrOp::Select {
            for operand in node.operands().skip(1) {
                work.push(operand.ok_or(IrError::InvalidOperand)?);
            }
        } else {
            result.merge(Provenance::UNKNOWN);
        }
    }
    Ok(result)
}

// Walk callees in source order and only memoize them after proving their
// reachable bodies. An active function reached again is a recursive call.
fn safe_to_move(m: &mut IrModule, global: InstId, caps: &CapabilitySet) -> Result<bool, IrError> {
    enum Task {
        Enter(InstId),
        Check(InstId),
        Finish(InstId),
    }
    let mut work = vec![Task::Enter(global)];
    let mut active = HashSet::new();
    let mut proven = HashSet::new();
    while let Some(task) = work.pop() {
        let id = match task {
            Task::Enter(code) => {
                if proven.contains(&code) {
                    continue;
                }
                if !active.insert(code) {
                    return Ok(false);
                }
                let Some(reachable) = returning_blocks(m, code)? else {
                    return Ok(false);
                };
                work.push(Task::Finish(code));
                let start = work.len();
                for block in m.children(code)? {
                    if !reachable.contains(&block) {
                        continue;
                    }
                    let term = m.block_terminator(block)?;
                    let mut cursor = m.first_ordinary_inst(block)?;
                    while let Some(inst) = cursor {
                        if Some(inst) == term {
                            break;
                        }
                        work.push(Task::Check(inst));
                        cursor = m.require(inst)?.next();
                    }
                }
                work[start..].reverse();
                continue;
            }
            Task::Finish(code) => {
                active.remove(&code);
                proven.insert(code);
                continue;
            }
            Task::Check(id) => id,
        };
        let node = m.require(id)?;
        if let Some(load) = m.match_through_attributed_type(Some(id), |op| {
            matches!(op.main_op(), IrOp::Load | IrOp::AtomicLoad)
        })? && let Some(address) = load.checked_operand(0)?
        {
            let origin = provenance(m, address)?;
            if origin.mutable
                || origin.resource
                || origin.explicit_group
                    && !is_resource_value_or_array_type_supported_for_per_invocation_replacement(
                        m,
                        m.data_type(id)?,
                    )?
            {
                return Ok(false);
            }
        }
        if is_debug_info_inst(m, id)? {
            continue;
        }
        if does_op_read_resource_contents(node.op()) {
            return Ok(false);
        }
        if let Some(call) =
            m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
        {
            let callee = m.get_resolved_inst_for_decorations(call.checked_operand(0)?, false)?;
            let Some(func) =
                m.match_id_through_attributed_type(callee, |op| op.main_op() == IrOp::Func)?
            else {
                return Ok(false);
            };
            if m.children(func)?.next().is_none()
                || m.find_best_target_intrinsic_decoration(func, caps)?
                    .is_some()
                || has_generic_assembly_implementation(m, func)?
            {
                return Ok(false);
            }
            work.push(Task::Enter(func));
            continue;
        }
        if m.might_have_side_effects(id, SideEffectAnalysisOptions::None, None)? {
            let Some(store) = m.match_through_attributed_type(Some(id), |op| {
                matches!(op.main_op(), IrOp::Store | IrOp::SwizzledStore)
            })?
            else {
                return Ok(false);
            };
            if !provenance(m, store.required_operand(0)?)?.local {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn return_only(m: &IrModule, func: InstId) -> Result<Option<InstId>, IrError> {
    let mut blocks = m.children(func)?;
    let Some(block) = blocks.next() else {
        return Ok(None);
    };
    if blocks.next().is_some() {
        return Ok(None);
    }
    let Some(ret) = m.match_id_through_attributed_type(m.first_ordinary_inst(block)?, |op| {
        op.main_op() == IrOp::Return
    })?
    else {
        return Ok(None);
    };
    if Some(ret) != m.block_terminator(block)? {
        return Ok(None);
    }
    if let Some(value) = m.require(ret)?.operands().next().flatten()
        && m.require(value)?.parent() == Some(m.root())
    {
        return Ok(Some(value));
    }
    Ok(None)
}

fn extract_and_inject(b: &mut IrBuilder<'_>, selected: &[InstId]) -> Result<(), IrError> {
    let mut extracted = Vec::new();
    for &global in selected {
        b.set_insert_location(InsertLocation::Before(global));
        let ty = get_global_var_value_type(b.module(), global)?;
        let func = b.create_func()?;
        let sig = b.get_func_type(ty, &[], None)?;
        b.set_full_type(func, sig)?;
        let blocks = b.module().children(global)?.collect::<Vec<_>>();
        for block in blocks {
            b.insert_with_undo(block, InsertLocation::AtEnd(func))?;
        }
        extracted.push((global, func, ty));
    }
    let m = b.module();
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    for id in globals {
        let m = b.module();
        let Some(entry) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        if !is_shader_or_cuda_kernel_entry_point(m, entry)? {
            continue;
        }
        let Some(block) = m.children(entry)?.next() else {
            continue;
        };
        let first = m
            .first_ordinary_inst(block)?
            .ok_or(IrError::InvalidInstruction)?;
        b.set_insert_location(InsertLocation::Before(first));
        for &(global, func, ty) in &extracted {
            let value = match return_only(b.module(), func)? {
                Some(value) => value,
                None => b.emit_call(Some(ty), func, &[])?,
            };
            b.emit_store(global, value)?;
        }
    }
    Ok(())
}

/// Prove all selected resource initializers safe before moving any code.
/// Each defined shader entry point and CUDA kernel initializes the same
/// globals, in module order, before its first ordinary instruction.
pub fn move_global_var_initialization_to_entry_points(
    m: &mut IrModule,
    target: i32,
    caps: &CapabilitySet,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    let mut selected = Vec::new();
    let mut diagnosed = false;
    for id in globals {
        let Some(global) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::GlobalVar)?
        else {
            continue;
        };
        if m.children(global)?.next().is_none()
            || m.match_through_attributed_type(m.rate(global)?, |op| {
                op.main_op() == IrOp::ActualGlobalRate
            })?
            .is_some()
        {
            continue;
        }
        let resource = is_resource_global_candidate_for_per_invocation_replacement(m, global)?;
        if !resource && !required_by_target(m, global, target)? {
            continue;
        }
        selected.push(global);
        if resource && !safe_to_move(m, global, caps)? {
            let subject = m.diagnostic_subject(global)?;
            emit_generated(
                sink,
                b"cannotProveMutableResourceInitializerSafeToMove",
                &[
                    ("variable", DiagnosticValue::IrInst(&subject)),
                    (
                        "location",
                        DiagnosticValue::Location(m.require(global)?.source_loc),
                    ),
                ],
            )?;
            diagnosed = true;
        }
    }
    if !diagnosed {
        IrBuilder::new(m).transact(|b| extract_and_inject(b, &selected))?;
    }
    Ok(())
}
