// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-empty-array.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_legalize_vector_types::ShapeRewrites,
};
use indexmap::IndexSet;

fn empty(m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    Ok(ShapeRewrites::element_count(m, ty, IrOp::ArrayType)? == Some(0))
}

fn empty_pointer(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    empty(m, ShapeRewrites::pointee(m, id)?)
}

fn undefined(m: &IrModule, value: Option<InstId>) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(value, |op| {
        op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
    })?
    .is_some())
}

fn process(
    state: &mut ShapeRewrites,
    b: &mut IrBuilder<'_>,
    id: InstId,
    pending: &mut IndexSet<InstId>,
) -> Result<(), IrError> {
    let m = b.module();
    let Some(matched) =
        m.match_id_through_attributed_type(Some(id), |op| op != IrOp::AttributedType)?
    else {
        return Ok(());
    };
    let inst = m.require(matched)?;
    let base = || inst.required_operand(0);
    let invalid = || undefined(m, inst.checked_operand(0)?);
    let op = inst.op().main_op();
    let poison = match op {
        IrOp::GetElement => empty(m, m.data_type(base()?)?)?,
        IrOp::GetElementPtr => {
            empty_pointer(m, matched)? || empty_pointer(m, base()?)? || invalid()?
        }
        IrOp::FieldAddress => empty_pointer(m, matched)? || invalid()?,
        IrOp::Store | IrOp::AtomicStore | IrOp::ImageStore => {
            if invalid()? {
                b.retire_siblings(&[matched])?;
            }
            return Ok(());
        }
        IrOp::Load | IrOp::ImageLoad | IrOp::ImageSubscript => invalid()?,
        op if op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation) => invalid()?,
        _ => false,
    };
    let replacement = if poison {
        let ty = m.data_type(matched)?;
        b.set_insert_location(InsertLocation::Before(id));
        b.get_poison(ty)?
    } else if matches!(op, IrOp::MakeArray | IrOp::MakeArrayFromElement) {
        // The pinned constructor path calls hasEmptyArrayType on getDataType()
        // itself, so this tests the type of the declared type.
        let Some(declared) = m.data_type(matched)? else {
            return Ok(());
        };
        if !empty(m, m.data_type(declared)?)? {
            return Ok(());
        }
        b.set_insert_location(InsertLocation::Before(id));
        b.get_void_value(None)?
    } else {
        if empty(m, Some(id))? {
            b.set_insert_location(InsertLocation::Before(id));
            let void = b.get_type(IrOp::VoidType, &[])?;
            state.deferred.insert(id, void);
        }
        return Ok(());
    };
    b.replace_uses(id, replacement)?;
    b.retire_siblings(&[id])?;
    pending.insert(replacement);
    for edge in b.module().uses(replacement)? {
        pending.insert(edge.user);
    }
    Ok(())
}

/// Propagate undefined element pointers through their users before erasing
/// zero-length array types. Writes to undefined destinations have no effect.
pub fn legalize_empty_array(
    module: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> Result<(), IrError> {
    ShapeRewrites::run(module, process)
}
