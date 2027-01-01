// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-fuse-satcoop.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_inline::inline_call_with_builder,
    ir_insts_info::IrOp,
    ir_util::{KnownBuiltinDeclName as Builtin, over_all_blocks},
};
use std::collections::HashSet;
type ResultIr<T> = Result<T, IrError>;
type Pair = [InstId; 2];

pub fn is_known_function(m: &IrModule, expected: Builtin, id: InstId) -> ResultIr<bool> {
    let node = m.require(id)?;
    if node.op() != IrOp::Call {
        return Ok(false);
    }
    let Some(spec) =
        m.match_id_through_attributed_type(node.checked_operand(0)?, |op| op == IrOp::Specialize)?
    else {
        return Ok(false);
    };
    let Some(generic) = m.find_specialized_generic(spec)? else {
        return Ok(false);
    };
    let Some(inner) = m.generic_return_value(generic)? else {
        return Ok(false);
    };
    let Some(d) = m.find_decoration(inner, IrOp::KnownBuiltinDecoration)? else {
        return Ok(false);
    };
    Ok(m.int_value(m.require(d)?.required_operand(0)?)? as u32 == expected.0)
}

// The instructions needed by the second call can move in front of the
// first only if none of them depend on the first call's result.
fn adjacent(b: &mut IrBuilder<'_>, first: InstId, second: InstId) -> ResultIr<bool> {
    let m = b.module_mut();
    if m.uses(first)?.any(|edge| edge.user == second) {
        return Ok(false);
    }
    let mut needed = HashSet::from([second]);
    let mut before = Vec::new();
    let mut current = m.require(second)?.prev();
    while current != Some(first) {
        let id = current.ok_or(IrError::InvalidControlFlow)?;
        if !m.is_movable_inst(id)? {
            return Ok(false);
        }
        if m.uses(id)?.any(|edge| needed.contains(&edge.user)) {
            needed.insert(id);
            before.push(id);
        }
        current = m.require(id)?.prev();
    }
    if m.uses(first)?.any(|edge| needed.contains(&edge.user)) {
        return Ok(false);
    }
    for id in before.into_iter().rev() {
        b.insert_with_undo(id, InsertLocation::Before(first))?;
    }
    b.insert_with_undo(second, InsertLocation::After(first))?;
    Ok(true)
}

