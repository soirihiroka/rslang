// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-simplify-cfg.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{
        InsertLocation, InstId, InstPayload, IrBuilder, IrError, IrModule,
        SideEffectAnalysisOptions, UseId, UseSlot,
    },
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_reachability::ReachabilityContext,
    ir_util::{
        can_addresses_potentially_alias, collect_blocks_in_loop_region, get_parent_break_block_set,
        get_root_addr, is_global_or_unknown_mutable_address, is_value_type,
        set_insert_before_ordinary_inst,
    },
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct CfgSimplificationOptions {
    pub remove_trivial_single_iteration_loops: bool,
    pub remove_side_effect_free_loops: bool,
}
impl Default for CfgSimplificationOptions {
    fn default() -> Self {
        Self {
            remove_trivial_single_iteration_loops: true,
            remove_side_effect_free_loops: true,
        }
    }
}
impl CfgSimplificationOptions {
    pub const fn fast() -> Self {
        Self {
            remove_trivial_single_iteration_loops: false,
            remove_side_effect_free_loops: false,
        }
    }
}

fn term(m: &IrModule, block: InstId) -> Result<InstId, IrError> {
    m.block_terminator(block)?
        .ok_or(IrError::InvalidControlFlow)
}

fn preds(m: &IrModule, block: InstId) -> Result<Vec<InstId>, IrError> {
    m.block_predecessors(block)?
        .map(|p| p?.ok_or(IrError::InvalidControlFlow))
        .collect()
}

fn in_region(
    m: &IrModule,
    dom: &DominatorTree,
    header: InstId,
    block: InstId,
) -> Result<bool, IrError> {
    let inst = m.require(header)?;
    let start = inst.parent().ok_or(IrError::InvalidControlFlow)?;
    let end = inst.required_operand(1)?;
    let parents = get_parent_break_block_set(m, dom, start)?;
    Ok(dom.dominates(start, block)
        && !dom.dominates(end, block)
        && !parents.iter().any(|&p| dom.dominates(p, block)))
}

fn enclosing_region(
    m: &IrModule,
    dom: &DominatorTree,
    block: InstId,
) -> Result<Option<InstId>, IrError> {
    let mut ancestor = dom.immediate_dominator(block);
    while let Some(parent) = ancestor {
        let header = term(m, parent)?;
        if matches!(m.require(header)?.op(), IrOp::Loop | IrOp::Switch) {
            return Ok(Some(header));
        }
        ancestor = dom.immediate_dominator(parent);
    }
    Ok(None)
}

pub fn is_trivial_single_iteration_loop(
    m: &IrModule,
    dom: Option<&DominatorTree>,
    func: InstId,
    id: InstId,
) -> Result<bool, IrError> {
    let inst = m.require(id)?;
    let start = inst.parent().ok_or(IrError::InvalidControlFlow)?;
    let target = inst.required_operand(0)?;
    let end = inst.required_operand(1)?;
    if preds(m, target)? != [start] || m.uses(end)?.filter(|edge| edge.user != id).nth(1).is_some()
    {
        return Ok(false);
    }
    let computed;
    let dom = match dom {
        Some(dom) => dom,
        None => {
            computed = compute_dominator_tree(m, func)?.ok_or(IrError::InvalidControlFlow)?;
            &computed
        }
    };
    let region = collect_blocks_in_loop_region(m, dom, id)?;
    if region.has_multi_level_breaks {
        return Ok(false);
    }
    for block in region.blocks {
        for succ in m.block_successors(block)? {
            let succ = succ.ok_or(IrError::InvalidControlFlow)?;
            if !dom.dominates_inst(m, start, succ)?
                || (succ == end && enclosing_region(m, dom, block)? != Some(id))
            {
                return Ok(false);
            }
        }
    }
    if let Some(&origin) = preds(m, end)?.first() {
        let mut ancestor = Some(origin);
        while let Some(block) = ancestor {
            let header = term(m, block)?;
            if header == id {
                break;
            }
            if matches!(m.require(header)?.op(), IrOp::Loop | IrOp::Switch)
                && in_region(m, dom, header, origin)?
            {
                return Ok(false);
            }
            ancestor = dom.immediate_dominator(block);
        }
    }
    Ok(true)
}

