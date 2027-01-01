// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-synthesize-active-mask.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_ssa::IrEdge,
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

type ResultIr<T> = Result<T, IrError>;

fn mark_function(m: &IrModule, funcs: &mut IndexSet<InstId>, inst: InstId) -> ResultIr<()> {
    let mut parent = m.require(inst)?.parent();
    if let Some(block) = parent
        && m.require(block)?.op() == IrOp::Block
    {
        parent = m.require(block)?.parent();
    }
    if let Some(func) = parent
        && m.require(func)?.op() == IrOp::Func
    {
        funcs.insert(func);
    }
    Ok(())
}

// Mark direct users in child order. Appending a query to each call then
// propagates the requirement to its caller, including recursive call graphs.
fn mark_functions(b: &mut IrBuilder<'_>, ty: InstId) -> ResultIr<IndexSet<InstId>> {
    let mut funcs = IndexSet::new();
    let m = b.module();
    let mut stack = vec![m.root()];
    while let Some(inst) = stack.pop() {
        if m.require(inst)?.op() == IrOp::WaveGetActiveMask {
            mark_function(m, &mut funcs, inst)?;
        }
        let start = stack.len();
        stack.extend(m.children(inst)?);
        stack[start..].reverse();
    }
    let mut i = 0;
    while let Some(&callee) = funcs.get_index(i) {
        i += 1;
        let m = b.module();
        if m.find_decoration(callee, IrOp::CudaHostDecoration)?
            .is_some()
            || m.find_decoration(callee, IrOp::CudaKernelDecoration)?
                .is_some()
        {
            continue;
        }
        let mut calls = Vec::new();
        for edge in m.uses(callee)? {
            let inst = m.require(edge.user)?;
            if inst.op() == IrOp::Call && inst.operand(0) == Some(callee) {
                mark_function(m, &mut funcs, edge.user)?;
                calls.push(edge.user);
            }
        }
        for call in calls {
            b.set_insert_location(InsertLocation::Before(call));
            let mask = b.emit_inst(IrOp::WaveGetActiveMask, Some(ty), &[])?;
            let inst = b.module().require(call)?;
            let mut args: Vec<_> = inst.operands().skip(1).collect();
            args.push(Some(mask));
            let new = b.emit_call(inst.full_type(), callee, &args)?;
            b.replace_uses(call, new)?;
            b.retire_siblings(&[call])?;
        }
    }
    Ok(funcs)
}

