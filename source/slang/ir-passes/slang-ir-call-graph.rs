// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-call-graph.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use indexmap::{IndexMap, IndexSet};

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
};

pub type EntryPointReferenceGraph = IndexMap<InstId, IndexSet<InstId>>;

fn tracked_resource(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::GlobalParam
            | IrOp::SPIRVAsmOperandBuiltinVar
            | IrOp::SPIRVResourceHeap
            | IrOp::SPIRVSamplerHeap
    )
}

/// Accumulate references from entry points and CUDA kernels. The same value
/// must be visited once per entry point even in mutually recursive functions.
pub fn build_entry_point_reference_graph(
    graph: &mut EntryPointReferenceGraph,
    module: &IrModule,
) -> Result<(), IrError> {
    let mut work = IndexSet::new();
    for id in module.children(module.root())? {
        if module.require(id)?.op() == IrOp::Func
            && module
                .find_decoration_matching(id, |op| {
                    matches!(
                        op.main_op(),
                        IrOp::EntryPointDecoration | IrOp::CudaKernelDecoration
                    )
                })?
                .is_some()
        {
            work.insert((id, id));
        }
    }
    let mut index = 0;
    while let Some(&(entry, id)) = work.get_index(index) {
        index += 1;
        let inst = module.require(id)?;
        if let Some(code) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })? {
            graph.entry(id).or_default().insert(entry);
            work.extend(module.children(code)?.map(|child| (entry, child)));
            continue;
        }
        match inst.op() {
            op if tracked_resource(op) => {
                graph.entry(id).or_default().insert(entry);
            }
            IrOp::Block | IrOp::SPIRVAsm => {
                work.extend(module.children(id)?.map(|child| (entry, child)))
            }
            IrOp::Call | IrOp::SPIRVAsmOperandInst => {
                work.insert((entry, inst.required_operand(0)?));
            }
            _ => {}
        }
        for operand in inst.operands() {
            let operand = operand.ok_or(IrError::InvalidOperand)?;
            let op = module.require(operand)?.op();
            if tracked_resource(op) || matches!(op, IrOp::GlobalVar | IrOp::Generic) {
                work.insert((entry, operand));
            }
        }
    }
    Ok(())
}

pub fn get_referencing_entry_points(
    graph: &EntryPointReferenceGraph,
    inst: InstId,
) -> Option<&IndexSet<InstId>> {
    graph.get(&inst)
}
