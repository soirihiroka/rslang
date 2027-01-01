// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-extract-value-from-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrBuilder, IrError},
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutError, LayoutTarget, SizeAndAlignment, natural_layout_in_builder,
        natural_offset_in_builder,
    },
    ir_util::struct_field_ids,
};

struct Leaf {
    value: InstId,
    size: u32,
    offset: u32,
}

fn padding(b: &mut IrBuilder<'_>, offset: u32) -> Result<Leaf, IrError> {
    let uint = b.get_type(IrOp::UIntType, &[])?;
    Ok(Leaf {
        value: b.get_int_value(uint, 0)?,
        size: 4,
        offset,
    })
}

fn bit_cast(b: &mut IrBuilder<'_>, leaf: &Leaf) -> Result<(InstId, InstId), IrError> {
    let op = match leaf.size {
        1 => IrOp::UInt8Type,
        2 => IrOp::UInt16Type,
        4 => IrOp::UIntType,
        8 => IrOp::UInt64Type,
        _ => return Err(IrError::InvalidPayload),
    };
    let intermediate = b.get_type(op, &[])?;
    let ty = if leaf.size < 4 {
        b.get_type(IrOp::UIntType, &[])?
    } else {
        intermediate
    };
    let mut value = b.emit_bit_cast(intermediate, leaf.value)?;
    if intermediate != ty {
        value = b
            .emit_cast(ty, value, true)?
            .ok_or(IrError::InvalidPayload)?;
        value = b.emit_bit_cast(ty, value)?;
    }
    Ok((value, ty))
}

#[derive(Clone, Copy)]
struct Object {
    target: LayoutTarget,
    ty: InstId,
    layout: SizeAndAlignment,
    value: InstId,
}

impl Object {
    fn find_leaf(self, b: &mut IrBuilder<'_>, offset: u32) -> Result<Leaf, LayoutError> {
        let Self {
            target,
            ty,
            layout,
            value,
        } = self;
        let position = i64::from(offset);
        if position >= layout.size && position < layout.stride() {
            return Ok(padding(b, offset.wrapping_sub(layout.size as u32))?);
        }
        let inst = b.module().require(ty)?;
        let op = inst.op();
        match op {
            IrOp::StructType => {
                let fields = struct_field_ids(b.module(), ty)?.collect::<Result<Vec<_>, _>>()?;
                for field in fields {
                    let f = b.module().require(field)?;
                    let key = f.checked_operand(0)?;
                    let ty = f.required_operand(1)?;
                    let layout = natural_layout_in_builder(b, target, ty)?;
                    let start = natural_offset_in_builder(b, target, field)?;
                    if start.wrapping_add(layout.size) <= position {
                        continue;
                    }
                    if start > position {
                        return Ok(padding(b, (start - position) as u32)?);
                    }
                    let value = b.emit_field_extract_as(ty, value, key)?;
                    return Self {
                        target,
                        ty,
                        layout,
                        value,
                    }
                    .find_leaf(b, offset.wrapping_sub(start as u32));
                }
                Ok(padding(b, offset.wrapping_sub(layout.size as u32))?)
            }
            IrOp::ArrayType | IrOp::VectorType | IrOp::MatrixType => {
                let mut ty = inst.required_operand(0)?;
                if op == IrOp::MatrixType {
                    // Matrix extraction visits whole rows, including on column-major targets.
                    let cols = inst.required_operand(2)?;
                    b.module().int_value(cols)?;
                    ty = b.get_type(IrOp::VectorType, &[Some(ty), Some(cols)])?;
                }
                let layout = natural_layout_in_builder(b, target, ty)?;
                let stride = layout.stride();
                let index = if op == IrOp::ArrayType {
                    if stride == 0 {
                        return Ok(padding(b, 0)?);
                    }
                    offset
                        .checked_div(stride as u32)
                        .ok_or(IrError::InvalidPayload)?
                } else {
                    position.checked_div(stride).unwrap_or(0) as u32
                };
                let uint = b.get_type(IrOp::UIntType, &[])?;
                let subscript = b.get_int_value(uint, i64::from(index))?;
                let value = b.emit_element_extract_as(Some(ty), value, subscript)?;
                Self {
                    target,
                    ty,
                    layout,
                    value,
                }
                .find_leaf(b, offset.wrapping_sub(index.wrapping_mul(stride as u32)))
            }
            _ => Ok(Leaf {
                value,
                size: layout.size as u32,
                offset,
            }),
        }
    }

