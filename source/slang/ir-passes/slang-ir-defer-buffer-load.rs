// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-defer-buffer-load.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, SideEffectAnalysisOptions},
    ir_insts_info::IrOp,
    ir_layout::{LayoutError, LayoutTarget, natural_layout_in_builder},
    ir_redundancy_removal::remove_in_func,
    ir_util::{
        CalleeSideEffectCache, can_addresses_potentially_alias, get_root_addr,
        is_pointer_to_immutable_location, struct_fields,
    },
};
use std::collections::HashSet;

fn contains_arrays(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let mut work = vec![ty];
    let mut seen = HashSet::new();
    while let Some(id) = work.pop() {
        let Some(id) = m.unwrap_attributed_type(Some(id))? else {
            continue;
        };
        let op = m.require(id)?.op();
        if op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase) {
            return Ok(true);
        }
        if op.main_op() == IrOp::StructType && seen.insert(id) {
            for field in struct_fields(m, id)? {
                if let Some(ty) = field?.1 {
                    work.push(ty);
                }
            }
        }
    }
    Ok(false)
}

fn preferable(b: &mut IrBuilder<'_>, target: LayoutTarget, ty: InstId) -> Result<bool, IrError> {
    if b.module()
        .match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
                || op.main_op() == IrOp::RefParamType
                || op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
        })?
        .is_some()
    {
        return Ok(true);
    }
    match natural_layout_in_builder(b, target, ty) {
        Ok(layout) if layout.size <= 16 => Ok(false),
        Ok(layout) if layout.size > 128 => Ok(true),
        Err(LayoutError::Ir(err)) => Err(err),
        _ => contains_arrays(b.module(), ty),
    }
}

pub fn is_type_preferrable_to_defer_load(
    module: &mut IrModule,
    target: LayoutTarget,
    ty: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| preferable(b, target, ty))
}

fn unmodified(
    b: &mut IrBuilder<'_>,
    target: Option<i32>,
    load: InstId,
    user: InstId,
) -> Result<bool, IrError> {
    let Some(func) = b.module().parent_func(load)? else {
        return Ok(false);
    };
    let dom = b
        .find_or_create_dominator_tree(func)?
        .ok_or(IrError::InvalidControlFlow)?;
    let m = b.module();
    let root = m
        .require(load)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    let end = m
        .require(user)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    let mut blocks = HashSet::new();
    let mut work = vec![end];
    let mut repeated = false;
    while let Some(block) = work.pop() {
        if block == end && !blocks.is_empty() {
            repeated = true;
        }
        if !dom.dominates(root, block) || !blocks.insert(block) || block == root {
            continue;
        }
        for pred in m.block_predecessors(block)? {
            work.push(pred?.ok_or(IrError::InvalidControlFlow)?);
        }
    }
    // A back edge can carry a write after this use into its next execution.
    for block in blocks {
        let mut current = if block == root {
            b.module().require(load)?.next()
        } else {
            b.module().children(block)?.next()
        };
        while let Some(id) = current {
            if id == user && !repeated {
                break;
            }
            current = b.module().require(id)?.next();
            if !b
                .module_mut()
                .might_have_side_effects(id, SideEffectAnalysisOptions::None, None)?
            {
                continue;
            }
            let m = b.module();
            match m.require(id)?.op() {
                IrOp::Store => {
                    let src = m.require(load)?.required_operand(0)?;
                    let dest = m.require(id)?.required_operand(0)?;
                    if can_addresses_potentially_alias(m, target, func, src, dest)? {
                        return Ok(false);
                    }
                }
                IrOp::UnconditionalBranch
                | IrOp::ConditionalBranch
                | IrOp::Switch
                | IrOp::TargetSwitch
                | IrOp::Return
                | IrOp::Yield
                | IrOp::Throw
                | IrOp::Defer
                | IrOp::Unreachable
                | IrOp::MissingReturn
                | IrOp::IfElse
                | IrOp::Loop => {}
                _ => return Ok(false),
            }
        }
    }
    Ok(true)
}

