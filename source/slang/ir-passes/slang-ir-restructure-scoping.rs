// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-restructure-scoping.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    ir_restructure::{RegionId, RegionKind, RegionTree},
    ir_util::get_block,
};

fn first_region(
    m: &IrModule,
    tree: &RegionTree,
    id: Option<InstId>,
) -> Result<Option<RegionId>, IrError> {
    Ok(get_block(m, id)?.and_then(|block| tree.map_block_to_region.get(&block).copied()))
}

fn block_of(tree: &RegionTree, id: RegionId) -> InstId {
    let RegionKind::Simple { block, .. } = tree.region(id).kind else {
        unreachable!()
    };
    block
}

fn common_ancestor(
    tree: &RegionTree,
    left: RegionId,
    right: RegionId,
) -> Result<RegionId, IrError> {
    let mut left = tree.ancestors(left);
    let mut right = tree.ancestors(right);
    let a = left.clone().count();
    let b = right.clone().count();
    for _ in b..a {
        left.next();
    }
    for _ in a..b {
        right.next();
    }
    for (a, b) in left.zip(right) {
        if a == b && matches!(tree.region(a).kind, RegionKind::Simple { .. }) {
            return Ok(a);
        }
    }
    Err(IrError::InvalidControlFlow)
}

pub fn get_default_init_val(b: &mut IrBuilder<'_>, ty: InstId) -> Result<Option<InstId>, IrError> {
    Ok(Some(match b.module().require(ty)?.op() {
        IrOp::BoolType => b.get_bool_value(false)?,
        IrOp::IntType | IrOp::UIntType | IrOp::UInt64Type => b.get_int_value(ty, 0)?,
        IrOp::HalfType | IrOp::FloatType | IrOp::DoubleType => b.get_float_value(ty, 0.0)?,
        _ => return Ok(None),
    }))
}

pub fn default_initialize_var(
    b: &mut IrBuilder<'_>,
    var: InstId,
    ty: InstId,
) -> Result<(), IrError> {
    if let Some(value) = get_default_init_val(b, ty)? {
        b.emit_store(var, value)?;
    }
    Ok(())
}

fn repair_definition(
    b: &mut IrBuilder<'_>,
    tree: &RegionTree,
    def: InstId,
    region: RegionId,
    folded: bool,
) -> Result<bool, IrError> {
    let block = block_of(tree, region);
    let mut insert = region;
    let mut tmp = None;
    let mut copied = false;
    b.traverse_uses(def, |b, edge| {
        let m = b.module();
        let user = edge.user;
        if m.require(user)?.parent() == Some(block) {
            return Ok(());
        }
        let Some(usage) = first_region(m, tree, Some(user))? else {
            return Ok(());
        };
        if tree.is_descendent_of_block(usage, block) {
            return Ok(());
        }
        if folded {
            // An inline expression is legal wherever all its operands are
            // visible. Duplicate it only when hoisting cannot achieve this.
            let location = m.hoist_location(def)?;
            b.insert_with_undo(def, location)?;
            let m = b.module();
            let Some(hoisted) = m
                .match_id_through_attributed_type(m.require(def)?.parent(), |op| {
                    op.main_op() == IrOp::Block
                })?
            else {
                return Ok(());
            };
            if m.require(hoisted)?.parent() != Some(tree.ir_code)
                || tree.is_descendent_of_block(usage, hoisted)
            {
                return Ok(());
            }
            b.set_insert_location(InsertLocation::Before(user));
            let clone = clone_inst(&mut IrCloneEnv::default(), b, def)?;
            b.set_use_exact(edge, clone)?;
            copied = true;
            return Ok(());
        }
        let var = match tmp {
            Some(var) => var,
            None => {
                let var = if let Some(var) =
                    m.match_id_through_attributed_type(Some(def), |op| op.main_op() == IrOp::Var)?
                {
                    var
                } else {
                    let next = m.require(def)?.next().ok_or(IrError::InvalidInstruction)?;
                    let ty = m.data_type(def)?.ok_or(IrError::InvalidPayload)?;
                    b.set_insert_location(InsertLocation::Before(next));
                    let var = b.emit_var(ty, None)?;
                    b.emit_store(var, def)?;
                    var
                };
                tmp = Some(var);
                var
            }
        };
        let mut occurrence = Some(usage);
        while let Some(id) = occurrence {
            insert = common_ancestor(tree, insert, id)?;
            let RegionKind::Simple {
                next_for_same_block,
                ..
            } = tree.region(id).kind
            else {
                unreachable!()
            };
            occurrence = next_for_same_block;
        }
        if var != def {
            b.set_insert_location(InsertLocation::Before(user));
            let value = b.emit_load(var)?;
            b.set_use_exact(edge, Some(value))?;
        }
        Ok(())
    })?;
    if let Some(var) = tmp {
        let first = b
            .module()
            .first_ordinary_inst(block_of(tree, insert))?
            .ok_or(IrError::InvalidInstruction)?;
        b.insert_with_undo(var, InsertLocation::Before(first))?;
        let next = b
            .module()
            .require(var)?
            .next()
            .ok_or(IrError::InvalidInstruction)?;
        let ty = b.module().data_type(def)?.ok_or(IrError::InvalidPayload)?;
        b.set_insert_location(InsertLocation::Before(next));
        default_initialize_var(b, var, ty)?;
    }
    Ok(copied)
}

// A copied expression adds uses to its operands. Revisit them in operand
// order and consult the emitter again, since a formerly single-use value
// may no longer be folded.
fn repair(
    b: &mut IrBuilder<'_>,
    tree: &RegionTree,
    id: InstId,
    region: RegionId,
    fold: &mut impl FnMut(&IrModule, InstId) -> bool,
) -> Result<(), IrError> {
    enum Task {
        Visit(InstId, RegionId),
        Operand(InstId, usize),
    }
    let mut work = vec![Task::Visit(id, region)];
    while let Some(task) = work.pop() {
        match task {
            Task::Visit(def, parent) => {
                if b.module().require(def)?.op() == IrOp::Param {
                    continue;
                }
                let folded = fold(b.module(), def);
                if b.with_fresh_context(|b| repair_definition(b, tree, def, parent, folded))? {
                    work.push(Task::Operand(def, 0));
                }
            }
            Task::Operand(def, index) => {
                let m = b.module();
                let inst = m.require(def)?;
                if index >= inst.operand_count() as usize {
                    continue;
                }
                work.push(Task::Operand(def, index + 1));
                if let Some(value) = inst.checked_operand(index)?
                    && let Some(region) = first_region(m, tree, Some(value))?
                {
                    work.push(Task::Visit(value, region));
                }
            }
        }
    }
    Ok(())
}

/// Repair values whose dominance in IR does not imply lexical visibility
/// in the emitted region tree. The callback sees the evolving use lists.
pub fn fix_value_scoping(
    m: &mut IrModule,
    tree: &RegionTree,
    mut should_fold_inst: impl FnMut(&IrModule, InstId) -> bool,
) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let blocks = b.module().children(tree.ir_code)?.collect::<Vec<_>>();
        for block in blocks {
            let Some(&region) = tree.map_block_to_region.get(&block) else {
                continue;
            };
            let mut next = b.module().first_ordinary_inst(block)?;
            while let Some(inst) = next {
                next = b.module().require(inst)?.next();
                repair(b, tree, inst, region, &mut should_fold_inst)?;
            }
        }
        Ok(())
    })
}
