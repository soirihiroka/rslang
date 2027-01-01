// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-resource-selections.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilitySet,
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, InstPayload, IrBuilder, IrDiagnosticError, IrError, IrModule,
        UseSlot, is_ir_type_op,
    },
    ir_clone::{IrCloneEnv, clone_inst},
    ir_insts_info::IrOp,
    ir_missing_return::is_khronos_target,
    ir_resource_selection_diagnostics::diagnose_resource_selection_dispatch,
    ir_specialize_function_call::SpecializationTarget,
    ir_util::{get_param_index_in_block, has_generic_assembly_implementation, is_first_block},
    legalize_types::is_resource_type,
};
use indexmap::{IndexMap, IndexSet};
use std::collections::{HashMap, HashSet};

/// A recipe fixes the resource construction operations. Only the selector
/// and varying payloads travel through ordinary SSA control flow.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Operand {
    Resource(usize),
    Payload(InstId),
    Fixed(InstId),
}

#[derive(Clone, Eq, PartialEq, Hash)]
struct Key {
    op: IrOp,
    ty: InstId,
    operands: Vec<Operand>,
}
struct Recipe {
    types: Vec<InstId>,
    number: usize,
}
#[derive(Default)]
struct Value {
    deps: Vec<InstId>,
    recipes: IndexSet<usize>,
    selector: Option<InstId>,
    payloads: HashMap<usize, Vec<InstId>>,
    root: bool,
}

#[derive(Default)]
struct Graph {
    values: IndexMap<InstId, Value>,
    recipes: IndexMap<Key, Recipe>,
    type_counts: HashMap<InstId, usize>,
    original_params: IndexMap<InstId, Vec<InstId>>,
    consumers: IndexMap<InstId, IndexSet<InstId>>,
    selected: HashSet<InstId>,
    index_type: Option<InstId>,
}

fn data(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}

