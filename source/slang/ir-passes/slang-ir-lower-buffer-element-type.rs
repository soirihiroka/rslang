// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-buffer-element-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_desc_util::ArtifactDesc,
    compiler_options::{
        CompilerOptionName, CompilerOptionSet, EMIT_CPU_VIA_LLVM, MATRIX_LAYOUT_COLUMN_MAJOR,
        MATRIX_LAYOUT_ROW_MAJOR,
    },
    ir::{
        InsertLocation, InstId, IntInfo, IrBuilder, IrError, IrModule, TypeLayoutRuleName as Rule,
        UseId, UseSlot, int_type_op_from_info,
    },
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutTarget, TypeLayoutRules, align, cpu_or_cuda, get_op_from_type_layout_rule_name,
        get_type_layout_rule_name_from_op, is_metal_target, layout_in_builder,
        natural_layout_in_builder,
    },
    ir_legalize_matrix_types::is_matrix_type_legalized_to_vector_array,
    ir_missing_return::is_khronos_target,
    ir_util::{
        emit_loop_blocks, get_root_addr, get_type_name_hint, is_address_inst, is_composite_type,
        is_cpu_target_via_llvm, is_scalar_or_vector_type, is_use_base_addr_operand,
        remove_linkage_decorations_with_builder, set_insert_after_ordinary_inst, struct_fields,
    },
    legalize_types::is_resource_type,
    type_system_shared::{AccessQualifier, AddressSpace as Space},
    type_text_util::compile_target as t,
};
use indexmap::{IndexMap, IndexSet};
use std::collections::HashMap;

type R<T> = Result<T, IrError>;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BufferElementTypeLoweringPolicyKind {
    #[default]
    Default,
    KhronosTarget,
    MetalParameterBlock,
    MetalPointerLowering,
    WGSL,
    LLVM,
    Metal,
}
use BufferElementTypeLoweringPolicyKind as Policy;
#[derive(Clone, Copy, Debug, Default)]
pub struct BufferElementTypeLoweringOptions {
    pub lowering_policy_kind: Policy,
}

#[derive(Clone, Copy)]
pub struct BufferTarget<'a> {
    pub layout: LayoutTarget,
    pub options: &'a CompilerOptionSet,
}
impl BufferTarget<'_> {
    fn direct(self) -> bool {
        matches!(self.layout.target, t::SPIRV | t::SPIRV_ASM)
            && self.options.should_emit_spirv_directly()
    }
    pub(crate) fn emit_llvm(self) -> bool {
        self.options
            .get_int_option(CompilerOptionName::EmitCPUMethod)
            == EMIT_CPU_VIA_LLVM
    }
    fn cpu(self) -> bool {
        ArtifactDesc::for_compile_target(self.layout.target).is_cpu_like_target()
    }
    fn matrix_layout(self) -> i64 {
        let format = self.layout.target;
        let layout = self.options.matrix_layout_mode();
        i64::from(
            if cpu_or_cuda(format) || is_metal_target(format) || layout == 0 {
                MATRIX_LAYOUT_ROW_MAJOR
            } else {
                layout
            },
        )
    }
}

fn arg(m: &IrModule, id: InstId, index: usize) -> R<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> R<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}
fn pointer(op: IrOp) -> bool {
    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
}
fn structured(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstHLSLStructuredBufferTypeBase,
        IrOp::LastHLSLStructuredBufferTypeBase,
    )
}
fn uniform(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstUniformParameterGroupType,
        IrOp::LastUniformParameterGroupType,
    )
}
fn array(op: IrOp) -> bool {
    matches!(op, IrOp::ArrayType | IrOp::UnsizedArrayType)
}
fn matches_type(m: &IrModule, id: InstId, f: impl Fn(IrOp) -> bool) -> R<bool> {
    Ok(m.match_through_attributed_type(Some(id), f)?.is_some())
}
fn element(b: &mut IrBuilder<'_>, ty: InstId) -> R<InstId> {
    b.try_get_pointed_to_or_buffer_element_type(Some(ty))?
        .ok_or(IrError::InvalidPayload)
}
fn value_type(b: &mut IrBuilder<'_>, addr: InstId) -> R<InstId> {
    let ty = data(b.module(), addr)?;
    element(b, ty)
}

pub fn get_type_layout_rule_name_for_buffer(
    m: &IrModule,
    target: BufferTarget<'_>,
    buffer: InstId,
) -> R<Rule> {
    let format = target.layout.target;
    let node = m.require(buffer)?;
    let op = node.op();
    if op == IrOp::ParameterBlockType && is_metal_target(format) {
        return Ok(Rule::MetalParameterBlock);
    }
    let llvm = is_cpu_target_via_llvm(format, target.emit_llvm());
    if format != t::WGSL && !llvm && (!is_khronos_target(format) || !target.direct()) {
        return Ok(Rule::Natural);
    }
    let group = matches_type(m, buffer, uniform)?;
    let layout = if let Some(ty) = m.match_through_attributed_type(Some(buffer), |op| {
        uniform(op) || structured(op) || op == IrOp::GLSLShaderStorageBufferType
    })? {
        ty.operands()
            .nth(1)
            .flatten()
            .map(|id| m.require(id).map(|i| i.op()))
            .transpose()?
            .unwrap_or(IrOp::DefaultBufferLayoutType)
    } else {
        IrOp::DefaultBufferLayoutType
    };
    let rule = |op, default| get_type_layout_rule_name_from_op(op, default).unwrap_or(default);
    if format != t::WGSL {
        if !matches!(
            layout,
            IrOp::DefaultBufferLayoutType | IrOp::DefaultPushConstantBufferLayoutType
        ) {
            return Ok(rule(layout, Rule::Natural));
        }
        if target.options.should_use_c_layout() {
            return Ok(Rule::C);
        }
        if target.options.should_use_scalar_layout() {
            return Ok(Rule::Natural);
        }
    }
    if target.options.should_use_dx_layout() {
        return Ok(if group {
            Rule::D3DConstantBuffer
        } else {
            Rule::Natural
        });
    }
    if structured(op) || op == IrOp::GLSLShaderStorageBufferType {
        return Ok(rule(layout, Rule::Std430));
    }
    if matches!(op, IrOp::ParameterBlockType | IrOp::ConstantBufferType) {
        if layout == IrOp::DefaultPushConstantBufferLayoutType {
            return Ok(Rule::Std430);
        }
        return Ok(rule(
            layout,
            if target.cpu() { Rule::C } else { Rule::Std140 },
        ));
    }
    if let Some(ptr) = m.match_through_attributed_type(Some(buffer), pointer)? {
        let (space, layout) = m.pointer_type_address_and_layout(ptr)?;
        let default = if llvm {
            Rule::LLVM
        } else if target.direct() && space == Space::StorageBuffer as u64 {
            Rule::Std430
        } else {
            Rule::Natural
        };
        return Ok(if let Some(layout) = layout {
            rule(m.require(layout)?.op(), default)
        } else {
            default
        });
    }
    Ok(Rule::Natural)
}

