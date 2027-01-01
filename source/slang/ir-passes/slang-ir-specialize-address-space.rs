// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-address-space.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot},
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    ir_util::get_phi_args,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_system_shared::AddressSpace,
};
use indexmap::{IndexMap, IndexSet};
use std::collections::{HashMap, HashSet};

const GENERIC: u64 = AddressSpace::Generic as u64;

fn pointer(m: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })
}

fn arg(m: &IrModule, id: InstId, i: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(i)
}

fn address(m: &IrModule, ty: Option<InstId>) -> Result<u64, IrError> {
    let Some(ptr) = pointer(m, ty)? else {
        return Ok(GENERIC);
    };
    Ok(m.pointer_type_address_and_layout(m.require(ptr)?)?.0)
}

fn with_space(b: &mut IrBuilder<'_>, ptr: InstId, space: u64) -> Result<InstId, IrError> {
    let m = b.module();
    let node = m.require(ptr)?;
    let (access, _, layout) = m.pointer_type_qualifiers(ptr)?;
    b.get_pointer_type_raw(node.op(), node.checked_operand(0)?, access, space, layout)
}

fn set_type(b: &mut IrBuilder<'_>, inst: InstId, ty: InstId) -> Result<(), IrError> {
    b.with_insert_location(InsertLocation::Before(inst), |b| b.set_data_type(inst, ty))
}

pub trait AddressSpaceSpecializationContext {
    fn get_addr_space(&self, inst: Option<InstId>) -> u64;
}

/// Spaces are raw IR integers so backend-specific values survive specialization.
pub trait InitialAddressSpaceAssigner {
    fn try_assign_address_space(
        &mut self,
        m: &IrModule,
        inst: InstId,
    ) -> Result<Option<u64>, IrError>;
    fn get_address_space_from_var_type(
        &mut self,
        m: &IrModule,
        ty: Option<InstId>,
    ) -> Result<u64, IrError>;
    fn get_leaf_inst_address_space(&mut self, m: &IrModule, inst: InstId) -> Result<u64, IrError>;
}

pub struct NoOpInitialAddressSpaceAssigner;
impl InitialAddressSpaceAssigner for NoOpInitialAddressSpaceAssigner {
    fn try_assign_address_space(
        &mut self,
        _m: &IrModule,
        _inst: InstId,
    ) -> Result<Option<u64>, IrError> {
        Ok(None)
    }
    fn get_address_space_from_var_type(
        &mut self,
        m: &IrModule,
        ty: Option<InstId>,
    ) -> Result<u64, IrError> {
        address(m, ty)
    }
    fn get_leaf_inst_address_space(
        &mut self,
        _m: &IrModule,
        _inst: InstId,
    ) -> Result<u64, IrError> {
        Ok(GENERIC)
    }
}

pub fn propagate_address_space_from_insts(
    module: &mut IrModule,
    initial: Vec<InstId>,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| propagate(b, initial))
}

pub(crate) fn propagate(b: &mut IrBuilder<'_>, mut work: Vec<InstId>) -> Result<(), IrError> {
    let mut visited = work.iter().copied().collect::<HashSet<_>>();
    let mut cursor = 0;
    while cursor < work.len() {
        let id = work[cursor];
        cursor += 1;
        let Some(ptr) = pointer(b.module(), b.module().data_type(id)?)? else {
            continue;
        };
        let uses = b.module().uses(id)?.collect::<Vec<_>>();
        for edge in uses {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let m = b.module();
            let mut user = edge.user;
            let node = m.require(user)?;
            if matches!(node.op(), IrOp::Loop | IrOp::UnconditionalBranch) {
                let UseSlot::Operand(slot) = edge.slot else {
                    continue;
                };
                let first = node.operand_count() as usize - m.branch_arguments(user)?.len();
                let Some(index) = (slot as usize).checked_sub(first) else {
                    continue;
                };
                let Some(param) = m.block_params(node.required_operand(0)?)?.nth(index) else {
                    continue;
                };
                user = param;
            }
            if !matches!(
                m.require(user)?.op(),
                IrOp::FieldAddress | IrOp::GetElementPtr | IrOp::GetOffsetPtr | IrOp::Param
            ) {
                continue;
            }
            let ty = m.data_type(user)?;
            let Some(element) = b.try_get_pointed_to_type(ty)? else {
                continue;
            };
            let new = b.get_pointer_type_with_address_space(element, ptr)?;
            if Some(new) != ty {
                b.set_full_type(user, new)?;
                // The native walk queues users of the rewritten value.
                for edge in b.module().uses(user)? {
                    if visited.insert(edge.user) {
                        work.push(edge.user);
                    }
                }
            }
        }
    }
    Ok(())
}

