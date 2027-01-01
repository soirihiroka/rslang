// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-eliminate-phis.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, SideEffectAnalysisOptions},
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::IrOp,
    ir_ssa_register_allocate::{RegisterInfo, allocate_registers_for_func},
    ir_util::{is_composite_type, is_scalar_or_vector_type},
};
use indexmap::IndexMap;
use std::collections::HashMap;

/// From slang-ir-liveness.h.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum LivenessMode {
    Disabled,
    Enabled,
}

#[derive(Clone, Copy, Debug)]
pub struct PhiEliminationOptions {
    pub preserve_scalar_and_composite_phis: bool,
    pub use_register_allocation: bool,
}
impl Default for PhiEliminationOptions {
    fn default() -> Self {
        Self {
            preserve_scalar_and_composite_phis: false,
            use_register_allocation: true,
        }
    }
}
impl PhiEliminationOptions {
    pub fn fast() -> Self {
        Self {
            use_register_allocation: false,
            ..Self::default()
        }
    }
    pub fn should_eliminate_phi_for_type(self, m: &IrModule, ty: InstId) -> Result<bool, IrError> {
        let ty = m
            .unwrap_attributed_type(Some(ty))?
            .ok_or(IrError::InvalidPayload)?;
        Ok(!self.preserve_scalar_and_composite_phis
            || !(is_scalar_or_vector_type(m, ty)?
                || is_composite_type(m, ty)?
                || m.require(ty)?.op().main_op() == IrOp::MatrixType))
    }
}

fn terminator(m: &IrModule, block: InstId) -> Result<InstId, IrError> {
    m.block_terminator(block)?
        .ok_or(IrError::InvalidControlFlow)
}

fn insertion_point(
    m: &IrModule,
    dom: &DominatorTree,
    entry: InstId,
    reg: &RegisterInfo,
) -> Result<InstId, IrError> {
    let mut current: Option<(InstId, InstId)> = None;
    for &id in &reg.insts {
        let inst = m.require(id)?;
        let mut block = inst.parent().ok_or(IrError::InvalidControlFlow)?;
        let mut point = id;
        if inst.op() == IrOp::Param {
            block = dom
                .immediate_dominator(block)
                .ok_or(IrError::InvalidControlFlow)?;
            point = terminator(m, block)?;
        }
        let (mut common, mut before) = current.unwrap_or((block, point));
        while !dom.dominates(common, block) && common != entry {
            common = dom
                .immediate_dominator(common)
                .ok_or(IrError::InvalidControlFlow)?;
            before = terminator(m, common)?;
        }
        if common == block && !dom.dominates_inst(m, before, point)? {
            before = point;
        }
        current = Some((common, before));
    }
    current
        .map(|(_, point)| point)
        .ok_or(IrError::InvalidControlFlow)
}

fn can_fold_load(m: &mut IrModule, load: InstId, site: InstId) -> Result<bool, IrError> {
    if m.require(load)?.parent() != m.require(site)?.parent() {
        return Ok(false);
    }
    let addr = m.require(load)?.required_operand(0)?;
    if !matches!(m.require(addr)?.op(), IrOp::Var | IrOp::Param) {
        return Ok(false);
    }
    let mut next = Some(load);
    while let Some(id) = next {
        if id == site {
            return Ok(true);
        }
        let inst = m.require(id)?;
        next = inst.next();
        if matches!(
            inst.op(),
            IrOp::Store | IrOp::GetElementPtr | IrOp::FieldAddress
        ) {
            if inst.checked_operand(0)? == Some(addr) {
                return Ok(false);
            }
        } else if m.might_have_side_effects(id, SideEffectAnalysisOptions::None, None)? {
            return Ok(false);
        }
    }
    Ok(false)
}

struct Param {
    id: InstId,
    temp: Option<InstId>,
}

struct Assignment {
    original: Option<InstId>,
    source: Option<usize>,
    current: Option<InstId>,
    // Pending copies that still need the old destination value. None means done.
    waiting: Option<usize>,
}

