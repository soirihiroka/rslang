// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-reachability.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use indexmap::IndexSet;

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_util::get_block,
    uint_set::UIntSet,
};

/// Reachability by non-empty paths from entry-reachable blocks. A block
/// reaches itself only if there is a cycle through it.
#[derive(Default)]
pub struct ReachabilityContext {
    all_blocks: IndexSet<InstId>,
    source_blocks: Vec<UIntSet>,
}

impl ReachabilityContext {
    pub fn new(module: &IrModule, code: InstId) -> Result<Self, IrError> {
        let all_blocks: IndexSet<_> = module.children(code)?.collect();
        let mut source_blocks = vec![UIntSet::new(all_blocks.len()); all_blocks.len()];
        let mut work: Vec<_> = all_blocks.first().copied().into_iter().collect();
        let mut pending = Vec::new();
        while !work.is_empty() {
            for block in work.drain(..) {
                let src = all_blocks
                    .get_index_of(&block)
                    .expect("queued block belongs to function");
                for successor in module.block_successors(block)? {
                    let successor = successor.ok_or(IrError::InvalidControlFlow)?;
                    let dst = all_blocks
                        .get_index_of(&successor)
                        .ok_or(IrError::InvalidControlFlow)?;
                    let mut changed = !source_blocks[dst].contains(src);
                    if changed {
                        source_blocks[dst].add(src);
                    }
                    if src != dst {
                        let [origins, result] = source_blocks
                            .get_disjoint_mut([src, dst])
                            .expect("distinct block indices");
                        if !result.contains_set(origins) {
                            result.union_with(origins);
                            changed = true;
                        }
                    }
                    if changed {
                        pending.push(successor);
                    }
                }
            }
            std::mem::swap(&mut work, &mut pending);
        }
        Ok(Self {
            all_blocks,
            source_blocks,
        })
    }

    pub fn is_block_reachable(&self, from: Option<InstId>, to: Option<InstId>) -> bool {
        let (Some(from), Some(to)) = (from, to) else {
            return false;
        };
        let (Some(src), Some(dst)) = (
            self.all_blocks.get_index_of(&from),
            self.all_blocks.get_index_of(&to),
        ) else {
            // Slang treats blocks outside this context conservatively.
            return true;
        };
        self.source_blocks[dst].contains(src)
    }

    pub fn is_inst_reachable(
        &self,
        module: &IrModule,
        from: InstId,
        to: InstId,
    ) -> Result<bool, IrError> {
        let from_block = get_block(module, Some(from))?;
        let to_block = get_block(module, Some(to))?;
        if from_block == to_block {
            let mut target = to;
            while module.require(target)?.parent() != from_block {
                target = module
                    .require(target)?
                    .parent()
                    .ok_or(IrError::InvalidControlFlow)?;
            }
            // Only the destination is lifted out of nested instructions.
            let mut next = module.require(from)?.next();
            while let Some(id) = next {
                if id == target {
                    return Ok(true);
                }
                next = module.require(id)?.next();
            }
        }
        Ok(self.is_block_reachable(from_block, to_block))
    }
}
