// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-pytorch-cpp-binding.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot,
        is_ir_type_op,
    },
    ir_insts_info::IrOp,
    ir_lower_cuda_builtin_types::{BuiltinTypeLoweringEnv, lower_type},
    ir_util::{set_insert_after_ordinary_inst, struct_fields},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
};
type R<T> = Result<T, IrError>;
type D<T> = Result<T, IrDiagnosticError>;

fn operand(m: &IrModule, id: InstId, index: usize) -> R<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> R<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}
fn full(m: &IrModule, id: InstId) -> R<InstId> {
    m.require(id)?.full_type().ok_or(IrError::InvalidPayload)
}
fn result(m: &IrModule, func: InstId) -> R<InstId> {
    m.function_result_type(func)?.ok_or(IrError::InvalidPayload)
}
fn fields(m: &IrModule, ty: InstId) -> R<Vec<(InstId, InstId)>> {
    struct_fields(m, ty)?
        .map(|pair| {
            let (field, ty) = pair?;
            Ok((operand(m, field, 0)?, ty.ok_or(IrError::InvalidPayload)?))
        })
        .collect()
}
fn erase(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    let mut dead = Vec::new();
    b.detach_dead_subtree(id, &mut dead)?;
    b.retire_deferred(dead)
}

fn hint(m: &IrModule, id: InstId) -> R<Option<Vec<u8>>> {
    Ok(m.name_hint(id)?.map(<[u8]>::to_vec))
}
fn append_hint(b: &mut IrBuilder<'_>, base: InstId, id: InstId, suffix: &[u8]) -> R<()> {
    if let Some(mut name) = hint(b.module(), base)? {
        name.push(b'_');
        name.extend_from_slice(suffix);
        b.add_name_hint_decoration(id, &name)?;
    }
    Ok(())
}
fn copy_hint(b: &mut IrBuilder<'_>, from: InstId, to: InstId) -> R<()> {
    if let Some(name) = hint(b.module(), from)? {
        b.add_name_hint_decoration(to, &name)?;
    }
    Ok(())
}
fn text(m: &IrModule, id: InstId, op: IrOp) -> R<Option<Vec<u8>>> {
    m.find_decoration(id, op)?
        .map(|d| Ok(m.string_value(operand(m, d, 0)?)?.to_vec()))
        .transpose()
}
fn add_text(b: &mut IrBuilder<'_>, id: InstId, op: IrOp, name: &[u8]) -> R<()> {
    let s = b.get_string_value(name)?;
    if op == IrOp::AutoPyBindCudaDecoration {
        b.add_decoration(id, op, &[Some(s), None, None])?;
    } else {
        b.add_decoration(id, op, &[Some(s)])?;
    }
    Ok(())
}
fn is_basic(op: IrOp) -> bool {
    op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
}
fn tuple_shape(m: &IrModule, ty: InstId) -> R<Option<InstId>> {
    m.match_id_through_attributed_type(Some(ty), |op| {
        is_basic(op)
            || matches!(
                op,
                IrOp::VoidType
                    | IrOp::TorchTensorType
                    | IrOp::MatrixType
                    | IrOp::VectorType
                    | IrOp::ArrayType
                    | IrOp::StructType
                    | IrOp::TargetTupleType
            )
    })
}
fn count(m: &IrModule, ty: InstId, slot: usize) -> R<Option<usize>> {
    Ok(m.int_literal_value(m.require(ty)?.checked_operand(slot)?)?
        .map(|n| n.max(0) as usize))
}
fn tuple_type(b: &mut IrBuilder<'_>, elements: &[Option<InstId>]) -> R<InstId> {
    b.get_type(IrOp::TargetTupleType, elements)
}
fn repeated(b: &mut IrBuilder<'_>, element: Option<InstId>, n: usize) -> R<InstId> {
    let mut types = Vec::new();
    types
        .try_reserve_exact(n)
        .map_err(|_| IrError::InvalidPayload)?;
    types.resize(n, element);
    tuple_type(b, &types)
}
fn translate_tuple(b: &mut IrBuilder<'_>, ty: InstId) -> R<Option<InstId>> {
    let m = b.module();
    let Some(shape) = tuple_shape(m, ty)? else {
        return Ok(None);
    };
    let op = m.require(shape)?.op();
    Ok(Some(match op {
        IrOp::MatrixType => {
            let (Some(rows), Some(cols)) = (count(m, shape, 1)?, count(m, shape, 2)?) else {
                return Ok(None);
            };
            let element = operand(m, shape, 0)?;
            let col = repeated(b, Some(element), rows)?;
            repeated(b, Some(col), cols)?
        }
        IrOp::VectorType | IrOp::ArrayType => {
            let Some(n) = count(m, shape, 1)? else {
                return Ok(None);
            };
            let element = operand(m, shape, 0)?;
            let translated = if op == IrOp::ArrayType {
                translate_tuple(b, element)?
            } else {
                Some(element)
            };
            repeated(b, translated, n)?
        }
        IrOp::StructType => {
            let mut types = Vec::new();
            for (_, field) in fields(m, shape)? {
                let Some(field) = translate_tuple(b, field)? else {
                    return Ok(None);
                };
                types.push(Some(field));
            }
            tuple_type(b, &types)?
        }
        _ => ty,
    }))
}
fn tuple_of_values(b: &mut IrBuilder<'_>, values: &[InstId]) -> R<InstId> {
    let types = values
        .iter()
        .map(|&id| Ok(b.module().require(id)?.full_type()))
        .collect::<R<Vec<_>>>()?;
    let ty = tuple_type(b, &types)?;
    b.emit_make_target_tuple(
        Some(ty),
        &values.iter().copied().map(Some).collect::<Vec<_>>(),
    )
}
fn make_tuple(b: &mut IrBuilder<'_>, value: InstId) -> R<Option<InstId>> {
    let m = b.module();
    let Some(ty) = tuple_shape(m, data(m, value)?)? else {
        return Ok(None);
    };
    let mut elements = Vec::new();
    match m.require(ty)?.op() {
        IrOp::MatrixType => {
            let (Some(rows), Some(cols)) = (count(m, ty, 1)?, count(m, ty, 2)?) else {
                return Ok(None);
            };
            for row in 0..rows {
                let mut row_values = Vec::new();
                for _ in 0..cols {
                    // The pinned builder extracts the same row for each column.
                    let index = b.get_default_int_value(row as i64)?;
                    let part = b.emit_element_extract(value, index)?;
                    let Some(part) = make_tuple(b, part)? else {
                        return Ok(None);
                    };
                    row_values.push(part);
                }
                elements.push(tuple_of_values(b, &row_values)?);
            }
        }
        IrOp::VectorType | IrOp::ArrayType => {
            let Some(n) = count(m, ty, 1)? else {
                return Ok(None);
            };
            for i in 0..n {
                let index = b.get_default_int_value(i as i64)?;
                let part = b.emit_element_extract(value, index)?;
                let Some(part) = make_tuple(b, part)? else {
                    return Ok(None);
                };
                elements.push(part)
            }
        }
        IrOp::StructType => {
            for (key, field) in fields(m, ty)? {
                let part = b.emit_field_extract_as(field, value, key)?;
                let Some(part) = make_tuple(b, part)? else {
                    return Ok(None);
                };
                elements.push(part)
            }
        }
        _ => return Ok(Some(value)),
    }
    Ok(Some(tuple_of_values(b, &elements)?))
}
fn get_element(
    b: &mut IrBuilder<'_>,
    ty: Option<InstId>,
    value: InstId,
    index: usize,
) -> R<InstId> {
    let index = b.get_default_int_value(index as i64)?;
    b.emit_target_tuple_get_element(ty, value, index)
}
fn from_tuple(b: &mut IrBuilder<'_>, ty: InstId, value: InstId) -> R<Option<InstId>> {
    let m = b.module();
    let Some(shape) = tuple_shape(m, ty)? else {
        return Ok(None);
    };
    let op = m.require(shape)?.op();
    let mut values = Vec::new();
    Ok(Some(match op {
        IrOp::MatrixType => {
            let (Some(rows), Some(cols)) = (count(m, shape, 1)?, count(m, shape, 2)?) else {
                return Ok(None);
            };
            let element = operand(m, shape, 0)?;
            let row_type = repeated(b, Some(element), cols)?;
            for i in 0..rows {
                let row = get_element(b, Some(row_type), value, i)?;
                for j in 0..cols {
                    values.push(Some(get_element(b, Some(element), row, j)?));
                }
            }
            b.emit_make_matrix(Some(ty), &values)?
        }
        IrOp::VectorType | IrOp::ArrayType => {
            let Some(n) = count(m, shape, 1)? else {
                return Ok(None);
            };
            let element = operand(m, shape, 0)?;
            let translated = if op == IrOp::ArrayType {
                translate_tuple(b, element)?
            } else {
                Some(element)
            };
            for i in 0..n {
                let part = get_element(b, translated, value, i)?;
                if op == IrOp::ArrayType {
                    append_hint(b, value, part, i.to_string().as_bytes())?
                }
                let Some(part) = from_tuple(b, element, part)? else {
                    return Ok(None);
                };
                values.push(Some(part));
            }
            if op == IrOp::ArrayType {
                b.emit_make_array(Some(ty), &values)?
            } else {
                b.emit_make_vector(Some(ty), &values)?
            }
        }
        IrOp::StructType => {
            for (i, (key, field)) in fields(m, shape)?.into_iter().enumerate() {
                let translated = translate_tuple(b, field)?;
                let part = get_element(b, translated, value, i)?;
                if let Some(name) = hint(b.module(), key)? {
                    append_hint(b, value, part, &name)?
                }
                let Some(part) = from_tuple(b, field, part)? else {
                    return Ok(None);
                };
                values.push(Some(part));
            }
            b.emit_make_struct(Some(ty), &values)?
        }
        _ => value,
    }))
}

