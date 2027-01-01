// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-l-value-cast.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    base_type_info::BaseTypeInfo,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_clone::clone_decoration_from,
    ir_insts_info::IrOp,
    ir_util_hlsl::is_barrier_flag_value_cast,
    profile::SourceLanguage,
};

fn pointer(m: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })
}

fn basic(m: &IrModule, ty: InstId) -> Result<Option<&'static BaseTypeInfo>, IrError> {
    Ok(m.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
    })?
    .and_then(|v| v.basic_type())
    .map(BaseTypeInfo::get_info))
}

fn can_reinterpret(m: &IrModule, mut from: InstId, mut to: InstId) -> Result<bool, IrError> {
    let a = m.require(from)?;
    let b = m.require(to)?;
    if a.op() == b.op() {
        // The pinned matrix check compares columns only.
        let dimension = if let Some(matrix) =
            m.match_through_attributed_type(Some(from), |op| op.main_op() == IrOp::MatrixType)?
        {
            Some((matrix, 2))
        } else {
            m.match_through_attributed_type(Some(from), |op| op.main_op() == IrOp::VectorType)?
                .map(|v| (v, 1))
        };
        if let Some((left, slot)) = dimension {
            if m.int_value(left.required_operand(slot)?)?
                != m.int_value(b.required_operand(slot)?)?
            {
                return Ok(false);
            }
            from = left.required_operand(0)?;
            to = b.required_operand(0)?;
        }
    }
    let (Some(a), Some(b)) = (basic(m, from)?, basic(m, to)?) else {
        return Ok(false);
    };
    Ok(a.size_in_bytes == b.size_in_bytes && a.flags & b.flags & BaseTypeInfo::INTEGER != 0)
}

fn convert(b: &mut IrBuilder<'_>, dst: InstId, ty: InstId, src: InstId) -> Result<(), IrError> {
    let value = b.emit_load(src)?;
    let cast = b.emit_cast(ty, value, true)?;
    b.emit_store(dst, cast)?;
    Ok(())
}

fn process_cast(
    b: &mut IrBuilder<'_>,
    id: InstId,
    language: SourceLanguage,
) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let operand = inst.required_operand(0)?;
    let from = m.data_type(operand)?;
    let to = m.data_type(id)?;
    if language == SourceLanguage::HLSL && is_barrier_flag_value_cast(m, id, from, to)? {
        return Ok(());
    }
    let (Some(src), Some(dst)) = (pointer(m, from)?, pointer(m, to)?) else {
        return Ok(());
    };
    let may_reinterpret = matches!(
        language,
        SourceLanguage::HLSL | SourceLanguage::C | SourceLanguage::CPP | SourceLanguage::CUDA
    );
    if !may_reinterpret && inst.first_use().is_none() {
        return b.retire_siblings(&[id]);
    }
    let source = m.require(src)?.required_operand(0)?;
    let target = m.require(dst)?.required_operand(0)?;
    if may_reinterpret && can_reinterpret(m, source, target)? {
        if language == SourceLanguage::HLSL {
            b.replace_uses(id, operand)?;
            b.retire_siblings(&[id])?;
        }
        return Ok(());
    }
    let inout = inst.op() == IrOp::InOutImplicitCast;
    let sites = m.uses(id)?.collect::<Vec<_>>();
    let hint =
        m.find_decoration_matching(operand, |op| op.main_op() == IrOp::NameHintDecoration)?;
    // Each operand occurrence gets its own conversion and write-back.
    for site in sites {
        b.set_insert_location(InsertLocation::Before(site.user));
        let temp = b.emit_var(target, None)?;
        if let Some(name) = hint {
            clone_decoration_from(None, None, b, name, temp)?;
        }
        if inout && b.module().require(site.user)?.op() != IrOp::Store {
            convert(b, temp, target, operand)?;
        }
        b.set_insert_after(site.user)?;
        convert(b, operand, source, temp)?;
        b.replace_operand(site, Some(temp))?;
    }
    b.retire_siblings(&[id])
}

/// Use the target's intermediate source language, including Unknown for direct emission.
pub fn lower_l_value_cast(module: &mut IrModule, language: SourceLanguage) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        b.process_inst_worklist(
            |b, id, _| -> Result<(), IrError> {
                if matches!(
                    b.module().require(id)?.op(),
                    IrOp::InOutImplicitCast | IrOp::OutImplicitCast
                ) {
                    process_cast(b, id, language)?;
                }
                Ok(())
            },
            true,
        )
    })
}
