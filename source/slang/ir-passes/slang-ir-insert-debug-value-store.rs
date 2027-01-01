// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-insert-debug-value-store.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_util::{
        copy_name_hint_and_debug_with_builder, get_root_addr_with_access_chain, struct_fields,
    },
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct DebugValueStoreContext {
    pub map_type_to_debugability: HashMap<InstId, bool>,
}

fn match_inst(m: &IrModule, id: InstId, op: IrOp) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(Some(id), |candidate| candidate.main_op() == op)
}

fn location(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    m.find_decoration_matching(id, |op| op.main_op() == IrOp::DebugLocationDecoration)
}

impl DebugValueStoreContext {
    pub fn is_type_kind(&self, m: &IrModule, id: Option<InstId>) -> Result<bool, IrError> {
        let Some(id) = id else {
            return Ok(true);
        };
        Ok(matches!(
            m.require(id)?.op(),
            IrOp::TypeKind | IrOp::TypeType
        ))
    }

    pub fn is_debuggable_type(&mut self, m: &IrModule, ty: InstId) -> Result<bool, IrError> {
        self.classify(m, ty, &mut HashSet::new())
    }

    fn classify(
        &mut self,
        m: &IrModule,
        ty: InstId,
        active: &mut HashSet<InstId>,
    ) -> Result<bool, IrError> {
        if let Some(&value) = self.map_type_to_debugability.get(&ty) {
            return Ok(value);
        }
        if !active.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
        let inst = m.require(ty)?;
        let value = match inst.op() {
            IrOp::VoidType => false,
            IrOp::StructType => {
                let mut valid = true;
                for field in struct_fields(m, ty)? {
                    let (_, element) = field?;
                    if !self.classify(m, element.ok_or(IrError::InvalidOperand)?, active)? {
                        valid = false;
                        break;
                    }
                }
                valid
            }
            IrOp::ArrayType | IrOp::UnsizedArrayType | IrOp::EnumType => {
                self.classify(m, inst.required_operand(0)?, active)?
            }
            IrOp::HLSLInputPatchType | IrOp::HLSLOutputPatchType | IrOp::HLSLTriangleStreamType => {
                let element = m
                    .match_id_through_attributed_type(inst.checked_operand(0)?, is_ir_type_op)?
                    .ok_or(IrError::InvalidOperand)?;
                self.classify(m, element, active)?
            }
            IrOp::VectorType | IrOp::MatrixType | IrOp::PtrType | IrOp::Param => true,
            IrOp::Specialize => {
                let resolved = m
                    .get_resolved_inst_for_decorations(Some(ty), false)?
                    .ok_or(IrError::InvalidOperand)?;
                // Slang caches the resolved type and relevant arguments even
                // though the specialization itself is always rejected.
                if self.classify(m, resolved, active)? {
                    for arg in inst.operands().skip(1) {
                        let arg = arg.ok_or(IrError::InvalidOperand)?;
                        if self.is_type_kind(m, m.data_type(arg)?)?
                            && !self.classify(m, arg, active)?
                        {
                            break;
                        }
                    }
                }
                false
            }
            _ => m
                .match_through_attributed_type(Some(ty), |op| {
                    op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                })?
                .is_some(),
        };
        active.remove(&ty);
        self.map_type_to_debugability.insert(ty, value);
        Ok(value)
    }

    pub fn is_debug_var_type_supported(
        &mut self,
        m: &IrModule,
        ty: InstId,
    ) -> Result<bool, IrError> {
        if self.is_debuggable_type(m, ty)? {
            return Ok(true);
        }
        let leaf = m.unwrap_attributed_type(Some(ty))?;
        Ok(m.match_through_attributed_type(leaf, |op| {
            op.is_in(IrOp::FirstTextureTypeBase, IrOp::LastTextureTypeBase)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
        })?
        .is_some())
    }

    pub fn insert_debug_value_store(
        &mut self,
        m: &mut IrModule,
        func: InstId,
    ) -> Result<(), IrError> {
        IrBuilder::new(m).transact(|b| self.instrument(b, func))
    }

