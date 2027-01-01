// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-function-call.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    capability::CapabilitySet,
    compiler_options::CompilerOptionSet,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot},
    ir_clone::{
        IrCloneEnv, IrSimpleSpecializationKey, clone_inst_and_operands,
        clone_inst_decorations_and_children_from,
    },
    ir_dce::should_inst_be_live_if_parent_is_live,
    ir_insts_info::IrOp,
    ir_peephole::PeepholeTarget,
    ir_ssa_simplification::{IrSimplificationOptions, simplify_func},
    ir_util::{is_non_uniform_index_arithmetic_op, is_user_pointer_type},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub struct SpecializationTarget<'a> {
    pub program: PeepholeTarget,
    pub capabilities: &'a CapabilitySet,
    pub options: &'a CompilerOptionSet,
}

fn arg(m: &IrModule, id: InstId, i: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(i)
}
fn full(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.require(id)?.full_type().ok_or(IrError::InvalidOperand)
}
fn data(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.data_type(id)?.ok_or(IrError::InvalidOperand)
}
fn matched(m: &IrModule, id: InstId, op: IrOp) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(Some(id), |code| code.main_op() == op)
}
fn code(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(Some(id), |op| {
        op.is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        )
    })
}
fn indexed(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::GetElementPtr
            | IrOp::GetElement
            | IrOp::RWStructuredBufferGetElementPtr
            | IrOp::StructuredBufferLoad
            | IrOp::SPIRVLoadDescriptorFromHeap
    )
}
fn field(op: IrOp) -> bool {
    matches!(op, IrOp::FieldAddress | IrOp::FieldExtract)
}
fn resource_cast(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::CastDynamicResource | IrOp::SizedBufferToUnsizedBuffer
    )
}

pub trait FunctionCallSpecializeCondition {
    fn does_param_want_specialization(
        &mut self,
        m: &mut IrModule,
        param: InstId,
        value: Option<InstId>,
        call: InstId,
    ) -> Result<bool, IrError>;

    fn does_param_type_want_specialization(
        &mut self,
        _m: &mut IrModule,
        _param: InstId,
        _value: Option<InstId>,
    ) -> Result<bool, IrError> {
        Ok(false)
    }

    fn is_param_suitable_for_specialization(
        &mut self,
        m: &mut IrModule,
        _param: InstId,
        value: InstId,
    ) -> Result<bool, IrError> {
        is_argument_suitable_for_specialization(m, value)
    }
}

pub fn is_argument_suitable_for_specialization(
    m: &IrModule,
    mut value: InstId,
) -> Result<bool, IrError> {
    loop {
        if matched(m, value, IrOp::GlobalParam)?.is_some()
            || code(m, value)?.is_some()
            || is_user_pointer_type(m, m.data_type(value)?)?
            || matched(m, value, IrOp::CastDescriptorHandleToResource)?.is_some()
            || matched(m, value, IrOp::SPIRVResourceHeap)?.is_some()
        {
            return Ok(true);
        }
        if let Some(load) = matched(m, value, IrOp::SPIRVLoadDescriptorFromHeap)? {
            value = arg(m, load, 0)?;
            continue;
        }
        let op = m.require(value)?.op();
        if !(indexed(op) || field(op) || resource_cast(op) || op == IrOp::Load) {
            return Ok(false);
        }
        value = arg(m, value, 0)?;
    }
}

fn find_nonuniform(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    let mut seen = HashSet::new();
    let mut pending = vec![id];
    while let Some(cur) = pending.pop() {
        if !seen.insert(cur) {
            continue;
        }
        let node = m.require(cur)?;
        if node.op() == IrOp::NonUniformResourceIndex {
            return Ok(Some(cur));
        }
        if node.op() == IrOp::IntCast {
            pending.extend(node.checked_operand(0)?);
        } else if is_non_uniform_index_arithmetic_op(node.op()) {
            pending.extend(node.operands().flatten());
        }
    }
    Ok(None)
}

