// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-expand-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_clone::{IrCloneEnv, clone_inst_decorations_and_children_from},
    ir_insts_info::IrOp,
    ir_util::{get_block, is_child_inst_of},
};

struct Pattern<'a> {
    env: IrCloneEnv<'a>,
    index: InstId,
}

impl Pattern<'_> {
    fn clone_value(
        &mut self,
        b: &mut IrBuilder<'_>,
        old: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let Some(id) = old else { return Ok(None) };
        if let Some(mapped) = self.env.local_mapping(id) {
            return Ok(mapped);
        }
        // Recursive references keep the original until its new operands are ready.
        self.env.set_replacement(id, old);
        let new = self.clone_pattern(b, id)?;
        self.env.set_replacement(id, Some(new));
        Ok(Some(new))
    }

    fn clone_pattern(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<InstId, IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        match op {
            IrOp::ExpandTypeOrVal => return Ok(id),
            IrOp::Each => {
                let pack = inst.required_operand(0)?;
                let ty = m.require(pack)?.full_type();
                let ty = self.clone_value(b, ty)?;
                // Each occurrence independently materializes its pack before indexing.
                let pack = self.clone_pattern(b, pack)?;
                return b.emit_get_tuple_element(ty, pack, self.index);
            }
            IrOp::Specialize
            | IrOp::LookupWitnessMethod
            | IrOp::ExtractExistentialType
            | IrOp::ExtractExistentialWitnessTable => {}
            _ if m
                .match_through_attributed_type(Some(id), |op| {
                    op.is_in(IrOp::FirstType, IrOp::LastType)
                })?
                .is_none()
                && get_block(m, inst.parent())?.is_none() =>
            {
                return Ok(id);
            }
            _ => {}
        }
        let ty = inst.full_type();
        let mut args = inst.operands().collect::<Vec<_>>();
        let mut changed = false;
        for arg in &mut args {
            let new = self.clone_value(b, *arg)?;
            changed |= new != *arg;
            *arg = new;
        }
        let new_ty = self.clone_value(b, ty)?;
        if !changed && new_ty == ty {
            return Ok(id);
        }
        let result = b.emit_inst(op, new_ty, &args)?;
        if result != id {
            clone_inst_decorations_and_children_from(None, &mut self.env, b, id, result)?;
        }
        Ok(result)
    }
}

fn lower_expand_type_impl(b: &mut IrBuilder<'_>, expand: InstId) -> Result<InstId, IrError> {
    b.set_insert_location(InsertLocation::Before(expand));
    let inst = b.module().require(expand)?;
    let pattern = inst.checked_operand(0)?;
    let captures = inst.operands().skip(1).collect::<Vec<_>>();
    let result = b.emit_expand(inst.full_type(), &captures)?;
    b.set_insert_location(InsertLocation::AtEnd(result));
    b.emit_block()?;
    let int = b.get_type(IrOp::IntType, &[])?;
    let index = b.emit_param(Some(int))?;
    let mut body = Pattern {
        env: IrCloneEnv::default(),
        index,
    };
    let value = body.clone_value(b, pattern)?;
    b.emit_yield(value)?;
    Ok(result)
}

fn process_expand_val(b: &mut IrBuilder<'_>, expand: InstId) -> Result<(), IrError> {
    let blocks = b.module().children(expand)?.collect::<Vec<_>>();
    let first = *blocks.first().ok_or(IrError::InvalidControlFlow)?;
    let index = b
        .module()
        .block_params(first)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    let mut body = Pattern {
        env: IrCloneEnv::default(),
        index,
    };
    for block in blocks {
        let children = b.module().children(block)?.collect::<Vec<_>>();
        for mut id in children {
            // Operand replacement may move a pending child out of this block.
            if b.module().inst(id).and_then(|inst| inst.parent()) != Some(block) {
                continue;
            }
            b.set_insert_location(InsertLocation::Before(id));
            let ty = b.module().require(id)?.full_type();
            let new_ty = body.clone_value(b, ty)?;
            if new_ty != ty {
                id = b.replace_operand(
                    UseId {
                        user: id,
                        slot: UseSlot::FullType,
                    },
                    new_ty,
                )?;
            }
            for i in 0..b.module().require(id)?.operand_count() {
                let Some(old) = b.module().require(id)?.operand(i) else {
                    continue;
                };
                if is_child_inst_of(b.module(), old, expand)? {
                    continue;
                }
                let new = body.clone_value(b, Some(old))?;
                if new != b.module().require(id)?.operand(i) {
                    id = b.replace_operand(
                        UseId {
                            user: id,
                            slot: UseSlot::Operand(i),
                        },
                        new,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// Move deduplicated pack patterns into indexed expansion bodies before linking.
pub fn lower_expand_type(module: &mut IrModule) -> Result<(), IrError> {
    let mut work = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        while let Some(mut id) = work.pop() {
            let m = b.module();
            if let Some(expand) = m.match_id_through_attributed_type(Some(id), |op| {
                op.main_op() == IrOp::ExpandTypeOrVal
            })? {
                id = lower_expand_type_impl(b, expand)?;
                b.replace_uses(expand, id)?;
                b.retire_siblings(&[expand])?;
            } else if let Some(expand) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Expand)?
            {
                process_expand_val(b, expand)?;
            }
            work.extend(b.module().children(id)?);
        }
        Ok(())
    })
}
