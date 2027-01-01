// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-copy-logical.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::{emit_loop_blocks, struct_field_ids},
};

fn field_keys(m: &IrModule, ty: InstId) -> Result<Vec<InstId>, IrError> {
    struct_field_ids(m, ty)?
        .map(|field| m.require(field?)?.required_operand(0))
        .collect()
}

fn split_block_at(b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
    let location = b.insert_location();
    b.with_insert_location(location, |b| match location {
        InsertLocation::Before(first) => {
            let after = b.emit_block()?;
            let mut cursor = Some(first);
            while let Some(id) = cursor {
                cursor = b.module().require(id)?.next();
                b.insert_with_undo(id, InsertLocation::AtEnd(after))?;
            }
            Ok(after)
        }
        InsertLocation::AtEnd(_) => b.emit_block(),
        InsertLocation::AtStart(_) => b.insertion_block()?.ok_or(IrError::InvalidControlFlow),
        _ => Err(IrError::InvalidControlFlow),
    })
}

fn before_first(b: &mut IrBuilder<'_>, block: InstId) -> Result<(), IrError> {
    let first = b
        .module()
        .first_ordinary_inst(block)?
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::Before(first));
    Ok(())
}

fn copy_element(
    b: &mut IrBuilder<'_>,
    dest: InstId,
    src: InstId,
    index: InstId,
) -> Result<(), IrError> {
    let src_element = b.emit_element_address(src, index)?;
    let dst_element = b.emit_element_address(dest, index)?;
    lower_copy(b, dst_element, src_element)
}

fn lower_copy(b: &mut IrBuilder<'_>, dest: InstId, src: InstId) -> Result<(), IrError> {
    let dst_type = b
        .try_get_pointed_to_type(b.module().data_type(dest)?)?
        .ok_or(IrError::InvalidPayload)?;
    let src_type = b
        .try_get_pointed_to_type(b.module().data_type(src)?)?
        .ok_or(IrError::InvalidPayload)?;
    if let Some(structure) = b
        .module()
        .match_id_through_attributed_type(Some(src_type), |op| op.main_op() == IrOp::StructType)?
    {
        let other = b
            .module()
            .match_id_through_attributed_type(Some(dst_type), |op| {
                op.main_op() == IrOp::StructType
            })?
            .ok_or(IrError::InvalidPayload)?;
        let src_keys = field_keys(b.module(), structure)?;
        let dst_keys = field_keys(b.module(), other)?;
        if src_keys.len() != dst_keys.len() {
            return Err(IrError::InvalidPayload);
        }
        // Logical copies pair fields by declaration order. Each aggregate
        // must be addressed with its own keys.
        for (from, to) in src_keys.into_iter().zip(dst_keys) {
            let source = b.emit_field_address(src, from)?;
            let target = b.emit_field_address(dest, to)?;
            lower_copy(b, target, source)?;
        }
    } else if let Some(array) = b
        .module()
        .match_through_attributed_type(Some(src_type), |op| op.main_op() == IrOp::ArrayType)?
    {
        let count = array.required_operand(1)?;
        let literal = b.module().int_literal_value(Some(count))?;
        if let Some(len) = literal.filter(|&n| n <= 16) {
            if len > 0
                && b.module()
                    .match_through_attributed_type(Some(dst_type), |op| {
                        op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                    })?
                    .is_none()
            {
                return Err(IrError::InvalidPayload);
            }
            for i in 0..len {
                let index = b.get_default_int_value(i)?;
                copy_element(b, dest, src, index)?;
            }
        } else {
            let int = b.get_type(IrOp::IntType, &[])?;
            let zero = b.get_int_value(int, 0)?;
            let limit = b
                .emit_cast(int, count, true)?
                .ok_or(IrError::InvalidOperand)?;
            let (index, body, on_break) = emit_loop_blocks(b, zero, limit)?;
            let after = split_block_at(b)?;
            before_first(b, body)?;
            copy_element(b, dest, src, index)?;
            b.set_insert_location(InsertLocation::AtEnd(on_break));
            b.emit_branch(after, &[])?;
            before_first(b, after)?;
        }
    } else {
        let mut value = b.emit_load(src)?;
        if src_type != dst_type {
            value = b
                .emit_cast(dst_type, value, true)?
                .ok_or(IrError::InvalidOperand)?;
        }
        b.emit_store(dest, value)?;
    }
    Ok(())
}

pub fn lower_copy_logical(module: &mut IrModule) -> Result<(), IrError> {
    let mut copies = Vec::new();
    let mut work = vec![module.root()];
    while let Some(id) = work.pop() {
        if let Some(copy) = module
            .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::CopyLogical)?
        {
            copies.push(copy);
            continue;
        }
        let start = work.len();
        work.extend(module.children(id)?);
        work[start..].reverse();
    }
    IrBuilder::new(module).transact(|b| {
        for copy in copies {
            let inst = b.module().require(copy)?;
            let dest = inst.required_operand(0)?;
            let src = inst.required_operand(1)?;
            b.set_insert_location(InsertLocation::Before(copy));
            lower_copy(b, dest, src)?;
            b.retire_siblings(&[copy])?;
        }
        Ok(())
    })
}