#[derive(Default)]
struct Analysis {
    dom: Option<DominatorTree>,
    addresses: HashMap<InstId, Vec<InstId>>,
}

fn outside(m: &IrModule, blocks: &HashSet<InstId>, user: InstId) -> Result<bool, IrError> {
    let parent = m.match_id_through_attributed_type(m.require(user)?.parent(), |op| {
        op.main_op() == IrOp::Block
    })?;
    Ok(parent.is_none_or(|id| !blocks.contains(&id)))
}

impl Analysis {
    fn escapes(
        &self,
        m: &IrModule,
        reach: &ReachabilityContext,
        func: InstId,
        id: InstId,
        blocks: &HashSet<InstId>,
        addr: InstId,
    ) -> Result<bool, IrError> {
        let root = get_root_addr(m, addr)?;
        if is_global_or_unknown_mutable_address(m, Some(func), root)?
            || m.require(root)?.op().main_op() == IrOp::Param
        {
            return Ok(true);
        }
        let Some(related) = self.addresses.get(&root) else {
            return Ok(true);
        };
        for &other in related {
            if !can_addresses_potentially_alias(m, None, func, other, addr)? {
                continue;
            }
            for edge in m.uses(other)? {
                if outside(m, blocks, edge.user)? && reach.is_inst_reachable(m, id, edge.user)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn effects(
        &mut self,
        m: &mut IrModule,
        reach: &ReachabilityContext,
        func: InstId,
        id: InstId,
    ) -> Result<bool, IrError> {
        let dom = self.dom.as_ref().ok_or(IrError::InvalidControlFlow)?;
        let region = collect_blocks_in_loop_region(m, dom, id)?;
        if region.has_multi_level_breaks {
            return Ok(true);
        }
        let blocks = region.blocks.iter().copied().collect::<HashSet<_>>();
        if self.addresses.is_empty() {
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if m.match_through_attributed_type(m.data_type(inst)?, |op| {
                        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                    })?
                    .is_some()
                    {
                        let root = get_root_addr(m, inst)?;
                        self.addresses.entry(root).or_default().push(inst);
                    }
                }
            }
        }
        for block in region.blocks {
            let children = m.children(block)?.collect::<Vec<_>>();
            for value in children {
                for edge in m.uses(value)? {
                    if outside(m, &blocks, edge.user)? {
                        return Ok(true);
                    }
                }
                let inst = m.require(value)?;
                if let Some(call) =
                    m.match_through_attributed_type(Some(value), |op| op.main_op() == IrOp::Call)?
                {
                    let Some(callee) =
                        m.get_resolved_inst_for_decorations(call.checked_operand(0)?, false)?
                    else {
                        return Ok(true);
                    };
                    if m.find_decoration_matching(callee, |op| {
                        matches!(
                            op.main_op(),
                            IrOp::NoSideEffectDecoration | IrOp::ReadNoneDecoration
                        )
                    })?
                    .is_none()
                    {
                        return Ok(true);
                    }
                    for arg in call.operands().skip(1).flatten() {
                        if !is_value_type(m, m.data_type(arg)?)?
                            && self.escapes(m, reach, func, id, &blocks, arg)?
                        {
                            return Ok(true);
                        }
                    }
                } else if inst.op().main_op() == IrOp::Store {
                    if self.escapes(m, reach, func, id, &blocks, inst.required_operand(0)?)? {
                        return Ok(true);
                    }
                } else if inst.op().is_in(
                    IrOp::FirstUnconditionalBranch,
                    IrOp::LastUnconditionalBranch,
                ) {
                    if !blocks.contains(&inst.required_operand(0)?)
                        && m.branch_arguments(value)?.len() != 0
                    {
                        return Ok(true);
                    }
                } else if !matches!(
                    inst.op().main_op(),
                    IrOp::IfElse | IrOp::Switch | IrOp::Loop
                ) && m.might_have_side_effects(
                    value,
                    SideEffectAnalysisOptions::None,
                    None,
                )? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn remove_dead_blocks(b: &mut IrBuilder<'_>, func: InstId) -> Result<bool, IrError> {
    let mut work = b.module().children(func)?.skip(1).collect::<Vec<_>>();
    let mut changed = false;
    while !work.is_empty() {
        let mut next = IndexSet::new();
        for block in work {
            let m = b.module();
            let Some(node) = m.inst(block) else { continue };
            if node.first_use().is_some()
                || m.match_through_attributed_type(m.children(block)?.next(), |op| {
                    op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
                })?
                .is_none()
            {
                continue;
            }
            for succ in m.block_successors(block)? {
                next.insert(succ.ok_or(IrError::InvalidControlFlow)?);
            }
            b.retire_siblings(&[block])?;
            changed = true;
        }
        work = next.into_iter().collect();
    }
    Ok(changed)
}

fn leading_branch(
    m: &IrModule,
    block: InstId,
    skip_params: bool,
) -> Result<Option<InstId>, IrError> {
    let mut next = if skip_params {
        m.first_ordinary_inst(block)?
    } else {
        m.children(block)?.next()
    };
    while let Some(id) = next {
        let inst = m.require(id)?;
        match inst.op() {
            IrOp::DebugLine | IrOp::DebugScope | IrOp::DebugNoScope => next = inst.next(),
            IrOp::UnconditionalBranch => return Ok(Some(id)),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

fn trivial(m: &IrModule, arm: InstId, end: InstId) -> Result<bool, IrError> {
    if arm == end {
        return Ok(true);
    }
    let Some(branch) = leading_branch(m, arm, true)? else {
        return Ok(false);
    };
    Ok(m.require(branch)?.required_operand(0)? == end)
}

fn branch_term(m: &IrModule, block: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(m.block_terminator(block)?, |op| {
        op.is_in(
            IrOp::FirstUnconditionalBranch,
            IrOp::LastUnconditionalBranch,
        )
    })
}

fn same_args(m: &IrModule, a: InstId, c: InstId, end: InstId) -> Result<bool, IrError> {
    if a == end || c == end {
        return Ok(true);
    }
    let (Some(x), Some(y)) = (branch_term(m, a)?, branch_term(m, c)?) else {
        return Ok(false);
    };
    Ok(m.branch_arguments(x)?.eq(m.branch_arguments(y)?))
}

fn jump(
    b: &mut IrBuilder<'_>,
    old: InstId,
    target: InstId,
    source: Option<InstId>,
) -> Result<(), IrError> {
    let args = match source {
        Some(id) => b.module().branch_arguments(id)?.collect::<Vec<_>>(),
        None => Vec::new(),
    };
    b.set_insert_location(InsertLocation::Before(old));
    b.emit_branch(target, &args)?;
    b.retire_siblings(&[old])
}

fn simplify_if(b: &mut IrBuilder<'_>, id: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let yes = inst.required_operand(1)?;
    let no = inst.required_operand(2)?;
    let end = inst.required_operand(3)?;
    let t = trivial(m, yes, end)?;
    let f = trivial(m, no, end)?;
    if t && f && same_args(m, yes, no, end)? {
        let branch = match branch_term(m, yes)? {
            Some(br) if m.require(br)?.required_operand(0)? == end => Some(br),
            _ => branch_term(m, no)?,
        };
        if let Some(br) = branch {
            if m.require(br)?.required_operand(0)? != end {
                return Err(IrError::InvalidControlFlow);
            }
            jump(b, id, end, Some(br))?;
            return Ok(true);
        }
    } else if m.block_params(end)?.next().is_none() {
        for (arm, empty) in [(yes, t), (no, f)] {
            if empty && arm != end && m.uses(arm)?.nth(1).is_none() {
                b.replace_uses(arm, end)?;
                b.retire_siblings(&[arm])?;
                break;
            }
        }
        // Upstream only reports a change when it replaces the entire conditional.
    }
    Ok(false)
}

fn retarget(
    b: &mut IrBuilder<'_>,
    user: InstId,
    index: usize,
    target: InstId,
) -> Result<(), IrError> {
    b.set_use_exact(
        UseId {
            user,
            slot: UseSlot::Operand(index as u32),
        },
        Some(target),
    )
}

fn simplify_switch(b: &mut IrBuilder<'_>, id: InstId) -> Result<bool, IrError> {
    let inst = b.module().require(id)?;
    let end = inst.required_operand(1)?;
    let count = inst.operand_count() as usize;
    if count < 3 || count % 2 == 0 {
        return Err(IrError::InvalidOperand);
    }
    let mut arms = Vec::new();
    let mut changed = false;
    for i in (2..count).step_by(2) {
        let mut block = b.module().require(id)?.required_operand(i)?;
        let mut seen = HashSet::new();
        while let Some(br) = leading_branch(b.module(), block, false)? {
            let m = b.module();
            let target = m.require(br)?.required_operand(0)?;
            if target == end || m.branch_arguments(br)?.len() != 0 {
                break;
            }
            let mut shared = false;
            for edge in m.uses(target)? {
                if edge.user != id
                    && edge.user != br
                    && matches!(
                        m.require(edge.user)?.op(),
                        IrOp::Loop | IrOp::IfElse | IrOp::Switch
                    )
                {
                    shared = true;
                    break;
                }
            }
            if shared {
                break;
            }
            if !seen.insert(block) {
                return Err(IrError::InvalidControlFlow);
            }
            retarget(b, id, i, target)?;
            changed = true;
            block = target;
        }
        arms.push(block);
    }
    let m = b.module();
    for &arm in &arms {
        if !trivial(m, arm, end)? {
            return Ok(changed);
        }
    }
    let Some(&first) = arms.get(1) else {
        return Ok(changed);
    };
    let Some(br) = branch_term(m, first)? else {
        return Ok(changed);
    };
    for &arm in &arms[1..] {
        if !same_args(m, arms[0], arm, end)? {
            return Ok(changed);
        }
    }
    jump(b, id, end, Some(br))?;
    Ok(true)
}

fn bool_arg(m: &IrModule, branch: InstId, index: usize) -> Result<Option<bool>, IrError> {
    let arg = m.branch_arguments(branch)?.nth(index).flatten();
    let lit = m.match_through_attributed_type(arg, |op| op.main_op() == IrOp::BoolLit)?;
    Ok(match lit.map(|node| node.payload()) {
        Some(InstPayload::Integer(n)) => Some(*n != 0),
        _ => None,
    })
}

fn replace_param(
    b: &mut IrBuilder<'_>,
    branches: &[InstId],
    index: usize,
    param: InstId,
    value: InstId,
) -> Result<(), IrError> {
    b.replace_uses(param, value)?;
    b.retire_siblings(&[param])?;
    b.remove_branch_argument_from(branches, index as u32)
}

fn simplify_bool_params(b: &mut IrBuilder<'_>, block: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let [mut left, mut right] = *preds(m, block)?.as_slice() else {
        return Ok(false);
    };
    let mut a = term(m, left)?;
    let mut c = term(m, right)?;
    if m.require(a)?.op() != IrOp::UnconditionalBranch
        || m.require(c)?.op() != IrOp::UnconditionalBranch
    {
        return Ok(false);
    }
    let [parent] = *preds(m, left)?.as_slice() else {
        return Ok(false);
    };
    if preds(m, right)? != [parent] {
        return Ok(false);
    }
    let Some(if_else) = m.match_through_attributed_type(m.block_terminator(parent)?, |op| {
        op.main_op() == IrOp::IfElse
    })?
    else {
        return Ok(false);
    };
    if if_else.required_operand(1)? == right {
        std::mem::swap(&mut left, &mut right);
        std::mem::swap(&mut a, &mut c);
    }
    if if_else.required_operand(1)? != left || if_else.required_operand(2)? != right {
        return Err(IrError::InvalidControlFlow);
    }
    let condition = if_else.checked_operand(0)?;
    let params = m.block_params(block)?.collect::<Vec<_>>();
    let mut changed = false;
    for (i, param) in params.into_iter().enumerate().rev() {
        let m = b.module();
        let Some(ty) = m.data_type(param)? else {
            continue;
        };
        if m.require(ty)?.op() != IrOp::BoolType {
            continue;
        }
        let replacement = match (bool_arg(m, a, i)?, bool_arg(m, c, i)?) {
            (Some(true), Some(false)) => condition,
            (Some(false), Some(true)) => {
                set_insert_before_ordinary_inst(b, param)?;
                let boolean = b.get_type(IrOp::BoolType, &[])?;
                Some(b.emit_not(boolean, condition)?)
            }
            _ => continue,
        };
        let Some(value) = replacement else { continue };
        replace_param(b, &[a, c], i, param, value)?;
        changed = true;
    }
    Ok(changed)
}

fn remove_trivial_params(b: &mut IrBuilder<'_>, block: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let params = m.block_params(block)?.collect::<Vec<_>>();
    if params.is_empty() {
        return Ok(false);
    }
    let mut branches = Vec::new();
    let mut args = Vec::new();
    for pred in preds(m, block)? {
        let Some(br) = branch_term(m, pred)? else {
            return Ok(false);
        };
        let values = m.branch_arguments(br)?;
        if values.len() != params.len() {
            return Err(IrError::InvalidControlFlow);
        }
        branches.push(br);
        args.push(values.collect::<Vec<_>>());
    }
    // Work backwards so incoming argument slots stay aligned with their parameters.
    let mut changed = false;
    for (i, &param) in params.iter().enumerate().rev() {
        let mut known = None;
        for row in &args {
            if row[i] == Some(param) {
                continue;
            }
            if known.is_none() {
                known = row[i];
            } else if known != row[i] {
                known = (0..i)
                    .find(|&j| args.iter().all(|r| r[j] == r[i]))
                    .map(|j| params[j]);
                break;
            }
        }
        if let Some(value) = known {
            replace_param(b, &branches, i, param, value)?;
            changed = true;
        }
    }
    Ok(changed)
}

fn merge_successor(b: &mut IrBuilder<'_>, block: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let branch = term(m, block)?;
    let inst = m.require(branch)?;
    if inst.op() != IrOp::UnconditionalBranch {
        return Ok(false);
    }
    let next = inst.required_operand(0)?;
    if m.uses(next)?.nth(1).is_some() || m.uses(block)?.nth(1).is_some() {
        return Ok(false);
    }
    if next == block {
        return Err(IrError::InvalidControlFlow);
    }
    let params = m.block_params(next)?.collect::<Vec<_>>();
    let args = m.branch_arguments(branch)?.collect::<Vec<_>>();
    if params.len() != args.len() {
        return Err(IrError::InvalidControlFlow);
    }
    let mut current = m.require(next)?.first_decoration_or_child();
    while let Some(id) = current {
        let node = b.module().require(id)?;
        current = node.next();
        if node.op() != IrOp::Param {
            b.insert_with_undo(id, InsertLocation::AtEnd(block))?;
        }
    }
    for (param, arg) in params.into_iter().zip(args) {
        b.replace_uses(param, arg.ok_or(IrError::InvalidOperand)?)?;
    }
    b.retire_siblings(&[branch])?;
    b.retire_siblings(&[next])?;
    Ok(true)
}

fn simplify_loop(
    b: &mut IrBuilder<'_>,
    analysis: &mut Analysis,
    reach: &mut Option<ReachabilityContext>,
    func: InstId,
    id: InstId,
    options: CfgSimplificationOptions,
) -> Result<bool, IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let target = inst.required_operand(0)?;
    let end = inst.required_operand(1)?;
    let mut changed = false;
    if let Some(latch) = inst.checked_operand(2)?
        && m.uses(latch)?.nth(1).is_none()
    {
        retarget(b, id, 2, target)?;
        b.retire_siblings(&[latch])?;
        *analysis = Analysis::default();
        changed = true;
    }
    if analysis.dom.is_none() {
        analysis.dom = compute_dominator_tree(b.module(), func)?;
    }
    if options.remove_trivial_single_iteration_loops
        && is_trivial_single_iteration_loop(b.module(), analysis.dom.as_ref(), func, id)?
    {
        jump(b, id, target, Some(id))?;
        *analysis = Analysis::default();
        changed = true;
    } else if options.remove_side_effect_free_loops {
        if reach.is_none() {
            *reach = Some(ReachabilityContext::new(b.module(), func)?);
        }
        if !analysis.effects(
            b.module_mut(),
            reach.as_ref().expect("initialized reachability"),
            func,
            id,
        )? {
            if b.module().block_params(end)?.next().is_some() {
                return Err(IrError::InvalidControlFlow);
            }
            jump(b, id, end, None)?;
            *analysis = Analysis::default();
            changed = true;
        }
    }
    Ok(changed)
}

fn process_func(
    b: &mut IrBuilder<'_>,
    func: InstId,
    options: CfgSimplificationOptions,
) -> Result<bool, IrError> {
    let Some(entry) = b.module().children(func)?.next() else {
        return Ok(false);
    };
    let mut analysis = Analysis::default();
    let mut reach = None;
    let mut changed = false;
    loop {
        let mut work = vec![entry];
        let mut processed = HashSet::new();
        while !work.is_empty() {
            let block = work.swap_remove(0);
            if b.module().inst(block).is_none() {
                continue;
            }
            if block != entry {
                changed |= simplify_bool_params(b, block)?;
                changed |= remove_trivial_params(b, block)?;
            }
            let id = term(b.module(), block)?;
            match b.module().require(id)?.op().main_op() {
                IrOp::Loop => {
                    changed |= simplify_loop(b, &mut analysis, &mut reach, func, id, options)?
                }
                IrOp::IfElse if simplify_if(b, id)? => {
                    analysis = Analysis::default();
                    changed = true;
                }
                IrOp::Switch if simplify_switch(b, id)? => {
                    analysis = Analysis::default();
                    changed = true;
                }
                _ => {}
            }
            if merge_successor(b, block)? {
                analysis = Analysis::default();
                changed = true;
            }
            for succ in b.module().block_successors(block)? {
                let succ = succ.ok_or(IrError::InvalidControlFlow)?;
                if processed.insert(succ) {
                    work.push(succ);
                }
            }
        }
        if !remove_dead_blocks(b, func)? {
            break;
        }
        changed = true;
    }
    if changed {
        b.remove_cached_dominator_tree(func);
    }
    Ok(changed)
}

fn returned_func(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(m.get_generic_return_value(Some(id))?, |op| {
        op.main_op() == IrOp::Func
    })
}

pub fn simplify_cfg(
    module: &mut IrModule,
    options: CfgSimplificationOptions,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let m = b.module();
        let globals = m.children(m.root())?.collect::<Vec<_>>();
        let mut changed = false;
        for id in globals {
            if let Some(func) = returned_func(b.module(), id)? {
                changed |= process_func(b, func, options)?;
            }
        }
        Ok(changed)
    })
}

pub fn simplify_cfg_in_func(
    module: &mut IrModule,
    func: InstId,
    options: CfgSimplificationOptions,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| simplify_cfg_in_builder(b, func, options))
}

pub(crate) fn simplify_cfg_in_builder(
    b: &mut IrBuilder<'_>,
    func: InstId,
    options: CfgSimplificationOptions,
) -> Result<bool, IrError> {
    if b.module().require(func)?.op().main_op() == IrOp::Generic
        && let Some(inner) = returned_func(b.module(), func)?
    {
        // Like the code-bearing overload, only report changes to the wrapper.
        process_func(b, inner, options)?;
    }
    process_func(b, func, options)
}
