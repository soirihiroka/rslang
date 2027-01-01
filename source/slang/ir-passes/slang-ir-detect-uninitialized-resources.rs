// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-detect-uninitialized-resources.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::struct_field_types,
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use std::collections::HashMap;

fn resource(op: IrOp) -> bool {
    op.is_in(IrOp::FirstResourceType, IrOp::LastResourceType)
}

fn resource_name(m: &IrModule, ty: Option<InstId>) -> Result<&'static [u8], IrError> {
    let Some(inst) =
        m.match_through_attributed_type(ty, |op| op.main_op() != IrOp::AttributedType)?
    else {
        return Ok(b"resource");
    };
    Ok(match inst.op().main_op() {
        IrOp::TextureType => b"texture",
        IrOp::SamplerStateType => b"sampler",
        op if op.is_in(
            IrOp::FirstHLSLStructuredBufferTypeBase,
            IrOp::LastHLSLStructuredBufferTypeBase,
        ) =>
        {
            b"buffer"
        }
        _ => b"resource",
    })
}

#[derive(Default)]
struct ResourceTypes {
    // An in-progress type cannot occur inside its own by-value fields.
    cache: HashMap<InstId, Option<bool>>,
}

impl ResourceTypes {
    fn contains(&mut self, m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
        let Some(id) = ty else { return Ok(false) };
        if let Some(value) = self.cache.get(&id) {
            return value.ok_or(IrError::CyclicDependency);
        }
        self.cache.insert(id, None);
        let mut found = false;
        if let Some(inner) =
            m.match_id_through_attributed_type(ty, |op| op.main_op() != IrOp::AttributedType)?
        {
            let inst = m.require(inner)?;
            match inst.op().main_op() {
                op if resource(op) => found = true,
                IrOp::StructType => {
                    for field in struct_field_types(m, inner)? {
                        if self.contains(m, field?)? {
                            found = true;
                            break;
                        }
                    }
                }
                IrOp::ArrayType | IrOp::VectorType | IrOp::MatrixType => {
                    found = self.contains(m, inst.checked_operand(0)?)?
                }
                _ => {}
            }
        }
        self.cache.insert(id, Some(found));
        Ok(found)
    }

    fn uninitialized(&mut self, m: &IrModule, arg: InstId) -> Result<bool, IrError> {
        let Some(id) = m.match_id_through_attributed_type(Some(arg), |op| {
            op.main_op() == IrOp::MakeStruct || op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
        })?
        else {
            return Ok(false);
        };
        let inst = m.require(id)?;
        if inst.op() == IrOp::MakeStruct {
            return Ok(inst.operand_count() == 0 && self.contains(m, m.data_type(id)?)?);
        }
        // The undefined check tests the matched opcode but reads the original argument.
        self.contains(m, m.data_type(arg)?)
    }
}

fn diagnose(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    call: InstId,
    callee: InstId,
    arg: InstId,
) -> Result<(), IrDiagnosticError> {
    let ty = m.data_type(arg)?;
    let location = Value::Location(m.require(call)?.source_loc);
    let result = match m
        .match_through_attributed_type(m.data_type(callee)?, |op| op.main_op() == IrOp::FuncType)?
    {
        Some(sig) => sig.checked_operand(0)?,
        None => None,
    };
    let Some(record) =
        m.match_id_through_attributed_type(result, |op| op.main_op() == IrOp::StructType)?
    else {
        emit_generated(
            sink,
            b"cannotDefaultInitializeResource",
            &[
                ("resourceName", Value::Bytes(resource_name(m, ty)?)),
                ("location", location),
            ],
        )?;
        return Ok(());
    };
    let name = m.name_hint(record)?.unwrap_or(b"<unnamed>");
    if m.match_through_attributed_type(ty, resource)?.is_some() {
        emit_generated(
            sink,
            b"cannotDefaultInitializeStructWithUninitializedResource",
            &[
                ("structName", Value::Bytes(name)),
                ("resourceName", Value::Bytes(resource_name(m, ty)?)),
                ("location", location),
            ],
        )?;
        let definition = m.require(record)?.source_loc;
        if definition.is_valid() {
            emit_generated(
                sink,
                b"seeDefinitionOfStruct",
                &[
                    ("name", Value::Bytes(name)),
                    ("location", Value::Location(definition)),
                ],
            )?;
        }
    } else {
        emit_generated(
            sink,
            b"cannotDefaultInitializeStructContainingResources",
            &[("structName", Value::Bytes(name)), ("location", location)],
        )?;
    }
    Ok(())
}

/// Diagnose each uninitialized resource argument of a constructor, in source IR order.
pub fn detect_uninitialized_resources(
    m: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut types = ResourceTypes::default();
    m.visit_children_preorder(m.root(), |id| {
        let Some(call) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
        else {
            return Ok(());
        };
        let inst = m.require(call)?;
        let Some(callee) = inst.checked_operand(0)? else {
            return Ok(());
        };
        if m.find_decoration_matching(callee, |op| op.main_op() == IrOp::ConstructorDecoration)?
            .is_none()
        {
            return Ok(());
        }
        for arg in inst.operands().skip(1).flatten() {
            if types.uninitialized(m, arg)? {
                diagnose(m, sink, call, callee, arg)?;
            }
        }
        Ok(())
    })
}
