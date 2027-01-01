// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-resolve-texture-format.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::{HashSet, VecDeque};

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseSlot},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    type_system_shared::TEXTURE_FORMAT_PARAMETER_INDEX,
};

// ImageFormat::unknown in include/slang-image-format-defs.h.
const UNKNOWN: i32 = 0;
const FORMAT: usize = TEXTURE_FORMAT_PARAMETER_INDEX as usize;

fn replace_image_element_type(
    b: &mut IrBuilder<'_>,
    original: InstId,
    replacement: InstId,
) -> Result<InstId, IrError> {
    let inst = b.module().require(original)?;
    match inst.op() {
        IrOp::ArrayType
        | IrOp::UnsizedArrayType
        | IrOp::PtrType
        | IrOp::OutParamType
        | IrOp::RefParamType
        | IrOp::BorrowInParamType
        | IrOp::BorrowInOutParamType => {
            let inner = inst.required_operand(0)?;
            let updated = replace_image_element_type(b, inner, replacement)?;
            if inner == updated {
                return Ok(original);
            }
            b.set_insert_location(InsertLocation::Before(original));
            let mut env = IrCloneEnv::default();
            env.set_replacement(inner, Some(updated));
            clone_inst(&mut env, b, original)?.ok_or(IrError::InvalidInstruction)
        }
        _ => {
            let resource = b
                .module()
                .match_through_attributed_type(Some(original), |op| {
                    op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                })?;
            Ok(if resource.is_some() {
                replacement
            } else {
                original
            })
        }
    }
}

fn resolve_parameter(b: &mut IrBuilder<'_>, param: InstId, texture: InstId) -> Result<(), IrError> {
    let m = b.module();
    let Some(decor) = m.find_decoration(param, IrOp::FormatDecoration)? else {
        return Ok(());
    };
    let format = m
        .int_literal_value(m.require(decor)?.operand(0))?
        .ok_or(IrError::InvalidOperand)? as i32;
    let original = m.require(texture)?;
    let previous = m
        .int_literal_value(original.operand(FORMAT as u32))?
        .ok_or(IrError::InvalidOperand)? as i32;
    if format == UNKNOWN || format == previous {
        return Ok(());
    }

    let mut args = [None; FORMAT + 1];
    for (arg, value) in args.iter_mut().zip(original.operands()) {
        *arg = value;
    }
    b.set_insert_location(InsertLocation::Before(param));
    // The schema uses int. A uint literal would create a different canonical type.
    args[FORMAT] = Some(b.get_default_int_value(i64::from(format))?);
    let replacement = b.get_type(IrOp::TextureType, &args)?;
    let rewrite = |b: &mut IrBuilder<'_>, id: InstId| -> Result<bool, IrError> {
        let old = b
            .module()
            .require(id)?
            .full_type()
            .ok_or(IrError::InvalidOperand)?;
        let new = replace_image_element_type(b, old, replacement)?;
        if new != old {
            b.set_full_type(id, new)?;
        }
        Ok(new != old)
    };

    rewrite(b, param)?;
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    queue.extend(b.module().uses(param)?.filter(|edge| seen.insert(*edge)));
    while let Some(edge) = queue.pop_front() {
        let user = b.module().require(edge.user)?;
        let target = match user.op() {
            IrOp::GetElementPtr | IrOp::GetElement | IrOp::Load | IrOp::Var => edge.user,
            IrOp::Store if edge.slot == UseSlot::Operand(1) => user.required_operand(0)?,
            _ => continue,
        };
        if rewrite(b, target)? {
            queue.extend(b.module().uses(target)?.filter(|edge| seen.insert(*edge)));
        }
    }
    Ok(())
}

pub fn resolve_texture_format(m: &mut IrModule) -> Result<(), IrError> {
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    IrBuilder::new(m).transact(|b| {
        for global in globals {
            let m = b.module();
            let mut ty = m.data_type(global)?;
            if let Some(array) = m.match_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            })? {
                ty = array.operand(0);
            }
            if let Some(texture) = m.match_id_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstTextureTypeBase, IrOp::LastTextureTypeBase)
            })? {
                resolve_parameter(b, global, texture)?;
            }
        }
        Ok(())
    })
}
