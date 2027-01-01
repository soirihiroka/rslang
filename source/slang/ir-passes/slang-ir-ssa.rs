// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-ssa.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_clone::{IrCloneEnv, clone_decoration_from, clone_inst},
    ir_insts_info::IrOp,
    ir_util::{get_block, hoist_asm_in_builder},
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

/// The use slot, not just the target, identifies an edge when several cases
/// of a switch branch to the same block.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IrEdge(pub UseId);

impl IrEdge {
    pub fn predecessor(self, m: &IrModule) -> Result<InstId, IrError> {
        m.match_id_through_attributed_type(m.require(self.0.user)?.parent(), |op| {
            op.main_op() == IrOp::Block
        })?
        .ok_or(IrError::InvalidControlFlow)
    }
    pub fn successor(self, m: &IrModule) -> Result<InstId, IrError> {
        m.match_id_through_attributed_type(m.used_value(self.0)?, |op| op.main_op() == IrOp::Block)?
            .ok_or(IrError::InvalidControlFlow)
    }
    pub fn is_critical(self, m: &IrModule) -> Result<bool, IrError> {
        let pred = self.predecessor(m)?;
        let succ = self.successor(m)?;
        if m.block_successors(pred)?.len() <= 1 {
            return Ok(false);
        }
        for other in m.block_predecessors(succ)? {
            if other? != Some(pred) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl IrBuilder<'_> {
    pub fn insert_block_along_edge(
        &mut self,
        edge: IrEdge,
        copy_debug_line: bool,
    ) -> Result<(), IrError> {
        self.transact(|b| {
            b.with_fresh_context(|b| {
                let succ = edge.successor(b.module())?;
                b.set_insert_location(InsertLocation::Before(succ));
                let block = b.create_block()?;
                b.set_use_exact(edge.0, Some(block))?;
                b.set_insert_location(InsertLocation::AtEnd(block));
                if copy_debug_line {
                    let mut line = None;
                    for id in b.module().children(succ)? {
                        line = b
                            .module()
                            .match_id_through_attributed_type(Some(id), |op| {
                                op.main_op() == IrOp::DebugLine
                            })?;
                        if line.is_some() {
                            break;
                        }
                    }
                    if let Some(line) = line {
                        clone_inst(&mut IrCloneEnv::default(), b, line)?;
                    }
                }
                b.emit_branch(succ, &[])?;
                b.insert_with_undo(block, InsertLocation::Before(succ))
            })
        })
    }
}

fn split_critical_edges(b: &mut IrBuilder<'_>, code: InstId) -> Result<(), IrError> {
    let m = b.module();
    let mut critical = Vec::new();
    for pred in m.children(code)? {
        let edges = m.successor_edges(pred)?;
        if edges.len() <= 1 {
            continue;
        }
        for edge in edges.map(IrEdge) {
            if edge.is_critical(m)? {
                critical.push(edge);
            }
        }
    }
    for edge in critical {
        b.insert_block_along_edge(edge, true)?;
    }
    Ok(())
}

fn case_variables(
    m: &IrModule,
    start: InstId,
    end: Option<InstId>,
    next: Option<InstId>,
    kind: IrOp,
    vars: &mut HashSet<InstId>,
) -> Result<(), IrError> {
    let mut visited = HashSet::new();
    let mut work = vec![start];
    while let Some(block) = work.pop() {
        if Some(block) == end || Some(block) == next || !visited.insert(block) {
            continue;
        }
        for id in m.children(block)? {
            if let Some(inst) =
                m.match_through_attributed_type(Some(id), |op| op.main_op() == kind)?
                && let Some(var) = m
                    .match_id_through_attributed_type(inst.checked_operand(0)?, |op| {
                        op.main_op() == IrOp::Var
                    })?
            {
                vars.insert(var);
            }
        }
        work.extend(m.block_successors(block)?.flatten());
    }
    Ok(())
}

fn fall_through(
    m: &IrModule,
    start: InstId,
    end: Option<InstId>,
    labels: &IndexSet<InstId>,
) -> Result<Option<InstId>, IrError> {
    let mut visited = HashSet::new();
    let mut work = vec![start];
    while let Some(block) = work.pop() {
        if Some(block) == end || !visited.insert(block) {
            continue;
        }
        if block != start && labels.contains(&block) {
            return Ok(Some(block));
        }
        let Some(term) = m.block_terminator(block)? else {
            continue;
        };
        let inst = m.require(term)?;
        match inst.op() {
            IrOp::UnconditionalBranch => {
                if let Some(target) = inst.checked_operand(0)? {
                    if labels.contains(&target) {
                        return Ok(Some(target));
                    }
                    work.push(target);
                }
            }
            IrOp::ConditionalBranch | IrOp::IfElse => {
                work.extend(inst.checked_operand(2)?);
                work.extend(inst.checked_operand(1)?);
            }
            IrOp::Loop | IrOp::Switch => work.extend(inst.checked_operand(1)?),
            _ => {}
        }
    }
    Ok(None)
}

fn switch_variables(m: &IrModule, code: InstId) -> Result<HashSet<InstId>, IrError> {
    let mut protected = HashSet::new();
    for block in m.children(code)? {
        let Some(switch) = m.match_through_attributed_type(m.block_terminator(block)?, |op| {
            op.main_op() == IrOp::Switch
        })?
        else {
            continue;
        };
        let end = switch.checked_operand(1)?;
        let default = switch.checked_operand(2)?;
        let mut labels = switch
            .operands()
            .skip(4)
            .step_by(2)
            .flatten()
            .collect::<IndexSet<_>>();
        if default != end {
            labels.extend(default);
        }
        for &label in &labels {
            if Some(label) == end {
                continue;
            }
            let Some(first) = fall_through(m, label, end, &labels)? else {
                continue;
            };
            let mut stored = HashSet::new();
            case_variables(m, label, end, Some(first), IrOp::Store, &mut stored)?;
            if stored.is_empty() {
                continue;
            }
            let mut loaded = HashSet::new();
            let mut seen = HashSet::new();
            let mut next = Some(first);
            while let Some(target) = next {
                if !seen.insert(target) {
                    break;
                }
                case_variables(m, target, end, None, IrOp::Load, &mut loaded)?;
                next = fall_through(m, target, end, &labels)?;
            }
            protected.extend(stored.intersection(&loaded).copied());
        }
    }
    Ok(protected)
}

fn promotable(m: &IrModule, var: InstId, known: &HashSet<InstId>) -> Result<bool, IrError> {
    let mut work = vec![var];
    let mut visited = HashSet::new();
    while let Some(ptr) = work.pop() {
        if !visited.insert(ptr) {
            continue;
        }
        for edge in m.uses(ptr)? {
            let base = edge.slot == UseSlot::Operand(0);
            match m.require(edge.user)?.op() {
                IrOp::Load => {}
                IrOp::Store if ptr == var && base => {}
                IrOp::DebugDeclare if edge.slot == UseSlot::Operand(1) => {}
                IrOp::GetElementPtr | IrOp::FieldAddress if base => work.push(edge.user),
                _ => return Ok(false),
            }
            if ptr == var
                && get_block(m, Some(edge.user))?.is_none_or(|block| !known.contains(&block))
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn relevant_decorations(b: &mut IrBuilder<'_>, var: InstId, value: InstId) -> Result<(), IrError> {
    let decorations = b.module().decorations(var)?.collect::<Vec<_>>();
    for decoration in decorations {
        let m = b.module();
        let op = m.require(decoration)?.op();
        if !matches!(op, IrOp::PreciseDecoration | IrOp::NameHintDecoration)
            || m.find_decoration(value, op)?.is_some()
        {
            continue;
        }
        if op == IrOp::NameHintDecoration
            && m.find_decoration_matching(value, |op| {
                op.is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
            })?
            .is_some()
        {
            continue;
        }
        clone_decoration_from(None, None, b, decoration, value)?;
    }
    Ok(())
}

fn value_type(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    let raw = m.data_type(id)?.ok_or(IrError::InvalidOperand)?;
    let var = m.require(id)?.op() == IrOp::Var;
    // Native cast<T> checks through attributes but keeps the original receiver.
    m.match_id_through_attributed_type(Some(raw), |op| {
        if var {
            op == IrOp::PtrType
        } else {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        }
    })?
    .ok_or(IrError::InvalidOperand)?;
    m.require(raw)?.checked_operand(0)
}

fn predecessors(m: &IrModule, block: InstId) -> Result<Vec<InstId>, IrError> {
    m.block_predecessors(block)?
        .map(|pred| pred?.ok_or(IrError::InvalidControlFlow))
        .collect()
}

#[derive(Default)]
struct Block {
    values: HashMap<InstId, InstId>,
    anchor: Option<InstId>,
    filled: bool,
    sealed: bool,
    phis: Vec<InstId>,
    args: Vec<InstId>,
}

struct Phi {
    var: InstId,
    inputs: Vec<InstId>,
    replacement: Option<InstId>,
}

#[derive(Default)]
struct Construction {
    vars: IndexSet<InstId>,
    blocks: HashMap<InstId, Block>,
    phis: HashMap<InstId, Phi>,
    // Pending inputs are not physical operands of IRParam. Keep a reverse
    // index until the predecessor branches take ownership of those uses.
    users: HashMap<InstId, Vec<InstId>>,
    remove: Vec<InstId>,
}

impl Construction {
    fn block(&mut self, block: InstId) -> Result<&mut Block, IrError> {
        self.blocks
            .get_mut(&block)
            .ok_or(IrError::InvalidControlFlow)
    }

    fn access(
        &self,
        m: &IrModule,
        mut id: InstId,
    ) -> Result<Option<(InstId, Vec<InstId>)>, IrError> {
        let mut path = Vec::new();
        loop {
            let inst = m.require(id)?;
            match inst.op() {
                IrOp::Var if self.vars.contains(&id) => return Ok(Some((id, path))),
                IrOp::GetElementPtr | IrOp::FieldAddress => {
                    if path.contains(&id) {
                        return Err(IrError::CyclicDependency);
                    }
                    path.push(id);
                    id = inst.required_operand(0)?;
                }
                _ => return Ok(None),
            }
        }
    }

    fn extract(
        b: &mut IrBuilder<'_>,
        path: Vec<InstId>,
        mut value: InstId,
    ) -> Result<InstId, IrError> {
        for id in path.into_iter().rev() {
            let m = b.module();
            let ty = value_type(m, id)?;
            let inst = m.require(id)?;
            let key = inst.checked_operand(1)?;
            if inst.op() == IrOp::FieldAddress {
                let decorations = m.decorations(id)?.collect::<Vec<_>>();
                value = b.emit_field_extract_as(ty, value, key)?;
                for dec in decorations {
                    clone_decoration_from(None, None, b, dec, value)?;
                }
            } else {
                value = b.emit_element_extract_as(ty, value, key)?;
            }
        }
        Ok(value)
    }

    fn add_phi(
        &mut self,
        b: &mut IrBuilder<'_>,
        block: InstId,
        var: InstId,
    ) -> Result<InstId, IrError> {
        let mut ty = value_type(b.module(), var)?;
        if let Some(rate) = b.module().rate(var)? {
            ty = Some(b.with_fresh_context(|b| {
                b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
                b.get_rate_qualified_type(rate, ty)
            })?);
        }
        let id = b.with_fresh_context(|b| {
            b.set_insert_location(InsertLocation::AtEnd(block));
            b.emit_param(ty)
        })?;
        relevant_decorations(b, var, id)?;
        b.set_inst_source_loc(id, b.module().require(var)?.source_loc)?;
        self.phis.insert(
            id,
            Phi {
                var,
                inputs: Vec::new(),
                replacement: None,
            },
        );
        self.block(block)?.phis.push(id);
        Ok(id)
    }

    fn resolve(&self, mut value: InstId) -> InstId {
        while let Some(next) = self.phis.get(&value).and_then(|p| p.replacement) {
            value = next;
        }
        value
    }

    fn simplify_phi(&mut self, b: &mut IrBuilder<'_>, phi: InstId) -> Result<InstId, IrError> {
        let mut pending = vec![phi];
        while let Some(id) = pending.pop() {
            let info = &self.phis[&id];
            if info.replacement.is_some() {
                continue;
            }
            let mut values = info.inputs.iter().copied().filter(|&x| x != id);
            let Some(same) = values.next() else { continue };
            if values.any(|x| x != same) {
                continue;
            }
            b.replace_uses(id, same)?;
            b.retire_siblings(&[id])?;
            let info = self.phis.get_mut(&id).expect("known phi");
            info.replacement = Some(same);
            for input in info.inputs.drain(..) {
                if let Some(users) = self.users.get_mut(&input) {
                    users.retain(|&user| user != id);
                }
            }
            if let Some(users) = self.users.remove(&id) {
                for user in users {
                    let Some(other) = self.phis.get_mut(&user) else {
                        continue;
                    };
                    if other.replacement.is_some() {
                        continue;
                    }
                    for val in &mut other.inputs {
                        if *val == id {
                            *val = same;
                        }
                    }
                    self.users.entry(same).or_default().push(user);
                    pending.push(user);
                }
            }
        }
        Ok(self.resolve(phi))
    }

    fn fill_phi(
        &mut self,
        b: &mut IrBuilder<'_>,
        block: InstId,
        phi: InstId,
    ) -> Result<InstId, IrError> {
        let var = self.phis[&phi].var;
        let preds = predecessors(b.module(), block)?;
        let mut inputs = Vec::with_capacity(preds.len());
        for &pred in &preds {
            if preds.len() > 1 && b.module().block_successors(pred)?.len() != 1 {
                return Err(IrError::InvalidControlFlow);
            }
            inputs.push(self.read(b, pred, var)?);
        }
        for val in &mut inputs {
            *val = self.resolve(*val);
            self.users.entry(*val).or_default().push(phi);
        }
        self.phis.get_mut(&phi).expect("known phi").inputs = inputs;
        self.simplify_phi(b, phi)
    }

    fn seal(&mut self, b: &mut IrBuilder<'_>, block: InstId) -> Result<(), IrError> {
        if self.block(block)?.sealed {
            return Ok(());
        }
        for pred in predecessors(b.module(), block)? {
            if !self.block(pred)?.filled {
                return Ok(());
            }
        }
        let mut index = 0;
        while let Some(&phi) = self.block(block)?.phis.get(index) {
            self.fill_phi(b, block, phi)?;
            index += 1;
        }
        self.block(block)?.sealed = true;
        Ok(())
    }

    fn read(
        &mut self,
        b: &mut IrBuilder<'_>,
        mut block: InstId,
        var: InstId,
    ) -> Result<InstId, IrError> {
        let mut path = Vec::new();
        let value = loop {
            if let Some(&value) = self.block(block)?.values.get(&var) {
                break self.resolve(value);
            }
            if path.len() > self.blocks.len() {
                return Err(IrError::InvalidControlFlow);
            }
            path.push(block);
            let local = b.module().require(var)?.parent() == Some(block);
            if !local && !self.block(block)?.sealed {
                break self.add_phi(b, block, var)?;
            }
            let preds = if local {
                Vec::new()
            } else {
                predecessors(b.module(), block)?
            };
            let Some(&first) = preds.first() else {
                let ty = value_type(b.module(), var)?;
                let anchor = self
                    .block(block)?
                    .anchor
                    .ok_or(IrError::InvalidControlFlow)?;
                let value = b.with_fresh_context(|b| {
                    b.set_insert_location(InsertLocation::Before(anchor));
                    b.emit_load_from_uninitialized_memory(ty)
                })?;
                relevant_decorations(b, var, value)?;
                break value;
            };
            if preds.iter().any(|&p| p != first) {
                let phi = self.add_phi(b, block, var)?;
                // Publish before walking the back edge so a recursive read
                // in the same block can close the cycle.
                self.block(block)?.values.insert(var, phi);
                break self.fill_phi(b, block, phi)?;
            }
            block = first;
        };
        for id in path {
            self.block(id)?.values.insert(var, value);
        }
        Ok(self.resolve(value))
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, block: InstId) -> Result<(), IrError> {
        hoist_asm_in_builder(b, block)?;
        self.seal(b, block)?;
        let children = b.module().children(block)?.collect::<Vec<_>>();
        for id in children {
            self.block(block)?.anchor = Some(id);
            b.set_insert_location(InsertLocation::Before(id));
            let m = b.module();
            let inst = m.require(id)?;
            match inst.op() {
                IrOp::Store => {
                    let ptr = inst.required_operand(0)?;
                    if self.vars.contains(&ptr) {
                        self.block(block)?
                            .values
                            .insert(ptr, inst.required_operand(1)?);
                        b.retire_siblings(&[id])?;
                    }
                }
                IrOp::Load => {
                    let ptr = inst.required_operand(0)?;
                    if let Some((var, path)) = self.access(m, ptr)? {
                        let value = self.read(b, block, var)?;
                        relevant_decorations(b, var, value)?;
                        let replacement = Self::extract(b, path, value)?;
                        b.replace_uses(id, replacement)?;
                        b.retire_siblings(&[id])?;
                    }
                }
                IrOp::DebugDeclare => {
                    if self.access(m, inst.required_operand(1)?)?.is_some() {
                        b.retire_siblings(&[id])?;
                    }
                }
                _ => {}
            }
        }
        let term = b
            .module()
            .block_terminator(block)?
            .ok_or(IrError::InvalidControlFlow)?;
        self.block(block)?.anchor = Some(term);
        self.block(block)?.filled = true;
        let successors = b.module().block_successors(block)?.collect::<Vec<_>>();
        for succ in successors {
            self.seal(b, succ.ok_or(IrError::InvalidControlFlow)?)?;
        }
        Ok(())
    }

    fn finalize(&mut self, b: &mut IrBuilder<'_>, blocks: &[InstId]) -> Result<(), IrError> {
        for &block in blocks {
            let live = self.blocks[&block]
                .phis
                .iter()
                .copied()
                .filter(|phi| self.phis[phi].replacement.is_none())
                .collect::<Vec<_>>();
            if live.is_empty() {
                continue;
            }
            for &phi in &live {
                b.insert_with_undo(phi, InsertLocation::Detached)?;
            }
            let first = b
                .module()
                .first_ordinary_inst(block)?
                .ok_or(IrError::InvalidControlFlow)?;
            let preds = predecessors(b.module(), block)?;
            for phi in live {
                b.insert_with_undo(phi, InsertLocation::Before(first))?;
                let inputs =
                    std::mem::take(&mut self.phis.get_mut(&phi).expect("known phi").inputs);
                if inputs.len() != preds.len() {
                    return Err(IrError::InvalidControlFlow);
                }
                for (&pred, arg) in preds.iter().zip(inputs) {
                    self.block(pred)?.args.push(arg);
                }
            }
        }
        for &block in blocks {
            let state = &self.blocks[&block];
            if !state.sealed || !state.filled {
                return Err(IrError::InvalidControlFlow);
            }
            if state.args.is_empty() {
                continue;
            }
            let old = state.anchor.ok_or(IrError::InvalidControlFlow)?;
            let inst = b.module().require(old)?;
            let mut args = inst.operands().collect::<Vec<_>>();
            args.extend(state.args.iter().copied().map(Some));
            let (op, ty, loc) = (inst.op(), inst.full_type(), inst.source_loc);
            b.set_insert_location(InsertLocation::AtEnd(block));
            let new = b.emit_inst(op, ty, &args)?;
            b.transfer_decorations(old, new)?;
            b.set_inst_source_loc(new, loc)?;
            b.retire_siblings(&[old])?;
        }
        self.remove.extend(self.vars.iter().copied());
        b.retire_siblings(&self.remove)
    }
}

pub(crate) fn construct_in_builder(b: &mut IrBuilder<'_>, code: InstId) -> Result<bool, IrError> {
    let protected = switch_variables(b.module(), code)?;
    split_critical_edges(b, code)?;
    let m = b.module();
    let blocks = m.children(code)?.collect::<Vec<_>>();
    let known = blocks.iter().copied().collect::<HashSet<_>>();
    let mut state = Construction::default();
    for &block in &blocks {
        for id in m.children(block)? {
            if m.require(id)?.op() == IrOp::Var
                && !protected.contains(&id)
                && promotable(m, id, &known)?
            {
                state.vars.insert(id);
            }
        }
    }
    // The native return value measures promotion, even if edges were split.
    if state.vars.is_empty() {
        return Ok(false);
    }
    for &block in &blocks {
        state.blocks.insert(
            block,
            Block {
                anchor: m.block_terminator(block)?,
                ..Block::default()
            },
        );
        for id in m.children(block)? {
            let inst = m.require(id)?;
            if matches!(inst.op(), IrOp::GetElementPtr | IrOp::FieldAddress)
                && state.access(m, inst.required_operand(0)?)?.is_some()
            {
                state.remove.push(id);
            }
        }
    }
    for &block in &blocks {
        state.process(b, block)?;
    }
    state.finalize(b, &blocks)?;
    Ok(true)
}

pub fn construct_ssa_for_code(module: &mut IrModule, code: InstId) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| construct_in_builder(b, code))
}

pub fn construct_ssa_for_inst(module: &mut IrModule, id: InstId) -> Result<bool, IrError> {
    if !matches!(module.require(id)?.op(), IrOp::Func | IrOp::GlobalVar) {
        return Ok(false);
    }
    construct_ssa_for_code(module, id)
}

pub fn construct_ssa(module: &mut IrModule) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        let mut changed = false;
        for id in globals {
            let m = b.module();
            let Some(inst) = m.inst(id) else { continue };
            let code = if inst.op() == IrOp::Generic {
                let Some(inner) = m.innermost_generic_return_value(Some(id))? else {
                    continue;
                };
                inner
            } else {
                id
            };
            if matches!(m.require(code)?.op(), IrOp::Func | IrOp::GlobalVar) {
                changed |= construct_in_builder(b, code)?;
            }
        }
        Ok(changed)
    })
}
