// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-single-return.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_simplify_cfg::{CfgSimplificationOptions, simplify_cfg_in_builder},
};

pub fn get_return_count(module: &IrModule, func: InstId) -> Result<i32, IrError> {
    let mut count = 0;
    for block in module.children(func)? {
        for child in module.children(block)? {
            if module.require(child)?.op() == IrOp::Return {
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn is_single_return_func(module: &IrModule, func: InstId) -> Result<bool, IrError> {
    Ok(get_return_count(module, func)? == 1)
}

/// Route returns through the break block of a new outer loop. A later pass
/// can then handle these edges just like other multi-level breaks.
pub fn convert_func_to_single_return_form(
    module: &mut IrModule,
    func: InstId,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        simplify_cfg_in_builder(b, func, CfgSimplificationOptions::fast())?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        let on_break = b.emit_block()?;
        let exit = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(on_break));
        let m = b.module();
        let sig = m
            .match_through_attributed_type(m.data_type(func)?, |op| op.main_op() == IrOp::FuncType)?
            .ok_or(IrError::InvalidInstruction)?;
        let result = sig.required_operand(0)?;
        let value = if m.require(result)?.op() == IrOp::VoidType {
            None
        } else {
            let loc = m.require(func)?.source_loc;
            let param = b.emit_param(Some(result))?;
            b.set_inst_source_loc(param, loc)?;
            Some(param)
        };
        b.emit_branch(exit, &[])?;

        let entry = b
            .module()
            .children(func)?
            .next()
            .ok_or(IrError::InvalidControlFlow)?;
        let header = b.create_block()?;
        b.insert_with_undo(header, InsertLocation::Before(entry))?;
        b.set_insert_location(InsertLocation::AtEnd(header));
        let params = b.module().block_params(entry)?.collect::<Vec<_>>();
        for param in params {
            b.insert_with_undo(param, InsertLocation::AtEnd(header))?;
        }
        b.emit_loop(entry, on_break, entry, &[])?;

        b.process_inst_worklist_from(
            func,
            |b, id, _| -> Result<(), IrError> {
                let inst = b.module().require(id)?;
                if inst.op() != IrOp::Return {
                    return Ok(());
                }
                let arg = if inst.operand_count() == 0 {
                    Some(b.get_void_value(None)?)
                } else {
                    inst.checked_operand(0)?
                };
                b.set_insert_location(InsertLocation::Before(id));
                let args = [arg];
                b.emit_branch(on_break, if value.is_some() { &args } else { &[] })?;
                b.retire_siblings(&[id])
            },
            false,
        )?;
        b.set_insert_location(InsertLocation::AtEnd(exit));
        if let Some(value) = value {
            b.emit_return_value(Some(value))?;
        } else {
            b.emit_return()?;
        }
        Ok(())
    })
}
