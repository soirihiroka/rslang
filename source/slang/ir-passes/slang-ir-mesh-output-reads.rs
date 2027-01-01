// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-mesh-output-reads.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use std::collections::HashSet;

fn derived_from_mesh_output(m: &IrModule, mut value: Option<InstId>) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    while let Some(id) = m.match_id_through_attributed_type(value, |op| {
        matches!(
            op.main_op(),
            IrOp::MeshOutputRef | IrOp::GetElementPtr | IrOp::FieldAddress
        )
    })? {
        let inst = m.require(id)?;
        if inst.op().main_op() == IrOp::MeshOutputRef {
            return Ok(true);
        }
        if !visited.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        value = inst.operands().next().ok_or(IrError::InvalidOperand)?;
    }
    Ok(false)
}

fn check(m: &IrModule, sink: &mut DiagnosticSink, id: InstId) -> Result<(), IrDiagnosticError> {
    let inst = m.require(id)?;
    let mut operands = inst.operands();
    match inst.op() {
        IrOp::Load => {
            if derived_from_mesh_output(m, operands.next().ok_or(IrError::InvalidOperand)?)? {
                let subject = m.diagnostic_subject(id)?;
                emit_generated(
                    sink,
                    b"cannotReadFromMeshShaderOutput",
                    &[("inst", Value::IrInst(&subject))],
                )?;
            }
        }
        IrOp::Call => {
            let callee = inst.required_operand(0)?;
            let Some(ty) = m
                .match_id_through_attributed_type(m.require(callee)?.full_type(), |op| {
                    op.main_op() == IrOp::FuncType
                })?
            else {
                return Ok(());
            };
            for (arg, param) in operands.skip(1).zip(m.function_type_params(ty)?) {
                let param = m.require(param.ok_or(IrError::InvalidOperand)?)?;
                if param.op() != IrOp::OutParamType && derived_from_mesh_output(m, arg)? {
                    emit_generated(
                        sink,
                        b"invalidParameterPassingModeForWriteOnlyReference",
                        &[("location", Value::Location(inst.source_loc))],
                    )?;
                    break;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn check_for_mesh_output_reads(
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut pending = vec![module.root()];
    while let Some(id) = pending.pop() {
        if let Some(code) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })? {
            for block in module.children(code)? {
                for inst in module.children(block)? {
                    check(module, sink, inst)?;
                }
            }
        }
        let start = pending.len();
        pending.extend(module.children(id)?);
        pending[start..].reverse();
    }
    Ok(())
}
