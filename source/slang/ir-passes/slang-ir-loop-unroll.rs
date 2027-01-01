// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-loop-unroll.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, InstPayload, IrBuilder, IrDiagnosticError, IrError, IrModule,
        UseId, UseSlot,
    },
    ir_clone::{IrCloneEnv, clone_inst},
    ir_dce::eliminate_dead_code_from,
    ir_dominators::{get_postorder, get_reverse_postorder},
    ir_insts_info::IrOp,
    ir_peephole::{PeepholeTarget, simplify_uses_in_builder},
    ir_simplify_cfg::{CfgSimplificationOptions, simplify_cfg_in_builder},
    ir_util::{
        collect_blocks_in_function_loop_region, get_block, move_params_in_builder,
        set_insert_after_ordinary_inst, sort_blocks_in_builder, try_get_constant_int_lit,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::HashSet;

const MAX_ATTEMPTS: i64 = 4096;

fn operand(m: &IrModule, id: InstId, index: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(index)
}
fn set(b: &mut IrBuilder<'_>, id: InstId, index: u32, value: InstId) -> Result<(), IrError> {
    b.set_use_exact(
        UseId {
            user: id,
            slot: UseSlot::Operand(index),
        },
        Some(value),
    )
}
fn before(b: &mut IrBuilder<'_>, id: InstId) -> Result<InstId, IrError> {
    b.set_insert_location(InsertLocation::Before(id));
    let block = b.create_block()?;
    b.insert_with_undo(block, InsertLocation::Before(id))?;
    Ok(block)
}

fn budget(m: &IrModule, id: InstId) -> Result<Option<(InstId, Option<i64>)>, IrError> {
    let Some(decor) = m.find_decoration(id, IrOp::ForceUnrollDecoration)? else {
        return Ok(None);
    };
    Ok(Some((
        decor,
        try_get_constant_int_lit(m, m.require(decor)?.checked_operand(0)?)?,
    )))
}

fn set_budget(b: &mut IrBuilder<'_>, decor: InstId, count: i64) -> Result<(), IrError> {
    let value = b.get_default_int_value(count)?;
    set(b, decor, 0, value)
}

fn normalize(b: &mut IrBuilder<'_>, loops: &[InstId]) -> Result<(), IrError> {
    for &id in loops {
        if let Some((decor, count)) = budget(b.module(), id)? {
            // One extra peel is needed to observe the terminating test.
            let attempts = match count {
                None | Some(0) => MAX_ATTEMPTS,
                Some(n) => (n.clamp(0, MAX_ATTEMPTS) + 1).min(MAX_ATTEMPTS),
            };
            set_budget(b, decor, attempts)?;
        }
    }
    Ok(())
}

fn successors(m: &IrModule, block: InstId) -> Result<Vec<InstId>, IrError> {
    m.block_successors(block)?
        .map(|id| id.ok_or(IrError::InvalidControlFlow))
        .collect()
}

fn remove_blocks(
    b: &mut IrBuilder<'_>,
    blocks: &[InstId],
    unreachable: InstId,
    deferred: &mut Vec<InstId>,
) -> Result<(), IrError> {
    for &block in blocks {
        b.replace_uses(block, unreachable)?;
        b.detach_mapped_subtree(block, deferred)?;
    }
    Ok(())
}

fn discard_dead(
    b: &mut IrBuilder<'_>,
    blocks: &mut Vec<InstId>,
    unreachable: InstId,
    deferred: &mut Vec<InstId>,
) -> Result<bool, IrError> {
    let Some(&entry) = blocks.first() else {
        return Ok(false);
    };
    let mut work = vec![entry];
    let mut live = HashSet::new();
    while let Some(block) = work.pop() {
        if live.insert(block) {
            work.extend(successors(b.module(), block)?);
        }
    }
    let dead = blocks
        .iter()
        .copied()
        .filter(|block| !live.contains(block))
        .collect::<Vec<_>>();
    if dead.is_empty() {
        return Ok(false);
    }
    remove_blocks(b, &dead, unreachable, deferred)?;
    blocks.retain(|block| live.contains(block));
    Ok(true)
}

fn selected_target(m: &IrModule, term: InstId) -> Result<Option<InstId>, IrError> {
    let node = m.require(term)?;
    if !matches!(
        node.op(),
        IrOp::IfElse | IrOp::ConditionalBranch | IrOp::Switch
    ) {
        return Ok(None);
    }
    let Some(value) = m.match_id_through_attributed_type(node.checked_operand(0)?, |op| {
        op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
    })?
    else {
        return Ok(None);
    };
    if node.op() == IrOp::Switch {
        // This pass tests literal identity and leaves unmatched defaults to
        // later simplification.
        for i in (4..node.operand_count() as usize).step_by(2) {
            if node.checked_operand(i - 1)? == Some(value) {
                return node.checked_operand(i);
            }
        }
        return Ok(None);
    }
    let nonzero = match m.require(value)?.payload() {
        InstPayload::Integer(bits) | InstPayload::Float(bits) => *bits != 0,
        InstPayload::Pointer(ptr) => *ptr != 0,
        _ => return Err(IrError::InvalidPayload),
    };
    node.checked_operand(if nonzero { 1 } else { 2 })
}

fn fold_iteration(
    b: &mut IrBuilder<'_>,
    target: Option<PeepholeTarget>,
    blocks: &mut Vec<InstId>,
    next: InstId,
    unreachable: InstId,
    deferred: &mut Vec<InstId>,
) -> Result<(), IrError> {
    loop {
        for &block in blocks.iter().chain([&next]) {
            // The native child iterator reads the next link after folding.
            // Removing the current instruction ends this block's current sweep.
            let mut current = b.module().children(block)?.next();
            while let Some(child) = current {
                b.with_fresh_context(|b| {
                    simplify_uses_in_builder(b, target, child, Some(deferred))
                })?;
                current = b.module().inst(child).and_then(|node| node.next());
            }
        }
        for &block in blocks.iter() {
            if let Some(term) = b.module().block_terminator(block)?
                && let Some(dest) = selected_target(b.module(), term)?
            {
                b.with_insert_location(InsertLocation::Before(term), |b| b.emit_branch(dest, &[]))?;
                b.detach_mapped_subtree(term, deferred)?;
            }
        }
        if !discard_dead(b, blocks, unreachable, deferred)? {
            return Ok(());
        }
    }
}

fn spill_induction_params(
    b: &mut IrBuilder<'_>,
    id: InstId,
    blocks: &[InstId],
) -> Result<(), IrError> {
    let region = blocks.iter().copied().collect::<HashSet<_>>();
    let header = operand(b.module(), id, 0)?;
    let params = b.module().block_params(header)?.collect::<Vec<_>>();
    for param in params {
        let m = b.module();
        let mut outside = Vec::new();
        for edge in m.uses(param)? {
            if !get_block(m, Some(edge.user))?.is_some_and(|block| region.contains(&block)) {
                outside.push(edge);
            }
        }
        if outside.is_empty() {
            continue;
        }
        let ty = m.data_type(param)?.ok_or(IrError::InvalidOperand)?;
        let hint = m.name_hint(param)?.map(<[u8]>::to_vec);
        b.set_insert_location(InsertLocation::Before(id));
        let var = b.emit_var(ty, None)?;
        if let Some(name) = hint {
            b.add_name_hint_decoration(var, &name)?;
        }
        set_insert_after_ordinary_inst(b, param)?;
        b.emit_store(var, param)?;
        for edge in outside {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let load = b.emit_load_as(Some(ty), var)?;
            b.replace_operand(edge, Some(load))?;
        }
    }
    Ok(())
}

fn is_test(m: &IrModule, block: InstId) -> Result<bool, IrError> {
    Ok(
        m.match_through_attributed_type(m.block_terminator(block)?, |op| {
            matches!(
                op.main_op(),
                IrOp::IfElse | IrOp::ConditionalBranch | IrOp::Switch
            )
        })?
        .is_some(),
    )
}

fn exit_tests(
    m: &IrModule,
    blocks: &[InstId],
    next: InstId,
    exit: InstId,
) -> Result<Vec<InstId>, IrError> {
    // Compute reachability within this iteration only. An inner loop's
    // condition need not become constant to unroll the enclosing loop.
    let region = blocks.iter().copied().collect::<HashSet<_>>();
    let can_reach = |dest| -> Result<HashSet<InstId>, IrError> {
        let mut reached = HashSet::new();
        loop {
            let size = reached.len();
            for &block in blocks {
                if reached.contains(&block) {
                    continue;
                }
                if successors(m, block)?.iter().any(|&succ| {
                    succ == dest || (region.contains(&succ) && reached.contains(&succ))
                }) {
                    reached.insert(block);
                }
            }
            if reached.len() == size {
                return Ok(reached);
            }
        }
    };
    let continues = can_reach(next)?;
    let exits = can_reach(exit)?;
    let mut result = Vec::new();
    for &block in blocks {
        if !is_test(m, block)? {
            continue;
        }
        let mut has_next = false;
        let mut exit_only = false;
        for succ in successors(m, block)? {
            if succ == next || continues.contains(&succ) {
                has_next = true;
            } else if succ == exit || exits.contains(&succ) {
                exit_only = true;
            }
        }
        if has_next && exit_only {
            result.push(block);
        }
    }
    Ok(result)
}

fn clone_params(
    b: &mut IrBuilder<'_>,
    from: InstId,
    into: InstId,
) -> Result<Vec<Option<InstId>>, IrError> {
    let mut env = IrCloneEnv::default();
    b.set_insert_location(InsertLocation::AtEnd(into));
    let params = b.module().block_params(from)?.collect::<Vec<_>>();
    params
        .into_iter()
        .map(|param| clone_inst(&mut env, b, param))
        .collect()
}

fn redirect_external_uses(
    b: &mut IrBuilder<'_>,
    blocks: &[InstId],
    env: &IrCloneEnv<'_>,
) -> Result<(), IrError> {
    let region = blocks.iter().copied().collect::<HashSet<_>>();
    for &block in blocks {
        let children = b.module().children(block)?.collect::<Vec<_>>();
        for child in children {
            let Some(new) = env.local_mapping(child) else {
                continue;
            };
            let edges = b.module().uses(child)?.collect::<Vec<_>>();
            for edge in edges {
                let m = b.module();
                let parent = m
                    .match_id_through_attributed_type(m.require(edge.user)?.parent(), |op| {
                        op.main_op() == IrOp::Block
                    })?;
                if !parent.is_some_and(|p| region.contains(&p)) {
                    b.set_use_exact(edge, new)?;
                }
            }
        }
    }
    Ok(())
}

fn unroll(
    b: &mut IrBuilder<'_>,
    target: Option<PeepholeTarget>,
    mut id: InstId,
    blocks: &[InstId],
    defer: bool,
) -> Result<bool, IrError> {
    let exit = operand(b.module(), id, 1)?;
    if blocks.is_empty() {
        b.set_insert_location(InsertLocation::Before(id));
        b.emit_branch(exit, &[])?;
        b.retire_siblings(&[id])?;
        return Ok(true);
    }
    let Some((_, budget_left)) = budget(b.module(), id)? else {
        return Ok(true);
    };
    let attempts = budget_left.unwrap_or(MAX_ATTEMPTS);
    if attempts < 0 {
        return Ok(true);
    }
    spill_induction_params(b, id, blocks)?;
    let header = operand(b.module(), id, 0)?;
    if operand(b.module(), id, 2)? != header {
        return Err(IrError::InvalidControlFlow);
    }
    let entry = b
        .module()
        .require(id)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    let func = b
        .module()
        .require(entry)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    let unreachable = b.create_block()?;
    b.set_insert_location(InsertLocation::AtEnd(unreachable));
    b.emit_unreachable()?;
    b.insert_with_undo(unreachable, InsertLocation::AtEnd(func))?;
    let outer = before(b, header)?;
    let exit_bridge = before(b, exit)?;
    let params = clone_params(b, exit, exit_bridge)?;
    b.replace_uses(exit, exit_bridge)?;
    b.emit_branch(exit, &params)?;
    b.set_insert_location(InsertLocation::Before(id));
    b.emit_loop(outer, exit, outer, &[])?;
    b.insert_with_undo(id, InsertLocation::AtEnd(outer))?;

    for attempt in 0..attempts {
        let mut env = IrCloneEnv::default();
        let first = before(b, header)?;
        let next = before(b, header)?;
        let m = b.module();
        let mut incoming = m.branch_arguments(id)?.collect::<Vec<_>>().into_iter();
        for param in m.block_params(header)? {
            env.set_replacement(param, incoming.next().ok_or(IrError::InvalidControlFlow)?);
        }
        env.set_replacement(exit_bridge, Some(exit));
        env.set_replacement(header, Some(next));
        b.set_insert_location(InsertLocation::Before(id));
        b.emit_loop(first, next, first, &[])?;
        let params = clone_params(b, header, next)?;
        let residual = b.emit_loop(header, exit_bridge, header, &params)?;
        b.set_inst_source_loc(residual, b.module().require(id)?.source_loc)?;
        b.transfer_decorations(id, residual)?;
        b.retire_siblings(&[id])?;
        if let Some((decor, _)) = budget(b.module(), residual)? {
            set_budget(b, decor, attempts - attempt - 1)?;
        }
        id = residual;

        // Create the whole region before cloning its instructions. A jump
        // back to the old header now enters the remaining iterations.
        let mut copies = Vec::new();
        for &block in blocks {
            let copy = before(b, next)?;
            if env.local_mapping(block).is_none() {
                env.set_replacement(block, Some(copy));
            }
            copies.push(copy);
        }
        for (&block, &copy) in blocks.iter().zip(&copies) {
            b.set_insert_location(InsertLocation::AtEnd(copy));
            let children = b.module().children(block)?.collect::<Vec<_>>();
            for child in children {
                clone_inst(&mut env, b, child)?;
            }
        }
        b.set_insert_location(InsertLocation::AtEnd(first));
        b.emit_branch(copies[0], &[])?;
        if b.module().block_params(copies[0])?.next().is_some() {
            return Err(IrError::InvalidControlFlow);
        }

        let tests = if defer {
            exit_tests(b.module(), &copies, next, exit)?
        } else {
            Vec::new()
        };
        // The final clone can be observed outside the loop even if folding
        // removes the block that defined it. Keep its identity until redirect.
        let mut deferred = Vec::new();
        fold_iteration(b, target, &mut copies, next, unreachable, &mut deferred)?;
        let mut has_next = false;
        for &copy in &copies {
            if b.module()
                .block_successors(copy)?
                .any(|succ| succ == Some(next))
            {
                has_next = true;
                break;
            }
        }
        if !has_next {
            redirect_external_uses(b, blocks, &env)?;
            remove_blocks(b, blocks, unreachable, &mut deferred)?;
            let contents = b
                .module()
                .decorations_and_children(next)?
                .collect::<Vec<_>>();
            for child in contents {
                b.detach_dead_subtree(child, &mut deferred)?;
            }
            b.retire_deferred(deferred)?;
            b.set_insert_location(InsertLocation::AtEnd(next));
            b.emit_unreachable()?;
            return Ok(true);
        }
        b.retire_deferred(deferred)?;
        if !tests.is_empty() {
            let surviving = copies.iter().copied().collect::<HashSet<_>>();
            let mut resolved = false;
            for block in tests {
                if !surviving.contains(&block) || !is_test(b.module(), block)? {
                    resolved = true;
                    break;
                }
            }
            if !resolved {
                break;
            }
        }
    }
    Ok(false)
}

fn loops(
    m: &IrModule,
    func: InstId,
    outer_first: bool,
    forced: bool,
) -> Result<Vec<InstId>, IrError> {
    let order = if outer_first {
        get_reverse_postorder(m, func)?
    } else {
        get_postorder(m, func)?
    };
    let mut found = Vec::new();
    for block in order {
        if let Some(id) = m.match_id_through_attributed_type(m.block_terminator(block)?, |op| {
            op.main_op() == IrOp::Loop
        })? {
            let include = if forced {
                m.find_decoration(id, IrOp::ForceUnrollDecoration)?
                    .is_some()
            } else {
                m.require(id)?.checked_operand(2)? != m.require(id)?.checked_operand(0)?
            };
            if include {
                found.push(id);
            }
        }
    }
    Ok(found)
}

fn eliminate_continue(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let loop_node = m.require(id)?;
    let header = loop_node.required_operand(0)?;
    let cont = loop_node.required_operand(2)?;
    if header == cont {
        return Ok(());
    }
    if m.uses(cont)?.nth(1).is_none() {
        set(b, id, 2, header)?;
        let mut deferred = Vec::new();
        b.detach_dead_subtree(cont, &mut deferred)?;
        return b.retire_deferred(deferred);
    }
    let loc = loop_node.source_loc;
    b.with_fresh_context(|b| {
        b.with_source_loc(loc, |b| {
            let inner = before(b, header)?;
            let inner_exit = before(b, cont)?;
            set(b, id, 0, inner)?;
            set(b, id, 2, inner)?;
            b.replace_uses(header, inner)?;
            move_params_in_builder(b, inner, header)?;
            b.set_insert_location(InsertLocation::AtEnd(inner));
            b.emit_loop(header, inner_exit, header, &[])?;
            b.replace_uses(cont, inner_exit)?;
            b.set_insert_location(InsertLocation::AtEnd(inner_exit));
            move_params_in_builder(b, inner_exit, cont)?;
            b.emit_branch(cont, &[])?;
            if let Some(decor) = b
                .module()
                .find_decoration(id, IrOp::LoopMaxItersDecoration)?
            {
                let count = try_get_constant_int_lit(
                    b.module(),
                    b.module().require(decor)?.checked_operand(0)?,
                )?
                .ok_or(IrError::InvalidOperand)?;
                b.retire_siblings(&[decor])?;
                let value = b.get_default_int_value(count.wrapping_add(1))?;
                b.add_decoration(id, IrOp::LoopMaxItersDecoration, &[Some(value)])?;
            }
            Ok(())
        })
    })
}

pub fn eliminate_continue_blocks(module: &mut IrModule, id: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| eliminate_continue(b, id))
}

