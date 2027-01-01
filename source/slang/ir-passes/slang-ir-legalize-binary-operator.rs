// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-binary-operator.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot,
        int_type_op_from_info,
    },
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
    ir_missing_return::is_wgpu_target,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};

fn data(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}

fn operands(m: &IrModule, id: InstId) -> Result<[InstId; 2], IrError> {
    let inst = m.require(id)?;
    Ok([inst.required_operand(0)?, inst.required_operand(1)?])
}

fn matched(m: &IrModule, ty: InstId, op: IrOp) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(Some(ty), |candidate| candidate.main_op() == op)
}

fn basic(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
    })?
    .is_some())
}

fn reshape(b: &mut IrBuilder<'_>, composite: InstId, element: InstId) -> Result<InstId, IrError> {
    let shape = b.module().require(composite)?;
    let op = shape.op();
    let args = match op {
        IrOp::VectorType => vec![Some(element), shape.checked_operand(1)?],
        IrOp::MatrixType => vec![
            Some(element),
            shape.checked_operand(1)?,
            shape.checked_operand(2)?,
            shape.checked_operand(3)?,
        ],
        _ => return Err(IrError::InvalidPayload),
    };
    b.get_type(op, &args)
}

fn replace(b: &mut IrBuilder<'_>, user: InstId, slot: u32, value: InstId) -> Result<(), IrError> {
    b.replace_operand(
        UseId {
            user,
            slot: UseSlot::Operand(slot),
        },
        Some(value),
    )?;
    Ok(())
}

fn cast(b: &mut IrBuilder<'_>, ty: InstId, value: InstId) -> Result<InstId, IrError> {
    b.emit_cast(ty, value, true)?.ok_or(IrError::InvalidPayload)
}

fn unsigned_operand(
    b: &mut IrBuilder<'_>,
    id: InstId,
    slot: u32,
    pointer_size: u32,
) -> Result<(), IrError> {
    let m = b.module();
    let arg = m.require(id)?.required_operand(slot as usize)?;
    let ty = data(m, arg)?;
    let shape = m.match_id_through_attributed_type(Some(ty), |op| {
        matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
    })?;
    let element = if let Some(shape) = shape {
        m.require(shape)?.required_operand(0)?
    } else if m.is_integral_type(Some(ty))? {
        ty
    } else {
        return Ok(());
    };
    let mut info = m.int_type_info(element, pointer_size)?;
    if !info.is_signed {
        return Ok(());
    }
    info.is_signed = false;
    let element = b.get_type(int_type_op_from_info(info)?, &[])?;
    let unsigned = if let Some(shape) = shape {
        reshape(b, shape, element)?
    } else {
        element
    };
    let result = cast(b, unsigned, arg)?;
    replace(b, id, slot, result)
}

fn broadcast(b: &mut IrBuilder<'_>, id: InstId, shift: bool) -> Result<(), IrError> {
    let m = b.module();
    let args = operands(m, id)?;
    let types = [data(m, args[0])?, data(m, args[1])?];
    for scalar in [1usize, 0] {
        let mut composite = types[1 - scalar];
        if matches!(
            m.require(composite)?.op(),
            IrOp::VectorType | IrOp::MatrixType
        ) && basic(m, types[scalar])?
        {
            if shift {
                composite = reshape(b, composite, types[scalar])?;
            }
            let value = b.emit_make_composite_from_scalar(composite, args[scalar])?;
            return replace(b, id, scalar as u32, value);
        }
    }
    Ok(())
}