struct Call {
    generic: InstId,
    specialization_args: u32,
    shared_type: InstId,
    distinct_type: InstId,
    result: InstId,
    cooperate: InstId,
    ordinary: InstId,
    wave_match: InstId,
    broadcast: InstId,
    shared: InstId,
    distinct: InstId,
}
impl Call {
    fn read(m: &IrModule, id: InstId) -> ResultIr<Self> {
        let call = m.require(id)?;
        let typed = |id, kind| {
            m.match_id_through_attributed_type(Some(id), |op| op == kind)?
                .ok_or(IrError::InvalidOperand)
        };
        let spec = m.require(typed(call.required_operand(0)?, IrOp::Specialize)?)?;
        assert!(spec.operand_count() >= 4);
        assert_eq!(call.operand_count(), 7);
        let info = Self {
            generic: typed(spec.required_operand(0)?, IrOp::Generic)?,
            specialization_args: spec.operand_count() - 1,
            shared_type: spec.required_operand(1)?,
            distinct_type: spec.required_operand(2)?,
            result: spec.required_operand(3)?,
            cooperate: typed(call.required_operand(1)?, IrOp::Func)?,
            ordinary: typed(call.required_operand(2)?, IrOp::Func)?,
            wave_match: call.required_operand(3)?,
            broadcast: call.required_operand(4)?,
            shared: call.required_operand(5)?,
            distinct: call.required_operand(6)?,
        };
        for ty in [info.shared_type, info.distinct_type, info.result] {
            assert!(crate::ir::is_ir_type_op(m.require(ty)?.op()));
        }
        assert_eq!(m.data_type(info.shared)?, Some(info.shared_type));
        assert_eq!(m.data_type(info.distinct)?, Some(info.distinct_type));
        Ok(info)
    }
}
fn pair_type(b: &mut IrBuilder<'_>, types: Pair, shared: bool) -> ResultIr<InstId> {
    if shared {
        assert_eq!(types[0], types[1]);
        Ok(types[0])
    } else {
        b.get_tuple_type(&types)
    }
}
fn split(b: &mut IrBuilder<'_>, input: InstId, types: Pair, shared: bool) -> ResultIr<Pair> {
    if shared {
        return Ok([input; 2]);
    }
    let mut pair = types;
    for (index, ty) in pair.iter_mut().enumerate() {
        *ty = b
            .emit_get_tuple_element_constant_index(Some(*ty), input, index)?
            .ok_or(IrError::InvalidOperand)?;
    }
    Ok(pair)
}
fn helper(b: &mut IrBuilder<'_>, args: &[InstId], result: InstId) -> ResultIr<InstId> {
    let f = b.create_func()?;
    b.add_decoration(f, IrOp::ForceInlineDecoration, &[])?;
    let ty = b.get_func_type(result, args, None)?;
    b.set_data_type(f, ty)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    Ok(f)
}
fn fanout(b: &mut IrBuilder<'_>, funcs: Pair, shared: bool, distinct: bool) -> ResultIr<InstId> {
    let mut first = funcs;
    let mut second = funcs;
    let mut results = funcs;
    for (j, &f) in funcs.iter().enumerate() {
        let m = b.module();
        let mut params = m.function_params(f)?;
        assert_eq!(params.len(), 2);
        first[j] = params.next().flatten().ok_or(IrError::InvalidOperand)?;
        second[j] = params.next().flatten().ok_or(IrError::InvalidOperand)?;
        results[j] = m.function_result_type(f)?.ok_or(IrError::InvalidPayload)?;
    }
    let result = b.get_tuple_type(&results)?;
    let left = pair_type(b, first, shared)?;
    let right = pair_type(b, second, distinct)?;
    let func = helper(b, &[left, right], result)?;
    let x = b.emit_param(Some(left))?;
    let xs = split(b, x, first, shared)?;
    let y = b.emit_param(Some(right))?;
    let ys = split(b, y, second, distinct)?;
    let mut outputs = results;
    for j in 0..2 {
        outputs[j] = b.emit_call(Some(results[j]), funcs[j], &[Some(xs[j]), Some(ys[j])])?;
    }
    let pair = b.emit_make_tuple_inferred(&outputs)?;
    b.emit_return_value(Some(pair))?;
    Ok(func)
}

