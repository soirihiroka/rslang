// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-dce.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashSet;

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, SideEffectAnalysisOptions},
    ir_insts_info::IrOp,
    ir_util::{
        CalleeSideEffectCache, get_unit_poison_val, initialize_scratch_data_in, is_child_inst_of,
        is_first_block, is_struct_empty, phi_incoming_branches,
    },
};

pub struct IrDeadCodeEliminationOptions<'a> {
    pub keep_exports_alive: bool,
    pub keep_layouts_alive: bool,
    pub use_fast_analysis: bool,
    pub keep_global_params_alive: bool,
    /// Share only across passes that cannot make a pure callee impure. Clear before
    /// creating associations or removing ReadNone or NoSideEffect decorations.
    pub callee_side_effect_cache: Option<&'a mut CalleeSideEffectCache>,
}

impl Default for IrDeadCodeEliminationOptions<'_> {
    fn default() -> Self {
        Self {
            keep_exports_alive: false,
            keep_layouts_alive: false,
            use_fast_analysis: false,
            keep_global_params_alive: true,
            callee_side_effect_cache: None,
        }
    }
}

pub fn is_weak_reference_operand(op: IrOp, index: u32) -> bool {
    match op {
        IrOp::WeakUse | IrOp::CompilerDictionaryValue => true,
        IrOp::ReportCheckpointStore => index == 2,
        IrOp::Annotation => index == 0,
        IrOp::CompilerDictionaryEntry => index != 1,
        _ => false,
    }
}

pub fn should_inst_be_live_if_parent_is_live(
    module: &mut IrModule,
    id: InstId,
    options: &mut IrDeadCodeEliminationOptions<'_>,
) -> Result<bool, IrError> {
    let analysis = if options.use_fast_analysis {
        SideEffectAnalysisOptions::None
    } else {
        SideEffectAnalysisOptions::UseDominanceTree
    };
    if module.might_have_side_effects(
        id,
        analysis,
        options.callee_side_effect_cache.as_deref_mut(),
    )? || module
        .find_decoration(id, IrOp::KeepAliveDecoration)?
        .is_some()
        || (options.keep_exports_alive
            && module
                .find_decoration(id, IrOp::ExportDecoration)?
                .is_some())
        || (options.keep_layouts_alive
            && module
                .find_decoration_matching(id, |op| op.main_op() == IrOp::LayoutDecoration)?
                .is_some())
    {
        return Ok(true);
    }
    if let Some(block) =
        module.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Block)?
    {
        return Ok(module
            .match_through_attributed_type(block.prev(), |op| op.main_op() == IrOp::Block)?
            .is_none());
    }
    let inst = module.require(id)?;
    Ok(match inst.op() {
        IrOp::Param => is_first_block(module, inst.parent())?,
        IrOp::StructField | IrOp::WitnessTableEntry => true,
        IrOp::GlobalParam => options.keep_global_params_alive,
        _ => false,
    })
}

pub fn eliminate_dead_code(
    module: &mut IrModule,
    options: IrDeadCodeEliminationOptions<'_>,
) -> Result<bool, IrError> {
    let root = module.root();
    eliminate_dead_code_from(&mut IrBuilder::new(module), root, options)
}

pub fn eliminate_dead_code_from(
    builder: &mut IrBuilder<'_>,
    root: InstId,
    options: IrDeadCodeEliminationOptions<'_>,
) -> Result<bool, IrError> {
    let mut local = CalleeSideEffectCache::default();
    let mut options = IrDeadCodeEliminationOptions {
        callee_side_effect_cache: Some(options.callee_side_effect_cache.unwrap_or(&mut local)),
        ..options
    };
    builder.transact(|builder| {
        builder.invalidate_all_analysis();
        initialize_scratch_data_in(builder, root)?;
        // Retain one poison value across every iteration, including a subtree-only run.
        let poison = builder.with_fresh_context(get_unit_poison_val)?;
        let mut changed = false;
        let mut work = Vec::new();
        for epoch in 1..=u64::MAX {
            mark(builder, Some(root), epoch, &mut work)?;
            mark(builder, Some(poison), epoch, &mut work)?;
            while let Some(id) = work.pop() {
                if !is_child_inst_of(builder.module(), id, root)? {
                    continue;
                }
                let inst = builder.module().require(id)?;
                let (parent, ty, count, op) = (
                    inst.parent(),
                    inst.full_type(),
                    inst.operand_count(),
                    inst.op(),
                );
                mark(builder, parent, epoch, &mut work)?;
                mark(builder, ty, epoch, &mut work)?;
                for i in 0..count {
                    if !is_weak_reference_operand(op, i) {
                        let operand = builder.module().require(id)?.operand(i);
                        mark(builder, operand, epoch, &mut work)?;
                    }
                }
                let mut child = builder.module().require(id)?.first_decoration_or_child();
                while let Some(id) = child {
                    if should_inst_be_live_if_parent_is_live(
                        builder.module_mut(),
                        id,
                        &mut options,
                    )? {
                        mark(builder, Some(id), epoch, &mut work)?;
                    }
                    child = builder.module().require(id)?.next();
                }
            }
            let (removed, phi_removed) = eliminate_dead_insts(builder, root, poison, epoch)?;
            changed |= removed;
            if !phi_removed {
                return Ok(changed);
            }
        }
        Err(IrError::Capacity)
    })
}