/// Legalize the operands of one binary instruction for Metal or WebGPU.
pub fn legalize_binary_op(
    m: &mut IrModule,
    id: InstId,
    sink: &mut DiagnosticSink,
    target: LayoutTarget,
) -> Result<(), IrDiagnosticError> {
    let inst = m.require(id)?;
    let op = inst.op();
    let [lhs, rhs] = operands(m, id)?;
    let left = data(m, lhs)?;
    let right = data(m, rhs)?;
    if op == IrOp::Div && matched(m, right, IrOp::MatrixType)?.is_some() {
        emit_generated(
            sink,
            b"divisionByMatrixNotSupported",
            &[("location", DiagnosticValue::Location(inst.source_loc))],
        )?;
        return Ok(());
    }
    let shift = matches!(op, IrOp::Lsh | IrOp::Rsh);
    let size = target.pointer_size as u32;
    IrBuilder::new(m).transact(|b| {
        b.set_insert_location(InsertLocation::Before(id));
        if shift {
            unsigned_operand(b, id, 1, size)?;
        }
        if op == IrOp::Div
            && matched(b.module(), left, IrOp::MatrixType)?.is_some()
            && basic(b.module(), right)?
        {
            if is_wgpu_target(target.target) {
                let one = b.get_float_value(right, 1.0)?;
                let reciprocal = b.emit_div(right, one, rhs)?;
                let product = b.emit_mul(data(b.module(), id)?, lhs, reciprocal)?;
                b.replace_uses(id, product)?;
                b.transfer_decorations(id, product)?;
            }
        } else {
            broadcast(b, id, shift)?;
        }
        let m = b.module();
        let [lhs, rhs] = operands(m, id)?;
        let left = data(m, lhs)?;
        let right = data(m, rhs)?;
        if m.is_integral_type(Some(left))? && m.is_integral_type(Some(right))? {
            let a = m.int_type_info(left, size)?;
            let c = m.int_type_info(right, size)?;
            if !shift && a.is_signed != c.is_signed {
                unsigned_operand(b, id, u32::from(c.is_signed), size)?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

fn bool_vector(b: &mut IrBuilder<'_>, ty: InstId) -> Result<Option<InstId>, IrError> {
    let m = b.module();
    let Some(vector) = matched(m, ty, IrOp::VectorType)? else {
        return Ok(None);
    };
    if matched(m, m.require(vector)?.required_operand(0)?, IrOp::BoolType)?.is_some() {
        return Ok(None);
    }
    let boolean = b.get_type(IrOp::BoolType, &[])?;
    reshape(b, vector, boolean).map(Some)
}

fn array_vector(m: &IrModule, ty: InstId) -> Result<InstId, IrError> {
    let array = matched(m, ty, IrOp::ArrayType)?.ok_or(IrError::InvalidPayload)?;
    matched(m, m.require(array)?.required_operand(0)?, IrOp::VectorType)?
        .ok_or(IrError::InvalidPayload)
}

fn logical(b: &mut IrBuilder<'_>, id: InstId, op: IrOp) -> Result<(), IrError> {
    b.set_insert_location(InsertLocation::Before(id));
    for (slot, value) in operands(b.module(), id)?.into_iter().enumerate() {
        let ty = data(b.module(), value)?;
        if let Some(boolean) = bool_vector(b, ty)? {
            let converted = cast(b, boolean, value)?;
            replace(b, id, slot as u32, converted)?;
        }
    }
    let ty = data(b.module(), id)?;
    let [lhs, rhs] = operands(b.module(), id)?;
    let emit = |b: &mut IrBuilder<'_>, ty, left, right| {
        if op == IrOp::And {
            b.emit_and(ty, left, right)
        } else {
            b.emit_or(ty, left, right)
        }
    };
    let new = if let Some(boolean) = bool_vector(b, ty)? {
        let value = emit(b, boolean, lhs, rhs)?;
        cast(b, ty, value)?
    } else if let Some(array) = matched(b.module(), ty, IrOp::ArrayType)? {
        let m = b.module();
        array_vector(m, array)?;
        for arg in [lhs, rhs] {
            let vector = array_vector(m, data(m, arg)?)?;
            if matched(m, m.require(vector)?.required_operand(0)?, IrOp::BoolType)?.is_none() {
                return Err(IrError::InvalidPayload);
            }
        }
        let count = m.int_value(m.require(array)?.required_operand(1)?)?;
        if count < 0 {
            return Err(IrError::InvalidOperand);
        }
        let mut values = Vec::new();
        for i in 0..count {
            let index = b.get_default_int_value(i)?;
            let left = b.emit_element_extract(lhs, index)?;
            let right = b.emit_element_extract(rhs, index)?;
            let element = data(b.module(), left)?;
            values.push(Some(emit(b, element, left, right)?));
        }
        b.emit_make_array(Some(ty), &values)?
    } else {
        return Ok(());
    };
    if new != id {
        b.replace_uses(id, new)?;
        b.retire_siblings(&[id])?;
    }
    Ok(())
}

/// Legalize logical operations in a subtree, skipping newly emitted siblings.
pub fn legalize_logical_and_or_inst(m: &mut IrModule, root: InstId) -> Result<(), IrError> {
    m.require(root)?;
    IrBuilder::new(m).transact(|b| {
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let Some(inst) = b.module().inst(id) else {
                continue;
            };
            let op = inst.op();
            if matches!(op, IrOp::And | IrOp::Or) {
                logical(b, id, op)?;
            }
            if b.module().inst(id).is_some() {
                let start = pending.len();
                pending.extend(b.module().children(id)?);
                pending[start..].reverse();
            }
        }
        Ok(())
    })
}

pub fn legalize_logical_and_or(m: &mut IrModule) -> Result<(), IrError> {
    let root = m.root();
    legalize_logical_and_or_inst(m, root)
}
