// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-combined-texture-sampler.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder, TypeLayoutShape,
        VarLayoutBuilder,
    },
    ir_insts_info::IrOp,
    ir_util::{
        get_type_name_hint, sampler_from_combined_with_builder, texture_from_combined_with_builder,
    },
    type_system_shared::{
        RESOURCE_ACCESS_READ_ONLY, TEXTURE_ACCESS_PARAMETER_INDEX,
        TEXTURE_IS_COMBINED_PARAMETER_INDEX,
    },
    type_text_util::compile_target,
};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
struct Pair {
    texture: InstId,
    sampler: InstId,
    record: InstId,
    texture_type: InstId,
    sampler_type: InstId,
    layout: InstId,
}

struct Context {
    wgsl: bool,
    types: IndexMap<InstId, Pair>,
    records: HashMap<InstId, InstId>,
}

fn texture(m: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstTextureTypeBase, IrOp::LastTextureTypeBase)
    })
}

pub fn is_combined_texture_sampler_type(
    m: &IrModule,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let Some(id) = texture(m, ty)? else {
        return Ok(None);
    };
    let flag = m
        .require(id)?
        .required_operand(TEXTURE_IS_COMBINED_PARAMETER_INDEX as usize)?;
    Ok((m.int_value(flag)? != 0).then_some(id))
}

fn field_type_layout(b: &mut IrBuilder<'_>, kind: Kind) -> Result<InstId, IrError> {
    let mut ty = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    ty.add_resource_usage(kind, LayoutSize::from_raw(1))?;
    ty.build(b)
}

fn field_layout(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    kind: Kind,
    offset: usize,
) -> Result<InstId, IrError> {
    let mut var = VarLayoutBuilder::new(ty);
    var.find_or_add_resource_info(kind)?.offset = LayoutOffset::from_raw(offset);
    var.build(b)
}

fn name(b: &mut IrBuilder<'_>, id: InstId, text: &[u8]) -> Result<(), IrError> {
    let value = b.get_string_value(text)?;
    b.add_decoration(id, IrOp::NameHintDecoration, &[Some(value)])?;
    Ok(())
}