struct CallInfo {
    key: IrSimpleSpecializationKey,
    args: Vec<Option<InstId>>,
}

impl CallInfo {
    fn add(&mut self, id: InstId) {
        self.key.values.push(Some(id));
    }
    fn dynamic(&mut self, m: &IrModule, value: InstId) -> Result<(), IrError> {
        self.add(full(m, value)?);
        self.args.push(Some(value));
        Ok(())
    }

    fn gather(&mut self, b: &mut IrBuilder<'_>, value: InstId) -> Result<(), IrError> {
        let m = b.module();
        let op = m.require(value)?.op();
        if let Some(global) = matched(m, value, IrOp::GlobalParam)?.or(code(m, value)?) {
            self.add(global);
        } else if matched(m, value, IrOp::SPIRVResourceHeap)?.is_some() {
            self.add(value);
        } else if is_user_pointer_type(m, m.data_type(value)?)? {
            self.dynamic(m, value)?;
        } else if indexed(op) {
            let base = arg(m, value, 0)?;
            let index = arg(m, value, 1)?;
            self.gather(b, base)?;
            let ty = data(b.module(), index)?;
            let mut attrs = Vec::new();
            if find_nonuniform(b.module(), index)?.is_some() {
                attrs.push(b.get_attr(IrOp::NonUniformAttr, &[])?);
            }
            self.add(b.get_attributed_type(ty, &attrs)?);
            self.args.push(Some(index));
        } else if field(op) {
            let key = m.require(value)?.checked_operand(1)?;
            let base = arg(m, value, 0)?;
            self.gather(b, base)?;
            self.key.values.push(key);
        } else if op == IrOp::Load || resource_cast(op) {
            let base = arg(m, value, 0)?;
            self.gather(b, base)?;
        } else if let Some(combined) = matched(m, value, IrOp::MakeCombinedTextureSampler)? {
            self.add(full(m, combined)?);
            let texture = arg(m, combined, 0)?;
            let sampler = arg(m, combined, 1)?;
            self.gather(b, texture)?;
            self.gather(b, sampler)?;
        } else if let Some(cast) = matched(m, value, IrOp::CastDescriptorHandleToResource)? {
            self.dynamic(m, arg(m, cast, 0)?)?;
        } else if let Some(undef) = m.match_id_through_attributed_type(Some(value), |op| {
            op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
        })? {
            self.add(full(m, undef)?);
        } else {
            return Err(IrError::InvalidOperand);
        }
        Ok(())
    }
}

fn entry(m: &IrModule, func: InstId) -> Result<InstId, IrError> {
    m.children(func)?.next().ok_or(IrError::InvalidControlFlow)
}

fn pointer(m: &IrModule, ty: InstId) -> Result<InstId, IrError> {
    m.match_id_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    .ok_or(IrError::InvalidOperand)
}

fn directed_type(b: &mut IrBuilder<'_>, param: InstId, value: InstId) -> Result<InstId, IrError> {
    let m = b.module();
    let original = data(m, param)?;
    let mut result = data(m, value)?;
    let op = m.require(original)?.op();
    if matches!(
        op,
        IrOp::BorrowInOutParamType
            | IrOp::OutParamType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
    ) {
        let element = arg(m, pointer(m, result)?, 0)?;
        let (access, space, layout) = m.pointer_type_qualifiers(original)?;
        result = b.get_pointer_type_raw(op, element, access, space, layout)?;
    }
    if let Some(rate) = b.module().rate(original)? {
        result = b.with_insert_location(InsertLocation::After(result), |b| {
            b.get_rate_qualified_type(rate, result)
        })?;
    }
    Ok(result)
}

struct FunctionInfo {
    params: Vec<InstId>,
    body: InstId,
}