    fn instrument(&mut self, b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
        let blocks = b.module().children(func)?.collect::<Vec<_>>();
        let Some(&entry) = blocks.first() else {
            return Ok(());
        };
        let Some(loc) = location(b.module(), func)? else {
            return Ok(());
        };
        let decor = b
            .module()
            .find_decoration_matching(func, |op| op.main_op() == IrOp::DebugFuncDecoration)?
            .ok_or(IrError::InvalidInstruction)?;
        let scope = b.module().require(decor)?.required_operand(0)?;
        let mut variables = HashMap::new();
        let mut index = 0;
        let params = b.module().block_params(entry)?.collect::<Vec<_>>();
        for param in params {
            let point = b
                .module()
                .first_ordinary_inst(entry)?
                .ok_or(IrError::InvalidControlFlow)?;
            b.set_insert_location(InsertLocation::Before(point));
            let m = b.module();
            let ty = m.data_type(param)?.ok_or(IrError::InvalidPayload)?;
            let reference = m.match_through_attributed_type(Some(ty), |op| {
                op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
                    || matches!(op.main_op(), IrOp::BorrowInParamType | IrOp::RefParamType)
            })?;
            let inner = if let Some(ptr) = reference {
                ptr.required_operand(0)?
            } else {
                ty
            };
            if !self.is_debuggable_type(m, inner)? {
                continue;
            }
            let kind = reference.map(|ptr| ptr.op().main_op());
            let uint = b.get_type(IrOp::UIntType, &[])?;
            let arg = b.get_int_value(uint, index)?;
            let debug = debug_var(b, param, inner, loc, scope, Some(arg))?;
            if kind.is_some() {
                b.emit_debug_declare(debug, param)?;
            }
            variables.insert(param, debug);
            let mut proxy = false;
            for edge in b.module().uses(param)? {
                if let Some(decor) =
                    match_inst(b.module(), edge.user, IrOp::InParamProxyVarDecoration)?
                {
                    if let Some(var) = b.module().require(decor)?.parent() {
                        variables.insert(var, debug);
                    }
                    proxy = true;
                }
            }
            let initial = match kind {
                None => Some(param),
                Some(IrOp::BorrowInOutParamType | IrOp::BorrowInParamType | IrOp::RefParamType) => {
                    Some(b.emit_load(param)?)
                }
                _ => None,
            };
            if !proxy && let Some(value) = initial {
                b.emit_debug_value(debug, value)?;
            }
            index += 1;
        }
        for &block in &blocks {
            let instructions = b.module().children(block)?.collect::<Vec<_>>();
            for id in instructions {
                let Some(var) = match_inst(b.module(), id, IrOp::Var)? else {
                    continue;
                };
                let Some(loc) = location(b.module(), var)? else {
                    continue;
                };
                let ty = b
                    .try_get_pointed_to_type(b.module().data_type(var)?)?
                    .ok_or(IrError::InvalidPayload)?;
                b.set_insert_location(InsertLocation::Before(var));
                if !self.is_debug_var_type_supported(b.module(), ty)? {
                    continue;
                }
                let scope = b.module().require(loc)?.required_operand(3)?;
                let debug = debug_var(b, var, ty, loc, scope, None)?;
                variables.insert(var, debug);
            }
        }
        for block in blocks {
            let instructions = b.module().children(block)?.collect::<Vec<_>>();
            for id in instructions {
                let Some(id) = b
                    .module()
                    .match_id_through_attributed_type(Some(id), |op| {
                        matches!(op.main_op(), IrOp::Store | IrOp::SwizzledStore | IrOp::Call)
                    })?
                else {
                    continue;
                };
                let inst = b.module().require(id)?;
                if inst.op().main_op() == IrOp::Call {
                    if b.module()
                        .get_resolved_inst_for_decorations(inst.checked_operand(0)?, false)?
                        .is_none()
                    {
                        continue;
                    }
                    let args = inst.operands().skip(1).collect::<Vec<_>>();
                    for arg in args {
                        let arg = arg.ok_or(IrError::InvalidOperand)?;
                        if b.module()
                            .match_through_attributed_type(b.module().data_type(arg)?, |op| {
                                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                            })?
                            .is_some()
                        {
                            update(b, &variables, id, arg)?;
                        }
                    }
                } else if let Some(dest) = inst.checked_operand(0)? {
                    update(b, &variables, id, dest)?;
                }
            }
        }
        Ok(())
    }
}

