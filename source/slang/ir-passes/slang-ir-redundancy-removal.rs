// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-redundancy-removal.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseSlot},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_simplify_cfg::is_trivial_single_iteration_loop,
    ir_util::{
        CalleeSideEffectCache, DeduplicateContext, can_addresses_potentially_alias,
        can_call_access_address, can_inst_have_side_effect_at_address, get_root_addr,
        is_child_inst_of, is_pointer_to_immutable_location,
    },
    type_system_shared::{AddressSpace, MemoryScope},
    type_text_util::compile_target as target,
};
use std::collections::{HashSet, VecDeque};

fn block_of(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(m.require(id)?.parent(), |op| op.main_op() == IrOp::Block)
}

fn hoist(
    b: &mut IrBuilder<'_>,
    dom: &DominatorTree,
    func: InstId,
    id: InstId,
) -> Result<bool, IrError> {
    let mut changed = false;
    let mut parent = block_of(b.module(), id)?.and_then(|block| dom.immediate_dominator(block));
    while let Some(outer) = parent {
        parent = dom.immediate_dominator(outer);
        let m = b.module();
        let Some(header) = m
            .match_id_through_attributed_type(m.block_terminator(outer)?, |op| {
                op.main_op() == IrOp::Loop
            })?
        else {
            continue;
        };
        if is_trivial_single_iteration_loop(m, Some(dom), func, header)?
            || dom.dominates_inst(m, m.require(header)?.required_operand(1)?, id)?
        {
            continue;
        }
        for operand in m.require(id)?.operands().flatten() {
            if m.has_descendant(func, operand)?
                && block_of(m, operand)?.is_none_or(|def| !dom.dominates(def, outer))
            {
                return Ok(changed);
            }
        }
        b.insert_with_undo(id, InsertLocation::Before(header))?;
        changed = true;
    }
    Ok(changed)
}

pub(crate) fn remove_in_func(
    b: &mut IrBuilder<'_>,
    func: InstId,
    hoist_invariants: bool,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let Some(entry) = b.module().children(func)?.next() else {
        return Ok(false);
    };
    let dom = compute_dominator_tree(b.module(), func)?.ok_or(IrError::InvalidControlFlow)?;
    let mut changed = false;
    let mut work = VecDeque::from([(entry, DeduplicateContext::default())]);
    while let Some((block, mut numbering)) = work.pop_front() {
        let children = b.module().children(block)?.collect::<Vec<_>>();
        for id in children {
            if b.module().inst(id).and_then(|inst| inst.parent()) != Some(block) {
                continue;
            }
            let Some(result) = numbering.deduplicate_with_module(b, Some(id), |m, id| {
                let Some(parent) = block_of(m, id)? else {
                    return Ok(false);
                };
                Ok(!dom.is_unreachable(parent) && m.is_movable_inst(id)?)
            })?
            else {
                return Err(IrError::InvalidInstruction);
            };
            if result != id {
                b.replace_uses(id, result)?;
                b.retire_siblings(&[id])?;
                changed = true;
            } else if b.module_mut().is_movable_inst(result)? && hoist_invariants {
                changed |= hoist(b, &dom, func, result)?;
            }
        }
        // Siblings must inherit only the expressions available at the dominator.
        for child in dom.immediately_dominated_blocks(block) {
            work.push_back((child, numbering.clone()));
        }
    }
    if b.module().require(func)?.op().main_op() == IrOp::Func {
        changed |= load_store(b, func, cache)?;
        changed |= eliminate_copies(b, func)?;
    }
    Ok(changed)
}

/// As with DCE, discard shared callee cache entries before introducing new effects.
pub fn remove_redundancy(
    module: &mut IrModule,
    hoist_invariants: bool,
    mut cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let m = b.module();
        let globals = m.children(m.root())?.collect::<Vec<_>>();
        let mut changed = false;
        for id in globals {
            if b.module().inst(id).is_none() {
                continue;
            }
            if let Some(generic) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
            {
                remove_in_func(b, generic, hoist_invariants, cache.as_deref_mut())?;
            }
            let m = b.module();
            if let Some(func) = m
                .match_id_through_attributed_type(m.get_generic_return_value(Some(id))?, |op| {
                    op.main_op() == IrOp::Func
                })?
            {
                changed |= remove_in_func(b, func, hoist_invariants, cache.as_deref_mut())?;
            }
        }
        Ok(changed)
    })
}

