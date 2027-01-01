// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-float-non-uniform-resource-index.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::is_non_uniform_index_arithmetic_op,
    legalize_types::{is_pointer_to_resource_type, is_resource_type},
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(i32)]
pub enum NonUniformResourceIndexFloatMode {
    Textual,
    Spirv,
}

fn decorated(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(m.find_decoration_matching(id, |op| {
        op.main_op() == IrOp::SPIRVNonUniformResourceDecoration
    })?
    .is_some())
}

fn decorate(b: &mut IrBuilder<'_>, value: InstId) -> Result<(), IrError> {
    if !decorated(b.module(), value)? {
        b.with_insert_location(InsertLocation::Detached, |b| {
            b.add_spirv_non_uniform_resource_decoration(value)
        })?;
    }
    Ok(())
}

// Leave the index marked across legalization. The forward scan will mark
// the resource accesses that survive the transformation.
fn decorate_chain(b: &mut IrBuilder<'_>, mut value: InstId) -> Result<(), IrError> {
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(value) {
            return Err(IrError::CyclicDependency);
        }
        let m = b.module();
        let inst = m.require(value)?;
        let indexing = |op: IrOp| matches!(op.main_op(), IrOp::GetElementPtr | IrOp::GetElement);
        if let Some(indexed) = m.match_through_attributed_type(Some(value), indexing)? {
            let index = indexed.required_operand(1)?;
            return decorate(b, index);
        }
        if let Some(load) =
            m.match_through_attributed_type(Some(value), |op| op.main_op() == IrOp::Load)?
        {
            let address = load.required_operand(0)?;
            if let Some(indexed) = m.match_through_attributed_type(Some(address), indexing)? {
                let index = indexed.required_operand(1)?;
                return decorate(b, index);
            }
            decorate(b, value)?;
            return decorate(b, address);
        }
        if matches!(
            inst.op(),
            IrOp::ImageTexelPointer | IrOp::GetLegalizedSPIRVGlobalParamAddr
        ) || m
            .match_through_attributed_type(Some(value), |op| {
                matches!(
                    op.main_op(),
                    IrOp::CombinedTextureSamplerGetTexture | IrOp::CombinedTextureSamplerGetSampler
                )
            })?
            .is_some()
        {
            let next = inst.required_operand(0)?;
            decorate(b, value)?;
            value = next;
        } else {
            // A combined sampler is marked as a unit. Only the non-uniform
            // input to its constructor is marked separately at the use site.
            return decorate(b, value);
        }
    }
}

