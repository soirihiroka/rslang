// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-arrays.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_specialize_function_call::{
        FunctionCallSpecializeCondition, SpecializationTarget, specialize_function_calls,
    },
};

struct ArrayParameter;

impl FunctionCallSpecializeCondition for ArrayParameter {
    fn does_param_want_specialization(
        &mut self,
        _m: &mut IrModule,
        _param: InstId,
        _value: Option<InstId>,
        _call: InstId,
    ) -> Result<bool, IrError> {
        Ok(false)
    }

    fn does_param_type_want_specialization(
        &mut self,
        m: &mut IrModule,
        param: InstId,
        value: Option<InstId>,
    ) -> Result<bool, IrError> {
        let mut formal = m.data_type(param)?;
        let mut actual = m.data_type(value.ok_or(IrError::InvalidOperand)?)?;
        if let Some(pointer) = m.match_through_attributed_type(formal, |op| {
            op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
                || op.main_op() == IrOp::RefParamType
                || op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
        })? {
            formal = pointer.checked_operand(0)?;
            actual = IrBuilder::new(m).try_get_pointed_to_type(actual)?;
            if actual.is_none() {
                return Err(IrError::InvalidOperand);
            }
        }
        if m.match_through_attributed_type(formal, |op| op.main_op() == IrOp::UnsizedArrayType)?
            .is_none()
        {
            return Ok(false);
        }
        let Some(array) =
            m.match_through_attributed_type(actual, |op| op.main_op() == IrOp::ArrayType)?
        else {
            return Ok(false);
        };
        Ok(
            m.match_through_attributed_type(array.checked_operand(1)?, |op| {
                op.main_op() == IrOp::IntLit
            })?
            .is_some(),
        )
    }
}

pub fn specialize_array_parameters(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<(), IrDiagnosticError> {
    specialize_function_calls(m, target, &mut ArrayParameter)?;
    Ok(())
}
