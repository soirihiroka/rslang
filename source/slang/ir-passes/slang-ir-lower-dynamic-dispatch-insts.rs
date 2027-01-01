// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-dynamic-dispatch-insts.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot},
    ir_any_value_marshalling::any_value_size_in_builder,
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
    ir_lower_buffer_element_type::BufferTarget,
    ir_typeflow_set::upcast_set,
    ir_util::{is_cpu_target_via_llvm, linkage_decoration, linkage_name},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

type R<T> = Result<T, IrError>;
type D<T> = Result<T, IrDiagnosticError>;
fn arg(m: &IrModule, id: InstId, index: usize) -> R<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> R<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}
fn cast(m: &IrModule, id: InstId, op: IrOp) -> R<Option<InstId>> {
    m.match_id_through_attributed_type(Some(id), |o| o == op)
}
fn pointer(m: &IrModule, id: InstId) -> R<Option<InstId>> {
    m.match_id_through_attributed_type(Some(id), |o| {
        o.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })
}
fn any(m: &IrModule, id: InstId) -> R<bool> {
    Ok(m.match_id_through_attributed_type(Some(id), |o| {
        matches!(o, IrOp::AnyValueType | IrOp::UntaggedUnionType)
    })?
    .is_some())
}
fn arguments(m: &IrModule, id: InstId) -> R<Vec<InstId>> {
    m.function_type_params(id)?
        .map(|x| x.ok_or(IrError::InvalidOperand))
        .collect()
}
enum WriteBack {
    Pack,
    Upcast,
}
struct CopyOut {
    dest: InstId,
    temp: InstId,
    kind: WriteBack,
}
fn unpack(
    b: &mut IrBuilder<'_>,
    param: InstId,
    value: InstId,
    after: &mut Vec<CopyOut>,
) -> R<InstId> {
    let m = b.module();
    let actual = data(m, value)?;
    let ptr = pointer(m, param)?;
    let concrete = match ptr {
        Some(p) => arg(m, p, 0)?,
        None => param,
    };
    let stored = match pointer(m, actual)? {
        Some(p) => arg(m, p, 0)?,
        None => actual,
    };
    let kind = if !any(m, concrete)? && any(m, stored)? {
        let Some(p) = ptr else {
            return b.emit_unpack_any_value(concrete, value);
        };
        let copy_in = m.require(p)?.op() == IrOp::BorrowInOutParamType;
        let temp = b.emit_var(concrete, None)?;
        if copy_in {
            let original = b.emit_load(value)?;
            let converted = b.emit_unpack_any_value(concrete, original)?;
            b.emit_store(temp, converted)?;
        }
        after.push(CopyOut {
            dest: value,
            temp,
            kind: WriteBack::Pack,
        });
        return Ok(temp);
    } else if concrete != stored
        && cast(m, concrete, IrOp::TaggedUnionType)?.is_some()
        && cast(m, stored, IrOp::TaggedUnionType)?.is_some()
    {
        assert!(
            cast(m, param, IrOp::OutParamType)?.is_some(),
            "unexpected tagged union upcast for a non-out parameter"
        );
        WriteBack::Upcast
    } else {
        return Ok(value);
    };
    let temp = b.emit_var(concrete, None)?;
    after.push(CopyOut {
        dest: value,
        temp,
        kind,
    });
    Ok(temp)
}
fn wrapper(
    b: &mut IrBuilder<'_>,
    callee: InstId,
    effective: InstId,
    requirement: InstId,
    inline: bool,
) -> R<InstId> {
    b.set_insert_location(InsertLocation::Before(callee));
    let func = b.create_func()?;
    b.set_full_type(func, requirement)?;
    let m = b.module();
    if let Some(target) = cast(m, callee, IrOp::Func)? {
        let name = match linkage_decoration(m, target)? {
            Some(d) => Some(linkage_name(m, d)?),
            None => m.name_hint(target)?,
        };
        if let Some(name) = name {
            let mut name = name.to_vec();
            name.extend_from_slice(b"_wtwrapper");
            let text = b.get_string_value(&name)?;
            b.add_decoration(func, IrOp::NameHintDecoration, &[Some(text)])?;
        }
    }
    if inline {
        b.add_decoration(func, IrOp::ForceInlineDecoration, &[])?;
    }
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block()?;
    let mut params = Vec::new();
    for ty in arguments(b.module(), requirement)? {
        params.push(b.emit_param(Some(ty))?);
    }
    let types = arguments(b.module(), effective)?;
    assert_eq!(params.len(), types.len());
    let mut after = Vec::new();
    let mut values = Vec::new();
    for (ty, value) in types.into_iter().zip(params) {
        values.push(Some(unpack(b, ty, value, &mut after)?));
    }
    let result = arg(b.module(), effective, 0)?;
    let call = b.emit_call(Some(result), callee, &values)?;
    for item in after {
        // Detection unwraps attributed pointers. Writeback uses the raw cast receiver.
        let dest_type = arg(b.module(), data(b.module(), item.dest)?, 0)?;
        let value = b.emit_load(item.temp)?;
        let packed = match item.kind {
            WriteBack::Pack => b.emit_pack_any_value(dest_type, value)?,
            WriteBack::Upcast => upcast_set(b, value, dest_type)?,
        };
        b.emit_store(item.dest, packed)?;
    }
    let m = b.module();
    let source = data(m, call)?;
    let dest = arg(m, requirement, 0)?;
    if !any(m, source)? && any(m, dest)? {
        let value = b.emit_pack_any_value(dest, call)?;
        b.emit_return_value(Some(value))?;
    } else if source != dest {
        let value = upcast_set(b, call, dest)?;
        b.emit_return_value(Some(value))?;
    } else if m.require(source)?.op() == IrOp::VoidType {
        b.emit_return()?;
    } else {
        b.emit_return_value(Some(call))?;
    }
    Ok(func)
}