pub fn get_type_layout_rule_for_buffer(
    m: &IrModule,
    target: BufferTarget<'_>,
    buffer: InstId,
) -> R<TypeLayoutRules> {
    TypeLayoutRules::get(get_type_layout_rule_name_for_buffer(m, target, buffer)?)
        .ok_or(IrError::InvalidPayload)
}
pub fn get_type_layout_type_for_buffer(
    b: &mut IrBuilder<'_>,
    target: BufferTarget<'_>,
    buffer: InstId,
) -> R<InstId> {
    let rule = get_type_layout_rule_name_for_buffer(b.module(), target, buffer)?;
    b.get_type(get_op_from_type_layout_rule_name(rule), &[])
}
pub fn copy_buffer_layout_to_pointer(
    b: &mut IrBuilder<'_>,
    target: BufferTarget<'_>,
    buffer: InstId,
    ptr: InstId,
) -> R<InstId> {
    let layout = get_type_layout_type_for_buffer(b, target, buffer)?;
    let (access, space, _) = b.module().pointer_type_qualifiers(ptr)?;
    let ty = b.module().require(ptr)?.checked_operand(0)?;
    b.get_pointer_type_raw(IrOp::PtrType, ty, access, space, Some(layout))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Config {
    space: Space,
    rule: Rule,
    physical: bool,
}
impl std::hash::Hash for Config {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.space, self.rule as i32, self.physical).hash(h)
    }
}
impl Config {
    fn for_buffer(m: &IrModule, target: BufferTarget<'_>, buffer: InstId) -> R<Self> {
        let space = if let Some(ptr) = m.match_through_attributed_type(Some(buffer), pointer)? {
            let (space, _) = m.pointer_type_address_and_layout(ptr)?;
            if space == Space::Input as u64 || space == Space::Output as u64 {
                Space::Input
            } else if space == Space::UserPointer as u64 {
                Space::UserPointer
            } else {
                Space::Generic
            }
        } else {
            match m.require(buffer)?.op() {
                IrOp::ParameterBlockType | IrOp::ConstantBufferType => Space::Uniform,
                op if structured(op) || op == IrOp::GLSLShaderStorageBufferType => {
                    Space::StorageBuffer
                }
                _ => Space::Generic,
            }
        };
        Ok(Self {
            space,
            rule: get_type_layout_rule_name_for_buffer(m, target, buffer)?,
            physical: space != Space::Input,
        })
    }
    fn logical(self) -> Self {
        Self {
            physical: false,
            ..self
        }
    }
    fn rules(self) -> TypeLayoutRules {
        TypeLayoutRules::get(self.rule).unwrap()
    }
    fn name(self) -> &'static str {
        match self.rule {
            Rule::Std140 => "std140",
            Rule::Std430 => "std430",
            Rule::Natural => "natural",
            Rule::C => "c",
            _ => "default",
        }
    }
    fn emit(self, b: &mut IrBuilder<'_>) -> R<InstId> {
        b.emit_make_storage_type_lowering_config(self.space, self.rule, self.physical)
    }
    fn read(m: &IrModule, id: InstId) -> R<Self> {
        let value = |i| m.int_value(arg(m, id, i)?);
        let space = value(0)? as u64;
        let space = [
            Space::Generic,
            Space::Input,
            Space::UserPointer,
            Space::Uniform,
            Space::StorageBuffer,
        ]
        .into_iter()
        .find(|&s| s as u64 == space)
        .ok_or(IrError::InvalidPayload)?;
        let rule = value(1)?;
        let rule = [
            Rule::Natural,
            Rule::Std430,
            Rule::Std140,
            Rule::D3DConstantBuffer,
            Rule::MetalParameterBlock,
            Rule::C,
            Rule::CUDA,
            Rule::LLVM,
        ]
        .into_iter()
        .find(|&r| r as i64 == rule)
        .ok_or(IrError::InvalidPayload)?;
        Ok(Self {
            space,
            rule,
            physical: value(2)? != 0,
        })
    }
    fn mark(self, b: &mut IrBuilder<'_>, ty: InstId) -> R<()> {
        if self.physical {
            b.add_decoration(ty, IrOp::PhysicalTypeDecoration, &[])?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum Conversion {
    #[default]
    Identity,
    Func(InstId),
    Op(IrOp),
}
impl Conversion {
    fn needed(self) -> bool {
        !matches!(self, Self::Identity)
    }
    fn unpack(self, b: &mut IrBuilder<'_>, ty: InstId, addr: InstId) -> R<InstId> {
        match self {
            Self::Identity => b.emit_load(addr),
            Self::Func(f) => b.emit_call(Some(ty), f, &[Some(addr)]),
            Self::Op(op) => {
                let v = b.emit_load(addr)?;
                b.emit_inst(op, Some(ty), &[Some(v)])
            }
        }
    }
    fn pack(self, b: &mut IrBuilder<'_>, dest: InstId, value: InstId) -> R<()> {
        match self {
            Self::Func(f) => {
                let void = b.get_type(IrOp::VoidType, &[])?;
                b.emit_call(Some(void), f, &[dest, value].map(Some))?;
            }
            _ => {
                let value = if let Self::Op(op) = self {
                    let ty = value_type(b, dest)?;
                    b.emit_inst(op, Some(ty), &[Some(value)])?
                } else {
                    value
                };
                b.emit_store(dest, value)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct Info {
    original: InstId,
    lowered: InstId,
    inner: Option<(InstId, InstId)>,
    pack: Conversion,
    unpack: Conversion,
}
impl Info {
    fn identity(ty: InstId) -> Self {
        Self {
            original: ty,
            lowered: ty,
            inner: None,
            pack: Conversion::Identity,
            unpack: Conversion::Identity,
        }
    }
    fn converted(original: InstId, lowered: InstId, pack: IrOp, unpack: IrOp) -> Self {
        Self {
            lowered,
            pack: Conversion::Op(pack),
            unpack: Conversion::Op(unpack),
            ..Self::identity(original)
        }
    }
    fn wrapper(original: InstId, lowered: InstId, array: InstId, key: InstId) -> Self {
        Self {
            lowered,
            inner: Some((array, key)),
            ..Self::identity(original)
        }
    }
    fn array(self) -> R<(InstId, InstId)> {
        self.inner.ok_or(IrError::InvalidPayload)
    }
}

struct Context<'a> {
    target: BufferTarget<'a>,
    policy: Policy,
    originals: HashMap<(Config, InstId), Info>,
    storage: HashMap<(Config, InstId), Info>,
    conversions: HashMap<(InstId, InstId), Conversion>,
    specializations: HashMap<(InstId, InstId), InstId>,
    by_original: IndexMap<InstId, Vec<InstId>>,
}

fn lowered_ptr_like(b: &mut IrBuilder<'_>, old: InstId, new: InstId) -> R<InstId> {
    b.with_fresh_context(|b| {
        b.set_insert_after(new)?;
        let m = b.module();
        if let Some(ptr) = m.match_id_through_attributed_type(Some(old), pointer)? {
            let (access, space, layout) = m.pointer_type_qualifiers(ptr)?;
            let op = m.require(ptr)?.op();
            return b.get_pointer_type_raw(op, new, access, space, layout);
        }
        let node = m.require(old)?;
        let op = node.op();
        let mut args: Vec<_> = node.operands().collect();
        *args.first_mut().ok_or(IrError::InvalidOperand)? = Some(new);
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        b.emit_inst(op, Some(kind), &args)
    })
}

fn create_helper(
    b: &mut IrBuilder<'_>,
    after: InstId,
    name: &[u8],
    result: InstId,
    params: &[InstId],
) -> R<InstId> {
    b.set_insert_after(after)?;
    let func = b.create_func()?;
    let sig = b.get_func_type(result, params, None)?;
    b.set_full_type(func, sig)?;
    b.add_name_hint_decoration(func, name)?;
    b.add_decoration(func, IrOp::ForceInlineDecoration, &[])?;
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block()?;
    Ok(func)
}
fn unpack_helper(b: &mut IrBuilder<'_>, info: Info) -> R<(InstId, InstId)> {
    let ptr = b.get_ref_param_type(info.lowered, AccessQualifier::ReadWrite, Space::Generic)?;
    let func = create_helper(b, info.lowered, b"unpackStorage", info.original, &[ptr])?;
    Ok((func, b.emit_param(Some(ptr))?))
}
fn pack_helper(
    b: &mut IrBuilder<'_>,
    info: Info,
    after: InstId,
    formal: InstId,
) -> R<(InstId, InstId, InstId)> {
    let ptr = b.get_ref_param_type(info.lowered, AccessQualifier::ReadWrite, Space::Generic)?;
    let void = b.get_type(IrOp::VoidType, &[])?;
    let func = create_helper(b, after, b"packStorage", void, &[ptr, formal])?;
    Ok((
        func,
        b.emit_param(Some(ptr))?,
        b.emit_param(Some(info.original))?,
    ))
}
fn array_loop(b: &mut IrBuilder<'_>, count: i64) -> R<(InstId, InstId)> {
    let init = b.get_default_int_value(0)?;
    let limit = b.get_default_int_value(count)?;
    let (index, body, done) = emit_loop_blocks(b, init, limit)?;
    let before = b
        .module()
        .first_ordinary_inst(body)?
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::Before(before));
    Ok((index, done))
}
fn array_helpers(b: &mut IrBuilder<'_>, mut info: Info, inner: Info, count: i64) -> R<Info> {
    const UNROLL: i64 = 32;
    let (_, key) = info.array()?;
    let (unpack, packed) = unpack_helper(b, info)?;
    let array = b.emit_field_address(packed, key)?;
    let result = if count <= UNROLL {
        let mut args = Vec::new();
        for i in 0..count {
            let addr = b.emit_element_address_at_index(array, i)?;
            args.push(Some(inner.unpack.unpack(b, inner.original, addr)?));
        }
        b.emit_make_array(Some(info.original), &args)?
    } else {
        let out = b.emit_var(info.original, None)?;
        let (index, done) = array_loop(b, count)?;
        let addr = b.emit_element_address(array, index)?;
        let val = inner.unpack.unpack(b, inner.original, addr)?;
        let dst = b.emit_element_address(out, index)?;
        b.emit_store(dst, val)?;
        b.set_insert_location(InsertLocation::AtEnd(done));
        b.emit_load(out)?
    };
    b.emit_return_value(Some(result))?;
    // The array pack signature names the wrapper, while its second block
    // parameter has the logical array type in the pinned IR.
    let (pack, out, param) = pack_helper(b, info, info.lowered, info.lowered)?;
    let array = b.emit_field_address(out, key)?;
    if count <= UNROLL {
        for i in 0..count {
            let value = b.emit_element_extract_at_index(param, i)?;
            let addr = b.emit_element_address_at_index(array, i)?;
            inner.pack.pack(b, addr, value)?;
        }
    } else {
        let (index, done) = array_loop(b, count)?;
        let value = b.emit_element_extract(param, index)?;
        let addr = b.emit_element_address(array, index)?;
        inner.pack.pack(b, addr, value)?;
        b.set_insert_location(InsertLocation::AtEnd(done));
    }
    b.emit_return()?;
    info.pack = Conversion::Func(pack);
    info.unpack = Conversion::Func(unpack);
    Ok(info)
}

fn struct_helpers(b: &mut IrBuilder<'_>, mut info: Info, fields: &[(InstId, Info)]) -> R<Info> {
    let (unpack, param) = unpack_helper(b, info)?;
    let mut args = Vec::new();
    for &(key, field) in fields {
        let addr = b.emit_field_address(param, key)?;
        args.push(Some(field.unpack.unpack(b, field.original, addr)?));
    }
    let value = b.emit_make_struct(Some(info.original), &args)?;
    b.emit_return_value(Some(value))?;
    let (pack, out, param) = pack_helper(b, info, unpack, info.original)?;
    for &(key, field) in fields {
        let value = b.emit_field_extract_as(field.original, param, key)?;
        let addr = b.emit_field_address(out, key)?;
        field.pack.pack(b, addr, value)?;
    }
    b.emit_return()?;
    info.pack = Conversion::Func(pack);
    info.unpack = Conversion::Func(unpack);
    Ok(info)
}

fn named_field(b: &mut IrBuilder<'_>) -> R<InstId> {
    let key = b.create_struct_key()?;
    b.add_name_hint_decoration(key, b"data")?;
    Ok(key)
}
fn aligned_count(b: &mut IrBuilder<'_>, target: LayoutTarget, ty: InstId, n: i64) -> R<i64> {
    let size = natural_layout_in_builder(b, target, ty)
        .unwrap_or_default()
        .size;
    Ok(if size == 0 {
        4
    } else {
        align(size.wrapping_mul(n), 16) / size
    })
}
fn cast_if_needed(b: &mut IrBuilder<'_>, ty: InstId, value: InstId) -> R<InstId> {
    if b.module().data_type(value)? == Some(ty) {
        return Ok(value);
    }
    b.emit_cast(ty, value, true)?.ok_or(IrError::InvalidPayload)
}
fn bool_storage(b: &mut IrBuilder<'_>, target: LayoutTarget, config: Config) -> R<InstId> {
    let flag = b.get_type(IrOp::BoolType, &[])?;
    let op = if let Ok(layout) = layout_in_builder(b, target, config.rules(), flag) {
        int_type_op_from_info(IntInfo {
            width: (layout.size * 8) as u32,
            is_signed: true,
        })?
    } else {
        IrOp::IntType
    };
    b.get_type(op, &[])
}
impl Context<'_> {
    fn always_lower(&self, config: Config) -> bool {
        self.policy == Policy::KhronosTarget && self.target.direct() && config.space != Space::Input
    }
    fn pad(&self, config: Config) -> bool {
        self.policy == Policy::WGSL && config.rule == Rule::Std140
    }
    fn packed(&self, config: Config) -> bool {
        self.policy == Policy::Metal
            && config.rule == Rule::Natural
            && matches!(config.space, Space::StorageBuffer | Space::UserPointer)
    }
    fn needs(&self, m: &IrModule, ty: InstId) -> R<bool> {
        let Some(ty) = m.unwrap_attributed_type(Some(ty))? else {
            return Ok(false);
        };
        let node = m.require(ty)?;
        if self.policy == Policy::MetalPointerLowering {
            return match node.op() {
                IrOp::PtrType => Ok(true),
                op if array(op) => self.needs(m, node.required_operand(0)?),
                IrOp::StructType => {
                    for field in struct_fields(m, ty)? {
                        if let Some(field) = field?.1
                            && self.needs(m, field)?
                        {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                _ => Ok(false),
            };
        }
        if self.policy == Policy::Metal && node.op() == IrOp::VectorType {
            return Ok(m
                .int_literal_value(node.checked_operand(1)?)?
                .is_some_and(|n| n > 1));
        }
        Ok(matches!(
            node.op(),
            IrOp::StructType | IrOp::MatrixType | IrOp::ArrayType | IrOp::BoolType
        ))
    }
    fn info(&mut self, b: &mut IrBuilder<'_>, ty: InstId, config: Config) -> R<Info> {
        let key = (config, ty);
        if self.storage.contains_key(&key) {
            return Ok(Info::identity(ty));
        }
        if let Some(&info) = self.originals.get(&key) {
            return Ok(info);
        }
        let info = b.with_fresh_context(|b| {
            b.set_insert_after(ty)?;
            if let Some(id) = b
                .module()
                .match_id_through_attributed_type(Some(ty), array)?
            {
                self.lower_array(b, ty, id, config)
            } else if let Some(id) = b
                .module()
                .match_id_through_attributed_type(Some(ty), |op| op == IrOp::StructType)?
            {
                self.lower_struct(b, ty, id, config)
            } else {
                self.leaf(b, ty, config)
            }
        })?;
        let _ = layout_in_builder(b, self.target.layout, config.rules(), info.lowered);
        self.originals.insert(key, info);
        self.storage.insert((config, info.lowered), info);
        self.conversions
            .insert((info.original, info.lowered), info.unpack);
        self.conversions
            .insert((info.lowered, info.original), info.pack);
        Ok(info)
    }
    fn array_stride(
        &self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        config: Config,
        packed: bool,
    ) -> R<Option<InstId>> {
        let rules = config.rules();
        let layout = layout_in_builder(b, self.target.layout, rules, ty).unwrap_or_default();
        let layout = if packed {
            layout
        } else {
            rules.align_composite_element(layout)
        };
        if !config.physical {
            return Ok(None);
        }
        let ty = b.get_type(
            if packed {
                IrOp::IntType
            } else {
                IrOp::UIntType
            },
            &[],
        )?;
        Ok(Some(b.get_int_value(ty, layout.stride())?))
    }
    fn pad_array_element(&mut self, b: &mut IrBuilder<'_>, mut inner: Info) -> R<Info> {
        let m = b.module();
        let (scalar, count, splat) = if let Some(vec) =
            m.match_through_attributed_type(Some(inner.lowered), |op| op == IrOp::VectorType)?
        {
            (
                vec.required_operand(0)?,
                m.int_value(vec.required_operand(1)?)?,
                false,
            )
        } else if matches_type(m, inner.lowered, |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
        })? {
            (inner.lowered, 1, true)
        } else {
            return Ok(inner);
        };
        let width = aligned_count(b, self.target.layout, scalar, count)?;
        let packed = b.get_vector_type(scalar, width)?;
        if packed != inner.original {
            inner.unpack = Conversion::Op(IrOp::VectorReshape);
            inner.pack = Conversion::Op(if splat {
                IrOp::MakeVectorFromScalar
            } else {
                IrOp::VectorReshape
            });
        }
        inner.lowered = packed;
        if inner.unpack.needed() {
            self.conversions
                .insert((packed, inner.original), inner.pack);
        }
        if inner.pack.needed() {
            self.conversions
                .insert((inner.original, packed), inner.unpack);
        }
        Ok(inner)
    }
    fn lower_array(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        id: InstId,
        config: Config,
    ) -> R<Info> {
        let element = arg(b.module(), id, 0)?;
        let mut inner = self.info(b, element, config)?;
        if self.pad(config) {
            inner = self.pad_array_element(b, inner)?;
        }
        if !self.always_lower(config) && !inner.unpack.needed() {
            return Ok(Info::identity(ty));
        }
        if b.module().require(id)?.op() == IrOp::UnsizedArrayType {
            let stride = self.array_stride(b, inner.lowered, config, false)?;
            let lowered =
                b.get_array_type_base(IrOp::UnsizedArrayType, inner.lowered, None, stride)?;
            config.mark(b, lowered)?;
            return Ok(Info {
                lowered,
                ..Info::identity(ty)
            });
        }
        let count = arg(b.module(), id, 1)?;
        let n = b.module().array_size_value(count)?;
        let lowered = b.create_struct_type()?;
        config.mark(b, lowered)?;
        let mut name = format!("_Array_{}_", config.name()).into_bytes();
        get_type_name_hint(b.module(), Some(element), &mut name)?;
        if !config.physical {
            name.extend_from_slice(b"_logical");
        }
        name.extend_from_slice(n.to_string().as_bytes());
        b.add_name_hint_decoration(lowered, &name)?;
        let key = named_field(b)?;
        let stride = self.array_stride(b, inner.lowered, config, false)?;
        let arr = b.get_array_type(inner.lowered, Some(count), stride)?;
        b.create_struct_field(Some(lowered), key, arr)?;
        let mut info = array_helpers(b, Info::wrapper(id, lowered, arr, key), inner, n)?;
        info.original = ty;
        Ok(info)
    }
    fn lower_struct(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        id: InstId,
        config: Config,
    ) -> R<Info> {
        let originals = struct_fields(b.module(), id)?.collect::<R<Vec<_>>>()?;
        let mut fields = Vec::new();
        let mut trivial = true;
        for (field, field_ty) in originals {
            let info = self.info(b, field_ty.ok_or(IrError::InvalidPayload)?, config)?;
            if info.unpack.needed() || config.rule != Rule::Natural {
                trivial = false;
            }
            if config.space == Space::UserPointer
                && matches_type(b.module(), info.lowered, |op| op == IrOp::UnsizedArrayType)?
            {
                continue;
            }
            fields.push((arg(b.module(), field, 0)?, info));
        }
        if !self.always_lower(config) && trivial {
            return Ok(Info::identity(ty));
        }
        let lowered = b.create_struct_type()?;
        config.mark(b, lowered)?;
        let mut name = Vec::new();
        get_type_name_hint(b.module(), Some(ty), &mut name)?;
        name.push(b'_');
        name.extend_from_slice(config.name().as_bytes());
        if !config.physical {
            name.extend_from_slice(b"_logical");
        }
        b.add_name_hint_decoration(lowered, &name)?;
        let mut values = Vec::new();
        for (key, info) in fields {
            b.create_struct_field(Some(lowered), key, info.lowered)?;
            if !matches_type(b.module(), info.lowered, |op| op == IrOp::VoidType)? {
                values.push((key, info));
            }
        }
        struct_helpers(
            b,
            Info {
                lowered,
                ..Info::identity(ty)
            },
            &values,
        )
    }
}

#[derive(Clone, Copy)]
struct Matrix {
    scalar: InstId,
    rows: i64,
    cols: i64,
    column: bool,
}
impl Matrix {
    fn read(m: &IrModule, ty: InstId) -> R<Self> {
        Ok(Self {
            scalar: arg(m, ty, 0)?,
            rows: m.int_value(arg(m, ty, 1)?)?,
            cols: m.int_value(arg(m, ty, 2)?)?,
            column: m.int_value(arg(m, ty, 3)?)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR),
        })
    }
    fn major(self) -> i64 {
        if self.column { self.cols } else { self.rows }
    }
    fn minor(self) -> i64 {
        if self.column { self.rows } else { self.cols }
    }
    fn index(self, i: i64, j: i64) -> usize {
        if self.column {
            (j * self.cols + i) as usize
        } else {
            (i * self.cols + j) as usize
        }
    }
}
fn matrix_helpers(
    b: &mut IrBuilder<'_>,
    mut info: Info,
    shape: Matrix,
    vector: InstId,
    packed: bool,
) -> R<Info> {
    let (array, key) = info.array()?;
    let (unpack, param) = unpack_helper(b, info)?;
    let value = b.emit_load(param)?;
    let data = b.emit_field_extract(value, key)?;
    let mut args = vec![None; (shape.rows * shape.cols) as usize];
    for i in 0..shape.major() {
        let v = b.emit_element_extract_at_index(data, i)?;
        for j in 0..shape.minor() {
            let x = b.emit_element_extract_at_index(v, j)?;
            args[shape.index(i, j)] = Some(cast_if_needed(b, shape.scalar, x)?);
        }
    }
    let matrix = b.emit_make_matrix(Some(info.original), &args)?;
    b.emit_return_value(Some(matrix))?;
    let name: &[u8] = if packed {
        b"__packMatrix"
    } else {
        b"packMatrix"
    };
    let ptr = b.get_ref_param_type(info.lowered, AccessQualifier::ReadWrite, Space::Generic)?;
    let void = b.get_type(IrOp::VoidType, &[])?;
    let pack = create_helper(b, info.lowered, name, void, &[ptr, info.original])?;
    let out = b.emit_param(Some(ptr))?;
    let param = b.emit_param(Some(info.original))?;
    let mut elements = Vec::new();
    for r in 0..shape.rows {
        let row = b.emit_element_extract_at_index(param, r)?;
        for c in 0..shape.cols {
            elements.push(b.emit_element_extract_at_index(row, c)?);
        }
    }
    let storage = arg(b.module(), vector, 0)?;
    let width = b.module().int_value(arg(b.module(), vector, 1)?)?;
    let mut vectors = Vec::new();
    for i in 0..shape.major() {
        let mut values = Vec::new();
        for j in 0..shape.minor() {
            let x = elements[shape.index(i, j)];
            values.push(Some(if packed {
                x
            } else {
                cast_if_needed(b, storage, x)?
            }));
        }
        for _ in shape.minor()..width {
            values.push(b.emit_default_construct(storage, true)?);
        }
        vectors.push(Some(b.emit_make_vector(Some(vector), &values)?));
    }
    let array = b.emit_make_array(Some(array), &vectors)?;
    let result = b.emit_make_struct(Some(info.lowered), &[Some(array)])?;
    b.emit_store(out, result)?;
    b.emit_return()?;
    info.pack = Conversion::Func(pack);
    info.unpack = Conversion::Func(unpack);
    Ok(info)
}

fn metal_vector(b: &mut IrBuilder<'_>, ty: InstId, id: InstId, config: Config) -> R<Info> {
    let element = arg(b.module(), id, 0)?;
    let count = arg(b.module(), id, 1)?;
    let packed = b.get_type(IrOp::MetalPackedVectorType, &[element, count].map(Some))?;
    config.mark(b, packed)?;
    let ptr = b.get_ref_param_type(packed, AccessQualifier::ReadWrite, Space::Generic)?;
    let unpack = create_helper(b, packed, b"__unpackVector", id, &[ptr])?;
    let param = b.emit_param(Some(ptr))?;
    let v = b.emit_load(param)?;
    let result = b.emit_make_vector(Some(id), &[Some(v)])?;
    b.emit_return_value(Some(result))?;
    let void = b.get_type(IrOp::VoidType, &[])?;
    let pack = create_helper(b, packed, b"__packVector", void, &[ptr, id])?;
    let out = b.emit_param(Some(ptr))?;
    let v = b.emit_param(Some(id))?;
    let result = b.emit_make_vector(Some(packed), &[Some(v)])?;
    b.emit_store(out, result)?;
    b.emit_return()?;
    Ok(Info {
        original: ty,
        lowered: packed,
        pack: Conversion::Func(pack),
        unpack: Conversion::Func(unpack),
        inner: None,
    })
}

impl Context<'_> {
    fn lower_matrix(
        &self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        id: InstId,
        config: Config,
    ) -> R<Info> {
        let m = b.module();
        let shape = Matrix::read(m, id)?;
        let packed = self.packed(config) && shape.minor() > 1;
        let direct = self.policy == Policy::KhronosTarget && self.target.direct();
        if !packed
            && self.policy != Policy::LLVM
            && !is_matrix_type_legalized_to_vector_array(
                m,
                self.target.layout.target,
                self.target.emit_llvm(),
                id,
            )?
        {
            let preserve = if direct {
                matches!(config.space, Space::Uniform | Space::StorageBuffer)
            } else {
                m.int_value(arg(m, id, 3)?)? == self.target.matrix_layout()
                    && config.rule == Rule::Natural
            };
            if preserve {
                return Ok(Info::identity(ty));
            }
        }
        let lowered = b.create_struct_type()?;
        config.mark(b, lowered)?;
        let mut name = b"_MatrixStorage_".to_vec();
        get_type_name_hint(b.module(), Some(shape.scalar), &mut name)?;
        name.extend_from_slice(format!("{}x{}", shape.rows, shape.cols).as_bytes());
        if shape.column {
            name.extend_from_slice(b"_ColMajor");
        }
        if !config.physical {
            name.extend_from_slice(b"_logical");
        }
        name.extend_from_slice(config.name().as_bytes());
        b.add_name_hint_decoration(lowered, &name)?;
        let key = named_field(b)?;
        let (vector, count) = if packed {
            let width = b.get_default_int_value(shape.minor())?;
            let vector = b.get_type(
                IrOp::MetalPackedVectorType,
                &[shape.scalar, width].map(Some),
            )?;
            (vector, b.get_default_int_value(shape.major())?)
        } else {
            let width = if self.pad(config) {
                let width = aligned_count(b, self.target.layout, shape.scalar, shape.minor())?;
                b.get_default_int_value(width)?
            } else {
                arg(b.module(), id, if shape.column { 1 } else { 2 })?
            };
            let element =
                if direct && matches_type(b.module(), shape.scalar, |op| op == IrOp::BoolType)? {
                    bool_storage(b, self.target.layout, config)?
                } else {
                    shape.scalar
                };
            let vector = b.get_type(IrOp::VectorType, &[element, width].map(Some))?;
            (
                vector,
                arg(b.module(), id, if shape.column { 2 } else { 1 })?,
            )
        };
        let stride = self.array_stride(b, vector, config, packed)?;
        let array = b.get_array_type(vector, Some(count), stride)?;
        b.create_struct_field(Some(lowered), key, array)?;
        let mut info = matrix_helpers(
            b,
            Info::wrapper(id, lowered, array, key),
            shape,
            vector,
            packed,
        )?;
        info.original = ty;
        Ok(info)
    }
    fn leaf(&self, b: &mut IrBuilder<'_>, ty: InstId, config: Config) -> R<Info> {
        let m = b.module();
        let id = m
            .unwrap_attributed_type(Some(ty))?
            .ok_or(IrError::InvalidPayload)?;
        let node = m.require(id)?;
        let op = node.op();
        match self.policy {
            Policy::MetalPointerLowering => {
                if op == IrOp::PtrType
                    && (config.space == Space::StorageBuffer
                        || m.match_through_attributed_type(node.checked_operand(0)?, |op| {
                            op == IrOp::PtrType
                        })?
                        .is_some())
                {
                    let storage = b.get_type(IrOp::UIntPtrType, &[])?;
                    return Ok(Info::converted(
                        ty,
                        storage,
                        IrOp::CastPtrToInt,
                        IrOp::CastIntToPtr,
                    ));
                }
                return Ok(Info::identity(ty));
            }
            Policy::MetalParameterBlock => {
                if config.rule == Rule::MetalParameterBlock && is_resource_type(m, Some(ty))? {
                    let storage = b.get_type(IrOp::DescriptorHandleType, &[Some(ty)])?;
                    return Ok(Info::converted(
                        ty,
                        storage,
                        IrOp::CastResourceToDescriptorHandle,
                        IrOp::CastDescriptorHandleToResource,
                    ));
                }
                return Ok(Info::identity(ty));
            }
            Policy::KhronosTarget if self.target.direct() => {
                let vector = op == IrOp::VectorType;
                let scalar = if vector {
                    node.required_operand(0)?
                } else {
                    ty
                };
                if matches_type(m, scalar, |op| op == IrOp::BoolType)? {
                    let count = if vector {
                        node.checked_operand(1)?
                    } else {
                        None
                    };
                    let mut storage = bool_storage(b, self.target.layout, config)?;
                    if vector {
                        storage = b.get_type(IrOp::VectorType, &[Some(storage), count])?;
                    }
                    return Ok(Info::converted(
                        ty,
                        storage,
                        IrOp::BuiltinCast,
                        IrOp::BuiltinCast,
                    ));
                }
            }
            Policy::Metal
                if self.packed(config) && op == IrOp::VectorType && self.needs(m, id)? =>
            {
                return metal_vector(b, ty, id, config);
            }
            _ => (),
        }
        if op == IrOp::MatrixType {
            return self.lower_matrix(b, ty, id, config);
        }
        Ok(Info::identity(ty))
    }
}

fn remove(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let mut deferred = Vec::new();
    b.detach_dead_subtree(id, &mut deferred)?;
    b.retire_deferred(deferred)
}
fn replace(b: &mut IrBuilder<'_>, id: InstId, new: InstId) -> R<()> {
    b.replace_uses(id, new)?;
    remove(b, id)
}
fn full(m: &IrModule, id: InstId) -> R<InstId> {
    m.require(id)?.full_type().ok_or(IrError::InvalidPayload)
}
fn cast_op(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::CastStorageToLogical | IrOp::CastStorageToLogicalDeref
    )
}
fn load_op(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::Load
            | IrOp::StructuredBufferLoad
            | IrOp::RWStructuredBufferLoad
            | IrOp::StructuredBufferLoadStatus
            | IrOp::RWStructuredBufferLoadStatus
            | IrOp::StructuredBufferConsume
    )
}
fn cast_vector(b: &mut IrBuilder<'_>, element: InstId, value: InstId) -> R<InstId> {
    let m = b.module();
    let ty = data(m, value)?;
    if arg(m, ty, 0)? == element {
        return Ok(value);
    }
    let n = m.int_value(arg(m, ty, 1)?)?;
    let mut elements = Vec::new();
    for i in 0..n {
        let scalar = b.emit_element_extract_at_index(value, i)?;
        elements.push(Some(cast_if_needed(b, element, scalar)?));
    }
    let vector = b.get_vector_type(element, n)?;
    b.emit_make_vector(Some(vector), &elements)
}

fn matrix_scalar_uses(
    b: &mut IrBuilder<'_>,
    gep: InstId,
    addr: InstId,
    logical: InstId,
    storage: InstId,
) -> R<()> {
    if logical == storage {
        return replace(b, gep, addr);
    }
    b.traverse_uses(gep, |b, edge| {
        let user = edge.user;
        b.set_insert_location(InsertLocation::Before(user));
        match b.module().require(user)?.op() {
            IrOp::Load => {
                let value = b.emit_load(addr)?;
                let converted = cast_if_needed(b, logical, value)?;
                replace(b, user, converted)
            }
            IrOp::Store if is_use_base_addr_operand(edge, user) => {
                let value = arg(b.module(), user, 1)?;
                let converted = cast_if_needed(b, storage, value)?;
                b.emit_store(addr, converted)?;
                remove(b, user)
            }
            _ => Err(IrError::InvalidInstruction),
        }
    })?;
    remove(b, gep)
}

impl Context<'_> {
    fn matrix_addresses(&self, b: &mut IrBuilder<'_>, major: InstId, config: Config) -> R<()> {
        let cast = arg(b.module(), major, 0)?;
        let base = arg(b.module(), cast, 0)?;
        let ty = full(b.module(), base)?;
        let matrix = b
            .try_get_pointed_to_type(Some(ty))?
            .ok_or(IrError::InvalidPayload)?;
        let info = *self
            .storage
            .get(&(config, matrix))
            .ok_or(IrError::InvalidPayload)?;
        if info.lowered == info.original {
            return Ok(());
        }
        let m = b.module();
        let shape = Matrix::read(m, info.original)?;
        let (array, key) = info.array()?;
        let vector = arg(m, array, 0)?;
        let packed = m.require(vector)?.op() == IrOp::MetalPackedVectorType;
        let storage = if m.require(vector)?.op() == IrOp::VectorType {
            arg(m, vector, 0)?
        } else {
            shape.scalar
        };
        let index = arg(m, major, 1)?;
        let ptr = data(m, major)?;
        b.traverse_uses(major, |b, edge| {
            let user = edge.user;
            let op = b.module().require(user)?.op();
            if op == IrOp::Store && !is_use_base_addr_operand(edge, user) {
                return Ok(());
            }
            b.set_insert_location(InsertLocation::Before(user));
            let ty = lowered_ptr_like(b, ptr, array)?;
            let addr = b.emit_field_address_as(ty, base, key)?;
            match op {
                IrOp::Load => {
                    let result = if shape.column {
                        let mut values = Vec::new();
                        for c in 0..shape.cols {
                            let p = b.emit_element_address_at_index(addr, c)?;
                            let column = b.emit_load(p)?;
                            let x = b.emit_element_extract(column, index)?;
                            values.push(Some(cast_if_needed(b, shape.scalar, x)?));
                        }
                        let ty = b.get_vector_type(shape.scalar, shape.cols)?;
                        b.emit_make_vector(Some(ty), &values)?
                    } else {
                        let p = b.emit_element_address(addr, index)?;
                        let v = b.emit_load(p)?;
                        if packed {
                            let ty = data(b.module(), user)?;
                            b.emit_make_vector(Some(ty), &[Some(v)])?
                        } else {
                            cast_vector(b, shape.scalar, v)?
                        }
                    };
                    replace(b, user, result)
                }
                IrOp::Store => {
                    let value = arg(b.module(), user, 1)?;
                    if shape.column {
                        for c in 0..shape.cols {
                            let column = b.emit_element_address_at_index(addr, c)?;
                            let dest = b.emit_element_address(column, index)?;
                            let x = b.emit_element_extract_at_index(value, c)?;
                            let converted = cast_if_needed(b, storage, x)?;
                            b.emit_store(dest, converted)?;
                        }
                    } else {
                        let row = b.emit_element_address(addr, index)?;
                        let value = if packed {
                            b.emit_make_vector(Some(vector), &[Some(value)])?
                        } else {
                            cast_vector(b, storage, value)?
                        };
                        b.emit_store(row, value)?;
                    }
                    remove(b, user)
                }
                IrOp::GetElementPtr => {
                    let inner = arg(b.module(), user, 1)?;
                    let (r, c) = if shape.column {
                        (inner, index)
                    } else {
                        (index, inner)
                    };
                    let row = b.emit_element_address(addr, r)?;
                    let cell = b.emit_element_address(row, c)?;
                    matrix_scalar_uses(b, user, cell, shape.scalar, storage)
                }
                _ => Err(IrError::InvalidInstruction),
            }
        })?;
        if !b.module().inst_has_uses(major)? {
            remove(b, major)?;
        }
        Ok(())
    }
    fn buffer_address(
        &self,
        b: &mut IrBuilder<'_>,
        inst: InstId,
        base: InstId,
    ) -> R<Option<InstId>> {
        let m = b.module();
        let op = m.require(inst)?.op();
        if matches!(op, IrOp::Load | IrOp::Store) {
            return Ok(Some(base));
        }
        if !matches!(
            op,
            IrOp::StructuredBufferLoad
                | IrOp::StructuredBufferLoadStatus
                | IrOp::RWStructuredBufferLoad
                | IrOp::RWStructuredBufferLoadStatus
                | IrOp::RWStructuredBufferStore
        ) {
            return Ok(None);
        }
        let index = m.require(inst)?.checked_operand(1)?;
        let ty = data(m, base)?;
        let element = element(b, ty)?;
        let config = Config::for_buffer(b.module(), self.target, ty)?;
        let layout = get_type_layout_type_for_buffer(b, self.target, ty)?;
        let ptr = b.get_pointer_type(
            IrOp::PtrType,
            element,
            AccessQualifier::ReadWrite,
            config.space,
            Some(layout),
        )?;
        Ok(Some(b.emit_rw_structured_buffer_get_element_ptr_as(
            ptr, base, index,
        )?))
    }
}

