// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-global-values.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, InstPayload, IrBuilder, IrError, IrModule, is_ir_type_op},
    ir_clone::{IrCloneEnv, clone_inst, clone_inst_and_operands},
    ir_insts_info::{IrOp, get_ir_op_info},
    ir_util::{get_root_addr, is_debug_info_inst, struct_field_types, struct_fields},
    type_text_util::compile_target,
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

pub trait GlobalInliningTarget {
    fn is_legal_global_inst_for_target(&self, m: &IrModule, id: InstId) -> Result<bool, IrError>;
    fn is_inlinable_global_inst_for_target(
        &self,
        m: &IrModule,
        id: InstId,
    ) -> Result<bool, IrError>;
    fn should_be_inlined_for_target(&self, m: &IrModule, user: InstId) -> Result<bool, IrError>;
    fn get_outside_asm(&self, m: &IrModule, before: InstId) -> Result<InstId, IrError>;
}

pub struct GlobalInstInliningContextGeneric<T> {
    pub target: T,
    pub wrap_references: bool,
    pub should_inline: HashMap<InstId, bool>,
}

fn executable(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let mut parent = m.require(id)?.parent();
    while let Some(p) = parent {
        if m.match_through_attributed_type(Some(p), |op| {
            matches!(op.main_op(), IrOp::Func | IrOp::GlobalVar)
        })?
        .is_some()
        {
            return Ok(true);
        }
        parent = m.require(p)?.parent();
    }
    Ok(false)
}

impl<T: GlobalInliningTarget> GlobalInstInliningContextGeneric<T> {
    pub fn new(target: T) -> Self {
        Self {
            target,
            wrap_references: true,
            should_inline: HashMap::new(),
        }
    }

    pub fn is_legal_global_inst(&self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
        Ok(m.match_through_attributed_type(Some(id), |op| {
            op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
        })?
        .is_some()
            || self.target.is_legal_global_inst_for_target(m, id)?)
    }

    pub fn is_inlinable_global_inst(&self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
        Ok(matches!(
            m.require(id)?.op(),
            IrOp::Add
                | IrOp::Sub
                | IrOp::Mul
                | IrOp::FRem
                | IrOp::IRem
                | IrOp::Lsh
                | IrOp::Rsh
                | IrOp::And
                | IrOp::Or
                | IrOp::Not
                | IrOp::Neg
                | IrOp::Div
                | IrOp::FieldExtract
                | IrOp::FieldAddress
                | IrOp::GetElement
                | IrOp::GetElementPtr
                | IrOp::GetOffsetPtr
                | IrOp::UpdateElement
                | IrOp::MakeTuple
                | IrOp::MakeValuePack
                | IrOp::GetTupleElement
                | IrOp::MakeStruct
                | IrOp::MakeArray
                | IrOp::MakeArrayFromElement
                | IrOp::MakeVector
                | IrOp::MakeMatrix
                | IrOp::MakeMatrixFromScalar
                | IrOp::MakeVectorFromScalar
                | IrOp::Swizzle
                | IrOp::SwizzleSet
                | IrOp::MatrixReshape
                | IrOp::MakeString
                | IrOp::MakeResultError
                | IrOp::MakeResultValue
                | IrOp::GetResultError
                | IrOp::GetResultValue
                | IrOp::CastFloatToInt
                | IrOp::CastIntToFloat
                | IrOp::CastIntToPtr
                | IrOp::PtrCast
                | IrOp::CastPtrToBool
                | IrOp::CastPtrToInt
                | IrOp::BitAnd
                | IrOp::BitNot
                | IrOp::BitOr
                | IrOp::BitXor
                | IrOp::BitCast
                | IrOp::IntCast
                | IrOp::FloatCast
                | IrOp::CastUInt2ToDescriptorHandle
                | IrOp::CastUInt64ToDescriptorHandle
                | IrOp::CastDescriptorHandleToUInt2
                | IrOp::CastDescriptorHandleToUInt64
                | IrOp::Select
                | IrOp::Greater
                | IrOp::Less
                | IrOp::Geq
                | IrOp::Leq
                | IrOp::Neq
                | IrOp::Eql
                | IrOp::Call
                | IrOp::Load
        ) || self.target.is_inlinable_global_inst_for_target(m, id)?)
    }

