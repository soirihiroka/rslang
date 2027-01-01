// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-bind-existentials.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, LayoutResourceKind,
    },
    ir_insts_info::IrOp,
    ir_util::find_var_layout,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};

fn bind(b: &mut IrBuilder<'_>, param: InstId, slots: &[Option<InstId>]) -> Result<(), IrError> {
    b.transact(|b| {
        let ty = b.module().require(param)?.full_type();
        if ty.is_some() || !slots.is_empty() {
            let bound = b.get_bind_existentials_type(ty, slots)?;
            b.set_data_type(param, bound)?;
        }
        // Metadata refers to the parameter's identity. Capture only the original
        // value uses, before wrapping creates new uses of the bound parameter.
        let mut uses = Vec::new();
        for edge in b.module().uses(param)? {
            if b.module()
                .match_through_attributed_type(Some(edge.user), |op| {
                    op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
                        || op.is_in(IrOp::FirstAttr, IrOp::LastAttr)
                        || op.is_in(IrOp::FirstLayout, IrOp::LastLayout)
                })?
                .is_none()
            {
                uses.push(edge);
            }
        }
        for edge in uses {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let wrapped = b.emit_wrap_existential(ty, param, slots)?;
            b.replace_operand(edge, Some(wrapped))?;
        }
        Ok(())
    })
}

fn slot_operands(m: &IrModule, param: InstId) -> Result<Option<usize>, IrError> {
    let Some(layout) = find_var_layout(m, param)? else {
        return Ok(None);
    };
    let kind = LayoutResourceKind::ExistentialTypeParam;
    if m.var_layout_find_offset_attr(layout, kind)?.is_none() {
        return Ok(None);
    }
    let ty = m.var_layout_type(layout)?;
    let count = if let Some(attr) = m.type_layout_find_size_attr(ty, kind)? {
        m.type_size_attr_size(attr)?
            .finite_value()
            .ok_or(IrError::InvalidPayload)?
    } else {
        0
    };
    Ok(Some(count.wrapping_mul(2)))
}

fn process_entry(
    m: &mut IrModule,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let decoration = m.find_decoration(func, IrOp::BindExistentialSlotsDecoration)?;
    let mut offset = 0usize;
    let params = m.entry_params(func)?.collect::<Vec<_>>();
    for param in params {
        let Some(count) = slot_operands(m, param)? else {
            continue;
        };
        // The linker stores the type/witness pairs consecutively for all parameters.
        // Layout offsets identify participants but need not start at zero.
        let end = offset.checked_add(count).ok_or(IrError::InvalidPayload)?;
        let slots = decoration.map(|id| m.require(id)).transpose()?;
        let Some(slots) = slots.filter(|inst| end <= inst.operand_count() as usize) else {
            emit_generated(
                sink,
                b"missingExistentialBindingsForParameter",
                &[(
                    "location",
                    DiagnosticValue::Location(m.require(param)?.source_loc),
                )],
            )?;
            continue;
        };
        let args = slots
            .operands()
            .skip(offset)
            .take(count)
            .collect::<Vec<_>>();
        bind(&mut IrBuilder::new(m), param, &args)?;
        offset = end;
    }
    if let Some(id) = decoration {
        IrBuilder::new(m).retire_siblings(&[id])?;
    }
    Ok(())
}

/// Apply type/witness pairs installed by the linker to global shader
/// parameters before consuming the entry-point binding lists.
pub fn bind_existential_slots(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    for global in globals {
        let Some(param) = m.match_id_through_attributed_type(Some(global), |op| {
            op.main_op() == IrOp::GlobalParam
        })?
        else {
            continue;
        };
        let Some(id) = m.find_decoration(param, IrOp::BindExistentialSlotsDecoration)? else {
            continue;
        };
        let slots = m.require(id)?.operands().collect::<Vec<_>>();
        let mut b = IrBuilder::new(m);
        bind(&mut b, param, &slots)?;
        b.retire_siblings(&[id])?;
    }
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    for global in globals {
        if let Some(func) =
            m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            && m.find_decoration(func, IrOp::EntryPointDecoration)?
                .is_some()
        {
            process_entry(m, func, sink)?;
        }
    }
    Ok(())
}
