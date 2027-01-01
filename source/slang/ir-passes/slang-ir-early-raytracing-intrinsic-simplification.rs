// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-early-raytracing-intrinsic-simplification.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::HashMap;

pub fn is_ray_tracing_location_operand(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::SPIRVAsmOperandRayPayloadFromLocation
            | IrOp::SPIRVAsmOperandRayAttributeFromLocation
            | IrOp::SPIRVAsmOperandRayCallableFromLocation
    )
}

type RayObjects = HashMap<(IrOp, i32), InstId>;

fn resolve(
    b: &mut IrBuilder<'_>,
    sink: &mut DiagnosticSink,
    globals: &RayObjects,
    op: IrOp,
    operand: InstId,
) -> Result<InstId, IrDiagnosticError> {
    let location = DiagnosticValue::Location(b.module().require(operand)?.source_loc);
    let index = if let Some(value) = b.module().int_literal_value(Some(operand))? {
        let index = value as i32;
        if let Some(&global) = globals.get(&(op, index)) {
            return Ok(global);
        }
        index
    } else {
        emit_generated(
            sink,
            b"expectedIntegerConstantNotConstant",
            &[("location", location)],
        )?;
        -1
    };
    let zero = b.get_default_int_value(0)?;
    emit_generated(
        sink,
        b"expectedRayTracingPayloadObjectAtLocationButMissing",
        &[
            (
                "payloadLocation",
                DiagnosticValue::Integer(i64::from(index)),
            ),
            ("location", location),
        ],
    )?;
    Ok(zero)
}

fn rewrite_assembly(
    b: &mut IrBuilder<'_>,
    assembly: InstId,
    sink: &mut DiagnosticSink,
    globals: &RayObjects,
) -> Result<(), IrDiagnosticError> {
    let mut cursor = b.module().children(assembly)?.next();
    while let Some(id) = cursor {
        let inst = b.module().require(id)?;
        // Retirement clears the links of this operand, including its successor.
        cursor = inst.next();
        let op = inst.op();
        if is_ray_tracing_location_operand(op) {
            let operand = inst.required_operand(0)?;
            let value = resolve(b, sink, globals, op, operand)?;
            let replacement = b.with_insert_location(InsertLocation::Before(id), |b| {
                b.emit_spirv_asm_operand_inst(value)
            })?;
            b.replace_uses(id, replacement)?;
            b.retire_siblings(&[id])?;
        }
    }
    Ok(())
}

/// Resolve Vulkan assembly locations within functions. Payloads, hit
/// attributes and callable data have independent location spaces.
pub fn replace_location_intrinsics_with_raytracing_object(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut globals = RayObjects::new();
    let mut work = Vec::new();
    for global in module.children(module.root())? {
        match module.require(global)?.op() {
            IrOp::GlobalParam | IrOp::GlobalVar => {
                for id in module.decorations(global)? {
                    let decoration = module.require(id)?;
                    let role = match decoration.op() {
                        IrOp::VulkanRayPayloadDecoration | IrOp::VulkanRayPayloadInDecoration => {
                            IrOp::SPIRVAsmOperandRayPayloadFromLocation
                        }
                        IrOp::VulkanHitObjectAttributesDecoration => {
                            IrOp::SPIRVAsmOperandRayAttributeFromLocation
                        }
                        IrOp::VulkanCallablePayloadDecoration
                        | IrOp::VulkanCallablePayloadInDecoration => {
                            IrOp::SPIRVAsmOperandRayCallableFromLocation
                        }
                        _ => continue,
                    };
                    let index = module.int_value(decoration.required_operand(0)?)? as i32;
                    globals.insert((role, index), global);
                }
            }
            IrOp::Func => work.push(global),
            _ => {}
        }
    }
    work.reverse();
    IrBuilder::new(module).transact_result(|b| {
        while let Some(id) = work.pop() {
            if b.module()
                .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::SPIRVAsm)?
                .is_some()
            {
                rewrite_assembly(b, id, sink, &globals)?;
            }
            let start = work.len();
            work.extend(b.module().children(id)?);
            work[start..].reverse();
        }
        Ok(())
    })
}
