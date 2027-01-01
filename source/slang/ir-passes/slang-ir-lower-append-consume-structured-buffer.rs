// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-append-consume-structured-buffer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder, TypeLayoutShape as Shape,
        VarLayoutBuilder,
    },
    ir_insts_info::IrOp,
    ir_layout::layout_in_builder,
    ir_lower_buffer_element_type::{BufferTarget, get_type_layout_rule_for_buffer},
    ir_util::get_type_name_hint,
};
type R<T> = Result<T, IrError>;
const MEMORY_ORDER_RELAXED: i64 = 0;

fn buffer_layout(b: &mut IrBuilder<'_>, stride: i64, alignment: i64) -> R<InstId> {
    let mut element = TypeLayoutBuilder::new(Shape::Plain);
    element.add_resource_usage(Kind::Uniform, LayoutSize::from_raw(stride as usize))?;
    element.add_alignment(Kind::Uniform, alignment)?;
    let mut buffer = TypeLayoutBuilder::new(Shape::StructuredBuffer(element.build(b)?));
    buffer.add_resource_usage(Kind::DescriptorTableSlot, LayoutSize::from_raw(1))?;
    buffer.build(b)
}
fn binding(b: &mut IrBuilder<'_>, ty: InstId, offset: usize) -> R<InstId> {
    let mut var = VarLayoutBuilder::new(ty);
    var.find_or_add_resource_info(Kind::DescriptorTableSlot)?
        .offset = LayoutOffset::from_raw(offset);
    var.build(b)
}
fn update_layout(b: &mut IrBuilder<'_>, user: InstId, layout: InstId) -> R<()> {
    let m = b.module();
    let Some(decor) = m.find_decoration(user, IrOp::LayoutDecoration)? else {
        return Ok(());
    };
    let Some(old) = m
        .match_id_through_attributed_type(m.require(decor)?.checked_operand(0)?, |op| {
            op == IrOp::VarLayout
        })?
    else {
        return Ok(());
    };
    let mut var = VarLayoutBuilder::new(layout);
    var.clone_everything_but_offsets_from(m, old)?;
    let mut uav = None;
    for attr in m.var_layout_offset_attrs(old)? {
        let kind = m.layout_attr_kind(attr)?;
        let (offset, space) = m.var_offset_attr_values(attr)?;
        let entry = var.find_or_add_resource_info(kind)?;
        entry.offset = LayoutOffset::from_raw(offset);
        entry.space = space;
        if kind == Kind::UnorderedAccess {
            uav = Some((entry.offset, space));
        }
    }
    if let Some((offset, space)) = uav
        && !var.uses_resource_kind(Kind::DescriptorTableSlot)?
    {
        let entry = var.find_or_add_resource_info(Kind::DescriptorTableSlot)?;
        entry.offset = offset;
        entry.space = space;
    }
    let var = var.build(b)?;
    b.add_layout_decoration(user, Some(var))?;
    // The original layout decoration keeps its reference to the detached layout.
    let mut deferred = Vec::new();
    b.detach_dead_subtree(old, &mut deferred)?;
    b.retire_deferred(deferred)
}

