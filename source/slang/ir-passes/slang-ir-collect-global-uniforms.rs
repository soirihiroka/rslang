// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-collect-global-uniforms.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, LayoutResourceKind as Kind, UseId,
        UseSlot,
    },
    ir_insts_info::IrOp,
    type_text_util::compile_target,
};
type R<T> = Result<T, IrError>;

fn global_for_key(m: &IrModule, key: InstId) -> R<Option<InstId>> {
    let inst = m.require(key)?;
    match inst.op() {
        IrOp::GlobalParam => Ok(Some(key)),
        IrOp::MakeExistential | IrOp::WrapExistential => m
            .match_id_through_attributed_type(inst.checked_operand(0)?, |op| {
                op == IrOp::GlobalParam
            }),
        _ => Ok(None),
    }
}
fn change_key(b: &mut IrBuilder<'_>, attr: InstId, key: InstId) -> R<()> {
    b.replace_operand(
        UseId {
            user: attr,
            slot: UseSlot::Operand(0),
        },
        Some(key),
    )?;
    Ok(())
}
fn collect_field(
    b: &mut IrBuilder<'_>,
    attr: InstId,
    record: InstId,
    wrapper: InstId,
    grouped: bool,
) -> R<()> {
    let m = b.module();
    let field = m.require(attr)?;
    let old = field.required_operand(0)?;
    let global = global_for_key(m, old)?;
    let layout = field.required_operand(1)?;
    b.set_insert_after(old)?;
    let key = b.create_struct_key()?;
    change_key(b, attr, key)?;
    // All fields acquire stable layout keys, including resources that
    // remain global because they do not occupy ordinary storage.
    let m = b.module();
    if m.type_layout_find_size_attr(m.var_layout_type(layout)?, Kind::Uniform)?
        .is_none()
    {
        return Ok(());
    }
    let global = global.ok_or(IrError::InvalidPayload)?;
    b.transfer_decorations(global, key)?;
    let ty = b.module().require(global)?.full_type();
    b.create_struct_field(Some(record), key, ty)?;
    b.traverse_uses(global, |b, edge| {
        let user = edge.user;
        if let Some(layout) = b
            .module()
            .match_id_through_attributed_type(Some(user), |op| op == IrOp::StructFieldLayoutAttr)?
        {
            return change_key(b, layout, key);
        }
        // A target that cannot specialize a thread count diagnoses it later.
        if b.module().require(user)?.op() == IrOp::NumThreadsDecoration {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(user));
        let value = if grouped {
            let ptr = b.get_type(IrOp::PtrType, &[ty])?;
            let address = b.emit_field_address_as(ptr, wrapper, key)?;
            b.emit_load_as(ty, address)?
        } else {
            b.emit_field_extract_as(ty, wrapper, key)?
        };
        b.replace_operand(edge, Some(value))?;
        Ok(())
    })?;
    let mut dead = Vec::new();
    b.detach_dead_subtree(global, &mut dead)?;
    b.retire_deferred(dead)
}

/// Collect ordinary global storage into a struct or constant buffer.
/// CUDA requires unsized arrays to follow all ordinary fields.
pub fn collect_global_uniform_parameters(
    m: &mut IrModule,
    scope: Option<InstId>,
    target: i32,
) -> R<()> {
    let Some(scope) = scope else { return Ok(()) };
    let layout = m.var_layout_type(scope)?;
    let group = m.match_id_through_attributed_type(Some(layout), |op| {
        op == IrOp::ParameterGroupTypeLayout
    })?;
    let layout = if let Some(group) = group {
        m.var_layout_type(m.require(group)?.required_operand(1)?)?
    } else {
        if m.type_layout_find_size_attr(layout, Kind::Uniform)?
            .is_none()
        {
            return Ok(());
        }
        layout
    };
    let structure = m
        .match_id_through_attributed_type(Some(layout), |op| op == IrOp::StructTypeLayout)?
        .ok_or(IrError::InvalidPayload)?;
    let mut fields = m.attribute_run(structure, IrOp::StructFieldLayoutAttr)?;
    if target == compile_target::CUDA_SOURCE {
        let mut ordinary = Vec::new();
        let mut arrays = Vec::new();
        for field in fields {
            let key = m.require(field)?.required_operand(0)?;
            if let Some(global) = global_for_key(m, key)?
                && m.match_id_through_attributed_type(m.data_type(global)?, |op| {
                    op == IrOp::UnsizedArrayType
                })?
                .is_some()
            {
                arrays.push(field)
            } else {
                ordinary.push(field)
            }
        }
        ordinary.append(&mut arrays);
        fields = ordinary;
    }
    IrBuilder::new(m).transact(|b| {
        b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
        let record = b.create_struct_type()?;
        b.add_name_hint_decoration(record, b"GlobalParams")?;
        b.add_decoration(record, IrOp::BinaryInterfaceTypeDecoration, &[])?;
        b.add_decoration(record, IrOp::SynthesizedParameterGroupDecoration, &[])?;
        let ty = if group.is_some() {
            let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            b.get_type(IrOp::ConstantBufferType, &[Some(record), Some(layout)])?
        } else {
            record
        };
        let wrapper = b.create_global_param(Some(ty))?;
        b.add_layout_decoration(wrapper, Some(scope))?;
        b.add_name_hint_decoration(wrapper, b"globalParams")?;
        for field in fields {
            collect_field(b, field, record, wrapper, group.is_some())?;
        }
        Ok(())
    })
}