fn kernel_launch(b: &mut IrBuilder<'_>, id: InstId) -> R<()> {
    b.set_insert_location(InsertLocation::Before(id));
    let inst = b.module().require(id)?;
    let function = inst.required_operand(0)?;
    let block = inst.required_operand(1)?;
    let grid = inst.required_operand(2)?;
    let args = inst.operands().skip(3).collect::<Vec<_>>();
    let count = b.get_default_int_value(args.len() as i64)?;
    let void = b.get_type(IrOp::VoidType, &[])?;
    let ptr = b.get_type(IrOp::PtrType, &[Some(void)])?;
    let array = b.get_array_type(ptr, Some(count), None)?;
    let storage = b.emit_var(array, None)?;
    for (index, arg) in args.into_iter().enumerate() {
        let arg = arg.ok_or(IrError::InvalidOperand)?;
        let local = b.emit_var(full(b.module(), arg)?, None)?;
        b.emit_store(local, arg)?;
        let index = b.get_default_int_value(index as i64)?;
        let address = b.emit_element_address(storage, index)?;
        b.emit_store(address, local)?;
    }
    let zero = b.get_default_int_value(0)?;
    let base = b.emit_element_address(storage, zero)?;
    let stream = b.emit_get_torch_cuda_stream()?;
    b.emit_cuda_kernel_launch(function, grid, block, base, Some(stream))?;
    Ok(())
}

