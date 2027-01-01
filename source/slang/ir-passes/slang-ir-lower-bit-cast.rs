// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-bit-cast.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilityAtom, CapabilitySet},
    compiler_options::CompilerOptionSet,
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_extract_value_from_type::extract_value_at_offset,
    ir_insts_info::IrOp,
    ir_layout::{LayoutError, LayoutTarget, natural_layout_in_builder, natural_offset_in_builder},
    ir_missing_return::is_wgpu_target,
    ir_util::{get_ir_vector_element_size, struct_field_ids},
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_text_util::compile_target as target,
};

fn is_half_pair(m: &IrModule, half: InstId, other: InstId) -> Result<bool, IrError> {
    let Some(half) = m.vector_shape(Some(half))? else {
        return Ok(false);
    };
    if m.require(half.element)?.op() != IrOp::HalfType {
        return Ok(false);
    }
    let scalar = match m.int_literal_value(half.count)? {
        Some(2) => other,
        Some(4) => {
            let Some(pair) = m.vector_shape(Some(other))? else {
                return Ok(false);
            };
            if m.int_literal_value(pair.count)? != Some(2) {
                return Ok(false);
            }
            pair.element
        }
        _ => return Ok(false),
    };
    Ok(matches!(
        m.require(scalar)?.op(),
        IrOp::IntType | IrOp::UIntType | IrOp::FloatType
    ))
}

fn basic(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
    })?
    .is_some())
}

fn opaque(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
            || op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
            || op.is_in(
                IrOp::FirstSamplerStateTypeBase,
                IrOp::LastSamplerStateTypeBase,
            )
            || op.is_in(
                IrOp::FirstHLSLStructuredBufferTypeBase,
                IrOp::LastHLSLStructuredBufferTypeBase,
            )
    })?
    .is_some())
}

fn pointee(m: &IrModule, ptr: InstId) -> Result<Option<InstId>, IrError> {
    let ty = m.require(ptr)?.checked_operand(0)?;
    if let Some(atomic) =
        m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::AtomicType)?
    {
        return atomic.checked_operand(0);
    }
    Ok(ty)
}

struct Context {
    target: LayoutTarget,
    direct: bool,
    spirv15: bool,
}

impl Context {
    fn direct_pointer_cast(&self, m: &IrModule, other: InstId) -> Result<bool, IrError> {
        if basic(m, other)? && m.is_integral_type(Some(other))? {
            return Ok(true);
        }
        if self.spirv15
            && let Some(vector) = m.vector_shape(Some(other))?
        {
            return Ok(m.is_integral_type(Some(vector.element))?
                && m.int_type_info(vector.element, self.target.pointer_size as u32)?
                    .width
                    == 32);
        }
        Ok(false)
    }

    fn direct_cast(&self, m: &IrModule, from: InstId, to: InstId) -> Result<bool, IrError> {
        let pointer = |ty| {
            m.match_id_through_attributed_type(Some(ty), |op| {
                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
            })
        };
        match (pointer(from)?, pointer(to)?) {
            (Some(a), Some(b)) => {
                // Atomic and plain pointers to the same element have the same SPIR-V type.
                return Ok(m.pointer_type_address_and_layout(m.require(a)?)?.0
                    == m.pointer_type_address_and_layout(m.require(b)?)?.0
                    && !m.is_type_equal(Some(a), Some(b))?
                    && !m.is_type_equal(pointee(m, a)?, pointee(m, b)?)?);
            }
            (Some(_), None) => return self.direct_pointer_cast(m, to),
            (None, Some(_)) => return self.direct_pointer_cast(m, from),
            _ => {}
        }
        for ty in [from, to] {
            if !basic(m, ty)? && m.vector_shape(Some(ty))?.is_none() {
                return Ok(false);
            }
        }
        let a = get_ir_vector_element_size(m, from)?;
        let b = get_ir_vector_element_size(m, to)?;
        Ok((a.checked_rem(b) == Some(0) || b.checked_rem(a) == Some(0))
            && !m.is_type_equal(Some(from), Some(to))?)
    }

