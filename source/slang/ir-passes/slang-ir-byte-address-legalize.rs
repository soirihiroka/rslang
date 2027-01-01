// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-byte-address-legalize.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_desc_util::ArtifactDesc,
    compiler_options::MATRIX_LAYOUT_COLUMN_MAJOR,
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule,
        TypeLayoutRuleName as Rule,
    },
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutError, LayoutTarget, TypeLayoutRules, cpu_or_cuda, layout_in_builder,
        natural_layout_in_builder, offset_in_builder,
    },
    ir_util::{
        is_cpu_target_via_llvm, is_descriptor_handle_represented_as_uint64, is_unsized_buffer_type,
        struct_fields,
    },
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use indexmap::IndexSet;
use std::collections::HashMap;

#[derive(Default, Clone, Copy, Debug)]
pub struct ByteAddressBufferLegalizationOptions {
    pub scalarize_vector_load_store: bool,
    pub use_bit_cast_from_uint: bool,
    pub translate_to_structured_buffer_ops: bool,
    pub lower_basic_type_ops: bool,
    pub load_half_from_32_bit_words: bool,
    pub treat_get_equivalent_structured_buffer_as_get_this: bool,
    pub minimum_store_scalar_size: i32,
}
type ResultIr<T> = Result<T, IrError>;
type Checked = Result<(), IrDiagnosticError>;

// A layout query can fail on an unspecialized type. In that case the
// original access remains in the module for subsequent passes.
enum Failure {
    Unavailable,
    Ir(IrError),
}
impl From<IrError> for Failure {
    fn from(e: IrError) -> Self {
        Self::Ir(e)
    }
}
impl From<LayoutError> for Failure {
    fn from(e: LayoutError) -> Self {
        match e {
            LayoutError::Ir(err) => Self::Ir(err),
            _ => Self::Unavailable,
        }
    }
}
type Step<T> = Result<T, Failure>;

// Decorations may still be referenced by dependencies outside the removed subtree.
fn remove_inst(b: &mut IrBuilder<'_>, id: InstId) -> ResultIr<()> {
    let mut deferred = Vec::new();
    b.detach_dead_subtree(id, &mut deferred)?;
    b.retire_deferred(deferred)
}

fn arg(m: &IrModule, id: InstId, index: usize) -> ResultIr<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> ResultIr<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}
fn basic(op: IrOp) -> bool {
    op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
}
fn structured(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstHLSLStructuredBufferTypeBase,
        IrOp::LastHLSLStructuredBufferTypeBase,
    )
}
fn cast(b: &mut IrBuilder<'_>, ty: InstId, v: InstId) -> ResultIr<InstId> {
    b.emit_cast(ty, v, true)?.ok_or(IrError::InvalidPayload)
}
fn uint(b: &mut IrBuilder<'_>) -> ResultIr<InstId> {
    b.get_type(IrOp::UIntType, &[])
}
fn offset_add(b: &mut IrBuilder<'_>, base: InstId, offset: i64) -> ResultIr<InstId> {
    if offset == 0 {
        return Ok(base);
    }
    let ty = data(b.module(), base)?;
    let addend = b.get_int_value(ty, offset)?;
    b.emit_add(ty, base, addend)
}

#[derive(Clone, Copy)]
struct Address {
    buffer: InstId,
    base: InstId,
    immediate: i64,
    alignment: i64,
}
impl Address {
    fn plus(self, n: i64) -> Self {
        Self {
            immediate: self.immediate.wrapping_add(n),
            ..self
        }
    }
    fn offset(self, b: &mut IrBuilder<'_>) -> ResultIr<InstId> {
        offset_add(b, self.base, self.immediate)
    }
    fn aligned(self, m: &IrModule, size: i64) -> ResultIr<bool> {
        if size <= 0 {
            return Ok(false);
        }
        if self.alignment != 0 {
            return Ok(self.alignment % size == 0 && self.immediate % size == 0);
        }
        Ok(m.int_literal_value(Some(self.base))?
            .is_some_and(|base| base.wrapping_add(self.immediate) % size == 0))
    }
    fn group(self, m: &IrModule, element: InstId, stride: i64, remaining: i64) -> ResultIr<i64> {
        if m.match_through_attributed_type(Some(element), |op| op == IrOp::BoolType)?
            .is_none()
        {
            for width in [4, 2] {
                if width <= remaining && self.aligned(m, stride.wrapping_mul(width))? {
                    return Ok(width);
                }
            }
        }
        Ok(1)
    }
}