    pub fn should_inline_inst(&mut self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
        if let Some(&value) = self.should_inline.get(&id) {
            return Ok(value);
        }
        let value = self.should_inline_inst_impl(m, id)?;
        self.should_inline.insert(id, value);
        Ok(value)
    }

    pub fn should_inline_inst_impl(&mut self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
        // The native ancestor loop tests the instruction's own cached entry.
        if m.require(id)?.parent().is_some() && self.should_inline.get(&id) == Some(&true) {
            return Ok(true);
        }
        if !self.is_inlinable_global_inst(m, id)? {
            return Ok(false);
        }
        if !self.is_legal_global_inst(m, id)? {
            return Ok(true);
        }
        for operand in m.require(id)?.operands().flatten() {
            if self.should_inline_inst(m, operand)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn maybe_inline_global_value(
        &mut self,
        b: &mut IrBuilder<'_>,
        user: InstId,
        id: InstId,
        env: &mut IrCloneEnv<'_>,
    ) -> Result<Option<InstId>, IrError> {
        let m = b.module();
        if self.should_inline_inst(m, id)? {
            return self.inline_inst(b, env, id);
        }
        if matches!(
            m.require(id)?.op(),
            IrOp::Func | IrOp::Specialize | IrOp::Generic | IrOp::LookupWitnessMethod
        ) || m
            .match_through_attributed_type(Some(id), is_ir_type_op)?
            .is_some()
            || !self.wrap_references
        {
            return Ok(Some(id));
        }
        let wrap = (self.is_legal_global_inst(m, user)?
            || get_ir_op_info(m.require(user)?.op()).is_hoistable())
            && !self.target.should_be_inlined_for_target(m, user)?;
        let result = if wrap {
            b.emit_global_value_ref(id)?
        } else {
            id
        };
        env.set_replacement_in(b, id, Some(result));
        Ok(Some(result))
    }

    pub fn inline_inst(
        &mut self,
        b: &mut IrBuilder<'_>,
        env: &mut IrCloneEnv<'_>,
        id: InstId,
    ) -> Result<Option<InstId>, IrError> {
        debug_assert_eq!(self.should_inline.get(&id), Some(&true));
        if let Some(mapped) = env.local_mapping(id) {
            return Ok(mapped);
        }
        let operands = b
            .module()
            .require(id)?
            .operands()
            .flatten()
            .collect::<Vec<_>>();
        for operand in operands {
            let anchor = match b.insert_location() {
                InsertLocation::Before(x)
                | InsertLocation::After(x)
                | InsertLocation::AtEnd(x)
                | InsertLocation::AtStart(x) => x,
                InsertLocation::Detached => return Err(IrError::DetachedNeighbor),
            };
            let before = self.target.get_outside_asm(b.module(), anchor)?;
            b.with_insert_location(InsertLocation::Before(before), |b| {
                self.maybe_inline_global_value(b, id, operand, env)
            })?;
        }
        let result = clone_inst_and_operands(env, b, id)?;
        env.set_replacement_in(b, id, Some(result));
        b.with_insert_location(InsertLocation::AtEnd(result), |b| {
            let decorations = b.module().decorations(id)?.collect::<Vec<_>>();
            for d in decorations {
                clone_inst(env, b, d)?;
            }
            let children = b.module().children(id)?.collect::<Vec<_>>();
            for child in children {
                self.should_inline.insert(child, true);
                self.inline_inst(b, env, child)?;
            }
            Ok(Some(result))
        })
    }

    fn process(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        let m = b.module();
        let mut uses = Vec::new();
        for id in m.children(m.root())? {
            if self.is_inlinable_global_inst(m, id)? {
                for edge in m.uses(id)? {
                    if executable(m, edge.user)? {
                        uses.push(edge);
                    }
                }
            }
        }
        let mut remove = IndexSet::new();
        for edge in uses {
            if b.module().inst(edge.user).is_none() {
                continue;
            }
            let old = b
                .module()
                .used_value(edge)?
                .ok_or(IrError::InvalidOperand)?;
            let before = self.target.get_outside_asm(b.module(), edge.user)?;
            b.set_insert_location(InsertLocation::Before(before));
            let value =
                self.maybe_inline_global_value(b, edge.user, old, &mut IrCloneEnv::default())?;
            if value != Some(old) {
                remove.insert(old);
                b.replace_operand(edge, value)?;
            }
        }
        let mut stack = remove.into_iter().collect::<Vec<_>>();
        while let Some(id) = stack.pop() {
            let m = b.module();
            let Some(inst) = m.inst(id) else { continue };
            if inst.parent().is_none() || inst.first_use().is_some() {
                continue;
            }
            for op in inst.operands().flatten() {
                if m.require(op)?.parent() == Some(m.root()) && self.should_inline_inst(m, op)? {
                    stack.push(op);
                }
            }
            b.retire_siblings(&[id])?;
        }
        Ok(())
    }

    pub fn inline_global_values_and_remove_if_unused(
        &mut self,
        module: &mut IrModule,
    ) -> Result<(), IrError> {
        let saved = self.should_inline.clone();
        let result = IrBuilder::new(module).transact(|b| self.process(b));
        if result.is_err() {
            self.should_inline = saved;
        }
        result
    }
}

struct Legalization {
    cuda: bool,
}

fn matches_op(m: &IrModule, id: Option<InstId>, op: IrOp) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(id, |o| o.main_op() == op)
}

impl Legalization {
    fn simple(&self, m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
        let Some(ty) = ty else { return Ok(true) };
        if m.match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
        })?
        .is_some()
        {
            return Ok(!self.cuda || m.require(ty)?.op() != IrOp::HalfType);
        }
        if let Some(aggregate) = m.match_through_attributed_type(Some(ty), |op| {
            matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
                || op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        })? {
            return self.simple(m, aggregate.checked_operand(0)?);
        }
        if let Some(structure) = matches_op(m, Some(ty), IrOp::StructType)? {
            for field in struct_field_types(m, structure)? {
                if !self.simple(m, field?)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    // Recognize the single-block constructor emitted for a member-wise
    // initializer. Stores can be out of order, but must form a bijection
    // between the parameters and the declared fields.
    fn fold_constructor(&self, b: &mut IrBuilder<'_>, call: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(call)?;
        let resolved = m.get_resolved_inst_for_decorations(inst.checked_operand(0)?, false)?;
        let Some(callee) = matches_op(m, resolved, IrOp::Func)? else {
            return Ok(());
        };
        let Some(ctor) =
            m.find_decoration_matching(callee, |op| op.main_op() == IrOp::ConstructorDecoration)?
        else {
            return Ok(());
        };
        let Some(flag) = m
            .match_through_attributed_type(m.require(ctor)?.checked_operand(0)?, |op| {
                op.main_op() == IrOp::BoolLit
            })?
        else {
            return Err(IrError::InvalidPayload);
        };
        if !matches!(flag.payload(),InstPayload::Integer(bits) if *bits!=0) {
            return Ok(());
        }
        let Some(ty) = matches_op(m, m.data_type(call)?, IrOp::StructType)? else {
            return Ok(());
        };
        if !self.simple(m, Some(ty))? {
            return Ok(());
        }
        let Some(block) = m.children(callee)?.next() else {
            return Ok(());
        };
        if m.require(block)?.next().is_some() {
            return Ok(());
        }
        let params = m.block_params(block)?.collect::<Vec<_>>();
        if inst.operand_count() as usize != params.len() + 1 {
            return Ok(());
        }
        let args = params
            .into_iter()
            .zip(inst.operands().skip(1))
            .collect::<HashMap<_, _>>();
        let mut local = None;
        let mut loaded = None;
        let mut fields = HashMap::new();
        let mut consumed = HashSet::new();
        let mut next = m.first_ordinary_inst(block)?;
        while let Some(id) = next {
            let value = m.require(id)?;
            next = value.next();
            if is_debug_info_inst(m, get_root_addr(m, id)?)? {
                continue;
            }
            match value.op() {
                IrOp::Var => {
                    if local.is_some() {
                        return Ok(());
                    }
                    local = Some(id);
                    let ptr = m.data_type(id)?.ok_or(IrError::InvalidOperand)?;
                    if m.require(ptr)?.checked_operand(0)? != Some(ty) {
                        return Ok(());
                    }
                }
                IrOp::FieldAddress => {
                    if value.checked_operand(0)? != local {
                        return Ok(());
                    }
                }
                IrOp::Store => {
                    if loaded.is_some() {
                        return Ok(());
                    }
                    let Some(addr) = m
                        .match_through_attributed_type(value.checked_operand(0)?, |op| {
                            op.main_op() == IrOp::FieldAddress
                        })?
                    else {
                        return Ok(());
                    };
                    if addr.checked_operand(0)? != local {
                        return Ok(());
                    }
                    let Some(param) = value.checked_operand(1)? else {
                        return Ok(());
                    };
                    let Some(&arg) = args.get(&param) else {
                        return Ok(());
                    };
                    if !consumed.insert(param)
                        || fields.insert(addr.required_operand(1)?, arg).is_some()
                    {
                        return Ok(());
                    }
                }
                IrOp::Load => {
                    if value.checked_operand(0)? != local {
                        return Ok(());
                    }
                    loaded = Some(id);
                }
                IrOp::Return => {
                    if value.operands().next().flatten() != loaded {
                        return Ok(());
                    }
                }
                _ => return Ok(()),
            }
        }
        let mut members = Vec::new();
        for field in struct_fields(m, ty)? {
            let (field, _) = field?;
            let key = m.require(field)?.required_operand(0)?;
            let Some(&value) = fields.get(&key) else {
                return Ok(());
            };
            members.push(value);
        }
        if members.len() != args.len() {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(call));
        let result = b.emit_make_struct(Some(ty), &members)?;
        b.replace_uses(call, result)?;
        b.retire_siblings(&[call])
    }
}

impl GlobalInliningTarget for Legalization {
    fn is_legal_global_inst_for_target(&self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
        if matches_op(m, Some(id), IrOp::Call)?.is_some() {
            return Ok(false);
        }
        let ty = m.data_type(id)?;
        if !self.simple(m, ty)? {
            return Ok(false);
        }
        if self.cuda
            && m.match_through_attributed_type(ty, |op| {
                matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
            })?
            .is_some()
        {
            return Ok(matches!(
                m.require(id)?.op(),
                IrOp::MakeVector | IrOp::MakeMatrix
            ));
        }
        Ok(true)
    }
    fn is_inlinable_global_inst_for_target(
        &self,
        _: &IrModule,
        _: InstId,
    ) -> Result<bool, IrError> {
        Ok(false)
    }
    fn should_be_inlined_for_target(&self, _: &IrModule, _: InstId) -> Result<bool, IrError> {
        Ok(false)
    }
    fn get_outside_asm(&self, _: &IrModule, before: InstId) -> Result<InstId, IrError> {
        Ok(before)
    }
}

/// Fold synthesized constructors, then move unsupported global initializers
/// into the functions and global variable initializers that consume them.
pub fn inline_global_constants_for_legalization(
    module: &mut IrModule,
    target: i32,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut context = GlobalInstInliningContextGeneric::new(Legalization {
            cuda: target == compile_target::CUDA_SOURCE,
        });
        let m = b.module();
        let mut calls = Vec::new();
        for id in m.children(m.root())? {
            if let Some(call) = matches_op(m, Some(id), IrOp::Call)? {
                calls.push(call);
            }
        }
        for call in calls {
            context.target.fold_constructor(b, call)?;
        }
        context.wrap_references = false;
        context.process(b)
    })
}
