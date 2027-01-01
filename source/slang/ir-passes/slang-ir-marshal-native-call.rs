// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-marshal-native-call.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    include_system::{FAIL, OK},
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::{is_com_interface_type, struct_field_types},
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::HashSet;

fn reference(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::BorrowInOutParamType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::OutParamType
    )
}

pub(crate) fn data_type(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}

fn pointer(b: &mut IrBuilder<'_>, ty: InstId) -> Result<InstId, IrError> {
    b.get_type(IrOp::PtrType, &[Some(ty)])
}

pub fn get_native_type(b: &mut IrBuilder<'_>, mut ty: InstId) -> Result<InstId, IrError> {
    let mut layers = Vec::new();
    let mut seen = HashSet::new();
    let mut native = loop {
        let inst = b.module().require(ty)?;
        match inst.op() {
            IrOp::StringType => break b.get_type(IrOp::NativeStringType, &[])?,
            IrOp::InterfaceType | IrOp::ComPtrType => {
                let inner = b.native_pointee_for_managed_type(ty)?;
                break b.get_type(IrOp::NativePtrType, &[Some(inner)])?;
            }
            IrOp::ArrayType => {
                let element = inst.required_operand(0)?;
                // The pinned array conversion passes the original element's
                // opcode to getArrayTypeBase, including for scalar elements.
                layers.push(Some((
                    b.module().require(element)?.op(),
                    inst.checked_operand(1)?,
                )));
                ty = element;
            }
            // An unsized array fails signature validation and has no count
            // operand for the native conversion.
            IrOp::UnsizedArrayType => return Err(IrError::InvalidPayload),
            op if reference(op) => {
                layers.push(None);
                ty = inst.required_operand(0)?;
            }
            _ => break ty,
        }
        if !seen.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
    };
    for layer in layers.into_iter().rev() {
        native = match layer {
            None => pointer(b, native)?,
            Some((op, count)) => b.get_array_type_base(op, native, count, None)?,
        };
    }
    Ok(native)
}

fn plain_data(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let mut pending = vec![ty];
    let mut visited = HashSet::new();
    while let Some(ty) = pending.pop() {
        if m.match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
        })?
        .is_some()
        {
            continue;
        }
        let inst = m.require(ty)?;
        match inst.op() {
            IrOp::NativeStringType => {}
            IrOp::NativePtrType => {
                if !is_com_interface_type(m, Some(ty))? {
                    return Ok(false);
                }
            }
            IrOp::VectorType | IrOp::MatrixType | IrOp::PtrType | IrOp::ArrayType => {
                if visited.insert(ty) {
                    pending.push(inst.required_operand(0)?);
                }
            }
            IrOp::StructType | IrOp::TupleType => {
                if !visited.insert(ty) {
                    continue;
                }
                let start = pending.len();
                if inst.op() == IrOp::StructType {
                    for field in struct_field_types(m, ty)? {
                        pending.push(field?.ok_or(IrError::InvalidOperand)?);
                    }
                } else {
                    for member in inst.operands() {
                        pending.push(member.ok_or(IrError::InvalidOperand)?);
                    }
                }
                pending[start..].reverse();
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn valid_value(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(plain_data(m, ty)? || is_com_interface_type(m, Some(ty))?)
}

fn validate(
    m: &IrModule,
    func: InstId,
    first: usize,
    sink: &mut DiagnosticSink,
) -> Result<bool, IrDiagnosticError> {
    let mut supported = true;
    let mut diagnose = |ty: InstId, position: &[u8]| -> Result<(), IrDiagnosticError> {
        let function = m.diagnostic_subject(func)?;
        let ty = m.diagnostic_subject(ty)?;
        emit_generated(
            sink,
            b"typeNotSupportedInNativeSignature",
            &[
                ("func", DiagnosticValue::IrInst(&function)),
                ("type", DiagnosticValue::IrInst(&ty)),
                ("position", DiagnosticValue::Bytes(position)),
                (
                    "location",
                    DiagnosticValue::Location(m.require(func)?.source_loc),
                ),
            ],
        )?;
        supported = false;
        Ok(())
    };
    let params = m.function_params(func)?;
    if first > params.len() {
        return Err(IrError::InvalidOperand.into());
    }
    for param in params.skip(first) {
        let ty = param.ok_or(IrError::InvalidOperand)?;
        let op = m.require(ty)?.op();
        if let Some(ptr) = m.match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })? && op != IrOp::PtrType
        {
            let pointee = ptr.required_operand(0)?;
            if !valid_value(m, pointee)? {
                diagnose(pointee, b"by-reference parameter")?;
            }
        } else if !valid_value(m, ty)? && op != IrOp::StringType {
            diagnose(ty, b"parameter")?;
        }
    }
    let result = m
        .function_result_type(func)?
        .ok_or(IrError::InvalidOperand)?;
    if !valid_value(m, result)? {
        diagnose(result, b"result")?;
    }
    Ok(supported)
}

