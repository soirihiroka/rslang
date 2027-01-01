// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-vector-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};
use indexmap::{IndexMap, IndexSet};

/// Vector and empty array legalization both need the original shape until
/// all consumers have been examined, including users reached by requeueing.
#[derive(Default)]
pub(crate) struct ShapeRewrites {
    pub deferred: IndexMap<InstId, InstId>,
}

impl ShapeRewrites {
    pub fn run(
        module: &mut IrModule,
        mut visit: impl FnMut(
            &mut Self,
            &mut IrBuilder<'_>,
            InstId,
            &mut IndexSet<InstId>,
        ) -> Result<(), IrError>,
    ) -> Result<(), IrError> {
        let mut rewrites = Self::default();
        IrBuilder::new(module).transact(|b| {
            b.process_inst_worklist(
                |b, id, pending| -> Result<(), IrError> { visit(&mut rewrites, b, id, pending) },
                true,
            )?;
            for (old, new) in rewrites.deferred {
                if old != new {
                    b.replace_uses(old, new)?;
                    b.retire_siblings(&[old])?;
                }
            }
            Ok(())
        })
    }

    pub fn element_count(
        m: &IrModule,
        ty: Option<InstId>,
        kind: IrOp,
    ) -> Result<Option<i64>, IrError> {
        let Some(shape) = m.match_through_attributed_type(ty, |op| op.main_op() == kind)? else {
            return Ok(None);
        };
        m.int_literal_value(shape.checked_operand(1)?)
    }

    pub fn pointee(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
        let Some(ptr) = m.match_through_attributed_type(m.data_type(id)?, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        else {
            return Ok(None);
        };
        ptr.checked_operand(0)
    }

    fn replacement(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        pending: &mut IndexSet<InstId>,
    ) -> Result<InstId, IrError> {
        if let Some(&new) = self.deferred.get(&id) {
            return Ok(new);
        }
        let m = b.module();
        let Some(matched) =
            m.match_id_through_attributed_type(Some(id), |op| op != IrOp::AttributedType)?
        else {
            return Ok(id);
        };
        let inst = m.require(matched)?;
        let op = inst.op().main_op();
        let len = |ty| Self::element_count(m, ty, IrOp::VectorType);
        let new = match op {
            IrOp::GetElement | IrOp::Swizzle | IrOp::GetElementPtr | IrOp::SwizzledStore => {
                let base = inst.required_operand(0)?;
                let ty = if matches!(op, IrOp::GetElementPtr | IrOp::SwizzledStore) {
                    Self::pointee(m, base)?
                } else {
                    m.data_type(base)?
                };
                match len(ty)? {
                    Some(1) => {
                        let broadcast = op == IrOp::Swizzle && inst.operand_count() != 2;
                        let full_type = inst.full_type();
                        let src = inst.operands().nth(1).flatten();
                        let scalar = self.replacement(b, base, pending)?;
                        b.set_insert_location(InsertLocation::Before(id));
                        if broadcast {
                            b.emit_make_vector_from_scalar(full_type, scalar)?
                        } else if op == IrOp::SwizzledStore {
                            b.emit_store(scalar, src)?
                        } else {
                            scalar
                        }
                    }
                    Some(0) if op == IrOp::SwizzledStore => {
                        b.retire_siblings(&[matched])?;
                        return Ok(id);
                    }
                    Some(0) => {
                        let result = m.data_type(matched)?;
                        b.set_insert_location(InsertLocation::Before(id));
                        b.get_poison(result)?
                    }
                    _ => return Ok(id),
                }
            }
            IrOp::MakeVectorFromScalar | IrOp::MakeVector | IrOp::VectorType => {
                let is_type = op == IrOp::VectorType;
                let ty = if is_type {
                    Some(matched)
                } else {
                    m.data_type(matched)?
                };
                match len(ty)? {
                    Some(1) => {
                        let element = inst.required_operand(0)?;
                        self.replacement(b, element, pending)?
                    }
                    Some(0) => {
                        b.set_insert_location(InsertLocation::Before(id));
                        if is_type {
                            b.get_type(IrOp::VoidType, &[])?
                        } else {
                            b.get_void_value(None)?
                        }
                    }
                    _ => return Ok(id),
                }
            }
            _ => return Ok(id),
        };
        self.deferred.insert(id, new);
        pending.insert(new);
        Ok(new)
    }
}

pub fn legalize_vector_types(
    module: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> Result<(), IrError> {
    ShapeRewrites::run(module, |state, b, id, pending| {
        state.replacement(b, id, pending)?;
        Ok(())
    })
}