fn debug_var(
    b: &mut IrBuilder<'_>,
    original: InstId,
    ty: InstId,
    loc: InstId,
    scope: InstId,
    index: Option<InstId>,
) -> Result<InstId, IrError> {
    let loc = b.module().require(loc)?;
    let debug = b.emit_debug_var(
        ty,
        loc.checked_operand(0)?,
        loc.checked_operand(1)?,
        loc.checked_operand(2)?,
        scope,
        index,
    )?;
    copy_name_hint_and_debug_with_builder(b, debug, original)?;
    Ok(debug)
}

fn update(
    b: &mut IrBuilder<'_>,
    variables: &HashMap<InstId, InstId>,
    id: InstId,
    address: InstId,
) -> Result<(), IrError> {
    let mut chain = Vec::new();
    let root = get_root_addr_with_access_chain(b.module(), address, &mut chain, None)?;
    let Some(&debug) = variables.get(&root) else {
        return Ok(());
    };
    b.set_insert_after(id)?;
    let inst = b.module().require(id)?;
    let value = if inst.op().main_op() == IrOp::Store {
        inst.checked_operand(1)?
    } else {
        Some(b.emit_load(address)?)
    };
    let ptr = b.emit_element_address_chain_impl(debug, &chain, None)?;
    b.emit_debug_value(ptr, value)?;
    Ok(())
}

pub fn insert_debug_value_store(
    context: &mut DebugValueStoreContext,
    m: &mut IrModule,
) -> Result<(), IrError> {
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    for global in globals {
        let target = m.get_generic_return_value(Some(global))?;
        if let Some(func) =
            m.match_id_through_attributed_type(target, |op| op.main_op() == IrOp::Func)?
        {
            context.insert_debug_value_store(m, func)?;
        }
    }
    Ok(())
}

fn remove_values(b: &mut IrBuilder<'_>, addr: InstId) -> Result<(), IrError> {
    let users = b
        .module()
        .uses(addr)?
        .map(|edge| edge.user)
        .collect::<Vec<_>>();
    for user in users {
        if b.module().inst(user).is_none() {
            continue;
        }
        if let Some(id) = match_inst(b.module(), user, IrOp::DebugValue)? {
            if b.module().require(id)?.checked_operand(0)? == Some(addr) {
                b.retire_siblings(&[id])?;
            }
        } else if b
            .module()
            .match_through_attributed_type(Some(user), |op| {
                matches!(op.main_op(), IrOp::FieldAddress | IrOp::GetElementPtr)
            })?
            .is_some()
            && b.module().require(user)?.checked_operand(0)? == Some(addr)
        {
            remove_values(b, user)?;
            if b.module().require(user)?.first_use().is_none() {
                b.retire_siblings(&[user])?;
            }
        }
    }
    Ok(())
}

/// Prefer declarations only when every address of the variable is expressible.
pub fn resolve_debug_declares(
    m: &mut IrModule,
    mut expressible: impl FnMut(&IrModule, InstId) -> bool,
) -> Result<(), IrError> {
    let mut variables = Vec::new();
    for global in m.children(m.root())? {
        let Some(code) = m.match_id_through_attributed_type(Some(global), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })?
        else {
            continue;
        };
        for block in m.children(code)? {
            for inst in m.children(block)? {
                if let Some(var) = match_inst(m, inst, IrOp::DebugVar)? {
                    variables.push(var);
                }
            }
        }
    }
    IrBuilder::new(m).transact(|b| {
        for var in variables {
            let mut declarations = Vec::new();
            let mut accepted = true;
            for edge in b.module().uses(var)? {
                if let Some(id) = match_inst(b.module(), edge.user, IrOp::DebugDeclare)? {
                    if b.module().require(id)?.checked_operand(0)? != Some(var) {
                        return Err(IrError::InvalidOperand);
                    }
                    declarations.push(id);
                    accepted = accepted && expressible(b.module(), id);
                }
            }
            if declarations.is_empty() {
                continue;
            }
            if accepted {
                remove_values(b, var)?;
            } else {
                for id in declarations {
                    b.retire_siblings(&[id])?;
                }
            }
        }
        Ok(())
    })
}
