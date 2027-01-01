// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-strip.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    source_loc::SourceLoc,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct IrStripOptions {
    pub should_strip_name_hints: bool,
    pub strip_source_locs: bool,
}

/// Select disjoint roots so that references between discarded subtrees can be
/// unlinked in a single graph edit, including metadata shared across functions.
pub(crate) fn strip_subtrees(
    module: &mut IrModule,
    strip_source_locs: bool,
    strip: impl Fn(IrOp) -> bool,
) -> Result<(), IrError> {
    let mut pending = vec![module.root()];
    let mut roots = Vec::new();
    IrBuilder::new(module).transact(|builder| {
        while let Some(id) = pending.pop() {
            if strip(builder.module().require(id)?.op()) {
                roots.push(id);
                continue;
            }
            if strip_source_locs {
                builder.set_inst_source_loc(id, SourceLoc::default())?;
            }
            pending.extend(builder.module().decorations_and_children(id)?);
        }
        builder.retire_siblings(&roots)
    })
}

pub fn strip_front_end_only_instructions(
    module: &mut IrModule,
    options: IrStripOptions,
) -> Result<(), IrError> {
    strip_subtrees(module, options.strip_source_locs, |op| {
        matches!(
            op,
            IrOp::HighLevelDeclDecoration | IrOp::InParamProxyVarDecoration
        ) || (options.should_strip_name_hints && op == IrOp::NameHintDecoration)
    })
}

pub fn strip_imported_witness_table(module: &mut IrModule) -> Result<(), IrError> {
    let mut removed = Vec::new();
    for global in module.children(module.root())? {
        let table = match module.require(global)?.op() {
            IrOp::Generic => module.innermost_generic_return_value(Some(global))?,
            IrOp::WitnessTable => Some(global),
            _ => continue,
        };
        let Some(table) = table else { continue };
        if module.require(table)?.op() != IrOp::WitnessTable
            || module
                .find_decoration(global, IrOp::ImportDecoration)?
                .is_none()
        {
            continue;
        }
        // The pinned pass removes nested tables only. Entries and decorations remain.
        for child in module.children(table)? {
            if module.require(child)?.op() == IrOp::WitnessTable {
                removed.push(child);
            }
        }
    }
    module.strip_instruction_forest(&removed)
}