impl FunctionInfo {
    fn parameter(&mut self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<InstId, IrError> {
        let param = b.create_param(Some(ty))?;
        self.params.push(param);
        Ok(param)
    }

    fn value(&mut self, b: &mut IrBuilder<'_>, old: InstId) -> Result<InstId, IrError> {
        let m = b.module();
        if let Some(global) = matched(m, old, IrOp::GlobalParam)? {
            return Ok(global);
        }
        if is_user_pointer_type(m, m.data_type(old)?)? {
            let ty = full(m, old)?;
            return self.parameter(b, ty);
        }
        if let Some(global) = code(m, old)? {
            return Ok(global);
        }
        if matched(m, old, IrOp::SPIRVResourceHeap)?.is_some() {
            return Ok(old);
        }
        let op = m.require(old)?.op();
        let ty = full(m, old)?;
        let (op, operands) = if indexed(op) || field(op) {
            let base = arg(m, old, 0)?;
            let second = m.require(old)?.checked_operand(1)?;
            let base = self.value(b, base)?;
            let index = if indexed(op) {
                let ty = full(b.module(), second.ok_or(IrError::InvalidOperand)?)?;
                Some(self.parameter(b, ty)?)
            } else {
                second
            };
            (op, vec![Some(base), index])
        } else if let Some(load) = matched(m, old, IrOp::Load)? {
            let base = arg(m, load, 0)?;
            let ty = full(m, load)?;
            let ptr = self.value(b, base)?;
            b.set_insert_location(InsertLocation::AtEnd(self.body));
            return b.emit_load_as(Some(ty), ptr);
        } else if resource_cast(op) {
            let base = arg(m, old, 0)?;
            (op, vec![Some(self.value(b, base)?)])
        } else if let Some(pair) = matched(m, old, IrOp::MakeCombinedTextureSampler)? {
            let texture = arg(m, pair, 0)?;
            let sampler = arg(m, pair, 1)?;
            (
                IrOp::MakeCombinedTextureSampler,
                vec![Some(self.value(b, texture)?), Some(self.value(b, sampler)?)],
            )
        } else if let Some(cast) = matched(m, old, IrOp::CastDescriptorHandleToResource)? {
            let handle = full(m, arg(m, cast, 0)?)?;
            (
                IrOp::CastDescriptorHandleToResource,
                vec![Some(self.parameter(b, handle)?)],
            )
        } else if let Some(undef) = m.match_id_through_attributed_type(Some(old), |op| {
            op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
        })? {
            let ty = full(m, undef)?;
            b.set_insert_location(InsertLocation::AtEnd(self.body));
            return b.emit_load_from_uninitialized_memory(ty);
        } else {
            return Err(IrError::InvalidOperand);
        };
        b.set_insert_location(InsertLocation::AtEnd(self.body));
        b.emit_inst(op, Some(ty), &operands)
    }

    fn generate(
        &self,
        b: &mut IrBuilder<'_>,
        old: InstId,
        env: &mut IrCloneEnv<'_>,
        call: &CallInfo,
    ) -> Result<InstId, IrError> {
        let types = self
            .params
            .iter()
            .map(|&p| full(b.module(), p))
            .collect::<Result<Vec<_>, _>>()?;
        let result = b.module().function_result_type(old)?;
        let signature = b.get_func_type(result, &types, None)?;
        let func = b.create_func()?;
        b.insert_with_undo(self.body, InsertLocation::AtStart(func))?;
        b.set_full_type(func, signature)?;
        clone_inst_decorations_and_children_from(None, env, b, old, func)?;
        let decorations = b.module().decorations(func)?.collect::<Vec<_>>();
        for dec in decorations {
            if b.module()
                .match_through_attributed_type(Some(dec), |op| {
                    op.is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
                        || matches!(
                            op.main_op(),
                            IrOp::ReadNoneDecoration | IrOp::NoSideEffectDecoration
                        )
                })?
                .is_some()
            {
                b.retire_siblings(&[dec])?;
            }
        }
        let first = entry(b.module(), func)?;
        let anchor = b
            .module()
            .first_ordinary_inst(first)?
            .ok_or(IrError::InvalidControlFlow)?;
        let body = b.module().children(self.body)?.collect::<Vec<_>>();
        for &id in self.params.iter().chain(&body) {
            b.insert_with_undo(id, InsertLocation::Before(anchor))?;
        }
        b.retire_siblings(&[self.body])?;

        if self.params.len() != call.args.len() {
            return Err(IrError::InvalidOperand);
        }
        for (&param, &value) in self.params.iter().zip(&call.args) {
            if let Some(value) = value
                && let Some(nonuniform) = find_nonuniform(b.module(), value)?
            {
                let first_inst = b
                    .module()
                    .first_ordinary_inst(first)?
                    .ok_or(IrError::InvalidControlFlow)?;
                b.set_insert_location(InsertLocation::Before(first_inst));
                let cloned = clone_inst_and_operands(&IrCloneEnv::default(), b, nonuniform)?;
                b.insert_with_undo(cloned, InsertLocation::Before(first_inst))?;
                b.replace_uses(param, cloned)?;
                b.set_use_exact(
                    UseId {
                        user: cloned,
                        slot: UseSlot::Operand(0),
                    },
                    Some(param),
                )?;
                b.set_full_type(cloned, full(b.module(), param)?)?;
            }
        }
        Ok(func)
    }

    fn fix_loads(&self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        for &param in &self.params {
            let uses = b.module().uses(param)?.collect::<Vec<_>>();
            for edge in uses {
                let m = b.module();
                if let Some(load) = matched(m, edge.user, IrOp::Load)? {
                    let ty = m
                        .require(pointer(m, data(m, param)?)?)?
                        .checked_operand(0)?;
                    b.set_use_exact(
                        UseId {
                            user: load,
                            slot: UseSlot::FullType,
                        },
                        ty,
                    )?;
                }
            }
        }
        Ok(())
    }
}

struct Site {
    func: InstId,
    call: InstId,
    params: Vec<(InstId, Option<InstId>)>,
}

impl Site {
    fn eligible(
        m: &mut IrModule,
        call: InstId,
        caps: &CapabilitySet,
        condition: &mut dyn FunctionCallSpecializeCondition,
    ) -> Result<Option<Self>, IrError> {
        let Some(func) = m
            .match_id_through_attributed_type(m.require(call)?.checked_operand(0)?, |op| {
                op.main_op() == IrOp::Func
            })?
        else {
            return Ok(None);
        };
        if !m.is_definition(func)? || m.find_target_intrinsic_definition(func, caps)?.is_some() {
            return Ok(None);
        }
        let mut any = false;
        let params = m
            .block_params(entry(m, func)?)?
            .enumerate()
            .map(|(i, p)| Ok((p, m.require(call)?.checked_operand(i + 1)?)))
            .collect::<Result<Vec<_>, IrError>>()?;
        for &(param, value) in &params {
            let specialize = condition.does_param_want_specialization(m, param, value, call)?;
            let by_type = condition.does_param_type_want_specialization(m, param, value)?;
            any |= specialize || by_type;
            if specialize
                && !condition.is_param_suitable_for_specialization(
                    m,
                    param,
                    value.ok_or(IrError::InvalidOperand)?,
                )?
            {
                return Ok(None);
            }
        }
        Ok(any.then_some(Self { func, call, params }))
    }

