// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-check-out-of-bound-access.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};

fn check_array_access(
    module: &IrModule,
    sink: &mut DiagnosticSink,
    id: InstId,
) -> Result<(), IrDiagnosticError> {
    let inst = module.require(id)?;
    let Some(index) = module.match_id_through_attributed_type(
        inst.operands().nth(1).ok_or(IrError::InvalidOperand)?,
        |op| op.main_op() == IrOp::IntLit,
    )?
    else {
        return Ok(());
    };
    let mut base = module.data_type(inst.required_operand(0)?)?;
    if let Some(ptr) = module.match_through_attributed_type(base, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? {
        base = ptr.operands().next().ok_or(IrError::InvalidOperand)?;
    }
    let Some(array) = module.match_id_through_attributed_type(base, |op| {
        op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
    })?
    else {
        return Ok(());
    };
    let Some(size) = module
        .match_id_through_attributed_type(module.array_element_count(array)?, |op| {
            op.main_op() == IrOp::IntLit
        })?
    else {
        return Ok(());
    };
    let index = module.int_value(index)?;
    let size = module.int_value(size)?;
    if index < 0 || index >= size {
        emit_generated(
            sink,
            b"arrayIndexOutOfBounds",
            &[
                (
                    "index",
                    DiagnosticValue::Bytes(index.to_string().as_bytes()),
                ),
                ("size", DiagnosticValue::Bytes(size.to_string().as_bytes())),
                ("location", DiagnosticValue::Location(inst.source_loc)),
            ],
        )?;
    }
    Ok(())
}

pub fn check_for_out_of_bound_access(
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    for global in module.children(module.root())? {
        let Some(func) = module
            .match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        for block in module.children(func)? {
            for id in module.children(block)? {
                if matches!(
                    module.require(id)?.op(),
                    IrOp::GetElement | IrOp::GetElementPtr
                ) {
                    check_array_access(module, sink, id)?;
                }
            }
        }
    }
    Ok(())
}
