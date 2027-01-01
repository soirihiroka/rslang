// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-push-constant-blocks.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule, LayoutResourceKind},
    ir_call_graph::{EntryPointReferenceGraph, get_referencing_entry_points},
    ir_entry_point_pass::entry_point_info,
    ir_insts_info::IrOp,
    ir_util::{find_var_layout, struct_field_ids},
    rich_diagnostics::{DiagnosticRepetitions, DiagnosticValue as Value, definition},
};

pub fn is_push_constant_block_by_layout(m: &IrModule, param: InstId) -> Result<bool, IrError> {
    let Some(mut var) = find_var_layout(m, param)? else {
        return Ok(false);
    };
    let layout = m.type_layout_unwrap_array(m.var_layout_type(var)?)?;
    if let Some(group) = m.match_through_attributed_type(Some(layout), |op| {
        op.main_op() == IrOp::ParameterGroupTypeLayout
    })? {
        var = group.required_operand(0)?;
    }
    m.var_layout_uses_resource_kind(var, LayoutResourceKind::PushConstantBuffer)
}

fn uniforms_struct(m: &IrModule, block: InstId) -> Result<InstId, IrError> {
    let mut ty = m.data_type(block)?;
    for (first, last) in [
        (IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase),
        (IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType),
    ] {
        if let Some(wrapper) = m.match_through_attributed_type(ty, |op| op.is_in(first, last))? {
            ty = Some(wrapper.required_operand(0)?);
        }
    }
    m.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::StructType)?
        .ok_or(IrError::InvalidOperand)
}

fn describe_block(m: &IrModule, block: InstId, entry: InstId) -> Result<Vec<u8>, IrError> {
    // Legalization drops the entry-point parameter decoration. Its source
    // location still identifies the block synthesized for this entry point.
    let location = m.require(block)?.source_loc;
    let mut text = Vec::new();
    if location.is_valid() && location == m.require(entry)?.source_loc {
        text.extend_from_slice(b"the push-constant block that holds the `uniform` parameters ");
        for (index, field) in struct_field_ids(m, uniforms_struct(m, block)?)?.enumerate() {
            let key = m
                .require(field?)?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?;
            if index != 0 {
                text.extend_from_slice(b", ");
            }
            text.push(b'`');
            m.append_diagnostic_arg(key, &mut text)?;
            text.push(b'`');
        }
        text.extend_from_slice(b" of `");
        m.append_diagnostic_arg(Some(entry), &mut text)?;
    } else {
        text.extend_from_slice(b"push-constant block `");
        m.append_diagnostic_arg(Some(block), &mut text)?;
    }
    text.push(b'`');
    Ok(text)
}

pub fn check_for_multiple_push_constant_blocks_per_entry_point(
    module: &IrModule,
    graph: &EntryPointReferenceGraph,
    mut is_block: impl FnMut(&IrModule, InstId) -> Result<bool, IrError>,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut entries = Vec::new();
    let mut blocks = Vec::new();
    for id in module.children(module.root())? {
        if let Some(info) = entry_point_info(module, id)? {
            entries.push(info.func);
        } else if module
            .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::GlobalParam)?
            .is_some()
            && is_block(module, id)?
        {
            blocks.push(id);
        }
    }
    if blocks.len() < 2 {
        return Ok(());
    }
    for entry in entries {
        let used: Vec<_> = blocks
            .iter()
            .copied()
            .filter(|&block| {
                get_referencing_entry_points(graph, block).is_some_and(|refs| refs.contains(&entry))
            })
            .collect();
        if used.len() < 2 {
            continue;
        }
        let descriptions = used
            .into_iter()
            .map(|block| {
                Ok((
                    describe_block(module, block, entry)?,
                    module.require(block)?.source_loc,
                ))
            })
            .collect::<Result<Vec<_>, IrError>>()?;
        let notes: Vec<_> = descriptions
            .iter()
            .map(|(text, loc)| {
                [
                    ("blockDescription", Value::Bytes(text)),
                    ("blockLocation", Value::Location(*loc)),
                ]
            })
            .collect();
        let rows: Vec<_> = notes.iter().map(|row| row.as_slice()).collect();
        let subject = module.diagnostic_subject(entry)?;
        definition(b"multiplePushConstantBlocksInEntryPoint")
            .expect("generated push-constant diagnostic")
            .emit(
                sink,
                &[("entryPoint", Value::IrInst(&subject))],
                &[DiagnosticRepetitions {
                    name: "blocks",
                    entries: &rows,
                }],
            )?;
    }
    Ok(())
}
