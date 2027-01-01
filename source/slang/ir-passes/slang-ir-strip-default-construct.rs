// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-strip-default-construct.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use indexmap::IndexSet;

use crate::{
    ir::{InsertLocation, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

/// Eliminate raw initializers used only in stores. Expand a struct initializer
/// with a non-store use only after the original graph has been visited.
pub fn remove_raw_default_constructors(module: &mut IrModule) -> Result<(), IrError> {
    let mut pending = vec![module.root()];
    let mut expand = Vec::new();
    IrBuilder::new(module).transact(|b| {
        while let Some(id) = pending.pop() {
            let m = b.module();
            // Stores scheduled by their parent can already have been removed.
            let Some(inst) = m.inst(id) else { continue };
            if inst.op() == IrOp::DefaultConstruct {
                let mut stores = IndexSet::new();
                let mut only_stores = true;
                for edge in m.uses(id)? {
                    if m.match_through_attributed_type(Some(edge.user), |op| {
                        op.main_op() == IrOp::Store
                    })?
                    .is_none()
                    {
                        only_stores = false;
                        if m.match_through_attributed_type(m.data_type(id)?, |op| {
                            op.main_op() == IrOp::StructType
                        })?
                        .is_some()
                        {
                            expand.push(id);
                        }
                        break;
                    }
                    stores.insert(edge.user);
                }
                if only_stores {
                    stores.insert(id);
                    b.retire_siblings(&stores.into_iter().collect::<Vec<_>>())?;
                    continue;
                }
            }
            // InstPassBase starts at the last non-decoration and walks backward
            // over every preceding sibling, including leading decorations.
            if let Some(last) = inst.last_decoration_or_child()
                && m.match_through_attributed_type(Some(last), |op| {
                    op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
                })?
                .is_none()
            {
                let mut child = Some(last);
                while let Some(next) = child {
                    pending.push(next);
                    child = m.require(next)?.prev();
                }
            }
        }
        for id in expand {
            b.set_insert_location(InsertLocation::Before(id));
            let ty = b.module().data_type(id)?.ok_or(IrError::InvalidOperand)?;
            let value = b
                .emit_default_construct(ty, true)?
                .ok_or(IrError::InvalidInstruction)?;
            b.replace_uses(id, value)?;
        }
        Ok(())
    })
}
