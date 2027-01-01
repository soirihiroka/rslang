// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-glsl-ssbo-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::struct_fields,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use indexmap::{IndexMap, IndexSet};

fn ssbo(m: &IrModule, value: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(value, |op| {
        op.main_op() == IrOp::GLSLShaderStorageBufferType
    })
}

enum Contents {
    Array {
        key: InstId,
        element: Option<InstId>,
    },
    Record(InstId),
}

fn collect(b: &mut IrBuilder<'_>, arrays: bool) -> Result<IndexMap<InstId, Contents>, IrError> {
    let mut types = IndexMap::new();
    b.process_all_insts(|b, id| -> Result<(), IrError> {
        let m = b.module();
        let Some(buffer) = ssbo(m, Some(id))? else {
            return Ok(());
        };
        let backing = m.require(buffer)?.checked_operand(0)?;
        let Some(record) =
            m.match_id_through_attributed_type(backing, |op| op.main_op() == IrOp::StructType)?
        else {
            return Ok(());
        };
        let fields = struct_fields(m, record)?.collect::<Result<Vec<_>, _>>()?;
        let tail = fields.last().and_then(|&(_, ty)| ty);
        let array =
            m.match_through_attributed_type(tail, |op| op.main_op() == IrOp::UnsizedArrayType)?;
        if arrays {
            if let ([(member, _)], Some(array)) = (fields.as_slice(), array) {
                let key = m.require(*member)?.required_operand(0)?;
                let element = array.checked_operand(0)?;
                types.insert(buffer, Contents::Array { key, element });
            }
        } else if array.is_none() {
            types.insert(buffer, Contents::Record(record));
        }
        Ok(())
    })?;
    Ok(types)
}

fn replace_type(
    b: &mut IrBuilder<'_>,
    old: InstId,
    op: IrOp,
    operands: &[Option<InstId>],
) -> Result<(), IrError> {
    b.set_insert_after(old)?;
    let new = b.get_type(op, operands)?;
    b.replace_uses(old, new)?;
    b.retire_siblings(&[old])
}

fn lower_arrays(b: &mut IrBuilder<'_>) -> Result<(), IrError> {
    for (buffer, contents) in collect(b, true)? {
        let Contents::Array { key, element } = contents else {
            unreachable!()
        };
        let layout = b.module().require(buffer)?.operands().nth(1).flatten();
        replace_type(
            b,
            buffer,
            IrOp::HLSLRWStructuredBufferType,
            &[element, layout],
        )?;
        let mut indexes = IndexMap::new();
        let m = b.module();
        for edge in m.uses(key)? {
            let Some(field) = m.match_through_attributed_type(Some(edge.user), |op| {
                op.main_op() == IrOp::FieldAddress
            })?
            else {
                if m.match_through_attributed_type(Some(edge.user), |op| {
                    op.main_op() == IrOp::StructField
                })?
                .is_some()
                {
                    continue;
                }
                return Err(IrError::InvalidInstruction);
            };
            for usage in m.uses(edge.user)? {
                let address = m
                    .match_id_through_attributed_type(Some(usage.user), |op| {
                        op.main_op() == IrOp::GetElementPtr
                    })?
                    .ok_or(IrError::InvalidInstruction)?;
                let inst = m.require(address)?;
                if inst.required_operand(0)? != edge.user {
                    return Err(IrError::InvalidOperand);
                }
                indexes.insert(
                    address,
                    (field.required_operand(0)?, inst.checked_operand(1)?),
                );
            }
        }
        for (address, (base, index)) in indexes {
            b.set_insert_location(InsertLocation::Before(address));
            let new = b.emit_rw_structured_buffer_get_element_ptr(base, index)?;
            b.replace_uses(address, new)?;
            b.retire_siblings(&[address])?;
        }
    }
    Ok(())
}

fn lower_records(b: &mut IrBuilder<'_>) -> Result<(), IrError> {
    let types = collect(b, false)?;
    let mut variables = IndexSet::new();
    b.process_all_insts(|b, id| -> Result<(), IrError> {
        let m = b.module();
        if ssbo(m, m.data_type(id)?)?.is_some_and(|ty| types.contains_key(&ty)) {
            variables.insert(id);
        }
        Ok(())
    })?;
    for (buffer, contents) in types {
        let Contents::Record(record) = contents else {
            unreachable!()
        };
        replace_type(b, buffer, IrOp::HLSLRWStructuredBufferType, &[Some(record)])?;
    }
    for var in variables {
        b.traverse_uses(var, |b, edge| {
            // Metadata outside a code block refers to the buffer identity.
            let m = b.module();
            if m.match_through_attributed_type(m.require(edge.user)?.parent(), |op| {
                op.main_op() == IrOp::Block
            })?
            .is_none()
            {
                return Ok(());
            }
            b.set_insert_location(InsertLocation::Before(edge.user));
            let zero = b.get_default_int_value(0)?;
            let first = b.emit_rw_structured_buffer_get_element_ptr(var, zero)?;
            b.set_use_exact(edge, Some(first))
        })?;
    }
    Ok(())
}

fn diagnose_remaining(
    b: &mut IrBuilder<'_>,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    b.process_all_insts(|b, id| -> Result<(), IrDiagnosticError> {
        let m = b.module();
        if let Some(ty) = ssbo(m, Some(id))? {
            let location = DiagnosticValue::Location(m.require(ty)?.source_loc);
            emit_generated(sink, b"unhandledGlslSsboType", &[("location", location)])?;
        }
        Ok(())
    })
}

pub fn lower_glsl_shader_storage_buffer_objects_to_structured_buffers(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        lower_arrays(b)?;
        lower_records(b)?;
        diagnose_remaining(b, sink)
    })
}

pub fn lower_glsl_shader_storage_buffer_objects_to_pointers(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            if let Some(buffer) = ssbo(b.module(), Some(id))? {
                let element = b.module().require(buffer)?.checked_operand(0)?;
                replace_type(b, buffer, IrOp::PtrType, &[element])?;
            }
            Ok(())
        })?;
        diagnose_remaining(b, sink)
    })
}