fn perform(
    b: &mut IrBuilder<'_>,
    mode: LivenessMode,
    branch: InstId,
    params: &[Param],
    copies: &mut [Assignment],
    mut i: usize,
) -> Result<(), IrError> {
    while copies[i].waiting == Some(0) {
        let temp = params[i].temp.ok_or(IrError::InvalidControlFlow)?;
        let source = copies[i].source;
        let value = source.map_or(copies[i].original, |src| copies[src].current);
        if mode == LivenessMode::Enabled {
            b.emit_live_range_start(temp)?;
        }
        let m = b.module();
        if m.match_through_attributed_type(value, |op| {
            op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
        })?
        .is_none()
        {
            let load =
                m.match_id_through_attributed_type(value, |op| op.main_op() == IrOp::Load)?;
            let redundant = if let Some(id) = load
                && m.require(id)?.checked_operand(0)? == Some(temp)
            {
                can_fold_load(b.module_mut(), id, branch)?
            } else {
                false
            };
            if !redundant {
                b.emit_store(temp, value)?;
            }
        }
        copies[i].waiting = None;
        let Some(src) = source else { break };
        let Some(count) = &mut copies[src].waiting else {
            break;
        };
        *count = count.checked_sub(1).ok_or(IrError::InvalidControlFlow)?;
        i = src;
    }
    Ok(())
}

fn predecessor(
    b: &mut IrBuilder<'_>,
    mode: LivenessMode,
    pred: InstId,
    params: &[Param],
    indices: &HashMap<InstId, usize>,
) -> Result<(), IrError> {
    let m = b.module();
    let branch = terminator(m, pred)?;
    let args = m.branch_arguments(branch)?;
    if args.len() != params.len() {
        return Err(IrError::InvalidControlFlow);
    }
    let mut copies = Vec::with_capacity(args.len());
    for (param, original) in params.iter().zip(args) {
        copies.push(Assignment {
            original,
            source: original.and_then(|arg| indices.get(&arg).copied()),
            current: Some(param.id),
            waiting: (original != Some(param.id) && param.temp.is_some()).then_some(0),
        });
    }
    for i in 0..copies.len() {
        if copies[i].waiting.is_some()
            && let Some(src) = copies[i].source
            && let Some(count) = &mut copies[src].waiting
        {
            *count += 1;
        }
    }
    b.set_insert_location(InsertLocation::Before(branch));
    for i in 0..copies.len() {
        perform(b, mode, branch, params, &mut copies, i)?;
    }
    // All remaining copies form cycles. Save one destination per cycle before overwriting it.
    for i in 0..copies.len() {
        if copies[i].waiting.is_some_and(|count| count > 0) {
            copies[i].current =
                Some(b.emit_load(params[i].temp.ok_or(IrError::InvalidControlFlow)?)?);
            copies[i].waiting = Some(0);
        }
        perform(b, mode, branch, params, &mut copies, i)?;
        debug_assert!(copies[i].waiting.is_none());
    }
    let mut kept = 0;
    for param in params {
        if param.temp.is_some() {
            b.remove_branch_argument_from(&[branch], kept)?;
        } else {
            kept += 1;
        }
    }
    Ok(())
}

fn block_params(
    b: &mut IrBuilder<'_>,
    block: InstId,
    dom: &DominatorTree,
    temps: &mut IndexMap<InstId, InstId>,
    mode: LivenessMode,
    options: PhiEliminationOptions,
) -> Result<(), IrError> {
    let m = b.module();
    let ids = m.block_params(block)?.collect::<Vec<_>>();
    let point = if let Some(parent) = dom.immediate_dominator(block) {
        terminator(m, parent)?
    } else {
        m.first_ordinary_inst(block)?
            .ok_or(IrError::InvalidControlFlow)?
    };
    b.set_insert_location(InsertLocation::Before(point));
    let mut params = Vec::new();
    let mut indices = HashMap::new();
    for id in ids {
        indices.insert(id, params.len());
        let m = b.module();
        let inst = m.require(id)?;
        let mut temp = temps.get(&id).copied();
        if temp.is_none()
            && options.should_eliminate_phi_for_type(
                m,
                inst.full_type().ok_or(IrError::InvalidPayload)?,
            )?
        {
            let loc = inst.source_loc;
            let ty = m.data_type(id)?.ok_or(IrError::InvalidPayload)?;
            let var = b.emit_var(ty, None)?;
            b.transfer_decorations(id, var)?;
            b.set_inst_source_loc(var, loc)?;
            temp = Some(var);
        }
        params.push(Param { id, temp });
    }
    let preds = b
        .module()
        .block_predecessors(block)?
        .map(|p| p?.ok_or(IrError::InvalidControlFlow))
        .collect::<Result<Vec<_>, _>>()?;
    for pred in preds {
        predecessor(b, mode, pred, &params, &indices)?;
    }
    for Param { id, temp } in params {
        let Some(var) = temp else { continue };
        let loc = b.module().require(id)?.source_loc;
        while let Some(edge) = b.module().require(id)?.first_use() {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let load = b.emit_load(var)?;
            b.set_inst_source_loc(load, loc)?;
            b.replace_operand(edge, Some(load))?;
        }
        b.retire_siblings(&[id])?;
        // Dictionary uses dense storage and fills erased slots from the end.
        temps.swap_remove(&id);
    }
    Ok(())
}

