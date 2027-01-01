// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-user-type-hint.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::get_type_name_hint,
};

/// Capture source-facing shader parameter type names before lowering for SPIR-V reflection.
pub fn add_user_type_hint_decorations(module: &mut IrModule) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|builder| {
        let mut name = Vec::new();
        for id in globals {
            let m = builder.module();
            let Some(param) = m.match_id_through_attributed_type(Some(id), |op| {
                op.main_op() == IrOp::GlobalParam
            })?
            else {
                continue;
            };
            let Some(ty) = m.data_type(param)? else {
                continue;
            };
            name.clear();
            get_type_name_hint(m, Some(ty), &mut name)?;
            if !name.is_empty() {
                let value = builder.get_string_value(&name)?;
                builder.add_decoration(param, IrOp::UserTypeNameDecoration, &[Some(value)])?;
            }
        }
        Ok(())
    })
}
