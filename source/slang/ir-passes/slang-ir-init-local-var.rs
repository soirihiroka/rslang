// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-init-local-var.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashSet;

use crate::{
    ir::{InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::{
        ParameterDirection, set_insert_after_ordinary_inst, split_parameter_direction_and_type,
    },
};

fn initialize(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let ty = m
        .match_through_attributed_type(inst.full_type(), |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .ok_or(IrError::InvalidPayload)?
        .required_operand(0)?;
    b.with_source_loc(inst.source_loc, |b| {
        set_insert_after_ordinary_inst(b, id)?;
        let value = b
            .emit_default_construct(ty, true)?
            .ok_or(IrError::InvalidPayload)?;
        b.emit_store(id, value)?;
        Ok(())
    })
}

fn locally_initialized(
    m: &IrModule,
    var: InstId,
    users: &mut HashSet<InstId>,
) -> Result<bool, IrError> {
    users.clear();
    users.extend(m.uses(var)?.map(|edge| edge.user));
    let mut next = m.require(var)?.next();
    while let Some(id) = next {
        let inst = m.require(id)?;
        next = inst.next();
        match inst.op() {
            IrOp::Store => {
                if inst.operand(0) == Some(var) {
                    return Ok(true);
                }
            }
            IrOp::GetElementPtr | IrOp::FieldAddress => continue,
            IrOp::Load => {
                // Slang exempts a load whose first user returns the value.
                if inst.operand(0) == Some(var)
                    && let Some(edge) = inst.first_use()
                    && m.match_through_attributed_type(Some(edge.user), |op| {
                        op.main_op() == IrOp::Return
                    })?
                    .is_some()
                {
                    return Ok(true);
                }
            }
            _ if users.contains(&id) => return Ok(false),
            _ => {}
        }
    }
    Ok(false)
}

pub fn initialize_local_variables(module: &mut IrModule, func: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut users = HashSet::new();
        let blocks = b.module().children(func)?.collect::<Vec<_>>();
        for block in blocks {
            let mut current = b.module().children(block)?.next();
            while let Some(id) = current {
                let m = b.module();
                if m.require(id)?.op() == IrOp::Var && !locally_initialized(m, id, &mut users)? {
                    initialize(b, id)?;
                }
                current = b.module().require(id)?.next();
            }
        }
        Ok(())
    })
}

pub fn initialize_out_parameters(module: &mut IrModule, func: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let first = b.module().children(func)?.next();
        let Some(block) = first else {
            return Ok(());
        };
        let mut current = b.module().children(block)?.next();
        while let Some(id) = current {
            let m = b.module();
            if m.require(id)?.op() == IrOp::Param
                && split_parameter_direction_and_type(m, m.data_type(id)?)?
                    .0
                    .kind
                    == ParameterDirection::Out
            {
                initialize(b, id)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(())
    })
}
