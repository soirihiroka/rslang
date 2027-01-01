// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-variable-scope-correction.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    ir_layout::cpu_or_cuda,
    ir_util::{get_block, is_address_inst},
};
use std::collections::{HashMap, HashSet};

fn storable(m: &IrModule, mut ty: Option<InstId>, target: i32) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    while let Some(id) = ty {
        if cpu_or_cuda(target)
            || m.match_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
            })?
            .is_some()
        {
            return Ok(true);
        }
        let inst = m.require(id)?;
        match inst.op() {
            IrOp::VectorType | IrOp::MatrixType | IrOp::StructType => return Ok(true),
            IrOp::ArrayType => {
                if !visited.insert(id) {
                    return Err(IrError::CyclicDependency);
                }
                ty = inst.checked_operand(0)?;
            }
            _ => return Ok(false),
        }
    }
    Ok(false)
}

fn spill(
    b: &mut IrBuilder<'_>,
    entry: InstId,
    inst: InstId,
    ty: InstId,
    uses: &[UseId],
) -> Result<(), IrError> {
    b.set_insert_location(InsertLocation::Before(entry));
    let ptr = b.emit_var(ty, None)?;
    b.set_insert_after(inst)?;
    b.emit_store(ptr, inst)?;
    for &edge in uses {
        b.set_insert_location(InsertLocation::Before(edge.user));
        let value = b.emit_load_as(Some(ty), ptr)?;
        b.replace_operand(edge, Some(value))?;
    }
    Ok(())
}

fn process(b: &mut IrBuilder<'_>, func: InstId, first: InstId, target: i32) -> Result<(), IrError> {
    let dom = b
        .find_or_create_dominator_tree(func)?
        .ok_or(IrError::InvalidControlFlow)?;
    let m = b.module();
    let mut loops = HashMap::new();
    let mut work = Vec::new();
    for block in m.children(func)? {
        let mut breaks = Vec::new();
        let mut parent = dom.immediate_dominator(block);
        while let Some(ancestor) = parent {
            if let Some(term) = m.block_terminator(ancestor)?
                && m.require(term)?.op() == IrOp::Loop
            {
                let exit = m.require(term)?.required_operand(1)?;
                if !dom.dominates(exit, block) {
                    breaks.push(exit);
                }
            }
            parent = dom.immediate_dominator(ancestor);
        }
        loops.insert(block, breaks);
        work.extend(m.children(block)?);
    }
    let entry = m
        .first_ordinary_inst(first)?
        .or(m.block_terminator(first)?)
        .ok_or(IrError::InvalidControlFlow)?;
    let mut index = 0;
    while let Some(&id) = work.get(index) {
        index += 1;
        let m = b.module();
        if m.inst(id).is_none() {
            continue;
        }
        let Some(block) = get_block(m, Some(id))? else {
            continue;
        };
        let Some(exits) = loops.get(&block) else {
            continue;
        };
        if exits.is_empty() {
            continue;
        }
        let mut uses = Vec::new();
        for edge in m.uses(id)? {
            if let Some(user) = get_block(m, Some(edge.user))?
                && exits.iter().any(|&exit| dom.dominates(exit, user))
            {
                uses.push(edge);
            }
        }
        if uses.is_empty() {
            continue;
        }
        if let Some(var) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Var)?
        {
            b.insert_with_undo(var, InsertLocation::Before(entry))?;
        } else if !is_address_inst(m, id)?
            && let Some(ty) = m.data_type(id)?
            && storable(m, Some(ty), target)?
        {
            spill(b, entry, id, ty, &uses)?;
        } else {
            for edge in uses {
                b.set_insert_location(InsertLocation::Before(edge.user));
                let copy = clone_inst(&mut IrCloneEnv::default(), b, id)?;
                b.replace_operand(edge, copy)?;
            }
            // Cloning can create fresh out-of-scope uses of earlier operands.
            work.extend(b.module().require(id)?.operands().flatten());
        }
    }
    Ok(())
}

/// Make loop-local definitions visible to uses dominated by the loop break
/// block on textual targets with lexical scoping.
pub fn apply_variable_scope_correction(m: &mut IrModule, target: i32) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let mut next = b.module().children(b.module().root())?.next();
        while let Some(id) = next {
            if let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            {
                let first = b.module().children(func)?.next();
                if let Some(first) = first {
                    process(b, func, first, target)?;
                }
            }
            next = b.module().require(id)?.next();
        }
        Ok(())
    })
}