    fn read_object(
        &self,
        b: &mut IrBuilder<'_>,
        src: InstId,
        ty: InstId,
        offset: u32,
    ) -> Result<InstId, IrError> {
        let inst = b.module().require(ty)?;
        let op = inst.op();
        let size = match op {
            IrOp::StructType => {
                let fields = struct_field_ids(b.module(), ty)?.collect::<Result<Vec<_>, _>>()?;
                let mut values = Vec::with_capacity(fields.len());
                for field in fields {
                    let start =
                        natural_offset_in_builder(b, self.target, field).map_err(layout_error)?;
                    let child = b.module().require(field)?.required_operand(1)?;
                    values.push(Some(self.read_object(
                        b,
                        src,
                        child,
                        offset.wrapping_add(start as u32),
                    )?));
                }
                return b.emit_make_struct(Some(ty), &values);
            }
            IrOp::ArrayType | IrOp::VectorType | IrOp::MatrixType => {
                let count = b
                    .module()
                    .int_literal_value(inst.checked_operand(1)?)?
                    .ok_or(IrError::InvalidPayload)?;
                let mut element = inst.required_operand(0)?;
                if op == IrOp::MatrixType {
                    let columns = inst.checked_operand(2)?;
                    element = b.get_type(IrOp::VectorType, &[Some(element), columns])?;
                }
                let stride = natural_layout_in_builder(b, self.target, element)
                    .map_err(layout_error)?
                    .stride() as u32;
                let mut elements = Vec::new();
                for i in 0..count {
                    let position = offset.wrapping_add(stride.wrapping_mul(i as u32));
                    elements.push(Some(self.read_object(b, src, element, position)?));
                }
                return match op {
                    IrOp::ArrayType => b.emit_make_array(Some(ty), &elements),
                    IrOp::VectorType => b.emit_make_vector(Some(ty), &elements),
                    _ => b.emit_make_matrix(Some(ty), &elements),
                };
            }
            IrOp::HalfType | IrOp::Int16Type | IrOp::UInt16Type | IrOp::BFloat16Type => 2,
            IrOp::IntType | IrOp::UIntType | IrOp::FloatType | IrOp::BoolType => 4,
            IrOp::DoubleType | IrOp::Int64Type | IrOp::UInt64Type => 8,
            IrOp::IntPtrType
            | IrOp::UIntPtrType
            | IrOp::RawPointerType
            | IrOp::PtrType
            | IrOp::FuncType => self.target.pointer_size as u32,
            IrOp::UInt8Type | IrOp::Int8Type | IrOp::FloatE4M3Type | IrOp::FloatE5M2Type => 1,
            _ => return Err(IrError::InvalidPayload),
        };
        let value = extract_value_at_offset(b, self.target, src, offset, size)
            .map_err(layout_error)?
            .ok_or(IrError::InvalidPayload)?;
        let uint = b.get_type(
            match size {
                1 => IrOp::UInt8Type,
                2 => IrOp::UInt16Type,
                8 => IrOp::UInt64Type,
                _ => IrOp::UIntType,
            },
            &[],
        )?;
        let bits = b
            .emit_cast(uint, value, true)?
            .ok_or(IrError::InvalidPayload)?;
        b.emit_bit_cast(ty, bits)
    }

    fn process(
        &self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        sink: &mut DiagnosticSink,
    ) -> Result<(), IrDiagnosticError> {
        let inst = b.module().require(id)?;
        if inst.op() != IrOp::BitCast {
            return Ok(());
        }
        let loc = inst.source_loc;
        let src = inst.required_operand(0)?;
        let from = b.module().data_type(src)?.ok_or(IrError::InvalidPayload)?;
        let to = b.module().data_type(id)?.ok_or(IrError::InvalidPayload)?;
        // Upstream ignores layout query failures here, retaining the initial size of zero.
        let mut size = |ty| match natural_layout_in_builder(b, self.target, ty) {
            Ok(layout) => Ok(layout.size),
            Err(LayoutError::Ir(e)) => Err(e),
            Err(_) => Ok(0),
        };
        let to_size = size(to)?;
        let from_size = size(from)?;
        let m = b.module();
        let scalar = basic(m, from)? && basic(m, to)?;
        if !scalar
            && ((self.direct && from_size == to_size && self.direct_cast(m, from, to)?)
                || (is_wgpu_target(self.target.target)
                    && (is_half_pair(m, from, to)? || is_half_pair(m, to, from)?))
                || opaque(m, from)?
                || opaque(m, to)?)
        {
            return Ok(());
        }
        if from_size != to_size {
            let a = m.diagnostic_subject(Some(from))?;
            let z = m.diagnostic_subject(Some(to))?;
            emit_generated(
                sink,
                b"notEqualBitCastSize",
                &[
                    ("fromType", DiagnosticValue::IrInst(&a)),
                    ("fromSize", DiagnosticValue::Integer(from_size)),
                    ("toType", DiagnosticValue::IrInst(&z)),
                    ("toSize", DiagnosticValue::Integer(to_size)),
                    ("location", DiagnosticValue::Location(loc)),
                ],
            )?;
        }
        if !scalar {
            b.set_insert_location(InsertLocation::Before(id));
            let result = self.read_object(b, src, to, 0)?;
            b.replace_uses(id, result)?;
            b.retire_siblings(&[id])?;
        }
        Ok(())
    }
}

fn layout_error(e: LayoutError) -> IrError {
    match e {
        LayoutError::Ir(e) => e,
        _ => IrError::InvalidPayload,
    }
}

/// Decompose composite bit casts while retaining the target's native cast forms.
pub fn lower_bit_cast(
    m: &mut IrModule,
    target: LayoutTarget,
    options: &CompilerOptionSet,
    caps: &CapabilitySet,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let context = Context {
        target,
        direct: matches!(target.target, target::SPIRV | target::SPIRV_ASM)
            && options.should_emit_spirv_directly(),
        spirv15: caps.implies_atom(
            CapabilityAtom::lookup_exact(b"_spirv_1_5").expect("pinned SPIR-V capability"),
        ),
    };
    IrBuilder::new(m)
        .transact_result(|b| b.process_inst_worklist(|b, id, _| context.process(b, id, sink), true))
}
