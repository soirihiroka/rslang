// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-translate-global-varying-var.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, TypeLayoutBuilder, TypeLayoutShape as Shape, UseId, UseSlot,
        VarLayoutBuilder,
    },
    ir_call_graph::{EntryPointReferenceGraph, build_entry_point_reference_graph},
    ir_clone::{IrCloneEnv, clone_inst_decorations_and_children_from},
    ir_insts_info::IrOp,
    ir_metadata::offset,
    ir_util::{find_var_layout, set_insert_before_ordinary_inst},
    profile::Stage,
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
    type_system_shared::AddressSpace,
};
type R<T> = Result<T, IrError>;

fn erase(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let mut dead = Vec::new();
    b.detach_dead_subtree(id, &mut dead)?;
    b.retire_deferred(dead)
}
fn dimensions(m: &IrModule, func: InstId) -> R<Option<[Option<InstId>; 3]>> {
    let Some(decor) = m.find_decoration(func, IrOp::NumThreadsDecoration)? else {
        return Ok(None);
    };
    let d = m.require(decor)?;
    Ok(Some([
        d.checked_operand(0)?,
        d.checked_operand(1)?,
        d.checked_operand(2)?,
    ]))
}
fn first_inst(m: &IrModule, block: InstId) -> R<InstId> {
    m.first_ordinary_inst(block)?
        .ok_or(IrError::InvalidInstruction)
}

fn materialize(b: &mut IrBuilder<'_>, graph: &EntryPointReferenceGraph, size: InstId) -> R<()> {
    b.traverse_uses(size, |b, edge| {
        let m = b.module();
        if let Some(func) = m.parent_func(edge.user)?
            && let Some(entries) = graph.get(&func)
            && entries.len() == 1
            && let Some(values) = dimensions(m, entries[0])?
        {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let int = b.get_type(IrOp::IntType, &[])?;
            let ty = b.get_vector_type(int, 3)?;
            let vector = b.emit_make_vector(Some(ty), &values)?;
            b.replace_operand(edge, Some(vector))?;
        }
        Ok(())
    })?;
    // Shared helpers cannot assume one entry point's workgroup dimensions.
    if b.module().inst_has_uses(size)? {
        b.set_insert_location(InsertLocation::Before(size));
        let ty = b
            .module()
            .require(size)?
            .full_type()
            .ok_or(IrError::InvalidPayload)?;
        let global = b.create_global_var(ty, None)?;
        b.traverse_uses(size, |b, edge| {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let load = b.emit_load(global)?;
            b.replace_operand(edge, Some(load))?;
            Ok(())
        })?;
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for inst in globals {
            let m = b.module();
            let resolved = m.get_resolved_inst_for_decorations(Some(inst), false)?;
            if let Some(func) =
                m.match_id_through_attributed_type(resolved, |op| op == IrOp::Func)?
                && let Some(values) = dimensions(m, func)?
            {
                let Some(block) = m.children(func)?.next() else {
                    continue;
                };
                let before = first_inst(m, block)?;
                b.set_insert_location(InsertLocation::Before(before));
                let vector = b.emit_make_vector(Some(ty), &values)?;
                b.emit_store(global, vector)?;
            }
        }
    }
    erase(b, size)
}

#[derive(Default)]
struct Inputs {
    fields: Vec<(InstId, InstId)>,
    offset: usize,
    entry_layout: Option<InstId>,
}
fn original_inputs(m: &IrModule, func: InstId) -> R<Inputs> {
    let mut info = Inputs::default();
    let Some(d) = m.find_decoration(func, IrOp::LayoutDecoration)? else {
        return Ok(info);
    };
    let Some(entry) = m
        .match_id_through_attributed_type(m.require(d)?.checked_operand(0)?, |op| {
            op == IrOp::EntryPointLayout
        })?
    else {
        return Ok(info);
    };
    info.entry_layout = Some(entry);
    let record = m.scope_struct_layout(entry)?;
    let mut last = None;
    for attr in m.attribute_run(record, IrOp::StructFieldLayoutAttr)? {
        let field = m.require(attr)?;
        let layout = field.required_operand(1)?;
        info.fields.push((field.required_operand(0)?, layout));
        if m.var_layout_uses_resource_kind(layout, Kind::VaryingInput)? {
            last = Some(layout)
        }
    }
    if let Some(layout) = last
        && let Some(size) =
            m.type_layout_find_size_attr(m.var_layout_type(layout)?, Kind::VaryingInput)?
        && let Some((base, _)) = offset(m, layout, Kind::VaryingInput)?
    {
        info.offset = base.wrapping_add(
            m.type_size_attr_size(size)?
                .finite_value()
                .ok_or(IrError::InvalidPayload)?,
        );
    }
    Ok(info)
}

