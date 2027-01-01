// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-restructure.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RegionId(usize);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Flavor {
    Simple,
    If,
    Break,
    Continue,
    Loop,
    Switch,
}

#[derive(Debug)]
pub struct Case {
    pub values: Vec<Option<InstId>>,
    pub body: Option<RegionId>,
}

#[derive(Debug)]
pub enum RegionKind {
    Simple {
        block: InstId,
        next_for_same_block: Option<RegionId>,
    },
    If {
        inst: InstId,
        then_region: Option<RegionId>,
        else_region: Option<RegionId>,
    },
    Break {
        outer: RegionId,
    },
    Continue {
        outer: RegionId,
    },
    Loop {
        inst: InstId,
        body: Option<RegionId>,
    },
    Switch {
        inst: InstId,
        cases: Vec<Case>,
        default_case: Option<usize>,
    },
}

#[derive(Debug)]
pub struct Region {
    pub parent: Option<RegionId>,
    pub next: Option<RegionId>,
    pub kind: RegionKind,
}

impl Region {
    pub fn flavor(&self) -> Flavor {
        match self.kind {
            RegionKind::Simple { .. } => Flavor::Simple,
            RegionKind::If { .. } => Flavor::If,
            RegionKind::Break { .. } => Flavor::Break,
            RegionKind::Continue { .. } => Flavor::Continue,
            RegionKind::Loop { .. } => Flavor::Loop,
            RegionKind::Switch { .. } => Flavor::Switch,
        }
    }
    pub fn condition(&self, m: &IrModule) -> Result<Option<InstId>, IrError> {
        match self.kind {
            RegionKind::If { inst, .. } | RegionKind::Switch { inst, .. } => {
                m.require(inst)?.checked_operand(0)
            }
            _ => Ok(None),
        }
    }
}

#[derive(Debug)]
pub struct RegionTree {
    pub ir_code: InstId,
    pub root: Option<RegionId>,
    pub map_block_to_region: HashMap<InstId, RegionId>,
    regions: Vec<Region>,
}

impl RegionTree {
    pub fn region(&self, id: RegionId) -> &Region {
        &self.regions[id.0]
    }
    pub(crate) fn ancestors(&self, id: RegionId) -> impl Iterator<Item = RegionId> + Clone + '_ {
        std::iter::successors(Some(id), |id| self.region(*id).parent)
    }
    pub fn is_descendent_of(&self, id: RegionId, other: RegionId) -> bool {
        self.ancestors(id).any(|ancestor| ancestor == other)
    }
    pub fn is_descendent_of_block(&self, id: RegionId, target: InstId) -> bool {
        self.ancestors(id).any(|ancestor|matches!(self.region(ancestor).kind,RegionKind::Simple{block,..} if block==target))
    }

    fn add(&mut self, link: Link, kind: RegionKind) -> RegionId {
        let id = RegionId(self.regions.len());
        let parent = match link {
            Link::Root => {
                self.root = Some(id);
                None
            }
            Link::Next(parent) => {
                self.regions[parent.0].next = Some(id);
                Some(parent)
            }
            Link::Arm(parent, yes) => {
                let RegionKind::If {
                    then_region,
                    else_region,
                    ..
                } = &mut self.regions[parent.0].kind
                else {
                    unreachable!()
                };
                *(if yes { then_region } else { else_region }) = Some(id);
                Some(parent)
            }
            Link::Body(parent) => {
                let RegionKind::Loop { body, .. } = &mut self.regions[parent.0].kind else {
                    unreachable!()
                };
                *body = Some(id);
                Some(parent)
            }
            Link::Case(parent, index) => {
                let RegionKind::Switch { cases, .. } = &mut self.regions[parent.0].kind else {
                    unreachable!()
                };
                cases[index].body = Some(id);
                Some(parent)
            }
        };
        self.regions.push(Region {
            parent,
            next: None,
            kind,
        });
        id
    }
}

fn falls_through(
    m: &IrModule,
    start: InstId,
    target: InstId,
    exit: Option<InstId>,
) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    let mut work = vec![start];
    while let Some(block) = work.pop() {
        if Some(block) == exit || !visited.insert(block) {
            continue;
        }
        if block == target {
            return Ok(true);
        }
        let Some(term) = m.block_terminator(block)? else {
            continue;
        };
        let inst = m.require(term)?;
        match inst.op() {
            IrOp::UnconditionalBranch => {
                if let Some(dest) = inst.checked_operand(0)? {
                    if dest == target {
                        return Ok(true);
                    }
                    work.push(dest);
                }
            }
            IrOp::ConditionalBranch | IrOp::IfElse => {
                work.extend(inst.checked_operand(1)?);
                work.extend(inst.checked_operand(2)?);
            }
            IrOp::Loop | IrOp::Switch => work.extend(inst.checked_operand(1)?),
            _ => {}
        }
    }
    Ok(false)
}