fn float_user(
    b: &mut IrBuilder<'_>,
    marker: InstId,
    user: InstId,
    spirv: bool,
) -> Result<Option<InstId>, IrError> {
    b.set_insert_location(InsertLocation::Before(user));
    let m = b.module();
    let operand = m.require(marker)?.required_operand(0)?;
    let inst = m.require(user)?;
    let ty = inst.full_type();
    let op = inst.op();
    let required_type = || ty.ok_or(IrError::InvalidOperand);
    let result = match op {
        IrOp::IntCast => return b.emit_cast(required_type()?, operand, true),
        IrOp::CastDescriptorHandleToUInt2 => b.emit_inst(op, ty, &[Some(operand)])?,
        IrOp::GetElementPtr if spirv && inst.checked_operand(1)? == Some(marker) => {
            let base = inst.required_operand(0)?;
            b.emit_element_address_as(ty, base, operand)?
        }
        IrOp::GetElement if inst.checked_operand(0)? == Some(marker) => {
            let index = inst.checked_operand(1)?;
            b.emit_element_extract_as(ty, operand, index)?
        }
        IrOp::GetElement if spirv && inst.checked_operand(1)? == Some(marker) => {
            let base = inst.required_operand(0)?;
            b.emit_element_extract_as(ty, base, operand)?
        }
        IrOp::Swizzle if inst.checked_operand(0)? == Some(marker) => {
            let mut args = inst.operands().collect::<Vec<_>>();
            args[0] = Some(operand);
            b.emit_inst(op, ty, &args)?
        }
        IrOp::NonUniformResourceIndex => operand,
        IrOp::Load if spirv => b.emit_load_as(ty, operand)?,
        IrOp::GetLegalizedSPIRVGlobalParamAddr if spirv => b.emit_inst(op, ty, &[Some(operand)])?,
        IrOp::MakeCombinedTextureSampler => {
            let mut texture = inst.checked_operand(0)?;
            let mut sampler = inst.checked_operand(1)?;
            if texture == Some(marker) {
                texture = Some(operand);
            } else if sampler == Some(marker) {
                sampler = Some(operand);
            } else {
                return Err(IrError::InvalidOperand);
            }
            let combined = b.emit_make_combined_texture_sampler(ty, texture, sampler)?;
            if spirv {
                decorate_chain(b, operand)?;
            }
            combined
        }
        IrOp::CombinedTextureSamplerGetTexture
        | IrOp::CombinedTextureSamplerGetSampler
        | IrOp::ImageTexelPointer => emit_unmarked(b, user, marker, operand)?,
        _ if spirv && is_non_uniform_index_arithmetic_op(op) => {
            emit_unmarked(b, user, marker, operand)?
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

fn emit_unmarked(
    b: &mut IrBuilder<'_>,
    user: InstId,
    marker: InstId,
    operand: InstId,
) -> Result<InstId, IrError> {
    let inst = b.module().require(user)?;
    let args = inst
        .operands()
        .map(|arg| {
            if arg == Some(marker) {
                Some(operand)
            } else {
                arg
            }
        })
        .collect::<Vec<_>>();
    b.emit_inst(inst.op(), inst.full_type(), &args)
}

fn process(
    b: &mut IrBuilder<'_>,
    mut value: InstId,
    mode: NonUniformResourceIndexFloatMode,
) -> Result<(), IrError> {
    let spirv = mode == NonUniformResourceIndexFloatMode::Spirv;
    let mut nested = HashSet::new();
    let mut work = Vec::new();
    while b.module().require(value)?.op() == IrOp::NonUniformResourceIndex {
        if !nested.insert(value) {
            return Err(IrError::CyclicDependency);
        }
        work.clear();
        work.push(value);
        value = b.module().require(value)?.required_operand(0)?;
    }

    // Start at the innermost marker. Snapshot uses because rewriting a user
    // can remove more than one use of the same marked value.
    let mut cursor = 0;
    while cursor < work.len() {
        let inst = work[cursor];
        cursor += 1;
        b.traverse_uses(inst, |b, edge| {
            let Some(new_user) = float_user(b, inst, edge.user, spirv)? else {
                return Ok(());
            };
            let marked = b.emit_non_uniform_resource_index_inst(new_user)?;
            b.replace_uses(edge.user, marked)?;
            work.push(marked);
            b.retire_siblings(&[edge.user])
        })?;
    }
    if !spirv {
        return Ok(());
    }
    for marker in work {
        let m = b.module();
        let inst = m.require(marker)?;
        if inst.first_use().is_some() {
            let operand = inst.required_operand(0)?;
            let ty = m.data_type(operand)?;
            if is_resource_type(m, ty)?
                || if let Some(ty) = ty {
                    is_pointer_to_resource_type(m, ty)?
                } else {
                    false
                }
                || m.require(operand)?.op() == IrOp::ImageTexelPointer
            {
                decorate_chain(b, operand)?;
            }
            b.replace_uses(marker, operand)?;
        }
        b.retire_siblings(&[marker])?;
    }
    Ok(())
}

pub fn process_non_uniform_resource_index(
    m: &mut IrModule,
    inst: InstId,
    mode: NonUniformResourceIndexFloatMode,
) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| process(b, inst, mode))
}

/// Move explicit markers across eligible operations. Textual targets keep
/// markers for source emission. SPIR-V records decorations instead.
pub fn float_non_uniform_resource_index(
    m: &mut IrModule,
    mode: NonUniformResourceIndexFloatMode,
) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for global in globals {
            let m = b.module();
            let Some(func) = m.match_id_through_attributed_type(
                m.get_generic_return_value(Some(global))?,
                |op| {
                    op.is_in(
                        IrOp::FirstGlobalValueWithCode,
                        IrOp::LastGlobalValueWithCode,
                    )
                },
            )?
            else {
                continue;
            };
            let mut markers = Vec::new();
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if m.require(inst)?.op() == IrOp::NonUniformResourceIndex {
                        markers.push(inst);
                    }
                }
            }
            for marker in markers {
                if b.module()
                    .inst(marker)
                    .and_then(|inst| inst.parent())
                    .is_some()
                {
                    process(b, marker, mode)?;
                }
            }
        }
        Ok(())
    })
}

/// Run once as the last step of SPIR-V legalization. Forward propagation
/// follows block and instruction order, including accesses introduced by
/// legalization after the initial markers were removed.
pub fn propagate_non_uniform_decorations(m: &mut IrModule) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for global in globals {
            let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            let blocks = b.module().children(func)?.collect::<Vec<_>>();
            for block in blocks {
                let mut next = b.module().children(block)?.next();
                while let Some(id) = next {
                    let m = b.module();
                    let inst = m.require(id)?;
                    next = inst.next();
                    match inst.op() {
                        IrOp::GetElement
                        | IrOp::GetElementPtr
                        | IrOp::RWStructuredBufferGetElementPtr => {
                            let base = inst.required_operand(0)?;
                            let index = inst.required_operand(1)?;
                            if decorated(m, base)? || decorated(m, index)? || decorated(m, id)? {
                                decorate(b, index)?;
                                decorate(b, id)?;
                            }
                        }
                        IrOp::FieldAddress
                        | IrOp::FieldExtract
                        | IrOp::ImageSubscript
                        | IrOp::Load => {
                            if decorated(m, inst.required_operand(0)?)? {
                                decorate(b, id)?;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    })
}
