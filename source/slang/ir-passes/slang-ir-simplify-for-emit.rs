// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-simplify-for-emit.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_layout::cpu_or_cuda,
    ir_util::{can_inst_have_side_effect_at_address, struct_fields},
};
use indexmap::IndexSet;

fn remove_if_unused(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    if b.module().require(id)?.first_use().is_none() {
        b.retire_siblings(&[id])?;
    }
    Ok(())
}

enum Composite {
    Structure(InstId),
    Array,
    Repeated(i64),
}

fn split_stores(
    b: &mut IrBuilder<'_>,
    id: InstId,
    work: &mut IndexSet<InstId>,
) -> Result<(), IrError> {
    let m = b.module();
    let ty = m.data_type(id)?;
    let shape = match m.require(id)?.op() {
        IrOp::MakeStruct => {
            let Some(record) =
                m.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::StructType)?
            else {
                return Ok(());
            };
            Composite::Structure(record)
        }
        op => {
            let Some(array) =
                m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::ArrayType)?
            else {
                return Ok(());
            };
            if op == IrOp::MakeArray {
                Composite::Array
            } else {
                let Some(count) = m
                    .match_id_through_attributed_type(array.checked_operand(1)?, |op| {
                        op.main_op() == IrOp::IntLit
                    })?
                else {
                    return Ok(());
                };
                Composite::Repeated(m.int_value(count)?)
            }
        }
    };
    b.traverse_uses(id, |b, edge| {
        let m = b.module();
        let Some(store) =
            m.match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == IrOp::Store)?
        else {
            return Ok(());
        };
        let dst = m.require(store)?.required_operand(0)?;
        b.set_insert_location(InsertLocation::Before(store));
        match shape {
            Composite::Structure(record) => {
                let fields = struct_fields(b.module(), record)?.collect::<Result<Vec<_>, _>>()?;
                for (index, (field, ty)) in fields.into_iter().enumerate() {
                    let key = b.module().require(field)?.checked_operand(0)?;
                    let ptr = b.get_type(IrOp::PtrType, &[ty])?;
                    let address = b.emit_field_address_as(ptr, dst, key)?;
                    let value = b.module().require(id)?.required_operand(index)?;
                    b.emit_store(address, value)?;
                    work.insert(value);
                }
            }
            Composite::Array | Composite::Repeated(_) => {
                let count = match shape {
                    Composite::Repeated(count) => count,
                    _ => i64::from(b.module().require(id)?.operand_count()),
                };
                for index in 0..count {
                    let subscript = b.get_default_int_value(index)?;
                    let address = b.emit_element_address(dst, subscript)?;
                    let slot = if matches!(shape, Composite::Array) {
                        index as usize
                    } else {
                        0
                    };
                    let value = b.module().require(id)?.required_operand(slot)?;
                    b.emit_store(address, value)?;
                    work.insert(value);
                }
            }
        }
        b.retire_siblings(&[store])
    })?;
    remove_if_unused(b, id)
}

// Keep the original load for uses outside its block or behind writes that
// may alias the loaded address. Scan from the definition for each use.
fn defer_load(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let Some(func) = b.module().parent_func(id)? else {
        return Ok(());
    };
    b.traverse_uses(id, |b, edge| {
        let m = b.module();
        let load = m.require(id)?;
        if m.require(edge.user)?.parent() != load.parent() {
            return Ok(());
        }
        let ptr = load.checked_operand(0)?;
        let ty = load.full_type();
        let mut next = load.next();
        while let Some(inst) = next {
            if inst == edge.user {
                break;
            }
            if can_inst_have_side_effect_at_address(
                b.module_mut(),
                func,
                inst,
                ptr.ok_or(IrError::InvalidOperand)?,
                None,
            )? {
                return Ok(());
            }
            next = b.module().require(inst)?.next();
        }
        b.set_insert_location(InsertLocation::Before(edge.user));
        let new_load = b.emit_load_as(ty, ptr)?;
        b.replace_operand(edge, Some(new_load))?;
        Ok(())
    })?;
    remove_if_unused(b, id)
}

fn defer_extract(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    b.traverse_uses(id, |b, edge| {
        if b.module().require(edge.user)?.prev() == Some(id) {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(edge.user));
        let inst = b.module().require(id)?;
        let operands = inst.operands().collect::<Vec<_>>();
        let new_inst = b.emit_inst(inst.op(), inst.full_type(), &operands)?;
        b.set_use_exact(edge, Some(new_inst))
    })?;
    remove_if_unused(b, id)
}