fn wave_match(b: &mut IrBuilder<'_>, types: Pair, ops: Pair) -> ResultIr<InstId> {
    let u = b.get_type(IrOp::UIntType, &[])?;
    let mask = b.get_vector_type(u, 4)?;
    let input = b.get_tuple_type(&types)?;
    let func = helper(b, &[input], mask)?;
    let param = b.emit_param(Some(input))?;
    let [x, y] = split(b, param, types, false)?;
    let a = b.emit_call(Some(mask), ops[0], &[Some(x)])?;
    let c = b.emit_call(Some(mask), ops[1], &[Some(y)])?;
    let result = b.emit_bit_and(mask, a, c)?;
    b.emit_return_value(Some(result))?;
    Ok(func)
}
fn broadcast(b: &mut IrBuilder<'_>, types: Pair, ops: Pair) -> ResultIr<InstId> {
    let int = b.get_type(IrOp::IntType, &[])?;
    let input = b.get_tuple_type(&types)?;
    let func = helper(b, &[input, int], input)?;
    let param = b.emit_param(Some(input))?;
    let lane = b.emit_param(Some(int))?;
    let [x, y] = split(b, param, types, false)?;
    let a = b.emit_call(Some(types[0]), ops[0], &[Some(x), Some(lane)])?;
    let c = b.emit_call(Some(types[1]), ops[1], &[Some(y), Some(lane)])?;
    let result = b.emit_make_tuple_inferred(&[a, c])?;
    b.emit_return_value(Some(result))?;
    Ok(func)
}
fn fuse(b: &mut IrBuilder<'_>, first: InstId, second: InstId) -> ResultIr<Option<InstId>> {
    let f = Call::read(b.module(), first)?;
    let g = Call::read(b.module(), second)?;
    assert_eq!(f.generic, g.generic);
    if !adjacent(b, first, second)? {
        return Ok(None);
    }
    // Extra specialization operands are immaterial when motion was rejected.
    assert_eq!(f.specialization_args, 3);
    assert_eq!(g.specialization_args, 3);
    let anchor = InsertLocation::Before(second);
    b.with_insert_location(anchor, |b| {
        let shared =
            f.shared == g.shared && f.wave_match == g.wave_match && f.broadcast == g.broadcast;
        let distinct = f.distinct == g.distinct;
        let results = [f.result, g.result];
        let result = b.get_tuple_type(&results)?;
        let types = [f.shared_type, g.shared_type];
        let left = pair_type(b, types, shared)?;
        let right = pair_type(b, [f.distinct_type, g.distinct_type], distinct)?;
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        let spec = b.emit_specialize(
            Some(kind),
            f.generic,
            &[Some(left), Some(right), Some(result)],
        )?;
        let cooperate = b.with_insert_location(anchor, |b| {
            fanout(b, [f.cooperate, g.cooperate], shared, distinct)
        })?;
        let ordinary = b.with_insert_location(anchor, |b| {
            fanout(b, [f.ordinary, g.ordinary], shared, distinct)
        })?;
        let (wave, broadcast_op, x) = if shared {
            (f.wave_match, f.broadcast, f.shared)
        } else {
            let wave = b.with_insert_location(anchor, |b| {
                wave_match(b, types, [f.wave_match, g.wave_match])
            })?;
            let op = b.with_insert_location(anchor, |b| {
                broadcast(b, types, [f.broadcast, g.broadcast])
            })?;
            (wave, op, b.emit_make_tuple_inferred(&[f.shared, g.shared])?)
        };
        let y = if distinct {
            f.distinct
        } else {
            b.emit_make_tuple_inferred(&[f.distinct, g.distinct])?
        };
        let fused = b.emit_call(
            Some(result),
            spec,
            &[cooperate, ordinary, wave, broadcast_op, x, y].map(Some),
        )?;
        let [a, c] = split(b, fused, results, false)?;
        b.replace_uses(first, a)?;
        b.replace_uses(second, c)?;
        b.retire_siblings(&[first, second])?;
        Ok(Some(fused))
    })
}
fn block(b: &mut IrBuilder<'_>, id: InstId) -> ResultIr<()> {
    let m = b.module();
    let mut calls = Vec::new();
    for inst in m.children(id)? {
        if is_known_function(m, Builtin::saturated_cooperation, inst)? {
            calls.push(inst);
        }
    }
    for call in calls {
        inline_call_with_builder(b, call)?;
    }
    let mut previous = None;
    let mut current = b.module().children(id)?.next();
    let end = b.module().block_terminator(id)?;
    while current != end {
        let mut inst = current.ok_or(IrError::InvalidControlFlow)?;
        if is_known_function(b.module(), Builtin::saturated_cooperation_using, inst)? {
            if let Some(first) = previous
                && let Some(merged) = fuse(b, first, inst)?
            {
                inst = merged;
            }
            previous = Some(inst);
        }
        current = b.module().require(inst)?.next();
    }
    Ok(())
}
pub fn fuse_calls_to_saturated_cooperation(m: &mut IrModule) -> ResultIr<()> {
    IrBuilder::new(m).transact(|b| over_all_blocks(b, block))
}