pub fn eliminate_continue_blocks_in_func(
    module: &mut IrModule,
    func: InstId,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| eliminate_continue_blocks_in_builder(b, func))
}

pub(crate) fn eliminate_continue_blocks_in_builder(
    b: &mut IrBuilder<'_>,
    func: InstId,
) -> Result<(), IrError> {
    for id in loops(b.module(), func, false, false)? {
        eliminate_continue(b, id)?;
    }
    Ok(())
}

struct Pass<'a, 'b> {
    target: Option<PeepholeTarget>,
    sink: Option<&'a mut DiagnosticSink>,
    changed: Option<&'b mut bool>,
}

impl Pass<'_, '_> {
    fn attempt(
        &mut self,
        b: &mut IrBuilder<'_>,
        func: InstId,
        id: InstId,
        defer: bool,
    ) -> Result<bool, IrDiagnosticError> {
        eliminate_continue(b, id)?;
        let blocks = collect_blocks_in_function_loop_region(b.module(), func, id)?.blocks;
        let loc = b.module().require(id)?.source_loc;
        if !b.with_fresh_context(|b| unroll(b, self.target, id, &blocks, defer))? {
            if !defer && let Some(sink) = self.sink.as_deref_mut() {
                emit_generated(
                    sink,
                    b"cannotUnrollLoop",
                    &[("location", DiagnosticValue::Location(loc))],
                )?;
            }
            return Ok(false);
        }
        if let Some(changed) = self.changed.as_deref_mut() {
            *changed = true;
        }
        b.with_fresh_context(|b| {
            simplify_cfg_in_builder(b, func, CfgSimplificationOptions::default())
        })?;
        b.with_fresh_context(|b| eliminate_dead_code_from(b, func, Default::default()))?;
        Ok(true)
    }

