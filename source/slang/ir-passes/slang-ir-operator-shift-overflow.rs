// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-operator-shift-overflow.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_layout::{LayoutError, get_natural_size_and_alignment},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};

fn element_size(m: &mut IrModule, ty: InstId) -> Result<Option<i64>, IrError> {
    let element = if let Some(shape) = m.match_through_attributed_type(Some(ty), |op| {
        matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
    })? {
        shape.required_operand(0)?
    } else {
        ty
    };
    match get_natural_size_and_alignment(m, None, element) {
        Ok(layout) => Ok(Some(layout.size)),
        Err(LayoutError::Ir(error)) => Err(error),
        Err(_) => Ok(None),
    }
}

fn check_shift(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
    id: InstId,
) -> Result<(), IrDiagnosticError> {
    let shift = m.require(id)?;
    let location = shift.source_loc;
    let lhs = m
        .data_type(shift.required_operand(0)?)?
        .ok_or(IrError::InvalidOperand)?;
    let Some(width) = element_size(m, lhs)? else {
        return Ok(());
    };
    let rhs = m
        .require(id)?
        .operands()
        .nth(1)
        .ok_or(IrError::InvalidOperand)?;
    if let Some(lit) = m.match_id_through_attributed_type(rhs, |op| op.main_op() == IrOp::IntLit)? {
        let amount = m.int_value(lit)?;
        if width.wrapping_mul(8) <= amount {
            let subject = m.diagnostic_subject(lhs)?;
            emit_generated(
                sink,
                b"operatorShiftLeftOverflow",
                &[
                    ("lhsType", Value::IrInst(&subject)),
                    ("shiftAmount", Value::Integer(amount)),
                    ("location", Value::Location(location)),
                ],
            )?;
        }
    } else if width < 4 {
        let rhs_ty = m
            .data_type(rhs.ok_or(IrError::InvalidOperand)?)?
            .ok_or(IrError::InvalidOperand)?;
        if element_size(m, rhs_ty)?.is_some_and(|rhs| rhs > width) {
            let subject = m.diagnostic_subject(lhs)?;
            emit_generated(
                sink,
                b"operatorShiftOnNarrowType",
                &[
                    ("lhsType", Value::IrInst(&subject)),
                    ("location", Value::Location(location)),
                ],
            )?;
        }
    }
    Ok(())
}

pub fn check_for_operator_shift_overflow(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    // Computing a natural layout adds decorations. Only original child
    // instructions participate in this walk, never the new decorations.
    let mut pending = vec![module.root()];
    while let Some(id) = pending.pop() {
        if let Some(code) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })? {
            let mut shifts = Vec::new();
            for block in module.children(code)? {
                for child in module.children(block)? {
                    if module.require(child)?.op() == IrOp::Lsh {
                        shifts.push(child)
                    }
                }
            }
            for shift in shifts {
                check_shift(module, sink, shift)?;
            }
        }
        let start = pending.len();
        pending.extend(module.children(id)?);
        pending[start..].reverse();
    }
    Ok(())
}
