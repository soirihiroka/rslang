// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-loop-inversion.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_clone::{IrCloneEnv, clone_decoration_from, clone_inst},
    ir_dominators::compute_dominator_tree,
    ir_insts_info::IrOp,
    ir_util::over_all_blocks,
};

fn marker(op: IrOp) -> bool {
    matches!(op, IrOp::DebugLine | IrOp::DebugScope | IrOp::DebugNoScope)
}

fn trivial_exit(m: &IrModule, exit: InstId, arm: InstId) -> Result<bool, IrError> {
    if arm == exit {
        return Ok(true);
    }
    let mut next = m.first_ordinary_inst(arm)?;
    while let Some(id) = next {
        let inst = m.require(id)?;
        if !marker(inst.op()) {
            break;
        }
        next = inst.next();
    }
    let Some(branch) = m.match_id_through_attributed_type(next, |op| {
        op.is_in(
            IrOp::FirstUnconditionalBranch,
            IrOp::LastUnconditionalBranch,
        )
    })?
    else {
        return Ok(false);
    };
    Ok(m.require(branch)?.checked_operand(0)? == Some(exit)
        && m.branch_arguments(branch)?.len() == 0
        && m.uses(arm)?.nth(1).is_none())
}

fn set(b: &mut IrBuilder<'_>, user: InstId, index: u32, value: InstId) -> Result<(), IrError> {
    b.set_use_exact(
        UseId {
            user,
            slot: UseSlot::Operand(index),
        },
        Some(value),
    )
}

fn suitable(b: &mut IrBuilder<'_>, id: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let header = inst.required_operand(0)?;
    let exit = inst.required_operand(1)?;
    let latch = inst.required_operand(2)?;
    let Some(branch) = m.match_id_through_attributed_type(m.block_terminator(header)?, |op| {
        op.main_op() == IrOp::IfElse
    })?
    else {
        return Ok(false);
    };
    let mut count = 0;
    let mut ordinary = m.first_ordinary_inst(header)?;
    while let Some(next) = ordinary {
        let inst = m.require(next)?;
        if !marker(inst.op()) {
            count += 1;
            if count > 4 {
                return Ok(false);
            }
        }
        ordinary = inst.next();
    }
    if latch != header
        && m.block_predecessors(latch)?
            .take(2)
            .collect::<Result<Vec<_>, _>>()?
            .len()
            > 1
    {
        return Ok(false);
    }
    let inst = m.require(branch)?;
    let yes = inst.required_operand(1)?;
    let no = inst.required_operand(2)?;
    let merge = inst.required_operand(3)?;
    for (index, arm, other) in [(1, yes, no), (2, no, yes)] {
        if trivial_exit(m, exit, arm)? && other == merge {
            if arm != exit {
                set(b, branch, index, exit)?;
                b.retire_siblings(&[arm])?;
            }
            return Ok(true);
        }
    }
    Ok(false)
}

fn duplicate_param(
    b: &mut IrBuilder<'_>,
    env: &IrCloneEnv<'_>,
    block: InstId,
    value: InstId,
) -> Result<InstId, IrError> {
    let ty = b.module().require(value)?.full_type();
    let param = b.with_insert_location(InsertLocation::AtEnd(block), |b| b.emit_param(ty))?;
    let decorations = b.module().decorations(value)?.collect::<Vec<_>>();
    for decor in decorations {
        clone_decoration_from(None, Some(env), b, decor, param)?;
    }
    Ok(param)
}

fn terminator(m: &IrModule, block: InstId) -> Result<InstId, IrError> {
    m.block_terminator(block)?
        .ok_or(IrError::InvalidControlFlow)
}

fn parent(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.require(id)?.parent().ok_or(IrError::InvalidControlFlow)
}

fn edge_block(
    b: &mut IrBuilder<'_>,
    after: InstId,
    dest: InstId,
    args: &[Option<InstId>],
) -> Result<InstId, IrError> {
    let edge = b.emit_block()?;
    b.insert_with_undo(edge, InsertLocation::After(after))?;
    b.emit_branch(dest, args)?;
    Ok(edge)
}