    fn function(&mut self, b: &mut IrBuilder<'_>, func: InstId) -> Result<bool, IrDiagnosticError> {
        let inner_first = loops(b.module(), func, false, true)?;
        if inner_first.is_empty() {
            return Ok(true);
        }
        normalize(b, &inner_first)?;
        // Inner loops can depend on the enclosing induction variable.
        // Defer their diagnostic until peeling the outer loop specializes it.
        for id in inner_first {
            if b.module().inst(id).and_then(|node| node.parent()).is_some() {
                self.attempt(b, func, id, true)?;
            }
        }
        loop {
            let Some(id) = loops(b.module(), func, true, true)?
                .into_iter()
                .find(|&id| b.module().inst(id).and_then(|node| node.parent()).is_some())
            else {
                break;
            };
            if !self.attempt(b, func, id, false)? {
                return Ok(false);
            }
        }
        sort_blocks_in_builder(b, func)?;
        Ok(true)
    }
}

pub fn unroll_loops_in_func(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    func: InstId,
    sink: Option<&mut DiagnosticSink>,
    changed: Option<&mut bool>,
) -> Result<bool, IrDiagnosticError> {
    let mut pass = Pass {
        target,
        sink,
        changed,
    };
    IrBuilder::new(module).transact_result(|b| pass.function(b, func))
}

pub fn unroll_loops_in_module(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    sink: Option<&mut DiagnosticSink>,
    changed: Option<&mut bool>,
) -> Result<bool, IrDiagnosticError> {
    let _profile = crate::performance_profiler::PerformanceProfilerFuncRAIIContext::new(
        c"unrollLoopsInModule",
    );
    let mut pass = Pass {
        target,
        sink,
        changed,
    };
    IrBuilder::new(module).transact_result(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for id in globals {
            let m = b.module();
            if m.inst(id).is_none()
                || m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
                    .is_some()
            {
                continue;
            }
            if let Some(func) = m.match_id_through_attributed_type(Some(id), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })? && !pass.function(b, func)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    })
}
