// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-buffer-load-arg.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_defer_buffer_load::{
        is_memory_location_unmodified_between_load_and_user, is_type_preferrable_to_defer_load,
    },
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
    ir_specialize_function_call::{
        FunctionCallSpecializeCondition, SpecializationTarget, specialize_function_calls,
    },
    ir_util::{get_root_addr, is_pointer_to_immutable_location, is_user_pointer_type},
};

struct BufferLoad(LayoutTarget);

impl FunctionCallSpecializeCondition for BufferLoad {
    fn does_param_want_specialization(
        &mut self,
        m: &mut IrModule,
        param: InstId,
        value: Option<InstId>,
        call: InstId,
    ) -> Result<bool, IrError> {
        let ty = m
            .unwrap_attributed_type(m.data_type(param)?)?
            .ok_or(IrError::InvalidOperand)?;
        if !is_type_preferrable_to_defer_load(m, self.0, ty)? {
            return Ok(false);
        }
        let mut value = value.ok_or(IrError::InvalidOperand)?;
        loop {
            if is_user_pointer_type(m, m.data_type(value)?)? {
                break;
            }
            let Some(id) = m.match_id_through_attributed_type(Some(value), |op| {
                matches!(
                    op.main_op(),
                    IrOp::GetElement
                        | IrOp::StructuredBufferLoad
                        | IrOp::ByteAddressBufferLoad
                        | IrOp::FieldExtract
                        | IrOp::GetElementPtr
                        | IrOp::RWStructuredBufferGetElementPtr
                        | IrOp::FieldAddress
                        | IrOp::Load
                )
            })?
            else {
                break;
            };
            let node = m.require(id)?;
            // Moving a byte-address load can lose offset alignment information
            // or cross an intervening store to the buffer.
            if node.op() == IrOp::ByteAddressBufferLoad {
                return Ok(false);
            }
            value = node.required_operand(0)?;
            if node.op() == IrOp::Load
                && !is_pointer_to_immutable_location(m, get_root_addr(m, value)?)?
                && !is_memory_location_unmodified_between_load_and_user(
                    m,
                    Some(self.0.target),
                    id,
                    call,
                )?
            {
                return Ok(false);
            }
        }
        Ok(m.match_through_attributed_type(Some(value), |op| {
            matches!(
                op.main_op(),
                IrOp::GlobalParam | IrOp::CastDescriptorHandleToResource
            )
        })?
        .is_some()
            || is_user_pointer_type(m, m.data_type(value)?)?)
    }
}

pub fn specialize_funcs_for_buffer_load_args(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<(), IrDiagnosticError> {
    specialize_function_calls(m, target, &mut BufferLoad(target.program.layout))?;
    Ok(())
}
