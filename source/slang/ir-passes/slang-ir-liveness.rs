// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-liveness.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum LivenessMode {
    Disabled,
    Enabled,
}

impl LivenessMode {
    pub fn is_enabled(self) -> bool {
        self != Self::Disabled
    }
}

fn functions(m: &IrModule) -> Result<Vec<InstId>, IrError> {
    let mut result = Vec::new();
    for child in m.children(m.root())? {
        if let Some(func) =
            m.match_id_through_attributed_type(Some(child), |op| op.main_op() == IrOp::Func)?
        {
            result.push(func);
        }
    }
    Ok(result)
}

/// Mark each local at its definition, before any subsequent hoisting.
pub fn add_variable_range_starts(m: &mut IrModule, mode: LivenessMode) -> Result<(), IrError> {
    if !mode.is_enabled() {
        return Ok(());
    }
    IrBuilder::new(m).transact(|b| {
        for func in functions(b.module())? {
            let mut locals = Vec::new();
            let m = b.module();
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if let Some(var) = m.match_id_through_attributed_type(Some(inst), |op| {
                        op.main_op() == IrOp::Var
                    })? {
                        locals.push(var);
                    }
                }
            }
            for var in locals {
                b.set_insert_location(InsertLocation::After(var));
                b.emit_live_range_start(var)?;
            }
        }
        Ok(())
    })
}

#[derive(Clone, Copy)]
struct Loop {
    target: InstId,
    exit: InstId,
}
struct Block {
    successors: Vec<InstId>,
    loop_info: Option<Loop>,
}
struct Graph {
    dom: DominatorTree,
    blocks: IndexMap<InstId, Block>,
}

impl Graph {
    fn new(m: &IrModule, func: InstId) -> Result<Self, IrError> {
        let dom = compute_dominator_tree(m, func)?.ok_or(IrError::InvalidInstruction)?;
        let mut blocks = IndexMap::new();
        for block in m.children(func)? {
            let term = m.require(
                m.block_terminator(block)?
                    .ok_or(IrError::InvalidInstruction)?,
            )?;
            let loop_info = if term.op() == IrOp::Loop {
                Some(Loop {
                    target: term.required_operand(0)?,
                    exit: term.required_operand(1)?,
                })
            } else {
                None
            };
            let successors = m
                .block_successors(block)?
                .map(|v| v.ok_or(IrError::InvalidOperand))
                .collect::<Result<_, _>>()?;
            blocks.insert(
                block,
                Block {
                    successors,
                    loop_info,
                },
            );
        }
        let graph = Self { dom, blocks };
        if cfg!(debug_assertions) {
            graph.check_loop_ownership()?;
        }
        Ok(graph)
    }

    // The ownership map is used solely to check structured control flow.
    // Skip nested loop bodies here. Their exit belongs to the outer loop.
    fn check_loop_ownership(&self) -> Result<(), IrError> {
        let mut owner = HashMap::new();
        for (&header, block) in &self.blocks {
            let Some(info) = block.loop_info else {
                continue;
            };
            let mut work = vec![info.target];
            while let Some(id) = work.pop() {
                if let Some(previous) = owner.insert(id, header) {
                    debug_assert_eq!(previous, header);
                    continue;
                }
                let current = self.blocks.get(&id).ok_or(IrError::InvalidInstruction)?;
                let next = match &current.loop_info {
                    Some(nested) => std::slice::from_ref(&nested.exit),
                    None => current.successors.as_slice(),
                };
                work.extend(
                    next.iter()
                        .copied()
                        .filter(|&dest| dest != info.exit && dest != info.target),
                );
            }
        }
        Ok(())
    }
}

