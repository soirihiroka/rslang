// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-wrap-cbuffer-element.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::get_type_name_hint,
};

fn name(builder: &mut IrBuilder<'_>, target: InstId, hint: &[u8]) -> Result<(), IrError> {
    let literal = builder.get_string_value(hint)?;
    builder.add_decoration(target, IrOp::NameHintDecoration, &[Some(literal)])?;
    Ok(())
}

pub fn wrap_cbuffer_elements(
    module: &mut IrModule,
    mut should_wrap: impl FnMut(&IrModule, InstId) -> Result<bool, IrError>,
) -> Result<(), IrError> {
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        let mut work = Vec::new();
        for global in globals {
            let Some(group) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| {
                    op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType)
                })?
            else {
                continue;
            };
            if !should_wrap(b.module(), group)? {
                continue;
            }
            let inst = b.module().require(group)?;
            let op = inst.op();
            let mut args = inst.operands().collect::<Vec<_>>();
            let element = *args.first().ok_or(IrError::InvalidOperand)?;
            b.set_insert_location(InsertLocation::Before(group));
            let wrapper = b.create_struct_type()?;
            let mut hint = b"wrapper_".to_vec();
            get_type_name_hint(b.module(), element, &mut hint)?;
            name(b, wrapper, &hint)?;
            let key = b.create_struct_key()?;
            name(b, key, b"inner")?;
            b.create_struct_field(Some(wrapper), key, element)?;
            args[0] = Some(wrapper);
            let new_group = b.get_type(op, &args)?;
            for edge in b.module().uses(group)? {
                if b.module().require(edge.user)?.full_type() == Some(group) {
                    work.push((edge.user, key));
                }
            }
            b.replace_uses(group, new_group)?;
        }
        // The declaration may be global. Emit the address only at its uses.
        for (value, key) in work {
            b.traverse_uses(value, |b, edge| {
                b.set_insert_location(InsertLocation::Before(edge.user));
                let inner = b.emit_field_address(value, key)?;
                b.replace_operand(edge, Some(inner))?;
                Ok(())
            })?;
        }
        Ok(())
    })
}

pub fn wrap_cbuffer_elements_for_metal(module: &mut IrModule) -> Result<(), IrError> {
    wrap_cbuffer_elements(module, |m, group| {
        let element = m.require(group)?.operand(0);
        Ok(m.match_through_attributed_type(element, |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                || matches!(
                    op.main_op(),
                    IrOp::StructType | IrOp::MatrixType | IrOp::VectorType
                )
        })?
        .is_none())
    })
}
