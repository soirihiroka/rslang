// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-eliminate-multilevel-break.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_eliminate_phis::{LivenessMode, PhiEliminationOptions, eliminate_phis_in_builder},
    ir_insts_info::IrOp,
    ir_loop_unroll::eliminate_continue_blocks_in_builder,
    ir_ssa::IrEdge,
    ir_util::legalize_def_use_in_builder,
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

pub fn is_unreachable_root_block(m: &IrModule, block: InstId) -> Result<bool, IrError> {
    Ok(m.predecessor_edges(block)?.next().transpose()?.is_none())
}

fn term(m: &IrModule, block: InstId) -> Result<InstId, IrError> {
    m.block_terminator(block)?
        .ok_or(IrError::InvalidControlFlow)
}

fn operand(m: &IrModule, id: InstId, index: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(index)
}

// Both structured instructions store the break label in operand one.
// Read it from the header because an inner rewrite can change its identity.
struct Region {
    parent: Option<usize>,
    level: i64,
    header: InstId,
    blocks: IndexSet<InstId>,
    exits: Vec<InstId>,
}

impl Region {
    fn break_block(&self, m: &IrModule) -> Result<InstId, IrError> {
        operand(m, self.header, 1)
    }
}

struct Branch {
    inst: InstId,
    current: usize,
    target: usize,
}

#[derive(Default)]
struct Function {
    // Insertion order is the pre-order traversal of the region forest.
    regions: Vec<Region>,
    branches: Vec<Branch>,
    targeted: HashSet<InstId>,
}

#[derive(Default)]
struct Traversal {
    processed: HashSet<InstId>,
    boundaries: HashSet<InstId>,
}

impl Function {
    fn collect(
        &mut self,
        m: &IrModule,
        walk: &mut Traversal,
        block: InstId,
        header: InstId,
        parent: Option<usize>,
    ) -> Result<(), IrError> {
        let level = parent.map_or(0, |p| self.regions[p].level + 1);
        let mut exits = vec![operand(m, header, 1)?];
        let mut cont = None;
        if m.require(header)?.op() == IrOp::Loop {
            let id = operand(m, header, 2)?;
            cont = Some(id);
            if id != operand(m, header, 0)? {
                exits.push(id);
            }
        }
        walk.boundaries.extend(exits.iter().copied());
        let mut blocks = IndexSet::new();
        for succ in m.block_successors(block)? {
            let succ = succ.ok_or(IrError::InvalidControlFlow)?;
            if !walk.boundaries.contains(&succ) {
                blocks.insert(succ);
            }
        }
        // A continue to the loop's own header must enter the region once.
        walk.boundaries.extend(cont);
        let index = self.regions.len();
        self.regions.push(Region {
            parent,
            level,
            header,
            blocks,
            exits,
        });
        let mut i = 0;
        while let Some(&block) = self.regions[index].blocks.get_index(i) {
            i += 1;
            if !walk.processed.insert(block) {
                continue;
            }
            let inst = term(m, block)?;
            if matches!(m.require(inst)?.op(), IrOp::Loop | IrOp::Switch) {
                self.collect(m, walk, block, inst, Some(index))?;
                let exit = operand(m, inst, 1)?;
                if !is_unreachable_root_block(m, exit)? {
                    self.regions[index].blocks.insert(exit);
                }
                continue;
            }
            for succ in m.block_successors(block)? {
                let succ = succ.ok_or(IrError::InvalidControlFlow)?;
                if !walk.boundaries.contains(&succ) {
                    self.regions[index].blocks.insert(succ);
                }
            }
        }
        for id in self.regions[index].exits.iter().chain(&cont) {
            walk.boundaries.remove(id);
        }
        Ok(())
    }

    fn gather(m: &IrModule, func: InstId) -> Result<Self, IrError> {
        let mut info = Self::default();
        let mut walk = Traversal::default();
        for block in m.children(func)? {
            if walk.processed.contains(&block) {
                continue;
            }
            let header = term(m, block)?;
            if matches!(m.require(header)?.op(), IrOp::Loop | IrOp::Switch) {
                info.collect(m, &mut walk, block, header, None)?;
            }
        }
        let mut owners = HashMap::new();
        let mut exits = HashMap::new();
        for (i, region) in info.regions.iter().enumerate() {
            for &exit in &region.exits {
                if !is_unreachable_root_block(m, exit)? {
                    exits.insert(exit, i);
                }
            }
            for &block in &region.blocks {
                owners.insert(block, i);
            }
        }
        for block in m.children(func)? {
            let Some(inst) = m.match_id_through_attributed_type(Some(term(m, block)?), |op| {
                op.main_op() == IrOp::UnconditionalBranch
            })?
            else {
                continue;
            };
            let dest = operand(m, inst, 0)?;
            if let (Some(&target), Some(&current)) = (exits.get(&dest), owners.get(&block))
                && current != target
            {
                info.branches.push(Branch {
                    inst,
                    current,
                    target,
                });
                info.targeted.insert(dest);
            }
        }
        Ok(info)
    }