struct Varyings {
    stage: Stage,
    input: bool,
    record: InstId,
    base: usize,
    index: usize,
}
impl Varyings {
    fn field(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> R<(InstId, InstId, InstId)> {
        let m = b.module();
        let raw = m.data_type(id)?.ok_or(IrError::InvalidPayload)?;
        let ptr = m
            .match_id_through_attributed_type(Some(raw), |op| {
                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
            })?
            .ok_or(IrError::InvalidPayload)?;
        // The input cast keeps the original receiver. The output lookup
        // reads the pointer inside any attributed type.
        let value = m
            .require(if self.input { raw } else { ptr })?
            .required_operand(0)?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(self.record), key, value)?;
        let existing = find_var_layout(b.module(), id)?;
        let ty = if let Some(layout) = existing {
            b.module().var_layout_type(layout)?
        } else {
            TypeLayoutBuilder::new(Shape::Plain).build(b)?
        };
        let mut layout = VarLayoutBuilder::new(ty);
        layout.set_stage(b, self.stage)?;
        if let Some(semantic) = b.module().find_decoration(id, IrOp::SemanticDecoration)? {
            let m = b.module();
            let d = m.require(semantic)?;
            let name = m.string_value(d.required_operand(0)?)?.to_vec();
            let index = m.int_value(d.required_operand(1)?)? as i32;
            layout.set_system_value_semantic(b, &name, index.max(0) as usize)?;
        } else {
            let kind = if self.input {
                Kind::VaryingInput
            } else {
                Kind::VaryingOutput
            };
            let relative = if let Some(var) = existing {
                offset(b.module(), var, kind)?
            } else {
                None
            };
            if self.input || relative.is_some() {
                layout.find_or_add_resource_info(kind)?.offset =
                    LayoutOffset::from_raw(self.base.wrapping_add(relative.map_or(0, |v| v.0)));
            }
            let semantic: Option<&[u8]> = match (self.stage, self.input) {
                (Stage::Fragment, true) | (Stage::Vertex, false) => Some(b"COLOR"),
                (Stage::Vertex, true) => Some(b"VERTEX_IN_"),
                (Stage::Fragment, false) => Some(b"SV_TARGET"),
                _ => None,
            };
            if let Some(name) = semantic {
                if !self.input && self.stage == Stage::Fragment {
                    layout.set_system_value_semantic(b, name, self.index)?
                } else {
                    layout.set_user_semantic(b, name, self.index)?
                }
                let text = b.get_string_value(name)?;
                let index = b.get_default_int_value(self.index as i64)?;
                b.add_decoration(key, IrOp::SemanticDecoration, &[Some(text), Some(index)])?;
            }
            self.index += 1;
        }
        let var = layout.build(b)?;
        b.transfer_decorations(id, key)?;
        Ok((key, var, value))
    }
}

