// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-com-methods.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_marshal_native_call::{
        data_type, generate_dll_export_wrapper_func, get_native_func_type,
        is_com_method_signature_valid_for_native_call, marshal_native_call,
    },
    ir_util::build_interface_requirement_dict,
};
use indexmap::IndexSet;
use std::collections::HashSet;

pub(crate) fn is_com_interface(m: &IrModule, interface: InstId) -> Result<bool, IrError> {
    Ok(
        m.find_decoration_matching(interface, |op| op.main_op() == IrOp::ComInterfaceDecoration)?
            .is_some(),
    )
}

fn process_call(
    b: &mut IrBuilder<'_>,
    call: InstId,
    callees: &mut IndexSet<InstId>,
) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(call)?;
    let lookup = inst.required_operand(0)?;
    let first = m.require(lookup)?;
    if first.op() != IrOp::LookupWitnessMethod {
        return Ok(());
    }
    let witness = first.required_operand(0)?;
    let Some(table_ty) = m.match_through_attributed_type(m.data_type(witness)?, |op| {
        op.is_in(
            IrOp::FirstWitnessTableTypeBase,
            IrOp::LastWitnessTableTypeBase,
        )
    })?
    else {
        return Ok(());
    };
    if !is_com_interface(m, table_ty.required_operand(0)?)? {
        return Ok(());
    }

    let mut table = witness;
    let mut visited = HashSet::new();
    while m.require(table)?.op() == IrOp::LookupWitnessMethod {
        if !visited.insert(table) {
            return Err(IrError::CyclicDependency);
        }
        table = m.require(table)?.required_operand(0)?;
    }
    let mut next = inst.next();
    let args = inst.operands().skip(1).collect::<Vec<_>>();
    b.set_insert_location(InsertLocation::Before(call));
    let callee = if table == witness {
        lookup
    } else {
        let key = b.module().require(lookup)?.required_operand(1)?;
        b.emit_lookup_interface_method(b.module().data_type(lookup)?, table, key)?
    };
    callees.insert(callee);
    let signature = data_type(b.module(), callee)?;
    let declared = b
        .module()
        .match_id_through_attributed_type(Some(signature), |op| op.main_op() == IrOp::FuncType)?
        .ok_or(IrError::InvalidPayload)?;
    let native = get_native_func_type(b, declared)?;
    let before = b.insertion_block()?;
    let result = marshal_native_call(b, declared, native, callee, &args)?;
    b.replace_uses(call, result)?;
    let after = b.insertion_block()?;
    if before != after {
        let block = after.ok_or(IrError::InvalidControlFlow)?;
        while let Some(id) = next {
            next = b.module().require(id)?.next();
            b.insert_with_undo(id, InsertLocation::AtEnd(block))?;
        }
    }
    b.retire_siblings(&[call])
}

fn set_entry_value(b: &mut IrBuilder<'_>, entry: InstId, value: InstId) -> Result<(), IrError> {
    b.replace_operand(
        UseId {
            user: entry,
            slot: UseSlot::Operand(1),
        },
        Some(value),
    )?;
    Ok(())
}

fn process_interface(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    if !is_com_interface(b.module(), id)? {
        return Ok(());
    }
    let entries = b.module().require(id)?.operands().collect::<Vec<_>>();
    for raw in entries {
        let Some(entry) = b.module().match_id_through_attributed_type(raw, |op| {
            op.main_op() == IrOp::InterfaceRequirementEntry
        })?
        else {
            continue;
        };
        let value = b.module().require(entry)?.checked_operand(1)?;
        if let Some(ty) = b
            .module()
            .match_id_through_attributed_type(value, |op| op.main_op() == IrOp::FuncType)?
        {
            b.set_insert_location(InsertLocation::Before(ty));
            let native = get_native_func_type(b, ty)?;
            set_entry_value(b, entry, native)?;
        }
    }
    Ok(())
}

fn process_witness(
    b: &mut IrBuilder<'_>,
    id: InstId,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let m = b.module();
    let ty = data_type(m, id)?;
    let conformance = m.require(ty)?.checked_operand(0)?;
    let Some(interface) =
        m.match_id_through_attributed_type(conformance, |op| op.main_op() == IrOp::InterfaceType)?
    else {
        return Ok(());
    };
    if !is_com_interface(m, interface)? {
        return Ok(());
    }
    let requirements = build_interface_requirement_dict(m, interface)?;
    let entries = m.children(id)?.collect::<Vec<_>>();
    for entry in entries {
        let m = b.module();
        let inst = m.require(entry)?;
        let key = inst.checked_operand(0)?;
        let Some(&requirement) = requirements.get(&key) else {
            continue;
        };
        let value = inst.checked_operand(1)?;
        let Some(func) =
            m.match_id_through_attributed_type(value, |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        if !is_com_method_signature_valid_for_native_call(m, func, sink)? {
            continue;
        }
        if m.is_type_equal(
            m.data_type(value.ok_or(IrError::InvalidOperand)?)?,
            requirement,
        )? {
            continue;
        }
        let wrapper = generate_dll_export_wrapper_func(b, func)?;
        set_entry_value(b, entry, wrapper)?;
    }
    let concrete = b.module().require(id)?.required_operand(0)?;
    b.add_decoration(concrete, IrOp::COMWitnessDecoration, &[Some(id)])?;
    Ok(())
}

/// Calls still need their original argument types when marshaling. Change
/// callee types only after visiting every call, then rewrite requirements
/// before comparing their implementations.
pub fn lower_com_methods(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        let mut callees = IndexSet::new();
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            if b.module().require(id)?.op() == IrOp::Call {
                process_call(b, id, &mut callees)?;
            }
            Ok(())
        })?;
        for callee in callees {
            b.set_insert_location(InsertLocation::Before(callee));
            let declared = b
                .module()
                .match_id_through_attributed_type(b.module().data_type(callee)?, |op| {
                    op.main_op() == IrOp::FuncType
                })?
                .ok_or(IrError::InvalidPayload)?;
            let native = get_native_func_type(b, declared)?;
            b.set_full_type(callee, native)?;
        }
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            if b.module().require(id)?.op() == IrOp::InterfaceType {
                process_interface(b, id)?;
            }
            Ok(())
        })?;
        b.process_all_insts(|b, id| -> Result<(), IrDiagnosticError> {
            if b.module().require(id)?.op() == IrOp::WitnessTable {
                process_witness(b, id, sink)?;
            }
            Ok(())
        })
    })
}
