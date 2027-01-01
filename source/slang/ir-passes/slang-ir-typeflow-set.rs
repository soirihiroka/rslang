// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-typeflow-set.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

/// Snapshot before visiting, since a callback may rewrite the underlying set.
pub fn for_each_in_set(
    m: &mut IrModule,
    set: InstId,
    mut visit: impl FnMut(&mut IrModule, Option<InstId>) -> Result<(), IrError>,
) -> Result<(), IrError> {
    let elements = m.require(set)?.operands().collect::<Vec<_>>();
    for element in elements {
        visit(m, element)?;
    }
    Ok(())
}

fn open_optional(
    b: &mut IrBuilder<'_>,
    arg: InstId,
    source: InstId,
    dest: Option<InstId>,
) -> Result<InstId, IrError> {
    b.with_fresh_context(|b| {
        let func = b.create_func()?;
        let name = b.get_string_value(b"openOptional")?;
        b.add_decoration(func, IrOp::NameHintDecoration, &[Some(name)])?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        let entry = b.emit_block()?;
        let param = b.emit_param(Some(source))?;
        let test = b.emit_optional_has_value(param)?;
        let yes = b.emit_block()?;
        let no = b.emit_block()?;
        let after = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        b.emit_if_else(test, yes, no, after)?;

        b.set_insert_location(InsertLocation::AtEnd(yes));
        let value = b.emit_get_optional_value(param)?;
        let converted = upcast(b, value, dest)?;
        // The helper's result follows the actual conversion, including identity conversions.
        let elem = b.module().data_type(converted)?;
        let ty = b.get_type(IrOp::OptionalType, &[elem])?;
        let sig = b.get_func_type(ty, &[source], None)?;
        b.set_full_type(func, sig)?;
        let wrapped = b.emit_make_optional_value(ty, converted)?;
        b.emit_return_value(Some(wrapped))?;

        b.set_insert_location(InsertLocation::AtEnd(no));
        let none = b.emit_make_optional_none(ty)?;
        b.emit_return_value(Some(none))?;
        b.set_insert_location(InsertLocation::AtEnd(after));
        b.emit_unreachable()?;
        b.set_insert_after(arg)?;
        b.emit_call(Some(ty), func, &[Some(arg)])
    })
}

fn union_sets(m: &IrModule, ty: InstId) -> Result<(Option<InstId>, Option<InstId>), IrError> {
    let inst = m.require(ty)?;
    let tables = m.match_id_through_attributed_type(inst.checked_operand(0)?, |op| {
        op.main_op() == IrOp::WitnessTableSet
    })?;
    let types = m.match_id_through_attributed_type(inst.checked_operand(1)?, |op| {
        op.main_op() == IrOp::TypeSet
    })?;
    Ok((tables, types))
}

fn tagged(
    b: &mut IrBuilder<'_>,
    arg: InstId,
    source: InstId,
    dest: InstId,
) -> Result<InstId, IrError> {
    let (from_tables, from_types) = union_sets(b.module(), source)?;
    let from_types = from_types.ok_or(IrError::InvalidSet)?;
    let (to_tables, to_types) = union_sets(b.module(), dest)?;
    let mut tag = |op, from, to| {
        let ty = b.get_type(IrOp::SetTagType, &[from])?;
        let extracted = b.emit_inst(op, Some(ty), &[Some(arg)])?;
        let target = b.get_type(IrOp::SetTagType, &[to])?;
        upcast(b, extracted, Some(target))
    };
    let table_tag = tag(IrOp::GetTagFromTaggedUnion, from_tables, to_tables)?;
    let type_tag = tag(IrOp::GetTypeTagFromTaggedUnion, Some(from_types), to_types)?;
    let ty = if b.module().is_singleton_set(from_types)? {
        b.module().require(from_types)?.checked_operand(0)?
    } else {
        Some(b.get_type(IrOp::UntaggedUnionType, &[Some(from_types)])?)
    };
    let value = b.emit_inst(IrOp::GetValueFromTaggedUnion, ty, &[Some(arg)])?;
    let target = b.get_type(IrOp::UntaggedUnionType, &[to_types])?;
    let payload = upcast(b, value, Some(target))?;
    b.emit_inst(
        IrOp::MakeTaggedUnion,
        Some(dest),
        &[type_tag, table_tag, payload].map(Some),
    )
}

