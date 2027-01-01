// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-optional-none-usage.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{IrDiagnosticError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};

pub fn check_for_optional_none_usage(
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    for global in module.children(module.root())? {
        let function = match module.require(global)?.op() {
            IrOp::Func => global,
            IrOp::Generic => {
                let result = module.generic_return_value(global)?;
                let Some(func) = module
                    .match_id_through_attributed_type(result, |op| op.main_op() == IrOp::Func)?
                else {
                    continue;
                };
                func
            }
            _ => continue,
        };
        for block in module.children(function)? {
            for id in module.children(block)? {
                let inst = module.require(id)?;
                if inst.op() != IrOp::GetOptionalValue
                    || module.require(inst.required_operand(0)?)?.op() != IrOp::MakeOptionalNone
                {
                    continue;
                }
                let ty = module.diagnostic_subject(module.data_type(id)?)?;
                emit_generated(
                    sink,
                    b"accessingValueOfNoneOptional",
                    &[
                        ("type", DiagnosticValue::IrInst(&ty)),
                        ("location", DiagnosticValue::Location(inst.source_loc)),
                    ],
                )?;
            }
        }
    }
    Ok(())
}