pub fn remove_redundancy_in_func(
    module: &mut IrModule,
    func: InstId,
    hoist_invariants: bool,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| remove_in_func(b, func, hoist_invariants, cache))
}

pub fn is_address_mutable(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(!is_pointer_to_immutable_location(m, get_root_addr(m, id)?)?)
}

fn borrow_space(m: &IrModule, ty: Option<InstId>) -> Result<Option<u64>, IrError> {
    m.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
    })?
    .map(|ptr| m.pointer_type_address_and_layout(ptr).map(|q| q.0))
    .transpose()
}

fn temporary_copy(m: &IrModule, store: InstId) -> Result<Option<(InstId, InstId)>, IrError> {
    let inst = m.require(store)?;
    let dest = inst.required_operand(0)?;
    if m.require(dest)?.op() != IrOp::Var
        || m.find_decoration(dest, IrOp::DisableCopyEliminationDecoration)?
            .is_some()
    {
        return Ok(None);
    }
    let Some(load) =
        m.match_through_attributed_type(inst.checked_operand(1)?, |op| op.main_op() == IrOp::Load)?
    else {
        return Ok(None);
    };
    let src = load.required_operand(0)?;
    if is_address_mutable(m, src)? {
        return Ok(None);
    }
    let root = get_root_addr(m, src)?;
    let space = match m.match_through_attributed_type(m.data_type(root)?, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? {
        Some(ptr) => m.pointer_type_address_and_layout(ptr)?.0,
        None => AddressSpace::Generic as u64,
    };
    if let Some(param) =
        m.match_id_through_attributed_type(Some(src), |op| op.main_op() == IrOp::Param)?
        && m.find_decoration_matching(param, |op| op.main_op() == IrOp::SemanticDecoration)?
            .is_some()
    {
        return Ok(None);
    }
    if let Some(block) = block_of(m, src)?
        && Some(block) != block_of(m, dest)?
    {
        return Ok(None);
    }
    for edge in m.uses(dest)? {
        let user = m.require(edge.user)?;
        if edge.user == store || user.op().main_op() == IrOp::Load {
            continue;
        }
        if user.op().main_op() != IrOp::Call {
            return Ok(None);
        }
        let Some(func) = m.match_id_through_attributed_type(user.checked_operand(0)?, |op| {
            op.main_op() == IrOp::Func
        })?
        else {
            return Ok(None);
        };
        let UseSlot::Operand(slot) = edge.slot else {
            return Ok(None);
        };
        let Some(index) = slot.checked_sub(1) else {
            return Ok(None);
        };
        let Some(param) = m.entry_params(func)?.nth(index as usize) else {
            return Ok(None);
        };
        if borrow_space(m, m.require(param)?.full_type())? != Some(space) {
            return Ok(None);
        }
    }
    Ok(Some((dest, src)))
}

fn eliminate_copies(b: &mut IrBuilder<'_>, func: InstId) -> Result<bool, IrError> {
    let mut changed = false;
    loop {
        let mut remove = Vec::new();
        let blocks = b.module().children(func)?.collect::<Vec<_>>();
        for block in blocks {
            let children = b.module().children(block)?.collect::<Vec<_>>();
            for id in children {
                let m = b.module();
                if m.require(id)?.op().main_op() != IrOp::Store {
                    continue;
                }
                if let Some((dest, src)) = temporary_copy(m, id)? {
                    b.replace_uses(dest, src)?;
                    remove.extend([id, dest]);
                }
            }
        }
        if remove.is_empty() {
            return Ok(changed);
        }
        b.retire_siblings(&remove)?;
        changed = true;
    }
}

pub fn remove_available_in_downstream_module_decorations(
    module: &mut IrModule,
    target: i32,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut remove = Vec::new();
        let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
        for id in globals {
            let m = b.module();
            let Some(func) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            let Some(dec) = m.find_decoration_matching(id, |op| {
                op.main_op() == IrOp::AvailableInDownstreamIRDecoration
            })?
            else {
                continue;
            };
            let format = m.int_value(m.require(dec)?.required_operand(0)?)? as i32;
            if format == target || (format == target::DXIL && target == target::HLSL) {
                remove.extend(m.children(func)?);
                b.add_decoration(func, IrOp::DownstreamModuleImportDecoration, &[])?;
            }
        }
        b.retire_siblings(&remove)
    })
}

