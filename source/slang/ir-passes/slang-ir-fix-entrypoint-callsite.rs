// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-fix-entrypoint-callsite.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
};

fn clone_for_call(b: &mut IrBuilder<'_>, entry: InstId) -> Result<InstId, IrError> {
    b.set_insert_location(InsertLocation::Before(entry));
    let copy =
        clone_inst(&mut IrCloneEnv::default(), b, entry)?.ok_or(IrError::InvalidInstruction)?;
    let mut remove = Vec::new();
    for decor in b.module().decorations(copy)? {
        if matches!(
            b.module().require(decor)?.op(),
            IrOp::EntryPointDecoration
                | IrOp::CudaKernelDecoration
                | IrOp::LayoutDecoration
                | IrOp::NumThreadsDecoration
                | IrOp::ImportDecoration
                | IrOp::ExportDecoration
                | IrOp::UserExternDecoration
                | IrOp::PublicDecoration
                | IrOp::KeepAliveDecoration
                | IrOp::HLSLExportDecoration
                | IrOp::DllImportDecoration
                | IrOp::DllExportDecoration
                | IrOp::ExternCDecoration
                | IrOp::ExternCppDecoration
                | IrOp::CudaDeviceExportDecoration
                | IrOp::DownstreamModuleExportDecoration
                | IrOp::DownstreamModuleImportDecoration
        ) {
            remove.push(decor);
        }
    }
    b.retire_siblings(&remove)?;
    Ok(copy)
}

fn redirect_calls(b: &mut IrBuilder<'_>, entry: InstId) -> Result<(), IrError> {
    let mut clone = None;
    b.traverse_uses(entry, |b, edge| {
        // An entry point can itself be an argument. Only the callee use
        // should create the ordinary function or change the call target.
        if edge.slot != UseSlot::Operand(0)
            || b.module().require(edge.user)?.op().main_op() != IrOp::Call
        {
            return Ok(());
        }
        let callee = match clone {
            Some(id) => id,
            None => {
                let id = clone_for_call(b, entry)?;
                clone = Some(id);
                id
            }
        };
        b.replace_operand(edge, Some(callee))?;
        let m = b.module();
        assert!(
            m.match_through_attributed_type(m.data_type(callee)?, |op| op.main_op()
                == IrOp::FuncType)?
                .is_some()
        );
        let params = m.entry_params(callee)?.collect::<Vec<_>>();
        let call = edge.user;
        if params.len() + 1 != m.require(call)?.operand_count() as usize {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(call));
        for (i, param) in params.into_iter().enumerate() {
            let m = b.module();
            let Some(borrow) = m.match_through_attributed_type(m.data_type(param)?, |op| {
                op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
            })?
            else {
                continue;
            };
            let arg = m.require(call)?.required_operand(i + 1)?;
            if m.match_through_attributed_type(m.data_type(arg)?, |op| {
                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
            })?
            .is_none()
            {
                let tmp = b.emit_var(borrow.required_operand(0)?, None)?;
                b.emit_store(tmp, arg)?;
                b.replace_operand(
                    UseId {
                        user: call,
                        slot: UseSlot::Operand(i as u32 + 1),
                    },
                    Some(tmp),
                )?;
            }
        }
        Ok(())
    })
}

pub fn fix_entry_point_callsites_for_func(m: &mut IrModule, entry: InstId) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| redirect_calls(b, entry))
}

pub fn fix_entry_point_callsites(m: &mut IrModule) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            let m = b.module();
            if m.find_decoration(id, IrOp::EntryPointDecoration)?.is_some()
                || m.find_decoration(id, IrOp::CudaKernelDecoration)?.is_some()
            {
                redirect_calls(b, id)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(())
    })
}