// A merge or continue label can require a separate edge block even
// when its only incoming edge comes from the conditional itself.
fn structural_target(m: &IrModule, block: InstId) -> ResultIr<bool> {
    for edge in m.uses(block)? {
        let inst = m.require(edge.user)?;
        let found = match inst.op() {
            IrOp::IfElse => inst.operand(3) == Some(block),
            IrOp::Switch => inst.operand(1) == Some(block),
            IrOp::Loop => inst.operand(1) == Some(block) || inst.operand(2) == Some(block),
            _ => false,
        };
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

fn split_edges(b: &mut IrBuilder<'_>, func: InstId) -> ResultIr<()> {
    let m = b.module();
    let mut split = Vec::new();
    for block in m.children(func)? {
        let edges = m.successor_edges(block)?;
        if edges.len() <= 1 {
            continue;
        }
        for edge in edges.map(IrEdge) {
            if edge.is_critical(m)? || structural_target(m, edge.successor(m)?)? {
                split.push(edge);
            }
        }
    }
    for edge in split {
        b.insert_block_along_edge(edge, false)?;
    }
    Ok(())
}

fn blocks_needing_mask(m: &IrModule, blocks: &[InstId]) -> ResultIr<HashSet<InstId>> {
    let mut needed = HashSet::new();
    let mut work = Vec::new();
    for &block in blocks {
        for id in m.children(block)? {
            if m.require(id)?.op() == IrOp::WaveGetActiveMask {
                needed.insert(block);
                work.push(block);
                break;
            }
        }
    }
    // The backwards fixed point is the predecessor closure of the queries.
    while let Some(block) = work.pop() {
        for pred in m.block_predecessors(block)? {
            let pred = pred?.ok_or(IrError::InvalidControlFlow)?;
            if needed.insert(pred) {
                work.push(pred);
            }
        }
    }
    Ok(needed)
}

fn before_first(b: &mut IrBuilder<'_>, block: InstId) -> ResultIr<()> {
    let first = b
        .module()
        .first_ordinary_inst(block)?
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::Before(first));
    Ok(())
}
fn multiple_preds(m: &IrModule, block: InstId, distinct: bool) -> ResultIr<bool> {
    let mut preds = m.block_predecessors(block)?;
    let Some(first) = preds.next().transpose()? else {
        return Ok(false);
    };
    for other in preds {
        if other? != first || !distinct {
            return Ok(true);
        }
    }
    Ok(false)
}

fn transform_function(b: &mut IrBuilder<'_>, func: InstId, ty: InstId) -> ResultIr<()> {
    split_edges(b, func)?;
    let blocks: Vec<_> = b.module().children(func)?.collect();
    let entry = *blocks.first().ok_or(IrError::InvalidControlFlow)?;
    let needed = blocks_needing_mask(b.module(), &blocks)?;
    if !needed.contains(&entry) {
        return Err(IrError::InvalidControlFlow);
    }
    before_first(b, entry)?;
    let initial = if b
        .module()
        .find_decoration(func, IrOp::EntryPointDecoration)?
        .is_some()
        || b.module()
            .find_decoration(func, IrOp::CudaKernelDecoration)?
            .is_some()
    {
        let all = b.get_int_value(ty, -1)?;
        let yes = b.get_bool_value(true)?;
        b.emit_wave_mask_ballot(ty, all, yes)?
    } else {
        b.emit_param(Some(ty))?
    };
    let mut masks = HashMap::from([(entry, initial)]);
    for block in blocks {
        if needed.contains(&block) && multiple_preds(b.module(), block, true)? {
            before_first(b, block)?;
            masks.insert(block, b.emit_param(Some(ty))?);
        }
    }
    let dom = compute_dominator_tree(b.module(), func)?.ok_or(IrError::InvalidControlFlow)?;
    Function {
        ty,
        dom,
        needed,
        masks,
        regions: Vec::new(),
    }
    .transform(b, entry)
}

#[derive(Clone, Copy)]
struct Region {
    entry: InstId,
    mask: InstId,
    merge: Option<InstId>,
}
struct Function {
    ty: InstId,
    dom: DominatorTree,
    needed: HashSet<InstId>,
    masks: HashMap<InstId, InstId>,
    regions: Vec<Region>,
}

impl Function {
    fn contains(&self, index: usize, block: InstId) -> bool {
        self.dom.dominates(self.regions[index].entry, block)
            && !self.regions[..=index].iter().any(|r| {
                r.merge
                    .is_some_and(|merge| self.dom.dominates(merge, block))
            })
    }

    fn conditional(&mut self, target: InstId, mask: InstId) -> ResultIr<()> {
        let region = self.regions.last().unwrap();
        if !self.dom.immediately_dominates(region.entry, target) {
            return Err(IrError::InvalidControlFlow);
        }
        self.masks.insert(target, mask);
        Ok(())
    }

    fn unconditional(
        &mut self,
        b: &mut IrBuilder<'_>,
        term: InstId,
        target: Option<InstId>,
        mut mask: InstId,
    ) -> ResultIr<()> {
        b.set_insert_location(InsertLocation::Before(term));
        for (i, r) in self.regions.iter().enumerate().rev() {
            if i > 0 && self.regions[i - 1].merge == r.merge {
                continue;
            }
            if target.is_some_and(|block| self.contains(i, block)) {
                break;
            }
            // A ballot synchronizes the lanes leaving this region. Only lanes
            // branching to its merge point contribute to the reconverged mask.
            let meets = target == r.merge;
            if !meets || target.is_some() {
                let predicate = b.get_bool_value(meets)?;
                let result = b.emit_wave_mask_ballot(self.ty, r.mask, predicate)?;
                if meets {
                    mask = result;
                }
            }
            if meets {
                break;
            }
        }
        let Some(target) = target else {
            return Ok(());
        };
        if !multiple_preds(b.module(), target, false)? {
            self.masks.insert(target, mask);
        } else if self.needed.contains(&target) {
            let old = b.module().require(term)?;
            let mut args: Vec<_> = old.operands().collect();
            args.push(Some(mask));
            let new = b.emit_inst(old.op(), old.full_type(), &args)?;
            b.replace_uses(term, new)?;
            b.retire_siblings(&[term])?;
        }
        Ok(())
    }

    fn transform(&mut self, b: &mut IrBuilder<'_>, entry: InstId) -> ResultIr<()> {
        if !self.needed.contains(&entry) {
            return Ok(());
        }
        let mask = *self.masks.get(&entry).ok_or(IrError::InvalidControlFlow)?;
        let merge = self.regions.last().and_then(|r| r.merge);
        let outer = self.regions.len();
        let region = Region { entry, mask, merge };
        self.regions.push(region);
        let instructions: Vec<_> = b.module().children(entry)?.collect();
        for inst in instructions {
            if b.module().require(inst)?.op() == IrOp::WaveGetActiveMask {
                b.replace_uses(inst, mask)?;
                b.retire_siblings(&[inst])?;
            }
        }
        let term = b
            .module()
            .block_terminator(entry)?
            .ok_or(IrError::InvalidControlFlow)?;
        let node = b.module().require(term)?;
        match node.op() {
            IrOp::MissingReturn | IrOp::Unreachable => {
                self.regions.pop();
                return Ok(());
            }
            IrOp::UnconditionalBranch => {
                let target = node.required_operand(0)?;
                self.unconditional(b, term, Some(target), mask)?;
            }
            IrOp::Return => self.unconditional(b, term, None, mask)?,
            IrOp::IfElse => {
                let condition = node.checked_operand(0)?;
                let yes = node.required_operand(1)?;
                let no = node.required_operand(2)?;
                let after = node.required_operand(3)?;
                if yes == after || no == after {
                    return Err(IrError::InvalidControlFlow);
                }
                self.regions.push(Region {
                    merge: Some(after),
                    ..region
                });
                b.set_insert_location(InsertLocation::Before(term));
                let yes_mask = b.emit_wave_mask_ballot(self.ty, mask, condition)?;
                before_first(b, no)?;
                let inverse = b.emit_bit_not(self.ty, yes_mask)?;
                let no_mask = b.emit_bit_and(self.ty, mask, inverse)?;
                self.conditional(yes, yes_mask)?;
                self.conditional(no, no_mask)?;
            }
            IrOp::Loop => {
                let header = node.required_operand(0)?;
                let exit = node.required_operand(1)?;
                let next = node.required_operand(2)?;
                if header == exit
                    || !self.dom.dominates(entry, header)
                    || !self.dom.dominates(entry, exit)
                    || !self.dom.dominates(entry, next)
                {
                    return Err(IrError::InvalidControlFlow);
                }
                let iteration = if multiple_preds(b.module(), header, false)? {
                    b.module()
                        .block_params(header)?
                        .last()
                        .ok_or(IrError::InvalidControlFlow)?
                } else {
                    mask
                };
                // The edge entering a loop belongs to the enclosing region.
                self.unconditional(b, term, Some(header), mask)?;
                self.regions.push(Region {
                    entry: header,
                    mask,
                    merge: Some(exit),
                });
                self.regions.push(Region {
                    entry: header,
                    mask: iteration,
                    merge: Some(next),
                });
            }
            IrOp::Switch => {
                let value = node.checked_operand(0)?;
                let exit = node.required_operand(1)?;
                let default = node.required_operand(2)?;
                let labels = node.operands().skip(4).step_by(2).collect::<Vec<_>>();
                self.regions.push(Region {
                    merge: Some(exit),
                    ..region
                });
                b.set_insert_location(InsertLocation::Before(term));
                let matched = b.emit_wave_mask_match(self.ty, mask, value)?;
                self.conditional(default, matched)?;
                let mut previous = None;
                for label in labels {
                    let label = label.ok_or(IrError::InvalidControlFlow)?;
                    if previous == Some(label) {
                        continue;
                    }
                    previous = Some(label);
                    if label != default {
                        self.conditional(label, matched)?;
                    }
                }
            }
            _ => return Err(IrError::InvalidControlFlow),
        }

        let inner = self.regions.len() - 1;
        let children: Vec<_> = self.dom.immediately_dominated_blocks(entry).collect();
        for child in children {
            if self.contains(inner, child) {
                self.transform(b, child)?;
            }
        }
        // Process each distinct merge once, in its enclosing region.
        while self.regions.len() > outer {
            let current = self.regions.pop().unwrap();
            if let Some(merge) = current.merge
                && self.regions.last().and_then(|r| r.merge) != Some(merge)
            {
                self.transform(b, merge)?;
            }
        }
        Ok(())
    }
}

/// Replace implicit active-mask queries with explicit mask arguments and
/// ballots at entry points and divergent control flow.
pub fn synthesize_active_mask(
    m: &mut IrModule,
    _sink: Option<&mut DiagnosticSink>,
) -> ResultIr<()> {
    IrBuilder::new(m).transact(|b| {
        let ty = b.get_type(IrOp::UIntType, &[])?;
        for func in mark_functions(b, ty)? {
            transform_function(b, func, ty)?;
        }
        Ok(())
    })
}