    fn gather(
        &self,
        m: &mut IrModule,
        condition: &mut dyn FunctionCallSpecializeCondition,
    ) -> Result<CallInfo, IrError> {
        let mut info = CallInfo {
            key: IrSimpleSpecializationKey::default(),
            args: Vec::new(),
        };
        info.add(self.func);
        for &(param, value) in &self.params {
            if condition.does_param_want_specialization(m, param, value, self.call)? {
                info.add(param);
                IrBuilder::new(m)
                    .transact(|b| info.gather(b, value.ok_or(IrError::InvalidOperand)?))?;
            } else {
                info.args.push(value);
                if condition.does_param_type_want_specialization(m, param, value)? {
                    info.add(data(m, value.ok_or(IrError::InvalidOperand)?)?);
                }
            }
        }
        Ok(info)
    }

    fn generate(
        &self,
        m: &mut IrModule,
        condition: &mut dyn FunctionCallSpecializeCondition,
        call: &CallInfo,
    ) -> Result<(InstId, FunctionInfo), IrError> {
        // Only a cache miss needs a new body or any new parameters.
        let mut plan = Vec::new();
        for &(param, value) in &self.params {
            let specialize =
                condition.does_param_want_specialization(m, param, value, self.call)?;
            let by_type =
                !specialize && condition.does_param_type_want_specialization(m, param, value)?;
            plan.push((param, value, specialize, by_type));
        }
        IrBuilder::new(m).transact(|b| {
            let mut info = FunctionInfo {
                body: b.create_block()?,
                params: Vec::new(),
            };
            let mut env = IrCloneEnv::default();
            for (param, value, specialize, by_type) in plan {
                let replacement = if specialize {
                    info.value(b, value.ok_or(IrError::InvalidOperand)?)?
                } else {
                    let ty = if by_type {
                        directed_type(b, param, value.ok_or(IrError::InvalidOperand)?)?
                    } else {
                        full(b.module(), param)?
                    };
                    info.parameter(b, ty)?
                };
                env.set_replacement(param, Some(replacement));
            }
            let new = b.with_fresh_context(|b| info.generate(b, self.func, &mut env, call))?;
            Ok((new, info))
        })
    }