struct Context {
    target: LayoutTarget,
    rules: TypeLayoutRules,
    options: ByteAddressBufferLegalizationOptions,
    natural_alignment: bool,
    replaced: IndexSet<InstId>,
    cache: HashMap<(InstId, InstId), Option<InstId>>,
}
impl Context {
    fn unsigned(&self, op: IrOp) -> Option<IrOp> {
        Some(match op {
            IrOp::IntType | IrOp::FloatType | IrOp::BoolType => IrOp::UIntType,
            IrOp::Int8Type | IrOp::UInt8Type => IrOp::UInt8Type,
            IrOp::Int16Type | IrOp::UInt16Type | IrOp::HalfType => IrOp::UInt16Type,
            IrOp::Int64Type | IrOp::UInt64Type | IrOp::DoubleType => IrOp::UInt64Type,
            IrOp::IntPtrType | IrOp::UIntPtrType | IrOp::RawPointerType | IrOp::PtrType => {
                if ArtifactDesc::for_compile_target(self.target.target).is_cpu_like_target()
                    && size_of::<usize>() == 4
                {
                    IrOp::UIntType
                } else {
                    IrOp::UInt64Type
                }
            }
            _ => return None,
        })
    }
    fn legal(&self, m: &IrModule, ty: InstId) -> ResultIr<bool> {
        if self.options.translate_to_structured_buffer_ops {
            return Ok(false);
        }
        let Some(node) = m.match_through_attributed_type(Some(ty), basic)? else {
            return Ok(false);
        };
        if self.natural_alignment && self.unsigned(node.op()) == Some(IrOp::UInt64Type) {
            return Ok(false);
        }
        if self.options.use_bit_cast_from_uint && node.op() != IrOp::UIntType {
            return Ok(false);
        }
        Ok(!(self.options.lower_basic_type_ops
            && self.unsigned(m.require(ty)?.op()) == Some(IrOp::UInt64Type)))
    }
    fn validate_alignment(
        &self,
        b: &mut IrBuilder<'_>,
        sink: &mut DiagnosticSink,
        ty: InstId,
        at: Address,
    ) -> Checked {
        let n = at.alignment;
        if n == 0 {
            return Ok(());
        }
        let alignment = ("alignment", Value::Integer(n));
        let loc = (
            "location",
            Value::Location(b.module().require(at.base)?.source_loc),
        );
        if n & n.wrapping_sub(1) != 0 {
            emit_generated(
                sink,
                b"byteAddressBufferAlignmentNotPowerOfTwo",
                &[alignment, loc],
            )?;
        } else if let Ok(layout) = natural_layout_in_builder(b, self.target, ty)
            && layout.alignment > 0
            && n % i64::from(layout.alignment) != 0
        {
            emit_generated(
                sink,
                b"byteAddressBufferUnaligned",
                &[
                    alignment,
                    (
                        "requiredAlignment",
                        Value::Integer(i64::from(layout.alignment)),
                    ),
                    loc,
                ],
            )?;
        } else if let Some(value) = b.module().int_literal_value(Some(at.base))?
            && value % n != 0
        {
            emit_generated(
                sink,
                b"byteAddressBufferLocationNotAligned",
                &[("offset", Value::Integer(value)), alignment, loc],
            )?;
        }
        Ok(())
    }
    fn too_small(&self, b: &mut IrBuilder<'_>, ty: InstId) -> ResultIr<bool> {
        let m = b.module();
        let Some(id) = m.match_id_through_attributed_type(Some(ty), |op| {
            basic(op)
                || matches!(
                    op,
                    IrOp::VectorType
                        | IrOp::MatrixType
                        | IrOp::StructType
                        | IrOp::ArrayType
                        | IrOp::UnsizedArrayType
                )
        })?
        else {
            return Ok(false);
        };
        match m.require(id)?.op() {
            IrOp::VectorType | IrOp::MatrixType | IrOp::ArrayType | IrOp::UnsizedArrayType => {
                let element = arg(m, id, 0)?;
                self.too_small(b, element)
            }
            IrOp::StructType => {
                let fields = struct_fields(m, id)?.collect::<ResultIr<Vec<_>>>()?;
                for (_, field) in fields {
                    if let Some(field) = field
                        && self.too_small(b, field)?
                    {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            IrOp::BoolType => Ok(false),
            _ => Ok(
                natural_layout_in_builder(b, self.target, ty).is_ok_and(|layout| {
                    layout.size < i64::from(self.options.minimum_store_scalar_size)
                }),
            ),
        }
    }

    fn structured_type(
        b: &mut IrBuilder<'_>,
        element: InstId,
        ty: InstId,
    ) -> ResultIr<Option<InstId>> {
        if b.module()
            .match_through_attributed_type(Some(ty), structured)?
            .is_some()
        {
            return Ok(Some(ty));
        }
        let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let inst = b.module().require(ty)?;
        let op = match inst.op() {
            IrOp::HLSLByteAddressBufferType => IrOp::HLSLStructuredBufferType,
            IrOp::HLSLRWByteAddressBufferType => IrOp::HLSLRWStructuredBufferType,
            IrOp::HLSLUnsizedByteAddressBufferType => IrOp::HLSLUnsizedStructuredBufferType,
            IrOp::HLSLUnsizedRWByteAddressBufferType => IrOp::HLSLUnsizedRWStructuredBufferType,
            IrOp::HLSLRasterizerOrderedByteAddressBufferType => {
                IrOp::HLSLRasterizerOrderedStructuredBufferType
            }
            op @ (IrOp::ArrayType | IrOp::UnsizedArrayType) => {
                let count = b.module().array_element_count(ty)?;
                let inner = inst.required_operand(0)?;
                let replacement = Self::structured_type(b, element, inner)?;
                return Ok(Some(b.get_array_type_base(op, replacement, count, None)?));
            }
            _ => return Ok(None),
        };
        Ok(Some(b.get_type(op, &[Some(element), Some(layout)])?))
    }

    fn copy_metadata(b: &mut IrBuilder<'_>, src: InstId, dst: InstId) -> ResultIr<()> {
        for op in [
            IrOp::NameHintDecoration,
            IrOp::UserTypeNameDecoration,
            IrOp::LayoutDecoration,
        ] {
            if let Some(decor) = b.module().find_decoration(src, op)? {
                let value = b.module().require(decor)?.checked_operand(0)?;
                b.add_decoration(dst, op, &[value])?;
            }
        }
        let decorations: Vec<_> = b.module().decorations(src)?.collect();
        let mut remove = Vec::new();
        for id in decorations {
            let node = b.module().require(id)?;
            let op = node.op();
            match op {
                IrOp::MemoryQualifierSetDecoration => {
                    let flags = b.module().int_value(node.required_operand(0)?)?;
                    let n = b.get_default_int_value(flags)?;
                    b.add_decoration(dst, op, &[Some(n)])?;
                }
                IrOp::KeepAliveDecoration | IrOp::ExportDecoration => {
                    let args = if op == IrOp::KeepAliveDecoration {
                        Vec::new()
                    } else {
                        vec![Some(node.required_operand(0)?)]
                    };
                    b.add_decoration(dst, op, &args)?;
                    remove.push(id);
                }
                _ => (),
            }
        }
        for id in remove {
            remove_inst(b, id)?;
        }
        Ok(())
    }

    fn global(
        &mut self,
        b: &mut IrBuilder<'_>,
        element: InstId,
        buffer: InstId,
    ) -> ResultIr<Option<InstId>> {
        let key = (element, buffer);
        if let Some(&result) = self.cache.get(&key) {
            return Ok(result);
        }
        let ty = data(b.module(), buffer)?;
        let result = if let Some(ty) = Self::structured_type(b, element, ty)? {
            let param = b.with_fresh_context(|b| -> ResultIr<InstId> {
                b.set_insert_location(InsertLocation::Before(buffer));
                let dest = b.create_global_param(Some(ty))?;
                Self::copy_metadata(b, buffer, dest)?;
                Ok(dest)
            })?;
            self.replaced.insert(buffer);
            Some(param)
        } else {
            None
        };
        self.cache.insert(key, result);
        Ok(result)
    }

    fn equivalent(
        &mut self,
        b: &mut IrBuilder<'_>,
        element: Option<InstId>,
        buffer: InstId,
    ) -> ResultIr<Option<InstId>> {
        if self
            .options
            .treat_get_equivalent_structured_buffer_as_get_this
        {
            return Ok(Some(buffer));
        }
        let Some(element) = element else {
            return Ok(None);
        };
        let m = b.module();
        let ty = data(m, buffer)?;
        if m.match_through_attributed_type(Some(ty), structured)?
            .is_some()
        {
            return Ok(Some(buffer));
        }
        let node = m.require(buffer)?;
        let op = node.op();
        let value = match op {
            IrOp::GlobalParam => return self.global(b, element, buffer),
            IrOp::CastDynamicResource
            | IrOp::SizedBufferToUnsizedBuffer
            | IrOp::LoadResourceDescriptorFromHeap => {
                let mut input = node.checked_operand(0)?;
                if op == IrOp::SizedBufferToUnsizedBuffer {
                    input =
                        self.equivalent(b, Some(element), input.ok_or(IrError::InvalidOperand)?)?;
                    if input.is_none() {
                        return Ok(None);
                    }
                }
                let dest = Self::structured_type(b, element, ty)?;
                if dest.is_none() && op == IrOp::LoadResourceDescriptorFromHeap {
                    return Ok(None);
                }
                b.emit_inst(op, dest, &[input])?
            }
            IrOp::SPIRVLoadDescriptorFromHeap => {
                let operands = [node.checked_operand(0)?, node.checked_operand(1)?];
                let Some(dest) = Self::structured_type(b, element, ty)? else {
                    return Ok(None);
                };
                b.emit_inst(op, Some(dest), &operands)?
            }
            IrOp::GetElement => {
                let array = node.required_operand(0)?;
                let index = node.checked_operand(1)?;
                let Some(replacement) = self.equivalent(b, Some(element), array)? else {
                    return Ok(None);
                };
                let m = b.module();
                let Some(ty) = m
                    .match_through_attributed_type(m.data_type(replacement)?, |op| {
                        op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                    })?
                else {
                    return Ok(None);
                };
                b.emit_element_extract_as(ty.checked_operand(0)?, replacement, index)?
            }
            IrOp::Param if self.options.translate_to_structured_buffer_ops => {
                let new = Self::structured_type(b, element, ty)?.ok_or(IrError::InvalidPayload)?;
                b.replace_uses(ty, new)?;
                buffer
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn remove_dead(b: &mut IrBuilder<'_>, value: InstId) -> ResultIr<()> {
        b.traverse_uses(value, |b, edge| {
            let id = edge.user;
            if b.module().require(id)?.op() == IrOp::GetElement {
                Self::remove_dead(b, id)?;
                if !b.module().inst_has_uses(id)? {
                    remove_inst(b, id)?;
                }
            }
            Ok(())
        })
    }
    fn translate_unused(&mut self, b: &mut IrBuilder<'_>) -> ResultIr<()> {
        let m = b.module();
        let mut unused = Vec::new();
        for id in m.children(m.root())? {
            if m.require(id)?.op() == IrOp::GlobalParam
                && !m.inst_has_uses(id)?
                && !self.replaced.contains(&id)
                && m.match_through_attributed_type(m.unwrap_array(m.data_type(id)?)?, |op| {
                    op.is_in(
                        IrOp::FirstByteAddressBufferTypeBase,
                        IrOp::LastByteAddressBufferTypeBase,
                    )
                })?
                .is_some()
            {
                unused.push(id);
            }
        }
        for id in unused {
            let ty = uint(b)?;
            self.global(b, ty, id)?.ok_or(IrError::InvalidPayload)?;
        }
        Ok(())
    }

    fn raw_load(
        b: &mut IrBuilder<'_>,
        ty: InstId,
        buffer: InstId,
        offset: InstId,
    ) -> ResultIr<InstId> {
        b.emit_inst(
            IrOp::ByteAddressBufferLoad,
            Some(ty),
            &[Some(buffer), Some(offset)],
        )
    }
    fn aligned_word(b: &mut IrBuilder<'_>, offset: InstId) -> ResultIr<InstId> {
        let ty = data(b.module(), offset)?;
        let four = b.get_int_value(ty, 4)?;
        let word = b.emit_div(ty, offset, four)?;
        b.emit_mul(ty, word, four)
    }
    fn shift_amount(b: &mut IrBuilder<'_>, offset: InstId, aligned: InstId) -> ResultIr<InstId> {
        let ty = data(b.module(), offset)?;
        let delta = b.emit_sub(ty, offset, aligned)?;
        let eight = b.get_int_value(ty, 8)?;
        b.emit_mul(ty, delta, eight)
    }
    fn shifted_word(b: &mut IrBuilder<'_>, buffer: InstId, offset: InstId) -> ResultIr<InstId> {
        let aligned = Self::aligned_word(b, offset)?;
        let u = uint(b)?;
        let word = Self::raw_load(b, u, buffer, aligned)?;
        let shift = Self::shift_amount(b, offset, aligned)?;
        b.emit_shr(u, word, shift)
    }
    fn subword(
        &self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        buffer: InstId,
        offset: InstId,
        size: i64,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        let u = uint(b)?;
        let (mask, small) = match size {
            1 => (255, IrOp::UInt8Type),
            2 => (65535, IrOp::UInt16Type),
            _ => return Err(Failure::Unavailable),
        };
        if let Some(value) = store {
            // Upstream reads at the requested byte offset and writes the
            // merged word at the rounded-down address.
            let old = Self::raw_load(b, u, buffer, offset)?;
            let aligned = Self::aligned_word(b, offset)?;
            let shift = Self::shift_amount(b, offset, aligned)?;
            let value_ty = data(b.module(), value)?;
            let unsigned = self
                .unsigned(b.module().require(value_ty)?.op())
                .ok_or(Failure::Unavailable)?;
            let small = b.get_type(unsigned, &[])?;
            let bits = b.emit_bit_cast(small, value)?;
            let wide = cast(b, u, bits)?;
            let shifted = b.emit_shl(u, wide, shift)?;
            let mask = b.get_int_value(u, mask)?;
            let mask = b.emit_shl(u, mask, shift)?;
            let preserve = b.emit_bit_not(u, mask)?;
            let masked = b.emit_bit_and(u, old, preserve)?;
            let merged = b.emit_bit_or(u, masked, shifted)?;
            b.emit_byte_address_buffer_store(buffer, aligned, None, merged)?;
            Ok(None)
        } else {
            let shifted = Self::shifted_word(b, buffer, offset)?;
            let mask = b.get_int_value(u, mask)?;
            let masked = b.emit_bit_and(u, shifted, mask)?;
            let narrow = b.get_type(small, &[])?;
            let bits = cast(b, narrow, masked)?;
            Ok(Some(b.emit_bit_cast(ty, bits)?))
        }
    }

    // Misaligned accesses are recursively legalized at each word. Basic
    // operation lowering emits the two raw accesses at the computed offset.
    fn words(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        at: Address,
        offset: Option<InstId>,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        let u = uint(b)?;
        let wide = b.get_type(IrOp::UInt64Type, &[])?;
        let pointer = offset.is_some()
            && matches!(
                b.module().require(ty)?.op(),
                IrOp::PtrType | IrOp::RawPointerType
            );
        if let Some(value) = store {
            let bits = if pointer {
                b.emit_cast_ptr_to_int(value)?
            } else {
                b.emit_bit_cast(wide, value)?
            };
            let low = cast(b, u, bits)?;
            let shift = b.get_int_value(wide, 32)?;
            let shifted = b.emit_shr(wide, bits, shift)?;
            let high = cast(b, u, shifted)?;
            if let Some(offset) = offset {
                let next = offset_add(b, offset, 4)?;
                let zero = b.get_int_value(u, 0)?;
                b.emit_byte_address_buffer_store(at.buffer, offset, Some(zero), low)?;
                b.emit_byte_address_buffer_store(at.buffer, next, Some(zero), high)?;
            } else {
                self.lower(b, u, at, Some(low))?;
                self.lower(b, u, at.plus(4), Some(high))?;
            }
            Ok(None)
        } else {
            let (low, high) = if let Some(offset) = offset {
                let next = offset_add(b, offset, 4)?;
                (
                    Self::raw_load(b, u, at.buffer, offset)?,
                    Self::raw_load(b, u, at.buffer, next)?,
                )
            } else {
                (self.load(b, u, at)?, self.load(b, u, at.plus(4))?)
            };
            let low = cast(b, wide, low)?;
            let high = cast(b, wide, high)?;
            let shift = b.get_int_value(wide, 32)?;
            let shifted = b.emit_shl(wide, high, shift)?;
            let bits = b.emit_bit_or(wide, low, shifted)?;
            Ok(Some(if pointer {
                b.emit_cast_int_to_ptr(ty, bits)?
            } else {
                b.emit_bit_cast(ty, bits)?
            }))
        }
    }

    fn simple(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        at: Address,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        let offset = at.offset(b)?;
        if self.options.translate_to_structured_buffer_ops
            && let Some(buffer) = self.equivalent(b, Some(ty), at.buffer)?
        {
            let index_ty = data(b.module(), offset)?;
            let layout = natural_layout_in_builder(b, self.target, ty)?;
            let stride = b.get_int_value(index_ty, layout.stride())?;
            let index = b.emit_div(index_ty, offset, stride)?;
            return if let Some(value) = store {
                b.emit_inst(
                    IrOp::RWStructuredBufferStore,
                    Some(ty),
                    &[buffer, index, value].map(Some),
                )?;
                Ok(None)
            } else {
                Ok(Some(b.emit_inst(
                    IrOp::StructuredBufferLoad,
                    Some(ty),
                    &[buffer, index].map(Some),
                )?))
            };
        }
        if self.options.lower_basic_type_ops {
            let size = natural_layout_in_builder(b, self.target, ty)?.size;
            if size == 8 {
                return self.words(b, ty, at, Some(offset), store);
            }
            if size < 4 {
                return self.subword(b, ty, at.buffer, offset, size, store);
            }
        }
        if let Some(value) = store {
            b.emit_byte_address_buffer_store(at.buffer, offset, None, value)?;
            Ok(None)
        } else {
            Ok(Some(Self::raw_load(b, ty, at.buffer, offset)?))
        }
    }

    fn load(&mut self, b: &mut IrBuilder<'_>, ty: InstId, at: Address) -> Step<InstId> {
        self.lower(b, ty, at, None)?.ok_or(Failure::Unavailable)
    }

    fn sequence(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        at: Address,
        store: Option<InstId>,
        op: IrOp,
        element: InstId,
        count: i64,
    ) -> Step<Option<InstId>> {
        let stride = natural_layout_in_builder(b, self.target, element)?.stride();
        let mut values = Vec::new();
        let index_type = if store.is_some() {
            Some(b.get_type(IrOp::IntType, &[])?)
        } else {
            None
        };
        for i in 0..count {
            let sub = at.plus(i.wrapping_mul(stride));
            if let (Some(value), Some(index_type)) = (store, index_type) {
                let index = b.get_int_value(index_type, i)?;
                let component = b.emit_element_extract_as(Some(element), value, index)?;
                self.lower(b, element, sub, Some(component))?;
            } else {
                values.push(Some(self.load(b, element, sub)?));
            }
        }
        if store.is_some() {
            Ok(None)
        } else {
            Ok(Some(b.emit_inst(op, Some(ty), &values)?))
        }
    }

    fn grouped(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        at: Address,
        store: Option<InstId>,
        element: InstId,
        stride: i64,
        count: i64,
    ) -> Step<Option<InstId>> {
        let mut components = Vec::new();
        let mut first = 0i64;
        while first < count {
            let sub = at.plus(first.wrapping_mul(stride));
            let width = sub.group(b.module(), element, stride, count - first)?;
            if width == 1 {
                if let Some(value) = store {
                    let scalar = b.emit_element_extract_at_index(value, first)?;
                    self.lower(b, element, sub, Some(scalar))?;
                } else {
                    components.push(Some(self.load(b, element, sub)?));
                }
            } else {
                let group = b.get_vector_type(element, width)?;
                if let Some(value) = store {
                    let mut args = Vec::new();
                    for i in 0..width {
                        args.push(Some(b.emit_element_extract_at_index(value, first + i)?));
                    }
                    let part = b.emit_make_vector(Some(group), &args)?;
                    self.simple(b, group, sub, Some(part))?;
                } else {
                    let part = self
                        .simple(b, group, sub, None)?
                        .ok_or(Failure::Unavailable)?;
                    for i in 0..width {
                        components.push(Some(b.emit_element_extract_at_index(part, i)?));
                    }
                }
            }
            first += width;
        }
        if store.is_some() {
            Ok(None)
        } else {
            Ok(Some(b.emit_make_vector(Some(ty), &components)?))
        }
    }

    fn matrix_columns(
        &mut self,
        b: &mut IrBuilder<'_>,
        matrix: InstId,
        mut at: Address,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        let m = b.module();
        let element = arg(m, matrix, 0)?;
        let rows = m.int_value(arg(m, matrix, 1)?)?;
        let cols = m.int_value(arg(m, matrix, 2)?)?;
        if let Some(value) = store {
            let mut vectors = Vec::new();
            for r in 0..rows {
                vectors.push(b.emit_element_extract_at_index(value, r)?);
            }
            for c in 0..cols {
                let mut values = Vec::new();
                for &row in &vectors {
                    values.push(Some(b.emit_element_extract_at_index(row, c)?));
                }
                let ty = b.get_vector_type(element, rows)?;
                let column = b.emit_make_vector(Some(ty), &values)?;
                let layout = layout_in_builder(b, self.target, self.rules, ty).unwrap_or_default();
                // Column stores in Slang continue even when a column has
                // no available layout. Invalid IR still propagates an error.
                if let Err(Failure::Ir(e)) = self.lower(b, ty, at, Some(column)) {
                    return Err(e.into());
                }
                at = at.plus(layout.stride());
            }
            Ok(None)
        } else {
            let ty = b.get_vector_type(element, rows)?;
            let layout = layout_in_builder(b, self.target, self.rules, ty).unwrap_or_default();
            let mut values = Vec::new();
            for _ in 0..cols {
                let col = self.load(b, ty, at)?;
                for r in 0..rows {
                    values.push(b.emit_element_extract_at_index(col, r)?);
                }
                at = at.plus(layout.stride());
            }
            let mut elements = Vec::new();
            for r in 0..rows {
                for c in 0..cols {
                    elements.push(Some(values[(c * rows + r) as usize]));
                }
            }
            Ok(Some(b.emit_make_matrix(Some(matrix), &elements)?))
        }
    }

    fn bitcast_access(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        storage: InstId,
        at: Address,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        if let Some(value) = store {
            let bits = b.emit_bit_cast(storage, value)?;
            self.simple(b, storage, at, Some(bits))
        } else {
            let bits = self
                .simple(b, storage, at, None)?
                .ok_or(Failure::Unavailable)?;
            Ok(Some(b.emit_bit_cast(ty, bits)?))
        }
    }

    // A value selects a store. Loads instead produce a value of the
    // original type, reassembling aggregate elements in source order.
    fn lower(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        at: Address,
        store: Option<InstId>,
    ) -> Step<Option<InstId>> {
        let m = b.module();
        let kind = m.match_id_through_attributed_type(Some(ty), |op| {
            basic(op)
                || matches!(
                    op,
                    IrOp::StructType
                        | IrOp::ArrayType
                        | IrOp::UnsizedArrayType
                        | IrOp::DescriptorHandleType
                        | IrOp::VectorType
                        | IrOp::MatrixType
                )
        })?;
        let Some(id) = kind else {
            return self.simple(b, ty, at, store);
        };
        let node = m.require(id)?;
        let op = node.op();
        match op {
            IrOp::StructType => {
                let fields = struct_fields(m, id)?.collect::<ResultIr<Vec<_>>>()?;
                let mut args = Vec::new();
                for (field, field_ty) in fields {
                    let field_ty = field_ty.ok_or(IrError::InvalidPayload)?;
                    let offset = b.with_fresh_context(|b| {
                        offset_in_builder(b, Some(self.target), self.rules, field)
                    })?;
                    let sub = at.plus(offset);
                    if let Some(value) = store {
                        let key = b.module().require(field)?.checked_operand(0)?;
                        let v = b.emit_field_extract_as(field_ty, value, key)?;
                        self.lower(b, field_ty, sub, Some(v))?;
                    } else {
                        args.push(Some(self.load(b, field_ty, sub)?));
                    }
                }
                return if store.is_some() {
                    Ok(None)
                } else {
                    Ok(Some(b.emit_make_struct(Some(ty), &args)?))
                };
            }
            IrOp::DescriptorHandleType if self.options.translate_to_structured_buffer_ops => {
                let wide = is_descriptor_handle_represented_as_uint64(
                    m,
                    Some(id),
                    self.target.bindless_texture_nv,
                )?;
                let (storage, pack, unpack) = if wide {
                    (
                        b.get_type(IrOp::UInt64Type, &[])?,
                        IrOp::CastDescriptorHandleToUInt64,
                        IrOp::CastUInt64ToDescriptorHandle,
                    )
                } else {
                    let u = uint(b)?;
                    (
                        b.get_vector_type(u, 2)?,
                        IrOp::CastDescriptorHandleToUInt2,
                        IrOp::CastUInt2ToDescriptorHandle,
                    )
                };
                if let Some(value) = store {
                    let raw = b.emit_inst(pack, Some(storage), &[Some(value)])?;
                    return self.lower(b, storage, at, Some(raw));
                }
                let raw = self.load(b, storage, at)?;
                return Ok(Some(b.emit_inst(unpack, Some(id), &[Some(raw)])?));
            }
            IrOp::MatrixType => {
                if m.int_value(node.required_operand(3)?)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR)
                {
                    return self.matrix_columns(b, id, at, store);
                }
                if let Some(rows) = m.int_literal_value(node.operand(1))? {
                    let args = [node.operand(0), node.operand(2)];
                    let row = b.get_type(IrOp::VectorType, &args)?;
                    return self.sequence(b, ty, at, store, IrOp::MakeMatrix, row, rows);
                }
            }
            IrOp::ArrayType | IrOp::UnsizedArrayType | IrOp::VectorType => {
                let vector = op == IrOp::VectorType;
                let element = node.required_operand(0)?;
                let count = if vector {
                    node.checked_operand(1)?
                } else {
                    m.array_element_count(id)?
                };
                if let Some(n) = m.int_literal_value(count)? {
                    let stride = natural_layout_in_builder(b, self.target, element)?.stride();
                    if !self.options.scalarize_vector_load_store {
                        if at.aligned(b.module(), stride.wrapping_mul(n))? {
                            let ty = if let Some(value) = store {
                                data(b.module(), value)?
                            } else {
                                ty
                            };
                            return self.simple(b, ty, at, store);
                        }
                        if vector && !self.options.use_bit_cast_from_uint {
                            return self.grouped(b, id, at, store, element, stride, n);
                        }
                    }
                    let make = if vector {
                        IrOp::MakeVector
                    } else {
                        IrOp::MakeArray
                    };
                    return self.sequence(b, ty, at, store, make, element, n);
                }
                if vector
                    && self.options.use_bit_cast_from_uint
                    && let Some(elem) = m.match_through_attributed_type(Some(element), basic)?
                    && let Some(unsigned) = self.unsigned(elem.op())
                {
                    let u = b.get_type(unsigned, &[])?;
                    let vec = b.get_type(IrOp::VectorType, &[Some(u), count])?;
                    return self.bitcast_access(b, id, vec, at, store);
                }
            }
            _ if basic(op) => {
                if self.natural_alignment {
                    let layout = natural_layout_in_builder(b, self.target, ty)?;
                    if layout.size == 8 && !at.aligned(b.module(), layout.stride())? {
                        return self.words(b, ty, at, None, store);
                    }
                }
                if self.options.use_bit_cast_from_uint {
                    if store.is_none()
                        && self.options.load_half_from_32_bit_words
                        && op == IrOp::HalfType
                    {
                        debug_assert!(
                            self.options.lower_basic_type_ops
                                && !self.options.translate_to_structured_buffer_ops
                        );
                        let offset = at.offset(b)?;
                        let shifted = Self::shifted_word(b, at.buffer, offset)?;
                        let pair = b.get_vector_type(id, 2)?;
                        let halves = b.emit_bit_cast(pair, shifted)?;
                        return Ok(Some(b.emit_element_extract_at_index(halves, 0)?));
                    }
                    if let Some(unsigned) = self.unsigned(op) {
                        let storage = b.get_type(unsigned, &[])?;
                        return self.bitcast_access(b, id, storage, at, store);
                    }
                }
            }
            _ => (),
        }
        self.simple(b, ty, at, store)
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, sink: &mut DiagnosticSink, id: InstId) -> Checked {
        let m = b.module();
        let node = m.require(id)?;
        let store = match node.op() {
            IrOp::GetEquivalentStructuredBuffer => {
                let ty = data(m, id)?;
                if is_unsized_buffer_type(m, ty)? && cpu_or_cuda(self.target.target) {
                    return Ok(());
                }
                let element = m
                    .match_through_attributed_type(Some(ty), structured)?
                    .ok_or(IrError::InvalidPayload)?
                    .checked_operand(0)?;
                let buffer = node.required_operand(0)?;
                b.set_insert_location(InsertLocation::Before(id));
                if let Some(dest) = self.equivalent(b, element, buffer)? {
                    b.replace_uses(id, dest)?;
                    remove_inst(b, id)?;
                }
                return Ok(());
            }
            IrOp::ByteAddressBufferLoad => None,
            IrOp::ByteAddressBufferStore => Some(node.required_operand(3)?),
            _ => return Ok(()),
        };
        let ty = data(m, store.unwrap_or(id))?;
        let at = Address {
            buffer: node.required_operand(0)?,
            base: node.required_operand(1)?,
            immediate: 0,
            alignment: m
                .int_literal_value(node.checked_operand(2)?)?
                .ok_or(IrError::InvalidPayload)?,
        };
        self.validate_alignment(b, sink, ty, at)?;
        if store.is_some() && self.options.minimum_store_scalar_size > 0 && self.too_small(b, ty)? {
            let subject = b.module().diagnostic_subject(ty)?;
            emit_generated(
                sink,
                b"byteAddressBufferSubWordStoreNotSupportedInWgsl",
                &[
                    ("type", Value::IrInst(&subject)),
                    (
                        "location",
                        Value::Location(b.module().require(id)?.source_loc),
                    ),
                ],
            )?;
            remove_inst(b, id)?;
            return Ok(());
        }
        if self.legal(b.module(), ty)? {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(id));
        match self.lower(b, ty, at, store) {
            Err(Failure::Unavailable) => return Ok(()),
            Err(Failure::Ir(e)) => return Err(e.into()),
            Ok(Some(value)) => b.replace_uses(id, value)?,
            Ok(None) => (),
        }
        remove_inst(b, id)?;
        Ok(())
    }

    fn run(mut self, b: &mut IrBuilder<'_>, sink: &mut DiagnosticSink) -> Checked {
        let mut work = vec![b.module().root()];
        while let Some(id) = work.pop() {
            if b.module().inst(id).is_none() {
                continue;
            }
            b.with_fresh_context(|b| self.process(b, sink, id))?;
            if b.module().inst(id).is_some() {
                let first = work.len();
                work.extend(b.module().children(id)?);
                work[first..].reverse();
            }
        }
        if self.options.translate_to_structured_buffer_ops {
            self.translate_unused(b)?;
        }
        for &id in &self.replaced {
            Self::remove_dead(b, id)?;
            if !b.module().inst_has_uses(id)? {
                remove_inst(b, id)?;
            }
        }
        Ok(())
    }
}

/// Legalize loads, stores and structured views using the resolved target
/// layout, CPU emission mode and Vulkan layout selection.
pub fn legalize_byte_address_buffer_ops(
    m: &mut IrModule,
    target: LayoutTarget,
    emit_cpu_via_llvm: bool,
    use_gl_layout: bool,
    sink: &mut DiagnosticSink,
    options: ByteAddressBufferLegalizationOptions,
) -> Checked {
    let rule = if use_gl_layout {
        Rule::Std430
    } else {
        Rule::Natural
    };
    let context = Context {
        target,
        rules: TypeLayoutRules::get(rule).unwrap(),
        options,
        natural_alignment: options.translate_to_structured_buffer_ops
            || is_cpu_target_via_llvm(target.target, emit_cpu_via_llvm),
        replaced: IndexSet::new(),
        cache: HashMap::new(),
    };
    IrBuilder::new(m).transact_result(|b| context.run(b, sink))
}