impl Context {
    fn lower(&mut self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<Pair, IrError> {
        if let Some(&pair) = self.types.get(&ty) {
            return Ok(pair);
        }
        b.set_insert_location(InsertLocation::Before(ty));
        let record = b.create_struct_type()?;
        let mut hint = Vec::new();
        get_type_name_hint(b.module(), Some(ty), &mut hint)?;
        name(b, record, &hint)?;
        let sampler = b.create_struct_key()?;
        name(b, sampler, b"sampler")?;
        let texture = b.create_struct_key()?;
        name(b, texture, b"texture")?;
        let access = b
            .module()
            .require(ty)?
            .required_operand(TEXTURE_ACCESS_PARAMETER_INDEX as usize)?;
        let mutable = b.module().int_value(access)? != i64::from(RESOURCE_ACCESS_READ_ONLY);
        let texture_type = texture_from_combined_with_builder(b, ty)?;
        b.create_struct_field(Some(record), texture, texture_type)?;
        let sampler_type = sampler_from_combined_with_builder(b, ty)?;
        b.create_struct_field(Some(record), sampler, sampler_type)?;
        let (tex_kind, sampler_kind) = if self.wgsl {
            (Kind::DescriptorTableSlot, Kind::DescriptorTableSlot)
        } else if mutable {
            (Kind::UnorderedAccess, Kind::SamplerState)
        } else {
            (Kind::ShaderResource, Kind::SamplerState)
        };
        let tex_layout = field_type_layout(b, tex_kind)?;
        let sampler_layout = field_type_layout(b, sampler_kind)?;
        let tex_layout = field_layout(b, tex_layout, tex_kind, 0)?;
        let sampler_layout = field_layout(b, sampler_layout, sampler_kind, usize::from(self.wgsl))?;
        let layout = TypeLayoutBuilder::new(TypeLayoutShape::Struct(vec![
            (texture, tex_layout),
            (sampler, sampler_layout),
        ]))
        .build(b)?;
        b.add_layout_decoration(record, Some(layout))?;
        let pair = Pair {
            texture,
            sampler,
            record,
            texture_type,
            sampler_type,
            layout,
        };
        self.types.insert(ty, pair);
        self.records.insert(record, ty);
        Ok(pair)
    }

    fn info(&mut self, b: &mut IrBuilder<'_>, ty: Option<InstId>) -> Result<Option<Pair>, IrError> {
        if let Some(tex) = texture(b.module(), ty)? {
            return self.lower(b, tex).map(Some);
        }
        Ok(ty
            .and_then(|id| self.records.get(&id))
            .map(|key| self.types[key]))
    }

    fn global(&mut self, b: &mut IrBuilder<'_>, param: InstId) -> Result<(), IrError> {
        let m = b.module();
        let ty = m.require(param)?.full_type();
        let Some(tex) = is_combined_texture_sampler_type(m, m.unwrap_array(ty)?)? else {
            return Ok(());
        };
        let Some(decor) =
            m.find_decoration_matching(param, |op| op.main_op() == IrOp::LayoutDecoration)?
        else {
            return Ok(());
        };
        let Some(old) = m
            .match_id_through_attributed_type(m.require(decor)?.checked_operand(0)?, |op| {
                op.main_op() == IrOp::VarLayout
            })?
        else {
            return Ok(());
        };
        let pair = self.lower(b, tex)?;
        b.set_insert_location(InsertLocation::Before(param));
        let mut var = VarLayoutBuilder::new(array_layout(b, pair.layout, ty)?);
        let m = b.module();
        var.clone_everything_but_offsets_from(m, old)?;
        let mut texture_binding = None;
        for attr in m.var_layout_offset_attrs(old)? {
            let kind = m.layout_attr_kind(attr)?;
            let (offset, space) = m.var_offset_attr_values(attr)?;
            let info = var.find_or_add_resource_info(kind)?;
            info.offset = LayoutOffset::from_raw(offset);
            info.space = space;
            if matches!(kind, Kind::UnorderedAccess | Kind::ShaderResource) {
                texture_binding = Some((info.offset, space));
            }
        }
        // Explicit descriptor bindings take precedence over the texture register.
        if let Some((offset, space)) = texture_binding
            && !var.uses_resource_kind(Kind::DescriptorTableSlot)?
        {
            let info = var.find_or_add_resource_info(Kind::DescriptorTableSlot)?;
            info.offset = offset;
            info.space = space;
        }
        let layout = var.build(b)?;
        b.add_layout_decoration(param, Some(layout))?;
        // A shared decoration may retain the arena identity of the removed
        // layout. Its arguments must still be cleared and its numbering removed.
        let mut deferred = Vec::new();
        b.detach_dead_subtree(old, &mut deferred)?;
        b.retire_siblings(&[decor])?;
        b.retire_deferred(deferred)
    }

    fn rewrite(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        let full = inst.full_type();
        let ty = match op {
            IrOp::CombinedTextureSamplerGetTexture | IrOp::CombinedTextureSamplerGetSampler => {
                m.data_type(inst.required_operand(0)?)?
            }
            IrOp::CastDescriptorHandleToResource => {
                let handle = inst.required_operand(0)?;
                if m.match_through_attributed_type(m.data_type(handle)?, |op| {
                    op.main_op() == IrOp::DescriptorHandleType
                })?
                .is_none()
                {
                    return Ok(());
                }
                m.data_type(id)?
            }
            IrOp::MakeCombinedTextureSamplerFromHandle => m.data_type(id)?,
            _ => return Ok(()),
        };
        let arg = inst.required_operand(0)?;
        let Some(pair) = self.info(b, ty)? else {
            return Ok(());
        };
        b.set_insert_location(InsertLocation::Before(id));
        let value = match op {
            IrOp::CombinedTextureSamplerGetTexture => {
                b.emit_field_extract_as(full, arg, pair.texture)?
            }
            IrOp::CombinedTextureSamplerGetSampler => {
                b.emit_field_extract_as(full, arg, pair.sampler)?
            }
            IrOp::CastDescriptorHandleToResource => {
                let texture = b.emit_field_extract_as(pair.texture_type, arg, pair.texture)?;
                let sampler = b.emit_field_extract_as(pair.sampler_type, arg, pair.sampler)?;
                b.emit_make_struct(Some(pair.record), &[texture, sampler].map(Some))?
            }
            IrOp::MakeCombinedTextureSamplerFromHandle => {
                let index = b.emit_element_extract_at_index(arg, 0)?;
                let texture = b.emit_inst(
                    IrOp::LoadResourceDescriptorFromHeap,
                    Some(pair.texture_type),
                    &[Some(index)],
                )?;
                let index = b.emit_element_extract_at_index(arg, 1)?;
                let sampler = b.emit_inst(
                    IrOp::LoadSamplerDescriptorFromHeap,
                    Some(pair.sampler_type),
                    &[Some(index)],
                )?;
                b.emit_make_struct(Some(pair.record), &[texture, sampler].map(Some))?
            }
            _ => unreachable!(),
        };
        b.replace_uses(id, value)?;
        b.retire_siblings(&[id])
    }
}

fn array_layout(
    b: &mut IrBuilder<'_>,
    mut layout: InstId,
    mut ty: Option<InstId>,
) -> Result<InstId, IrError> {
    let mut seen = HashSet::new();
    let mut counts = Vec::new();
    let m = b.module();
    while let Some(array) = m.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
    })? {
        if !seen.insert(array) {
            return Err(IrError::CyclicDependency);
        }
        counts.push(
            m.array_element_count(array)?
                .map(|n| m.int_value(n))
                .transpose()?
                .unwrap_or(-1),
        );
        ty = m.require(array)?.checked_operand(0)?;
    }
    for count in counts.into_iter().rev() {
        let mut array = TypeLayoutBuilder::new(TypeLayoutShape::Array(layout));
        let m = b.module();
        for attr in m.type_layout_size_attrs(layout)? {
            let size = if count == -1 {
                LayoutSize::INFINITE
            } else {
                m.type_size_attr_size(attr)? * LayoutSize::from_raw(count as usize)
            };
            array.add_resource_usage(m.layout_attr_kind(attr)?, size)?;
        }
        for attr in m.type_layout_alignment_attrs(layout)? {
            array.add_alignment_attr(m, attr)?;
        }
        layout = array.build(b)?;
    }
    Ok(layout)
}