fn enqueue(m: &IrModule, work: &mut Vec<InstId>, id: InstId) -> R<()> {
    if cast_op(m.require(id)?.op()) {
        work.push(id);
    }
    Ok(())
}
fn cast_address(b: &mut IrBuilder<'_>, cast: InstId) -> R<InstId> {
    let m = b.module();
    let ty = data(m, cast)?;
    let base = arg(m, cast, 0)?;
    let config = arg(m, cast, 1)?;
    let ptr = b.get_type(IrOp::PtrType, &[Some(ty)])?;
    b.emit_cast_storage_to_logical(ptr, base, config)
}
fn cloned(b: &mut IrBuilder<'_>, env: &mut IrCloneEnv<'_>, id: InstId) -> R<InstId> {
    clone_inst(env, b, id)?.ok_or(IrError::InvalidInstruction)
}
impl Context<'_> {
    fn trailing_array(
        &mut self,
        b: &mut IrBuilder<'_>,
        user: InstId,
        layout: InstId,
        config: Config,
        work: &mut Vec<InstId>,
    ) -> R<bool> {
        let m = b.module();
        let ty = data(m, user)?;
        let Some(ptr) = m.match_id_through_attributed_type(Some(ty), pointer)? else {
            return Ok(false);
        };
        if m.pointer_type_qualifiers(ptr)?.1 != Space::UserPointer as u64 {
            return Ok(false);
        }
        let Some(array) = m
            .match_through_attributed_type(m.require(ptr)?.checked_operand(0)?, |op| {
                op == IrOp::UnsizedArrayType
            })?
        else {
            return Ok(false);
        };
        let inner = array.required_operand(0)?;
        let base = arg(m, user, 0)?;
        let lowered = self.info(b, inner, config)?.lowered;
        let layout_of = |b: &mut IrBuilder<'_>, ty| {
            layout_in_builder(b, self.target.layout, config.rules(), ty).unwrap_or_default()
        };
        let elem = layout_of(b, lowered);
        let base_type = value_type(b, base)?;
        let offset = align(layout_of(b, base_type).size, elem.alignment);
        let mut addr = base;
        if offset != 0 {
            let wide = b.get_type(IrOp::UInt64Type, &[])?;
            let raw = b.emit_bit_cast(wide, base)?;
            let offset = b.get_int_value(wide, offset)?;
            addr = b.emit_add(wide, raw, offset)?;
        }
        let ptr = lowered_ptr_like(b, ptr, lowered)?;
        let addr = b.emit_bit_cast(ptr, addr)?;
        b.traverse_uses(user, |b, edge| {
            let gep = edge.user;
            match b.module().require(gep)?.op() {
                IrOp::GetElementPtr => {
                    b.set_insert_location(InsertLocation::Before(gep));
                    let index = b.module().require(gep)?.checked_operand(1)?;
                    let ty = full(b.module(), gep)?;
                    let new = b.emit_get_offset_ptr(addr, index)?;
                    let cast = b.emit_cast_storage_to_logical(ty, new, layout)?;
                    replace(b, gep, cast)?;
                    enqueue(b.module(), work, cast)
                }
                IrOp::GetOffsetPtr => Ok(()),
                _ => Err(IrError::InvalidInstruction),
            }
        })?;
        remove(b, user)?;
        Ok(true)
    }
    fn defer_address(
        &mut self,
        b: &mut IrBuilder<'_>,
        cast: InstId,
        user: InstId,
        config: Config,
        work: &mut Vec<InstId>,
    ) -> R<()> {
        let m = b.module();
        let op = m.require(user)?.op();
        let mut base = arg(m, cast, 0)?;
        let layout = arg(m, cast, 1)?;
        let logical = data(m, user)?;
        let base_ty = data(m, cast)?;
        b.set_insert_location(InsertLocation::Before(user));
        if op == IrOp::FieldAddress && self.trailing_array(b, user, layout, config, work)? {
            return Ok(());
        }
        if op == IrOp::GetElementPtr {
            let original = element(b, base_ty)?;
            if matches_type(b.module(), original, |op| op == IrOp::MatrixType)? {
                return self.matrix_addresses(b, user, config);
            }
            if matches_type(b.module(), original, |op| op == IrOp::ArrayType)?
                && let Some((array, key)) = self.info(b, original, config)?.inner
            {
                let ptr = lowered_ptr_like(b, logical, array)?;
                base = b.emit_field_address_as(ptr, base, key)?;
            }
        }
        let mut args: Vec<_> = b.module().require(user)?.operands().collect();
        let addr = if matches!(op, IrOp::GetElementPtr | IrOp::FieldAddress) {
            b.emit_element_address_chain_impl(base, &args[1..], None)?
        } else {
            args[0] = Some(base);
            let original = element(b, logical)?;
            let storage = self.info(b, original, config)?.lowered;
            let ptr = lowered_ptr_like(b, logical, storage)?;
            b.emit_inst(op, Some(ptr), &args)?
        };
        let new = b.emit_cast_storage_to_logical(logical, addr, layout)?;
        replace(b, user, new)?;
        enqueue(b.module(), work, new)
    }
    fn defer_load(
        &mut self,
        b: &mut IrBuilder<'_>,
        cast: InstId,
        user: InstId,
        mut config: Config,
        work: &mut Vec<InstId>,
    ) -> R<()> {
        let m = b.module();
        let ty = data(m, user)?;
        if matches_type(m, ty, |op| {
            op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                || pointer(op)
                || structured(op)
        })? || !is_composite_type(m, ty)?
        {
            return Ok(());
        }
        let base = arg(m, cast, 0)?;
        let result = full(m, user)?;
        let immutable = IrOp::TempCallArgImmutableVarDecoration;
        let reuse = m.require(user)?.op() == IrOp::Load
            && m.find_decoration(get_root_addr(m, base)?, immutable)?
                .is_some();
        b.set_insert_location(InsertLocation::Before(user));
        let temp = if reuse {
            base
        } else {
            let storage = value_type(b, base)?;
            if self.policy == Policy::KhronosTarget {
                config = config.logical();
                let logical = self.info(b, ty, config)?.lowered;
                let Some(source) = self.buffer_address(b, user, base)? else {
                    return Ok(());
                };
                let tmp = b.emit_var(logical, None)?;
                if logical != storage {
                    b.emit_copy_logical(tmp, source, Some(user))?;
                } else {
                    let value = b.emit_load(source)?;
                    b.emit_store(tmp, value)?;
                }
                tmp
            } else {
                let tmp = b.emit_var(storage, None)?;
                b.add_decoration(tmp, immutable, &[])?;
                let mut env = IrCloneEnv::default();
                env.set_replacement(cast, Some(base));
                let load = cloned(b, &mut env, user)?;
                b.set_full_type(load, storage)?;
                b.emit_store(tmp, load)?;
                tmp
            }
        };
        let layout = config.emit(b)?;
        let new = b.emit_cast_storage_to_logical_deref(result, temp, layout)?;
        replace(b, user, new)?;
        enqueue(b.module(), work, new)
    }
    fn defer(&mut self, b: &mut IrBuilder<'_>, mut work: Vec<InstId>) -> R<()> {
        while !work.is_empty() {
            let mut calls = IndexSet::new();
            let mut cursor = 0;
            while cursor < work.len() {
                let cast = work[cursor];
                cursor += 1;
                if b.module().inst(cast).is_none() {
                    continue;
                }
                let config = Config::read(b.module(), arg(b.module(), cast, 1)?)?;
                b.traverse_uses(cast, |b, edge| {
                    let user = edge.user;
                    let m = b.module();
                    let base = is_use_base_addr_operand(edge, user);
                    match m.require(user)?.op() {
                        IrOp::FieldAddress
                        | IrOp::GetElementPtr
                        | IrOp::GetOffsetPtr
                        | IrOp::RWStructuredBufferGetElementPtr
                            if base =>
                        {
                            self.defer_address(b, cast, user, config, &mut work)?
                        }
                        IrOp::Call => {
                            calls.insert(user);
                        }
                        op if base && load_op(op) => {
                            self.defer_load(b, cast, user, config, &mut work)?
                        }
                        op @ (IrOp::FieldExtract | IrOp::GetElement) if base => {
                            let key = arg(m, user, 1)?;
                            b.set_insert_location(InsertLocation::Before(user));
                            let addr = cast_address(b, cast)?;
                            let gep = if op == IrOp::GetElement {
                                b.emit_element_address(addr, key)?
                            } else {
                                b.emit_field_address(addr, key)?
                            };
                            let load = b.emit_load(gep)?;
                            replace(b, user, load)?;
                            enqueue(b.module(), &mut work, addr)?;
                        }
                        IrOp::Store
                            if m.require(cast)?.op() == IrOp::CastStorageToLogicalDeref
                                && arg(m, user, 1)? == cast =>
                        {
                            let dest = arg(m, user, 0)?;
                            if m.find_decoration(dest, IrOp::TempCallArgImmutableVarDecoration)?
                                .is_some()
                            {
                                b.set_insert_location(InsertLocation::Before(user));
                                let addr = cast_address(b, cast)?;
                                replace(b, dest, addr)?;
                                enqueue(b.module(), &mut work, addr)?;
                            }
                        }
                        _ => (),
                    }
                    Ok(())
                })?;
            }
            let mut next = Vec::new();
            for call in calls {
                b.with_fresh_context(|b| self.specialize_call(b, call, &mut next))?;
            }
            for cast in work {
                if b.module().inst(cast).is_some() && !b.module().inst_has_uses(cast)? {
                    remove(b, cast)?;
                }
            }
            work = next;
        }
        Ok(())
    }
}

