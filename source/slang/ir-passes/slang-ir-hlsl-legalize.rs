// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-hlsl-legalize.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilitySet,
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util_hlsl::{
        get_barrier_flag_value_inst, is_barrier_flag_getter_op, is_valid_barrier_memory_type_flags,
        is_valid_barrier_semantic_flags,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
};

fn validate_inst(
    m: &IrModule,
    id: InstId,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let inst = m.require(id)?;
    if is_barrier_flag_getter_op(inst.op()) {
        let lit = get_barrier_flag_value_inst(m, inst.required_operand(0)?)?;
        let flags = m
            .int_literal_value(Some(lit))?
            .ok_or(IrError::InvalidPayload)? as u32;
        let error: Option<&[u8]> = match inst.op() {
            IrOp::GetEnumBarrierMemoryTypeFlags if !is_valid_barrier_memory_type_flags(flags) => {
                Some(b"invalidBarrierMemoryTypeFlagsValue")
            }
            IrOp::GetEnumBarrierSemanticFlags if !is_valid_barrier_semantic_flags(flags) => {
                Some(b"invalidBarrierSemanticFlagsValue")
            }
            _ => None,
        };
        if let Some(name) = error {
            let value = format!("0x{flags:X}");
            emit_generated(
                sink,
                name,
                &[
                    ("value", DiagnosticValue::Bytes(value.as_bytes())),
                    ("location", DiagnosticValue::Location(inst.source_loc)),
                ],
            )?;
        }
    }
    for child in m.children(id)? {
        validate_inst(m, child, sink)?;
    }
    Ok(())
}

pub fn validate_barrier_flags_for_hlsl(
    m: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    for global in m.children(m.root())? {
        match m.require(global)?.op() {
            IrOp::Func | IrOp::Generic => {
                if let Some(func) = m.global_function_or_generic_result(global)? {
                    for block in m.children(func)? {
                        for inst in m.children(block)? {
                            validate_inst(m, inst, sink)?;
                        }
                    }
                }
            }
            op if is_barrier_flag_getter_op(op) => validate_inst(m, global, sink)?,
            _ => {}
        }
    }
    Ok(())
}

fn preventing_modifier_loc(m: &IrModule, func: InstId) -> Result<SourceLoc, IrError> {
    for kind in [IrOp::HLSLExportDecoration, IrOp::NoRefInlineDecoration] {
        if let Some(id) = m.find_decoration(func, kind)? {
            return Ok(m.require(id)?.source_loc);
        }
    }
    unreachable!("groupshared parameter survived inlining without a modifier preventing it")
}

pub fn validate_group_shared_params_for_hlsl(
    m: &IrModule,
    target: &CapabilitySet,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    for global in m.children(m.root())? {
        let Some(func) =
            m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        if !m.is_definition(func)? || m.find_target_intrinsic_definition(func, target)?.is_some() {
            continue;
        }
        for param in m.entry_params(func)? {
            if m.match_through_attributed_type(m.rate(param)?, |op| {
                op.main_op() == IrOp::GroupSharedRate
            })?
            .is_none()
                || m.find_decoration(param, IrOp::HLSLMeshPayloadDecoration)?
                    .is_some()
            {
                continue;
            }
            let function = m.diagnostic_subject(func)?;
            let parameter = m.diagnostic_subject(param)?;
            emit_generated(
                sink,
                b"groupsharedParameterOfNonInlinableFunctionOnHlsl",
                &[
                    ("func", DiagnosticValue::IrInst(&function)),
                    ("param", DiagnosticValue::IrInst(&parameter)),
                    (
                        "modifierLocation",
                        DiagnosticValue::Location(preventing_modifier_loc(m, func)?),
                    ),
                    (
                        "location",
                        DiagnosticValue::Location(m.require(param)?.source_loc),
                    ),
                ],
            )?;
        }
    }
    Ok(())
}