struct Context<'a, 's> {
    assigner: &'a mut dyn InitialAddressSpaceAssigner,
    sink: Option<&'s mut DiagnosticSink>,
    spaces: IndexMap<InstId, u64>,
    slots: HashMap<InstId, u64>,
    diagnosed: HashSet<InstId>,
    work: Vec<(InstId, Option<usize>)>,
    cache: HashMap<(InstId, Vec<u64>), InstId>,
    origins: HashMap<InstId, InstId>,
    obsolete: IndexSet<InstId>,
}

impl AddressSpaceSpecializationContext for Context<'_, '_> {
    fn get_addr_space(&self, inst: Option<InstId>) -> u64 {
        inst.and_then(|id| self.spaces.get(&id).copied())
            .unwrap_or(GENERIC)
    }
}

impl Context<'_, '_> {
    fn specialize(
        &mut self,
        b: &mut IrBuilder<'_>,
        func: InstId,
        spaces: &[u64],
    ) -> Result<InstId, IrError> {
        b.set_insert_location(InsertLocation::Before(func));
        let new =
            clone_inst(&mut IrCloneEnv::default(), b, func)?.ok_or(IrError::InvalidOperand)?;
        let params = b.module().entry_params(new)?.collect::<Vec<_>>();
        for (i, param) in params.into_iter().enumerate() {
            if let Some(ptr) = pointer(b.module(), b.module().data_type(param)?)? {
                let space = *spaces.get(i).ok_or(IrError::InvalidOperand)?;
                let ty = with_space(b, ptr, space)?;
                set_type(b, param, ty)?;
                self.spaces.insert(param, space);
            }
        }
        b.fix_up_func_type(new)?;
        self.origins.insert(new, func);
        Ok(new)
    }

    fn result_space(&mut self, m: &IrModule, func: InstId) -> Result<u64, IrError> {
        self.assigner
            .get_address_space_from_var_type(m, m.function_result_type(func)?)
    }

    fn phi(&self, m: &IrModule, id: InstId) -> Result<u64, IrError> {
        let mut joined = GENERIC;
        for value in get_phi_args(m, id)? {
            let space = self.get_addr_space(value);
            if space != GENERIC {
                joined = space;
            }
        }
        Ok(joined)
    }