fn mark(
    builder: &mut IrBuilder<'_>,
    id: Option<InstId>,
    epoch: u64,
    work: &mut Vec<InstId>,
) -> Result<(), IrError> {
    if let Some(id) = id
        && builder.module().require(id)?.scratch_data != epoch
    {
        builder.set_scratch_data(id, epoch)?;
        work.push(id);
    }
    Ok(())
}

fn eliminate_dead_insts(
    builder: &mut IrBuilder<'_>,
    root: InstId,
    poison: InstId,
    epoch: u64,
) -> Result<(bool, bool), IrError> {
    enum Step {
        Enter(InstId),
        Leave(InstId, usize),
    }
    let mut removed = 0;
    let mut deferred = Vec::new();
    let mut phi_removed = false;
    let mut pending = vec![Step::Enter(root)];
    while let Some(step) = pending.pop() {
        let id = match step {
            Step::Leave(id, count) => {
                if count != removed
                    && let Some(code) =
                        builder
                            .module()
                            .match_id_through_attributed_type(Some(id), |op| {
                                op.is_in(
                                    IrOp::FirstGlobalValueWithCode,
                                    IrOp::LastGlobalValueWithCode,
                                )
                            })?
                {
                    builder.module_mut().invalidate_analysis_for_inst(code);
                }
                continue;
            }
            Step::Enter(id) => id,
        };
        // A previous removal can also retire a cached annotation or a numbered set.
        let Some(inst) = builder.module().inst(id) else {
            continue;
        };
        if inst.scratch_data == epoch {
            pending.push(Step::Leave(id, removed));
            // Snapshot all siblings before a replacement can move one out of this scope.
            let mut child = inst.last_decoration_or_child();
            while let Some(id) = child {
                pending.push(Step::Enter(id));
                child = builder.module().require(id)?.prev();
            }
            continue;
        }
        let is_param = inst.op() == IrOp::Param;
        if inst.first_use().is_some() {
            let mut annotations = Vec::new();
            for edge in builder.module().uses(id)? {
                if let Some(annotation) = builder
                    .module()
                    .match_id_through_attributed_type(Some(edge.user), |op| {
                        op.main_op() == IrOp::Annotation
                    })?
                    && builder.module().require(annotation)?.operand(0) == Some(id)
                    && !annotations.contains(&annotation)
                {
                    annotations.push(annotation);
                }
            }
            if !annotations.is_empty() {
                builder.retire_siblings(&annotations)?;
            }
            builder.replace_uses(id, poison)?;
        }
        if is_param {
            let (index, branches) = phi_incoming_branches(builder.module(), id)?;
            builder.remove_branch_argument_from(&branches, index)?;
            phi_removed = true;
        }
        builder.detach_dead_subtree(id, &mut deferred)?;
        removed += 1;
    }
    // The native arena retains a detached descendant if a surviving weak edge
    // still points at it. Only dead subtree roots are replaced with poison.
    deferred.retain(|&id| {
        builder
            .module()
            .inst(id)
            .is_some_and(|inst| inst.first_use().is_none())
    });
    if !deferred.is_empty() {
        builder.retire_siblings(&deferred)?;
    }
    Ok((removed != 0, phi_removed))
}

fn has_pointer_type(module: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(module
        .match_through_attributed_type(module.data_type(id)?, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .is_some())
}

fn is_ptr_used(module: &IrModule, ptr: InstId) -> Result<bool, IrError> {
    let mut pending = vec![ptr];
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        for edge in module.uses(id)? {
            if module
                .match_through_attributed_type(Some(edge.user), |op| {
                    matches!(op.main_op(), IrOp::Load | IrOp::Call)
                })?
                .is_some()
            {
                return Ok(true);
            }
            if has_pointer_type(module, edge.user)? {
                pending.push(edge.user);
            }
        }
    }
    Ok(false)
}

