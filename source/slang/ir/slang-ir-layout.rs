// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-layout.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_desc_util::ArtifactDesc,
    capability::CapabilityName,
    compiler_options::{
        CompilerOptionName, CompilerOptionSet, CompilerOptionValueKind, MATRIX_LAYOUT_COLUMN_MAJOR,
    },
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, TypeLayoutRuleName as Rule,
        is_ir_type_op,
    },
    ir_check_recursion::is_type_recursive,
    ir_insts_info::IrOp,
    ir_util::{
        RTTI_HANDLE_SIZE, RTTI_HEADER_SIZE, get_interface_any_value_size,
        is_descriptor_handle_represented_as_uint64, is_unsized_buffer_type, struct_fields,
    },
    type_text_util::compile_target as target,
};
use std::collections::HashSet;

pub fn align(value: i64, alignment: i32) -> i64 {
    let mask = i64::from(alignment) - 1;
    value.wrapping_add(mask) & !mask
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeAndAlignment {
    pub size: i64,
    pub alignment: i32,
}

impl Default for SizeAndAlignment {
    fn default() -> Self {
        Self::new(0, 1)
    }
}

impl SizeAndAlignment {
    pub const INDETERMINATE_SIZE: i64 = i64::MIN;
    pub const fn new(size: i64, alignment: i32) -> Self {
        Self { size, alignment }
    }
    pub fn stride(self) -> i64 {
        align(self.size, self.alignment)
    }
    fn scalar(size: i32) -> Self {
        Self::new(i64::from(size), size)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutError {
    Unavailable,
    Indeterminate,
    RecursiveType,
    Ir(IrError),
}
impl From<IrError> for LayoutError {
    fn from(error: IrError) -> Self {
        Self::Ir(error)
    }
}

type LayoutResult<T = SizeAndAlignment> = Result<T, LayoutError>;

/// TargetRequest inputs used by this pass. The host can supply pointer and
/// string layouts obtained from LLVM when available.
#[derive(Clone, Copy, Debug)]
pub struct LayoutTarget {
    pub target: i32,
    pub pointer_size: i32,
    pub string_layout: Option<SizeAndAlignment>,
    pub bindless_texture_nv: bool,
}
impl LayoutTarget {
    pub fn new(target: i32, options: &CompilerOptionSet) -> Self {
        let host = matches!(
            target,
            target::C_SOURCE
                | target::SHADER_SHARED_LIBRARY
                | target::HOST_SHARED_LIBRARY
                | target::OBJECT_CODE
                | target::HOST_EXECUTABLE
                | target::HOST_HOST_CALLABLE
                | target::SHADER_HOST_CALLABLE
                | target::CPP_SOURCE
                | target::CPP_HEADER
                | target::HOST_CPP_SOURCE
                | target::CUDA_OBJECT_CODE
                | target::CUDA_SOURCE
                | target::CUDA_HEADER
        );
        let bindless_texture_nv = options
            .get_array(CompilerOptionName::Capability)
            .iter()
            .any(|value| {
                value.kind == CompilerOptionValueKind::INT
                    && value.int_value
                        == i32::from(CapabilityName::lookup(b"spvBindlessTextureNV").raw())
            });
        Self {
            target,
            pointer_size: if host {
                std::mem::size_of::<usize>() as i32
            } else {
                8
            },
            string_layout: None,
            bindless_texture_nv,
        }
    }
}

pub(crate) fn is_d3d_target(target: i32) -> bool {
    matches!(
        target,
        target::HLSL | target::DXBC | target::DXBC_ASM | target::DXIL | target::DXIL_ASM
    )
}

pub(crate) fn is_cuda_target(target: i32) -> bool {
    matches!(
        target,
        target::CUDA_SOURCE | target::CUDA_HEADER | target::PTX
    )
}

pub(crate) fn cpu_or_cuda(target: i32) -> bool {
    ArtifactDesc::for_compile_target(target).is_cpu_like_target() || is_cuda_target(target)
}

pub(crate) fn is_metal_target(target: i32) -> bool {
    matches!(
        target,
        target::METAL | target::METAL_LIB | target::METAL_LIB_ASM
    )
}

pub(crate) fn resources_are_bindless(target: i32) -> bool {
    cpu_or_cuda(target) || is_metal_target(target)
}

/// The Metal parameter block selects the natural rules, including their cache key.
#[derive(Clone, Copy, Debug)]
pub struct TypeLayoutRules {
    pub rule_name: Rule,
}

impl TypeLayoutRules {
    pub fn get(name: Rule) -> Option<Self> {
        let rule_name = match name {
            Rule::Count => return None,
            Rule::MetalParameterBlock => Rule::Natural,
            other => other,
        };
        Some(Self { rule_name })
    }

    pub fn align_composite_element(self, mut layout: SizeAndAlignment) -> SizeAndAlignment {
        match self.rule_name {
            Rule::C | Rule::CUDA | Rule::LLVM => layout.size = layout.stride(),
            Rule::D3DConstantBuffer => layout.alignment = 16,
            Rule::Std140 => {
                layout.alignment = align(i64::from(layout.alignment), 16) as i32;
                layout.size = layout.stride();
            }
            _ => {}
        }
        layout
    }

    pub fn vector_size_and_alignment(
        self,
        element: SizeAndAlignment,
        count: i64,
    ) -> SizeAndAlignment {
        let size = element.size.wrapping_mul(count);
        match self.rule_name {
            Rule::CUDA => {
                let alignment =
                    i64::from(element.alignment).wrapping_mul(if count == 3 { 1 } else { count });
                SizeAndAlignment::new(size, alignment.min(16) as i32)
            }
            Rule::Std430 | Rule::Std140 => {
                let alignment = element
                    .size
                    .wrapping_mul(if count == 3 { 4 } else { count });
                SizeAndAlignment::new(i64::from(size as i32), alignment as i32)
            }
            Rule::LLVM => {
                let mut alignment = i64::from(element.alignment);
                while alignment < size {
                    assert!(alignment > 0, "invalid LLVM vector element alignment");
                    alignment = alignment
                        .checked_mul(2)
                        .expect("LLVM vector alignment overflow");
                }
                SizeAndAlignment::new(size, alignment as i32)
            }
            _ => SizeAndAlignment::new(size, element.alignment),
        }
    }

    pub fn adjust_offset(
        self,
        m: &IrModule,
        offset: i64,
        element_size: i64,
        previous: Option<InstId>,
        previous_alignment: i32,
    ) -> Result<i64, IrError> {
        Ok(match self.rule_name {
            Rule::C | Rule::CUDA | Rule::LLVM => align(offset, previous_alignment),
            Rule::D3DConstantBuffer
                if offset / 16 != offset.wrapping_add(element_size).wrapping_sub(1) / 16 =>
            {
                align(offset, 16)
            }
            Rule::Std430 | Rule::Std140
                if m.match_through_attributed_type(previous, |op| {
                    matches!(op.main_op(), IrOp::MatrixType | IrOp::StructType)
                        || op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                })?
                .is_some() =>
            {
                align(offset, previous_alignment)
            }
            _ => offset,
        })
    }

    pub fn calc_size_and_alignment(
        self,
        module: &mut IrModule,
        target: Option<LayoutTarget>,
        ty: InstId,
    ) -> LayoutResult {
        LayoutContext::new(&mut IrBuilder::new(module), target, self).calculate(ty)
    }
}

pub fn get_type_layout_rule_name_from_op(op: IrOp, default: Rule) -> Option<Rule> {
    Some(match op {
        IrOp::DefaultBufferLayoutType | IrOp::DefaultPushConstantBufferLayoutType => default,
        IrOp::Std140BufferLayoutType => Rule::Std140,
        IrOp::Std430BufferLayoutType => Rule::Std430,
        IrOp::ScalarBufferLayoutType => Rule::Natural,
        IrOp::CBufferLayoutType => Rule::C,
        IrOp::D3DConstantBufferLayoutType => Rule::D3DConstantBuffer,
        IrOp::MetalParameterBlockLayoutType => Rule::MetalParameterBlock,
        IrOp::CUDABufferLayoutType => Rule::CUDA,
        IrOp::LLVMBufferLayoutType => Rule::LLVM,
        _ => return None,
    })
}

pub fn get_op_from_type_layout_rule_name(rule: Rule) -> IrOp {
    match rule {
        Rule::Std140 => IrOp::Std140BufferLayoutType,
        Rule::Std430 => IrOp::Std430BufferLayoutType,
        Rule::Natural => IrOp::ScalarBufferLayoutType,
        Rule::C => IrOp::CBufferLayoutType,
        Rule::D3DConstantBuffer => IrOp::D3DConstantBufferLayoutType,
        Rule::MetalParameterBlock => IrOp::MetalParameterBlockLayoutType,
        Rule::CUDA => IrOp::CUDABufferLayoutType,
        Rule::LLVM => IrOp::LLVMBufferLayoutType,
        Rule::Count => IrOp::DefaultBufferLayoutType,
    }
}

fn decoration(m: &IrModule, id: InstId, op: IrOp, rule: Rule) -> Result<Option<InstId>, IrError> {
    for raw in m.decorations(id)? {
        if let Some(d) =
            m.match_id_through_attributed_type(Some(raw), |candidate| candidate.main_op() == op)?
            && m.int_value(m.require(d)?.required_operand(0)?)? == rule as i64
        {
            return Ok(Some(d));
        }
    }
    Ok(None)
}

pub fn find_size_and_alignment_decoration_for_layout(
    m: &IrModule,
    ty: InstId,
    rule: Rule,
) -> Result<Option<InstId>, IrError> {
    decoration(m, ty, IrOp::SizeAndAlignmentDecoration, rule)
}
pub fn find_offset_decoration_for_layout(
    m: &IrModule,
    field: InstId,
    rule: Rule,
) -> Result<Option<InstId>, IrError> {
    decoration(m, field, IrOp::OffsetDecoration, rule)
}

struct LayoutContext<'a, 'm> {
    b: &'a mut IrBuilder<'m>,
    target: Option<LayoutTarget>,
    rules: TypeLayoutRules,
    active: HashSet<InstId>,
}
impl<'a, 'm> LayoutContext<'a, 'm> {
    fn new(b: &'a mut IrBuilder<'m>, target: Option<LayoutTarget>, rules: TypeLayoutRules) -> Self {
        Self {
            b,
            target,
            rules,
            active: HashSet::new(),
        }
    }

    fn get(&mut self, ty: InstId) -> LayoutResult {
        let mut layout = SizeAndAlignment::default();
        self.get_into(ty, &mut layout)?;
        Ok(layout)
    }

    // Only direct recursion writes a result on failure. An unsized array
    // observes the alignment left in its element query's output.
    fn get_into(&mut self, ty: InstId, out: &mut SizeAndAlignment) -> LayoutResult<()> {
        let rule = self.rules.rule_name;
        if let Some(d) = find_size_and_alignment_decoration_for_layout(self.b.module(), ty, rule)? {
            let d = self.b.module().require(d)?;
            *out = SizeAndAlignment::new(
                self.b.module().int_value(d.required_operand(1)?)?,
                self.b.module().int_value(d.required_operand(2)?)? as i32,
            );
            return Ok(());
        }
        if is_type_recursive(self.b.module(), ty)? {
            *out = SizeAndAlignment::new(0, 0);
            return Err(LayoutError::RecursiveType);
        }
        let result = self.calculate(ty)?;
        if self.b.module().reaches_ancestor(ty, self.b.module().root()) {
            let b = &mut *self.b;
            let int = b.get_type(IrOp::IntType, &[])?;
            let wide = b.get_type(IrOp::Int64Type, &[])?;
            // The pinned Linux build evaluates addDecoration arguments right to
            // left. Creation order is visible in the module's hoisted constants.
            let alignment = b.get_int_value(int, i64::from(result.alignment))?;
            let size = b.get_int_value(wide, result.size)?;
            let key = b.get_int_value(int, rule as i64)?;
            b.add_decoration(
                ty,
                IrOp::SizeAndAlignmentDecoration,
                &[key, size, alignment].map(Some),
            )?;
        }
        *out = result;
        Ok(())
    }

    fn calculate(&mut self, ty: InstId) -> LayoutResult {
        if !self.active.insert(ty) {
            return Err(LayoutError::RecursiveType);
        }
        let result = self.layout_type(ty);
        self.active.remove(&ty);
        result
    }

    fn array(&mut self, element: Option<InstId>, count: Option<InstId>) -> LayoutResult {
        let count = self
            .b
            .module()
            .match_id_through_attributed_type(count, |op| op.main_op() == IrOp::IntLit)?
            .ok_or(LayoutError::Unavailable)?;
        let count = self.b.module().int_value(count)?;
        if count == 0 {
            return Ok(SizeAndAlignment::default());
        }
        let element = self.get(element.ok_or(IrError::InvalidOperand)?)?;
        let element = self.rules.align_composite_element(element);
        let size = element
            .stride()
            .wrapping_mul(count.wrapping_sub(1))
            .wrapping_add(element.size);
        Ok(SizeAndAlignment::new(size, element.alignment))
    }

    fn aggregate(&mut self, ty: InstId, structure: bool) -> LayoutResult {
        let mut fields = Vec::new();
        if structure {
            for item in struct_fields(self.b.module(), ty)? {
                fields.push(item.map(|(field, element)| (Some(field), element)));
            }
        } else {
            fields.extend(
                self.b
                    .module()
                    .require(ty)?
                    .operands()
                    .map(|element| Ok((None, element))),
            );
        }
        let mut layout = SizeAndAlignment::default();
        let mut previous = None;
        let mut previous_alignment = 0;
        let mut final_array = false;
        for field in fields {
            let (field, element) = field?;
            if cfg!(feature = "ir-validation") {
                debug_assert!(!final_array, "an unsized field must be last");
            }
            let element = element.ok_or(IrError::InvalidOperand)?;
            let item = self.get(element)?;
            final_array = structure && item.size == SizeAndAlignment::INDETERMINATE_SIZE;
            let explicit = if let Some(field) = field {
                let key = self.b.module().require(field)?.required_operand(0)?;
                self.b.module().find_decoration_matching(key, |op| {
                    op.main_op() == IrOp::VkStructOffsetDecoration
                })?
            } else {
                None
            };
            let offset = if let Some(d) = explicit {
                self.b
                    .module()
                    .int_value(self.b.module().require(d)?.required_operand(0)?)?
            } else {
                self.rules.adjust_offset(
                    self.b.module(),
                    layout.size,
                    item.size,
                    previous,
                    previous_alignment,
                )?
            };
            layout.size = align(offset, item.alignment);
            layout.alignment = layout.alignment.max(item.alignment);
            if let Some(field) = field
                && self.b.module().reaches_ancestor(ty, self.b.module().root())
            {
                let b = &mut *self.b;
                let offset = b.get_default_int_value(layout.size)?;
                let name = b.get_default_int_value(self.rules.rule_name as i64)?;
                b.add_decoration(field, IrOp::OffsetDecoration, &[Some(name), Some(offset)])?;
            }
            if !final_array {
                layout.size = layout.size.wrapping_add(item.size);
            }
            previous = if structure {
                Some(element)
            } else {
                self.b
                    .module()
                    .match_id_through_attributed_type(Some(element), is_ir_type_op)?
            };
            previous_alignment = item.alignment;
        }
        Ok(self.rules.align_composite_element(layout))
    }

    fn layout_type(&mut self, ty: InstId) -> LayoutResult {
        let inst = self.b.module().require(ty)?;
        let op = inst.op();
        let rule = self.rules.rule_name;
        let builtin = match op {
            IrOp::Int8Type | IrOp::UInt8Type | IrOp::FloatE5M2Type | IrOp::FloatE4M3Type => Some(1),
            IrOp::Int16Type | IrOp::UInt16Type | IrOp::HalfType | IrOp::BFloat16Type => Some(2),
            IrOp::IntType | IrOp::UIntType | IrOp::FloatType | IrOp::SetTagType => Some(4),
            IrOp::Int64Type | IrOp::UInt64Type | IrOp::DoubleType => Some(8),
            IrOp::BoolType => Some(if matches!(rule, Rule::C | Rule::CUDA | Rule::LLVM) {
                1
            } else {
                4
            }),
            _ => None,
        };
        if let Some(size) = builtin {
            return Ok(SizeAndAlignment::scalar(size));
        }
        match op {
            IrOp::VoidType | IrOp::TupleNameType => Ok(SizeAndAlignment::default()),
            IrOp::StructType | IrOp::TupleType => self.aggregate(ty, op == IrOp::StructType),
            IrOp::ArrayType => {
                let element = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                self.array(element, self.b.module().array_element_count(ty)?)
            }
            IrOp::AtomicType | IrOp::EnumType => self.calculate(inst.required_operand(0)?),
            IrOp::UnsizedArrayType => {
                let mut layout = SizeAndAlignment::default();
                if let Err(LayoutError::Ir(error)) =
                    self.get_into(inst.required_operand(0)?, &mut layout)
                {
                    return Err(error.into());
                }
                layout.size = SizeAndAlignment::INDETERMINATE_SIZE;
                Ok(layout)
            }
            IrOp::VectorType | IrOp::MetalPackedVectorType => {
                let count = inst.operands().nth(1).ok_or(IrError::InvalidOperand)?;
                let element = self.get(inst.required_operand(0)?)?;
                let count = count.ok_or(LayoutError::Indeterminate)?;
                if self.b.module().require(count)?.op() != IrOp::IntLit {
                    return Err(LayoutError::Indeterminate);
                }
                let count = self.b.module().int_value(count)?;
                if op == IrOp::MetalPackedVectorType {
                    Ok(SizeAndAlignment::new(
                        element.stride().wrapping_mul(count),
                        element.alignment,
                    ))
                } else {
                    Ok(self.rules.vector_size_and_alignment(element, count))
                }
            }
            IrOp::AnyValueType => {
                let size = self.b.module().int_value(inst.required_operand(0)?)?;
                Ok(self
                    .rules
                    .align_composite_element(SizeAndAlignment::new(size, 4)))
            }
            IrOp::WitnessTableType | IrOp::WitnessTableIDType | IrOp::RTTIHandleType => {
                Ok(SizeAndAlignment::new(RTTI_HANDLE_SIZE as i64, 4))
            }
            IrOp::InterfaceType => {
                let size = get_interface_any_value_size(self.b.module(), ty)?
                    .wrapping_add(RTTI_HEADER_SIZE as i64);
                Ok(self
                    .rules
                    .align_composite_element(SizeAndAlignment::new(align(size, 4), 4)))
            }
            IrOp::MatrixType => {
                let Some(layout) = inst.operands().nth(3).ok_or(IrError::InvalidOperand)? else {
                    return Err(LayoutError::Indeterminate);
                };
                if self.b.module().require(layout)?.op() != IrOp::IntLit {
                    return Err(LayoutError::Indeterminate);
                }
                let column_major =
                    self.b.module().int_value(layout)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR);
                let vector = [
                    inst.operand(0),
                    inst.operand(if column_major { 1 } else { 2 }),
                ];
                let count = inst.operand(if column_major { 2 } else { 1 });
                let vector = self.b.get_type(IrOp::VectorType, &vector)?;
                self.array(Some(vector), count)
            }
            IrOp::IntPtrType
            | IrOp::UIntPtrType
            | IrOp::OutParamType
            | IrOp::BorrowInOutParamType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::ByValueBorrowInParamType
            | IrOp::RawPointerType
            | IrOp::PtrType
            | IrOp::NativePtrType
            | IrOp::ComPtrType
            | IrOp::NativeStringType
            | IrOp::RaytracingAccelerationStructureType
            | IrOp::FuncType => Ok(SizeAndAlignment::scalar(
                self.target.ok_or(LayoutError::Unavailable)?.pointer_size,
            )),
            IrOp::StringType => self
                .target
                .and_then(|t| t.string_layout)
                .filter(|layout| layout.size != 0)
                .ok_or(LayoutError::Unavailable),
            IrOp::ScalarBufferLayoutType
            | IrOp::CBufferLayoutType
            | IrOp::Std140BufferLayoutType
            | IrOp::Std430BufferLayoutType
            | IrOp::DefaultBufferLayoutType => Ok(SizeAndAlignment::new(0, 4)),
            IrOp::UntypedResourceHandleType | IrOp::UntypedSamplerHandleType => {
                Err(IrError::InvalidInstruction.into())
            }
            IrOp::DescriptorHandleType => {
                let request = self.target.ok_or(LayoutError::Unavailable)?;
                if is_descriptor_handle_represented_as_uint64(
                    self.b.module(),
                    Some(ty),
                    request.bindless_texture_nv,
                )? {
                    Ok(SizeAndAlignment::scalar(8))
                } else if resources_are_bindless(request.target) {
                    self.calculate(inst.required_operand(0)?)
                } else {
                    let vector = self
                        .b
                        .with_insert_location(InsertLocation::Before(ty), |b| {
                            let uint = b.get_type(IrOp::UIntType, &[])?;
                            b.get_vector_type(uint, 2)
                        })?;
                    self.get(vector)
                }
            }
            IrOp::AttributedType => {
                for attr in inst.operands().skip(1) {
                    if !matches!(
                        self.b
                            .module()
                            .require(attr.ok_or(IrError::InvalidOperand)?)?
                            .op(),
                        IrOp::NoDiffAttr | IrOp::UNormAttr | IrOp::SNormAttr
                    ) {
                        return Err(IrError::InvalidInstruction.into());
                    }
                }
                self.get(inst.required_operand(0)?)
            }
            _ if is_unsized_buffer_type(self.b.module(), ty)? => {
                let size = self
                    .target
                    .filter(|t| cpu_or_cuda(t.target))
                    .map_or(8, |t| t.pointer_size);
                Ok(SizeAndAlignment::scalar(size))
            }
            _ if self.b.module().structured_buffer_type(Some(ty))?.is_some() => {
                let cpu = cpu_or_cuda(self.target.ok_or(LayoutError::Unavailable)?.target);
                Ok(SizeAndAlignment::new(if cpu { 16 } else { 8 }, 8))
            }
            _ if op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                ) =>
            {
                Ok(SizeAndAlignment::scalar(8))
            }
            _ => Err(LayoutError::Unavailable),
        }
    }
}

pub fn get_size_and_alignment(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    rules: TypeLayoutRules,
    ty: InstId,
) -> LayoutResult {
    LayoutContext::new(&mut IrBuilder::new(module), target, rules).get(ty)
}

fn cached_offset(m: &IrModule, field: InstId, rule: Rule) -> Result<Option<i64>, IrError> {
    find_offset_decoration_for_layout(m, field, rule)?
        .map(|id| m.int_value(m.require(id)?.required_operand(1)?))
        .transpose()
}

pub fn get_offset(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    rules: TypeLayoutRules,
    field: InstId,
) -> LayoutResult<i64> {
    offset_in_builder(&mut IrBuilder::new(module), target, rules, field)
}

pub(crate) fn offset_in_builder(
    b: &mut IrBuilder<'_>,
    target: Option<LayoutTarget>,
    rules: TypeLayoutRules,
    field: InstId,
) -> LayoutResult<i64> {
    let module = b.module();
    if let Some(offset) = cached_offset(module, field, rules.rule_name)? {
        return Ok(offset);
    }
    let parent = module.require(field)?.parent();
    let structure = module
        .match_id_through_attributed_type(parent, |op| op.main_op() == IrOp::StructType)?
        .ok_or(LayoutError::Unavailable)?;
    LayoutContext::new(b, target, rules).get(structure)?;
    cached_offset(b.module(), field, rules.rule_name)?.ok_or(LayoutError::Unavailable)
}

// Passes that emit instructions while consulting layout must journal cache
// decorations and types in the same transaction as the instructions.
pub(crate) fn natural_layout_in_builder(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    ty: InstId,
) -> LayoutResult {
    layout_in_builder(b, target, TypeLayoutRules::get(Rule::Natural).unwrap(), ty)
}

pub(crate) fn layout_in_builder(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    rules: TypeLayoutRules,
    ty: InstId,
) -> LayoutResult {
    b.with_fresh_context(|b| LayoutContext::new(b, Some(target), rules).get(ty))
}

pub(crate) fn natural_offset_in_builder(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    field: InstId,
) -> LayoutResult<i64> {
    b.with_fresh_context(|b| {
        offset_in_builder(
            b,
            Some(target),
            TypeLayoutRules::get(Rule::Natural).unwrap(),
            field,
        )
    })
}

pub fn get_natural_size_and_alignment(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    ty: InstId,
) -> LayoutResult {
    get_size_and_alignment(
        module,
        target,
        TypeLayoutRules::get(Rule::Natural).unwrap(),
        ty,
    )
}

pub fn get_std430_size_and_alignment(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    ty: InstId,
) -> LayoutResult {
    get_size_and_alignment(
        module,
        target,
        TypeLayoutRules::get(Rule::Std430).unwrap(),
        ty,
    )
}

pub fn get_natural_offset(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    field: InstId,
) -> LayoutResult<i64> {
    get_offset(
        module,
        target,
        TypeLayoutRules::get(Rule::Natural).unwrap(),
        field,
    )
}

pub fn get_std430_offset(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    field: InstId,
) -> LayoutResult<i64> {
    get_offset(
        module,
        target,
        TypeLayoutRules::get(Rule::Std430).unwrap(),
        field,
    )
}
