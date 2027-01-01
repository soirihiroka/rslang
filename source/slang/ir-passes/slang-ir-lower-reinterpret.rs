// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-reinterpret.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_any_value_marshalling::any_value_size_in_builder,
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
    ir_util::is_generic_parameter,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::{HashMap, HashSet};

fn contains_unresolved_generic(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let mut work = vec![ty];
    let mut seen = HashSet::new();
    while let Some(id) = work.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = m.require(id)?;
        if matches!(
            node.op(),
            IrOp::GlobalGenericParam | IrOp::LookupWitnessMethod | IrOp::AssociatedType
        ) || is_generic_parameter(m, id)?
        {
            return Ok(true);
        }
        if let Some(specialization) =
            m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Specialize)?
        {
            // The generic itself need not be resolved, only its arguments.
            work.extend(specialization.operands().skip(1).flatten());
        } else if !matches!(node.op(), IrOp::WitnessTable | IrOp::WitnessTableEntry) {
            work.extend(node.operands().flatten());
        }
    }
    Ok(false)
}

fn reinterpret(
    b: &mut IrBuilder<'_>,
    id: InstId,
    target: LayoutTarget,
    sink: &mut DiagnosticSink,
) -> Result<Option<InstId>, IrDiagnosticError> {
    let m = b.module();
    let inst = m.require(id)?;
    let source = inst.source_loc;
    let val = inst.required_operand(0)?;
    let from = m.data_type(val)?.ok_or(IrError::InvalidOperand)?;
    let to = m.data_type(id)?.ok_or(IrError::InvalidOperand)?;
    if from == to {
        return Ok(Some(val));
    }
    let from_size = any_value_size_in_builder(b, from, target)?;
    let to_size = any_value_size_in_builder(b, to, target)?;
    if from_size < 0 || to_size < 0 {
        let m = b.module();
        if !contains_unresolved_generic(m, from)? && !contains_unresolved_generic(m, to)? {
            for (ty, size) in [(from, from_size), (to, to_size)] {
                if size < 0 {
                    let subject = m.diagnostic_subject(ty)?;
                    emit_generated(
                        sink,
                        b"typeCannotBePackedIntoAnyValue",
                        &[
                            ("type", DiagnosticValue::IrInst(&subject)),
                            ("location", DiagnosticValue::Location(source)),
                        ],
                    )?;
                }
            }
        }
        return Ok(None);
    }
    let any = b.get_any_value_type(from_size.max(to_size))?;
    let bits = b.emit_pack_any_value(any, val)?;
    Ok(Some(b.emit_unpack_any_value(to, bits)?))
}

fn optional_helper(b: &mut IrBuilder<'_>, from: InstId, to: InstId) -> Result<InstId, IrError> {
    let dest = b.module().require(to)?.required_operand(0)?;
    let func = b.create_func()?;
    b.add_name_hint_decoration(func, b"reinterpretOptional")?;
    let sig = b.get_func_type(to, &[from], None)?;
    b.set_full_type(func, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(func));
    let entry = b.emit_block()?;
    let param = b.emit_param(Some(from))?;
    let has_value = b.emit_optional_has_value(param)?;
    let some = b.emit_block()?;
    let none = b.emit_block()?;
    let merge = b.emit_block()?;
    b.set_insert_location(InsertLocation::AtEnd(entry));
    b.emit_if_else(has_value, some, none, merge)?;
    b.set_insert_location(InsertLocation::AtEnd(some));
    let extracted = b.emit_get_optional_value(param)?;
    let converted = b.emit_reinterpret(dest, extracted)?;
    let wrapped = b.emit_make_optional_value(to, converted)?;
    b.emit_return_value(Some(wrapped))?;
    b.set_insert_location(InsertLocation::AtEnd(none));
    let empty = b.emit_make_optional_none(to)?;
    b.emit_return_value(Some(empty))?;
    b.set_insert_location(InsertLocation::AtEnd(merge));
    b.emit_unreachable()?;
    Ok(func)
}

fn rewrite(
    module: &mut IrModule,
    op: IrOp,
    mut process: impl FnMut(&mut IrBuilder<'_>, InstId) -> Result<Option<InstId>, IrDiagnosticError>,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        b.process_all_insts(|b, id| {
            if b.module().require(id)?.op() == op {
                b.set_insert_location(InsertLocation::Before(id));
                if let Some(replacement) = process(b, id)? {
                    b.replace_uses(id, replacement)?;
                    b.retire_siblings(&[id])?;
                }
            }
            Ok(())
        })
    })
}

pub fn lower_reinterpret_optional(
    module: &mut IrModule,
    _target: LayoutTarget,
    _sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrDiagnosticError> {
    let mut helpers = HashMap::new();
    rewrite(module, IrOp::ReinterpretOptional, |b, id| {
        let m = b.module();
        let operand = m.require(id)?.required_operand(0)?;
        let optional = |inst| {
            m.match_id_through_attributed_type(m.data_type(inst)?, |op| {
                op.main_op() == IrOp::OptionalType
            })?
            .ok_or(IrError::InvalidOperand)
        };
        let from = optional(operand)?;
        let to = optional(id)?;
        let helper = if let Some(&func) = helpers.get(&(from, to)) {
            func
        } else {
            let func = optional_helper(b, from, to)?;
            helpers.insert((from, to), func);
            b.set_insert_location(InsertLocation::Before(id));
            func
        };
        Ok(Some(b.emit_call(Some(to), helper, &[Some(operand)])?))
    })
}

pub fn lower_reinterpret(
    module: &mut IrModule,
    target: LayoutTarget,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    rewrite(module, IrOp::Reinterpret, |b, id| {
        reinterpret(b, id, target, sink)
    })
}