fn finish_switch(
    b: &mut IrBuilder<'_>,
    entry: InstId,
    param: InstId,
    default: InstId,
    cases: &[Option<InstId>],
) -> R<()> {
    let exit = b.emit_block()?;
    b.emit_unreachable()?;
    b.set_insert_location(InsertLocation::AtEnd(entry));
    b.emit_switch(param, exit, default, cases)?;
    Ok(())
}

/// The first argument is the tag. Each mapping associates a tag with its callee and effective signature.
pub fn create_dispatch_func(
    m: &mut IrModule,
    signature: InstId,
    mapping: &IndexMap<InstId, (InstId, InstId)>,
    target: Option<BufferTarget<'_>>,
) -> R<InstId> {
    let inline = target.is_some_and(|t| !is_cpu_target_via_llvm(t.layout.target, t.emit_llvm()));
    IrBuilder::new(m).transact(|b| {
        let types = arguments(b.module(), signature)?;
        let inner = types.get(1..).ok_or(IrError::InvalidOperand)?;
        let result = arg(b.module(), signature, 0)?;
        let void = b.module().require(result)?.op() == IrOp::VoidType;
        let requirement = b.get_func_type(result, inner, None)?;
        let func = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.set_full_type(func, signature)?;
        if inline {
            b.add_decoration(func, IrOp::ForceInlineDecoration, &[])?;
        }
        let entry = b.emit_block()?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let tag = b.emit_param(Some(uint))?;
        let mut params = Vec::new();
        for &ty in inner {
            params.push(Some(b.emit_param(Some(ty))?));
        }
        let default = b.emit_block()?;
        if void {
            b.emit_return()?;
        } else {
            let value = b.emit_default_construct(result, true)?;
            b.emit_return_value(value)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let mut cases = Vec::new();
        for (&value, &(callee, ty)) in mapping {
            let thunk = b.with_fresh_context(|b| wrapper(b, callee, ty, requirement, inline))?;
            let block = b.emit_block()?;
            let call = b.emit_call(Some(result), thunk, &params)?;
            if void {
                b.emit_return()?;
            } else {
                b.emit_return_value(Some(call))?;
            }
            cases.extend([Some(value), Some(block)]);
        }
        finish_switch(b, entry, tag, default, &cases)?;
        Ok(func)
    })
}
fn integer_mapping(
    b: &mut IrBuilder<'_>,
    mapping: &IndexMap<u64, u64>,
    otherwise: u64,
) -> R<InstId> {
    b.with_fresh_context(|b| {
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let ty = b.get_func_type(uint, &[uint], None)?;
        let func = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.set_full_type(func, ty)?;
        let entry = b.emit_block()?;
        let param = b.emit_param(Some(uint))?;
        let default = b.emit_block()?;
        let value = b.get_int_value(uint, otherwise as i64)?;
        b.emit_return_value(Some(value))?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let mut cases = Vec::new();
        for (&from, &to) in mapping {
            let block = b.emit_block()?;
            let value = b.get_int_value(uint, to as i64)?;
            b.emit_return_value(Some(value))?;
            cases.extend([Some(b.get_int_value(uint, from as i64)?), Some(block)]);
        }
        finish_switch(b, entry, param, default, &cases)?;
        Ok(func)
    })
}
fn replace(b: &mut IrBuilder<'_>, id: InstId, value: InstId) -> R<()> {
    b.replace_uses(id, value)?;
    erase(b, id)
}
fn collect(m: &IrModule, filter: impl Fn(IrOp) -> bool) -> R<Vec<InstId>> {
    let mut list = Vec::new();
    m.visit_children_preorder(m.root(), |id| -> R<()> {
        if filter(m.require(id)?.op()) {
            list.push(id);
        }
        Ok(())
    })?;
    Ok(list)
}
fn elements(m: &IrModule, set: InstId) -> R<Vec<InstId>> {
    m.require(set)?
        .operands()
        .map(|x| x.ok_or(IrError::InvalidSet))
        .collect()
}
pub fn lower_tag_insts(m: &mut IrModule, _sink: &mut DiagnosticSink) -> R<()> {
    let list = collect(m, |op| {
        matches!(
            op,
            IrOp::GetTagForSuperSet
                | IrOp::GetTagForSubSet
                | IrOp::GetTagForMappedSet
                | IrOp::GetTagOfElementInSet
        )
    })?;
    for id in list {
        let Some(inst) = m.inst(id) else { continue };
        let op = inst.op();
        let input = inst.required_operand(0)?;
        let ty = data(m, id)?;
        let mut mapping = IndexMap::new();
        let mut literal = None;
        if op == IrOp::GetTagForMappedSet {
            let key = arg(m, id, 1)?;
            let src = arg(m, data(m, input)?, 0)?;
            let dest = arg(m, ty, 0)?;
            let allowed = elements(m, dest)?.into_iter().collect::<HashSet<_>>();
            for table in elements(m, src)? {
                let element = crate::ir_util::find_witness_table_entry(m, table, Some(key))?
                    .ok_or(IrError::InvalidSet)?;
                assert!(
                    allowed.contains(&element),
                    "mapped element missing from destination set"
                );
                let out = m.unique_id(element)?;
                mapping.insert(u64::from(m.unique_id(table)?), u64::from(out));
            }
        } else if op == IrOp::GetTagOfElementInSet {
            literal = Some(m.unique_id(input)?);
        }
        IrBuilder::new(m).transact(|b| {
            b.set_insert_after(id)?;
            let result = if let Some(value) = literal {
                b.get_int_value(ty, i64::from(value))?
            } else if op == IrOp::GetTagForMappedSet {
                let func = integer_mapping(b, &mapping, 0)?;
                b.emit_call(Some(ty), func, &[Some(input)])?
            } else {
                b.emit_cast(ty, input, true)?
                    .ok_or(IrError::InvalidPayload)?
            };
            replace(b, id, result)
        })?;
    }
    Ok(())
}

fn single_payload(m: &IrModule, set: InstId) -> R<Option<InstId>> {
    let mut payload = None;
    for element in elements(m, set)? {
        if cast(m, element, IrOp::NoneTypeElement)?.is_some() {
            continue;
        }
        let ty = m
            .match_id_through_attributed_type(Some(element), crate::ir::is_ir_type_op)?
            .ok_or(IrError::InvalidSet)?;
        if payload.replace(ty).is_some() {
            return Ok(None);
        }
    }
    Ok(payload)
}
fn unmarshalable(m: &IrModule, ty: InstId) -> R<bool> {
    let mut pending = vec![ty];
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        let base = m
            .get_resolved_inst_for_decorations(Some(ty), false)?
            .ok_or(IrError::InvalidPayload)?;
        if m.find_decoration(base, IrOp::NonCopyableTypeDecoration)?
            .is_some()
        {
            return Ok(true);
        }
        match m.require(ty)?.op() {
            IrOp::AtomicType | IrOp::UnsizedArrayType => return Ok(true),
            IrOp::StructType => {
                for field in crate::ir_util::struct_fields(m, ty)? {
                    pending.push(field?.1.ok_or(IrError::InvalidPayload)?);
                }
            }
            IrOp::ArrayType | IrOp::VectorType | IrOp::MatrixType => pending.push(arg(m, ty, 0)?),
            IrOp::TupleType => pending.extend(elements(m, ty)?),
            _ => {}
        }
    }
    Ok(false)
}
fn storable(b: &mut IrBuilder<'_>, ty: InstId, target: LayoutTarget) -> R<bool> {
    use crate::{
        ir::TypeLayoutRuleName,
        ir_layout::{LayoutError, TypeLayoutRules, layout_in_builder, resources_are_bindless},
        legalize_types::is_opaque_type,
    };
    if !resources_are_bindless(target.target) && is_opaque_type(b.module(), ty)?.is_some() {
        return Ok(false);
    }
    let natural = TypeLayoutRules::get(TypeLayoutRuleName::Natural).unwrap();
    match layout_in_builder(b, target, natural, ty) {
        Ok(_) => Ok(!unmarshalable(b.module(), ty)?),
        Err(LayoutError::Ir(e)) => Err(e),
        Err(_) => Ok(false),
    }
}
fn direct_payload(b: &mut IrBuilder<'_>, union: InstId, payload: InstId) -> R<()> {
    let m = b.module();
    let mut packs = Vec::new();
    for edge in m.uses(union)? {
        if let Some(pack) = cast(m, edge.user, IrOp::PackAnyValue)?
            && data(m, pack)? == union
        {
            packs.push(pack)
        }
    }
    b.replace_uses(union, payload)?;
    for pack in packs {
        let m = b.module();
        let mut storage = data(m, arg(m, pack, 0)?)?;
        if let Some(inner) = cast(m, storage, IrOp::UntaggedUnionType)?
            && let Some(ty) = single_payload(m, arg(m, inner, 0)?)?
        {
            storage = ty;
        }
        if storage != payload {
            b.with_fresh_context(|b| {
                b.set_insert_location(InsertLocation::Before(pack));
                let value = b
                    .emit_default_construct(payload, true)?
                    .ok_or(IrError::InvalidPayload)?;
                replace(b, pack, value)
            })?;
        }
    }
    Ok(())
}
fn union_payloads(m: &IrModule, set: InstId) -> R<indexmap::IndexSet<InstId>> {
    let mut types = indexmap::IndexSet::new();
    for id in elements(m, set)? {
        if let Some(ty) = m.match_id_through_attributed_type(Some(id), crate::ir::is_ir_type_op)? {
            types.insert(ty);
        } else if cast(m, id, IrOp::NoneTypeElement)?.is_none() {
            return Err(IrError::InvalidSet);
        }
    }
    Ok(types)
}
fn lower_storage(
    b: &mut IrBuilder<'_>,
    union: InstId,
    target: LayoutTarget,
    sink: &mut Option<&mut DiagnosticSink>,
    force: bool,
) -> D<bool> {
    let m = b.module();

    let set = arg(m, union, 0)?;
    if let Some(payload) = single_payload(m, set)? {
        direct_payload(b, union, payload)?;
        return Ok(true);
    }
    let types = union_payloads(m, set)?;
    if !force {
        for &ty in &types {
            if any_value_size_in_builder(b, ty, target)? < 0 {
                return Ok(false);
            }
        }
    }
    let mut size = 0;
    for ty in types {
        size = size.max(any_value_size_in_builder(b, ty, target)?);
        if let Some(sink) = sink.as_deref_mut()
            && !storable(b, ty, target)?
        {
            let subject = b.module().diagnostic_subject(ty)?;
            emit_generated(
                sink,
                b"typeCannotBePackedIntoAnyValue",
                &[
                    ("type", Value::IrInst(&subject)),
                    (
                        "location",
                        Value::Location(b.module().require(ty)?.source_loc),
                    ),
                ],
            )?;
        }
    }
    let storage = b.get_any_value_type(size)?;
    b.replace_uses(union, storage)?;
    Ok(true)
}