fn operands(m: &IrModule, inst: InstId) -> R<Vec<InstId>> {
    m.require(inst)?
        .operands()
        .skip(1)
        .map(|v| v.ok_or(IrError::InvalidOperand))
        .collect()
}
impl Context<'_> {
    fn specialize_call(
        &mut self,
        b: &mut IrBuilder<'_>,
        call: InstId,
        next: &mut Vec<InstId>,
    ) -> R<()> {
        let m = b.module();
        let callee = arg(m, call, 0)?;
        let formals = m.function_params(callee)?.collect::<Vec<_>>();
        let args = operands(m, call)?;
        if formals.len() != args.len() {
            return Err(IrError::InvalidOperand);
        }
        let result = data(m, call)?;
        let ty = full(m, call)?;
        let mut types = Vec::new();
        let mut actuals = Vec::new();
        for (&arg_id, formal) in args.iter().zip(formals) {
            let op = b.module().require(arg_id)?.op();
            if cast_op(op) {
                let value = arg(b.module(), arg_id, 0)?;
                let stored = value_type(b, value)?;
                let param = if op == IrOp::CastStorageToLogicalDeref {
                    b.get_borrow_in_param_type(stored, Space::Generic, false)?
                } else {
                    lowered_ptr_like(b, formal.ok_or(IrError::InvalidOperand)?, stored)?
                };
                types.push(param);
                actuals.push(Some(value));
            } else {
                types.push(data(b.module(), arg_id)?);
                actuals.push(Some(arg_id));
            }
        }
        let sig = b.get_func_type(result, &types, None)?;
        let key = (callee, sig);
        let specialized = if let Some(&id) = self.specializations.get(&key) {
            id
        } else {
            let func = b.with_fresh_context(|b| self.specialize(b, callee, sig, &args, next))?;
            self.specializations.insert(key, func);
            func
        };
        b.set_insert_location(InsertLocation::Before(call));
        let replacement = b.emit_call(Some(ty), specialized, &actuals)?;
        replace(b, call, replacement)
    }
    fn specialize(
        &mut self,
        b: &mut IrBuilder<'_>,
        callee: InstId,
        sig: InstId,
        args: &[InstId],
        next: &mut Vec<InstId>,
    ) -> R<InstId> {
        b.set_insert_location(InsertLocation::Before(callee));
        let mut env = IrCloneEnv::default();
        let func = cloned(b, &mut env, callee)?;
        if b.module().inst_has_uses(func)? {
            env.set_replacement(func, Some(callee));
            b.traverse_uses(func, |b, edge| {
                let user = edge.user;
                if b.module().require(user)?.op() == IrOp::Call && arg(b.module(), user, 0)? == func
                {
                    b.set_insert_location(InsertLocation::Before(user));
                    let copy = cloned(b, &mut env, user)?;
                    replace(b, user, copy)?;
                }
                Ok(())
            })?;
        }
        let m = b.module();
        let blocks: Vec<_> = m
            .children(func)?
            .filter(|&id| m.inst(id).unwrap().op() == IrOp::Block)
            .collect();
        let params = if let Some(&block) = blocks.first() {
            m.block_params(block)?.collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let formals = m.function_type_params(sig)?.collect::<Vec<_>>();
        for (i, param) in params.into_iter().enumerate() {
            let arg_id = *args.get(i).ok_or(IrError::InvalidOperand)?;
            let op = b.module().require(arg_id)?.op();
            if !cast_op(op) {
                continue;
            }
            let original = full(b.module(), param)?;
            let layout = arg(b.module(), arg_id, 1)?;
            let stored = formals[i].ok_or(IrError::InvalidOperand)?;
            b.set_full_type(param, stored)?;
            set_insert_after_ordinary_inst(b, param)?;
            let uses = b.module().uses(param)?.collect::<Vec<_>>();
            let new = if op == IrOp::CastStorageToLogical {
                b.emit_cast_storage_to_logical(original, param, layout)?
            } else {
                b.emit_cast_storage_to_logical_deref(original, param, layout)?
            };
            for edge in uses {
                b.replace_operand(edge, Some(new))?;
            }
        }
        b.set_full_type(func, sig)?;
        self.by_original.entry(callee).or_default().push(func);
        for block in blocks {
            for id in b.module().children(block)? {
                enqueue(b.module(), next, id)?;
            }
        }
        Ok(func)
    }
}

