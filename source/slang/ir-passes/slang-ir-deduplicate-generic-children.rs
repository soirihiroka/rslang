// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-deduplicate-generic-children.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::GenericChildrenMigrationContext,
};

fn deduplicate(b: &mut IrBuilder<'_>, generic: InstId) -> Result<bool, IrError> {
    let m = b.module();
    if m.require(generic)?.op().main_op() != IrOp::Generic {
        return Err(IrError::InvalidInstruction);
    }
    let mut context = GenericChildrenMigrationContext::default();
    context.init(m, Some(generic), Some(generic), None)?;
    let block = m
        .children(generic)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    let mut current = m.children(block)?.next();
    let mut duplicates = Vec::new();
    while let Some(id) = current {
        let canonical = context
            .deduplicate(b, Some(id))?
            .ok_or(IrError::InvalidInstruction)?;
        if canonical != id {
            b.replace_uses(id, canonical)?;
            duplicates.push(id);
        }
        current = b.module().require(id)?.next();
    }
    // The numbering context must see the original children through the last visit.
    b.retire_siblings(&duplicates)?;
    Ok(!duplicates.is_empty())
}

pub fn deduplicate_generic_children_in_generic(
    module: &mut IrModule,
    generic: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| deduplicate(b, generic))
}

pub fn deduplicate_generic_children(module: &mut IrModule) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut changed = false;
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            if let Some(generic) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
            {
                changed |= deduplicate(b, generic)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(changed)
    })
}