pub fn lower_untagged_union_types(
    m: &mut IrModule,
    target: LayoutTarget,
    mut sink: Option<&mut DiagnosticSink>,
) -> D<()> {
    let mut pending = collect(m, |op| op == IrOp::UntaggedUnionType)?;
    IrBuilder::new(m).transact_result(|b| {
        // Inner unions can make enclosing payload layouts computable on the next traversal.
        let mut force = false;
        while !pending.is_empty() {
            let mut progress = false;
            let mut blocked = Vec::new();
            for id in pending {
                if b.module().inst(id).is_none() || !b.module().inst_has_uses(id)? {
                    continue;
                }
                if lower_storage(b, id, target, &mut sink, force)? {
                    progress = true;
                } else {
                    blocked.push(id)
                }
            }
            pending = blocked;
            force = !progress;
        }
        let none = b.get_type(IrOp::NoneTypeElement, &[])?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        replace(b, none, void)?;
        Ok(())
    })
}

#[derive(Default)]
struct SequentialMaps {
    objects: HashMap<Vec<u8>, u32>,
    next: HashMap<Vec<u8>, u32>,
}
/// Share this linkage state across modules in the same compilation session.
#[derive(Default)]
pub struct SequentialIds(Mutex<SequentialMaps>);
fn sequential(m: &IrModule, table: InstId) -> R<Option<u64>> {
    m.find_decoration(table, IrOp::SequentialIDDecoration)?
        .map(|d| Ok(m.int_value(arg(m, d, 0)?)? as u64))
        .transpose()
}
fn ensure_ids(m: &mut IrModule, linkage: &SequentialIds) -> R<()> {
    use std::sync::atomic::{AtomicI32, Ordering};
    static NEXT: AtomicI32 = AtomicI32::new(0);
    let mut reserved: HashMap<InstId, HashSet<u64>> = HashMap::new();
    let mut pending = Vec::new();
    for id in m.children(m.root())? {
        let Some(table) = cast(m, id, IrOp::WitnessTable)? else {
            continue;
        };
        let ty = data(m, table)?;
        let interface = m.require(ty)?.checked_operand(0)?;
        if let Some(seq) = sequential(m, table)? {
            if let Some(interface) = interface {
                reserved.entry(interface).or_default().insert(seq);
            }
        } else if m.require(id)?.op() == IrOp::WitnessTable {
            pending.push((table, ty, interface));
        }
    }
    for (table, ty, interface) in pending {
        let name = linkage_decoration(m, table)?;
        if name.is_none() && cast(m, ty, IrOp::WitnessTableType)?.is_some() {
            let Some(interface) = interface else { continue };
            if m.find_decoration(interface, IrOp::SpecializeDecoration)?
                .is_some()
            {
                continue;
            }
        }
        let seq = {
            let mut maps = linkage.0.lock().expect("sequential ID allocator poisoned");
            let key = if let Some(name) = name {
                linkage_name(m, name)?.to_vec()
            } else {
                let mut key = m.name_hint(table)?.unwrap_or_default().to_vec();
                let unique = NEXT.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                key.extend(format!("_generated_witness_uuid_{unique}").bytes());
                key
            };
            if let Some(&id) = maps.objects.get(&key) {
                id
            } else {
                let seq = if let Some(interface) = interface
                    && cast(m, interface, IrOp::InterfaceType)?.is_some()
                {
                    let d = linkage_decoration(m, interface)?.ok_or(IrError::InvalidPayload)?;
                    let next = maps.next.entry(linkage_name(m, d)?.to_vec()).or_default();
                    if let Some(explicit) = reserved.get(&interface) {
                        while explicit.contains(&u64::from(*next)) {
                            *next = next.wrapping_add(1);
                        }
                    }
                    let id = *next;
                    *next = next.wrapping_add(1);
                    id
                } else {
                    u32::MAX
                };
                maps.objects.insert(key, seq);
                seq
            }
        };
        IrBuilder::new(m).transact(|b| {
            b.set_insert_location(InsertLocation::Before(table));
            let uint = b.get_type(IrOp::UIntType, &[])?;
            let value = b.get_int_value(uint, i64::from(seq))?;
            b.add_decoration(table, IrOp::SequentialIDDecoration, &[Some(value)])?;
            Ok(())
        })?;
    }
    Ok(())
}
fn duplicate(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    id: InstId,
    a: InstId,
    b: InstId,
    seq: u64,
) -> D<()> {
    let mut first = Vec::new();
    let mut second = Vec::new();
    let mut interface = Vec::new();
    m.append_diagnostic_arg(m.require(a)?.checked_operand(0)?, &mut first)?;
    m.append_diagnostic_arg(m.require(b)?.checked_operand(0)?, &mut second)?;
    m.append_diagnostic_arg(m.require(id)?.checked_operand(0)?, &mut interface)?;
    emit_generated(
        sink,
        b"duplicateTypeConformanceSequentialId",
        &[
            ("id", Value::Integer(seq as i64)),
            ("firstType", Value::Bytes(&first)),
            ("secondType", Value::Bytes(&second)),
            ("interfaceType", Value::Bytes(&interface)),
            ("location", Value::Location(m.require(id)?.source_loc)),
        ],
    )?;
    Ok(())
}
pub fn lower_sequential_id_tag_casts(
    m: &mut IrModule,
    linkage: &SequentialIds,
    sink: &mut DiagnosticSink,
) -> D<()> {
    ensure_ids(m, linkage)?;
    for op in [IrOp::GetTagFromSequentialID, IrOp::GetSequentialIDFromTag] {
        let to_tag = op == IrOp::GetTagFromSequentialID;
        for id in collect(m, |o| o == op)? {
            let input = arg(m, id, 1)?;
            let ty = data(m, id)?;
            let tag = if to_tag { ty } else { data(m, input)? };
            let set = arg(m, tag, 0)?;
            let mut first = HashMap::new();
            let mut mapping = IndexMap::new();
            for table in elements(m, set)? {
                let unique = u64::from(m.unique_id(table)?);
                let Some(seq) = sequential(m, table)? else {
                    continue;
                };
                if to_tag {
                    if let Some(&previous) = first.get(&seq) {
                        duplicate(m, sink, id, previous, table, seq)?;
                        continue;
                    }
                    first.insert(seq, table);
                    mapping.insert(seq, unique);
                } else {
                    mapping.insert(unique, seq);
                }
            }
            let default = if to_tag {
                let max = mapping.keys().copied().max().unwrap_or(0);
                *mapping.entry(max).or_insert(0)
            } else {
                0
            };
            IrBuilder::new(m).transact(|b| {
                b.set_insert_after(id)?;
                let func = integer_mapping(b, &mapping, default)?;
                let call = b.emit_call(Some(ty), func, &[Some(input)])?;
                replace(b, id, call)
            })?;
        }
    }
    Ok(())
}
pub fn lower_tag_types(m: &mut IrModule) -> R<()> {
    let list = collect(m, |op| op == IrOp::SetTagType)?;
    IrBuilder::new(m).transact(|b| {
        for ty in list {
            let uint = b.get_type(IrOp::UIntType, &[])?;
            b.replace_uses(ty, uint)?;
        }
        Ok(())
    })
}