fn access_chain(m: &IrModule, ptr: InstId) -> Result<Option<Vec<InstId>>, IrError> {
    let mut chain = Vec::new();
    let mut current = Some(ptr);
    while let Some(id) = current {
        if chain.contains(&id) {
            return Err(IrError::CyclicDependency);
        }
        chain.push(id);
        let inst = m.require(id)?;
        current = match inst.op() {
            IrOp::GetElementPtr | IrOp::FieldAddress => inst.checked_operand(0)?,
            _ => return Ok(Some(chain)),
        };
    }
    Ok(None)
}

fn scope_order(m: &IrModule, id: InstId) -> Result<u8, IrError> {
    let Some(attr) = m.find_attr(id, IrOp::MemoryScopeAttr)? else {
        return Ok(1);
    };
    let scope = m.int_value(m.require(attr)?.required_operand(0)?)? as i32;
    Ok(match scope {
        x if x == MemoryScope::CrossDevice as i32 => 7,
        x if x == MemoryScope::Device as i32 => 6,
        x if x == MemoryScope::QueueFamily as i32 => 5,
        x if x == MemoryScope::ShaderCall as i32 => 4,
        x if x == MemoryScope::Workgroup as i32 => 3,
        x if x == MemoryScope::Subgroup as i32 => 2,
        _ => 1,
    })
}

fn only_stored(m: &IrModule, chain: &[InstId]) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    for &id in chain {
        visited.insert(id);
        for edge in m.uses(id)? {
            let user = m.require(edge.user)?;
            if user.is_decoration() || visited.contains(&edge.user) {
                continue;
            }
            if user.op() == IrOp::Store && edge.slot == UseSlot::Operand(0) {
                continue;
            }
            return Ok(false);
        }
    }
    Ok(true)
}

fn removable_store(
    m: &mut IrModule,
    func: InstId,
    store: InstId,
    ptr: InstId,
    mut cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let node = m.require(store)?;
    let block = node.parent().ok_or(IrError::InvalidControlFlow)?;
    let val = node.checked_operand(1)?;
    let mut next = node.next();
    if m.uses(ptr)?.nth(1).is_none()
        && m.match_through_attributed_type(m.block_terminator(block)?, |op| {
            op.is_in(
                IrOp::FirstUnconditionalBranch,
                IrOp::LastUnconditionalBranch,
            )
        })?
        .is_none()
    {
        return Ok(false);
    }
    let order = scope_order(m, store)?;
    let mut visited = HashSet::new();
    while let Some(id) = next {
        let inst = m.require(id)?;
        if inst.op().main_op() == IrOp::Store
            && inst.checked_operand(0)? == Some(ptr)
            && order <= scope_order(m, id)?
        {
            return Ok(true);
        }
        let used = match inst.op() {
            IrOp::Load => {
                can_addresses_potentially_alias(m, None, func, inst.required_operand(0)?, ptr)?
            }
            IrOp::Call => can_call_access_address(m, func, id, ptr, cache.as_deref_mut())?,
            _ => can_inst_have_side_effect_at_address(m, func, id, ptr, cache.as_deref_mut())?,
        };
        if used {
            break;
        }
        let inst = m.require(id)?;
        if inst.op().is_in(
            IrOp::FirstUnconditionalBranch,
            IrOp::LastUnconditionalBranch,
        ) {
            let target = inst.required_operand(0)?;
            if visited.insert(target) {
                next = m.children(target)?.next();
                continue;
            }
        }
        next = inst.next();
    }
    // Also discard a store of a load from the same address if nothing
    // between them could have modified it.
    let Some(load) = m.match_through_attributed_type(val, |op| op.main_op() == IrOp::Load)? else {
        return Ok(false);
    };
    if load.checked_operand(0)? != Some(ptr) || load.parent() != Some(block) {
        return Ok(false);
    }
    let mut current = load.next();
    while let Some(id) = current {
        if id == store {
            break;
        }
        if can_inst_have_side_effect_at_address(m, func, id, ptr, cache.as_deref_mut())? {
            return Ok(false);
        }
        current = m.require(id)?.next();
    }
    Ok(true)
}