fn is_selection(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let ty = m.data_type(id)?;
    if !is_resource_type(m, ty)?
        || m.match_through_attributed_type(m.unwrap_array(ty)?, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .is_some()
    {
        return Ok(false);
    }
    let inst = m.require(id)?;
    Ok(match inst.op() {
        IrOp::Select => true,
        IrOp::Param => !is_first_block(m, inst.parent())?,
        _ => false,
    })
}
fn is_constructor(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(match m.require(id)?.op() {
        IrOp::GetElement => is_resource_type(m, m.data_type(id)?)?,
        IrOp::SPIRVLoadDescriptorFromHeap
        | IrOp::MakeCombinedTextureSampler
        | IrOp::CombinedTextureSamplerGetTexture
        | IrOp::CombinedTextureSamplerGetSampler
        | IrOp::ImageSubscript
        | IrOp::ImageTexelPointer
        | IrOp::GetElementPtr
        | IrOp::FieldAddress
        | IrOp::RWStructuredBufferGetElementPtr
        | IrOp::GetEquivalentStructuredBuffer
        | IrOp::SizedBufferToUnsizedBuffer => true,
        _ => false,
    })
}
fn is_resource(op: IrOp, i: usize) -> bool {
    op != IrOp::SPIRVLoadDescriptorFromHeap && (op == IrOp::MakeCombinedTextureSampler || i == 0)
}
fn is_index(op: IrOp, i: usize) -> bool {
    i == 1 && matches!(op, IrOp::GetElement | IrOp::SPIRVLoadDescriptorFromHeap)
}
fn is_fixed(m: &IrModule, op: IrOp, i: usize, id: InstId) -> Result<bool, IrError> {
    Ok((op == IrOp::SPIRVLoadDescriptorFromHeap && i == 0)
        || m.match_through_attributed_type(Some(id), is_ir_type_op)?
            .is_some()
        || m.data_type(id)?.is_none())
}

fn enclosing(m: &IrModule, func: InstId, mut id: InstId) -> Result<Option<InstId>, IrError> {
    while let Some(parent) = m.require(id)?.parent() {
        let p = m.require(parent)?;
        if p.op() == IrOp::Block {
            return Ok((p.parent() == Some(func)).then_some(id));
        }
        id = parent;
    }
    Ok(None)
}

fn incoming_branches(m: &IrModule, block: InstId) -> Result<Vec<InstId>, IrError> {
    m.block_predecessors(block)?
        .map(|pred| {
            m.block_terminator(pred?.ok_or(IrError::InvalidControlFlow)?)?
                .ok_or(IrError::InvalidControlFlow)
        })
        .collect()
}

impl Graph {
    fn include_arguments(
        &mut self,
        m: &IrModule,
        func: InstId,
        consumer: InstId,
    ) -> Result<(), IrError> {
        let args = self.consumers.entry(consumer).or_default();
        let mut pending = vec![consumer];
        let mut i = 0;
        while i < pending.len() {
            let id = pending[i];
            i += 1;
            for operand in m.require(id)?.operands().flatten() {
                let ty = m.data_type(operand)?;
                if ty.is_some()
                    && enclosing(m, func, operand)? != Some(consumer)
                    && is_resource_type(m, ty)?
                {
                    self.values.entry(operand).or_default();
                    args.insert(operand);
                }
            }
            pending.extend(m.children(id)?);
        }
        Ok(())
    }

    fn include_index(
        &mut self,
        m: &IrModule,
        ty: InstId,
        pointer_size: u32,
    ) -> Result<(), IrError> {
        if let Some(old) = self.index_type {
            let a = m.int_type_info(old, pointer_size)?;
            let b = m.int_type_info(ty, pointer_size)?;
            if b.width < a.width || (a.width == b.width && b.is_signed) {
                return Ok(());
            }
        }
        self.index_type = Some(ty);
        Ok(())
    }

    fn discover(
        &mut self,
        m: &IrModule,
        func: InstId,
        candidate: InstId,
        pointer_size: u32,
    ) -> Result<bool, IrError> {
        self.values.entry(candidate).or_default();
        let mut i = 0;
        while i < self.values.len() {
            let id = *self.values.get_index(i).unwrap().0;
            i += 1;
            let inst = m.require(id)?;
            let op = inst.op();
            let mut deps = Vec::new();
            if op == IrOp::Select {
                deps.extend([inst.required_operand(1)?, inst.required_operand(2)?]);
            } else if op == IrOp::Param && !is_first_block(m, inst.parent())? {
                let block = inst.parent().ok_or(IrError::InvalidControlFlow)?;
                let branches = incoming_branches(m, block)?;
                if branches.is_empty() || !is_selection(m, id)? {
                    return Ok(false);
                }
                let index = get_param_index_in_block(m, id)? as usize;
                for branch in branches {
                    deps.push(
                        m.branch_arguments(branch)?
                            .nth(index)
                            .flatten()
                            .ok_or(IrError::InvalidOperand)?,
                    );
                }
                if !self.original_params.contains_key(&block) {
                    self.original_params
                        .insert(block, m.block_params(block)?.collect());
                }
            } else if matches!(op, IrOp::Param | IrOp::GlobalParam)
                || op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
            {
                if !is_resource_type(m, m.data_type(id)?)? {
                    return Ok(false);
                }
                self.values[&id].root = true;
                continue;
            } else if is_constructor(m, id)? {
                if op == IrOp::SPIRVLoadDescriptorFromHeap
                    && !matches!(
                        m.require(inst.required_operand(0)?)?.op(),
                        IrOp::SPIRVResourceHeap | IrOp::SPIRVSamplerHeap
                    )
                {
                    return Ok(false);
                }
                for (j, operand) in inst.operands().enumerate() {
                    let operand = operand.ok_or(IrError::InvalidOperand)?;
                    if is_resource(op, j) {
                        deps.push(operand);
                    } else if is_index(op, j) {
                        self.include_index(m, data(m, operand)?, pointer_size)?;
                    }
                }
            } else {
                return Ok(false);
            }
            for &dep in &deps {
                self.values.entry(dep).or_default();
            }
            self.values[&id].deps = deps;
            for edge in m.uses(id)? {
                let Some(user) = enclosing(m, func, edge.user)? else {
                    continue;
                };
                let u = m.require(user)?;
                if is_selection(m, user)? || is_constructor(m, user)? {
                    self.values.entry(user).or_default();
                } else if u.op().is_in(
                    IrOp::FirstUnconditionalBranch,
                    IrOp::LastUnconditionalBranch,
                ) {
                    let UseSlot::Operand(slot) = edge.slot else {
                        return Err(IrError::InvalidOperand);
                    };
                    let fixed = u.operand_count() as usize - m.branch_arguments(user)?.len();
                    let index = (slot as usize)
                        .checked_sub(fixed)
                        .ok_or(IrError::InvalidOperand)?;
                    let param = m
                        .block_params(u.required_operand(0)?)?
                        .nth(index)
                        .ok_or(IrError::InvalidOperand)?;
                    self.values.entry(param).or_default();
                } else {
                    if u.op() == IrOp::Return || is_resource_type(m, m.data_type(user)?)? {
                        return Ok(false);
                    }
                    if !self.consumers.contains_key(&user) {
                        self.include_arguments(m, func, user)?;
                    }
                    self.consumers[&user].insert(id);
                }
            }
        }
        Ok(true)
    }

    fn key(&self, index: usize) -> &Key {
        self.recipes.get_index(index).unwrap().0
    }
    fn recipe(&self, index: usize) -> &Recipe {
        self.recipes.get_index(index).unwrap().1
    }
    fn intern(&mut self, key: Key) -> usize {
        if let Some(index) = self.recipes.get_index_of(&key) {
            return index;
        }
        let mut types = Vec::new();
        for &operand in &key.operands {
            match operand {
                Operand::Resource(r) => types.extend_from_slice(&self.recipe(r).types),
                Operand::Payload(ty) => types.push(ty),
                Operand::Fixed(_) => (),
            }
        }
        let next = self.type_counts.entry(key.ty).or_default();
        let number = *next;
        *next += 1;
        self.recipes.insert_full(key, Recipe { types, number }).0
    }

    fn projection(&self, op: IrOp, children: &[usize]) -> Option<(usize, usize)> {
        if !matches!(
            op,
            IrOp::CombinedTextureSamplerGetTexture | IrOp::CombinedTextureSamplerGetSampler
        ) {
            return None;
        }
        let key = self.key(children[0]);
        if key.op != IrOp::MakeCombinedTextureSampler {
            return None;
        }
        let [Operand::Resource(texture), Operand::Resource(sampler)] = key.operands[..] else {
            unreachable!()
        };
        if op == IrOp::CombinedTextureSamplerGetTexture {
            Some((texture, 0))
        } else {
            Some((sampler, self.recipe(texture).types.len()))
        }
    }

    fn constructor(
        &mut self,
        m: &IrModule,
        id: InstId,
        children: &[usize],
    ) -> Result<usize, IrError> {
        let inst = m.require(id)?;
        let op = inst.op();
        if let Some((r, _)) = self.projection(op, children) {
            return Ok(r);
        }
        let mut operands = Vec::new();
        let mut child = children.iter();
        for (i, operand) in inst.operands().enumerate() {
            let value = operand.ok_or(IrError::InvalidOperand)?;
            operands.push(if is_resource(op, i) {
                Operand::Resource(*child.next().unwrap())
            } else if is_index(op, i) {
                Operand::Payload(self.index_type.unwrap())
            } else if is_fixed(m, op, i, value)? {
                Operand::Fixed(value)
            } else {
                Operand::Payload(data(m, value)?)
            });
        }
        Ok(self.intern(Key {
            op,
            ty: data(m, id)?,
            operands,
        }))
    }

    // Visit the Cartesian product of constructor operands in discovery order.
    fn combinations(
        &mut self,
        id: InstId,
        children: &mut Vec<usize>,
        f: &mut impl FnMut(&mut Self, &[usize]) -> Result<bool, IrError>,
    ) -> Result<bool, IrError> {
        let Some(&dep) = self.values[&id].deps.get(children.len()) else {
            return f(self, children);
        };
        let mut changed = false;
        for i in 0..self.values[&dep].recipes.len() {
            children.push(self.values[&dep].recipes[i]);
            changed |= self.combinations(id, children, f)?;
            children.pop();
        }
        Ok(changed)
    }

    fn discover_recipes(&mut self, m: &IrModule) -> Result<bool, IrError> {
        loop {
            let mut changed = false;
            for i in 0..self.values.len() {
                let (&id, v) = self.values.get_index(i).unwrap();
                if v.root {
                    let r = self.intern(Key {
                        op: IrOp::INVALID,
                        ty: data(m, id)?,
                        operands: vec![Operand::Fixed(id)],
                    });
                    changed |= self.values[&id].recipes.insert(r);
                } else if is_selection(m, id)? {
                    for dep in v.deps.clone() {
                        for j in 0..self.values[&dep].recipes.len() {
                            let r = self.values[&dep].recipes[j];
                            changed |= self.values[&id].recipes.insert(r);
                        }
                    }
                } else {
                    changed |= self.combinations(id, &mut Vec::new(), &mut |g, children| {
                        let r = g.constructor(m, id, children)?;
                        Ok(g.values[&id].recipes.insert(r))
                    })?;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(self.values.values().all(|v| !v.recipes.is_empty()))
    }
    fn can_materialize(&self, direct: bool) -> bool {
        let mut todo = Vec::new();
        for args in self.consumers.values() {
            for arg in args {
                todo.extend(self.values[arg].recipes.iter().copied());
            }
        }
        let mut visited = HashSet::new();
        while let Some(r) = todo.pop() {
            if !visited.insert(r) {
                continue;
            }
            let key = self.key(r);
            match key.op {
                IrOp::CombinedTextureSamplerGetSampler => return false,
                IrOp::MakeCombinedTextureSampler
                | IrOp::CombinedTextureSamplerGetTexture
                | IrOp::SPIRVLoadDescriptorFromHeap
                | IrOp::ImageTexelPointer
                    if !direct =>
                {
                    return false;
                }
                _ => (),
            }
            for &operand in &key.operands {
                if let Operand::Resource(child) = operand {
                    todo.push(child);
                }
            }
        }
        true
    }

    fn selector_type(&self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<InstId, IrError> {
        b.get_type(
            if self.type_counts[&ty] <= 2 {
                IrOp::BoolType
            } else {
                IrOp::UIntType
            },
            &[],
        )
    }
    fn constant(&self, b: &mut IrBuilder<'_>, index: usize) -> Result<InstId, IrError> {
        let ty = self.selector_type(b, self.key(index).ty)?;
        let n = self.recipe(index).number;
        if ty == b.get_type(IrOp::BoolType, &[])? {
            b.get_bool_value(n == 0)
        } else {
            b.get_int_value(ty, n as i64)
        }
    }
    fn payload(
        &self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        r: usize,
        i: usize,
    ) -> Result<InstId, IrError> {
        if let Some(payload) = self.values[&id].payloads.get(&r) {
            return Ok(payload[i]);
        }
        b.emit_default_construct(self.recipe(r).types[i], true)?
            .ok_or(IrError::InvalidPayload)
    }
}
fn literal(m: &IrModule, id: InstId) -> Result<Option<bool>, IrError> {
    let Some(value) = m.match_through_attributed_type(Some(id), |op| op == IrOp::BoolLit)? else {
        return Ok(None);
    };
    let InstPayload::Integer(bits) = value.payload() else {
        return Err(IrError::InvalidPayload);
    };
    Ok(Some(*bits != 0))
}
fn is_constant(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(Some(id), |op| {
        op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
    })?
    .is_some())
}
fn negate(b: &mut IrBuilder<'_>, cond: InstId) -> Result<InstId, IrError> {
    let inst = b.module().require(cond)?;
    if inst.op() == IrOp::Not {
        return inst.required_operand(0);
    }
    let boolean = b.get_type(IrOp::BoolType, &[])?;
    b.emit_not(boolean, cond)
}
fn select(
    b: &mut IrBuilder<'_>,
    cond: InstId,
    mut yes: InstId,
    mut no: InstId,
) -> Result<InstId, IrError> {
    let m = b.module();
    if let Some(value) = literal(m, cond)? {
        return Ok(if value { yes } else { no });
    }
    for (arm, index) in [(&mut yes, 1), (&mut no, 2)] {
        let inst = m.require(*arm)?;
        if inst.op() == IrOp::Select && inst.required_operand(0)? == cond {
            *arm = inst.required_operand(index)?;
        }
    }
    if yes == no {
        return Ok(yes);
    }
    if let Some(value) = literal(m, yes)?
        && literal(m, no)?.is_some()
    {
        return if value { Ok(cond) } else { negate(b, cond) };
    }
    b.emit_inst(
        IrOp::Select,
        m.data_type(yes)?,
        &[Some(cond), Some(yes), Some(no)],
    )
}
fn equals(b: &mut IrBuilder<'_>, selector: InstId, c: InstId) -> Result<InstId, IrError> {
    if is_constant(b.module(), selector)? {
        return b.get_bool_value(selector == c);
    }
    if b.module().data_type(selector)? == Some(b.get_type(IrOp::BoolType, &[])?) {
        return if literal(b.module(), c)?.unwrap() {
            Ok(selector)
        } else {
            negate(b, selector)
        };
    }
    let inst = b.module().require(selector)?;
    if inst.op() == IrOp::Select {
        let (cond, a, d) = (
            inst.required_operand(0)?,
            inst.required_operand(1)?,
            inst.required_operand(2)?,
        );
        let yes = equals(b, a, c)?;
        let no = equals(b, d, c)?;
        return select(b, cond, yes, no);
    }
    b.emit_eql(selector, c)
}

impl Graph {
    fn create_params(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        for i in 0..self.values.len() {
            let (&id, v) = self.values.get_index(i).unwrap();
            let inst = b.module().require(id)?;
            if v.root || inst.op() != IrOp::Param {
                continue;
            }
            let loc = inst.source_loc;
            let param = |b: &mut IrBuilder<'_>, ty| {
                let p = b.create_param(Some(ty))?;
                b.insert_with_undo(p, InsertLocation::Before(id))?;
                b.set_inst_source_loc(p, loc)?;
                Ok::<_, IrError>(p)
            };
            let selector = if v.recipes.len() == 1 {
                self.constant(b, v.recipes[0])?
            } else {
                let ty = self.selector_type(b, data(b.module(), id)?)?;
                param(b, ty)?
            };
            let mut payloads = HashMap::new();
            for &r in &v.recipes {
                let mut payload = Vec::new();
                for &ty in &self.recipes.get_index(r).unwrap().1.types {
                    let p = param(b, ty)?;
                    self.selected.insert(p);
                    payload.push(p);
                }
                payloads.insert(r, payload);
            }
            self.values[&id].selector = Some(selector);
            self.values[&id].payloads = payloads;
        }
        Ok(())
    }
    fn selector(&self, id: InstId) -> InstId {
        self.values[&id].selector.unwrap()
    }
    fn constructor_selector(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        children: &mut Vec<usize>,
    ) -> Result<InstId, IrError> {
        let Some(&dep) = self.values[&id].deps.get(children.len()) else {
            let r = self.constructor(b.module(), id, children)?;
            return self.constant(b, r);
        };
        let mut result = None;
        for i in 0..self.values[&dep].recipes.len() {
            let r = self.values[&dep].recipes[i];
            children.push(r);
            let alt = self.constructor_selector(b, id, children)?;
            children.pop();
            result = Some(if let Some(prev) = result {
                let c = self.constant(b, r)?;
                let test = equals(b, self.selector(dep), c)?;
                select(b, test, alt, prev)?
            } else {
                alt
            });
        }
        Ok(result.unwrap())
    }
    fn add_constructor_payload(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        children: &[usize],
    ) -> Result<(), IrError> {
        let r = self.constructor(b.module(), id, children)?;
        let mut payload = Vec::new();
        for (dep, child) in self.values[&id].deps.iter().zip(children) {
            payload.extend_from_slice(&self.values[dep].payloads[child]);
        }
        let inst = b.module().require(id)?;
        let op = inst.op();
        if let Some((_, offset)) = self.projection(op, children) {
            payload = payload[offset..offset + self.recipe(r).types.len()].to_vec();
        }
        for i in 0..inst.operand_count() as usize {
            if is_resource(op, i) {
                continue;
            }
            let operand = b.module().require(id)?.required_operand(i)?;
            if is_index(op, i) {
                payload.push(
                    b.emit_cast(self.index_type.unwrap(), operand, true)?
                        .ok_or(IrError::InvalidPayload)?,
                );
            } else if !is_fixed(b.module(), op, i, operand)? {
                payload.push(operand);
            }
        }
        assert_eq!(payload.len(), self.recipe(r).types.len());
        if self.values[&id].payloads.contains_key(&r) {
            assert!(matches!(
                op,
                IrOp::CombinedTextureSamplerGetTexture | IrOp::CombinedTextureSamplerGetSampler
            ));
            let c = self.constant(b, children[0])?;
            let test = equals(b, self.selector(self.values[&id].deps[0]), c)?;
            let existing = self.values[&id].payloads.get_mut(&r).unwrap();
            for (slot, x) in existing.iter_mut().zip(payload) {
                *slot = select(b, test, x, *slot)?;
                self.selected.insert(*slot);
            }
        } else {
            self.values[&id].payloads.insert(r, payload);
        }
        Ok(())
    }
    fn emit_value(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let v = &self.values[&id];
        if v.root {
            let r = v.recipes[0];
            let selector = self.constant(b, r)?;
            self.values[&id].selector = Some(selector);
            self.values[&id].payloads.insert(r, Vec::new());
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(id));
        let inst = b.module().require(id)?;
        if inst.op() == IrOp::Select {
            let (a, d) = (v.deps[0], v.deps[1]);
            let cond = inst.required_operand(0)?;
            let selector = select(b, cond, self.selector(a), self.selector(d))?;
            let recipes = v.recipes.clone();
            self.values[&id].selector = Some(selector);
            for r in recipes {
                let mut payload = Vec::new();
                for i in 0..self.recipe(r).types.len() {
                    let x = self.payload(b, a, r, i)?;
                    let y = self.payload(b, d, r, i)?;
                    let value = select(b, cond, x, y)?;
                    if value != x && value != y {
                        self.selected.insert(value);
                    }
                    payload.push(value);
                }
                self.values[&id].payloads.insert(r, payload);
            }
        } else {
            let selector = self.constructor_selector(b, id, &mut Vec::new())?;
            self.values[&id].selector = Some(selector);
            self.combinations(id, &mut Vec::new(), &mut |g, children| {
                g.add_constructor_payload(b, id, children)?;
                Ok(false)
            })?;
        }
        Ok(())
    }
    fn emit_values(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        let mut remaining = self
            .values
            .values()
            .filter(|v| v.selector.is_none())
            .count();
        while remaining > 0 {
            let before = remaining;
            for i in 0..self.values.len() {
                let (&id, v) = self.values.get_index(i).unwrap();
                if v.selector.is_some() || v.deps.iter().any(|d| self.values[d].selector.is_none())
                {
                    continue;
                }
                b.with_fresh_context(|b| self.emit_value(b, id))?;
                remaining -= 1;
            }
            if remaining == before {
                return Err(IrError::CyclicDependency);
            }
        }
        Ok(())
    }
    fn transfer_names(&self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        for (&id, v) in &self.values {
            if v.root {
                continue;
            }
            let m = b.module();
            let Some(hint) = m.find_decoration(id, IrOp::NameHintDecoration)? else {
                continue;
            };
            let mut dest = self.selector(id);
            if v.recipes.len() == 1
                && let Some(&payload) = v.payloads[&v.recipes[0]].first()
            {
                dest = payload;
            }
            if !is_constant(m, dest)?
                && m.find_decoration(dest, IrOp::NameHintDecoration)?.is_none()
            {
                b.insert_with_undo(hint, InsertLocation::AtStart(dest))?;
            }
        }
        Ok(())
    }
    fn rewrite_branches(&self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        for (&block, params) in &self.original_params {
            for branch in incoming_branches(b.module(), block)? {
                b.set_insert_location(InsertLocation::Before(branch));
                let inst = b.module().require(branch)?;
                let (op, ty, loc) = (inst.op(), inst.full_type(), inst.source_loc);
                let args = b.module().branch_arguments(branch)?.collect::<Vec<_>>();
                let mut operands = inst
                    .operands()
                    .take(inst.operand_count() as usize - args.len())
                    .collect::<Vec<_>>();
                for (i, p) in params.iter().enumerate() {
                    let arg = *args.get(i).ok_or(IrError::InvalidOperand)?;
                    let Some(dest) = self.values.get(p) else {
                        operands.push(arg);
                        continue;
                    };
                    let incoming = arg.ok_or(IrError::InvalidOperand)?;
                    if dest.recipes.len() > 1 {
                        operands.push(Some(self.selector(incoming)));
                    }
                    for &r in &dest.recipes {
                        for j in 0..self.recipe(r).types.len() {
                            operands.push(Some(self.payload(b, incoming, r, j)?));
                        }
                    }
                }
                let new = b.emit_inst(op, ty, &operands)?;
                b.set_inst_source_loc(new, loc)?;
                b.transfer_decorations(branch, new)?;
                b.retire_siblings(&[branch])?;
            }
        }
        Ok(())
    }

    fn materialize(
        &self,
        b: &mut IrBuilder<'_>,
        r: usize,
        payload: &mut std::slice::Iter<'_, InstId>,
    ) -> Result<InstId, IrError> {
        let key = self.key(r);
        if key.op == IrOp::INVALID {
            let Operand::Fixed(value) = key.operands[0] else {
                unreachable!()
            };
            return Ok(value);
        }
        let mut args = Vec::new();
        for &operand in &key.operands {
            args.push(Some(match operand {
                Operand::Resource(child) => self.materialize(b, child, payload)?,
                Operand::Payload(_) => *payload.next().unwrap(),
                Operand::Fixed(id) => id,
            }));
        }
        if key.op == IrOp::GetElement && self.selected.contains(&args[1].unwrap()) {
            args[1] = Some(b.emit_non_uniform_resource_index_inst(args[1].unwrap())?);
        }
        b.emit_inst(key.op, Some(key.ty), &args)
    }

    fn find_constant(&self, b: &mut IrBuilder<'_>, v: &Value, c: InstId) -> Result<usize, IrError> {
        for &r in &v.recipes {
            if self.constant(b, r)? == c {
                return Ok(r);
            }
        }
        unreachable!("selector must name an analyzed alternative")
    }

    fn alternatives(
        &self,
        b: &mut IrBuilder<'_>,
        v: &Value,
    ) -> Result<(Vec<usize>, Option<InstId>), IrError> {
        let selector = v.selector.unwrap();
        let inst = b.module().require(selector)?;
        if inst.op() == IrOp::Select {
            let (cond, a, d) = (
                inst.required_operand(0)?,
                inst.required_operand(1)?,
                inst.required_operand(2)?,
            );
            if is_constant(b.module(), a)? && is_constant(b.module(), d)? {
                return Ok((
                    vec![self.find_constant(b, v, a)?, self.find_constant(b, v, d)?],
                    Some(cond),
                ));
            }
        }
        let condition = if v.recipes.len() == 2 {
            let c = self.constant(b, v.recipes[0])?;
            Some(equals(b, selector, c)?)
        } else {
            None
        };
        Ok((v.recipes.iter().copied().collect(), condition))
    }

    // Each arm binds one argument in a child environment. Only ordinary
    // results are returned through the merge block.
    fn emit_consumer(
        &self,
        b: &mut IrBuilder<'_>,
        op: InstId,
        args: &[InstId],
        env: &mut IrCloneEnv<'_>,
    ) -> Result<Option<InstId>, IrError> {
        let Some((&id, rest)) = args.split_first() else {
            return clone_inst(env, b, op);
        };
        let v = &self.values[&id];
        if v.recipes.len() == 1 {
            let r = v.recipes[0];
            let resource = self.materialize(b, r, &mut v.payloads[&r].iter())?;
            env.set_replacement(id, Some(resource));
            return self.emit_consumer(b, op, rest, env);
        }
        let (alternatives, test) = self.alternatives(b, v)?;
        let after = b.create_block()?;
        let mut arms = Vec::new();
        let mut anchor = b.insertion_block()?.ok_or(IrError::InvalidControlFlow)?;
        for _ in &alternatives {
            let arm = b.create_block()?;
            b.insert_with_undo(arm, InsertLocation::After(anchor))?;
            arms.push(arm);
            anchor = arm;
        }
        b.insert_with_undo(after, InsertLocation::After(anchor))?;
        if let Some(cond) = test {
            b.emit_if_else(cond, arms[0], arms[1], after)?;
        } else {
            let mut cases = Vec::new();
            for (&r, &arm) in alternatives.iter().zip(&arms).take(arms.len() - 1) {
                cases.extend([Some(self.constant(b, r)?), Some(arm)]);
            }
            b.emit_switch(v.selector.unwrap(), after, *arms.last().unwrap(), &cases)?;
        }
        let ty = b.module().data_type(op)?;
        let result = if let Some(t) = ty {
            b.module().require(t)?.op() != IrOp::VoidType
        } else {
            false
        };
        for (r, arm) in alternatives.into_iter().zip(arms) {
            b.set_insert_location(InsertLocation::AtEnd(arm));
            let resource = self.materialize(b, r, &mut v.payloads[&r].iter())?;
            let mut child = IrCloneEnv::default();
            child.parent = Some(env);
            child.set_replacement(id, Some(resource));
            let value = self.emit_consumer(b, op, rest, &mut child)?;
            if result {
                b.emit_branch(after, &[value])?;
            } else {
                b.emit_branch(after, &[])?;
            }
        }
        b.set_insert_location(InsertLocation::AtEnd(after));
        if result {
            Ok(Some(b.emit_param(ty)?))
        } else {
            Ok(None)
        }
    }

    fn replace_result(
        &mut self,
        b: &mut IrBuilder<'_>,
        old: InstId,
        new: InstId,
    ) -> Result<(), IrError> {
        assert_eq!(b.module().data_type(old)?, b.module().data_type(new)?);
        b.replace_uses(old, new)?;
        for v in self.values.values_mut() {
            if v.selector == Some(old) {
                v.selector = Some(new);
            }
            for p in v.payloads.values_mut().flatten() {
                if *p == old {
                    *p = new;
                }
            }
        }
        if self.selected.remove(&old) {
            self.selected.insert(new);
        }
        Ok(())
    }

    fn rewrite_consumer(
        &mut self,
        b: &mut IrBuilder<'_>,
        func: InstId,
        op: InstId,
        caps: &CapabilitySet,
        sink: &mut DiagnosticSink,
    ) -> Result<(), IrDiagnosticError> {
        let args = self.consumers[&op].iter().copied().collect::<Vec<_>>();
        let dispatch = args.iter().any(|id| self.values[id].recipes.len() > 1);
        let mut continuation = None;
        if dispatch {
            diagnose_resource_selection_dispatch(b.module(), caps, sink, op)?;
            let block = b
                .module()
                .require(op)?
                .parent()
                .ok_or(IrError::InvalidControlFlow)?;
            let tail = b.create_block()?;
            b.insert_with_undo(tail, InsertLocation::AtEnd(func))?;
            continuation = Some(tail);
            move_tail(b, Some(op), tail)?;
            b.set_insert_location(InsertLocation::AtEnd(block));
        } else {
            b.set_insert_location(InsertLocation::Before(op));
        }
        if let Some(new) = self.emit_consumer(b, op, &args, &mut IrCloneEnv::default())? {
            self.replace_result(b, op, new)?;
        }
        if let Some(tail) = continuation {
            let merge = b.insertion_block()?.ok_or(IrError::InvalidControlFlow)?;
            let next = b.module().require(op)?.next();
            move_tail(b, next, merge)?;
            b.retire_siblings(&[tail])?;
        } else {
            b.retire_siblings(&[op])?;
        }
        Ok(())
    }

    fn rewrite(
        &mut self,
        b: &mut IrBuilder<'_>,
        func: InstId,
        caps: &CapabilitySet,
        sink: &mut DiagnosticSink,
    ) -> Result<(), IrDiagnosticError> {
        self.create_params(b)?;
        self.emit_values(b)?;
        self.transfer_names(b)?;
        self.rewrite_branches(b)?;
        for i in 0..self.consumers.len() {
            let op = *self.consumers.get_index(i).unwrap().0;
            b.with_fresh_context(|b| self.rewrite_consumer(b, func, op, caps, sink))?;
        }
        let dead = self
            .values
            .iter()
            .filter_map(|(&id, v)| (!v.root).then_some(id))
            .collect::<Vec<_>>();
        b.retire_siblings(&dead)?;
        Ok(())
    }
}

fn move_tail(
    b: &mut IrBuilder<'_>,
    mut current: Option<InstId>,
    dest: InstId,
) -> Result<(), IrError> {
    while let Some(id) = current {
        current = b.module().require(id)?.next();
        b.insert_with_undo(id, InsertLocation::AtEnd(dest))?;
    }
    Ok(())
}
fn merge_undefined(b: &mut IrBuilder<'_>, func: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let mut loads = Vec::new();
    for block in m.children(func)? {
        for id in m.children(block)? {
            if m.require(id)?.op() == IrOp::LoadFromUninitializedMemory
                && is_resource_type(m, m.data_type(id)?)?
            {
                loads.push(id);
            }
        }
    }
    let Some(entry) = m.children(func)?.next() else {
        return Ok(false);
    };
    let mut reps = HashMap::new();
    let mut changed = false;
    for id in loads {
        let ty = data(b.module(), id)?;
        let rep = *reps.entry(ty).or_insert(id);
        if rep != id {
            b.replace_uses(id, rep)?;
            b.retire_siblings(&[id])?;
            changed = true;
        } else if b.module().require(id)?.parent() != Some(entry) {
            let first = b
                .module()
                .first_ordinary_inst(entry)?
                .ok_or(IrError::InvalidControlFlow)?;
            b.insert_with_undo(id, InsertLocation::Before(first))?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Specialize resource selections for Khronos targets by selecting indices
/// and dispatching consumers whose resources have distinct constructions.
pub fn specialize_resource_selections(
    module: &mut IrModule,
    target: SpecializationTarget<'_>,
    sink: &mut DiagnosticSink,
) -> Result<bool, IrDiagnosticError> {
    if !is_khronos_target(target.program.layout.target) {
        return Ok(false);
    }
    IrBuilder::new(module).transact_result(|b| {
        let mut changed = false;
        let m = b.module();
        let globals = m.children(m.root())?.collect::<Vec<_>>();
        for func in globals {
            let m = b.module();
            if m.require(func)?.op() != IrOp::Func || has_generic_assembly_implementation(m, func)?
            {
                continue;
            }
            changed |= merge_undefined(b, func)?;
            let mut candidates = IndexSet::new();
            for block in b.module().children(func)? {
                for id in b.module().children(block)? {
                    if is_selection(b.module(), id)? {
                        candidates.insert(id);
                    }
                }
            }
            while let Some(id) = candidates.shift_remove_index(0) {
                let mut graph = Graph::default();
                if !graph.discover(
                    b.module(),
                    func,
                    id,
                    target.program.layout.pointer_size as u32,
                )? || !graph.discover_recipes(b.module())?
                    || !graph.can_materialize(target.program.emit_spirv_directly)
                {
                    continue;
                }
                b.with_fresh_context(|b| graph.rewrite(b, func, target.capabilities, sink))?;
                candidates.retain(|c| !graph.values.contains_key(c));
                changed = true;
            }
        }
        Ok(changed)
    })
}
