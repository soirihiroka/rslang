// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-array-return-type.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

pub fn make_func_return_via_out_param(b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
    b.transact(|b| {
        let m = b.module();
        let Some(ty) = m.match_id_through_attributed_type(m.require(func)?.full_type(), |op| {
            op.main_op() == IrOp::FuncType
        })?
        else {
            return Ok(());
        };
        let array = m.require(ty)?.required_operand(0)?;
        let mut types = m.function_type_params(ty)?.collect::<Vec<_>>();
        b.set_insert_location(InsertLocation::Before(ty));
        let out_ty = b.get_type(IrOp::OutParamType, &[Some(array)])?;
        types.push(Some(out_ty));
        let void = b.get_type(IrOp::VoidType, &[])?;
        let new_ty = b.func_type_from_operands(Some(void), &types, None)?;
        b.set_data_type(func, new_ty)?;

        let first = b.module().children(func)?.next();
        b.set_insert_location(first.map_or(InsertLocation::Detached, InsertLocation::AtEnd));
        let out = b.emit_param(Some(out_ty))?;
        let m = b.module();
        let mut returns = Vec::new();
        for block in m.children(func)? {
            for id in m.children(block)? {
                if m.require(id)?.op() == IrOp::Return {
                    returns.push(id);
                }
            }
        }
        for ret in returns {
            let value = b
                .module()
                .require(ret)?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?;
            b.set_insert_location(InsertLocation::Before(ret));
            b.emit_store(out, value)?;
            b.emit_return()?;
            assert!(b.module().require(ret)?.first_use().is_none());
            b.retire_siblings(&[ret])?;
        }

        // A function can also be used as an argument. Rewrite only calls for
        // which this function is the direct callee.
        let m = b.module();
        let mut calls = Vec::new();
        for edge in m.uses(func)? {
            if let Some(call) = m.match_id_through_attributed_type(Some(edge.user), |op| {
                op.main_op() == IrOp::Call
            })? && m.require(call)?.operand(0) == Some(func)
            {
                calls.push(call);
            }
        }
        for call in calls {
            b.set_insert_location(InsertLocation::Before(call));
            let tmp = b.emit_var(array, None)?;
            let mut args = b
                .module()
                .require(call)?
                .operands()
                .skip(1)
                .collect::<Vec<_>>();
            args.push(Some(tmp));
            b.emit_call(Some(void), func, &args)?;
            let load = b.emit_load(tmp)?;
            b.replace_uses(call, load)?;
            b.retire_siblings(&[call])?;
        }
        Ok(())
    })
}

pub fn legalize_array_return_type(module: &mut IrModule) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            let m = b.module();
            if let Some(func) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
                && let Some(result) = m.function_result_type(func)?
                && m.require(result)?.op() == IrOp::ArrayType
            {
                make_func_return_via_out_param(b, func)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(())
    })
}