#[derive(Clone, Copy)]
enum Link {
    Root,
    Next(RegionId),
    Arm(RegionId, bool),
    Body(RegionId),
    Case(RegionId, usize),
}

#[derive(Clone, Copy)]
struct Label {
    is_continue: bool,
    block: Option<InstId>,
    outer: RegionId,
    parent: Option<usize>,
}

struct Sequence {
    link: Link,
    begin: Option<InstId>,
    block: Option<InstId>,
    end: Option<InstId>,
    labels: Option<usize>,
    initial: Option<usize>,
}

impl Sequence {
    fn new(link: Link, begin: Option<InstId>, end: Option<InstId>, labels: Option<usize>) -> Self {
        Self {
            link,
            begin,
            block: begin,
            end,
            labels,
            initial: labels,
        }
    }

    fn advance(self, tail: RegionId, block: Option<InstId>, work: &mut Vec<Task>) {
        if block != self.begin {
            work.push(Task::Visit(Self {
                link: Link::Next(tail),
                block,
                initial: self.labels,
                ..self
            }));
        }
    }
}

enum Task {
    Visit(Sequence),
    CheckFallThrough {
        switch: RegionId,
        from: InstId,
        to: InstId,
        exit: Option<InstId>,
        inst: InstId,
    },
    Leave(InstId),
}

fn diagnose(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    name: &[u8],
    at: InstId,
) -> Result<(), IrDiagnosticError> {
    emit_generated(
        sink,
        name,
        &[(
            "location",
            DiagnosticValue::Location(m.require(at)?.source_loc),
        )],
    )?;
    Ok(())
}

fn find_label(labels: &[Label], mut cursor: Option<usize>, block: InstId) -> Option<(Label, bool)> {
    let mut seen = [false; 2];
    while let Some(index) = cursor {
        let label = labels[index];
        let slot = usize::from(label.is_continue);
        if label.block == Some(block) {
            return Some((label, seen[slot]));
        }
        seen[slot] |= label.block.is_some();
        cursor = label.parent;
    }
    None
}

// Cases sharing a target are a single group. Place the default among them
// using the function's block order, even when it has no explicit case value.
fn group_cases(
    m: &IrModule,
    term: InstId,
    order: &HashMap<InstId, usize>,
) -> Result<(Vec<Option<InstId>>, Vec<Case>, Option<usize>), IrError> {
    let switch = m.require(term)?;
    let exit = switch.checked_operand(1)?;
    let default = switch.checked_operand(2)?;
    let mut groups: IndexMap<Option<InstId>, Vec<Option<InstId>>> = IndexMap::new();
    let mut pairs = switch.operands().skip(3);
    while let (Some(value), Some(label)) = (pairs.next(), pairs.next()) {
        groups.entry(label).or_default().push(value);
    }
    if default != exit {
        groups.entry(default).or_default();
    }
    if groups.len() > 1
        && groups
            .keys()
            .any(|label| label.is_none_or(|id| !order.contains_key(&id)))
    {
        return Err(IrError::InvalidOperand);
    }
    if groups.len() > 1 {
        groups.sort_by_key(|label, _| order[&label.unwrap()]);
    }
    let default_case = groups.get_index_of(&default);
    let (blocks, cases) = groups
        .into_iter()
        .map(|(block, values)| (block, Case { values, body: None }))
        .unzip();
    Ok((blocks, cases, default_case))
}

