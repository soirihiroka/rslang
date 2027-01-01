// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-uniform-buffer-load.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::struct_fields,
};

fn uniform_buffer(m: &IrModule, load: InstId) -> Result<Option<InstId>, IrError> {
    let ptr = m.require(load)?.required_operand(0)?;
    m.match_id_through_attributed_type(m.data_type(ptr)?, |op| {
        op.main_op() == IrOp::ConstantBufferType
    })
}

/// Turn a whole constant-buffer load into field loads followed by MakeStruct.
/// Slang leaves the old load in the graph for dead code elimination.
pub fn legalize_uniform_buffer_load(module: &mut IrModule) -> Result<(), IrError> {
    let mut loads = Vec::new();
    for global in module.children(module.root())? {
        let Some(code) = module.match_id_through_attributed_type(Some(global), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })?
        else {
            continue;
        };
        for block in module.children(code)? {
            for id in module.children(block)? {
                if let Some(load) = module
                    .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Load)?
                    && uniform_buffer(module, load)?.is_some()
                {
                    loads.push(load);
                }
            }
        }
    }
    IrBuilder::new(module).transact(|b| {
        for load in loads {
            let m = b.module();
            let buffer = uniform_buffer(m, load)?.ok_or(IrError::InvalidInstruction)?;
            let element = m
                .require(buffer)?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?;
            let Some(structure) =
                m.match_id_through_attributed_type(element, |op| op.main_op() == IrOp::StructType)?
            else {
                continue;
            };
            let ptr = m.require(load)?.required_operand(0)?;
            let fields = struct_fields(m, structure)?.collect::<Result<Vec<_>, _>>()?;
            b.set_insert_location(InsertLocation::Before(load));
            let mut values = Vec::with_capacity(fields.len());
            for (field, ty) in fields {
                let key = b.module().require(field)?.required_operand(0)?;
                let pointer = b.get_type(IrOp::PtrType, &[ty])?;
                let address = b.emit_field_address_as(pointer, ptr, key)?;
                values.push(Some(b.emit_load(address)?));
            }
            let value = b.emit_make_struct(Some(structure), &values)?;
            b.replace_uses(load, value)?;
        }
        Ok(())
    })
}