    fn needs_continue_elimination(&self) -> bool {
        self.regions
            .iter()
            .any(|r| r.exits.iter().skip(1).any(|id| self.targeted.contains(id)))
    }

    fn duplicate_unreachable_breaks(&self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        let mut seen = HashSet::new();
        for region in &self.regions {
            let exit = region.break_block(b.module())?;
            if !seen.insert(exit) && is_unreachable_root_block(b.module(), exit)? {
                let new = b.create_block()?;
                b.insert_with_undo(new, InsertLocation::After(exit))?;
                b.set_insert_location(InsertLocation::AtEnd(new));
                b.emit_unreachable()?;
                b.replace_operand(
                    UseId {
                        user: region.header,
                        slot: UseSlot::Operand(1),
                    },
                    Some(new),
                )?;
            }
        }
        Ok(())
    }
}

// A conditional edge into a loop exit must be an explicit branch so it
// can carry a level. The merge operand of an if is not an edge.
fn normalize(b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
    let blocks = b.module().children(func)?.collect::<Vec<_>>();
    for block in blocks {
        let m = b.module();
        let Some(id) = m.match_id_through_attributed_type(m.block_terminator(block)?, |op| {
            op.main_op() == IrOp::Loop
        })?
        else {
            continue;
        };
        let exit = operand(m, id, 1)?;
        let mut split = None;
        for pred in m.block_predecessors(exit)? {
            let pred = pred?.ok_or(IrError::InvalidControlFlow)?;
            if m.match_through_attributed_type(m.block_terminator(pred)?, |op| {
                op.is_in(
                    IrOp::FirstUnconditionalBranch,
                    IrOp::LastUnconditionalBranch,
                )
            })?
            .is_some()
            {
                continue;
            }
            let mut found = None;
            for edge in m.uses(exit)? {
                let Some(inst) = m.match_through_attributed_type(Some(edge.user), |op| {
                    op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
                })?
                else {
                    continue;
                };
                if inst.parent() != Some(pred)
                    || (inst.op() == IrOp::IfElse && edge.slot == UseSlot::Operand(3))
                {
                    continue;
                }
                if found.replace(edge).is_some() {
                    return Err(IrError::InvalidControlFlow);
                }
            }
            split = Some(IrEdge(found.ok_or(IrError::InvalidControlFlow)?));
            // Retargeting this use to the new block clears its next-use
            // link, ending the native predecessor traversal here.
            break;
        }
        if let Some(edge) = split {
            b.insert_block_along_edge(edge, false)?;
        }
    }
    Ok(())
}

fn block_at(b: &mut IrBuilder<'_>, location: InsertLocation) -> Result<InstId, IrError> {
    b.set_insert_location(location);
    let id = b.create_block()?;
    b.insert_with_undo(id, location)?;
    Ok(id)
}

fn replace_branch(
    b: &mut IrBuilder<'_>,
    inst: InstId,
    dest: InstId,
    level: i64,
) -> Result<(), IrError> {
    b.with_insert_location(InsertLocation::Before(inst), |b| {
        let value = b.get_default_int_value(level)?;
        b.emit_branch(dest, &[Some(value)])?;
        b.retire_siblings(&[inst])
    })
}

fn add_level_arguments(b: &mut IrBuilder<'_>, exit: InstId, level: i64) -> Result<(), IrError> {
    let uses = b.module().uses(exit)?.collect::<Vec<_>>();
    for edge in uses {
        let inst = b.module().require(edge.user)?;
        match inst.op() {
            IrOp::ConditionalBranch | IrOp::IfElse | IrOp::Switch => {
                if inst.op() == IrOp::Switch && edge.slot == UseSlot::Operand(1) {
                    continue;
                }
                let parent = inst.parent().ok_or(IrError::InvalidControlFlow)?;
                let tmp = block_at(b, InsertLocation::After(parent))?;
                b.set_insert_location(InsertLocation::AtEnd(tmp));
                let value = b.get_default_int_value(level)?;
                b.emit_branch(exit, &[Some(value)])?;
                b.set_use_exact(edge, Some(tmp))?;
            }
            IrOp::UnconditionalBranch if inst.operand_count() == 1 => {
                replace_branch(b, edge.user, exit, level)?
            }
            _ => {}
        }
    }
    Ok(())
}