fn copy_logical(b: &mut IrBuilder<'_>, dest: InstId, source: InstId) -> R<()> {
    let dst = b.try_get_pointed_to_type(b.module().data_type(dest)?)?;
    let src = b.try_get_pointed_to_type(b.module().data_type(source)?)?;
    if b.module().is_type_equal(dst, src)? {
        let value = b.emit_load(source)?;
        b.emit_store(dest, value)?;
    } else {
        b.emit_copy_logical(dest, source, None)?;
    }
    Ok(())
}
fn copy_alignment(b: &mut IrBuilder<'_>, inst: InstId, addr: InstId) -> R<()> {
    if let Some(attr) = b.module().find_attr(inst, IrOp::AlignedAttr)? {
        let alignment = b.module().require(attr)?.checked_operand(0)?;
        b.add_decoration(addr, IrOp::AlignedAddressDecoration, &[alignment])?;
    }
    Ok(())
}
impl Context<'_> {
    fn materialize_store(
        &self,
        b: &mut IrBuilder<'_>,
        store: InstId,
        base: InstId,
        info: Info,
    ) -> R<()> {
        let op = b.module().require(store)?.op();
        let value = arg(
            b.module(),
            store,
            if op == IrOp::RWStructuredBufferStore {
                2
            } else {
                1
            },
        )?;
        let deref = b.module().require(value)?.op() == IrOp::CastStorageToLogicalDeref;
        if op == IrOp::StructuredBufferAppend {
            let addr = if deref {
                let addr = arg(b.module(), value, 0)?;
                let ty = value_type(b, addr)?;
                debug_assert!(b.module().is_type_equal(Some(ty), Some(info.lowered))?);
                addr
            } else {
                let tmp = b.emit_var(info.lowered, None)?;
                info.pack.pack(b, tmp, value)?;
                tmp
            };
            let packed = b.emit_load(addr)?;
            // Append survives the rewrite, so update its buffer as well as its element.
            b.set_use_exact(
                UseId {
                    user: store,
                    slot: UseSlot::Operand(0),
                },
                Some(base),
            )?;
            return b.set_use_exact(
                UseId {
                    user: store,
                    slot: UseSlot::Operand(1),
                },
                Some(packed),
            );
        }
        let addr = self
            .buffer_address(b, store, base)?
            .ok_or(IrError::InvalidOperand)?;
        copy_alignment(b, store, addr)?;
        if deref {
            let src = arg(b.module(), value, 0)?;
            copy_logical(b, addr, src)?;
        } else {
            info.pack.pack(b, addr, value)?;
        }
        remove(b, store)
    }
    fn cast_info(&mut self, b: &mut IrBuilder<'_>, cast: InstId, base: InstId) -> R<Info> {
        let m = b.module();
        let original = arg(m, full(m, cast)?, 0)?;
        let config = Config::read(m, arg(m, cast, 1)?)?;
        if m.require(base)?.op() == IrOp::GetElementPtr {
            let addr = arg(m, base, 0)?;
            let ty = value_type(b, addr)?;
            let m = b.module();
            if let Some(array) = m.match_through_attributed_type(Some(ty), array)? {
                let lowered = array.required_operand(0)?;
                if original != lowered && is_scalar_or_vector_type(m, original)? {
                    return Ok(Info {
                        original,
                        lowered,
                        inner: None,
                        unpack: self
                            .conversions
                            .get(&(original, lowered))
                            .copied()
                            .unwrap_or_default(),
                        pack: self
                            .conversions
                            .get(&(lowered, original))
                            .copied()
                            .unwrap_or_default(),
                    });
                }
            }
        }
        self.info(b, original, config)
    }
    fn materialize_cast(&mut self, b: &mut IrBuilder<'_>, cast: InstId) -> R<()> {
        if !b.module().inst_has_uses(cast)? {
            return remove(b, cast);
        }
        if b.module().require(cast)?.op() == IrOp::CastStorageToLogicalDeref {
            b.set_insert_location(InsertLocation::Before(cast));
            let ptr = cast_address(b, cast)?;
            let value = b.emit_load(ptr)?;
            replace(b, cast, value)?;
            if b.module().require(ptr)?.op() == IrOp::CastStorageToLogical {
                b.with_fresh_context(|b| self.materialize_cast(b, ptr))?;
            }
            return Ok(());
        }
        let base = arg(b.module(), cast, 0)?;
        let info = self.cast_info(b, cast, base)?;
        if info.original == info.lowered {
            return replace(b, cast, base);
        }
        b.traverse_uses(cast, |b, edge| {
            let user = edge.user;
            let node = b.module().require(user)?;
            if node.is_decoration() {
                return Ok(());
            }
            let op = node.op();
            let load = load_op(op) && node.checked_operand(0)? == Some(cast);
            b.set_insert_location(InsertLocation::Before(user));
            if load {
                let addr = if let Some(addr) = self.buffer_address(b, user, base)? {
                    addr
                } else {
                    let load = cloned(b, &mut IrCloneEnv::default(), user)?;
                    b.set_full_type(load, info.lowered)?;
                    let tmp = b.emit_var(info.lowered, None)?;
                    b.emit_store(tmp, load)?;
                    tmp
                };
                copy_alignment(b, user, addr)?;
                let value = info.unpack.unpack(b, info.original, addr)?;
                return replace(b, user, value);
            }
            if matches!(
                op,
                IrOp::Store | IrOp::RWStructuredBufferStore | IrOp::StructuredBufferAppend
            ) && is_use_base_addr_operand(edge, user)
            {
                return self.materialize_store(b, user, base, info);
            }
            b.replace_operand(edge, Some(base))?;
            Ok(())
        })?;
        if !b.module().inst_has_uses(cast)? {
            remove(b, cast)?;
        }
        Ok(())
    }
    fn materialize(&mut self, b: &mut IrBuilder<'_>) -> R<()> {
        for op in [IrOp::CastStorageToLogical, IrOp::CastStorageToLogicalDeref] {
            let m = b.module();
            let mut casts = Vec::new();
            m.visit_children_preorder::<IrError>(m.root(), |id| {
                if m.require(id)?.op() == op {
                    casts.push(id);
                }
                Ok(())
            })?;
            for cast in casts {
                if b.module().inst(cast).is_some() {
                    b.with_fresh_context(|b| self.materialize_cast(b, cast))?;
                }
            }
        }
        Ok(())
    }
}