fn upcast(b: &mut IrBuilder<'_>, arg: InstId, dest: Option<InstId>) -> Result<InstId, IrError> {
    let m = b.module();
    let dest = if m
        .match_through_attributed_type(dest, |op| op.main_op() == IrOp::AttributedType)?
        .is_some()
    {
        m.unwrap_attributed_type(dest)?
    } else {
        dest
    };
    let (Some(raw), Some(dest)) = (m.data_type(arg)?, dest) else {
        return Ok(arg);
    };
    if raw == dest {
        return Ok(arg);
    }
    if m.match_through_attributed_type(Some(arg), |op| op.main_op() == IrOp::DefaultConstruct)?
        .is_some()
        && let Some(value) = b.emit_default_construct(dest, true)?
    {
        return Ok(value);
    }

    let m = b.module();
    let source =
        m.match_id_through_attributed_type(Some(raw), |op| op.main_op() != IrOp::AttributedType)?;
    let from = source.map(|id| m.require(id)).transpose()?;
    let to = m.require(dest)?;
    let op = from.map(|ty| ty.op().main_op());
    let dest_op = to.op().main_op();
    match (op, dest_op) {
        (Some(IrOp::TaggedUnionType), IrOp::TaggedUnionType) if source != Some(dest) => {
            tagged(b, arg, raw, dest)
        }
        (Some(IrOp::SetTagType), IrOp::SetTagType) => {
            b.emit_inst(IrOp::GetTagForSuperSet, Some(dest), &[Some(arg)])
        }
        (Some(IrOp::UntaggedUnionType), IrOp::UntaggedUnionType) => {
            let set = m
                .set_for_type(source.unwrap())?
                .ok_or(IrError::InvalidSet)?;
            if m.is_singleton_set(set)?
                && m.match_through_attributed_type(m.require(set)?.checked_operand(0)?, |op| {
                    op.main_op() == IrOp::NoneTypeElement
                })?
                .is_some()
            {
                return b
                    .emit_default_construct(dest, true)?
                    .ok_or(IrError::InvalidPayload);
            }
            b.emit_reinterpret(dest, arg)
        }
        (_, IrOp::UntaggedUnionType) => b.emit_pack_any_value(dest, arg),
        (Some(IrOp::ArrayType), IrOp::ArrayType) => {
            let from = from.unwrap();
            let old = from.checked_operand(0)?;
            let new = to.checked_operand(0)?;
            if old == new {
                return Ok(arg);
            }
            let count = m.int_value(from.required_operand(1)?)?;
            if count < 0 {
                return Err(IrError::InvalidPayload);
            }
            let mut values = Vec::new();
            for index in 0..count {
                let item = b.emit_get_element_constant_index(old, arg, index)?;
                values.push(Some(upcast(b, item, new)?));
            }
            b.emit_make_array(Some(dest), &values)
        }
        (Some(IrOp::TupleType), IrOp::TupleType) if source != Some(dest) => {
            let mut values = Vec::new();
            let elements = from.unwrap().operands().collect::<Vec<_>>();
            for (i, ty) in elements.into_iter().enumerate() {
                let target = b.module().require(dest)?.checked_operand(i)?;
                let item = b
                    .emit_get_tuple_element_constant_index(ty, arg, i)?
                    .ok_or(IrError::InvalidOperand)?;
                values.push(Some(upcast(b, item, target)?));
            }
            b.emit_make_tuple(Some(dest), &values)
        }
        (Some(IrOp::OptionalType), IrOp::OptionalType) => {
            let new = to.checked_operand(0)?;
            if from.unwrap().checked_operand(0)? == new {
                return Ok(arg);
            }
            open_optional(b, arg, source.unwrap(), new)
        }
        (Some(IrOp::OptionalNoneType), IrOp::OptionalType) => b.emit_make_optional_none(dest),
        _ => Ok(arg),
    }
}

/// Convert a value to a superset established by type-flow analysis.
pub fn upcast_set(
    b: &mut IrBuilder<'_>,
    arg: InstId,
    dest: impl Into<Option<InstId>>,
) -> Result<InstId, IrError> {
    b.transact(|b| upcast(b, arg, dest.into()))
}