fn lower(b: &mut IrBuilder<'_>, func: InstId, info: &Function) -> Result<(), IrError> {
    info.duplicate_unreachable_breaks(b)?;
    b.set_insert_location(InsertLocation::AtEnd(func));
    let unreachable = b.emit_block()?;
    b.set_insert_location(InsertLocation::AtEnd(unreachable));
    b.emit_unreachable()?;

    let mut skipped = IndexSet::new();
    for branch in &info.branches {
        let mut current = branch.current;
        while current != branch.target {
            skipped.insert(current);
            current = info.regions[current]
                .parent
                .ok_or(IrError::InvalidControlFlow)?;
        }
        let dest = info.regions[branch.current].break_block(b.module())?;
        replace_branch(b, branch.inst, dest, info.regions[branch.target].level)?;
    }

    // Each skipped region forwards the requested depth until the matching
    // level is reached, then takes its ordinary break path.
    let mut exits = Vec::new();
    for &index in &skipped {
        let region = &info.regions[index];
        let exit = region.break_block(b.module())?;
        if b.module().block_params(exit)?.next().is_some() {
            return Err(IrError::InvalidControlFlow);
        }
        let dispatch = block_at(b, InsertLocation::Before(exit))?;
        let jump = block_at(b, InsertLocation::After(dispatch))?;
        exits.push((dispatch, region.level));
        b.replace_uses(exit, dispatch)?;
        b.set_insert_location(InsertLocation::AtEnd(dispatch));
        let ty = b.get_type(IrOp::IntType, &[])?;
        let depth = b.emit_param(Some(ty))?;
        let m = b.module();
        if m.match_through_attributed_type(m.block_terminator(exit)?, |op| {
            op.is_in(IrOp::FirstUnreachableBase, IrOp::LastUnreachableBase)
        })?
        .is_some()
        {
            b.emit_branch(jump, &[])?;
        } else {
            let body = block_at(b, InsertLocation::After(exit))?;
            b.set_insert_location(InsertLocation::AtEnd(dispatch));
            b.emit_branch(body, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let level = b.get_default_int_value(region.level)?;
            let neq = b.emit_neq(depth, level)?;
            b.emit_if_else(neq, jump, exit, exit)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(jump));
        let parent = region.parent.ok_or(IrError::InvalidControlFlow)?;
        let dest = info.regions[parent].break_block(b.module())?;
        if skipped.contains(&parent) {
            b.emit_branch(dest, &[Some(depth)])?;
        } else {
            b.emit_branch(dest, &[])?;
        }
    }
    for (exit, level) in exits {
        add_level_arguments(b, exit, level)?;
    }
    Ok(())
}

fn process(
    b: &mut IrBuilder<'_>,
    func: InstId,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    normalize(b, func)?;
    {
        let info = Function::gather(b.module(), func)?;
        if info.branches.is_empty() {
            return Ok(());
        }
        if info.needs_continue_elimination() {
            eliminate_continue_blocks_in_builder(b, func)?;
        }
    }
    b.with_fresh_context(|b| {
        eliminate_phis_in_builder(
            b,
            func,
            LivenessMode::Disabled,
            PhiEliminationOptions::fast(),
        )
    })?;
    let info = Function::gather(b.module(), func)?;
    if info.branches.is_empty() {
        return Ok(());
    }
    if info.needs_continue_elimination() {
        return Err(IrError::InvalidControlFlow);
    }
    b.with_fresh_context(|b| lower(b, func, &info))?;
    b.with_fresh_context(|b| legalize_def_use_in_builder(b, func, target, emit_cpu_via_llvm))
}

pub fn eliminate_multi_level_break_for_func(
    module: &mut IrModule,
    func: InstId,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| process(b, func, target, emit_cpu_via_llvm))
}

pub fn eliminate_multi_level_break(
    module: &mut IrModule,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            if let Some(code) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| {
                    op.is_in(
                        IrOp::FirstGlobalValueWithCode,
                        IrOp::LastGlobalValueWithCode,
                    )
                })?
            {
                process(b, code, target, emit_cpu_via_llvm)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(())
    })
}