    fn call(&mut self, b: &mut IrBuilder<'_>, id: InstId, caller: usize) -> Result<bool, IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let Some(callee) = m.match_id_through_attributed_type(inst.checked_operand(0)?, |op| {
            op.main_op() == IrOp::Func
        })?
        else {
            return Ok(false);
        };
        let args = inst
            .operands()
            .skip(1)
            .map(|value| self.get_addr_space(value))
            .collect::<Vec<_>>();
        if args.iter().all(|&s| s == GENERIC) {
            // Preserve repeated visits from distinct call sites, even for the
            // same callee. Only a cycle in this path could requeue itself forever.
            let mut path = Some(caller);
            while let Some(index) = path {
                let (ancestor, parent) = self.work[index];
                if ancestor == callee {
                    return Ok(false);
                }
                path = parent;
            }
            self.work.push((callee, Some(caller)));
            return Ok(false);
        }
        if m.children(callee)?.next().is_none() {
            return Ok(false);
        }
        let origin = self.origins.get(&callee).copied().unwrap_or(callee);
        let key = (origin, args);
        let new = if let Some(&cached) = self.cache.get(&key) {
            cached
        } else {
            let new = b.with_fresh_context(|b| self.specialize(b, origin, &key.1))?;
            self.cache.insert(key, new);
            self.work.push((new, Some(caller)));
            new
        };
        let mut call = id;
        if Some(new) != b.module().require(id)?.checked_operand(0)? {
            b.set_insert_location(InsertLocation::Before(id));
            call = b.replace_operand(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(0),
                },
                Some(new),
            )?;
            self.obsolete.insert(callee);
        }
        let result = self.result_space(b.module(), new)?;
        if result != GENERIC {
            self.spaces.insert(call, result);
            return Ok(true);
        }
        Ok(false)
    }

    fn function(&mut self, b: &mut IrBuilder<'_>, index_in_work: usize) -> Result<bool, IrError> {
        let func = self.work[index_in_work].0;
        let mut result_changed = false;
        let blocks = b.module().children(func)?.collect::<Vec<_>>();
        loop {
            let mut changed = false;
            for (index, &block) in blocks.iter().enumerate() {
                let children = b.module().children(block)?.collect::<Vec<_>>();
                for id in children {
                    let m = b.module();
                    let node = m.require(id)?;
                    let op = node.op();
                    if let Some(&old) = self.spaces.get(&id) {
                        if op == IrOp::Param && index != 0 {
                            let joined = self.phi(m, id)?;
                            if joined != GENERIC && old != joined {
                                self.spaces.insert(id, joined);
                                changed = true;
                            }
                        }
                        continue;
                    }
                    let known = self
                        .assigner
                        .get_address_space_from_var_type(m, m.data_type(id)?)?;
                    if known != GENERIC {
                        self.spaces.insert(id, known);
                        changed = true;
                        if op != IrOp::Call {
                            continue;
                        }
                    }
                    let space = match op {
                        IrOp::Var | IrOp::RWStructuredBufferGetElementPtr | IrOp::Load => {
                            self.assigner.try_assign_address_space(m, id)?
                        }
                        IrOp::GetElementPtr
                        | IrOp::FieldAddress
                        | IrOp::GetOffsetPtr
                        | IrOp::BitCast => Some(self.get_addr_space(node.checked_operand(0)?))
                            .filter(|&s| s != GENERIC),
                        IrOp::Param if index != 0 => {
                            Some(self.phi(m, id)?).filter(|&s| s != GENERIC)
                        }
                        IrOp::Call => {
                            changed |= self.call(b, id, index_in_work)?;
                            None
                        }
                        IrOp::Return => {
                            let actual = self.get_addr_space(node.checked_operand(0)?);
                            if actual != GENERIC && self.result_space(m, func)? != actual {
                                let ptr = pointer(m, m.function_result_type(func)?)?
                                    .ok_or(IrError::InvalidOperand)?;
                                b.set_insert_location(InsertLocation::Before(func));
                                let result = with_space(b, ptr, actual)?;
                                b.fix_up_func_type_with_result(func, Some(result))?;
                                result_changed = true;
                            }
                            None
                        }
                        _ => None,
                    };
                    if let Some(space) = space {
                        self.spaces.insert(id, space);
                        changed = true;
                    }
                }
            }
            if !changed {
                return Ok(result_changed);
            }
        }
    }

    // During slot reconciliation a local load's declared pointee may still be
    // stale. Follow the recorded contents instead, including through projections.
    fn stored_space(&self, m: &IrModule, mut value: InstId) -> Result<u64, IrError> {
        loop {
            if let Some(load) =
                m.match_through_attributed_type(Some(value), |op| op.main_op() == IrOp::Load)?
            {
                let ptr = load.required_operand(0)?;
                if matches!(m.require(ptr)?.op(), IrOp::Var | IrOp::DebugVar) {
                    return Ok(self.slots.get(&ptr).copied().unwrap_or(GENERIC));
                }
            }
            match m.require(value)?.op() {
                IrOp::GetOffsetPtr | IrOp::GetElementPtr | IrOp::FieldAddress => {
                    value = arg(m, value, 0)?
                }
                IrOp::Param if !self.spaces.contains_key(&value) => return Ok(GENERIC),
                _ => break,
            }
        }
        let mapped = self.get_addr_space(Some(value));
        if mapped != GENERIC {
            return Ok(mapped);
        }
        address(m, m.data_type(value)?)
    }

    fn reconcile_slot(
        &mut self,
        b: &mut IrBuilder<'_>,
        slot: InstId,
        loads: &mut Vec<InstId>,
    ) -> Result<bool, IrDiagnosticError> {
        let m = b.module();
        let node = m.require(slot)?;
        let Some(outer) = pointer(m, node.full_type())? else {
            return Ok(false);
        };
        let Some(inner) = pointer(m, m.require(outer)?.checked_operand(0)?)? else {
            return Ok(false);
        };
        let mut space = GENERIC;
        let mut conflict = false;
        for edge in m.uses(slot)? {
            if let Some(store) = m.match_through_attributed_type(Some(edge.user), |op| {
                matches!(op.main_op(), IrOp::Store | IrOp::DebugValue)
            })? && store.checked_operand(0)? == Some(slot)
            {
                let actual = self.stored_space(m, store.required_operand(1)?)?;
                if actual == GENERIC {
                    continue;
                }
                if space == GENERIC {
                    space = actual;
                } else if actual != space {
                    conflict = true;
                }
            }
        }
        if conflict {
            if let Some(sink) = self.sink.as_deref_mut()
                && node.op() == IrOp::Var
                && self.diagnosed.insert(slot)
            {
                let subject = m.diagnostic_subject(slot)?;
                emit_generated(
                    sink,
                    b"inconsistentPointerAddressSpace",
                    &[
                        ("inst", DiagnosticValue::IrInst(&subject)),
                        ("location", DiagnosticValue::Location(node.source_loc)),
                    ],
                )?;
            }
            return Ok(false);
        }
        if space == GENERIC {
            return Ok(false);
        }
        let progress = self.slots.insert(slot, space) != Some(space);
        if address(m, Some(inner))? == space {
            return Ok(progress);
        }
        b.set_insert_location(InsertLocation::Before(slot));
        let contained = with_space(b, inner, space)?;
        let new = b.get_pointer_type_with_address_space(contained, outer)?;
        set_type(b, slot, new)?;
        let uses = b.module().uses(slot)?.collect::<Vec<_>>();
        for edge in uses {
            if let Some(load) = b
                .module()
                .match_id_through_attributed_type(Some(edge.user), |op| {
                    op.main_op() == IrOp::Load
                })?
                && b.module().require(load)?.checked_operand(0)? == Some(slot)
            {
                set_type(b, load, contained)?;
                loads.push(load);
            }
        }
        Ok(true)
    }

    fn reconcile(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrDiagnosticError> {
        let m = b.module();
        let mut candidates = Vec::new();
        for global in m.children(m.root())? {
            if let Some(func) =
                m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            {
                for block in m.children(func)? {
                    for inst in m.children(block)? {
                        if matches!(m.require(inst)?.op(), IrOp::Var | IrOp::DebugVar) {
                            candidates.push(inst);
                        }
                    }
                }
            }
        }
        loop {
            let mut loads = Vec::new();
            loop {
                let mut changed = false;
                for &slot in &candidates {
                    changed |= self.reconcile_slot(b, slot, &mut loads)?;
                }
                if !changed {
                    break;
                }
            }
            if loads.is_empty() {
                return Ok(());
            }
            b.with_fresh_context(|b| propagate(b, loads))?;
        }
    }

    fn run(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrDiagnosticError> {
        let m = b.module();
        for global in m.children(m.root())? {
            let space = self.assigner.get_leaf_inst_address_space(m, global)?;
            if space != GENERIC {
                self.spaces.insert(global, space);
            }
            if let Some(func) =
                m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
                && m.find_decoration(func, IrOp::EntryPointDecoration)?
                    .is_some()
            {
                self.work.push((func, None));
            }
        }
        if self.sink.is_some() {
            self.reconcile(b)?;
        }
        while !self.work.is_empty() {
            // Revisit callers only for result types changed in this round.
            let mut callers = IndexSet::new();
            let mut index = 0;
            while let Some(&(func, _)) = self.work.get(index) {
                if self.function(b, index)? {
                    let m = b.module();
                    for edge in m.uses(func)? {
                        if let Some(call) = m
                            .match_id_through_attributed_type(Some(edge.user), |op| {
                                op.main_op() == IrOp::Call
                            })?
                            && let Some(parent) = m.parent_func(call)?
                        {
                            callers.insert(parent);
                        }
                    }
                }
                index += 1;
            }
            self.work = callers.into_iter().map(|f| (f, None)).collect();
        }

        for (&inst, &space) in &self.spaces {
            let m = b.module();
            if let Some(ptr) = pointer(m, m.data_type(inst)?)?
                && address(m, Some(ptr))? != space
            {
                b.set_insert_location(InsertLocation::Before(inst));
                let ty = with_space(b, ptr, space)?;
                set_type(b, inst, ty)?;
            }
        }
        let mut deferred = Vec::new();
        for &func in &self.obsolete {
            if b.module().require(func)?.first_use().is_none() {
                b.detach_dead_subtree(func, &mut deferred)?;
            }
        }
        b.retire_deferred(deferred)?;
        Ok(())
    }
}

pub fn specialize_address_space(
    module: &mut IrModule,
    assigner: &mut dyn InitialAddressSpaceAssigner,
    sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrDiagnosticError> {
    let mut context = Context {
        assigner,
        sink,
        spaces: IndexMap::new(),
        slots: HashMap::new(),
        diagnosed: HashSet::new(),
        work: Vec::new(),
        cache: HashMap::new(),
        origins: HashMap::new(),
        obsolete: IndexSet::new(),
    };
    IrBuilder::new(module).transact_result(|b| context.run(b))
}