fn update_registers(
    b: &mut IrBuilder<'_>,
    temps: &IndexMap<InstId, InstId>,
) -> Result<(), IrError> {
    for (&id, &temp) in temps {
        let inst = b.module().require(id)?;
        if inst.op() != IrOp::UpdateElement {
            continue;
        }
        let old = inst.checked_operand(0)?;
        let value = inst.checked_operand(1)?;
        let chain = inst.operands().skip(2).collect::<Vec<_>>();
        b.set_insert_location(InsertLocation::Before(id));
        if old.and_then(|id| temps.get(&id)) != Some(&temp) {
            b.emit_store(temp, old)?;
        }
        let address = b.emit_element_address_chain_impl(temp, &chain, None)?;
        b.emit_store(address, value)?;
    }
    for (&id, &temp) in temps {
        while let Some(edge) = b.module().require(id)?.first_use() {
            b.set_insert_location(InsertLocation::Before(edge.user));
            let value = b.emit_load(temp)?;
            b.set_use_exact(edge, Some(value))?;
        }
        b.retire_siblings(&[id])?;
    }
    Ok(())
}

pub(crate) fn eliminate_phis_in_builder(
    b: &mut IrBuilder<'_>,
    func: InstId,
    mode: LivenessMode,
    options: PhiEliminationOptions,
) -> Result<(), IrError> {
    let blocks = b.module().children(func)?.collect::<Vec<_>>();
    let Some(&entry) = blocks.first() else {
        return Ok(());
    };
    let mut dom = None;
    let mut temps = IndexMap::new();
    if options.use_register_allocation {
        let allocation = allocate_registers_for_func(b.module(), func, &mut dom, options)?;
        for regs in allocation.map_type_to_register_list.values() {
            for reg in regs {
                let tree = dom.as_deref().ok_or(IrError::InvalidControlFlow)?;
                let point = insertion_point(b.module(), tree, entry, reg)?;
                b.set_insert_location(InsertLocation::Before(point));
                let temp = b.emit_var(reg.ty, None)?;
                for &id in &reg.insts {
                    b.transfer_decorations(id, temp)?;
                    temps.insert(id, temp);
                }
            }
        }
    }
    for &block in &blocks[1..] {
        if b.module().block_params(block)?.next().is_none() {
            continue;
        }
        if dom.is_none() {
            dom = compute_dominator_tree(b.module(), func)?.map(std::sync::Arc::new);
        }
        let tree = dom.as_deref().ok_or(IrError::InvalidControlFlow)?;
        block_params(b, block, tree, &mut temps, mode, options)?;
    }
    update_registers(b, &temps)
}

pub fn eliminate_phis_in_func(
    module: &mut IrModule,
    func: InstId,
    mode: LivenessMode,
    options: PhiEliminationOptions,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| eliminate_phis_in_builder(b, func, mode, options))
}

/// Replace selected block parameters with storage and parallel assignments.
pub fn eliminate_phis(
    module: &mut IrModule,
    mode: LivenessMode,
    options: PhiEliminationOptions,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut next = b.module().children(b.module().root())?.next();
        while let Some(id) = next {
            if matches!(b.module().require(id)?.op(), IrOp::Func | IrOp::GlobalVar) {
                eliminate_phis_in_builder(b, id, mode, options)?;
            }
            next = b.module().require(id)?.next();
        }
        Ok(())
    })
}