pub fn is_function_signature_valid_for_native_call(
    m: &IrModule,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> Result<bool, IrDiagnosticError> {
    validate(m, func, 0, sink)
}

pub fn is_com_method_signature_valid_for_native_call(
    m: &IrModule,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> Result<bool, IrDiagnosticError> {
    validate(m, func, 1, sink)
}

pub(crate) fn parameter_types(m: &IrModule, signature: InstId) -> Result<Vec<InstId>, IrError> {
    m.function_type_params(signature)?
        .collect::<Option<Vec<_>>>()
        .ok_or(IrError::InvalidOperand)
}

fn result_type(m: &IrModule, ret: InstId) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(Some(ret), |op| op.main_op() == IrOp::ResultType)
}

pub fn get_native_func_type(b: &mut IrBuilder<'_>, declared: InstId) -> Result<InstId, IrError> {
    b.transact(|b| {
        let mut params = parameter_types(b.module(), declared)?;
        for ty in &mut params {
            *ty = get_native_type(b, *ty)?;
        }
        let ret = b.module().require(declared)?.required_operand(0)?;
        let native = if let Some(result) = result_type(b.module(), ret)? {
            for index in 0..2 {
                let ty = b.module().require(result)?.required_operand(index)?;
                let ty = get_native_type(b, ty)?;
                params.push(pointer(b, ty)?);
            }
            b.get_type(IrOp::IntType, &[])?
        } else {
            get_native_type(b, ret)?
        };
        b.get_func_type(native, &params, None)
    })
}

pub fn marshal_ref_managed_value_to_native_value(
    b: &mut IrBuilder<'_>,
    arg: InstId,
) -> Result<InstId, IrError> {
    let ty = b.module().data_type(arg)?;
    let ptr = b
        .module()
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .ok_or(IrError::InvalidPayload)?;
    match b.module().require(ptr.required_operand(0)?)?.op() {
        IrOp::InterfaceType | IrOp::ComPtrType => b.emit_get_managed_ptr_write_ref(arg),
        _ => Ok(arg),
    }
}

pub fn marshal_managed_value_to_native_value(
    b: &mut IrBuilder<'_>,
    param: InstId,
    arg: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let required = || arg.ok_or(IrError::InvalidOperand);
    let converted = match b.module().require(param)?.op() {
        op if reference(op) => marshal_ref_managed_value_to_native_value(b, required()?)?,
        IrOp::StringType => b.emit_get_native_string(required()?)?,
        IrOp::InterfaceType => b.emit_get_native_ptr(required()?)?,
        _ => return Ok(arg),
    };
    Ok(Some(converted))
}

pub fn marshal_native_value_to_managed_value(
    b: &mut IrBuilder<'_>,
    value: InstId,
) -> Result<InstId, IrError> {
    b.transact(|b| {
        let ty = data_type(b.module(), value)?;
        let managed = match b.module().require(ty)?.op() {
            IrOp::NativeStringType => return b.emit_make_string(value),
            IrOp::NativePtrType => {
                let interface = b.module().require(ty)?.required_operand(0)?;
                if b.module().require(interface)?.op() != IrOp::InterfaceType {
                    return Err(IrError::InvalidPayload);
                }
                b.get_type(IrOp::ComPtrType, &[Some(interface)])?
            }
            IrOp::InterfaceType => ty,
            _ => return Ok(value),
        };
        let local = b.emit_var(managed, None)?;
        b.emit_managed_ptr_attach(local, value)?;
        b.emit_load(local)
    })
}

pub fn marshal_managed_value_to_native_result_value(
    b: &mut IrBuilder<'_>,
    value: InstId,
) -> Result<InstId, IrError> {
    let ty = data_type(b.module(), value)?;
    match b.module().require(ty)?.op() {
        IrOp::BorrowInOutParamType
        | IrOp::RefParamType
        | IrOp::BorrowInParamType
        | IrOp::StringType
        | IrOp::ClassType => Err(IrError::InvalidPayload),
        IrOp::InterfaceType | IrOp::ComPtrType => {
            let native = get_native_type(b, ty)?;
            b.emit_managed_ptr_detach(native, value)
        }
        _ => Ok(value),
    }
}

pub fn marshal_native_arg_to_managed_arg(
    b: &mut IrBuilder<'_>,
    params: &[InstId],
    consumed: &mut usize,
    _expected: InstId,
) -> Result<InstId, IrError> {
    let arg = *params.get(*consumed).ok_or(IrError::InvalidOperand)?;
    let value = marshal_native_value_to_managed_value(b, arg)?;
    *consumed += 1;
    Ok(value)
}

pub fn generate_dll_export_wrapper_func(
    b: &mut IrBuilder<'_>,
    original: InstId,
) -> Result<InstId, IrError> {
    b.transact(|b| {
        b.set_insert_location(InsertLocation::Before(original));
        let declared = data_type(b.module(), original)?;
        let native = get_native_func_type(b, declared)?;
        let wrapper = b.create_func()?;
        b.set_full_type(wrapper, native)?;
        b.set_insert_location(InsertLocation::AtEnd(wrapper));
        b.emit_block()?;
        let mut params = Vec::new();
        for ty in parameter_types(b.module(), native)? {
            params.push(b.emit_param(Some(ty))?);
        }
        let mut args = Vec::new();
        let mut consumed = 0;
        for ty in parameter_types(b.module(), declared)? {
            args.push(Some(marshal_native_arg_to_managed_arg(
                b,
                &params,
                &mut consumed,
                ty,
            )?));
        }
        let result = b.module().require(declared)?.required_operand(0)?;
        let call = b.emit_call(Some(result), original, &args)?;
        if result_type(b.module(), result)?.is_some() {
            let failed = b.emit_is_result_error(call)?;
            let (_, error, success, after) = b.emit_if_else_with_blocks(failed)?;
            // Result values and errors occupy successive output parameters.
            for (block, status) in [(success, OK), (error, FAIL)] {
                b.set_insert_location(InsertLocation::AtEnd(block));
                let part = if status == OK {
                    b.emit_get_result_value(call)?
                } else {
                    b.emit_get_result_error(call)?
                };
                let value = marshal_managed_value_to_native_result_value(b, part)?;
                let out = *params.get(consumed).ok_or(IrError::InvalidOperand)?;
                b.emit_store(out, value)?;
                consumed += 1;
                let code = b.get_default_int_value(i64::from(status))?;
                b.emit_return_value(Some(code))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(after));
            b.emit_unreachable()?;
        } else {
            let value = marshal_managed_value_to_native_result_value(b, call)?;
            b.emit_return_value(Some(value))?;
        }
        Ok(wrapper)
    })
}

pub fn marshal_native_call(
    b: &mut IrBuilder<'_>,
    original_type: InstId,
    native_type: InstId,
    native_func: InstId,
    original_args: &[Option<InstId>],
) -> Result<InstId, IrError> {
    b.transact(|b| {
        let params = parameter_types(b.module(), original_type)?;
        let mut args = Vec::with_capacity(original_args.len());
        for (index, &value) in original_args.iter().enumerate() {
            let param = *params.get(index).ok_or(IrError::InvalidOperand)?;
            args.push(marshal_managed_value_to_native_value(b, param, value)?);
        }
        let result = b.module().require(original_type)?.required_operand(0)?;
        // Import calls reach this pass after error handling has lowered throws.
        if result_type(b.module(), result)?.is_some() {
            return Err(IrError::InvalidPayload);
        }
        let native_result = b.module().require(native_type)?.required_operand(0)?;
        let call = b.emit_call(Some(native_result), native_func, &args)?;
        marshal_native_value_to_managed_value(b, call)
    })
}
