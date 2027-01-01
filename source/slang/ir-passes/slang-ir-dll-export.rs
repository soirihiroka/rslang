// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-dll-export.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_marshal_native_call::{
        generate_dll_export_wrapper_func, is_function_signature_valid_for_native_call,
    },
    ir_util::remove_linkage_decorations_with_builder,
};

fn export(b: &mut IrBuilder<'_>, func: InstId, decoration: InstId) -> Result<(), IrError> {
    let wrapper = generate_dll_export_wrapper_func(b, func)?;
    b.insert_with_undo(decoration, InsertLocation::AtStart(wrapper))?;
    let name = b.module().require(decoration)?.required_operand(0)?;
    let text = b.module().matched_string_value(name)?.to_owned();
    let symbol = b.get_string_value(&text)?;
    b.add_decoration(wrapper, IrOp::NameHintDecoration, &[Some(symbol)])?;
    b.add_decoration(wrapper, IrOp::ExternCppDecoration, &[Some(symbol)])?;
    for op in [
        IrOp::PublicDecoration,
        IrOp::KeepAliveDecoration,
        IrOp::HLSLExportDecoration,
    ] {
        b.add_decoration(wrapper, op, &[])?;
    }
    remove_linkage_decorations_with_builder(b, func)
}

/// Collect candidates before inserting wrappers that inherit export decorations.
pub fn generate_dll_export_funcs(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut candidates = Vec::new();
    for id in module.children(module.root())? {
        if module.require(id)?.op() == IrOp::Func
            && let Some(decoration) = module
                .find_decoration_matching(id, |op| op.main_op() == IrOp::DllExportDecoration)?
        {
            candidates.push((id, decoration));
        }
    }
    for (func, decoration) in candidates {
        if is_function_signature_valid_for_native_call(module, func, sink)? {
            IrBuilder::new(module).transact(|b| export(b, func, decoration))?;
        }
    }
    Ok(())
}
