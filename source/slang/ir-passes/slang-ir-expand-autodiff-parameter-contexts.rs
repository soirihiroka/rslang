// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-expand-autodiff-parameter-contexts.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_util::struct_fields,
};
use std::{collections::HashMap, rc::Rc};

struct Field {
    field: InstId,
    ty: Option<InstId>,
    nested: Option<Rc<Expansion>>,
}

/// Share the same field paths between rebuilding callee aggregates and
/// decomposing caller arguments. Unmarked sibling structs remain whole.
struct Expansion {
    ty: InstId,
    fields: Vec<Field>,
}

type Cache = HashMap<InstId, Result<Option<Rc<Expansion>>, IrError>>;

fn expansion(
    m: &IrModule,
    ty: Option<InstId>,
    cache: &mut Cache,
) -> Result<Option<Rc<Expansion>>, IrError> {
    let Some(ty) = ty else { return Ok(None) };
    // No unwrapping of refs, rate qualifiers or attributed types here.
    if m.require(ty)?.op() != IrOp::StructType {
        return Ok(None);
    }
    if let Some(cached) = cache.get(&ty) {
        return cached.clone();
    }
    // A by-value cycle has no finite expansion.
    cache.insert(ty, Err(IrError::CyclicDependency));
    let mut expand = m
        .find_decoration_matching(ty, |op| {
            op.main_op() == IrOp::AutodiffParameterContextTypeDecoration
        })?
        .is_some();
    let mut fields = Vec::new();
    for field in struct_fields(m, ty)? {
        let (id, field_ty) = field?;
        let nested = expansion(m, field_ty, cache)?;
        expand |= nested.is_some();
        fields.push(Field {
            field: id,
            ty: field_ty,
            nested,
        });
    }
    let result = expand.then(|| Rc::new(Expansion { ty, fields }));
    cache.insert(ty, Ok(result.clone()));
    Ok(result)
}

impl Expansion {
    fn reconstruct(
        &self,
        b: &mut IrBuilder<'_>,
        old: InstId,
        count: &mut i64,
    ) -> Result<InstId, IrError> {
        let mut values = Vec::new();
        for field in &self.fields {
            let value = if let Some(nested) = &field.nested {
                nested.reconstruct(b, old, count)?
            } else {
                let param = b.create_param(field.ty)?;
                b.set_inst_source_loc(param, b.module().require(old)?.source_loc)?;
                b.insert_with_undo(param, InsertLocation::Before(old))?;
                *count += 1;
                param
            };
            values.push(Some(value));
        }
        b.emit_make_struct(Some(self.ty), &values)
    }

    fn extract(
        &self,
        b: &mut IrBuilder<'_>,
        arg: Option<InstId>,
        args: &mut Vec<Option<InstId>>,
    ) -> Result<(), IrError> {
        for field in &self.fields {
            let key = b.module().require(field.field)?.checked_operand(0)?;
            let value =
                b.emit_field_extract_as(field.ty, arg.ok_or(IrError::InvalidOperand)?, key)?;
            if let Some(nested) = &field.nested {
                nested.extract(b, Some(value), args)?;
            } else {
                args.push(Some(value));
            }
        }
        Ok(())
    }
}

fn direct_calls(m: &IrModule, func: InstId) -> Result<Option<Vec<InstId>>, IrError> {
    if m.children(func)?.next().is_none() {
        return Ok(None);
    }
    for dec in m.decorations(func)? {
        if matches!(
            m.require(dec)?.op(),
            IrOp::PublicDecoration
                | IrOp::ExportDecoration
                | IrOp::HLSLExportDecoration
                | IrOp::DownstreamModuleExportDecoration
                | IrOp::ExternCppDecoration
                | IrOp::ExternCDecoration
                | IrOp::DllExportDecoration
                | IrOp::CudaDeviceExportDecoration
                | IrOp::PyExportDecoration
                | IrOp::EntryPointDecoration
                | IrOp::CudaKernelDecoration
                | IrOp::AutoPyBindCudaDecoration
                | IrOp::TargetIntrinsicDecoration
        ) {
            return Ok(None);
        }
    }
    for block in m.children(func)? {
        for id in m.children(block)? {
            if m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::GenericAsm)?
                .is_some()
            {
                return Ok(None);
            }
        }
    }
    let mut calls = Vec::new();
    for edge in m.uses(func)? {
        if m.match_through_attributed_type(Some(edge.user), |op| {
            op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
                || matches!(
                    op.main_op(),
                    IrOp::CompilerDictionaryValue | IrOp::CompilerDictionaryEntry
                )
        })?
        .is_some()
        {
            continue;
        }
        if edge.slot != UseSlot::Operand(0) || m.require(edge.user)?.op() != IrOp::Call {
            return Ok(None);
        }
        calls.push(edge.user);
    }
    Ok(Some(calls))
}