struct Buffers {
    append: bool,
    record: InstId,
    element: InstId,
    elements: InstId,
    counter: InstId,
    elements_key: InstId,
    counter_key: InstId,
    layout: InstId,
}
impl Buffers {
    fn create(b: &mut IrBuilder<'_>, target: BufferTarget<'_>, ty: InstId) -> R<Self> {
        let node = b.module().require(ty)?;
        let append = node.op() == IrOp::HLSLAppendStructuredBufferType;
        let element = node.required_operand(0)?;
        let data_layout = node.operands().nth(1).flatten();
        let record = b.create_struct_type()?;
        let mut name = if append {
            b"AppendStructuredBuffer<".to_vec()
        } else {
            b"ConsumeStructuredBuffer<".to_vec()
        };
        get_type_name_hint(b.module(), Some(element), &mut name)?;
        name.push(b'>');
        b.add_name_hint_decoration(record, &name)?;
        let elements_key = b.create_struct_key()?;
        b.add_name_hint_decoration(elements_key, b"elements")?;
        let counter_key = b.create_struct_key()?;
        b.add_name_hint_decoration(counter_key, b"counter")?;
        b.add_decoration(
            elements_key,
            IrOp::CounterBufferDecoration,
            &[Some(counter_key)],
        )?;
        let elements = b.get_type(
            IrOp::HLSLRWStructuredBufferType,
            &[Some(element), data_layout],
        )?;
        let int = b.get_type(IrOp::IntType, &[])?;
        let atomic = b.get_type(IrOp::AtomicType, &[Some(int)])?;
        let default_layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let counter = b.get_type(
            IrOp::HLSLRWStructuredBufferType,
            &[atomic, default_layout].map(Some),
        )?;
        b.create_struct_field(Some(record), elements_key, elements)?;
        b.create_struct_field(Some(record), counter_key, counter)?;
        let rules = get_type_layout_rule_for_buffer(b.module(), target, ty)?;
        let size = layout_in_builder(b, target.layout, rules, element).unwrap_or_default();
        let elem_layout = buffer_layout(b, size.stride(), i64::from(size.alignment))?;
        let counter_layout = buffer_layout(b, 4, 4)?;
        let elem_binding = binding(b, elem_layout, 0)?;
        let counter_binding = binding(b, counter_layout, 1)?;
        let layout = TypeLayoutBuilder::new(Shape::Struct(vec![
            (elements_key, elem_binding),
            (counter_key, counter_binding),
        ]))
        .build(b)?;
        b.add_layout_decoration(record, Some(layout))?;
        Ok(Self {
            append,
            record,
            element,
            elements,
            counter,
            elements_key,
            counter_key,
            layout,
        })
    }
    fn operation(&self, b: &mut IrBuilder<'_>) -> R<InstId> {
        let func = b.create_func()?;
        let name: &[u8] = if self.append {
            b"AppendStructuredBuffer_Append"
        } else {
            b"ConsumeStructuredBuffer_Consume"
        };
        b.add_name_hint_decoration(func, name)?;
        let sig = if self.append {
            let void = b.get_type(IrOp::VoidType, &[])?;
            b.get_func_type(void, &[self.record, self.element], None)?
        } else {
            b.get_func_type(self.element, &[self.record], None)?
        };
        b.set_full_type(func, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        let first = b.emit_block()?;
        let param = b.emit_param(Some(self.record))?;
        let value = if self.append {
            Some(b.emit_param(Some(self.element))?)
        } else {
            None
        };
        let elements = b.emit_field_extract_as(self.elements, param, self.elements_key)?;
        let counter = b.emit_field_extract_as(self.counter, param, self.counter_key)?;
        let zero = b.get_default_int_value(0)?;
        let addr = b.emit_rw_structured_buffer_get_element_ptr(counter, zero)?;
        let order = b.get_default_int_value(MEMORY_ORDER_RELAXED)?;
        let int = b.get_type(IrOp::IntType, &[])?;
        let op = if self.append {
            IrOp::AtomicInc
        } else {
            IrOp::AtomicDec
        };
        let old = b.emit_inst(op, Some(int), &[addr, order].map(Some))?;
        if let Some(value) = value {
            let dest = b.emit_rw_structured_buffer_get_element_ptr(elements, old)?;
            b.emit_store(dest, value)?;
            b.emit_return()?;
        } else {
            let one = b.get_default_int_value(1)?;
            let index = b.emit_sub(int, old, one)?;
            let valid = b.emit_geq(index, zero)?;
            let yes = b.emit_block()?;
            let no = b.emit_block()?;
            let merge = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(first));
            b.emit_if_else(valid, yes, no, merge)?;
            b.set_insert_location(InsertLocation::AtEnd(yes));
            let ptr = b.emit_rw_structured_buffer_get_element_ptr(elements, index)?;
            let val = b.emit_load(ptr)?;
            b.emit_return_value(Some(val))?;
            b.set_insert_location(InsertLocation::AtEnd(no));
            let val = b.emit_default_construct(self.element, true)?;
            b.emit_return_value(val)?;
            b.set_insert_location(InsertLocation::AtEnd(merge));
            b.emit_unreachable()?;
        }
        Ok(func)
    }
    fn dimensions(&self, b: &mut IrBuilder<'_>) -> R<InstId> {
        let func = b.create_func()?;
        b.add_name_hint_decoration(func, b"StructuredBuffer_GetDimensions")?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let ty = b.get_vector_type(uint, 2)?;
        let sig = b.get_func_type(ty, &[self.record], None)?;
        b.set_full_type(func, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let param = b.emit_param(Some(self.record))?;
        let elements = b.emit_field_extract_as(self.elements, param, self.elements_key)?;
        let dimensions = b.emit_inst(
            IrOp::StructuredBufferGetDimensions,
            Some(ty),
            &[Some(elements)],
        )?;
        b.emit_return_value(Some(dimensions))?;
        Ok(func)
    }
    fn rewrite(&self, b: &mut IrBuilder<'_>, ty: InstId) -> R<()> {
        let operation = self.operation(b)?;
        let dimensions = self.dimensions(b)?;
        b.traverse_uses(ty, |b, edge| {
            let value = edge.user;
            if b.module().require(value)?.full_type() != Some(ty) {
                return Ok(());
            }
            b.with_fresh_context(|b| update_layout(b, value, self.layout))?;
            b.traverse_uses(value, |b, edge| {
                let id = edge.user;
                let node = b.module().require(id)?;
                let (callee, count) = match node.op() {
                    IrOp::StructuredBufferAppend if self.append => (operation, 2),
                    IrOp::StructuredBufferConsume if !self.append => (operation, 1),
                    IrOp::StructuredBufferGetDimensions => (dimensions, 1),
                    _ => return Ok(()),
                };
                let ty = node.full_type();
                let args = (0..count)
                    .map(|i| node.checked_operand(i))
                    .collect::<R<Vec<_>>>()?;
                b.set_insert_location(InsertLocation::Before(id));
                let call = b.emit_call(ty, callee, &args)?;
                b.replace_uses(id, call)?;
                let mut deferred = Vec::new();
                b.detach_dead_subtree(id, &mut deferred)?;
                b.retire_deferred(deferred)
            })
        })?;
        b.replace_uses(ty, self.record)
    }
}

/// Split an append or consume buffer into its elements and atomic counter.
pub fn lower_append_consume_structured_buffers(
    m: &mut IrModule,
    target: BufferTarget<'_>,
    _sink: &mut DiagnosticSink,
) -> R<()> {
    IrBuilder::new(m).transact(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for id in globals {
            if b.module().inst(id).is_some_and(|node| {
                matches!(
                    node.op(),
                    IrOp::HLSLAppendStructuredBufferType | IrOp::HLSLConsumeStructuredBufferType
                )
            }) {
                b.set_insert_location(InsertLocation::Before(id));
                Buffers::create(b, target, id)?.rewrite(b, id)?;
            }
        }
        Ok(())
    })
}