fn try_remove_store(
    b: &mut IrBuilder<'_>,
    func: InstId,
    store: InstId,
    ptr: InstId,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let m = b.module();
    let Some(chain) = access_chain(m, ptr)? else {
        return Ok(false);
    };
    let root = *chain.last().expect("nonempty address chain");
    if !is_child_inst_of(m, root, func)? {
        if m.require(ptr)?.op().main_op() == IrOp::GlobalVar
            && let Some(ty) = m.data_type(ptr)?
            && m.pointer_type_address_and_layout(m.require(ty)?)?.0
                == AddressSpace::ThreadLocal as u64
            && m.uses(ptr)?.all(|edge| edge.user == store)
        {
            b.retire_siblings(&[store, ptr])?;
            return Ok(true);
        }
        return Ok(false);
    }
    if (m.require(root)?.op().main_op() == IrOp::Var && only_stored(m, &chain)?)
        || removable_store(b.module_mut(), func, store, ptr, cache)?
    {
        b.retire_siblings(&[store])?;
        return Ok(true);
    }
    Ok(false)
}

pub fn is_externally_modifiable_addr(m: &IrModule, root: Option<InstId>) -> Result<bool, IrError> {
    let Some(id) = root else { return Ok(false) };
    Ok(borrow_space(m, m.data_type(id)?)?
        .is_none_or(|space| space == AddressSpace::UserPointer as u64))
}

fn try_remove_load(
    b: &mut IrBuilder<'_>,
    func: InstId,
    load: InstId,
    ptr: InstId,
    mut cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let order = scope_order(b.module(), load)?;
    let mut prev = b.module().require(load)?.prev();
    while let Some(id) = prev {
        let inst = b.module().require(id)?;
        prev = inst.prev();
        if inst.op().main_op() == IrOp::Store
            && inst.checked_operand(0)? == Some(ptr)
            && order <= scope_order(b.module(), id)?
        {
            let value = inst.required_operand(1)?;
            b.replace_uses(load, value)?;
            b.retire_siblings(&[load])?;
            return Ok(true);
        }
        if can_inst_have_side_effect_at_address(
            b.module_mut(),
            func,
            id,
            ptr,
            cache.as_deref_mut(),
        )? {
            break;
        }
    }
    Ok(false)
}

fn narrow_loads(b: &mut IrBuilder<'_>, ptr: InstId, field: bool) -> Result<bool, IrError> {
    let m = b.module();
    if is_externally_modifiable_addr(m, Some(get_root_addr(m, ptr)?))? {
        return Ok(false);
    }
    let extract = if field {
        IrOp::FieldExtract
    } else {
        IrOp::GetElement
    };
    let mut changed = false;
    b.traverse_uses(ptr, |b, edge| {
        let Some(load) = b
            .module()
            .match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == IrOp::Load)?
        else {
            return Ok(());
        };
        b.traverse_uses(load, |b, edge| {
            let Some(id) = b
                .module()
                .match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == extract)?
            else {
                return Ok(());
            };
            let inst = b.module().require(id)?;
            if inst.checked_operand(0)? != Some(load) {
                return Ok(());
            }
            let key = inst.checked_operand(1)?;
            b.set_insert_location(InsertLocation::Before(id));
            let addr = if field {
                b.emit_field_address(ptr, key.ok_or(IrError::InvalidOperand)?)?
            } else {
                b.emit_element_address(ptr, key)?
            };
            let value = b.emit_load(addr)?;
            b.replace_uses(id, value)?;
            changed = true;
            Ok(())
        })
    })?;
    Ok(changed)
}

fn load_store(
    b: &mut IrBuilder<'_>,
    func: InstId,
    mut cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let mut changed = false;
    let blocks = b.module().children(func)?.collect::<Vec<_>>();
    for block in blocks {
        let mut earlier = HashSet::new();
        let mut current = b.module().children(block)?.next();
        while let Some(id) = current {
            let inst = b.module().require(id)?;
            current = inst.next();
            match inst.op().main_op() {
                IrOp::Load => {
                    let ptr = inst.required_operand(0)?;
                    if earlier.contains(&ptr) {
                        changed |= try_remove_load(b, func, id, ptr, cache.as_deref_mut())?;
                    }
                }
                op if op.is_in(IrOp::FirstStoreBase, IrOp::LastStoreBase) => {
                    let ptr = inst.required_operand(0)?;
                    if try_remove_store(b, func, id, ptr, cache.as_deref_mut())? {
                        changed = true;
                    } else if op == IrOp::Store {
                        earlier.insert(ptr);
                    }
                }
                IrOp::GetElementPtr => changed |= narrow_loads(b, id, false)?,
                IrOp::FieldAddress => changed |= narrow_loads(b, id, true)?,
                _ => {}
            }
        }
    }
    Ok(changed)
}

pub fn eliminate_redundant_load_store(
    module: &mut IrModule,
    func: InstId,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| load_store(b, func, cache))
}