fn point_type(m: &IrModule, ty: InstId) -> R<InstId> {
    let id = m
        .match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                || op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
        })?
        .ok_or(IrError::InvalidPayload)?;
    arg(m, id, 0)
}
fn com_witness(m: &IrModule, ty: InstId) -> R<bool> {
    let Some(base) = m.match_id_through_attributed_type(Some(ty), |op| {
        op.is_in(
            IrOp::FirstWitnessTableTypeBase,
            IrOp::LastWitnessTableTypeBase,
        )
    })?
    else {
        return Ok(false);
    };
    crate::ir_util::is_com_interface_type(m, m.require(base)?.checked_operand(0)?)
}
pub fn is_effectively_com_ptr_type(m: &IrModule, ty: Option<InstId>) -> R<bool> {
    let Some(ty) = ty else { return Ok(false) };
    if m.find_decoration(ty, IrOp::ComInterfaceDecoration)?
        .is_some()
        || m.require(ty)?.op() == IrOp::ComPtrType
        || com_witness(m, ty)?
    {
        return Ok(true);
    }
    if let Some(ptr) = cast(m, ty, IrOp::NativePtrType)? {
        return Ok(m
            .find_decoration(arg(m, ptr, 0)?, IrOp::ComInterfaceDecoration)?
            .is_some());
    }
    Ok(false)
}
fn tuple_element(b: &mut IrBuilder<'_>, tuple: InstId, value: InstId, index: usize) -> R<InstId> {
    let ty = arg(b.module(), tuple, index)?;
    b.emit_get_tuple_element_constant_index(Some(ty), value, index)?
        .ok_or(IrError::InvalidOperand)
}
fn payload(b: &mut IrBuilder<'_>, value: InstId, ty: InstId) -> R<InstId> {
    let dynamic = b.emit_extract_existential_type(value)?;
    let raw = b.emit_extract_existential_value(dynamic, value)?;
    b.emit_reinterpret(ty, raw)
}
fn to_tagged(b: &mut IrBuilder<'_>, value: InstId, interface: InstId, target: InstId) -> R<InstId> {
    let Some(tuple) = cast(b.module(), target, IrOp::TupleType)? else {
        return payload(b, value, target);
    };
    let witness = b.emit_extract_existential_witness_table(value)?;
    let seq = b.emit_get_sequential_id(witness)?;
    let tag_type = arg(b.module(), tuple, 0)?;
    let tag = b.emit_inst(
        IrOp::GetTagFromSequentialID,
        Some(tag_type),
        &[Some(interface), Some(seq)],
    )?;
    let ty = arg(b.module(), tuple, 1)?;
    let raw = payload(b, value, ty)?;
    b.emit_make_tuple_inferred(&[tag, raw])
}
fn to_interface(
    b: &mut IrBuilder<'_>,
    value: InstId,
    interface: InstId,
    target: InstId,
    tables: InstId,
) -> R<InstId> {
    let (seq, raw) = if let Some(tuple) = cast(b.module(), target, IrOp::TupleType)? {
        let tag = tuple_element(b, tuple, value, 0)?;
        let raw = tuple_element(b, tuple, value, 1)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let seq = b.emit_inst(
            IrOp::GetSequentialIDFromTag,
            Some(uint),
            &[Some(interface), Some(tag)],
        )?;
        (seq, raw)
    } else {
        assert!(b.module().is_singleton_set(tables)?);
        let table = arg(b.module(), tables, 0)?;
        (b.emit_get_sequential_id(table)?, value)
    };
    b.emit_inst(
        IrOp::CreateExistentialObject,
        Some(interface),
        &[Some(seq), Some(raw)],
    )
}
fn rewrite_arg(b: &mut IrBuilder<'_>, user: InstId, slot: u32, value: InstId) -> R<()> {
    b.replace_operand(
        UseId {
            user,
            slot: UseSlot::Operand(slot),
        },
        Some(value),
    )?;
    Ok(())
}
fn erase(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let mut dead = Vec::new();
    b.detach_dead_subtree(id, &mut dead)?;
    b.retire_deferred(dead)
}
fn cast_pointer(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let m = b.module();
    let ptr = arg(m, id, 0)?;
    let tables = arg(m, id, 1)?;
    let target = point_type(m, data(m, id)?)?;
    b.traverse_uses(id, |b, edge| {
        let user = edge.user;
        let m = b.module();
        let op = m.require(user)?.op();
        let base = data(m, ptr)?;
        let elem = if matches!(
            op,
            IrOp::StructuredBufferLoad | IrOp::RWStructuredBufferLoad
        ) {
            arg(m, base, 0)?
        } else {
            point_type(m, base)?
        };
        let interface = cast(m, elem, IrOp::InterfaceType)?.ok_or(IrError::InvalidPayload)?;
        match op {
            IrOp::Load | IrOp::StructuredBufferLoad | IrOp::RWStructuredBufferLoad => {
                b.set_insert_after(user)?;
                rewrite_arg(b, user, 0, ptr)?;
                b.replace_operand(
                    UseId {
                        user,
                        slot: UseSlot::FullType,
                    },
                    Some(interface),
                )?;
                let old = b.module().uses(user)?.collect::<Vec<_>>();
                let value = to_tagged(b, user, interface, target)?;
                for edge in old {
                    b.replace_operand(edge, Some(value))?;
                }
            }
            IrOp::Store => {
                let input = arg(m, user, 1)?;
                b.set_insert_location(InsertLocation::Before(user));
                let value = to_interface(b, input, interface, target, tables)?;
                rewrite_arg(b, user, 0, ptr)?;
                rewrite_arg(b, user, 1, value)?;
            }
            _ => return Err(IrError::InvalidInstruction),
        }
        Ok(())
    })?;
    assert!(!b.module().inst_has_uses(id)?);
    erase(b, id)
}
fn tagged_type(b: &mut IrBuilder<'_>, id: InstId) -> R<InstId> {
    b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
    let set = arg(b.module(), id, 1)?;
    let storage = b.get_type(IrOp::UntaggedUnionType, &[Some(set)])?;
    let m = b.module();
    if m.is_singleton_set_type(id)? {
        let ty = arg(m, set, 0)?;
        if cast(m, ty, IrOp::NoneTypeElement)?.is_some() {
            return b.with_fresh_context(|b| b.create_struct_type());
        }
        return Ok(ty);
    }
    let tables = arg(m, id, 0)?;
    let tag = b.get_type(IrOp::SetTagType, &[Some(tables)])?;
    b.get_type(IrOp::TupleType, &[Some(tag), Some(storage)])
}
fn tagged_inst(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let op = b.module().require(id)?.op();
    if op == IrOp::CastInterfaceToTaggedUnionPtr {
        return cast_pointer(b, id);
    }
    b.set_insert_after(id)?;
    let m = b.module();
    let ty = data(m, id)?;
    let result = match op {
        IrOp::GetValueFromTaggedUnion => {
            let input = arg(m, id, 0)?;
            if let Some(tuple) = cast(m, data(m, input)?, IrOp::TupleType)? {
                tuple_element(b, tuple, input, 1)?
            } else {
                input
            }
        }
        IrOp::GetTagFromTaggedUnion | IrOp::GetTypeTagFromTaggedUnion => {
            let tag = cast(m, ty, IrOp::SetTagType)?.ok_or(IrError::InvalidSet)?;
            if m.is_singleton_set_type(tag)? {
                let set = arg(m, tag, 0)?;
                let item = arg(m, set, 0)?;
                b.emit_inst(
                    IrOp::GetTagOfElementInSet,
                    Some(ty),
                    &[Some(item), Some(set)],
                )?
            } else if op == IrOp::GetTypeTagFromTaggedUnion {
                // This branch leaves the type-tag instruction in the module.
                let poison = b.get_poison(ty)?;
                return b.replace_uses(id, poison);
            } else {
                let input = arg(m, id, 0)?;
                let tuple =
                    cast(m, data(m, input)?, IrOp::TupleType)?.ok_or(IrError::InvalidPayload)?;
                tuple_element(b, tuple, input, 0)?
            }
        }
        IrOp::MakeTaggedUnion => {
            let raw = arg(m, id, 2)?;
            if let Some(tuple) = cast(m, ty, IrOp::TupleType)? {
                let set = arg(m, arg(m, tuple, 0)?, 0)?;
                assert!(!m.is_unbounded_set(set)?);
                let tag = arg(m, id, 1)?;
                b.emit_make_tuple(Some(ty), &[Some(tag), Some(raw)])?
            } else if data(m, raw)? != ty {
                b.emit_reinterpret(ty, raw)?
            } else {
                raw
            }
        }
        _ => unreachable!(),
    };
    replace(b, id, result)
}
pub fn lower_tagged_union_types(m: &mut IrModule, _sink: &mut DiagnosticSink) -> R<bool> {
    IrBuilder::new(m).transact(|b| {
        for id in collect(b.module(), |op| op == IrOp::TaggedUnionType)? {
            if b.module().inst(id).is_none() {
                continue;
            }
            let ty = b.with_fresh_context(|b| tagged_type(b, id))?;
            replace(b, id, ty)?;
        }
        let mut changed = false;
        for id in collect(b.module(), |op| {
            matches!(
                op,
                IrOp::GetTagFromTaggedUnion
                    | IrOp::GetTypeTagFromTaggedUnion
                    | IrOp::GetValueFromTaggedUnion
                    | IrOp::MakeTaggedUnion
                    | IrOp::CastInterfaceToTaggedUnionPtr
            )
        })? {
            if b.module().inst(id).is_none() {
                continue;
            }
            b.with_fresh_context(|b| tagged_inst(b, id))?;
            changed = true;
        }
        Ok(changed)
    })
}

