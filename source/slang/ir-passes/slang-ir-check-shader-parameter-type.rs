// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-shader-parameter-type.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_layout::is_metal_target,
    ir_util::struct_field_types,
    legalize_types::is_resource_type,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::HashSet;

fn is_or_contains(
    m: &IrModule,
    root: Option<InstId>,
    predicate: impl Fn(&IrModule, Option<InstId>) -> Result<bool, IrError>,
) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    let mut work = vec![Ok(root)];
    while let Some(item) = work.pop() {
        let ty = item?;
        if !visited.insert(ty) {
            continue;
        }
        if predicate(m, ty)? {
            return Ok(true);
        }
        if let Some(structure) =
            m.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::StructType)?
        {
            let start = work.len();
            work.extend(struct_field_types(m, structure)?);
            work[start..].reverse();
        }
    }
    Ok(false)
}

fn element_type(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    let operand = m
        .require(id)?
        .operands()
        .next()
        .ok_or(IrError::InvalidOperand)?;
    m.match_id_through_attributed_type(operand, is_ir_type_op)
}

fn invalid_parameter_block(
    m: &IrModule,
    element: Option<InstId>,
) -> Result<Option<&'static [u8]>, IrError> {
    // A subpass input anywhere in the struct takes precedence over a
    // resource inside an earlier constant buffer.
    if is_or_contains(m, element, |m, ty| {
        Ok(
            m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::SubpassInputType)?
                .is_some(),
        )
    })? {
        return Ok(Some(b"subpassInputInParameterBlockNotAllowedOnMetal"));
    }
    if is_or_contains(m, element, |m, ty| {
        let ty = ty.ok_or(IrError::InvalidOperand)?;
        if m.require(ty)?.op() != IrOp::ConstantBufferType {
            return Ok(false);
        }
        is_or_contains(m, element_type(m, ty)?, is_resource_type)
    })? {
        return Ok(Some(
            b"resourceTypesInConstantBufferInParameterBlockNotAllowedOnMetal",
        ));
    }
    Ok(None)
}

pub fn check_for_invalid_shader_parameter_type(
    module: &IrModule,
    target: i32,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    if !is_metal_target(target) {
        return Ok(());
    }
    for id in module.children(module.root())? {
        let inst = module.require(id)?;
        if inst.op() != IrOp::ParameterBlockType {
            continue;
        }
        if let Some(name) = invalid_parameter_block(module, element_type(module, id)?)? {
            let mut location = inst.source_loc;
            for edge in module.uses(id)? {
                let user = module.require(edge.user)?;
                if user.source_loc.is_valid() {
                    location = user.source_loc;
                    break;
                }
            }
            emit_generated(
                sink,
                name,
                &[("location", DiagnosticValue::Location(location))],
            )?;
        }
    }
    Ok(())
}