    fn rewrite(
        &self,
        m: &mut IrModule,
        new: InstId,
        args: &[Option<InstId>],
    ) -> Result<(), IrError> {
        IrBuilder::new(m).transact(|b| {
            b.set_insert_location(InsertLocation::Before(self.call));
            let ty = b.module().require(self.call)?.full_type();
            let replacement = b.emit_call(ty, new, args)?;
            b.replace_uses(self.call, replacement)?;
            b.retire_siblings(&[self.call])
        })?;
        if m.require(self.func)?.first_use().is_none()
            && !should_inst_be_live_if_parent_is_live(m, self.func, &mut Default::default())?
        {
            m.strip_instruction_forest(&[self.func])?;
        }
        Ok(())
    }
}

fn enqueue(m: &IrModule, root: InstId, work: &mut Vec<InstId>) -> Result<(), IrError> {
    m.visit_children_preorder(root, |id| {
        if let Some(call) = matched(m, id, IrOp::Call)? {
            work.push(call);
        }
        Ok(())
    })
}

pub fn specialize_function_calls(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
    condition: &mut dyn FunctionCallSpecializeCondition,
) -> Result<bool, IrDiagnosticError> {
    let mut work = Vec::new();
    enqueue(m, m.root(), &mut work)?;
    let mut cache = HashMap::new();
    let mut changed = false;
    while let Some(call) = work.pop() {
        // Earlier rewrites can discard the enclosing function, and the
        // simplifier can erase calls in a freshly generated function.
        if m.inst(call).is_none() {
            continue;
        }
        let Some(site) = Site::eligible(m, call, target.capabilities, condition)? else {
            continue;
        };
        let info = site.gather(m, condition)?;
        let new = if let Some(&func) = cache.get(&info.key) {
            func
        } else {
            let (func, generated) = site.generate(m, condition, &info)?;
            enqueue(m, func, &mut work)?;
            IrBuilder::new(m).transact(|b| generated.fix_loads(b))?;
            simplify_func(
                m,
                Some(target.program),
                func,
                IrSimplificationOptions::fast(Some(target.options)),
                None,
            )?;
            cache.insert(info.key, func);
            func
        };
        site.rewrite(m, new, &info.args)?;
        changed = true;
    }
    Ok(changed)
}