struct Accesses {
    aliases: HashSet<InstId>,
    accesses: HashSet<InstId>,
}
impl Accesses {
    fn collect(m: &IrModule, root: InstId) -> Result<Self, IrError> {
        let mut aliases = HashSet::from([root]);
        let mut accesses = HashSet::new();
        let mut work = vec![root];
        while let Some(alias) = work.pop() {
            for edge in m.uses(alias)? {
                let id = edge.user;
                let node = m.require(id)?;
                if m.match_through_attributed_type(node.parent(), |op| op.main_op() == IrOp::Block)?
                    .is_none()
                {
                    continue;
                }
                match node.op() {
                    IrOp::GetElementPtr | IrOp::FieldAddress | IrOp::GetAddress => {
                        if node.checked_operand(0)? == Some(alias) && aliases.insert(id) {
                            work.push(id);
                        }
                    }
                    IrOp::Call => {
                        accesses.insert(id);
                    }
                    IrOp::Load | IrOp::Store if node.checked_operand(0)? == Some(alias) => {
                        accesses.insert(id);
                    }
                    _ => {}
                }
            }
        }
        Ok(Self { aliases, accesses })
    }

    fn return_access(&self, m: &IrModule, root: InstId, ret: InstId) -> Result<bool, IrError> {
        let Some(mut value) = m.require(ret)?.operands().next().flatten() else {
            return Ok(false);
        };
        let node = m.require(value)?;
        if matches!(
            node.op(),
            IrOp::CastIntToFloat
                | IrOp::CastFloatToInt
                | IrOp::IntCast
                | IrOp::FloatCast
                | IrOp::CastIntToPtr
                | IrOp::CastPtrToInt
                | IrOp::CastPtrToBool
                | IrOp::PtrCast
        ) {
            let Some(inner) = node.checked_operand(0)? else {
                return Ok(false);
            };
            value = inner;
        }
        if value == root {
            return Ok(true);
        }
        if let Some(load) =
            m.match_through_attributed_type(Some(value), |op| op.main_op() == IrOp::Load)?
        {
            return Ok(load
                .checked_operand(0)?
                .is_some_and(|ptr| self.aliases.contains(&ptr)));
        }
        Ok(false)
    }
}

