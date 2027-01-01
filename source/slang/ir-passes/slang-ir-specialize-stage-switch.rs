// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-stage-switch.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_call_graph::{EntryPointReferenceGraph, build_entry_point_reference_graph},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    profile::Stage,
};
use indexmap::{IndexMap, IndexSet};

type Copies = IndexMap<InstId, IndexMap<Stage, InstId>>;

fn discover(m: &IrModule) -> Result<IndexSet<InstId>, IrError> {
    let mut functions = IndexSet::new();
    let mut work = std::collections::VecDeque::new();
    for global in m.children(m.root())? {
        let Some(func) = m.match_id_through_attributed_type(Some(global), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })?
        else {
            continue;
        };
        for block in m.children(func)? {
            if m.children(block)?
                .any(|id| m.inst(id).unwrap().op() == IrOp::GetCurrentStage)
            {
                functions.insert(func);
                work.push_back(global);
                break;
            }
        }
    }
    // Propagate through callers, including cycles, before cloning any code.
    while let Some(callee) = work.pop_front() {
        for edge in m.uses(callee)? {
            if m.require(edge.user)?.op() == IrOp::Call
                && let Some(caller) = m.parent_func(edge.user)?
                && functions.insert(caller)
            {
                work.push_back(caller);
            }
        }
    }
    Ok(functions)
}

fn entry_stage(m: &IrModule, func: InstId) -> Result<Option<Stage>, IrError> {
    if let Some(profile) = m.entry_point_profile(func)? {
        return Ok(Some(profile.stage()));
    }
    Ok(
        m.find_decoration_matching(func, |op| op.main_op() == IrOp::CudaKernelDecoration)?
            .map(|_| Stage::Compute),
    )
}

fn specialize(
    b: &mut IrBuilder<'_>,
    func: InstId,
    stage: Stage,
    copies: &Copies,
) -> Result<(), IrError> {
    let m = b.module();
    let mut edits = Vec::new();
    for block in m.children(func)? {
        for id in m.children(block)? {
            if matches!(m.require(id)?.op(), IrOp::GetCurrentStage | IrOp::Call) {
                edits.push(id);
            }
        }
    }
    let mut literal = None;
    for id in edits {
        b.set_insert_location(InsertLocation::Before(id));
        let inst = b.module().require(id)?;
        if inst.op() == IrOp::GetCurrentStage {
            let value = match literal {
                Some(value) => value,
                None => {
                    let value = b.get_default_int_value(i64::from(stage.raw()))?;
                    literal = Some(value);
                    value
                }
            };
            b.replace_uses(id, value)?;
            b.retire_siblings(&[id])?;
        } else if let Some(callee) = inst.operand(0)
            && let Some(&copy) = copies
                .get(&callee)
                .and_then(|variants| variants.get(&stage))
        {
            b.replace_operand(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(0),
                },
                Some(copy),
            )?;
        }
    }
    Ok(())
}

/// Specialize shared helpers once per reachable stage. Populate the entire map
/// before rewriting calls so mutually recursive copies can refer to each other.
pub fn specialize_stage_switch(module: &mut IrModule) -> Result<(), IrError> {
    let mut graph = EntryPointReferenceGraph::new();
    build_entry_point_reference_graph(&mut graph, module)?;
    let functions = discover(module)?;
    IrBuilder::new(module).transact(|b| {
        let mut copies = Copies::new();
        for &func in &functions {
            let Some(entries) = graph.get(&func) else {
                continue;
            };
            if entry_stage(b.module(), func)?.is_some() {
                continue;
            }
            let variants = copies.entry(func).or_default();
            for &entry in entries {
                let Some(stage) = entry_stage(b.module(), entry)? else {
                    continue;
                };
                if variants.contains_key(&stage) {
                    continue;
                }
                b.set_insert_location(InsertLocation::Before(func));
                let copy = clone_inst(&mut IrCloneEnv::default(), b, func)?
                    .ok_or(IrError::InvalidInstruction)?;
                variants.insert(stage, copy);
            }
        }
        for func in functions {
            if let Some(stage) = entry_stage(b.module(), func)? {
                specialize(b, func, stage, &copies)?;
            } else if let Some(variants) = copies.get(&func) {
                for (&stage, &copy) in variants {
                    specialize(b, copy, stage, &copies)?;
                }
            }
        }
        let mut deferred = Vec::new();
        for &original in copies.keys() {
            b.detach_dead_subtree(original, &mut deferred)?;
        }
        b.retire_deferred(deferred)
    })
}
