// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-bit-field-accessors.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, opposite_sign_int_type_op},
    ir_insts_info::IrOp,
};

fn shift(
    b: &mut IrBuilder<'_>,
    value: InstId,
    mut amount: i64,
    left: bool,
) -> Result<InstId, IrError> {
    if amount == 0 {
        return Ok(value);
    }
    let ty = b
        .module()
        .data_type(value)?
        .ok_or(IrError::InvalidPayload)?;
    if let Some(width) = b.module().maybe_int_type_width(ty)? {
        if amount >= i64::from(width) {
            // A signed right shift keeps the sign bit even when every other bit is lost.
            if left || !b.module().int_type_signed(ty)? {
                return b.get_int_value(ty, 0);
            }
            amount = i64::from(width) - 1;
        }
    }
    let count = b.get_default_int_value(amount)?;
    if left {
        b.emit_shl(ty, value, count)
    } else {
        b.emit_shr(ty, value, count)
    }
}

struct Field {
    key: InstId,
    backing: InstId,
    ty: InstId,
    width: i64,
    offset: i64,
}

impl Field {
    fn getter(&self, b: &mut IrBuilder<'_>, record: InstId) -> Result<(), IrError> {
        let backing = self.backing;
        let top = self.offset.wrapping_add(self.width);
        let cast_ty =
            if b.module().int_type_signed(backing)? != b.module().int_type_signed(self.ty)? {
                b.get_type(
                    opposite_sign_int_type_op(b.module().require(backing)?.op())?,
                    &[],
                )?
            } else {
                backing
            };
        let raw = b.emit_field_extract_as(backing, record, self.key)?;
        let cast = b
            .emit_cast(cast_ty, raw, true)?
            .ok_or(IrError::InvalidPayload)?;
        let extracted = if let Some(width) = b.module().maybe_int_type_width(backing)? {
            let width = i64::from(width);
            let shifted = shift(b, cast, width.wrapping_sub(top), true)?;
            shift(b, shifted, width.wrapping_sub(self.width), false)?
        } else {
            // Pointer-sized storage is resolved when the target layout becomes known.
            let layout = b.get_type(IrOp::ScalarBufferLayoutType, &[])?;
            let size = b.emit_size_of(backing, Some(layout))?;
            let int = b.get_type(IrOp::IntType, &[])?;
            let eight = b.get_int_value(int, 8)?;
            let bits = b.emit_mul(int, eight, size)?;
            let top = b.get_int_value(int, top)?;
            let left = b.emit_sub(int, bits, top)?;
            let field_width = b.get_int_value(int, self.width)?;
            let right = b.emit_sub(int, bits, field_width)?;
            let shifted = b.emit_shl(backing, cast, left)?;
            b.emit_shr(backing, shifted, right)?
        };
        let value = b
            .emit_cast(self.ty, extracted, true)?
            .ok_or(IrError::InvalidPayload)?;
        b.emit_return_value(Some(value))?;
        Ok(())
    }

    fn setter(&self, b: &mut IrBuilder<'_>, record_ptr: InstId) -> Result<(), IrError> {
        let ty = self.backing;
        let value = b.emit_param(Some(self.ty))?;
        let low = match self.width {
            0..=63 => (1u64 << self.width) - 1,
            64 => u64::MAX,
            _ => return Err(IrError::InvalidPayload),
        };
        let bits = low.wrapping_shl(self.offset as u32) as i64;
        let mask = b.get_int_value(ty, bits)?;
        let inverse = b.get_int_value(ty, !bits)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(ty)])?;
        let addr = b.emit_field_address_as(ptr, record_ptr, self.key)?;
        let old = b.emit_load(addr)?;
        let cleared = b.emit_bit_and(ty, old, inverse)?;
        let cast = b
            .emit_cast(ty, value, true)?
            .ok_or(IrError::InvalidPayload)?;
        let shifted = shift(b, cast, self.offset, true)?;
        let masked = b.emit_bit_and(ty, shifted, mask)?;
        let combined = b.emit_bit_or(ty, cleared, masked)?;
        b.emit_store(addr, combined)?;
        b.emit_return()?;
        Ok(())
    }
}

fn synthesize(b: &mut IrBuilder<'_>, func: InstId, decoration: InstId) -> Result<(), IrError> {
    let m = b.module();
    let params = m.function_params(func)?.collect::<Vec<_>>();
    let (param, record, ty) = match params.as_slice() {
        [Some(record)] => (
            *record,
            *record,
            m.function_result_type(func)?
                .ok_or(IrError::InvalidPayload)?,
        ),
        [ptr, Some(ty)] => {
            let ptr = m
                .match_id_through_attributed_type(*ptr, |op| {
                    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                })?
                .ok_or(IrError::InvalidPayload)?;
            (ptr, m.require(ptr)?.required_operand(0)?, *ty)
        }
        _ => return Err(IrError::InvalidOperand),
    };
    let record = m
        .match_id_through_attributed_type(
            m.get_resolved_inst_for_decorations(Some(record), false)?,
            |op| op.main_op() == IrOp::StructType,
        )?
        .ok_or(IrError::InvalidPayload)?;
    let dec = m.require(decoration)?;
    let key = dec.required_operand(0)?;
    let member = m
        .find_struct_field(record, key)?
        .ok_or(IrError::InvalidOperand)?;
    let backing = m.require(member)?.required_operand(1)?;
    if !m.is_integral_type(Some(ty))? || !m.is_integral_type(Some(backing))? {
        return Err(IrError::InvalidPayload);
    }
    let literal = |slot| -> Result<i64, IrError> {
        m.int_literal_value(dec.checked_operand(slot)?)?
            .ok_or(IrError::InvalidPayload)
    };
    let field = Field {
        key,
        backing,
        ty,
        width: literal(1)?,
        offset: literal(2)?,
    };
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block()?;
    let base = b.emit_param(Some(param))?;
    if params.len() == 1 {
        field.getter(b, base)?;
    } else {
        field.setter(b, base)?;
    }
    b.add_decoration(func, IrOp::ForceInlineDecoration, &[])?;
    Ok(())
}

pub fn synthesize_bit_field_accessors(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for id in globals {
            let m = b.module();
            let resolved = m.get_resolved_inst_for_decorations(Some(id), false)?;
            let Some(func) =
                m.match_id_through_attributed_type(resolved, |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            if let Some(dec) = m.find_decoration_matching(func, |op| {
                op.main_op() == IrOp::BitFieldAccessorDecoration
            })? {
                synthesize(b, func, dec)?;
            }
        }
        Ok(())
    })
}
