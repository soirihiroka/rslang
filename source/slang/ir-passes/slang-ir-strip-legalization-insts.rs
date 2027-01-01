// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-strip-legalization-insts.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{IrError, IrModule},
    ir_insts_info::IrOp,
};

pub fn strip_legalization_only_instructions(module: &mut IrModule) -> Result<(), IrError> {
    let mut removed = Vec::new();
    for global in module.children(module.root())? {
        match module.require(global)?.op() {
            IrOp::GlobalParam => {
                if let Some(decoration) =
                    module.find_decoration(global, IrOp::EntryPointParamDecoration)?
                {
                    removed.push(decoration);
                }
            }
            IrOp::WitnessTable => {
                let ty = module.data_type(global)?.ok_or(IrError::InvalidOperand)?;
                let conformance = module
                    .require(ty)?
                    .operands()
                    .next()
                    .ok_or(IrError::InvalidOperand)?;
                if let Some(interface) = conformance
                    && module
                        .find_decoration(interface, IrOp::ComInterfaceDecoration)?
                        .is_some()
                {
                    continue;
                }
                removed.extend(module.decorations_and_children(global)?);
            }
            _ => {}
        }
    }
    module.strip_instruction_forest(&removed)
}

pub fn unpin_witness_tables(module: &mut IrModule) -> Result<(), IrError> {
    let mut removed = Vec::new();
    for global in module.children(module.root())? {
        let Some(table) = module.match_id_through_attributed_type(Some(global), |op| {
            op.main_op() == IrOp::WitnessTable
        })?
        else {
            continue;
        };
        for decoration in module.decorations(table)? {
            if module.require(decoration)?.op() == IrOp::KeepAliveDecoration {
                removed.push(decoration);
            }
        }
    }
    module.strip_instruction_forest(&removed)
}
