// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-entry-point-pass.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryPointInfo {
    pub func: InstId,
    pub decoration: InstId,
}

pub(crate) fn entry_point_info(
    module: &IrModule,
    id: InstId,
) -> Result<Option<EntryPointInfo>, IrError> {
    let Some(func) =
        module.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
    else {
        return Ok(None);
    };
    Ok(module
        .find_decoration_matching(func, |op| op.main_op() == IrOp::EntryPointDecoration)?
        .map(|decoration| EntryPointInfo { func, decoration }))
}

/// The active module and entry point are scoped to each visitor invocation.
pub trait PerEntryPointPass {
    fn process_entry_point_impl(
        &mut self,
        module: &mut IrModule,
        info: EntryPointInfo,
    ) -> Result<(), IrError>;

    fn process_module(&mut self, module: &mut IrModule) -> Result<(), IrError> {
        // Visit only specialized global functions. Follow live links after
        // each callback, including globals inserted by the pass.
        let mut current = module.children(module.root())?.next();
        while let Some(id) = current {
            if let Some(info) = entry_point_info(module, id)? {
                self.process_entry_point_impl(module, info)?;
            }
            current = module.inst(id).and_then(|inst| inst.next());
        }
        Ok(())
    }
}
