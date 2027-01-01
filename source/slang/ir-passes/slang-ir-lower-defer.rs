// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-defer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_dominators::get_postorder,
    ir_insts_info::IrOp,
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

fn inline(
    b: &mut IrBuilder<'_>,
    before: InstId,
    target: InstId,
    blocks: &[InstId],
    merge: InstId,
) -> Result<InstId, IrError> {
    let mut env = IrCloneEnv::default();
    if let [block] = blocks {
        b.set_insert_location(InsertLocation::Before(before));
        let instructions = b.module().children(*block)?.collect::<Vec<_>>();
        for inst in instructions {
            if b.module()
                .match_through_attributed_type(Some(inst), |op| {
                    op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
                })?
                .is_none()
            {
                clone_inst(&mut env, b, inst)?;
            }
        }
        return Ok(target);
    }

    // Register every block before cloning any instruction, including forward jumps.
    b.set_insert_after(target)?;
    for &block in blocks {
        let copy = b.create_block()?;
        b.add_inst(copy)?;
        env.set_replacement(block, Some(copy));
    }
    let mut last = target;
    for &block in blocks {
        let copy = env
            .local_mapping(block)
            .flatten()
            .expect("registered cleanup block");
        b.set_insert_location(InsertLocation::AtEnd(copy));
        let instructions = b.module().children(block)?.collect::<Vec<_>>();
        for inst in instructions {
            if let Some(branch) = b.module().match_through_attributed_type(Some(inst), |op| {
                op.is_in(
                    IrOp::FirstUnconditionalBranch,
                    IrOp::LastUnconditionalBranch,
                )
            })? && branch.operand(0) == Some(merge)
            {
                last = copy;
            } else {
                clone_inst(&mut env, b, inst)?;
            }
        }
    }
    // The cleanup's final jump is replaced by the original tail, including its terminator.
    if last == target {
        return Err(IrError::InvalidControlFlow);
    }
    let mut tail = Some(before);
    while let Some(id) = tail {
        tail = b.module().require(id)?.next();
        b.insert_with_undo(id, InsertLocation::AtEnd(last))?;
    }
    b.set_insert_location(InsertLocation::AtEnd(target));
    let entry = env
        .local_mapping(blocks[0])
        .flatten()
        .expect("registered cleanup entry");
    b.emit_branch(entry, &[])?;
    Ok(last)
}

fn successors(m: &IrModule, func: InstId, block: InstId) -> Result<HashSet<InstId>, IrError> {
    let order: HashMap<_, _> = get_postorder(m, func)?
        .into_iter()
        .enumerate()
        .map(|(n, block)| (block, n))
        .collect();
    let mut result = HashSet::new();
    let mut work = vec![block];
    // An absent block ranks before the first item, as in List::indexOf.
    while let Some(id) = work.pop() {
        if order.get(&id) > order.get(&block) || !result.insert(id) {
            continue;
        }
        for next in m.block_successors(id)? {
            work.push(next.ok_or(IrError::InvalidOperand)?);
        }
    }
    Ok(result)
}

fn exit(m: &IrModule, block: InstId, scope: &IndexSet<InstId>) -> Result<Option<InstId>, IrError> {
    // Abort is still an intrinsic here. Place cleanup ahead of it, since later
    // target legalization discards all instructions that follow the abort.
    for inst in m.children(block)? {
        if m.require(inst)?.op() == IrOp::Abort {
            return Ok(Some(inst));
        }
    }
    let term = m
        .block_terminator(block)?
        .ok_or(IrError::InvalidInstruction)?;
    let inst = m.require(term)?;
    let leaves = match inst.op() {
        IrOp::Return | IrOp::Discard | IrOp::Throw => true,
        IrOp::UnconditionalBranch => !scope.contains(&inst.required_operand(0)?),
        IrOp::ConditionalBranch => {
            !scope.contains(&inst.required_operand(1)?)
                || !scope.contains(&inst.required_operand(2)?)
        }
        _ => false,
    };
    Ok(leaves.then_some(term))
}

fn process(b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
    let m = b.module();
    let mut defers = Vec::new();
    for block in get_postorder(m, func)? {
        let mut prev = m.require(block)?.last_decoration_or_child();
        while let Some(id) = prev {
            if let Some(defer) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Defer)?
            {
                defers.push(defer)
            }
            prev = m.require(id)?.prev();
        }
    }
    let mut scope_changes = HashMap::new();
    for defer in defers {
        let m = b.module();
        let inst = m.require(defer)?;
        let parent = inst.parent().ok_or(IrError::InvalidInstruction)?;
        let first = inst.required_operand(0)?;
        let merge = inst.required_operand(1)?;
        let end = inst.required_operand(2)?;
        let end = scope_changes.get(&end).copied().unwrap_or(end);

        // Expanding a nested defer changes the dominance relation for its parent.
        let dom = b
            .take_dominator_tree(func)?
            .ok_or(IrError::InvalidInstruction)?;
        let mut cleanup = vec![first];
        cleanup.extend(
            dom.properly_dominated_blocks(first)
                .filter(|&id| id != merge && !dom.properly_dominates(merge, id)),
        );
        let outside = successors(b.module(), func, end)?;
        let mut scope = IndexSet::from([merge]);
        scope.extend(
            dom.properly_dominated_blocks(merge)
                .filter(|id| !outside.contains(id)),
        );
        for &block in &scope {
            if let Some(before) = exit(b.module(), block, &scope)? {
                let new_end = inline(b, before, block, &cleanup, merge)?;
                if new_end != block {
                    scope_changes.insert(block, new_end);
                }
            }
        }
        b.retire_siblings(&[defer])?;
        b.set_insert_location(InsertLocation::AtEnd(parent));
        b.emit_branch(merge, &[])?;
        b.retire_siblings(&cleanup)?;
    }
    Ok(())
}

pub fn lower_defer(module: &mut IrModule, _sink: &mut DiagnosticSink) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            if b.module().require(id)?.op() == IrOp::Func {
                process(b, id)?;
            }
            Ok(())
        })
    })
}