fn is_field_used(module: &IrModule, key: InstId) -> Result<bool, IrError> {
    for edge in module.uses(key)? {
        if (has_pointer_type(module, edge.user)? && is_ptr_used(module, edge.user)?)
            || module
                .match_through_attributed_type(Some(edge.user), |op| {
                    op.main_op() == IrOp::FieldExtract
                })?
                .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn remove_stores_into_inst(builder: &mut IrBuilder<'_>, key: InstId) -> Result<bool, IrError> {
    let mut pending = vec![key];
    let mut visited = HashSet::new();
    let mut stores = Vec::new();
    let mut seen_stores = HashSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        for edge in builder.module().uses(id)? {
            if let Some(store) = builder
                .module()
                .match_id_through_attributed_type(Some(edge.user), |op| {
                    op.main_op() == IrOp::Store
                })?
                && builder.module().require(store)?.operand(0) == Some(id)
                && seen_stores.insert(store)
            {
                stores.push(store);
            }
            if let Some(next) = builder
                .module()
                .match_id_through_attributed_type(Some(edge.user), |op| {
                    matches!(op.main_op(), IrOp::FieldAddress | IrOp::GetElementPtr)
                })?
            {
                pending.push(next);
            }
        }
    }
    builder.retire_siblings(&stores)?;
    Ok(!stores.is_empty())
}

fn struct_fields(module: &IrModule, ty: InstId) -> Result<Vec<InstId>, IrError> {
    let mut fields = Vec::new();
    for child in module.children(ty)? {
        if let Some(field) = module
            .match_id_through_attributed_type(Some(child), |op| op.main_op() == IrOp::StructField)?
        {
            fields.push(field);
        }
    }
    Ok(fields)
}

fn trim_make_struct_operands(
    builder: &mut IrBuilder<'_>,
    ty: InstId,
    field: InstId,
) -> Result<bool, IrError> {
    let index = struct_fields(builder.module(), ty)?
        .iter()
        .position(|&id| id == field)
        .ok_or(IrError::InvalidOperand)?;
    let mut constructors = Vec::new();
    for edge in builder.module().uses(ty)? {
        if builder.module().require(edge.user)?.op() == IrOp::MakeStruct {
            constructors.push(edge.user);
        }
    }
    let mut changed = false;
    for &id in &constructors {
        let inst = builder.module().require(id)?;
        let ty = inst.full_type();
        let mut operands: Vec<_> = inst.operands().collect();
        if index < operands.len() {
            operands.remove(index);
            changed = true;
        }
        builder.set_insert_after(id)?;
        let new = builder.emit_make_struct(ty, &operands)?;
        builder.replace_uses(id, new)?;
    }
    builder.retire_siblings(&constructors)?;
    Ok(changed)
}

fn trim_optimizable_type(builder: &mut IrBuilder<'_>, ty: InstId) -> Result<bool, IrError> {
    let mut removed = Vec::new();
    for field in struct_fields(builder.module(), ty)? {
        let module = builder.module();
        let inst = module.require(field)?;
        let field_type = inst.operand(1);
        if module
            .match_through_attributed_type(field_type, |op| op.main_op() == IrOp::VoidType)?
            .is_some()
            || is_struct_empty(module, field_type)?
        {
            continue;
        }
        if !is_field_used(module, inst.required_operand(0)?)? {
            removed.push(field);
        }
    }
    for &field in &removed {
        let key = builder.module().require(field)?.required_operand(0)?;
        remove_stores_into_inst(builder, key)?;
        trim_make_struct_operands(builder, ty, field)?;
        builder.insert_with_undo(field, InsertLocation::Detached)?;
    }
    builder.retire_siblings(&removed)?;
    Ok(!removed.is_empty())
}

pub fn trim_optimizable_types(module: &mut IrModule) -> Result<bool, IrError> {
    let globals: Vec<_> = module.children(module.root())?.collect();
    IrBuilder::new(module).transact(|builder| {
        let mut changed = false;
        for id in globals {
            if let Some(ty) = builder
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::StructType)?
                && builder
                    .module()
                    .find_decoration_matching(ty, |op| {
                        op.main_op() == IrOp::OptimizableTypeDecoration
                    })?
                    .is_some()
            {
                changed |= trim_optimizable_type(builder, ty)?;
            }
        }
        Ok(changed)
    })
}
