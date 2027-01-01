// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-wrap-structured-buffers.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
};

fn rewrite_access(
    b: &mut IrBuilder<'_>,
    user: InstId,
    wrapper: InstId,
    key: InstId,
) -> Result<(), IrError> {
    let m = b.module();
    // The pinned pass includes status loads and excludes the ordinary RW load.
    if !matches!(
        m.require(user)?.op(),
        IrOp::StructuredBufferLoad
            | IrOp::StructuredBufferLoadStatus
            | IrOp::RWStructuredBufferStore
            | IrOp::RWStructuredBufferLoadStatus
            | IrOp::RWStructuredBufferGetElementPtr
    ) {
        return Ok(());
    }
    let Some(original) = m.data_type(user)? else {
        return Ok(());
    };
    let pointer = if m
        .match_through_attributed_type(Some(original), |op| op.main_op() == IrOp::MatrixType)?
        .is_some()
    {
        None
    } else if let Some(ptr) = m.match_through_attributed_type(Some(original), |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? && m
        .match_through_attributed_type(ptr.checked_operand(0)?, |op| {
            op.main_op() == IrOp::MatrixType
        })?
        .is_some()
    {
        Some(ptr.op())
    } else {
        return Ok(());
    };
    b.set_insert_after(user)?;
    let projected = if let Some(op) = pointer {
        let ty = b.get_type(op, &[Some(wrapper)])?;
        b.set_data_type(user, ty)?;
        b.emit_field_address_as(original, user, key)?
    } else {
        b.set_data_type(user, wrapper)?;
        b.emit_field_extract_as(original, user, key)?
    };
    b.replace_uses(user, projected)?;
    // The projection is the only use that must still refer to the buffer access.
    b.set_use_exact(
        UseId {
            user: projected,
            slot: UseSlot::Operand(0),
        },
        Some(user),
    )
}

fn wrap(b: &mut IrBuilder<'_>, buffer: InstId, key: &mut Option<InstId>) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(buffer)?;
    let op = inst.op();
    let Some(matrix) = m.match_id_through_attributed_type(inst.checked_operand(0)?, |op| {
        op.main_op() == IrOp::MatrixType
    })?
    else {
        return Ok(());
    };
    b.set_insert_location(InsertLocation::Before(buffer));
    let key = match *key {
        Some(id) => id,
        None => {
            let id = b.create_struct_key()?;
            *key = Some(id);
            id
        }
    };
    let wrapper = b.create_struct_type()?;
    b.create_struct_field(Some(wrapper), key, matrix)?;
    let new = b.get_type(op, &[Some(wrapper)])?;
    b.replace_uses(buffer, new)?;
    b.traverse_uses(new, |b, ty_use| {
        let value = ty_use.user;
        if b.module().require(value)?.full_type() != Some(new) {
            return Ok(());
        }
        b.traverse_uses(value, |b, edge| rewrite_access(b, edge.user, wrapper, key))
    })
}

/// Put a matrix in a single-field struct so HLSL structured buffers
/// honor matrix layout. Every generated wrapper shares one field key.
pub fn wrap_structured_buffers_of_matrices(module: &mut IrModule) -> Result<(), IrError> {
    let mut buffers = Vec::new();
    module.visit_children_preorder(module.root(), |id| -> Result<(), IrError> {
        if let Some(buffer) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstHLSLStructuredBufferTypeBase,
                IrOp::LastHLSLStructuredBufferTypeBase,
            )
        })? {
            buffers.push(buffer);
        }
        Ok(())
    })?;
    IrBuilder::new(module).transact(|b| {
        let mut key = None;
        for buffer in buffers {
            if b.module().inst(buffer).is_some() {
                wrap(b, buffer, &mut key)?;
            }
        }
        Ok(())
    })
}