/// Build a structured view without modifying IR. Each sequential region is
/// the parent of its continuation, so ancestor tests also express visibility.
pub fn generate_region_tree_for_func(
    m: &IrModule,
    code: InstId,
    mut sink: Option<&mut DiagnosticSink>,
    preserve_fall_through: bool,
) -> Result<RegionTree, IrDiagnosticError> {
    let mut tree = RegionTree {
        ir_code: code,
        root: None,
        map_block_to_region: HashMap::new(),
        regions: Vec::new(),
    };
    let Some(first) = m.children(code)?.next() else {
        return Ok(tree);
    };
    let order = m
        .children(code)?
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect::<HashMap<_, _>>();
    let mut labels = Vec::new();
    let mut work = vec![Task::Visit(Sequence::new(
        Link::Root,
        Some(first),
        None,
        None,
    ))];
    let mut warned = HashSet::new();
    let mut active = HashSet::new();
    while let Some(task) = work.pop() {
        let seq = match task {
            Task::Leave(id) => {
                active.remove(&id);
                continue;
            }
            Task::CheckFallThrough {
                switch,
                from,
                to,
                exit,
                inst,
            } => {
                if let Some(sink) = sink.as_deref_mut()
                    && !warned.contains(&switch)
                    && falls_through(m, from, to, exit)?
                {
                    diagnose(m, sink, b"switchFallthroughRestructured", inst)?;
                    warned.insert(switch);
                }
                continue;
            }
            Task::Visit(seq) => seq,
        };
        if seq.block == seq.end {
            continue;
        }
        let block = seq.block.ok_or(IrError::InvalidControlFlow)?;
        if let Some((label, multilevel)) = find_label(&labels, seq.initial, block) {
            if multilevel && let Some(sink) = sink.as_deref_mut() {
                diagnose(m, sink, b"multiLevelBreakUnsupported", block)?;
            }
            let outer = label.outer;
            tree.add(
                seq.link,
                if label.is_continue {
                    RegionKind::Continue { outer }
                } else {
                    RegionKind::Break { outer }
                },
            );
            continue;
        }
        if !active.insert(block) {
            return Err(IrError::CyclicDependency.into());
        }
        work.push(Task::Leave(block));
        // The pinned implementation replaces the block lookup with the
        // latest occurrence and leaves the same-block link unset.
        let simple = tree.add(
            seq.link,
            RegionKind::Simple {
                block,
                next_for_same_block: None,
            },
        );
        tree.map_block_to_region.insert(block, simple);
        let inst = m
            .block_terminator(block)?
            .ok_or(IrError::InvalidInstruction)?;
        let term = m.require(inst)?;
        let parent = seq.labels;
        match term.op() {
            IrOp::Unreachable | IrOp::MissingReturn | IrOp::Return | IrOp::GenericAsm => {}
            IrOp::UnconditionalBranch => seq.advance(simple, term.checked_operand(0)?, &mut work),
            IrOp::IfElse => {
                let after = term.checked_operand(3)?;
                let region = tree.add(
                    Link::Next(simple),
                    RegionKind::If {
                        inst,
                        then_region: None,
                        else_region: None,
                    },
                );
                seq.advance(region, after, &mut work);
                for (yes, slot) in [(false, 2), (true, 1)] {
                    work.push(Task::Visit(Sequence::new(
                        Link::Arm(region, yes),
                        term.checked_operand(slot)?,
                        after,
                        parent,
                    )));
                }
            }
            IrOp::Loop => {
                let body = term.checked_operand(0)?;
                let after = term.checked_operand(1)?;
                let outer = tree.add(Link::Next(simple), RegionKind::Loop { inst, body: None });
                seq.advance(outer, after, &mut work);
                let on_break = labels.len();
                labels.push(Label {
                    is_continue: false,
                    block: after,
                    outer,
                    parent,
                });
                labels.push(Label {
                    is_continue: true,
                    block: body,
                    outer,
                    parent: Some(on_break),
                });
                // Enter the loop body normally the first time. Later visits
                // to that target are explicit continues.
                let mut body = Sequence::new(Link::Body(outer), body, None, Some(on_break + 1));
                body.initial = Some(on_break);
                work.push(Task::Visit(body));
            }
            IrOp::Switch => {
                let exit = term.checked_operand(1)?;
                let (blocks, cases, default_case) = group_cases(m, inst, &order)?;
                let outer = tree.add(
                    Link::Next(simple),
                    RegionKind::Switch {
                        inst,
                        cases,
                        default_case,
                    },
                );
                seq.advance(outer, exit, &mut work);
                let on_break = labels.len();
                labels.push(Label {
                    is_continue: false,
                    block: exit,
                    outer,
                    parent,
                });
                for (index, &from) in blocks.iter().enumerate().rev() {
                    let next = blocks.get(index + 1).copied().flatten();
                    let end = if preserve_fall_through { next } else { None };
                    work.push(Task::Visit(Sequence::new(
                        Link::Case(outer, index),
                        from,
                        end,
                        Some(on_break),
                    )));
                    if !preserve_fall_through && let (Some(from), Some(to)) = (from, next) {
                        work.push(Task::CheckFallThrough {
                            switch: outer,
                            from,
                            to,
                            exit,
                            inst,
                        });
                    }
                }
            }
            _ => return Err(IrError::InvalidInstruction.into()),
        }
    }
    Ok(tree)
}