fn replace(b: &mut IrBuilder<'_>, old: InstId, new: InstId) -> Result<(), IrError> {
    b.set_inst_source_loc(new, b.module().require(old)?.source_loc)?;
    b.transfer_decorations(old, new)?;
    b.replace_uses(old, new)?;
    b.retire_siblings(&[old])
}

fn update_debug_indices(
    b: &mut IrBuilder<'_>,
    func: InstId,
    indices: &[Option<i64>],
) -> Result<(), IrError> {
    let blocks = b.module().children(func)?.collect::<Vec<_>>();
    for block in blocks {
        let mut next = b.module().children(block)?.next();
        while let Some(id) = next {
            let m = b.module();
            next = m.require(id)?.next();
            let Some(var) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::DebugVar)?
            else {
                continue;
            };
            let inst = m.require(var)?;
            let Some(index) = m
                .match_id_through_attributed_type(inst.operands().nth(4).flatten(), |op| {
                    op.main_op() == IrOp::IntLit
                })?
            else {
                continue;
            };
            let Some(n) = usize::try_from(m.int_value(index)?)
                .ok()
                .and_then(|n| indices.get(n))
            else {
                continue;
            };
            let ty = m.require(index)?.full_type();
            let full = inst.full_type();
            let operands = [inst.operand(0), inst.operand(1), inst.operand(2)];
            b.set_insert_location(InsertLocation::Before(var));
            if let Some(n) = *n {
                let new = b.get_int_value(ty.ok_or(IrError::InvalidPayload)?, n)?;
                b.set_use_exact(
                    UseId {
                        user: var,
                        slot: UseSlot::Operand(4),
                    },
                    Some(new),
                )?;
            } else {
                // Expanded arguments are locals with the original source, line and column.
                let local = b.emit_inst(IrOp::DebugVar, full, &operands)?;
                replace(b, var, local)?;
            }
        }
    }
    Ok(())
}

fn process(b: &mut IrBuilder<'_>, func: InstId, cache: &mut Cache) -> Result<(), IrError> {
    let m = b.module();
    let Some(calls) = direct_calls(m, func)? else {
        return Ok(());
    };
    let mut params = Vec::new();
    for param in m.entry_params(func)? {
        params.push((param, expansion(m, m.require(param)?.full_type(), cache)?));
    }
    if params.iter().all(|p| p.1.is_none()) {
        return Ok(());
    }
    let entry = m.children(func)?.next().unwrap();
    let first = m
        .first_ordinary_inst(entry)?
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::Before(first));
    let mut count = 0;
    let mut indices = Vec::new();
    for (param, plan) in &params {
        if let Some(plan) = plan {
            indices.push(None);
            let value = plan.reconstruct(b, *param, &mut count)?;
            b.replace_uses(*param, value)?;
            b.retire_siblings(&[*param])?;
        } else {
            indices.push(Some(count));
            count += 1;
        }
    }
    b.fix_up_func_type(func)?;
    for call in calls {
        b.set_insert_location(InsertLocation::Before(call));
        let old = b.module().require(call)?;
        let ty = old.full_type();
        let mut args = Vec::new();
        for (i, arg) in old
            .operands()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
        {
            if let Some(plan) = &params.get(i).ok_or(IrError::InvalidOperand)?.1 {
                plan.extract(b, arg, &mut args)?;
            } else {
                args.push(arg)
            }
        }
        let new = b.emit_call(ty, func, &args)?;
        replace(b, call, new)?;
    }
    update_debug_indices(b, func, &indices)?;
    b.remove_cached_dominator_tree(func);
    Ok(())
}

pub fn expand_autodiff_parameter_contexts(m: &mut IrModule) -> Result<(), IrError> {
    IrBuilder::new(m).transact(|b| {
        let mut cache = Cache::new();
        let mut next = b.module().children(b.module().root())?.next();
        while let Some(id) = next {
            if let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            {
                process(b, func, &mut cache)?;
            }
            next = b.module().require(id)?.next();
        }
        Ok(())
    })
}