fn translate_entry(
    b: &mut IrBuilder<'_>,
    sink: &mut DiagnosticSink,
    func: InstId,
    inputs: &[InstId],
    outputs: &[InstId],
) -> Result<(), IrDiagnosticError> {
    let m = b.module();
    let stage = m
        .entry_point_profile(func)?
        .ok_or(IrError::InvalidPayload)?
        .stage();
    let mut result = m.function_result_type(func)?;
    let block = m
        .children(func)?
        .next()
        .ok_or(IrError::InvalidInstruction)?;
    b.set_insert_location(InsertLocation::Before(func));
    let record = b.create_struct_type()?;
    let mut existing = original_inputs(b.module(), func)?;
    let mut varying = Varyings {
        stage,
        input: true,
        record,
        base: existing.offset,
        index: 0,
    };
    let mut params = Vec::new();
    b.set_insert_location(InsertLocation::AtEnd(block));
    for &input in inputs {
        let (key, layout, ty) = varying.field(b, input)?;
        existing.fields.push((key, layout));
        let borrow = b.get_borrow_in_param_type(ty, AddressSpace::Input, false)?;
        let param = b.emit_param(Some(borrow))?;
        clone_inst_decorations_and_children_from(None, &mut IrCloneEnv::default(), b, key, param)?;
        b.add_layout_decoration(param, Some(layout))?;
        params.push((input, key, param));
    }
    let input_layout = TypeLayoutBuilder::new(Shape::Struct(existing.fields)).build(b)?;
    VarLayoutBuilder::new(input_layout).build(b)?;
    for (input, key, param) in params.into_iter().rev() {
        let first = first_inst(b.module(), block)?;
        set_insert_before_ordinary_inst(b, first)?;
        let value = b.emit_load(param)?;
        b.emit_store(input, value)?;
        b.add_decoration(
            param,
            IrOp::GlobalVariableShadowingGlobalParameterDecoration,
            &[Some(input), Some(key)],
        )?;
    }
    let mut result_layout = None;
    if !outputs.is_empty() {
        if b.module()
            .require(result.ok_or(IrError::InvalidPayload)?)?
            .op()
            != IrOp::VoidType
        {
            emit_generated(
                sink,
                b"entryPointMustReturnVoidWhenGlobalOutputPresent",
                &[(
                    "location",
                    Value::Location(b.module().require(func)?.source_loc),
                )],
            )?;
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(func));
        let record = b.create_struct_type()?;
        result = Some(record);
        let mut varying = Varyings {
            stage,
            input: false,
            record,
            base: 0,
            index: 0,
        };
        let mut fields = Vec::new();
        for &output in outputs {
            let (key, var, _) = varying.field(b, output)?;
            fields.push((key, var));
        }
        let layout = TypeLayoutBuilder::new(Shape::Struct(fields)).build(b)?;
        result_layout = Some(VarLayoutBuilder::new(layout).build(b)?);
        let blocks = b.module().children(func)?.collect::<Vec<_>>();
        for block in blocks {
            if let Some(term) = b.module().block_terminator(block)?
                && b.module().require(term)?.op() == IrOp::Return
            {
                b.set_insert_location(InsertLocation::Before(term));
                let values = outputs
                    .iter()
                    .map(|&id| b.emit_load(id).map(Some))
                    .collect::<R<Vec<_>>>()?;
                let value = b.emit_make_struct(result, &values)?;
                b.emit_return_value(Some(value))?;
                erase(b, term)?;
            }
        }
    }
    if let Some(entry) = existing.entry_layout {
        // getScopeStructLayout already unwraps a parameter group to the offset
        // struct. The pinned pass writes the new struct into the params layout.
        let params = b.module().require(entry)?.required_operand(0)?;
        b.replace_operand(
            UseId {
                user: params,
                slot: UseSlot::Operand(0),
            },
            Some(input_layout),
        )?;
        if result_layout.is_some() {
            b.replace_operand(
                UseId {
                    user: entry,
                    slot: UseSlot::Operand(1),
                },
                result_layout,
            )?;
        }
    }
    let m = b.module();
    let types = m
        .entry_params(func)?
        .map(|id| m.data_type(id))
        .collect::<R<Vec<_>>>()?;
    let signature = b.func_type_from_operands(result, &types, None)?;
    b.set_full_type(func, signature)?;
    Ok(())
}

pub fn translate_global_varying_var(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut graph = EntryPointReferenceGraph::new();
    build_entry_point_reference_graph(&mut graph, m)?;
    let mut entries = Vec::new();
    let mut sizes = Vec::new();
    for id in m.children(m.root())? {
        match m.require(id)?.op() {
            IrOp::Func if m.find_decoration(id, IrOp::EntryPointDecoration)?.is_some() => {
                entries.push(id)
            }
            IrOp::GetWorkGroupSize => sizes.push(id),
            _ => {}
        }
    }
    IrBuilder::new(m).transact_result(|b| {
        for size in sizes {
            b.with_fresh_context(|b| materialize(b, &graph, size))?
        }
        for func in entries {
            let mut inputs = Vec::new();
            let mut outputs = Vec::new();
            let m = b.module();
            for id in m.children(m.root())? {
                if graph.get(&id).is_some_and(|set| set.contains(&func)) {
                    if m.find_decoration(id, IrOp::GlobalOutputDecoration)?
                        .is_some()
                    {
                        outputs.push(id)
                    }
                    if m.find_decoration(id, IrOp::GlobalInputDecoration)?
                        .is_some()
                    {
                        inputs.push(id)
                    }
                }
            }
            if !inputs.is_empty() || !outputs.is_empty() {
                translate_entry(b, sink, func, &inputs, &outputs)?;
            }
        }
        Ok(())
    })
}
