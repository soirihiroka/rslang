// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-undo-param-copy.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrBuilder, IrError, IrInst, IrModule},
    ir_dce::{IrDeadCodeEliminationOptions, eliminate_dead_code_from},
    ir_insts_info::IrOp,
};
use indexmap::IndexSet;
use std::collections::HashSet;

fn stored_load(m: &IrModule, store: InstId) -> Result<Option<&IrInst>, IrError> {
    let value = m.require(store)?.checked_operand(1)?;
    m.match_through_attributed_type(value, |op| op.main_op() == IrOp::Load)
}

fn initialization(m: &IrModule, var: InstId) -> Result<Option<(InstId, InstId)>, IrError> {
    let mut cursor = m.require(var)?.next();
    while let Some(id) = cursor {
        if let Some(candidate) = m.match_id_through_attributed_type(Some(id), |op| {
            matches!(op.main_op(), IrOp::Store | IrOp::Var | IrOp::Call)
        })? {
            let inst = m.require(candidate)?;
            if inst.op().main_op() != IrOp::Store {
                break;
            }
            // Only the first store to this temporary can initialize it.
            if inst.checked_operand(0)? == Some(var) {
                let Some(load) = stored_load(m, candidate)? else {
                    return Ok(None);
                };
                return Ok(Some((candidate, load.required_operand(0)?)));
            }
        }
        cursor = m.require(id)?.next();
    }
    Ok(None)
}

fn process_function(b: &mut IrBuilder<'_>, function: InstId) -> Result<bool, IrError> {
    let mut originals = HashSet::new();
    // The immediate substitution also turns the initializing store into
    // a self-copy when the outer scan reaches it.
    let mut remove = IndexSet::new();
    let blocks = b.module().children(function)?.collect::<Vec<_>>();
    for block in blocks {
        let mut cursor = b.module().children(block)?.next();
        while let Some(id) = cursor {
            let m = b.module();
            if let Some(var) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Var)?
            {
                if m.find_decoration_matching(var, |op| {
                    matches!(
                        op.main_op(),
                        IrOp::TempCallArgImmutableVarDecoration | IrOp::TempCallArgVarDecoration
                    )
                })?
                .is_some()
                    && let Some((store, original)) = initialization(m, var)?
                {
                    b.replace_uses(var, original)?;
                    remove.insert(store);
                    remove.insert(var);
                    originals.insert(original);
                }
            } else if let Some(store) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Store)?
            {
                if let Some(dest) = m.require(store)?.checked_operand(0)?
                    && originals.contains(&dest)
                    && let Some(load) = stored_load(m, store)?
                    && load.checked_operand(0)? == Some(dest)
                {
                    remove.insert(store);
                }
            }
            cursor = b.module().require(id)?.next();
        }
    }
    if remove.is_empty() {
        return Ok(false);
    }
    b.retire_siblings(&remove.into_iter().collect::<Vec<_>>())?;
    Ok(true)
}

/// Pass original pointers directly so a non-returning call cannot skip copy-back.
pub fn undo_parameter_copy(module: &mut IrModule) -> Result<(), IrError> {
    let root = module.root();
    IrBuilder::new(module).transact(|b| {
        let mut changed = false;
        let mut cursor = b.module().children(root)?.next();
        while let Some(id) = cursor {
            if let Some(function) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            {
                changed |= process_function(b, function)?;
            }
            cursor = b.module().require(id)?.next();
        }
        if changed {
            eliminate_dead_code_from(b, root, IrDeadCodeEliminationOptions::default())?;
        }
        Ok(())
    })
}