fn invert(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let start = parent(b.module(), id)?;
    let func = parent(b.module(), start)?;
    b.set_insert_location(InsertLocation::AtEnd(start));
    let dom = compute_dominator_tree(b.module(), func)?.ok_or(IrError::InvalidControlFlow)?;
    let inst = b.module().require(id)?;
    let header = inst.required_operand(0)?;
    let exit = inst.required_operand(1)?;
    let branch = terminator(b.module(), header)?;
    let test = b.module().require(branch)?;
    let (body_index, exit_index) = if test.checked_operand(1)? == Some(exit) {
        (2u32, 1u32)
    } else {
        (1, 2)
    };
    let body = test.required_operand(body_index as usize)?;
    if b.module().block_params(body)?.next().is_some() {
        return Err(IrError::InvalidControlFlow);
    }
    let mut env = IrCloneEnv::default();
    env.squash_children_mapping = true;

    // The first trip and the back edge will execute different copies of the
    // condition. Give each value escaping the header a parameter at every
    // destination that needs it, preserving definition order on both lists.
    let mut after_args = Vec::new();
    let mut body_values = Vec::new();
    let values = b.module().children(header)?.collect::<Vec<_>>();
    for value in values {
        let mut after = None;
        let mut inside = None;
        let uses = b.module().uses(value)?.collect::<Vec<_>>();
        for edge in uses {
            let block = parent(b.module(), edge.user)?;
            let (param, dest) = if dom.dominates_inst(b.module(), exit, block)? {
                (&mut after, exit)
            } else if block != header {
                (&mut inside, body)
            } else {
                continue;
            };
            if param.is_none() {
                *param = Some(duplicate_param(b, &env, dest, value)?);
            }
            b.set_use_exact(edge, *param)?;
        }
        if after.is_some() {
            after_args.push(Some(value));
        }
        if inside.is_some() {
            body_values.push(value);
        }
    }

    // The old exit becomes the outer merge. Give the inner loop a new break
    // block forwarding its results, and split each incoming exit edge.
    let inner_exit = b.emit_block()?;
    b.insert_with_undo(inner_exit, InsertLocation::Before(exit))?;
    let params = b.module().block_params(exit)?.collect::<Vec<_>>();
    let mut forwarded = Vec::new();
    for param in params {
        forwarded.push(Some(duplicate_param(b, &env, inner_exit, param)?));
    }
    b.emit_branch(exit, &forwarded)?;
    let leave = edge_block(b, header, inner_exit, &after_args)?;
    set(b, branch, exit_index, leave)?;
    set(b, branch, 3, body)?;
    let uses = b.module().uses(exit)?.collect::<Vec<_>>();
    for edge in uses {
        let block = parent(b.module(), edge.user)?;
        if block != leave
            && block != inner_exit
            && block != start
            && dom.dominates_inst(b.module(), start, block)?
            && !dom.dominates_inst(b.module(), exit, block)?
        {
            let jump = edge_block(b, block, inner_exit, &after_args)?;
            b.set_use_exact(edge, Some(jump))?;
        }
    }

    // Clone both the test and the zero-trip edge in the same environment so
    // references in the edge use the cloned definitions.
    b.set_insert_location(InsertLocation::AtEnd(func));
    let outer = clone_inst(&mut env, b, header)?.ok_or(IrError::InvalidControlFlow)?;
    b.insert_with_undo(outer, InsertLocation::Before(header))?;
    let skip = clone_inst(&mut env, b, leave)?.ok_or(IrError::InvalidControlFlow)?;
    b.insert_with_undo(skip, InsertLocation::After(outer))?;
    let old = terminator(b.module(), outer)?;
    let slot = if b.module().require(old)?.checked_operand(1)? == Some(leave) {
        1
    } else {
        2
    };
    set(b, old, slot, skip)?;
    b.set_insert_after(old)?;
    let test = b.module().require(old)?;
    let first = b.emit_if_else(
        test.checked_operand(0)?,
        test.required_operand(1)?,
        test.required_operand(2)?,
        exit,
    )?;
    b.retire_siblings(&[old])?;
    let jump = terminator(b.module(), skip)?;
    if b.module().require(jump)?.checked_operand(0)? != Some(inner_exit) {
        return Err(IrError::InvalidControlFlow);
    }
    set(b, jump, 0, exit)?;

    let entry = b.emit_block()?;
    b.insert_with_undo(entry, InsertLocation::After(skip))?;
    b.insert_with_undo(id, InsertLocation::AtEnd(entry))?;
    b.set_insert_location(InsertLocation::AtEnd(start));
    let args = b.module().branch_arguments(id)?.collect::<Vec<_>>();
    b.emit_branch(outer, &args)?;
    let slot = if b.module().require(first)?.checked_operand(1)? == Some(skip) {
        2
    } else {
        1
    };
    set(b, first, slot, entry)?;
    b.set_insert_after(id)?;
    let mut initial = Vec::new();
    for &value in &body_values {
        initial.push(clone_inst(&mut env, b, value)?);
    }
    initial.extend(b.module().branch_arguments(id)?);
    let latch = b.module().require(id)?.required_operand(2)?;
    let new_loop = b.emit_loop(body, inner_exit, latch, &initial)?;
    b.set_inst_source_loc(new_loop, b.module().require(id)?.source_loc)?;
    b.transfer_decorations(id, new_loop)?;
    b.retire_siblings(&[id])?;

    b.insert_with_undo(header, InsertLocation::Before(inner_exit))?;
    b.insert_with_undo(leave, InsertLocation::After(header))?;
    b.set_insert_location(InsertLocation::AtEnd(body));
    let params = b.module().block_params(header)?.collect::<Vec<_>>();
    let mut repeat = body_values.into_iter().map(Some).collect::<Vec<_>>();
    for param in params {
        repeat.push(Some(param));
        let copy = duplicate_param(b, &env, body, param)?;
        let uses = b.module().uses(param)?.collect::<Vec<_>>();
        for edge in uses {
            let block = parent(b.module(), edge.user)?;
            if block != header && block != leave {
                b.set_use_exact(edge, Some(copy))?;
            }
        }
    }
    let again = edge_block(b, header, body, &repeat)?;
    b.insert_with_undo(inner_exit, InsertLocation::Before(exit))?;
    set(b, branch, body_index, again)?;
    set(b, branch, 3, again)
}

/// Duplicate small loop conditions to separate the zero-trip path from the loop body.
pub fn invert_loops(m: &mut IrModule) -> Result<bool, IrError> {
    IrBuilder::new(m).transact(|b| {
        let mut candidates = Vec::new();
        over_all_blocks(b, |b, block| {
            if let Some(id) = b
                .module()
                .match_id_through_attributed_type(b.module().block_terminator(block)?, |op| {
                    op.main_op() == IrOp::Loop
                })?
                && suitable(b, id)?
            {
                candidates.push(id);
            }
            Ok(())
        })?;
        for &id in &candidates {
            b.with_fresh_context(|b| invert(b, id))?;
        }
        Ok(!candidates.is_empty())
    })
}
