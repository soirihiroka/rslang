// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-entry-point-raw-ptr-params.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, IrBuilder, IrError, IrModule},
    ir_entry_point_pass::entry_point_info,
    ir_insts_info::IrOp,
};

pub fn convert_entry_point_ptr_params_to_raw_ptrs(module: &mut IrModule) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let raw = b.get_type(IrOp::RawPointerType, &[])?;
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for global in globals {
            let Some(entry) = entry_point_info(b.module(), global)? else {
                continue;
            };
            let Some(block) = b.module().children(entry.func)?.next() else {
                continue;
            };
            let first = b.module().first_ordinary_inst(block)?;
            b.set_insert_location(
                first.map_or(InsertLocation::AtEnd(block), InsertLocation::Before),
            );
            let params = b.module().block_params(block)?.collect::<Vec<_>>();
            for param in params {
                let m = b.module();
                let ty = m.data_type(param)?;
                if m.match_through_attributed_type(ty, |op| {
                    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                        || op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                })?
                .is_none()
                {
                    continue;
                }
                b.set_data_type(param, raw)?;
                // Capture only existing users. The cast itself consumes the
                // raw parameter and must keep that edge.
                let uses = b.module().uses(param)?.collect::<Vec<_>>();
                let cast = b.emit_bit_cast(ty.ok_or(IrError::InvalidOperand)?, param)?;
                for edge in uses {
                    b.set_use_exact(edge, Some(cast))?;
                }
            }
            b.fix_up_func_type(entry.func)?;
        }
        Ok(())
    })
}
