// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-error-handling.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

fn result_type(b: &mut IrBuilder<'_>, signature: InstId) -> Result<Option<InstId>, IrError> {
    let m = b.module();
    let Some(attr) = m.find_attr(signature, IrOp::FuncThrowTypeAttr)? else {
        return Ok(None);
    };
    let value = m.require(signature)?.checked_operand(0)?;
    let error = m.require(attr)?.checked_operand(0)?;
    b.get_type(IrOp::ResultType, &[value, error]).map(Some)
}

fn signature(m: &IrModule, func: InstId) -> Result<InstId, IrError> {
    m.data_type(func)?.ok_or(IrError::InvalidPayload)
}

fn process_func_type(b: &mut IrBuilder<'_>, ty: InstId) -> Result<(), IrError> {
    b.set_insert_location(InsertLocation::Before(ty));
    let Some(result) = result_type(b, ty)? else {
        return Ok(());
    };
    let m = b.module();
    let mut params = Vec::new();
    for param in m.function_type_params(ty)? {
        if m.match_through_attributed_type(param, |op| op.is_in(IrOp::FirstAttr, IrOp::LastAttr))?
            .is_some()
        {
            break;
        }
        params.push(param);
    }
    let lowered = b.func_type_from_operands(Some(result), &params, None)?;
    b.replace_uses(ty, lowered)?;
    b.retire_siblings(&[ty])
}

fn process_try_call(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let success = inst.required_operand(0)?;
    let failure = inst.required_operand(1)?;
    let callee = inst.required_operand(2)?;
    let args = inst.operands().skip(3).collect::<Vec<_>>();
    let ty = signature(m, callee)?;
    b.set_insert_location(InsertLocation::Before(id));
    let result = result_type(b, ty)?.ok_or(IrError::InvalidPayload)?;
    let call = b.emit_call(Some(result), callee, &args)?;
    b.transfer_decorations(id, call)?;
    let is_error = b.emit_is_result_error(call)?;
    let has_error_param = b.module().block_params(failure)?.next().is_some();
    if has_error_param {
        // IfElse cannot pass an argument, so branch through a block that can.
        let jump = b.create_block()?;
        let branch = b.emit_if(is_error, jump, success)?;
        let parent = b
            .module()
            .require(branch)?
            .parent()
            .ok_or(IrError::InvalidControlFlow)?;
        b.insert_with_undo(jump, InsertLocation::After(parent))?;
        b.set_insert_location(InsertLocation::AtEnd(jump));
        let error = b.emit_get_result_error(call)?;
        b.emit_branch(failure, &[Some(error)])?;
    } else {
        b.emit_if(is_error, failure, success)?;
    }
    let first = b
        .module()
        .first_ordinary_inst(success)?
        .ok_or(IrError::InvalidControlFlow)?;
    let param = b
        .module()
        .block_params(success)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::Before(first));
    let value = b.emit_get_result_value(call)?;
    b.replace_uses(param, value)?;
    b.retire_siblings(&[param])?;
    b.retire_siblings(&[id])
}

fn process_exit(b: &mut IrBuilder<'_>, id: InstId, throwing: bool) -> Result<(), IrError> {
    let Some(func) = b.module().parent_func(id)? else {
        return if throwing {
            Err(IrError::InvalidControlFlow)
        } else {
            Ok(())
        };
    };
    b.set_insert_location(InsertLocation::Before(id));
    let ty = signature(b.module(), func)?;
    let Some(result) = result_type(b, ty)? else {
        return if throwing {
            Err(IrError::InvalidPayload)
        } else {
            Ok(())
        };
    };
    let value = b.module().require(id)?.checked_operand(0)?;
    let wrapped = if throwing {
        b.emit_make_result_error(result, value)?
    } else {
        b.emit_make_result_value(result, value)?
    };
    b.emit_return_value(Some(wrapped))?;
    b.retire_siblings(&[id])
}

/// Lower throwing control flow while the original callee signatures are available.
/// Replace the function types only once every call and exit has been visited.
pub fn lower_error_handling(
    module: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut types = Vec::new();
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            match b.module().require(id)?.op() {
                IrOp::TryCall => process_try_call(b, id)?,
                IrOp::Return => process_exit(b, id, false)?,
                IrOp::Throw => process_exit(b, id, true)?,
                IrOp::FuncType => types.push(id),
                _ => {}
            }
            Ok(())
        })?;
        for ty in types {
            process_func_type(b, ty)?;
        }
        Ok(())
    })
}