fn is_types(b: &mut IrBuilder<'_>) -> R<()> {
    for id in collect(b.module(), |op| op == IrOp::IsType)? {
        let m = b.module();
        let value = arg(m, id, 1)?;
        if com_witness(m, data(m, value)?)? {
            continue;
        }
        let target = arg(m, id, 3)?;
        b.set_insert_location(InsertLocation::Before(id));
        let right = b.emit_get_sequential_id(target)?;
        let left = b.emit_get_sequential_id(value)?;
        let test = b.emit_eql(left, right)?;
        replace(b, id, test)?;
    }
    Ok(())
}
pub fn lower_is_type_insts(m: &mut IrModule) -> R<()> {
    IrBuilder::new(m).transact(is_types)
}
fn handle_type(b: &mut IrBuilder<'_>) -> R<InstId> {
    let count = b.get_default_int_value(2)?;
    let uint = b.get_type(IrOp::UIntType, &[])?;
    b.get_type(IrOp::VectorType, &[Some(uint), Some(count)])
}
fn make_handle(b: &mut IrBuilder<'_>, id: InstId) -> R<InstId> {
    let uint = b.get_type(IrOp::UIntType, &[])?;
    let zero = b.get_int_value(uint, 0)?;
    let ty = handle_type(b)?;
    b.emit_make_vector(Some(ty), &[Some(id), Some(zero)])
}
fn handles(b: &mut IrBuilder<'_>) -> R<()> {
    let mut remove = Vec::new();
    let globals = b.module().children(b.module().root())?.collect::<Vec<_>>();
    for id in globals {
        let m = b.module();
        let Some(inst) = m.inst(id) else { continue };
        match inst.op() {
            IrOp::WitnessTableIDType if !com_witness(m, id)? => {}
            IrOp::RTTIHandleType => {}
            _ => continue,
        }
        b.set_insert_location(InsertLocation::Before(id));
        let ty = handle_type(b)?;
        b.replace_uses(id, ty)?;
        remove.push(id);
    }
    for id in remove {
        erase(b, id)?;
    }
    Ok(())
}
fn interface_type(b: &mut IrBuilder<'_>, id: InstId) -> R<InstId> {
    let m = b.module();
    if crate::ir_util::is_com_interface_type(m, Some(id))? {
        return Ok(id);
    }
    if m.is_builtin(id)? {
        return b.get_default_int_value(0);
    }
    let size = if m
        .find_decoration(id, IrOp::AnyValueSizeDecoration)?
        .is_some()
    {
        crate::ir_util::get_interface_any_value_size(m, id)?
    } else {
        0
    };
    let storage = b.get_any_value_type(size)?;
    let witness = b.get_type(IrOp::WitnessTableIDType, &[Some(id)])?;
    let rtti = b.get_type(IrOp::RTTIHandleType, &[])?;
    b.get_type(IrOp::TupleType, &[rtti, witness, storage].map(Some))
}
fn bound_type(b: &mut IrBuilder<'_>, id: InstId, target: LayoutTarget) -> R<InstId> {
    use crate::{
        ir::TypeLayoutRuleName,
        ir_layout::{LayoutError, TypeLayoutRules, layout_in_builder},
    };
    let m = b.module();
    let payload = arg(m, id, 1)?;
    let table = arg(m, id, 2)?;
    let conformance = m.require(data(m, table)?)?.checked_operand(0)?;
    let interface = arg(m, id, 0)?;
    let witness = b.get_type(IrOp::WitnessTableIDType, &[conformance])?;
    let rtti = b.get_type(IrOp::RTTIHandleType, &[])?;
    let size = crate::ir_util::get_interface_any_value_size(b.module(), interface)?;
    let storage = b.get_any_value_type(size)?;
    let natural = TypeLayoutRules::get(TypeLayoutRuleName::Natural).unwrap();
    match layout_in_builder(b, target, natural, payload) {
        Ok(layout) if layout.size <= size => {
            b.get_type(IrOp::TupleType, &[rtti, witness, storage].map(Some))
        }
        Err(LayoutError::Ir(e)) => Err(e),
        _ => {
            let ptr = b.get_type(IrOp::PseudoPtrType, &[Some(payload)])?;
            b.get_type(IrOp::TupleType, &[rtti, witness, ptr, storage].map(Some))
        }
    }
}
fn interfaces(b: &mut IrBuilder<'_>, target: LayoutTarget) -> R<()> {
    for op in [IrOp::InterfaceType, IrOp::BoundInterfaceType] {
        for id in collect(b.module(), |o| o == op)? {
            if b.module().inst(id).is_none() {
                continue;
            }
            b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
            let lowered = b.with_fresh_context(|b| {
                if op == IrOp::InterfaceType {
                    interface_type(b, id)
                } else {
                    bound_type(b, id, target)
                }
            })?;
            if lowered == id {
                continue;
            }
            b.traverse_uses(id, |b, edge| {
                if !matches!(
                    b.module().require(edge.user)?.op(),
                    IrOp::WitnessTableIDType
                        | IrOp::WitnessTableType
                        | IrOp::RTTIPointerType
                        | IrOp::RTTIHandleType
                        | IrOp::ComPtrType
                        | IrOp::NativePtrType
                ) {
                    b.replace_operand(edge, Some(lowered))?;
                }
                Ok(())
            })?;
        }
    }
    b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
    let dummy = b.get_default_int_value(0)?;
    for id in collect(b.module(), |op| op == IrOp::InterfaceType)? {
        if !crate::ir_util::is_com_interface_type(b.module(), Some(id))? {
            replace(b, id, dummy)?;
        }
    }
    Ok(())
}
fn existential(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    b.set_insert_after(id)?;
    let m = b.module();
    let op = m.require(id)?.op();
    let value = arg(m, id, 0)?;
    let result = if op == IrOp::CreateExistentialObject {
        let raw = arg(m, id, 1)?;
        let ty = data(m, id)?;
        let tuple = cast(m, ty, IrOp::TupleType)?.ok_or(IrError::InvalidPayload)?;
        let storage = arg(m, tuple, 2)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let zero = b.get_int_value(uint, 0)?;
        let rtti = make_handle(b, zero)?;
        let table = make_handle(b, value)?;
        let packed = b.emit_pack_any_value(storage, raw)?;
        b.emit_make_tuple(Some(ty), &[rtti, table, packed].map(Some))?
    } else {
        let ty = data(m, value)?;
        if let Some(tuple) = cast(m, ty, IrOp::TupleType)? {
            let index = match op {
                IrOp::ExtractExistentialType => 0,
                IrOp::ExtractExistentialWitnessTable => 1,
                _ => 2,
            };
            let element = tuple_element(b, tuple, value, index)?;
            if op == IrOp::GetValueFromBoundInterface
                && cast(b.module(), arg(b.module(), tuple, 2)?, IrOp::PseudoPtrType)?.is_none()
            {
                b.emit_unpack_any_value(data(b.module(), id)?, element)?
            } else {
                element
            }
        } else if is_effectively_com_ptr_type(m, Some(ty))? {
            value
        } else if op == IrOp::ExtractExistentialType {
            return Ok(());
        } else {
            return Err(IrError::InvalidPayload);
        }
    };
    replace(b, id, result)
}
pub fn lower_existentials(
    m: &mut IrModule,
    target: LayoutTarget,
    _sink: &mut DiagnosticSink,
) -> R<bool> {
    IrBuilder::new(m).transact(|b| {
        interfaces(b, target)?;
        for id in collect(b.module(), |op| {
            matches!(
                op,
                IrOp::ExtractExistentialType
                    | IrOp::ExtractExistentialValue
                    | IrOp::ExtractExistentialWitnessTable
                    | IrOp::CreateExistentialObject
                    | IrOp::GetValueFromBoundInterface
            )
        })? {
            if b.module().inst(id).is_some() {
                existential(b, id)?;
            }
        }
        is_types(b)?;
        for id in collect(b.module(), |op| op == IrOp::GetSequentialID)? {
            b.set_insert_location(InsertLocation::Before(id));
            let input = arg(b.module(), id, 0)?;
            let uint = b.get_type(IrOp::UIntType, &[])?;
            let value = if let Some(table) = cast(b.module(), input, IrOp::WitnessTable)? {
                let seq = sequential(b.module(), table)?.ok_or(IrError::InvalidPayload)?;
                b.get_int_value(uint, seq as i64)?
            } else {
                b.emit_swizzle_indices(uint, input, &[0])?
            };
            replace(b, id, value)?;
        }
        handles(b)?;
        Ok(true)
    })
}
fn dispatch_note(
    m: &IrModule,
    sink: Option<&mut DiagnosticSink>,
    edge: UseId,
    set: InstId,
    specialization: Option<&[InstId]>,
) -> D<()> {
    let Some(sink) = sink else { return Ok(()) };
    let tables = elements(m, set)?;
    let mut types = Vec::new();
    for (i, &table) in tables.iter().enumerate() {
        if i > 0 {
            types.extend_from_slice(b", ");
        }
        m.append_diagnostic_arg(m.require(table)?.checked_operand(0)?, &mut types)?;
    }
    let mut fields = vec![
        ("count", Value::Integer(tables.len() as i64)),
        ("types", Value::Bytes(&types)),
        (
            "location",
            Value::Location(m.require(edge.user)?.source_loc),
        ),
    ];
    let mut args = Vec::new();
    let name: &[u8] = if let Some(values) = specialization {
        let mut first = true;
        for &id in values {
            if cast(m, id, IrOp::WitnessTable)?.is_some() {
                continue;
            }
            if !first {
                args.extend_from_slice(b", ");
            }
            first = false;
            m.append_diagnostic_arg(Some(id), &mut args)?;
        }
        fields.push(("specArgs", Value::Bytes(&args)));
        b"specializedDynamicDispatchCodeGeneratedHere"
    } else {
        b"dynamicDispatchCodeGeneratedHere"
    };
    emit_generated(sink, name, &fields)?;
    Ok(())
}
pub fn report_dispatch_location(
    m: &IrModule,
    sink: Option<&mut DiagnosticSink>,
    edge: UseId,
    set: InstId,
) -> D<()> {
    dispatch_note(m, sink, edge, set, None)
}
pub fn report_specialized_dispatch_location(
    m: &IrModule,
    sink: Option<&mut DiagnosticSink>,
    edge: UseId,
    set: InstId,
    args: &[InstId],
) -> D<()> {
    dispatch_note(m, sink, edge, set, Some(args))
}
