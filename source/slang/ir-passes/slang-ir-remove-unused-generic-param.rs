// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-remove-unused-generic-param.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseSlot},
    ir_insts_info::IrOp,
};

fn specializations(m: &IrModule, generic: InstId) -> Result<Vec<InstId>, IrError> {
    let mut result = Vec::new();
    for edge in m.uses(generic)? {
        if edge.slot == UseSlot::Operand(0) && m.require(edge.user)?.op() == IrOp::Specialize {
            result.push(edge.user);
        }
    }
    Ok(result)
}

fn hoist_independent_result(
    b: &mut IrBuilder<'_>,
    generic: InstId,
    result: InstId,
) -> Result<(), IrError> {
    let block = b
        .module()
        .children(generic)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    let mut current = b.module().first_ordinary_inst(block)?;
    while let Some(id) = current {
        let inst = b.module().require(id)?;
        if inst.op() == IrOp::Return {
            break;
        }
        current = inst.next();
        b.insert_with_undo(id, InsertLocation::Before(generic))?;
    }

    // The pinned pass hoists the body before checking for immutable witness
    // table references. Such a reference prevents all use replacements.
    let specs = specializations(b.module(), generic)?;
    for &spec in &specs {
        for edge in b.module().uses(spec)? {
            if b.module().require(edge.user)?.op() == IrOp::WitnessTable {
                return Ok(());
            }
        }
    }
    for spec in specs {
        b.replace_uses(spec, result)?;
    }
    b.replace_uses(generic, result)?;
    b.retire_siblings(&[generic])
}

fn process_generic(b: &mut IrBuilder<'_>, generic: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let result = m
        .generic_return_value(generic)?
        .ok_or(IrError::InvalidOperand)?;
    // A function signature may be required by its interface even when it
    // doesn't mention all of its generic parameters.
    if !matches!(m.require(result)?.op(), IrOp::StructType | IrOp::ClassType)
        || m.find_decoration_matching(result, |op| op.main_op() == IrOp::TargetIntrinsicDecoration)?
            .is_some()
    {
        return Ok(false);
    }
    let mut keep = Vec::new();
    let mut remove = Vec::new();
    for (i, param) in m.entry_params(generic)?.enumerate() {
        if m.uses(param)?.next().is_some() {
            keep.push(i);
        } else {
            remove.push(param);
        }
    }
    if remove.is_empty() {
        return Ok(false);
    }
    if keep.is_empty() {
        hoist_independent_result(b, generic, result)?;
    } else {
        for spec in specializations(m, generic)? {
            let inst = b.module().require(spec)?;
            let ty = inst.full_type();
            let mut args = Vec::with_capacity(keep.len());
            for &i in &keep {
                args.push(inst.checked_operand(i + 1)?);
            }
            b.set_insert_location(InsertLocation::Before(spec));
            let new_spec = b.emit_specialize(ty, generic, &args)?;
            b.transfer_decorations(spec, new_spec)?;
            b.replace_uses(spec, new_spec)?;
            b.retire_siblings(&[spec])?;
        }
        b.retire_siblings(&remove)?;
    }
    Ok(true)
}

pub fn remove_unused_generic_param(module: &mut IrModule) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut changed = false;
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            if let Some(generic) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
            {
                changed |= process_generic(b, generic)?;
            }
            // The native iterator follows the current node's next link,
            // which is cleared when the entire generic was removed.
            current = b.module().inst(id).and_then(|inst| inst.next());
        }
        Ok(changed)
    })
}
