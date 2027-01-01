// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-autodiff-region.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
};
use indexmap::IndexMap;

/// A loop and its immediately enclosing region. Loop instructions are unique
/// within the function and also serve as keys in the region map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexedRegion {
    pub loop_inst: InstId,
    pub parent: Option<InstId>,
}

impl IndexedRegion {
    pub fn initializer_block(&self, m: &IrModule) -> Result<InstId, IrError> {
        let block = m
            .require(self.loop_inst)?
            .parent()
            .ok_or(IrError::InvalidInstruction)?;
        if m.require(block)?.op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        Ok(block)
    }

    fn condition(&self, m: &IrModule) -> Result<(InstId, InstId), IrError> {
        let block = m.require(self.loop_inst)?.required_operand(0)?;
        let term = m
            .block_terminator(block)?
            .ok_or(IrError::InvalidInstruction)?;
        if m.require(term)?.op() != IrOp::IfElse {
            return Err(IrError::InvalidInstruction);
        }
        Ok((block, term))
    }

    pub fn condition_block(&self, m: &IrModule) -> Result<InstId, IrError> {
        Ok(self.condition(m)?.0)
    }

    pub fn break_block(&self, m: &IrModule) -> Result<InstId, IrError> {
        m.require(self.loop_inst)?.required_operand(1)
    }

    pub fn update_block(&self, m: &IrModule) -> Result<InstId, IrError> {
        let init = self.initializer_block(m)?;
        let cond = self.condition_block(m)?;
        let mut update = None;
        // Select the last non-initializer predecessor in use-list order.
        for pred in m.block_predecessors(cond)? {
            let block = pred?.ok_or(IrError::InvalidInstruction)?;
            if block != init {
                update = Some(block)
            }
        }
        update.ok_or(IrError::InvalidInstruction)
    }
}

#[derive(Default, Debug)]
pub struct IndexedRegionMap {
    pub map: IndexMap<InstId, Option<InstId>>,
    pub regions: IndexMap<InstId, IndexedRegion>,
}

impl IndexedRegionMap {
    pub fn new_region(&mut self, loop_inst: InstId, parent: Option<InstId>) -> IndexedRegion {
        let region = IndexedRegion { loop_inst, parent };
        assert!(self.regions.insert(loop_inst, region).is_none());
        region
    }
    pub fn map_block(&mut self, block: InstId, region: Option<InstId>) {
        assert!(self.map.insert(block, region).is_none());
    }
    pub fn has_mapping(&self, block: InstId) -> bool {
        self.map.contains_key(&block)
    }
    pub fn region(&self, block: InstId) -> Option<&IndexedRegion> {
        self.map[&block].map(|id| &self.regions[&id])
    }
    pub fn all_ancestor_regions(&self, block: InstId) -> Vec<&IndexedRegion> {
        std::iter::successors(self.region(block), |region| {
            region.parent.map(|id| &self.regions[&id])
        })
        .collect()
    }
}

pub fn build_indexed_region_map(m: &IrModule, func: InstId) -> Result<IndexedRegionMap, IrError> {
    let mut result = IndexedRegionMap::default();
    let entry = m
        .children(func)?
        .next()
        .ok_or(IrError::InvalidInstruction)?;
    result.map_block(entry, None);
    let mut work = vec![entry];
    while let Some(block) = work.pop() {
        let term = m
            .block_terminator(block)?
            .ok_or(IrError::InvalidInstruction)?;
        let current = result.map[&block];
        if m.require(term)?.op() == IrOp::Loop {
            let region = result.new_region(term, current);
            let (condition, branch) = region.condition(m)?;
            result.map_block(condition, Some(term));
            work.push(condition);
            // The normalized loop body follows the true edge. Its false edge
            // belongs to the enclosing region, even if it precedes the break block.
            let exit = m.require(branch)?.required_operand(2)?;
            result.map_block(exit, current);
            work.push(exit);
        }
        for next in m.block_successors(block)? {
            let next = next.ok_or(IrError::InvalidOperand)?;
            if !result.has_mapping(next) {
                result.map_block(next, current);
                work.push(next);
            }
        }
    }
    Ok(result)
}
