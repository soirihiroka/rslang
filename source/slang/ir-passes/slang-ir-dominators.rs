// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-dominators.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashMap;

use indexmap::IndexSet;

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
};

/// Dominator tree for the entry-reachable portion of a function's CFG.
#[derive(Debug)]
pub struct DominatorTree {
    code: InstId,
    nodes: Vec<Node>,
    index: HashMap<InstId, usize>,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    block: InstId,
    parent: Option<usize>,
    descendants_start: usize,
    children_end: usize,
    descendants_end: usize,
}

impl DominatorTree {
    pub fn code(&self) -> InstId {
        self.code
    }

    pub fn is_unreachable(&self, block: InstId) -> bool {
        !self.index.contains_key(&block)
    }

    pub fn immediately_dominates(&self, dominator: InstId, dominated: InstId) -> bool {
        self.immediate_dominator(dominated) == Some(dominator)
    }

    pub fn properly_dominates(&self, dominator: InstId, dominated: InstId) -> bool {
        self.properly_dominates_optional(Some(dominator), Some(dominated))
    }

    fn properly_dominates_optional(
        &self,
        dominator: Option<InstId>,
        dominated: Option<InstId>,
    ) -> bool {
        // Every path to an unreachable block passes through any candidate dominator.
        let Some(dominated) = dominated.and_then(|block| self.index.get(&block).copied()) else {
            return true;
        };
        let Some(dominator) = dominator.and_then(|block| self.node(block)) else {
            return false;
        };
        (dominator.descendants_start..dominator.descendants_end).contains(&dominated)
    }

    pub fn dominates(&self, dominator: InstId, dominated: InstId) -> bool {
        dominator == dominated || self.properly_dominates(dominator, dominated)
    }

    pub fn dominates_inst(
        &self,
        module: &IrModule,
        dominator: InstId,
        dominated: InstId,
    ) -> Result<bool, IrError> {
        let to_block = |id| {
            let inst = module.require(id)?;
            let as_block = |op: IrOp| op.main_op() == IrOp::Block;
            if let Some(block) = module.match_id_through_attributed_type(Some(id), as_block)? {
                Ok(Some(block))
            } else {
                module.match_id_through_attributed_type(inst.parent(), as_block)
            }
        };
        let dominator_block = to_block(dominator)?;
        let dominated_block = to_block(dominated)?;
        if dominator_block == dominated_block {
            let mut cursor = Some(dominator);
            while let Some(id) = cursor {
                if id == dominated {
                    return Ok(true);
                }
                cursor = module.require(id)?.next();
            }
            Ok(false)
        } else {
            Ok(self.properly_dominates_optional(dominator_block, dominated_block))
        }
    }

    pub fn immediate_dominator(&self, block: InstId) -> Option<InstId> {
        let parent = self.node(block)?.parent?;
        Some(self.nodes[parent].block)
    }

    pub fn immediately_dominated_blocks(
        &self,
        block: InstId,
    ) -> impl ExactSizeIterator<Item = InstId> + DoubleEndedIterator + '_ {
        let range = self
            .node(block)
            .map_or(0..0, |node| node.descendants_start..node.children_end);
        self.nodes[range].iter().map(|node| node.block)
    }

    pub fn properly_dominated_blocks(
        &self,
        block: InstId,
    ) -> impl ExactSizeIterator<Item = InstId> + DoubleEndedIterator + '_ {
        let range = self
            .node(block)
            .map_or(0..0, |node| node.descendants_start..node.descendants_end);
        self.nodes[range].iter().map(|node| node.block)
    }

    fn node(&self, block: InstId) -> Option<&Node> {
        self.index.get(&block).map(|&index| &self.nodes[index])
    }
}

#[derive(Clone, Copy)]
enum Traversal {
    Forward,
    Mirrored,
    ReverseCfg,
}

fn code_blocks(module: &IrModule, code: InstId) -> Result<Vec<InstId>, IrError> {
    if !module.require(code)?.op().is_in(
        IrOp::FirstGlobalValueWithCode,
        IrOp::LastGlobalValueWithCode,
    ) {
        return Err(IrError::InvalidInstruction);
    }
    let blocks = module.children(code)?.collect::<Vec<_>>();
    for &block in &blocks {
        if module.require(block)?.op().main_op() != IrOp::Block {
            return Err(IrError::InvalidControlFlow);
        }
    }
    Ok(blocks)
}

fn edges(
    module: &IrModule,
    code: InstId,
    block: InstId,
    traversal: Traversal,
) -> Result<Vec<InstId>, IrError> {
    let mut edges = match traversal {
        Traversal::Forward | Traversal::Mirrored => module
            .block_successors(block)?
            .map(|target| target.ok_or(IrError::InvalidControlFlow))
            .collect::<Result<Vec<_>, _>>()?,
        Traversal::ReverseCfg => module
            .block_predecessors(block)?
            .map(|source| source?.ok_or(IrError::InvalidControlFlow))
            .collect::<Result<Vec<_>, _>>()?,
    };
    for &block in &edges {
        let inst = module.require(block)?;
        if inst.parent() != Some(code) || inst.op().main_op() != IrOp::Block {
            return Err(IrError::InvalidControlFlow);
        }
    }
    if matches!(traversal, Traversal::Mirrored) {
        edges.reverse();
    }
    Ok(edges)
}