/// Split combined resources, preserving global bindings and lowering descriptor accesses.
pub fn lower_combined_texture_samplers(m: &mut IrModule, target: i32) -> Result<(), IrError> {
    let mut context = Context {
        wgsl: target == compile_target::WGSL,
        types: IndexMap::new(),
        records: HashMap::new(),
    };
    IrBuilder::new(m).transact(|b| {
        let mut has_combined = false;
        let root = b.module().root();
        let mut next = b.module().children(root)?.next();
        while let Some(id) = next {
            has_combined |= is_combined_texture_sampler_type(b.module(), Some(id))?.is_some();
            if let Some(param) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| {
                    op.main_op() == IrOp::GlobalParam
                })?
            {
                context.global(b, param)?;
            }
            next = b.module().require(id)?.next();
        }
        if !has_combined {
            return Ok(());
        }
        let mut next = b.module().children(root)?.next();
        while let Some(id) = next {
            let ret = b.module().get_generic_return_value(Some(id))?;
            if let Some(func) = b
                .module()
                .match_id_through_attributed_type(ret, |op| op.main_op() == IrOp::Func)?
            {
                let blocks = b.module().children(func)?.collect::<Vec<_>>();
                for block in blocks {
                    let mut child = b.module().children(block)?.next();
                    while let Some(inst) = child {
                        child = b.module().require(inst)?.next();
                        context.rewrite(b, inst)?;
                    }
                }
            }
            next = b.module().require(id)?.next();
        }
        for (ty, pair) in context.types {
            b.replace_uses(ty, pair.record)?;
            b.retire_siblings(&[ty])?;
        }
        Ok(())
    })
}
