// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-image-subscript.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_layout::is_metal_target,
    ir_util::{get_ir_vector_base_type, get_ir_vector_element_size, get_root_addr},
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_system_shared::{
        TEXTURE_IS_ARRAY_PARAMETER_INDEX, TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX,
    },
};

/// A runtime index only selects real components. Preserve the loaded texel's
/// padding lanes even when the index falls inside that padding.
fn replace_component(
    b: &mut IrBuilder<'_>,
    wide: InstId,
    element: InstId,
    loaded: InstId,
    stored: Option<InstId>,
    index: Option<InstId>,
    count: i32,
) -> Result<InstId, IrError> {
    let mut lanes = Vec::with_capacity(4);
    for lane in 0..count.max(4) {
        let old = b.emit_element_extract_at_index(loaded, i64::from(lane))?;
        let result = if lane < count {
            let index = index.ok_or(IrError::InvalidOperand)?;
            let index_ty = b
                .module()
                .data_type(index)?
                .ok_or(IrError::InvalidPayload)?;
            let literal = b.get_int_value(index_ty, i64::from(lane))?;
            let same = b.emit_eql(index, literal)?;
            b.emit_inst(
                IrOp::Select,
                Some(element),
                &[Some(same), stored, Some(old)],
            )?
        } else {
            old
        };
        lanes.push(Some(result));
    }
    b.emit_make_vector(Some(wide), &lanes)
}

fn legalize_store(
    b: &mut IrBuilder<'_>,
    target: i32,
    sink: &mut DiagnosticSink,
    store: InstId,
    subscript: InstId,
) -> Result<(), IrDiagnosticError> {
    b.set_insert_location(InsertLocation::Before(store));
    let m = b.module();
    let inst = m.require(store)?;
    let stored = inst.checked_operand(1)?;
    let swizzle = inst.op() == IrOp::SwizzledStore;
    let indices = inst.operands().skip(2).collect::<Vec<_>>();
    let gep = m.match_through_attributed_type(inst.checked_operand(0)?, |op| {
        op.main_op() == IrOp::GetElementPtr
    })?;
    let component = gep.map(|v| v.checked_operand(1)).transpose()?;
    let addr = m.require(subscript)?;
    let image = addr.required_operand(0)?;
    let coord = addr.required_operand(1)?;
    let sample = addr.operands().nth(2).flatten();
    let texture = m
        .match_through_attributed_type(m.require(image)?.full_type(), |op| {
            op.main_op() == IrOp::TextureType
        })?
        .ok_or(IrError::InvalidPayload)?;
    let ptr = m.data_type(subscript)?.ok_or(IrError::InvalidPayload)?;
    let texel = m.require(ptr)?.required_operand(0)?;
    let element = get_ir_vector_base_type(m, texel)?;
    let count = get_ir_vector_element_size(m, texel)?;
    let coord_type = m.data_type(coord)?.ok_or(IrError::InvalidPayload)?;
    let mut size = get_ir_vector_element_size(m, coord_type)?;
    let metal = is_metal_target(target);
    let flag = |slot: i32| -> Result<bool, IrError> {
        Ok(m.int_value(texture.required_operand(slot as usize)?)? != 0)
    };
    let separate_array = metal && flag(TEXTURE_IS_ARRAY_PARAMETER_INDEX)?;
    let multisample = flag(TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX)?;
    if multisample && metal {
        emit_generated(
            sink,
            b"multiSampledTextureDoesNotAllowWrites",
            &[
                ("target", DiagnosticValue::CodeGenTarget(target)),
                (
                    "location",
                    DiagnosticValue::Location(m.require(image)?.source_loc),
                ),
            ],
        )?;
    }
    let wide = b.get_vector_type(element, 4)?;
    let int = b.get_type(if metal { IrOp::UIntType } else { IrOp::IntType }, &[])?;
    let wanted = if size == 1 {
        int
    } else {
        b.get_vector_type(int, i64::from(size))?
    };
    let coord = if wanted == coord_type {
        coord
    } else {
        b.emit_cast(wanted, coord, true)?
            .ok_or(IrError::InvalidPayload)?
    };
    let mut args = vec![Some(image), Some(coord)];
    if separate_array {
        size -= 1;
        let layer = b.emit_swizzle_indices(int, coord, &[size as u64])?;
        let lanes = (0..size).map(|v| v as u64).collect::<Vec<_>>();
        let ty = b.get_vector_type(int, i64::from(size))?;
        args[1] = Some(b.emit_swizzle_indices(ty, coord, &lanes)?);
        args.push(Some(layer));
    }
    if multisample {
        args.push(sample);
    }
    let value = if swizzle {
        let old = b.emit_image_load(Some(wide), &args)?;
        Some(b.emit_swizzle_set(Some(wide), old, stored, &indices)?)
    } else if let Some(index) = component {
        let old = b.emit_image_load(Some(wide), &args)?;
        if b.module().int_literal_value(index)?.is_some() {
            Some(b.emit_swizzle_set(Some(wide), old, stored, &[index])?)
        } else {
            Some(replace_component(
                b, wide, element, old, stored, index, count,
            )?)
        }
    } else if count != 4 {
        Some(b.emit_vector_reshape(wide, stored.ok_or(IrError::InvalidOperand)?)?)
    } else {
        stored
    };
    args.insert(2, value);
    let void = b.get_type(IrOp::VoidType, &[])?;
    let new = b.emit_image_store(Some(void), &args)?;
    b.replace_uses(store, new)?;
    b.retire_siblings(&[store])?;
    if !b.module().inst_has_uses(subscript)? {
        b.retire_siblings(&[subscript])?;
    }
    Ok(())
}

pub fn legalize_image_subscript(
    module: &mut IrModule,
    target: i32,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact_result(|b| {
        for global in globals {
            let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            let blocks = b.module().children(func)?.collect::<Vec<_>>();
            for block in blocks {
                let mut next = b.module().children(block)?.next();
                while let Some(id) = next {
                    let m = b.module();
                    let inst = m.require(id)?;
                    next = inst.next();
                    if !matches!(inst.op(), IrOp::Store | IrOp::SwizzledStore) {
                        continue;
                    }
                    let root = get_root_addr(m, inst.required_operand(0)?)?;
                    if let Some(addr) = m.match_id_through_attributed_type(Some(root), |op| {
                        op.main_op() == IrOp::ImageSubscript
                    })? {
                        legalize_store(b, target, sink, id, addr)?;
                    }
                }
            }
        }
        Ok(())
    })
}
