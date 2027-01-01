// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-mesh-outputs.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

pub fn legalize_mesh_output_types(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for global in globals {
            let Some(mesh) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| {
                    op.is_in(IrOp::FirstMeshOutputType, IrOp::LastMeshOutputType)
                })?
            else {
                continue;
            };
            let inst = b.module().require(mesh)?;
            let decoration = match inst.op().main_op() {
                IrOp::VerticesType => IrOp::VerticesDecoration,
                IrOp::IndicesType => IrOp::IndicesDecoration,
                IrOp::PrimitivesType => IrOp::PrimitivesDecoration,
                _ => unreachable!("unknown mesh output type"),
            };
            let element = inst.operands().next().ok_or(IrError::InvalidOperand)?;
            let count = inst.operands().nth(1).ok_or(IrError::InvalidOperand)?;
            let array = b.get_array_type_base(IrOp::ArrayType, element, count, None)?;
            b.traverse_uses(mesh, |b, edge| {
                if let Some(param) = b
                    .module()
                    .match_id_through_attributed_type(Some(edge.user), |op| {
                        op.main_op() == IrOp::Param
                    })?
                {
                    b.add_decoration(param, decoration, &[count])?;
                }
                Ok(())
            })?;
            b.replace_uses(mesh, array)?;
        }
        Ok(())
    })
}