fn defer_variable(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let users = m
        .uses(id)?
        .map(|edge| edge.user)
        .collect::<std::collections::HashSet<_>>();
    let mut next = m.require(id)?.next();
    while let Some(inst) = next {
        if users.contains(&inst) {
            return b.insert_with_undo(id, InsertLocation::Before(inst));
        }
        next = m.require(inst)?.next();
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Phase {
    Composites,
    Extracts,
    Loads,
    Variables,
}

fn process_phase(b: &mut IrBuilder<'_>, func: InstId, phase: Phase) -> Result<(), IrError> {
    let m = b.module();
    let mut work = IndexSet::new();
    for block in m.children(func)? {
        for id in m.children(block)? {
            let op = m.require(id)?.op();
            let selected = match phase {
                Phase::Composites => matches!(
                    op,
                    IrOp::MakeStruct | IrOp::MakeArray | IrOp::MakeArrayFromElement
                ),
                Phase::Extracts => matches!(op, IrOp::GetElement | IrOp::FieldExtract),
                Phase::Loads => op == IrOp::Load,
                Phase::Variables => op == IrOp::Var,
            };
            if selected {
                work.insert(id);
            }
        }
    }
    if matches!(phase, Phase::Extracts) {
        work.reverse();
    }
    // Store splitting can enqueue operands from outside the initial scan.
    // Leave visited entries in the set so shared operands run only once.
    let mut cursor = 0;
    while let Some(&id) = work.get_index(cursor) {
        cursor += 1;
        match b.module().require(id)?.op() {
            IrOp::MakeStruct | IrOp::MakeArray | IrOp::MakeArrayFromElement => {
                split_stores(b, id, &mut work)?
            }
            IrOp::GetElement | IrOp::FieldExtract => defer_extract(b, id)?,
            IrOp::Load => defer_load(b, id)?,
            IrOp::Var => defer_variable(b, id)?,
            _ => {}
        }
    }
    Ok(())
}

fn unify_binary(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let shift = match m.require(id)?.op() {
        IrOp::Add
        | IrOp::Sub
        | IrOp::Mul
        | IrOp::Div
        | IrOp::IRem
        | IrOp::FRem
        | IrOp::And
        | IrOp::Or
        | IrOp::BitAnd
        | IrOp::BitOr
        | IrOp::BitXor
        | IrOp::Leq
        | IrOp::Less
        | IrOp::Geq
        | IrOp::Greater
        | IrOp::Eql
        | IrOp::Neq => false,
        IrOp::Lsh | IrOp::Rsh => true,
        _ => return Ok(()),
    };
    debug_assert_eq!(m.require(id)?.operand_count(), 2);
    let Some(result) = m.match_through_attributed_type(m.data_type(id)?, |op| {
        op.main_op() == IrOp::VectorType || !shift && op.main_op() == IrOp::MatrixType
    })?
    else {
        return Ok(());
    };
    let vector = result.op().main_op() == IrOp::VectorType;
    let width = if shift {
        result.checked_operand(1)?
    } else {
        None
    };
    b.set_insert_location(InsertLocation::Before(id));
    for slot in 0..2 {
        let m = b.module();
        let node = m.require(id)?;
        let arg = node.required_operand(slot)?;
        let ty = m.data_type(arg)?;
        if m.match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
        })?
        .is_none()
        {
            continue;
        }
        // Shift counts may have different signedness from the shifted
        // vector. Preserve that operand's own element type.
        let expanded = if shift {
            b.get_type(IrOp::VectorType, &[ty, width])?
        } else {
            m.data_type(node.required_operand(1 - slot)?)?
                .ok_or(IrError::InvalidOperand)?
        };
        let splat = if vector {
            b.emit_make_vector_from_scalar(expanded, arg)?
        } else {
            b.emit_make_matrix_from_scalar(expanded, arg)?
        };
        b.set_use_exact(
            UseId {
                user: id,
                slot: UseSlot::Operand(slot as u32),
            },
            Some(splat),
        )?;
    }
    Ok(())
}

fn lower_trivial_vector(b: &mut IrBuilder<'_>, call: InstId) -> Result<(), IrError> {
    let m = b.module();
    let node = m.require(call)?;
    let Some(callee) = m.get_resolved_inst_for_decorations(node.checked_operand(0)?, false)? else {
        return Ok(());
    };
    let count = node.operand_count();
    if m.find_decoration_matching(callee, |op| op.main_op() == IrOp::TargetIntrinsicDecoration)?
        .is_none()
    {
        return Ok(());
    }
    for slot in 1..count {
        let m = b.module();
        let arg = m.require(call)?.required_operand(slot as usize)?;
        let Some(vector) = m.match_through_attributed_type(m.data_type(arg)?, |op| {
            op.main_op() == IrOp::VectorType
        })?
        else {
            continue;
        };
        if m.int_value(vector.required_operand(1)?)? != 1 {
            continue;
        }
        let scalar = vector.required_operand(0)?;
        b.set_insert_location(InsertLocation::Before(call));
        let first = b.emit_swizzle_indices(scalar, arg, &[0])?;
        b.set_use_exact(
            UseId {
                user: call,
                slot: UseSlot::Operand(slot),
            },
            Some(first),
        )?;
    }
    Ok(())
}

fn process_func(b: &mut IrBuilder<'_>, func: InstId, unify: bool) -> Result<(), IrError> {
    if unify {
        let mut binary = Vec::new();
        let mut calls = Vec::new();
        let m = b.module();
        for block in m.children(func)? {
            for id in m.children(block)? {
                if m.require(id)?.op() == IrOp::Call {
                    calls.push(id);
                } else {
                    binary.push(id);
                }
            }
        }
        for id in binary {
            unify_binary(b, id)?;
        }
        for id in calls {
            lower_trivial_vector(b, id)?;
        }
    }
    for phase in [
        Phase::Composites,
        Phase::Extracts,
        Phase::Loads,
        Phase::Variables,
    ] {
        process_phase(b, func, phase)?;
    }
    Ok(())
}

/// Normalize scalar operands for CPU and CUDA, then split aggregate stores
/// and move extracts, loads and local declarations toward their consumers.
pub fn simplify_for_emit(m: &mut IrModule, target: i32) -> Result<(), IrError> {
    let unify = cpu_or_cuda(target);
    IrBuilder::new(m).transact(|b| {
        let root = b.module().root();
        if unify {
            let globals = b.module().children(root)?.collect::<Vec<_>>();
            for id in globals {
                unify_binary(b, id)?;
            }
        }
        b.process_all_insts(|b, id| {
            if b.module().require(id)?.op() == IrOp::Func {
                process_func(b, id, unify)?;
            }
            Ok(())
        })
    })
}