    fn extract(self, b: &mut IrBuilder<'_>, offset: u32, size: u32) -> Result<InstId, LayoutError> {
        let leaf = self.find_leaf(b, offset)?;
        let available = leaf.size.wrapping_sub(leaf.offset);
        if size == 1 || available >= size {
            let (mut result, ty) = bit_cast(b, &leaf)?;
            let shift = leaf.offset.wrapping_mul(8);
            if (size == 1 && leaf.offset != 0) || shift != 0 {
                let count = b.get_int_value(ty, i64::from(shift))?;
                result = b.emit_shr(ty, result, count)?;
            }
            // A byte at offset zero is returned unmasked. Shifted bytes use a
            // 32-bit result even for a 64-bit source.
            if size == 1 {
                if leaf.offset != 0 {
                    let uint = b.get_type(IrOp::UIntType, &[])?;
                    result = mask(b, uint, result, 1)?;
                }
            } else if leaf.size != size {
                result = mask(b, ty, result, size)?;
            }
            return Ok(result);
        }
        if available == 0 {
            return Err(IrError::InvalidPayload.into());
        }
        // Re-walk from the original object for each piece, matching the extracts
        // emitted by the native builder for a request crossing a field boundary.
        let mut low = self.extract(b, offset, available)?;
        let ty = b.module().data_type(low)?.ok_or(IrError::InvalidPayload)?;
        if available < 4 {
            low = mask(b, ty, low, available)?;
        }
        let mut high = self.extract(b, offset.wrapping_add(available), size - available)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let mut result = uint;
        if size > 4 {
            result = b.get_type(IrOp::UInt64Type, &[])?;
            low = b
                .emit_cast(result, low, true)?
                .ok_or(IrError::InvalidPayload)?;
            high = b
                .emit_cast(result, high, true)?
                .ok_or(IrError::InvalidPayload)?;
        }
        let shift = b.get_int_value(uint, i64::from(available.wrapping_mul(8)))?;
        let shifted = b.emit_shl(result, high, shift)?;
        Ok(b.emit_bit_or(result, low, shifted)?)
    }
}

fn mask(b: &mut IrBuilder<'_>, ty: InstId, value: InstId, size: u32) -> Result<InstId, IrError> {
    let bits = match size {
        1 => 0xff,
        2 => 0xffff,
        3 => 0xffffff,
        4 => 0xffffffff,
        _ => 0,
    };
    let mask = b.get_int_value(ty, bits)?;
    b.emit_bit_and(ty, value, mask)
}

/// Emit the unsigned pieces of a value at a byte offset. A missing natural
/// layout produces no value. A request past the object's end yields int(0).
pub fn extract_value_at_offset(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    src: InstId,
    offset: u32,
    size: u32,
) -> Result<Option<InstId>, LayoutError> {
    b.transact_result(|b| {
        let ty = b.module().data_type(src)?.ok_or(IrError::InvalidPayload)?;
        let layout = match natural_layout_in_builder(b, target, ty) {
            Ok(layout) => layout,
            Err(LayoutError::Ir(e)) => return Err(e.into()),
            Err(_) => return Ok(None),
        };
        if i64::from(offset.wrapping_add(size)) > layout.size {
            return Ok(Some(b.get_default_int_value(0)?));
        }
        Object {
            target,
            ty,
            layout,
            value: src,
        }
        .extract(b, offset, size)
        .map(Some)
    })
}