fn invalid_type(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    name: &[u8],
    ty: InstId,
    site: InstId,
) -> D<()> {
    let subject = m.diagnostic_subject(ty)?;
    emit_generated(
        sink,
        name,
        &[
            ("type", Value::IrInst(&subject)),
            ("location", Value::Location(m.require(site)?.source_loc)),
        ],
    )?;
    Ok(())
}

fn cpp_binding(b: &mut IrBuilder<'_>, func: InstId, sink: &mut DiagnosticSink) -> D<()> {
    if !b.module().is_definition(func)? {
        emit_generated(
            sink,
            b"torchEntryPointRequiresBody",
            &[(
                "location",
                Value::Location(b.module().require(func)?.source_loc),
            )],
        )?;
        return Ok(());
    }
    b.set_insert_location(InsertLocation::Before(func));
    let return_type = result(b.module(), func)?;
    let Some(host_result) = translate_tuple(b, return_type)? else {
        return invalid_type(
            b.module(),
            sink,
            b"invalidTorchKernelReturnType",
            return_type,
            func,
        );
    };
    let params = b.module().function_params(func)?.collect::<Vec<_>>();
    let mut host_types = Vec::new();
    for ty in params {
        host_types.push(translate_tuple(b, ty.ok_or(IrError::InvalidPayload)?)?);
    }
    let signature = b.func_type_from_operands(Some(host_result), &host_types, None)?;
    b.set_full_type(func, signature)?;
    let blocks = b.module().children(func)?.collect::<Vec<_>>();
    let first = b
        .module()
        .first_ordinary_inst(blocks[0])?
        .ok_or(IrError::InvalidInstruction)?;
    b.set_insert_location(InsertLocation::Before(first));
    let old = b.module().entry_params(func)?.collect::<Vec<_>>();
    let mut pairs = Vec::new();
    for param in old {
        let ty = full(b.module(), param)?;
        let Some(new_ty) = translate_tuple(b, ty)? else {
            return invalid_type(b.module(), sink, b"invalidTorchKernelParamType", ty, param);
        };
        let new = b.emit_param(Some(new_ty))?;
        b.transfer_decorations(param, new)?;
        pairs.push((param, ty, new));
    }
    for (old, ty, new) in pairs {
        let Some(value) = from_tuple(b, ty, new)? else {
            return Ok(());
        };
        b.replace_uses(old, value)?;
        erase(b, old)?;
    }
    let mut remove = Vec::new();
    for block in blocks {
        let children = b.module().children(block)?.collect::<Vec<_>>();
        for id in children {
            match b.module().require(id)?.op() {
                IrOp::DispatchKernel => {
                    kernel_launch(b, id)?;
                    remove.push(id);
                }
                IrOp::TorchTensorGetView => {
                    b.set_insert_location(InsertLocation::Before(id));
                    let ty = full(b.module(), id)?;
                    let base = operand(b.module(), id, 0)?;
                    let view = b.emit_make_tensor_view(ty, base)?;
                    b.replace_uses(id, view)?;
                    remove.push(id);
                }
                IrOp::Return => {
                    b.set_insert_location(InsertLocation::Before(id));
                    let value = operand(b.module(), id, 0)?;
                    let converted = make_tuple(b, value)?;
                    b.set_use_exact(
                        UseId {
                            user: id,
                            slot: UseSlot::Operand(0),
                        },
                        converted,
                    )?;
                }
                _ => {}
            }
        }
    }
    for id in remove {
        erase(b, id)?
    }
    Ok(())
}

