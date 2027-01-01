// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-coopvec.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};
use indexmap::IndexMap;

fn vector_type(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(m.data_type(id)?, |op| op.main_op() == IrOp::CoopVectorType)
}

fn array_type(
    b: &mut IrBuilder<'_>,
    types: &mut IndexMap<InstId, InstId>,
    ty: InstId,
) -> Result<InstId, IrError> {
    if let Some(&array) = types.get(&ty) {
        return Ok(array);
    }
    let vector = b.module().require(ty)?;
    let element = vector.checked_operand(0)?;
    let count = vector.checked_operand(1)?;
    let array = b.get_array_type_base(IrOp::ArrayType, element, count, None)?;
    let name = b.get_string_value(b"CoopVec")?;
    b.add_decoration(array, IrOp::NameHintDecoration, &[Some(name)])?;
    types.insert(ty, array);
    Ok(array)
}

fn entrywise(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    if vector_type(m, id)?.is_none() {
        return Ok(());
    }
    let inst = m.require(id)?;
    let ty = inst.full_type().ok_or(IrError::InvalidPayload)?;
    let op = inst.op();
    let mut operands = Vec::new();
    let mut result_shape = None;
    for operand in inst.operands() {
        let value = operand.ok_or(IrError::InvalidOperand)?;
        let shape = if let Some(cv) = vector_type(m, value)? {
            let vector = m.require(cv)?;
            let width = m.int_value(vector.required_operand(1)?)?;
            let element = vector.required_operand(0)?;
            result_shape = Some((width, element));
            Some((width, element))
        } else {
            None
        };
        operands.push((value, shape));
    }
    // The last cooperative operand supplies the scalar result type, including
    // on casts. Operations with only scalars or already lowered arrays stay intact.
    let Some((width, element)) = result_shape else {
        return Ok(());
    };
    if width == 0 {
        return Ok(());
    }
    // Native uses a fresh module builder for pointer interning. The previous
    // operation may already have retired its insertion anchor.
    b.set_insert_location(InsertLocation::Detached);
    let ptr = b.get_type(IrOp::PtrType, &[Some(element)])?;
    b.set_insert_location(InsertLocation::Before(id));
    let result = b.emit_var(ty, None)?;
    let mut args = Vec::with_capacity(operands.len());
    for lane in 0..width {
        args.clear();
        for &(value, shape) in &operands {
            let arg = if let Some((count, ty)) = shape {
                if count != width {
                    return Err(IrError::InvalidPayload);
                }
                b.emit_get_element_constant_index(Some(ty), value, lane)?
            } else {
                value
            };
            args.push(Some(arg));
        }
        let scalar = b.emit_inst(op, Some(element), &args)?;
        let address = b.emit_get_element_pointer_constant_index(Some(ptr), result, lane)?;
        b.emit_store(address, scalar)?;
    }
    let loaded = b.emit_load(result)?;
    b.replace_uses(id, loaded)?;
    b.retire_siblings(&[id])
}

pub fn lower_cooperative_vectors(
    module: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut types = IndexMap::new();
        b.process_inst_worklist(
            |b, id, _| -> Result<(), IrError> {
                let m = b.module();
                let inst = m.require(id)?;
                match inst.op() {
                    IrOp::CoopVectorType => {
                        b.set_insert_location(InsertLocation::Before(id));
                        array_type(b, &mut types, id)?;
                    }
                    IrOp::MakeCoopVector => {
                        let ty = vector_type(m, id)?.ok_or(IrError::InvalidPayload)?;
                        let operands = inst.operands().collect::<Vec<_>>();
                        b.set_insert_location(InsertLocation::Before(id));
                        let array = array_type(b, &mut types, ty)?;
                        let made = b.emit_make_array(Some(array), &operands)?;
                        b.replace_uses(id, made)?;
                        b.retire_siblings(&[id])?;
                    }
                    IrOp::Neg
                    | IrOp::Add
                    | IrOp::Sub
                    | IrOp::Mul
                    | IrOp::Div
                    | IrOp::IntCast
                    | IrOp::FloatCast
                    | IrOp::CastIntToFloat
                    | IrOp::CastFloatToInt => entrywise(b, id)?,
                    // Indexed accesses and updates already operate on arrays.
                    _ => {}
                }
                Ok(())
            },
            true,
        )?;
        for (vector, array) in types {
            b.replace_uses(vector, array)?;
        }
        Ok(())
    })
}
