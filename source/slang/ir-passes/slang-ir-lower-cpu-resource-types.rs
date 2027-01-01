// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-cpu-resource-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_layout::layout_in_builder,
    ir_lower_buffer_element_type::{
        BufferTarget, get_type_layout_rule_for_buffer, get_type_layout_type_for_buffer,
    },
    ir_util::{is_unsized_buffer_type, struct_field_ids},
    type_system_shared::{AccessQualifier, AddressSpace},
};
use indexmap::IndexMap;
type R<T> = Result<T, IrError>;

fn arg(m: &IrModule, id: InstId, index: usize) -> R<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> R<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}

fn lower_type(b: &mut IrBuilder<'_>, target: BufferTarget<'_>, ty: InstId) -> R<Option<InstId>> {
    let op = b.module().require(ty)?.op();
    let access = if matches!(
        op,
        IrOp::HLSLRWByteAddressBufferType
            | IrOp::HLSLRWStructuredBufferType
            | IrOp::HLSLUnsizedRWByteAddressBufferType
            | IrOp::HLSLUnsizedRWStructuredBufferType
    ) {
        AccessQualifier::ReadWrite
    } else {
        AccessQualifier::Read
    };
    let element = match op {
        IrOp::ConstantBufferType | IrOp::ParameterBlockType => {
            let layout = get_type_layout_type_for_buffer(b, target, ty)?;
            let element = b.module().match_id_through_attributed_type(
                b.module().require(ty)?.checked_operand(0)?,
                is_ir_type_op,
            )?;
            return Ok(Some(b.get_pointer_type(
                IrOp::PtrType,
                element,
                access,
                AddressSpace::Generic,
                Some(layout),
            )?));
        }
        IrOp::HLSLStructuredBufferType
        | IrOp::HLSLRWStructuredBufferType
        | IrOp::HLSLUnsizedStructuredBufferType
        | IrOp::HLSLUnsizedRWStructuredBufferType => b.module().require(ty)?.checked_operand(0)?,
        IrOp::HLSLByteAddressBufferType
        | IrOp::HLSLRWByteAddressBufferType
        | IrOp::HLSLUnsizedByteAddressBufferType
        | IrOp::HLSLUnsizedRWByteAddressBufferType => None,
        IrOp::TextureType
        | IrOp::SamplerStateType
        | IrOp::SamplerComparisonStateType
        | IrOp::RaytracingAccelerationStructureType
        | IrOp::RayQueryType => {
            let void = b.get_type(IrOp::VoidType, &[])?;
            return Ok(Some(b.get_type(IrOp::PtrType, &[Some(void)])?));
        }
        _ => return Ok(None),
    };
    let layout = get_type_layout_type_for_buffer(b, target, ty)?;
    let element = if op.is_in(
        IrOp::FirstByteAddressBufferTypeBase,
        IrOp::LastByteAddressBufferTypeBase,
    ) {
        Some(b.get_type(IrOp::UInt8Type, &[])?)
    } else {
        element
    };
    let ptr = b.get_pointer_type(
        IrOp::PtrType,
        element,
        access,
        AddressSpace::Generic,
        Some(layout),
    )?;
    let record = b.create_struct_type()?;
    let key = b.create_struct_key()?;
    b.create_struct_field(Some(record), key, ptr)?;
    if !is_unsized_buffer_type(b.module(), ty)? {
        let key = b.create_struct_key()?;
        let size = b.get_type(IrOp::UIntPtrType, &[])?;
        b.create_struct_field(Some(record), key, size)?;
    }
    Ok(Some(record))
}

fn fields(m: &IrModule, ty: InstId) -> R<(InstId, Option<InstId>)> {
    let mut fields = struct_field_ids(m, ty)?;
    let first = fields.next().ok_or(IrError::InvalidPayload)??;
    Ok((first, fields.last().transpose()?))
}
fn extract(b: &mut IrBuilder<'_>, buffer: InstId, size: bool) -> R<InstId> {
    let m = b.module();
    let (first, last) = fields(m, data(m, buffer)?)?;
    let field = if size {
        last.ok_or(IrError::InvalidPayload)?
    } else {
        first
    };
    let key = arg(m, field, 0)?;
    b.emit_field_extract(buffer, key)
}
fn stride(b: &mut IrBuilder<'_>, target: BufferTarget<'_>, ptr_ty: InstId) -> R<i64> {
    let rules = get_type_layout_rule_for_buffer(b.module(), target, ptr_ty)?;
    let ty = arg(b.module(), ptr_ty, 0)?;
    Ok(layout_in_builder(b, target.layout, rules, ty)
        .unwrap_or_default()
        .stride())
}

