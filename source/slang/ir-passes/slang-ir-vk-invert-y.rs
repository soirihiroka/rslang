// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-vk-invert-y.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_util::get_root_addr,
};

enum Component {
    NegateY,
    ReciprocalW,
}

fn transform(
    b: &mut IrBuilder<'_>,
    original: InstId,
    operation: Component,
) -> Result<InstId, IrError> {
    let m = b.module();
    let ty = m.data_type(original)?;
    let element = m
        .match_through_attributed_type(ty, |op| op.main_op() == IrOp::VectorType)?
        .ok_or(IrError::InvalidPayload)?
        .required_operand(0)?;
    let index = [match operation {
        Component::NegateY => 1,
        Component::ReciprocalW => 3,
    }];
    let value = b.emit_swizzle_indices(element, original, &index)?;
    let scalar = b
        .module()
        .data_type(value)?
        .ok_or(IrError::InvalidPayload)?;
    let changed = match operation {
        Component::NegateY => b.emit_neg(scalar, value)?,
        Component::ReciprocalW => {
            let one = b.get_float_value(scalar, 1.0)?;
            b.emit_div(scalar, one, value)?
        }
    };
    b.emit_swizzle_set_indices(ty, original, changed, &index)
}

fn process_output(
    b: &mut IrBuilder<'_>,
    global: InstId,
    edge: UseId,
    pending: &mut Vec<UseId>,
) -> Result<(), IrError> {
    let m = b.module();
    let Some(user) = m.match_id_through_attributed_type(Some(edge.user), |op| {
        matches!(op.main_op(), IrOp::Store | IrOp::Load | IrOp::GetElementPtr)
    })?
    else {
        return Ok(());
    };
    let inst = m.require(user)?;
    match inst.op().main_op() {
        IrOp::Store => {
            if get_root_addr(m, inst.required_operand(0)?)? != global {
                return Ok(());
            }
            let original = inst.required_operand(1)?;
            b.set_insert_location(InsertLocation::Before(user));
            let changed = transform(b, original, Component::NegateY)?;
            b.replace_operand(
                UseId {
                    user,
                    slot: UseSlot::Operand(1),
                },
                Some(changed),
            )?;
        }
        IrOp::Load => {
            // Capture only the original users. The new swizzles must keep
            // reading the unmodified load to avoid creating a cycle.
            let old = m.uses(user)?.collect::<Vec<_>>();
            b.set_insert_after(user)?;
            let changed = transform(b, user, Component::NegateY)?;
            for edge in old {
                b.replace_operand(edge, Some(changed))?;
            }
        }
        IrOp::GetElementPtr => b.traverse_uses(user, |_, edge| {
            pending.push(edge);
            Ok(())
        })?,
        _ => unreachable!(),
    }
    Ok(())
}

pub fn invert_y_of_position_output(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for global in globals {
            if b.module()
                .find_decoration(global, IrOp::GLPositionOutputDecoration)?
                .is_none()
            {
                continue;
            }
            let mut pending = Vec::new();
            b.traverse_uses(global, |b, edge| {
                process_output(b, global, edge, &mut pending)
            })?;
            let mut i = 0;
            while i < pending.len() {
                process_output(b, global, pending[i], &mut pending)?;
                i += 1;
            }
        }
        Ok(())
    })
}

pub fn rcp_w_of_position_input(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for global in globals {
            if b.module()
                .find_decoration(global, IrOp::GLPositionInputDecoration)?
                .is_none()
            {
                continue;
            }
            b.traverse_uses(global, |b, edge| {
                if b.module().require(edge.user)?.op() == IrOp::Load {
                    b.set_insert_location(InsertLocation::Before(edge.user));
                    let load = b.emit_load(global)?;
                    let changed = transform(b, load, Component::ReciprocalW)?;
                    b.replace_uses(edge.user, changed)?;
                    b.retire_siblings(&[edge.user])?;
                }
                Ok(())
            })?;
        }
        Ok(())
    })
}