pub fn is_memory_location_unmodified_between_load_and_user(
    module: &mut IrModule,
    target: Option<i32>,
    load: InstId,
    user: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| unmodified(b, target, load, user))
}

fn replace_with_load(b: &mut IrBuilder<'_>, id: InstId, ptr: InstId) -> Result<InstId, IrError> {
    let load = b.emit_load(ptr)?;
    b.transfer_decorations(id, load)?;
    b.replace_uses(id, load)?;
    b.retire_siblings(&[id])?;
    Ok(load)
}

fn defer_inst(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    mut load: InstId,
    work: &mut Vec<InstId>,
) -> Result<(), IrError> {
    let m = b.module();
    if m.find_attr(load, IrOp::AlignedAttr)?.is_some()
        || m.find_attr(load, IrOp::MemoryScopeAttr)?.is_some()
    {
        return Ok(());
    }
    let ty = m.data_type(load)?.ok_or(IrError::InvalidOperand)?;
    if !preferable(b, target, ty)? {
        return Ok(());
    }
    let m = b.module();
    let base = m.require(load)?.required_operand(0)?;
    let immutable = is_pointer_to_immutable_location(m, get_root_addr(m, base)?)?;
    let uses = m.uses(load)?.collect::<Vec<_>>();
    for edge in uses {
        if !matches!(
            b.module().require(edge.user)?.op(),
            IrOp::GetElement | IrOp::FieldExtract
        ) {
            return Ok(());
        }
        if !immutable && !unmodified(b, Some(target.target), load, edge.user)? {
            return Ok(());
        }
    }

    if b.module().require(load)?.op() == IrOp::StructuredBufferLoad {
        let index = b.module().require(load)?.checked_operand(1)?;
        b.set_insert_location(InsertLocation::Before(load));
        let ptr = b.emit_rw_structured_buffer_get_element_ptr(base, index)?;
        load = replace_with_load(b, load, ptr)?;
    }
    let ptr = b.module().require(load)?.required_operand(0)?;
    let mut pending = Vec::new();
    b.traverse_uses(load, |b, edge| {
        let inst = b.module().require(edge.user)?;
        if !matches!(inst.op(), IrOp::GetElement | IrOp::FieldExtract) {
            return Ok(());
        }
        let key = inst.checked_operand(1)?;
        b.set_insert_location(InsertLocation::Before(edge.user));
        let element = b.emit_element_address_chain_impl(ptr, &[key], None)?;
        pending.push(replace_with_load(b, edge.user, element)?);
        Ok(())
    })?;
    work.extend(pending.into_iter().rev());
    Ok(())
}

pub fn defer_buffer_load(module: &mut IrModule, target: LayoutTarget) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut cache = CalleeSideEffectCache::default();
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for id in globals {
            let m = b.module();
            if m.inst(id).is_none() {
                continue;
            }
            let Some(code) = m.match_id_through_attributed_type(Some(id), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })?
            else {
                continue;
            };
            let Some(func) = m.match_id_through_attributed_type(
                m.get_generic_return_value(Some(code))?,
                |op| op.main_op() == IrOp::Func,
            )?
            else {
                continue;
            };
            remove_in_func(b, func, false, Some(&mut cache))?;
            let m = b.module();
            let mut work = Vec::new();
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if matches!(
                        m.require(inst)?.op(),
                        IrOp::Load | IrOp::StructuredBufferLoad
                    ) {
                        work.push(inst);
                    }
                }
            }
            let mut index = 0;
            while index < work.len() {
                let load = work[index];
                index += 1;
                defer_inst(b, target, load, &mut work)?;
            }
        }
        #[cfg(debug_assertions)]
        for (callee, expected) in cache {
            debug_assert_eq!(
                crate::ir_util::does_callee_have_side_effect(b.module(), callee, None)?,
                expected
            );
        }
        Ok(())
    })
}
