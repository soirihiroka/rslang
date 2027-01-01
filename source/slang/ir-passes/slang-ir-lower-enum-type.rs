// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-enum-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};
use indexmap::{IndexMap, IndexSet};

#[derive(Default)]
struct EnumTypeLowering {
    lowered: IndexMap<InstId, InstId>,
}

impl EnumTypeLowering {
    fn lowered_type(
        &mut self,
        b: &mut IrBuilder<'_>,
        mut ty: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let mut wrappers = IndexSet::new();
        let mut result = loop {
            if let Some(&found) = self.lowered.get(&ty) {
                break found;
            }
            let inst = b.module().require(ty)?;
            if inst.op().main_op() == IrOp::AttributedType {
                if !wrappers.insert(ty) {
                    return Err(IrError::CyclicDependency);
                }
                ty = inst.required_operand(0)?;
            } else if inst.op() == IrOp::EnumType {
                let tag = inst.required_operand(0)?;
                self.lowered.insert(ty, tag);
                break tag;
            } else {
                return Ok(None);
            }
        };
        for wrapper in wrappers.into_iter().rev() {
            // getAllAttrs includes every slot after the first attribute.
            let operands = std::iter::once(Some(result))
                .chain(b.module().attributes(wrapper)?)
                .collect::<Vec<_>>();
            result = b.with_fresh_context(|b| b.get_type(IrOp::AttributedType, &operands))?;
            self.lowered.insert(wrapper, result);
        }
        Ok(Some(result))
    }

    fn lower_cast(&mut self, b: &mut IrBuilder<'_>, inst: InstId) -> Result<(), IrError> {
        let value = b.module().require(inst)?.required_operand(0)?;
        if let Some(src) = b.module().data_type(value)?
            && let Some(mut ty) = self.lowered_type(b, src)?
        {
            if let Some(rate) = b.module().rate(value)? {
                ty = b.get_rate_qualified_type(rate, ty)?;
            }
            b.set_full_type(value, ty)?;
        }
        let original = b.module().data_type(inst)?.ok_or(IrError::InvalidPayload)?;
        let target = self.lowered_type(b, original)?.unwrap_or(original);
        let cast = b
            .emit_cast(target, value, true)?
            .ok_or(IrError::InvalidOperand)?;
        b.replace_uses(inst, cast)?;
        b.retire_siblings(&[inst])
    }
}

// Case labels built while the enum was opaque can be integer literals.
// Intern each as a boolean before changing the type of any remaining users.
fn canonicalize_bool_tag_constants(b: &mut IrBuilder<'_>, ty: InstId) -> Result<(), IrError> {
    let m = b.module();
    let mut literals = Vec::new();
    for edge in m.uses(ty)? {
        if let Some(lit) =
            m.match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == IrOp::IntLit)?
            && m.require(lit)?.full_type() == Some(ty)
        {
            literals.push(lit);
        }
    }
    for lit in literals {
        let value = b
            .module()
            .int_literal_value(Some(lit))?
            .ok_or(IrError::InvalidPayload)?;
        let canonical = b.get_bool_value(value != 0)?;
        b.replace_uses(lit, canonical)?;
        b.retire_siblings(&[lit])?;
    }
    Ok(())
}

pub fn lower_enum_type(
    module: &mut IrModule,
    _sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrError> {
    let mut work = vec![module.root()];
    let mut context = EnumTypeLowering::default();
    IrBuilder::new(module).transact(|b| {
        while let Some(id) = work.pop() {
            match b.module().require(id)?.op() {
                IrOp::EnumType => {
                    context
                        .lowered_type(b, id)?
                        .ok_or(IrError::InvalidInstruction)?;
                }
                IrOp::CastEnumToInt | IrOp::CastIntToEnum | IrOp::EnumCast => {
                    b.with_insert_location(InsertLocation::Before(id), |b| {
                        context.lower_cast(b, id)
                    })?;
                    continue;
                }
                _ => {}
            }
            // A node with only decorations has no last child. Otherwise
            // the native previous-sibling chain includes the decorations.
            let m = b.module();
            let mut child = m.require(id)?.last_decoration_or_child();
            if m.match_through_attributed_type(child, |op| {
                op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
            })?
            .is_some()
            {
                continue;
            }
            while let Some(next) = child {
                work.push(next);
                child = m.require(next)?.prev();
            }
        }
        for (ty, tag) in context.lowered {
            if b.module().require(tag)?.op() == IrOp::BoolType {
                canonicalize_bool_tag_constants(b, ty)?;
            }
            b.replace_uses(ty, tag)?;
        }
        Ok(())
    })
}
