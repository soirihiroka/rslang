// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-thread-switch-on-constant-phi.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, SideEffectAnalysisOptions, UseId,
        UseSlot,
    },
    ir_dce::eliminate_dead_code_from,
    ir_insts_info::IrOp,
    ir_simplify_cfg::{CfgSimplificationOptions, simplify_cfg_in_builder},
    ir_util::get_block,
};
use indexmap::IndexSet;
use std::collections::HashSet;

const MAX_THREADABLE_CASES: usize = 64;
const MAX_CHAIN_BLOCKS: usize = 128;

struct Plan {
    switch: InstId,
    selector: InstId,
    merge: InstId,
    result: Option<InstId>,
    chain: IndexSet<InstId>,
    arms: Vec<(InstId, InstId)>,
}

fn branch(m: &IrModule, block: InstId) -> Result<Option<InstId>, IrError> {
    let Some(id) = m.block_terminator(block)? else {
        return Ok(None);
    };
    Ok((m.require(id)?.op() == IrOp::UnconditionalBranch).then_some(id))
}

fn structural(
    m: &IrModule,
    block: InstId,
    switch: InstId,
    reject_if: bool,
) -> Result<bool, IrError> {
    for edge in m.uses(block)? {
        if edge.user == switch {
            continue;
        }
        let op = m.require(edge.user)?.op();
        if matches!(op, IrOp::Loop | IrOp::Switch) || (reject_if && op == IrOp::IfElse) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn sole_param(m: &IrModule, block: InstId) -> Result<Option<InstId>, IrError> {
    let mut params = m.block_params(block)?;
    let first = params.next();
    Ok(if params.next().is_none() { first } else { None })
}

fn case_for(m: &IrModule, switch: InstId, value: i64) -> Result<Option<InstId>, IrError> {
    let node = m.require(switch)?;
    for i in (3..node.operand_count() as usize).step_by(2) {
        let Some(key) = m.match_id_through_attributed_type(node.checked_operand(i)?, |op| {
            op.main_op() == IrOp::IntLit
        })?
        else {
            return Ok(None);
        };
        if m.int_value(key)? == value {
            return node.checked_operand(i + 1);
        }
    }
    // Reaching the default would leave an explicit case unaccounted for.
    Ok(None)
}

fn threadable(m: &IrModule, case: InstId, merge: InstId, switch: InstId) -> Result<bool, IrError> {
    if m.block_predecessors(case)?
        .collect::<Result<Vec<_>, _>>()?
        .len()
        != 1
        || structural(m, case, switch, true)?
    {
        return Ok(false);
    }
    let Some(term) = branch(m, case)? else {
        return Ok(false);
    };
    Ok(m.require(term)?.checked_operand(0)? == Some(merge) && m.branch_arguments(term)?.len() == 1)
}

fn forwards(m: &IrModule, block: InstId, param: InstId) -> Result<bool, IrError> {
    if sole_param(m, block)? != Some(param) {
        return Ok(false);
    }
    let Some(term) = branch(m, block)? else {
        return Ok(false);
    };
    let mut next = m.first_ordinary_inst(block)?;
    while let Some(id) = next {
        if id == term {
            break;
        }
        let inst = m.require(id)?;
        if inst.op() != IrOp::DebugLine {
            return Ok(false);
        }
        next = inst.next();
    }
    Ok(m.branch_arguments(term)?.any(|arg| arg == Some(param))
        && m.uses(param)?.all(|edge| edge.user == term))
}

fn plan(m: &mut IrModule, switch: InstId) -> Result<Option<Plan>, IrError> {
    let node = m.require(switch)?;
    let Some(header) =
        m.match_id_through_attributed_type(node.parent(), |op| op.main_op() == IrOp::Block)?
    else {
        return Ok(None);
    };
    let count = node
        .operand_count()
        .checked_sub(3)
        .ok_or(IrError::InvalidOperand)? as usize
        / 2;
    if !(1..=MAX_THREADABLE_CASES).contains(&count) {
        return Ok(None);
    }
    let Some(selector) = m.match_id_through_attributed_type(node.checked_operand(0)?, |op| {
        op.main_op() == IrOp::Param
    })?
    else {
        return Ok(None);
    };
    let parent = m
        .require(header)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    if m.require(selector)?.parent() != Some(header)
        || m.children(parent)?.next() == Some(header)
        || structural(m, header, switch, false)?
        || m.uses(selector)?.any(|edge| edge.user != switch)
    {
        return Ok(None);
    }
    let Some(merge) = node.checked_operand(1)? else {
        return Ok(None);
    };
    let Some(result_param) = sole_param(m, merge)? else {
        return Ok(None);
    };
    let result = m.require(result_param)?.full_type();
    let mut chain = IndexSet::from([header]);
    let mut arms = Vec::new();
    let mut constants = HashSet::new();
    let mut index = 0;
    while index < chain.len() {
        let block = chain[index];
        index += 1;
        if sole_param(m, block)?.is_none() {
            return Ok(None);
        }
        // Each block in the forwarding chain has exactly one parameter, at slot zero.
        for pred in m.block_predecessors(block)? {
            let Some(pred) = pred? else { return Ok(None) };
            let Some(br) = branch(m, pred)? else {
                return Ok(None);
            };
            let arg = m.branch_arguments(br)?.next().flatten();
            if let Some(lit) =
                m.match_id_through_attributed_type(arg, |op| op.main_op() == IrOp::IntLit)?
            {
                let value = m.int_value(lit)?;
                let Some(case) = case_for(m, switch, value)? else {
                    return Ok(None);
                };
                if !constants.insert(value) || !threadable(m, case, merge, switch)? {
                    return Ok(None);
                }
                arms.push((br, case));
            } else if let Some(param) =
                m.match_id_through_attributed_type(arg, |op| op.main_op() == IrOp::Param)?
            {
                let Some(source) = m
                    .match_id_through_attributed_type(m.require(param)?.parent(), |op| {
                        op.main_op() == IrOp::Block
                    })?
                else {
                    return Ok(None);
                };
                if structural(m, source, switch, false)? || !forwards(m, source, param)? {
                    return Ok(None);
                }
                if chain.insert(source) && chain.len() > MAX_CHAIN_BLOCKS {
                    return Ok(None);
                }
            } else {
                return Ok(None);
            }
        }
    }
    if arms.len() != count {
        return Ok(None);
    }
    let dead_default = match node.checked_operand(2)? {
        Some(id)
            if id != merge
                && m.block_predecessors(id)?
                    .collect::<Result<Vec<_>, _>>()?
                    .len()
                    == 1 =>
        {
            Some(id)
        }
        _ => None,
    };
    let mut next = m.first_ordinary_inst(header)?;
    while let Some(id) = next {
        if id == switch {
            break;
        }
        if m.might_have_side_effects(id, SideEffectAnalysisOptions::None, None)? {
            return Ok(None);
        }
        for edge in m.uses(id)? {
            if edge.user == switch {
                continue;
            }
            let user_block = get_block(m, Some(edge.user))?;
            if user_block != Some(header) && user_block != dead_default {
                return Ok(None);
            }
        }
        next = m.require(id)?.next();
    }
    Ok(Some(Plan {
        switch,
        selector,
        merge,
        result,
        chain,
        arms,
    }))
}

fn rewrite(
    b: &mut IrBuilder<'_>,
    id: InstId,
    target: InstId,
    args: &[Option<InstId>],
) -> Result<(), IrError> {
    b.set_insert_location(InsertLocation::Before(id));
    b.emit_branch(target, args)?;
    b.retire_siblings(&[id])
}

fn apply(b: &mut IrBuilder<'_>, plan: Plan) -> Result<(), IrError> {
    for (arm, case) in plan.arms {
        let m = b.module();
        let target = m.require(arm)?.required_operand(0)?;
        let term = branch(m, case)?.ok_or(IrError::InvalidControlFlow)?;
        let value = m
            .branch_arguments(term)?
            .next()
            .ok_or(IrError::InvalidOperand)?;
        rewrite(b, term, target, &[value])?;
        rewrite(b, arm, case, &[])?;
    }
    for block in plan.chain {
        let param = sole_param(b.module(), block)?.ok_or(IrError::InvalidControlFlow)?;
        b.set_use_exact(
            UseId {
                user: param,
                slot: UseSlot::FullType,
            },
            plan.result,
        )?;
    }
    rewrite(b, plan.switch, plan.merge, &[Some(plan.selector)])
}

/// Move the case bodies to the selecting arms. The original tag parameters
/// now forward case results into the common continuation.
pub fn thread_switch_on_constant_phi(module: &mut IrModule) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        let mut changed = false;
        for global in globals {
            let m = b.module();
            let Some(func) = m.match_id_through_attributed_type(Some(global), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })?
            else {
                continue;
            };
            let mut switches = Vec::new();
            for block in m.children(func)? {
                if let Some(switch) = m
                    .match_id_through_attributed_type(m.block_terminator(block)?, |op| {
                        op.main_op() == IrOp::Switch
                    })?
                {
                    switches.push(switch);
                }
            }
            let mut modified = false;
            for switch in switches {
                if let Some(plan) = plan(b.module_mut(), switch)? {
                    apply(b, plan)?;
                    modified = true;
                }
            }
            if modified {
                simplify_cfg_in_builder(b, func, CfgSimplificationOptions::fast())?;
                eliminate_dead_code_from(b, func, Default::default())?;
                changed = true;
            }
        }
        Ok(changed)
    })
}
