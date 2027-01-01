// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-dynamic-resource-heap.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilityName, CapabilitySet},
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder, TypeLayoutShape, VarLayoutBuilder,
    },
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
};

fn resource_heap_layout(
    b: &mut IrBuilder<'_>,
    space: usize,
    binding: usize,
) -> Result<InstId, IrError> {
    let mut ty = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    ty.add_resource_usage(Kind::DescriptorTableSlot, LayoutSize::INFINITE)?;
    let mut var = VarLayoutBuilder::new(ty.build(b)?);
    var.find_or_add_resource_info(Kind::RegisterSpace)?.offset = LayoutOffset::from_raw(space);
    var.find_or_add_resource_info(Kind::DescriptorTableSlot)?
        .offset = LayoutOffset::from_raw(binding);
    var.build(b)
}

/// The space comes from ProgramLayout after binding conflicts have been resolved.
/// A program without live heap requests need not have reserved a space.
pub fn lower_dynamic_resource_heap(
    module: &mut IrModule,
    target_caps: &CapabilitySet,
    reserved_bindless_space: Option<usize>,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let heaps = module
        .children(module.root())?
        .filter(|&id| module.inst(id).unwrap().op() == IrOp::GetDynamicResourceHeap)
        .collect::<Vec<_>>();
    if heaps.is_empty() {
        return Ok(());
    }
    let required = CapabilitySet::from_capability(CapabilityName::lookup(b"descriptor_handle"));
    if !target_caps.at_least_one_set_implied_in_other(&required) {
        emit_generated(
            sink,
            b"targetDoesNotSupportDescriptorHandle",
            &[("location", DiagnosticValue::Location(SourceLoc::default()))],
        )?;
        return Ok(());
    }
    let space = reserved_bindless_space.expect("resource heaps require a reserved bindless space");
    IrBuilder::new(module).transact(|b| {
        for heap in heaps {
            let m = b.module();
            let array = m.match_id_through_attributed_type(m.data_type(heap)?, |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            })?;
            let binding = m
                .int_literal_value(m.require(heap)?.checked_operand(0)?)?
                .ok_or(IrError::InvalidOperand)? as usize;
            b.set_insert_location(InsertLocation::Before(heap));
            let param = b.create_global_param(array)?;
            let layout = resource_heap_layout(b, space, binding)?;
            b.add_layout_decoration(param, Some(layout))?;
            let name = b.get_string_value(b"__slang_resource_heap")?;
            b.add_decoration(param, IrOp::NameHintDecoration, &[Some(name)])?;
            b.replace_uses(heap, param)?;
        }
        Ok(())
    })?;
    Ok(())
}

pub fn lower_untyped_resource_handle_to_uint(module: &mut IrModule) -> Result<(), IrError> {
    let mut casts = Vec::new();
    let mut types = Vec::new();
    let mut work = vec![module.root()];
    while let Some(id) = work.pop() {
        work.extend(module.children(id)?);
        match module.require(id)?.op() {
            IrOp::CastUIntToUntypedResourceHandle
            | IrOp::CastUntypedResourceHandleToUInt
            | IrOp::CastUIntToUntypedSamplerHandle
            | IrOp::CastUntypedSamplerHandleToUInt => casts.push(id),
            IrOp::UntypedResourceHandleType | IrOp::UntypedSamplerHandleType => types.push(id),
            _ => {}
        }
    }
    IrBuilder::new(module).transact(|b| {
        // Read the current operand as earlier rewrites may have forwarded a chain of casts.
        for cast in casts {
            let value = b.module().require(cast)?.required_operand(0)?;
            b.replace_uses(cast, value)?;
            b.retire_siblings(&[cast])?;
        }
        if !types.is_empty() {
            let uint = b.get_type(IrOp::UIntType, &[])?;
            for ty in types {
                b.replace_uses(ty, uint)?;
                b.retire_siblings(&[ty])?;
            }
        }
        Ok(())
    })
}
