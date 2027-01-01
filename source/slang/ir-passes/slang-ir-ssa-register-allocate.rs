// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-ssa-register-allocate.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_eliminate_phis::PhiEliminationOptions,
    ir_insts_info::IrOp,
    ir_reachability::ReachabilityContext,
    ir_util::get_param_index_in_block,
};
use indexmap::{IndexMap, IndexSet};
use std::sync::Arc;

#[derive(Debug)]
pub struct RegisterInfo {
    pub ty: InstId,
    pub insts: Vec<InstId>,
}
#[derive(Debug, Default)]
pub struct RegisterAllocationResult {
    pub map_type_to_register_list: IndexMap<InstId, Vec<Arc<RegisterInfo>>>,
    pub map_inst_to_register: IndexMap<InstId, Arc<RegisterInfo>>,
}

fn selected(
    m: &IrModule,
    entry: InstId,
    id: InstId,
    options: PhiEliminationOptions,
) -> Result<bool, IrError> {
    let inst = m.require(id)?;
    match inst.op() {
        IrOp::Param if inst.parent() != Some(entry) => options
            .should_eliminate_phi_for_type(m, inst.full_type().ok_or(IrError::InvalidPayload)?),
        IrOp::UpdateElement => Ok(true),
        _ => Ok(false),
    }
}

fn preferred(m: &IrModule, reg: &RegisterInfo, id: InstId) -> Result<usize, IrError> {
    let name = m.name_hint(id)?;
    let mut score = 0;
    for &other in &reg.insts {
        let updates = |a, b| -> Result<bool, IrError> {
            let inst = m.require(a)?;
            Ok(inst.op() == IrOp::UpdateElement && inst.checked_operand(0)? == Some(b))
        };
        if updates(id, other)?
            || updates(other, id)?
            || name.is_some() && name == m.name_hint(other)?
        {
            score += 1;
        }
    }
    Ok(score)
}

fn can_coalesce(m: &IrModule, a: InstId, b: InstId) -> Result<bool, IrError> {
    let x = m.require(a)?;
    let y = m.require(b)?;
    if x.parent() == y.parent() && x.op() == IrOp::Param && y.op() == IrOp::Param {
        return Ok(false);
    }
    Ok(match (m.name_hint(a)?, m.name_hint(b)?) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    })
}

fn after_assignment(
    m: &IrModule,
    dom: &DominatorTree,
    user: InstId,
    param: InstId,
    arg: InstId,
) -> Result<bool, IrError> {
    if m.require(param)?.op() != IrOp::Param {
        return Ok(false);
    }
    let mut branch = None;
    for edge in m.uses(arg)? {
        if m.require(edge.user)?.op() == IrOp::UnconditionalBranch
            && branch.replace(edge.user).is_some()
        {
            return Ok(false);
        }
    }
    let Some(branch) = branch else {
        return Ok(false);
    };
    if m.require(param)?.parent() != m.require(branch)?.checked_operand(0)? {
        return Ok(false);
    }
    let Ok(index) = usize::try_from(get_param_index_in_block(m, param)?) else {
        return Ok(false);
    };
    if m.branch_arguments(branch)?.nth(index).flatten() != Some(arg) {
        return Ok(false);
    }
    Ok(!dom.dominates_inst(m, arg, user)?)
}

fn interferes(
    m: &IrModule,
    dom: &DominatorTree,
    reach: &ReachabilityContext,
    active: &IndexSet<InstId>,
    reg: &RegisterInfo,
    id: InstId,
) -> Result<bool, IrError> {
    for &existing in &reg.insts {
        if !active.contains(&existing) {
            continue;
        }
        for edge in m.uses(existing)? {
            if edge.user == id {
                continue;
            }
            if (!can_coalesce(m, existing, id)? || reach.is_inst_reachable(m, id, edge.user)?)
                && !after_assignment(m, dom, edge.user, existing, id)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Allocate storage in dominator-tree order. With no selected instructions
/// the caller's existing tree is left untouched.
pub fn allocate_registers_for_func(
    m: &IrModule,
    func: InstId,
    in_out_dom: &mut Option<Arc<DominatorTree>>,
    options: PhiEliminationOptions,
) -> Result<RegisterAllocationResult, IrError> {
    let mut result = RegisterAllocationResult::default();
    let Some(entry) = m.children(func)?.next() else {
        return Ok(result);
    };
    let mut selected_insts = std::collections::HashSet::new();
    for block in m.children(func)? {
        for id in m.children(block)? {
            if selected(m, entry, id, options)? {
                selected_insts.insert(id);
            }
        }
    }
    if selected_insts.is_empty() {
        return Ok(result);
    }
    let reach = ReachabilityContext::new(m, func)?;
    let dom = compute_dominator_tree(m, func)?.ok_or(IrError::InvalidControlFlow)?;
    let mut active = IndexSet::new();
    let mut stack = vec![(entry, 0)];
    while let Some((block, count)) = stack.pop() {
        active.truncate(count);
        for id in m.children(block)? {
            if !selected_insts.contains(&id) {
                continue;
            }
            let ty = m.require(id)?.full_type().ok_or(IrError::InvalidPayload)?;
            let regs = result.map_type_to_register_list.entry(ty).or_default();
            let mut best = None;
            for (i, reg) in regs.iter().enumerate() {
                if interferes(m, &dom, &reach, &active, reg, id)? {
                    continue;
                }
                let score = preferred(m, reg, id)?;
                if best.is_none_or(|(_, previous)| score > previous) {
                    best = Some((i, score));
                }
            }
            if let Some((i, _)) = best {
                Arc::get_mut(&mut regs[i])
                    .expect("registers are private until allocation finishes")
                    .insts
                    .push(id);
            } else {
                regs.push(Arc::new(RegisterInfo {
                    ty,
                    insts: vec![id],
                }));
            }
            active.insert(id);
        }
        stack.extend(
            dom.immediately_dominated_blocks(block)
                .map(|child| (child, active.len())),
        );
    }
    for regs in result.map_type_to_register_list.values() {
        for reg in regs {
            for &id in &reg.insts {
                result.map_inst_to_register.insert(id, Arc::clone(reg));
            }
        }
    }
    *in_out_dom = Some(Arc::new(dom));
    Ok(result)
}