fn process(b: &mut IrBuilder<'_>, target: BufferTarget<'_>, id: InstId) -> R<()> {
    b.set_insert_location(InsertLocation::Before(id));
    let m = b.module();
    let node = m.require(id)?;
    let op = node.op();
    let result = match op {
        IrOp::SizedBufferToUnsizedBuffer | IrOp::GetEquivalentStructuredBuffer => {
            let ty = data(m, id)?;
            let base = node.required_operand(0)?;
            let (first, last) = fields(m, ty)?;
            let ptr_ty = arg(m, first, 1)?;
            let ptr = extract(b, base, false)?;
            let size = if op == IrOp::GetEquivalentStructuredBuffer && last.is_some() {
                let stride = stride(b, target, ptr_ty)?;
                let bytes = extract(b, base, true)?;
                let ty = data(b.module(), bytes)?;
                let divisor = b.get_int_value(ty, stride)?;
                Some(b.emit_div(ty, bytes, divisor)?)
            } else {
                None
            };
            let ptr = b.emit_cast(ptr_ty, ptr, true)?;
            let values = [ptr, size];
            b.emit_make_struct(Some(ty), &values[..1 + usize::from(size.is_some())])?
        }
        IrOp::RWStructuredBufferGetElementPtr
        | IrOp::StructuredBufferLoad
        | IrOp::RWStructuredBufferLoad
        | IrOp::RWStructuredBufferStore
        | IrOp::ByteAddressBufferLoad
        | IrOp::ByteAddressBufferStore => {
            let base = node.required_operand(0)?;
            let index = node.checked_operand(1)?;
            let value = match op {
                IrOp::RWStructuredBufferStore => node.checked_operand(2)?,
                IrOp::ByteAddressBufferStore => {
                    Some(node.required_operand(node.operand_count() as usize - 1)?)
                }
                _ => None,
            };
            let ptr = extract(b, base, false)?;
            let addr = b.emit_get_offset_ptr(ptr, index)?;
            match op {
                IrOp::RWStructuredBufferGetElementPtr => addr,
                IrOp::RWStructuredBufferStore => b.emit_store(addr, value)?,
                IrOp::ByteAddressBufferLoad | IrOp::ByteAddressBufferStore => {
                    let ty = b.module().data_type(value.unwrap_or(id))?;
                    let template = data(b.module(), ptr)?;
                    let ptr_ty = b.get_pointer_type_with_address_space(ty, template)?;
                    let typed = b
                        .emit_cast(ptr_ty, addr, true)?
                        .ok_or(IrError::InvalidPayload)?;
                    if op == IrOp::ByteAddressBufferLoad {
                        b.emit_load_as(ty, typed)?
                    } else {
                        b.emit_store(typed, value)?
                    }
                }
                _ => b.emit_load(addr)?,
            }
        }
        IrOp::StructuredBufferGetDimensions => {
            let base = node.required_operand(0)?;
            let ty = m.data_type(id)?;
            let ptr = extract(b, base, false)?;
            let size = extract(b, base, true)?;
            let uint = b.get_type(IrOp::UIntType, &[])?;
            let ptr_ty = data(b.module(), ptr)?;
            let stride = stride(b, target, ptr_ty)?;
            let count = b.emit_cast(uint, size, true)?;
            let width = b.get_int_value(uint, stride)?;
            b.emit_make_vector(ty, &[count, Some(width)])?
        }
        _ => return Ok(()),
    };
    b.replace_uses(id, result)?;
    let mut deferred = Vec::new();
    b.detach_dead_subtree(id, &mut deferred)?;
    b.retire_deferred(deferred)
}

/// Lower the resource types first, so all access rewrites see concrete
/// pointer fields and the count field only on sized buffers.
pub fn lower_cpu_resource_types(m: &mut IrModule, target: BufferTarget<'_>) -> R<()> {
    IrBuilder::new(m).transact(|b| {
        let mut types = IndexMap::new();
        b.process_all_insts::<IrError>(|b, id| {
            if let Some(ty) = b
                .module()
                .match_id_through_attributed_type(Some(id), is_ir_type_op)?
                && let indexmap::map::Entry::Vacant(entry) = types.entry(ty)
                && let Some(lowered) = lower_type(b, target, ty)?
            {
                entry.insert(lowered);
            }
            Ok(())
        })?;
        for (ty, lowered) in types {
            b.replace_uses(ty, lowered)?;
        }
        b.process_all_insts(|b, id| process(b, target, id))
    })
}