// For each variable, preserve instruction order independently of alias and
// use-list order. Stores alone do not keep a range live.
struct Runs {
    root: InstId,
    definition: InstId,
    blocks: HashMap<InstId, Vec<InstId>>,
}
impl Runs {
    fn new(m: &IrModule, graph: &Graph, root: InstId, starts: &[InstId]) -> Result<Self, IrError> {
        let definition = m
            .require(root)?
            .parent()
            .ok_or(IrError::InvalidInstruction)?;
        let mut uses = Accesses::collect(m, root)?;
        uses.accesses.extend(starts);
        let mut blocks: HashMap<InstId, Vec<InstId>> = HashMap::new();
        for &inst in &uses.accesses {
            let parent = m
                .require(inst)?
                .parent()
                .ok_or(IrError::InvalidInstruction)?;
            blocks.entry(parent).or_default().push(inst);
        }
        for &block in graph.blocks.keys() {
            if let Some(run) = blocks.get_mut(&block)
                && run.len() > 1
            {
                *run = m
                    .children(block)?
                    .filter(|id| uses.accesses.contains(id))
                    .collect();
            }
            let term = m
                .block_terminator(block)?
                .ok_or(IrError::InvalidInstruction)?;
            if m.require(term)?.op() == IrOp::Return && uses.return_access(m, root, term)? {
                blocks.entry(block).or_default().push(term);
            }
        }
        Ok(Self {
            root,
            definition,
            blocks,
        })
    }
    fn get(&self, block: InstId) -> &[InstId] {
        self.blocks.get(&block).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ResultKind {
    Found,
    NotFound,
    Visiting,
    NotDominated,
}

struct Ends {
    emitted: Vec<InstId>,
}
impl Ends {
    fn insert(
        &mut self,
        b: &mut IrBuilder<'_>,
        root: InstId,
        at: InstId,
        after: bool,
    ) -> Result<(), IrError> {
        let m = b.module();
        let node = m.require(at)?;
        if after
            && node
                .op()
                .is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
        {
            return Ok(());
        }
        let mut next = if after { node.next() } else { Some(at) };
        while let Some(end) =
            m.match_through_attributed_type(next, |op| op.main_op() == IrOp::LiveRangeEnd)?
        {
            if end.checked_operand(0)? == Some(root) {
                return Ok(());
            }
            next = end.next();
        }
        b.set_insert_location(if after {
            InsertLocation::After(at)
        } else {
            InsertLocation::Before(at)
        });
        self.emitted.push(b.emit_live_range_end(root)?);
        Ok(())
    }

    fn at_entry(
        &mut self,
        b: &mut IrBuilder<'_>,
        root: InstId,
        block: InstId,
    ) -> Result<(), IrError> {
        let first = b
            .module()
            .first_ordinary_inst(block)?
            .ok_or(IrError::InvalidInstruction)?;
        self.insert(b, root, first, false)
    }

    fn complete(
        &mut self,
        b: &mut IrBuilder<'_>,
        root: InstId,
        run: &[InstId],
    ) -> Result<ResultKind, IrError> {
        for &inst in run.iter().rev() {
            if !matches!(
                b.module().require(inst)?.op(),
                IrOp::LiveRangeStart | IrOp::Store
            ) {
                self.insert(b, root, inst, true)?;
                return Ok(ResultKind::Found);
            }
        }
        Ok(ResultKind::NotFound)
    }

    // The stack mirrors a depth-first walk. A completed successor can be
    // promoted when a sibling path needs a later end. Keep the result seen by
    // each edge, even if the successor is promoted before its parent returns.
    fn trace(
        &mut self,
        b: &mut IrBuilder<'_>,
        graph: &Graph,
        runs: &Runs,
        start: InstId,
    ) -> Result<(), IrError> {
        use ResultKind::*;
        enum Task<'a> {
            Successor(InstId, Option<usize>),
            Process(InstId, &'a [InstId], Option<usize>),
            Finish(InstId, &'a [InstId]),
            Exit(InstId),
        }
        let root = runs.root;
        let start_block = b
            .module()
            .require(start)?
            .parent()
            .ok_or(IrError::InvalidInstruction)?;
        let run = runs.get(start_block);
        let pos = run
            .iter()
            .position(|&v| v == start)
            .ok_or(IrError::InvalidInstruction)?;
        let mut results = HashMap::from([(start_block, Visiting)]);
        let mut work = vec![Task::Process(start_block, &run[pos + 1..], None)];
        let mut returned = Vec::new();
        let mut loops: Vec<(Loop, Option<usize>)> = Vec::new();
        // A direct back edge can revisit the start while its prefix is still active.
        // A second visit would follow the identical edge indefinitely.
        let mut entered_prefix = false;
        while let Some(task) = work.pop() {
            match task {
                Task::Successor(block, scope) => {
                    let active = scope.map(|i| loops[i]);
                    match results.get(&block).copied() {
                        Some(Visiting) if block == start_block && !entered_prefix => {
                            // A back edge sees only instructions before this start.
                            entered_prefix = true;
                            work.push(Task::Process(block, &run[..pos], scope));
                        }
                        Some(Visiting) if active.is_some_and(|(info, _)| info.target == block) => {
                            let (info, parent) = active.unwrap();
                            work.push(Task::Exit(info.exit));
                            work.push(Task::Successor(info.exit, parent));
                        }
                        Some(result) => returned.push(result),
                        None if !graph.dom.properly_dominates(runs.definition, block) => {
                            results.insert(block, NotDominated);
                            returned.push(NotDominated);
                        }
                        None => {
                            results.insert(block, Visiting);
                            let scope = match active {
                                Some((info, parent)) if info.exit == block => parent,
                                _ => scope,
                            };
                            work.push(Task::Process(block, runs.get(block), scope));
                        }
                    }
                }
                Task::Process(block, items, scope) => {
                    let mut boundary = None;
                    for (index, &id) in items.iter().enumerate() {
                        if b.module().require(id)?.op() == IrOp::LiveRangeStart {
                            boundary = Some(index);
                            break;
                        }
                    }
                    if let Some(index) = boundary {
                        let result = self.complete(b, root, &items[..index])?;
                        results.insert(block, result);
                        returned.push(result);
                        continue;
                    }
                    let info = graph
                        .blocks
                        .get(&block)
                        .ok_or(IrError::InvalidInstruction)?;
                    let scope = if let Some(next) = info.loop_info {
                        loops.push((next, scope));
                        Some(loops.len() - 1)
                    } else {
                        scope
                    };
                    work.push(Task::Finish(block, items));
                    for &successor in info.successors.iter().rev() {
                        work.push(Task::Successor(successor, scope));
                    }
                }
                Task::Exit(exit) => {
                    let result = returned.last_mut().unwrap();
                    if *result != Found {
                        self.at_entry(b, root, exit)?;
                        results.insert(exit, Found);
                        *result = Found;
                    }
                }
                Task::Finish(block, items) => {
                    let successors = &graph.blocks[&block].successors;
                    let first = returned.len() - successors.len();
                    let edges = &returned[first..];
                    let result = if edges.contains(&Found) {
                        for (&dest, &result) in successors.iter().zip(edges) {
                            if result == NotFound {
                                self.at_entry(b, root, dest)?;
                                results.insert(dest, Found);
                            }
                        }
                        Found
                    } else {
                        self.complete(b, root, items)?
                    };
                    results.insert(block, result);
                    returned.truncate(first);
                    returned.push(result);
                }
            }
        }
        debug_assert_eq!(returned.len(), 1);
        if returned[0] == NotFound {
            self.insert(b, root, start, true)?;
        }
        Ok(())
    }

    fn tidy(self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        for end in self.emitted {
            let m = b.module();
            let node = m.require(end)?;
            let root = node.required_operand(0)?;
            let mut ty = m.data_type(root)?;
            if let Some(ptr) =
                m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::PtrType)?
            {
                ty = ptr.checked_operand(0)?;
            }
            if m.match_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
            })?
            .is_none()
            {
                continue;
            }
            let mut next = node.next();
            while let Some(id) = next {
                let candidate = m.require(id)?;
                if candidate.op() == IrOp::LiveRangeStart && candidate.required_operand(0)? == root
                {
                    b.retire_siblings(&[id, end])?;
                    break;
                }
                next = candidate.next();
            }
        }
        Ok(())
    }
}

/// End each range after its last load or call. A return consuming the
/// variable is itself an access, so there is no marker after that terminator.
pub fn add_range_ends(m: &mut IrModule, mode: LivenessMode) -> Result<(), IrError> {
    if !mode.is_enabled() {
        return Ok(());
    }
    IrBuilder::new(m).transact(|b| {
        for func in functions(b.module())? {
            // First encounter orders both roots and starts for each root.
            let mut starts: IndexMap<InstId, Vec<InstId>> = IndexMap::new();
            let m = b.module();
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if let Some(start) = m.match_id_through_attributed_type(Some(inst), |op| {
                        op.main_op() == IrOp::LiveRangeStart
                    })? {
                        starts
                            .entry(m.require(start)?.required_operand(0)?)
                            .or_default()
                            .push(start);
                    }
                }
            }
            if starts.is_empty() {
                continue;
            }
            let graph = Graph::new(m, func)?;
            let mut ends = Ends {
                emitted: Vec::new(),
            };
            for (root, group) in starts {
                let runs = Runs::new(b.module(), &graph, root, &group)?;
                for start in group {
                    ends.trace(b, &graph, &runs, start)?;
                }
            }
            ends.tidy(b)?;
        }
        Ok(())
    })
}