fn host_type(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> D<Option<InstId>> {
    let m = b.module();
    if m.match_id_through_attributed_type(Some(ty), |op| {
        is_basic(op) || matches!(op, IrOp::VectorType | IrOp::MatrixType)
    })?
    .is_some()
    {
        return Ok(Some(ty));
    }
    match m.require(ty)?.op() {
        IrOp::TensorViewType => {
            let element = operand(m, ty, 0)?;
            Ok(Some(b.get_torch_tensor_type(element)?))
        }
        IrOp::StructType => {
            let mut entries = Vec::new();
            for (key, field) in fields(m, ty)? {
                let translated = host_type(b, field, func, sink)?;
                entries.push((hint(b.module(), key)?, translated));
            }
            let record = b.create_struct_type()?;
            for (name, ty) in entries {
                let key = b.create_struct_key()?;
                if let Some(name) = name {
                    b.add_name_hint_decoration(key, &name)?;
                }
                b.create_struct_field(Some(record), key, ty)?;
            }
            Ok(Some(record))
        }
        IrOp::ArrayType => {
            let element = operand(m, ty, 0)?;
            let count = m.require(ty)?.checked_operand(1)?;
            let Some(element) = host_type(b, element, func, sink)? else {
                return Ok(None);
            };
            Ok(Some(b.get_array_type(element, count, None)?))
        }
        _ => {
            let description = m.diagnostic_subject(ty)?;
            let function = m.diagnostic_subject(func)?;
            emit_generated(
                sink,
                b"unableToAutoMapCudaTypeToHostType",
                &[
                    ("type", Value::IrInst(&description)),
                    ("func", Value::IrInst(&function)),
                    ("location", Value::Location(m.require(ty)?.source_loc)),
                ],
            )?;
            Ok(None)
        }
    }
}

fn cast_host(b: &mut IrBuilder<'_>, host: InstId, cuda: InstId, value: InstId) -> R<InstId> {
    let m = b.module();
    if host == cuda || is_basic(m.require(host)?.op()) && is_basic(m.require(cuda)?.op()) {
        return Ok(value);
    }
    match m.require(cuda)?.op() {
        IrOp::TensorViewType => b.emit_make_tensor_view(cuda, value),
        IrOp::StructType => {
            let mut elements = Vec::new();
            let host_fields = fields(m, host)?;
            let cuda_fields = fields(m, cuda)?;
            assert_eq!(host_fields.len(), cuda_fields.len());
            for ((key, h), (_, c)) in host_fields.into_iter().zip(cuda_fields) {
                let field = b.emit_field_extract_as(h, value, key)?;
                if let Some(name) = hint(b.module(), key)? {
                    append_hint(b, value, field, &name)?
                }
                elements.push(Some(cast_host(b, h, c, field)?));
            }
            b.emit_make_struct(Some(cuda), &elements)
        }
        IrOp::ArrayType => {
            let h = operand(m, host, 0)?;
            let c = operand(m, cuda, 0)?;
            let n = count(m, cuda, 1)?.ok_or(IrError::InvalidPayload)?;
            let mut elements = Vec::new();
            for index in 0..n {
                let i = b.get_default_int_value(index as i64)?;
                let element = b.emit_element_extract(value, i)?;
                append_hint(b, value, element, index.to_string().as_bytes())?;
                elements.push(Some(cast_host(b, h, c, element)?));
            }
            b.emit_make_array(Some(cuda), &elements)
        }
        _ => Err(IrError::InvalidPayload),
    }
}

fn mark_export(b: &mut IrBuilder<'_>, ty: InstId) -> R<()> {
    let m = b.module();
    if let Some(record) =
        m.match_id_through_attributed_type(Some(ty), |op| op == IrOp::StructType)?
    {
        if m.find_decoration(record, IrOp::PyExportDecoration)?
            .is_none()
        {
            let name = hint(m, record)?.ok_or(IrError::InvalidPayload)?;
            add_text(b, record, IrOp::PyExportDecoration, &name)?;
        }
        for (_, field) in fields(b.module(), record)? {
            mark_export(b, field)?
        }
    } else if let Some(array) =
        m.match_id_through_attributed_type(Some(ty), |op| op == IrOp::ArrayType)?
    {
        let element = operand(m, array, 0)?;
        if m.find_decoration(array, IrOp::PyExportDecoration)?
            .is_none()
        {
            add_text(b, array, IrOp::PyExportDecoration, b"Array")?;
        }
        mark_export(b, element)?;
    }
    Ok(())
}
fn export_name(m: &IrModule, ty: InstId) -> R<Vec<u8>> {
    if m.match_id_through_attributed_type(Some(ty), |op| op == IrOp::StructType)?
        .is_some()
    {
        return Ok(text(m, ty, IrOp::PyExportDecoration)?.unwrap_or_default());
    }
    if let Some(array) = m.match_id_through_attributed_type(Some(ty), |op| op == IrOp::ArrayType)? {
        let mut name = b"Array_".to_vec();
        name.extend(export_name(m, operand(m, array, 0)?)?);
        name.push(b'_');
        name.extend(m.int_value(operand(m, array, 1)?)?.to_string().bytes());
        return Ok(name);
    }
    Ok(Vec::new())
}
fn native_string(b: &mut IrBuilder<'_>, name: &[u8]) -> R<InstId> {
    let lit = b.get_string_value(name)?;
    b.emit_get_native_string(lit)
}
fn string_list(b: &mut IrBuilder<'_>, values: &[Option<InstId>]) -> R<(InstId, InstId)> {
    let native = b.get_type(IrOp::NativeStringType, &[])?;
    let ty = repeated(b, Some(native), values.len())?;
    let tuple = b.emit_make_target_tuple(Some(ty), values)?;
    Ok((ty, tuple))
}

fn function(b: &mut IrBuilder<'_>) -> R<InstId> {
    let func = b.create_func()?;
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block()?;
    Ok(func)
}
fn finish_info(
    b: &mut IrBuilder<'_>,
    func: InstId,
    types: &[Option<InstId>],
    values: &[Option<InstId>],
    name: &[u8],
    is_type: bool,
) -> R<()> {
    let ty = tuple_type(b, types)?;
    let tuple = b.emit_make_target_tuple(Some(ty), values)?;
    b.emit_return_value(Some(tuple))?;
    let sig = b.get_func_type(ty, &[], None)?;
    b.set_full_type(func, sig)?;
    let mut ops = [IrOp::ExternCppDecoration, IrOp::TorchEntryPointDecoration];
    if is_type {
        ops.reverse()
    }
    for op in ops {
        add_text(b, func, op, name)?
    }
    b.add_decoration(func, IrOp::KeepAliveDecoration, &[])?;
    Ok(())
}
fn reflect_type(b: &mut IrBuilder<'_>, ty: InstId) -> R<()> {
    let func = function(b)?;
    let mut names = Vec::new();
    let mut types = Vec::new();
    match b.module().require(ty)?.op() {
        IrOp::StructType => {
            for (key, field) in fields(b.module(), ty)? {
                let name = hint(b.module(), key)?.unwrap_or_default();
                names.push(Some(native_string(b, &name)?));
                let exported = export_name(b.module(), field)?;
                types.push(Some(native_string(b, &exported)?));
            }
        }
        IrOp::ArrayType => {
            names.push(Some(native_string(b, b"type")?));
            let m = b.module();
            let exported = export_name(m, operand(m, ty, 0)?)?;
            types.push(Some(native_string(b, &exported)?));
            names.push(Some(native_string(b, b"size")?));
            let m = b.module();
            let count = m.int_value(operand(m, ty, 1)?)?.to_string();
            types.push(Some(native_string(b, count.as_bytes())?));
        }
        _ => {}
    }
    let (nt, n) = string_list(b, &names)?;
    let (tt, t) = string_list(b, &types)?;
    let mut name = b"__typeinfo__".to_vec();
    name.extend(export_name(b.module(), ty)?);
    finish_info(b, func, &[nt, tt].map(Some), &[n, t].map(Some), &name, true)
}
fn derivative_name(b: &mut IrBuilder<'_>, kernel: InstId, op: IrOp) -> R<InstId> {
    let empty = b.get_string_value(b"")?;
    let m = b.module();
    if let Some(d) = m.find_decoration(kernel, op)?
        && let Some(name) = text(m, operand(m, d, 0)?, IrOp::ExternCppDecoration)?
    {
        return native_string(b, &name);
    }
    Ok(empty)
}
fn reflect_func(b: &mut IrBuilder<'_>, kernel: InstId, host: InstId) -> R<()> {
    let func = function(b)?;
    let mut names = Vec::new();
    let mut types = Vec::new();
    let params = b.module().entry_params(host)?.collect::<Vec<_>>();
    for (i, param) in params.into_iter().enumerate() {
        let name = hint(b.module(), param)?.unwrap_or_else(|| format!("param{i}").into_bytes());
        names.push(Some(native_string(b, &name)?));
    }
    let params = b.module().entry_params(kernel)?.collect::<Vec<_>>();
    for param in params {
        let m = b.module();
        let name = text(m, data(m, param)?, IrOp::PyExportDecoration)?.unwrap_or_default();
        types.push(Some(native_string(b, &name)?));
    }
    let (nt, n) = string_list(b, &names)?;
    let (tt, t) = string_list(b, &types)?;
    let fwd = derivative_name(b, kernel, IrOp::CudaKernelForwardDerivativeDecoration)?;
    let bwd = derivative_name(b, kernel, IrOp::CudaKernelBackwardDerivativeDecoration)?;
    let string = b.get_type(IrOp::NativeStringType, &[])?;
    let mut name = b"__funcinfo__".to_vec();
    name.extend(text(b.module(), host, IrOp::ExternCppDecoration)?.ok_or(IrError::InvalidPayload)?);
    finish_info(
        b,
        func,
        &[nt, tt, string, string].map(Some),
        &[n, t, fwd, bwd].map(Some),
        &name,
        false,
    )
}

fn cuda_wrapper(b: &mut IrBuilder<'_>, kernel: InstId, sink: &mut DiagnosticSink) -> D<()> {
    let Some(name) = text(b.module(), kernel, IrOp::AutoPyBindCudaDecoration)? else {
        return Ok(());
    };
    let host = function(b)?;
    let uint = b.get_type(IrOp::UIntType, &[])?;
    let dimensions = b.get_vector_type(uint, 3)?;
    let block = b.emit_param(Some(dimensions))?;
    b.add_name_hint_decoration(block, b"__blockSize")?;
    let grid = b.emit_param(Some(dimensions))?;
    b.add_name_hint_decoration(grid, b"__gridSize")?;
    let mut types = vec![dimensions, dimensions];
    let mut args = Vec::new();
    let params = b.module().entry_params(kernel)?.collect::<Vec<_>>();
    for &param in &params {
        let ty = data(b.module(), param)?;
        let mapped = host_type(b, ty, kernel, sink)?;
        let Some(mapped) = mapped.filter(|_| sink.error_count() == 0) else {
            erase(b, host)?;
            return Ok(());
        };
        let host_param = b.emit_param(Some(mapped))?;
        copy_hint(b, param, host_param)?;
        args.push(Some(cast_host(b, mapped, ty, host_param)?));
        types.push(mapped);
    }
    for param in params {
        let ty = data(b.module(), param)?;
        mark_export(b, ty)?;
    }
    let void = b.get_type(IrOp::VoidType, &[])?;
    b.emit_dispatch_kernel(Some(void), kernel, block, grid, &args)?;
    b.emit_return()?;
    let signature = b.get_func_type(void, &types, None)?;
    b.set_full_type(host, signature)?;
    add_text(b, host, IrOp::TorchEntryPointDecoration, &name)?;
    b.add_decoration(host, IrOp::CudaHostDecoration, &[])?;
    b.add_decoration(host, IrOp::KeepAliveDecoration, &[])?;
    if let Some(name) = text(b.module(), kernel, IrOp::ExternCppDecoration)? {
        add_text(b, host, IrOp::ExternCppDecoration, &name)?
    }
    if b.module()
        .find_decoration(kernel, IrOp::AutoPyBindExportInfoDecoration)?
        .is_some()
    {
        reflect_func(b, kernel, host)?
    }
    Ok(())
}

fn globals(m: &IrModule) -> R<Vec<InstId>> {
    Ok(m.children(m.root())?.collect())
}
fn functions(m: &IrModule) -> R<Vec<InstId>> {
    let mut funcs = Vec::new();
    for id in m.children(m.root())? {
        if let Some(func) = m.match_id_through_attributed_type(Some(id), |op| op == IrOp::Func)? {
            funcs.push(func)
        }
    }
    Ok(funcs)
}
fn decorated(m: &IrModule, op: IrOp) -> R<Vec<InstId>> {
    let mut list = Vec::new();
    for func in functions(m)? {
        if m.find_decoration(func, op)?.is_some() {
            list.push(func)
        }
    }
    Ok(list)
}
fn remove_decorations(b: &mut IrBuilder<'_>, func: InstId, ops: &[IrOp]) -> R<()> {
    for &op in ops {
        if let Some(d) = b.module().find_decoration(func, op)? {
            erase(b, d)?
        }
    }
    Ok(())
}
pub fn lower_builtin_types_for_kernel_entry_points(
    m: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> R<()> {
    let kernels = decorated(m, IrOp::CudaKernelDecoration)?;
    let mut env = BuiltinTypeLoweringEnv::default();
    IrBuilder::new(m).transact(|b| {
        for func in kernels {
            let params = b.module().entry_params(func)?.collect::<Vec<_>>();
            let mut lowered = Vec::new();
            let mut changed = false;
            for param in params {
                let ty = data(b.module(), param)?;
                let info = lower_type(&mut env, b, ty, b"")?;
                lowered.push(info);
                if let Some(converter) = info.convert_lowered_to_original {
                    b.set_full_type(param, info.lowered_type.ok_or(IrError::InvalidPayload)?)?;
                    set_insert_after_ordinary_inst(b, param)?;
                    let converted = b.emit_call(Some(ty), converter, &[Some(param)])?;
                    b.traverse_uses(param, |b, edge| {
                        if edge.user != converted {
                            b.set_use_exact(edge, Some(converted))?
                        }
                        Ok(())
                    })?;
                    changed = true;
                }
            }
            if !changed {
                continue;
            }
            b.fix_up_func_type(func)?;
            b.traverse_uses(func, |b, edge| {
                let id = edge.user;
                let user = b.module().require(id)?;
                let op = user.op();
                let start = match op {
                    IrOp::Call => 1,
                    IrOp::DispatchKernel => 3,
                    _ => return Ok(()),
                };
                let ty = user.full_type();
                let args = user.operands().skip(start).collect::<Vec<_>>();
                b.with_fresh_context(|b| {
                    b.set_insert_location(InsertLocation::Before(id));
                    let mut values = Vec::new();
                    for (i, arg) in args.into_iter().enumerate() {
                        let info = lowered.get(i).ok_or(IrError::InvalidOperand)?;
                        values.push(if let Some(converter) = info.convert_original_to_lowered {
                            Some(b.emit_call(info.lowered_type, converter, &[arg])?)
                        } else {
                            arg
                        });
                    }
                    let call = if op == IrOp::Call {
                        b.emit_call(ty, func, &values)?
                    } else {
                        let block = operand(b.module(), id, 1)?;
                        let grid = operand(b.module(), id, 2)?;
                        b.emit_dispatch_kernel(ty, func, block, grid, &values)?
                    };
                    b.replace_uses(id, call)?;
                    erase(b, id)
                })
            })?;
        }
        Ok(())
    })
}

pub fn generate_host_functions_for_auto_bind_cuda(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> D<()> {
    let requests = decorated(m, IrOp::AutoPyBindCudaDecoration)?;
    IrBuilder::new(m).transact_result(|b| {
        for func in requests {
            b.with_fresh_context(|b| cuda_wrapper(b, func, sink))?
        }
        Ok(())
    })
}

pub fn generate_py_torch_cpp_binding(m: &mut IrModule, sink: &mut DiagnosticSink) -> D<()> {
    IrBuilder::new(m).transact_result(|b| {
        let mut torch = Vec::new();
        let mut kernels = Vec::new();
        for func in functions(b.module())? {
            if b.module()
                .find_decoration(func, IrOp::TorchEntryPointDecoration)?
                .is_some()
            {
                torch.push(func)
            } else if b
                .module()
                .find_decoration(func, IrOp::CudaKernelDecoration)?
                .is_some()
            {
                kernels.push(func)
            } else {
                remove_decorations(
                    b,
                    func,
                    &[
                        IrOp::PublicDecoration,
                        IrOp::HLSLExportDecoration,
                        IrOp::KeepAliveDecoration,
                        IrOp::DllExportDecoration,
                    ],
                )?
            }
        }
        for func in torch {
            b.with_fresh_context(|b| cpp_binding(b, func, sink))?
        }
        for func in kernels {
            let blocks = b.module().children(func)?.collect::<Vec<_>>();
            let mut dead = Vec::new();
            for block in blocks {
                b.detach_dead_subtree(block, &mut dead)?
            }
            b.retire_deferred(dead)?;
        }
        let mut exports = Vec::new();
        for id in globals(b.module())? {
            if let Some(ty) = b
                .module()
                .match_id_through_attributed_type(Some(id), is_ir_type_op)?
                && b.module()
                    .find_decoration(ty, IrOp::PyExportDecoration)?
                    .is_some()
            {
                exports.push(ty)
            }
        }
        for ty in exports {
            b.with_fresh_context(|b| reflect_type(b, ty))?
        }
        Ok(())
    })
}

pub fn remove_torch_kernels(m: &mut IrModule) -> R<()> {
    let kernels = decorated(m, IrOp::TorchEntryPointDecoration)?;
    IrBuilder::new(m).transact(|b| {
        let mut dead = Vec::new();
        for func in kernels {
            b.detach_dead_subtree(func, &mut dead)?
        }
        b.retire_deferred(dead)
    })
}
pub fn handle_auto_bind_names(m: &mut IrModule) -> R<()> {
    IrBuilder::new(m).transact(|b| {
        for id in globals(b.module())? {
            let Some(auto) = b
                .module()
                .find_decoration(id, IrOp::AutoPyBindCudaDecoration)?
            else {
                continue;
            };
            if let Some(d) = b.module().find_decoration(id, IrOp::ExternCppDecoration)? {
                let mut name = b"__kernel__".to_vec();
                name.extend_from_slice(b.module().string_value(operand(b.module(), d, 0)?)?);
                erase(b, d)?;
                add_text(b, id, IrOp::ExternCppDecoration, &name)?;
            }
            erase(b, auto)?;
        }
        Ok(())
    })
}
pub fn remove_torch_and_cuda_entry_points(m: &mut IrModule) -> R<()> {
    IrBuilder::new(m).transact(|b| {
        for func in functions(b.module())? {
            let m = b.module();
            if m.find_decoration(func, IrOp::AutoPyBindCudaDecoration)?
                .is_some()
                || m.find_decoration(func, IrOp::TorchEntryPointDecoration)?
                    .is_some()
                || m.find_decoration(func, IrOp::CudaKernelDecoration)?
                    .is_some()
            {
                remove_decorations(
                    b,
                    func,
                    &[IrOp::KeepAliveDecoration, IrOp::HLSLExportDecoration],
                )?;
            }
        }
        Ok(())
    })
}

fn derivative(
    b: &mut IrBuilder<'_>,
    func: InstId,
    callee: InstId,
    suffix: &[u8],
    decoration: IrOp,
) -> R<()> {
    let wrapper = function(b)?;
    let params = b.module().entry_params(func)?.collect::<Vec<_>>();
    let mut args = Vec::new();
    for param in params {
        let new = b.emit_param(b.module().require(param)?.full_type())?;
        copy_hint(b, param, new)?;
        args.push(Some(new));
    }
    b.set_full_type(wrapper, full(b.module(), func)?)?;
    let call = b.emit_call(b.module().function_result_type(func)?, callee, &args)?;
    b.emit_return_value(Some(call))?;
    if b.module()
        .find_decoration(func, IrOp::CudaKernelDecoration)?
        .is_some()
    {
        b.add_decoration(wrapper, IrOp::CudaKernelDecoration, &[])?;
        b.add_decoration(wrapper, IrOp::ExternCDecoration, &[])?;
    }
    for op in [IrOp::AutoPyBindCudaDecoration, IrOp::ExternCppDecoration] {
        if let Some(mut name) = text(b.module(), func, op)? {
            name.extend_from_slice(suffix);
            add_text(b, wrapper, op, &name)?;
        }
    }
    b.add_decoration(wrapper, IrOp::KeepAliveDecoration, &[])?;
    b.add_decoration(func, decoration, &[Some(wrapper)])?;
    Ok(())
}
pub fn generate_derivative_wrappers(m: &mut IrModule, _sink: &mut DiagnosticSink) -> R<()> {
    IrBuilder::new(m).transact(|b| {
        for func in functions(b.module())? {
            let Some(auto) = b
                .module()
                .find_decoration(func, IrOp::AutoPyBindCudaDecoration)?
            else {
                continue;
            };
            for (index, suffix, op) in [
                (1, b"_fwd_diff", IrOp::CudaKernelForwardDerivativeDecoration),
                (
                    2,
                    b"_bwd_diff",
                    IrOp::CudaKernelBackwardDerivativeDecoration,
                ),
            ] {
                let callee = b.module().require(auto)?.operands().nth(index).flatten();
                if let Some(callee) = callee {
                    b.with_fresh_context(|b| derivative(b, func, callee, suffix, op))?;
                }
            }
        }
        Ok(())
    })
}
