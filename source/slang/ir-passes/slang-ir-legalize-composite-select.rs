// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-composite-select.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

fn legalize_composite_select(b: &mut IrBuilder<'_>, select: InstId) -> Result<(), IrError> {
    let inst = b.module().require(select)?;
    let ty = inst.full_type();
    let condition = inst.checked_operand(0)?;
    let yes = inst.checked_operand(1)?;
    let no = inst.checked_operand(2)?;

    // The pinned module walk constructs a builder without an insertion point.
    // Establish the enclosing function before the helper appends its blocks.
    b.set_insert_location(InsertLocation::Before(select));
    let (_, on_true, on_false, after) = b.emit_if_else_with_blocks(condition)?;
    for (block, value) in [(on_true, yes), (on_false, no)] {
        b.set_insert_location(InsertLocation::AtEnd(block));
        b.emit_branch(after, &[value])?;
    }

    let mut next = Some(select);
    while let Some(id) = next {
        next = b.module().require(id)?.next();
        b.insert_with_undo(id, InsertLocation::AtEnd(after))?;
    }
    b.set_insert_location(InsertLocation::AtEnd(after));
    let param = b.emit_param(ty)?;
    b.replace_uses(select, param)?;
    b.retire_siblings(&[select])
}

/// Lower aggregate selects into branches and a merge parameter.
pub fn legalize_non_vector_composite_select(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for global in globals {
            let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            // A split appends the merge block after all existing blocks. Follow
            // the live links so selects moved to that block are visited in order.
            let mut next_block = b.module().children(func)?.next();
            while let Some(block) = next_block {
                let mut next_inst = b.module().children(block)?.next();
                while let Some(id) = next_inst {
                    let m = b.module();
                    if let Some(select) = m.match_id_through_attributed_type(Some(id), |op| {
                        op.main_op() == IrOp::Select
                    })? {
                        let ty = m.require(select)?.full_type();
                        if m.match_through_attributed_type(ty, |op| {
                            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                                || matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
                        })?
                        .is_none()
                        {
                            legalize_composite_select(b, select)?;
                        }
                    }
                    next_inst = b.module().inst(id).and_then(|inst| inst.next());
                }
                next_block = b.module().require(block)?.next();
            }
        }
        Ok(())
    })
}