impl Context<'_> {
    fn fix_pointers(&self, b: &mut IrBuilder<'_>) -> R<()> {
        b.process_all_insts(|b, id| {
            let m = b.module();
            if matches!(
                m.require(id)?.op(),
                IrOp::RWStructuredBufferGetElementPtr | IrOp::FieldAddress | IrOp::GetElementPtr
            ) && let Some(ptr) = m.match_id_through_attributed_type(m.data_type(id)?, pointer)?
            {
                let ty = data(m, arg(m, id, 0)?)?;
                let new = copy_buffer_layout_to_pointer(b, self.target, ty, ptr)?;
                b.set_data_type(id, new)?;
            }
            Ok(())
        })
    }
    fn buffers(&self, b: &mut IrBuilder<'_>) -> R<Vec<(InstId, InstId)>> {
        let mut buffers = Vec::new();
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for id in globals {
            let m = b.module();
            let Some(inner) = m.unwrap_attributed_type(Some(id))? else {
                continue;
            };
            let node = m.require(inner)?;
            let op = node.op();
            let ty = if pointer(op) {
                let (_, space, _) = m.pointer_type_qualifiers(inner)?;
                if ![Space::UserPointer, Space::Input, Space::Output]
                    .iter()
                    .any(|&s| s as u64 == space)
                {
                    continue;
                }
                node.checked_operand(0)?
            } else if structured(op) {
                let ty = node.checked_operand(0)?;
                if let Some(ty) = ty {
                    let config = Config::for_buffer(m, self.target, inner)?;
                    let _ = layout_in_builder(b, self.target.layout, config.rules(), ty);
                }
                ty
            } else if (uniform(op) || op == IrOp::GLSLShaderStorageBufferType)
                && op != IrOp::TextureBufferType
            {
                node.checked_operand(0)?
            } else {
                None
            };
            if let Some(ty) = ty
                && self.needs(b.module(), ty)?
            {
                buffers.push((id, ty));
            }
        }
        Ok(buffers)
    }
    fn run(mut self, b: &mut IrBuilder<'_>) -> R<()> {
        self.fix_pointers(b)?;
        let buffers = self.buffers(b)?;
        let mut replacements = Vec::new();
        let mut casts = Vec::new();
        for (buffer, ty) in buffers {
            let m = b.module();
            if self.policy != Policy::MetalPointerLowering
                && m.find_decoration(ty, IrOp::PhysicalTypeDecoration)?
                    .is_some()
            {
                continue;
            }
            let config = Config::for_buffer(m, self.target, buffer)?;
            let info = self.info(b, ty, config)?;
            if info.lowered == info.original {
                continue;
            }
            b.set_insert_location(InsertLocation::Before(buffer));
            let node = b.module().require(buffer)?;
            let mut args: Vec<_> = node.operands().collect();
            args[0] = Some(info.lowered);
            let replacement = b.get_type(node.op(), &args)?;
            b.traverse_uses(buffer, |b, edge| {
                let addr = edge.user;
                if edge.slot != UseSlot::FullType || is_address_inst(b.module(), addr)? {
                    return Ok(());
                }
                set_insert_after_ordinary_inst(b, addr)?;
                b.replace_operand(edge, Some(replacement))?;
                let logical = lowered_ptr_like(b, buffer, ty)?;
                let layout = config.emit(b)?;
                let cast = b.emit_cast_storage_to_logical(logical, addr, layout)?;
                b.traverse_uses(addr, |b, edge| {
                    if edge.user != cast {
                        b.replace_operand(edge, Some(cast))?;
                    }
                    Ok(())
                })?;
                enqueue(b.module(), &mut casts, cast)
            })?;
            replacements.push((buffer, replacement));
        }
        b.with_fresh_context(|b| self.defer(b, casts))?;
        self.materialize(b)?;
        for (old, new) in replacements {
            replace(b, old, new)?;
        }
        for (original, funcs) in self.by_original {
            if b.module().inst_has_uses(original)? || funcs.len() > 1 {
                for func in funcs {
                    remove_linkage_decorations_with_builder(b, func)?;
                }
            } else {
                remove(b, original)?;
            }
        }
        Ok(())
    }
}

/// Transform logical buffer elements to their target storage representations.
/// Run after type legalization and before lowering array returns.
pub fn lower_buffer_element_type_to_storage_type(
    m: &mut IrModule,
    target: BufferTarget<'_>,
    options: BufferElementTypeLoweringOptions,
) -> R<()> {
    let cx = Context {
        target,
        policy: options.lowering_policy_kind,
        originals: HashMap::new(),
        storage: HashMap::new(),
        conversions: HashMap::new(),
        specializations: HashMap::new(),
        by_original: IndexMap::new(),
    };
    IrBuilder::new(m).transact(|b| cx.run(b))
}