#[derive(Default)]
struct DepthFirstSearch {
    visited: IndexSet<InstId>,
}

impl DepthFirstSearch {
    fn walk(
        &mut self,
        root: InstId,
        successors: impl Fn(InstId) -> Result<Vec<InstId>, IrError>,
        mut on_exit: impl FnMut(InstId),
    ) -> Result<(), IrError> {
        let mut stack = vec![(root, successors(root)?.into_iter())];
        self.visited.insert(root);
        while let Some((block, edges)) = stack.last_mut() {
            if let Some(edge) = edges.next() {
                if self.visited.insert(edge) {
                    stack.push((edge, successors(edge)?.into_iter()));
                }
            } else {
                on_exit(*block);
                stack.pop();
            }
        }
        Ok(())
    }
}

/// Replaces `out` with the blocks reachable from the entry block in DFS discovery order.
pub fn compute_reachable_set(
    module: &IrModule,
    code: InstId,
    out: &mut IndexSet<InstId>,
) -> Result<(), IrError> {
    let blocks = code_blocks(module, code)?;
    let mut dfs = DepthFirstSearch::default();
    if let Some(&entry) = blocks.first() {
        dfs.walk(
            entry,
            |block| edges(module, code, block, Traversal::Forward),
            |_| {},
        )?;
    }
    *out = dfs.visited;
    Ok(())
}

pub fn compute_postorder(
    module: &IrModule,
    code: InstId,
    out: &mut Vec<InstId>,
) -> Result<(), IrError> {
    compute_postorder_with_reachability(module, code, out, &mut IndexSet::new(), false)
}

pub fn compute_mirrored_postorder(
    module: &IrModule,
    code: InstId,
    out: &mut Vec<InstId>,
) -> Result<(), IrError> {
    compute_postorder_with_reachability(module, code, out, &mut IndexSet::new(), true)
}

/// Prepends unreachable blocks in function order, retains the supplied entries, and appends
/// reachable blocks in DFS postorder. In mirrored mode, successor order is reversed per block.
pub fn compute_postorder_with_reachability(
    module: &IrModule,
    code: InstId,
    out: &mut Vec<InstId>,
    reachable: &mut IndexSet<InstId>,
    mirrored: bool,
) -> Result<(), IrError> {
    let blocks = code_blocks(module, code)?;
    let traversal = if mirrored {
        Traversal::Mirrored
    } else {
        Traversal::Forward
    };
    let mut dfs = DepthFirstSearch::default();
    let mut postorder = Vec::new();
    if let Some(&entry) = blocks.first() {
        dfs.walk(
            entry,
            |block| edges(module, code, block, traversal),
            |block| postorder.push(block),
        )?;
    }
    let mut order = blocks
        .into_iter()
        .filter(|block| !dfs.visited.contains(block))
        .collect::<Vec<_>>();
    order.append(out);
    order.append(&mut postorder);
    *out = order;
    *reachable = dfs.visited;
    Ok(())
}

/// Appends reverse-CFG postorder from each return, missing return, or unreachable terminator.
/// Exits are visited in reverse function order, following the intrusive predecessor list.
pub fn compute_postorder_on_reverse_cfg(
    module: &IrModule,
    code: InstId,
    out: &mut Vec<InstId>,
) -> Result<(), IrError> {
    let blocks = code_blocks(module, code)?;
    let mut dfs = DepthFirstSearch::default();
    let mut suffix = Vec::new();
    for block in blocks.into_iter().rev() {
        let terminator = module
            .block_terminator(block)?
            .ok_or(IrError::InvalidControlFlow)?;
        if matches!(
            module.require(terminator)?.op(),
            IrOp::Return | IrOp::MissingReturn | IrOp::Unreachable
        ) {
            dfs.walk(
                block,
                |block| edges(module, code, block, Traversal::ReverseCfg),
                |block| suffix.push(block),
            )?;
        }
    }
    out.append(&mut suffix);
    Ok(())
}

pub fn get_postorder(module: &IrModule, code: InstId) -> Result<Vec<InstId>, IrError> {
    let mut order = Vec::new();
    compute_postorder(module, code, &mut order)?;
    Ok(order)
}

pub fn get_postorder_on_reverse_cfg(
    module: &IrModule,
    code: InstId,
) -> Result<Vec<InstId>, IrError> {
    let mut order = Vec::new();
    compute_postorder_on_reverse_cfg(module, code, &mut order)?;
    Ok(order)
}

pub fn get_reverse_postorder(module: &IrModule, code: InstId) -> Result<Vec<InstId>, IrError> {
    let mut order = get_postorder(module, code)?;
    order.reverse();
    Ok(order)
}

pub fn get_reverse_mirrored_postorder(
    module: &IrModule,
    code: InstId,
) -> Result<Vec<InstId>, IrError> {
    let mut order = Vec::new();
    compute_mirrored_postorder(module, code, &mut order)?;
    order.reverse();
    Ok(order)
}

