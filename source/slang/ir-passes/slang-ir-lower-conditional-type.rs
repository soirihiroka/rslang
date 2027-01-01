// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-conditional-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, InstPayload, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
};
use indexmap::{IndexMap, IndexSet};

#[derive(Clone, Copy)]
struct Lowered {
    ty: InstId,
    has_value: bool,
}

#[derive(Default)]
struct Context {
    types: IndexMap<InstId, Lowered>,
    empty: Option<InstId>,
}

fn conditional(m: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::ConditionalType)
}

impl Context {
    fn empty_struct(&mut self, b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        if let Some(ty) = self.empty {
            return Ok(ty);
        }
        b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
        let ty = b.create_struct_type()?;
        let name = b.get_string_value(b"_slang_Conditional_empty")?;
        b.add_decoration(ty, IrOp::NameHintDecoration, &[Some(name)])?;
        self.empty = Some(ty);
        Ok(ty)
    }

    // Resolve inner types first. A failed chain stays uncached so that each
    // consumer reports its own source location, regardless of traversal order.
    fn resolve(
        &mut self,
        b: &mut IrBuilder<'_>,
        sink: &mut DiagnosticSink,
        mut ty: InstId,
        loc: SourceLoc,
    ) -> Result<Option<Lowered>, IrDiagnosticError> {
        let mut outer = IndexSet::new();
        let mut result = loop {
            if let Some(info) = self.types.get(&ty) {
                break *info;
            }
            let m = b.module();
            let inst = m.require(ty)?;
            let literal = m.match_through_attributed_type(inst.checked_operand(1)?, |op| {
                matches!(op.main_op(), IrOp::BoolLit | IrOp::IntLit)
            })?;
            let Some(InstPayload::Integer(bits)) = literal.map(|v| v.payload()) else {
                let location = if loc.is_valid() { loc } else { inst.source_loc };
                emit_generated(
                    sink,
                    b"conditionalHasValueNotConstant",
                    &[("location", DiagnosticValue::Location(location))],
                )?;
                return Ok(None);
            };
            let has_value = *bits != 0;
            let lowered = if has_value {
                let value = inst.required_operand(0)?;
                if let Some(inner) = conditional(m, Some(value))? {
                    if !outer.insert(ty) {
                        return Err(IrError::CyclicDependency.into());
                    }
                    ty = inner;
                    continue;
                }
                value
            } else {
                self.empty_struct(b)?
            };
            let info = Lowered {
                ty: lowered,
                has_value,
            };
            self.types.insert(ty, info);
            break info;
        };
        // An outer true condition retains its value even when that value
        // is itself the empty representation of a false conditional.
        for parent in outer.into_iter().rev() {
            result.has_value = true;
            self.types.insert(parent, result);
        }
        Ok(Some(result))
    }

    fn process(
        &mut self,
        b: &mut IrBuilder<'_>,
        sink: &mut DiagnosticSink,
        id: InstId,
    ) -> Result<(), IrDiagnosticError> {
        let m = b.module();
        let inst = m.require(id)?;
        let loc = inst.source_loc;
        let replacement = match inst.op() {
            IrOp::ConditionalType => {
                self.resolve(b, sink, id, loc)?;
                return Ok(());
            }
            IrOp::MakeConditionalValue => {
                let Some(ty) = conditional(m, m.data_type(id)?)? else {
                    return Ok(());
                };
                let Some(info) = self.resolve(b, sink, ty, loc)? else {
                    return Ok(());
                };
                if info.has_value {
                    b.module().require(id)?.required_operand(0)?
                } else {
                    b.set_insert_location(InsertLocation::Before(id));
                    b.emit_make_struct(Some(info.ty), &[])?
                }
            }
            IrOp::GetConditionalValue => {
                let operand = inst.required_operand(0)?;
                let operand_ty = m.data_type(operand)?;
                let result = m.data_type(id)?;
                let present = if let Some(ty) = conditional(m, operand_ty)? {
                    let Some(info) = self.resolve(b, sink, ty, loc)? else {
                        return Ok(());
                    };
                    info.has_value
                } else {
                    operand_ty == result
                };
                if present {
                    operand
                } else {
                    b.set_insert_location(InsertLocation::Before(id));
                    b.get_poison(result)?
                }
            }
            _ => return Ok(()),
        };
        b.replace_uses(id, replacement)?;
        b.retire_siblings(&[id])?;
        Ok(())
    }
}

pub fn lower_conditional_type(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        let mut context = Context::default();
        b.process_all_insts(|b, id| context.process(b, sink, id))?;
        for (old, info) in context.types {
            b.replace_uses(old, info.ty)?;
        }
        Ok(())
    })
}
