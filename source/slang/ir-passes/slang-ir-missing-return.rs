// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-missing-return.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{IrDiagnosticError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_text_util::{LANGUAGE_VERSION_202C, compile_target as target, compile_target_name},
};

// Shared target predicate from layout-and-binding/slang-type-layout.cpp.
pub(crate) fn is_wgpu_target(target: i32) -> bool {
    matches!(
        target,
        target::WGSL | target::WGSL_SPIRV | target::WGSL_SPIRV_ASM
    )
}

pub(crate) fn is_khronos_target(target: i32) -> bool {
    matches!(target, target::GLSL | target::SPIRV | target::SPIRV_ASM)
}

pub fn check_for_missing_returns(
    module: &IrModule,
    sink: &mut DiagnosticSink,
    language_version: i32,
    target: i32,
    diagnose_warning: bool,
) -> Result<(), IrDiagnosticError> {
    let requires_return = is_khronos_target(target) || is_wgpu_target(target);
    let mut pending = vec![module.root()];
    while let Some(id) = pending.pop() {
        if let Some(code) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })? {
            for block in module.children(code)? {
                let Some(terminator) = module.block_terminator(block)? else {
                    continue;
                };
                let inst = module.require(terminator)?;
                if inst.op().main_op() != IrOp::MissingReturn {
                    continue;
                }
                let location = ("location", DiagnosticValue::Location(inst.source_loc));
                if language_version >= LANGUAGE_VERSION_202C {
                    emit_generated(sink, b"missingReturnNotAllowedInSlang202c", &[location])?;
                } else if requires_return {
                    emit_generated(
                        sink,
                        b"missingReturnError",
                        &[
                            (
                                "targetName",
                                DiagnosticValue::Bytes(compile_target_name(target)),
                            ),
                            location,
                        ],
                    )?;
                } else if diagnose_warning {
                    emit_generated(sink, b"missingReturn", &[location])?;
                }
            }
        }
        let start = pending.len();
        pending.extend(module.decorations_and_children(id)?);
        pending[start..].reverse();
    }
    Ok(())
}