pub fn get_reverse_postorder_on_reverse_cfg(
    module: &IrModule,
    code: InstId,
) -> Result<Vec<InstId>, IrError> {
    let mut order = get_postorder_on_reverse_cfg(module, code)?;
    order.reverse();
    Ok(order)
}

/// Computes immediate dominators by iterating the Cooper, Harvey and Kennedy algorithm in
/// reverse postorder. During iteration the entry dominates itself to anchor ancestor walks.
fn immediate_dominators(
    module: &IrModule,
    postorder: &[InstId],
) -> Result<Vec<Option<usize>>, IrError> {
    let entry = postorder.len() - 1;
    let names: HashMap<_, _> = postorder
        .iter()
        .copied()
        .enumerate()
        .map(|(name, block)| (block, name))
        .collect();
    let mut dominators = vec![None; postorder.len()];
    dominators[entry] = Some(entry);
    loop {
        let mut changed = false;
        for name in (0..entry).rev() {
            let mut candidate = None;
            for predecessor in module.block_predecessors(postorder[name])? {
                let predecessor = predecessor?.ok_or(IrError::InvalidControlFlow)?;
                let predecessor = *names.get(&predecessor).ok_or(IrError::InvalidControlFlow)?;
                if dominators[predecessor].is_some() {
                    candidate = Some(match candidate {
                        Some(other) => intersect(&dominators, predecessor, other)?,
                        None => predecessor,
                    });
                }
            }
            if dominators[name] != candidate {
                dominators[name] = candidate;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    dominators[entry] = None;
    Ok(dominators)
}

fn intersect(dominators: &[Option<usize>], mut a: usize, mut b: usize) -> Result<usize, IrError> {
    while a != b {
        let earlier = if a < b { &mut a } else { &mut b };
        let parent = dominators[*earlier].ok_or(IrError::InvalidControlFlow)?;
        if parent <= *earlier {
            return Err(IrError::InvalidControlFlow);
        }
        *earlier = parent;
    }
    Ok(a)
}

#[derive(Clone, Copy, Default)]
struct NodeLayout {
    children: usize,
    indirect_descendants: usize,
    child_offset: usize,
    descendants_offset: usize,
    index: usize,
    descendants_start: usize,
}

/// Computes the native tree ordering: immediate children are contiguous in postorder, followed
/// by a contiguous descendant range for each of those children.
fn lay_out_tree(
    code: InstId,
    postorder: &[InstId],
    reachable: &IndexSet<InstId>,
    dominators: &[Option<usize>],
) -> Result<DominatorTree, IrError> {
    let entry = postorder.len() - 1;
    let mut layout = vec![NodeLayout::default(); postorder.len()];
    for (i, &parent) in dominators.iter().enumerate() {
        let Some(parent) = parent else {
            continue;
        };
        if parent <= i {
            return Err(IrError::InvalidControlFlow);
        }
        layout[i].child_offset = layout[parent].children;
        layout[i].descendants_offset = layout[parent].indirect_descendants;
        layout[parent].children += 1;
        layout[parent].indirect_descendants += layout[i].children + layout[i].indirect_descendants;
    }

    layout[entry].descendants_start = 1;
    for (i, &parent) in dominators.iter().enumerate().rev() {
        let Some(parent) = parent else {
            continue;
        };
        let parent = layout[parent];
        layout[i].index = parent.descendants_start + layout[i].child_offset;
        layout[i].descendants_start =
            parent.descendants_start + parent.children + layout[i].descendants_offset;
    }

    let mut nodes = vec![None; reachable.len()];
    let mut indices = HashMap::with_capacity(reachable.len());
    for (i, &block) in postorder.iter().enumerate() {
        if !reachable.contains(&block) {
            continue;
        }
        let current = layout[i];
        let children_end = current.descendants_start + current.children;
        let node = Node {
            block,
            parent: dominators[i].map(|parent| layout[parent].index),
            descendants_start: current.descendants_start,
            children_end,
            descendants_end: children_end + current.indirect_descendants,
        };
        let slot = nodes
            .get_mut(current.index)
            .ok_or(IrError::InvalidControlFlow)?;
        if slot.replace(node).is_some() || node.descendants_end > reachable.len() {
            return Err(IrError::InvalidControlFlow);
        }
        indices.insert(block, current.index);
    }
    let nodes = nodes
        .into_iter()
        .map(|node| node.ok_or(IrError::InvalidControlFlow))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DominatorTree {
        code,
        nodes,
        index: indices,
    })
}

pub fn compute_dominator_tree(
    module: &IrModule,
    code: InstId,
) -> Result<Option<DominatorTree>, IrError> {
    let mut postorder = Vec::new();
    let mut reachable = IndexSet::new();
    compute_postorder_with_reachability(module, code, &mut postorder, &mut reachable, false)?;
    if postorder.is_empty() {
        return Ok(None);
    }
    let dominators = immediate_dominators(module, &postorder)?;
    Ok(Some(lay_out_tree(
        code,
        &postorder,
        &reachable,
        &dominators,
    )?))
}
