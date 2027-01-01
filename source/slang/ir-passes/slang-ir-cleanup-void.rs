// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-cleanup-void.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

fn void_type(m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    Ok(ty
        .map(|id| m.require(id))
        .transpose()?
        .is_some_and(|inst| inst.op() == IrOp::VoidType))
}
fn void_value(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    void_type(m, m.data_type(id)?)
}

#[derive(Default)]
struct Context {
    removed: IndexSet<InstId>,
    deferred: Vec<InstId>,
    indices: HashMap<InstId, Vec<Option<usize>>>,
}

impl Context {
    fn function(&mut self, b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
        let m = b.module();
        let mut indices = Vec::new();
        let mut removed = Vec::new();
        for param in m.entry_params(func)? {
            if void_value(m, param)? {
                indices.push(None);
                removed.push(param);
            } else {
                indices.push(Some(indices.len() - removed.len()));
            }
        }
        if !removed.is_empty() {
            b.set_insert_location(InsertLocation::Before(func));
            let value = b.get_void_value(None)?;
            for param in removed {
                b.replace_uses(param, value)?;
                b.retire_siblings(&[param])?;
            }
            self.indices.insert(func, indices);
        }
        Ok(())
    }

    fn debug_var(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let mut remove = false;
        let index = m.require(id)?.operands().nth(4).flatten();
        if let Some(raw) = m.int_literal_value(index)?
            && let Some(func) = m.parent_func(id)?
            && let Some(indices) = self.indices.get(&func)
        {
            let old = raw as isize as usize;
            if let Some(&new) = indices.get(old) {
                if let Some(new) = new {
                    if new != old {
                        b.set_insert_location(InsertLocation::Before(id));
                        let uint = b.get_type(IrOp::UIntType, &[])?;
                        let index = b.get_int_value(uint, new as i64)?;
                        b.set_use_exact(
                            UseId {
                                user: id,
                                slot: UseSlot::Operand(4),
                            },
                            Some(index),
                        )?;
                    }
                } else {
                    remove = true;
                }
            }
        }
        let m = b.module();
        let mut ty = m.data_type(id)?;
        let mut seen = HashSet::new();
        while let Some(ptr) = m.match_id_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })? {
            if !seen.insert(ptr) {
                return Err(IrError::CyclicDependency);
            }
            ty = m.require(ptr)?.checked_operand(0)?;
        }
        if remove || void_type(m, ty)? {
            let mut only_debug = true;
            for edge in m.uses(id)? {
                if m.match_through_attributed_type(Some(edge.user), |op| {
                    matches!(op.main_op(), IrOp::DebugValue | IrOp::DebugDeclare)
                })?
                .is_some()
                {
                    self.removed.insert(edge.user);
                } else {
                    only_debug = false;
                }
            }
            if only_debug {
                self.removed.insert(id);
            }
        }
        Ok(())
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, mut id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        match inst.op() {
            IrOp::Call | IrOp::MakeStruct => {
                let mut kept = Vec::new();
                for arg in inst.operands() {
                    if !void_value(m, arg.ok_or(IrError::InvalidOperand)?)? {
                        kept.push(arg);
                    }
                }
                if kept.len() != inst.operands().len() {
                    let (op, ty) = (inst.op(), inst.full_type());
                    b.set_insert_location(InsertLocation::Before(id));
                    let updated = b.emit_inst(op, ty, &kept)?;
                    b.replace_uses(id, updated)?;
                    b.retire_siblings(&[id])?;
                    id = updated;
                }
            }
            IrOp::Func => self.function(b, id)?,
            IrOp::DebugValue => {
                if void_value(m, inst.required_operand(1)?)? {
                    self.removed.insert(id);
                }
            }
            IrOp::DebugVar => self.debug_var(b, id)?,
            IrOp::FuncType => {
                let params = m.function_type_params(id)?;
                let count = params.len();
                let mut kept = Vec::new();
                for ty in params {
                    let ty = ty.ok_or(IrError::InvalidOperand)?;
                    if !void_type(m, Some(ty))? {
                        kept.push(ty);
                    }
                }
                if kept.len() != count {
                    let attr = m.function_type_attribute(id)?;
                    let result = inst.checked_operand(0)?;
                    b.set_insert_location(InsertLocation::Before(id));
                    let new = b.get_func_type(result, &kept, attr)?;
                    if new != id {
                        b.replace_uses(id, new)?;
                        b.retire_siblings(&[id])?;
                    }
                    return Ok(());
                }
            }
            IrOp::StructType => {
                let mut fields = Vec::new();
                for child in m.children(id)? {
                    if let Some(field) = m.match_id_through_attributed_type(Some(child), |op| {
                        op.main_op() == IrOp::StructField
                    })? && void_type(m, m.require(field)?.checked_operand(1)?)?
                    {
                        fields.push(field);
                    }
                }
                for field in fields {
                    b.detach_dead_subtree(field, &mut self.deferred)?;
                }
            }
            _ => {}
        }
        // Keep the operation itself, since a void call may still have side effects.
        let m = b.module();
        if matches!(
            m.require(id)?.op(),
            IrOp::Load
                | IrOp::GetElement
                | IrOp::GetOptionalValue
                | IrOp::FieldExtract
                | IrOp::GetTupleElement
                | IrOp::GetResultError
                | IrOp::GetResultValue
                | IrOp::Call
                | IrOp::UpdateElement
                | IrOp::GetTargetTupleElement
        ) && void_value(m, id)?
        {
            b.set_insert_location(InsertLocation::Before(id));
            let value = b.get_void_value(None)?;
            b.replace_uses(id, value)?;
        }
        Ok(())
    }
}

/// Remove void fields and arguments outside generic definitions, including
/// obsolete debug references, and renumber surviving debug parameters.
pub fn clean_up_void_type(module: &mut IrModule) -> Result<(), IrError> {
    let mut context = Context::default();
    IrBuilder::new(module).transact(|b| {
        b.process_inst_worklist(|b, id, _| context.process(b, id), true)?;
        // An external dependency can retain the identity of a removed effect.
        for id in context.removed {
            b.detach_dead_subtree(id, &mut context.deferred)?;
        }
        b.retire_deferred(context.deferred)
    })
}
