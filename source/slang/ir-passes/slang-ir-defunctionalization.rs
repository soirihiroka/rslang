// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-defunctionalization.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_specialize_function_call::{
        FunctionCallSpecializeCondition, SpecializationTarget, specialize_function_calls,
    },
};

struct FunctionParameter;

impl FunctionCallSpecializeCondition for FunctionParameter {
    fn does_param_want_specialization(
        &mut self,
        m: &mut IrModule,
        param: InstId,
        _value: Option<InstId>,
        _call: InstId,
    ) -> Result<bool, IrError> {
        Ok(m.match_through_attributed_type(m.data_type(param)?, |op| {
            op.main_op() == IrOp::FuncType
        })?
        .is_some())
    }
}

pub fn specialize_higher_order_parameters(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<bool, IrDiagnosticError> {
    let mut changed = false;
    while specialize_function_calls(m, target, &mut FunctionParameter)? {
        changed = true;
    }
    Ok(changed)
}
