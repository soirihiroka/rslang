// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-specialize-generic-with-existential.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

fn is_existential_derived(m: &IrModule, mut id: InstId) -> Result<bool, IrError> {
    for depth in 0..=16 {
        let inst = m.require(id)?;
        match inst.op() {
            IrOp::InterfaceType
            | IrOp::ExtractExistentialType
            | IrOp::ExtractExistentialWitnessTable
            | IrOp::MakeExistential => return Ok(true),
            IrOp::TypeEqualityWitness => {
                let ty = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                return Ok(m
                    .match_through_attributed_type(ty, |op| op.main_op() == IrOp::InterfaceType)?
                    .is_some());
            }
            IrOp::LookupWitnessMethod | IrOp::BuiltinCast => {
                let operand = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                if depth == 16 {
                    return Ok(false);
                }
                id = operand.ok_or(IrError::InvalidOperand)?;
            }
            _ => return Ok(false),
        }
    }
    Ok(false)
}

fn specialization_to_mark(m: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    let candidate = if let Some(call) =
        m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
    {
        call.operands().next().ok_or(IrError::InvalidOperand)?
    } else {
        Some(id)
    };
    let Some(spec) =
        m.match_id_through_attributed_type(candidate, |op| op.main_op() == IrOp::Specialize)?
    else {
        return Ok(None);
    };
    let mut operands = m.require(spec)?.operands();
    operands.next().ok_or(IrError::InvalidOperand)?;
    for arg in operands {
        if is_existential_derived(m, arg.ok_or(IrError::InvalidOperand)?)? {
            return Ok(Some(spec));
        }
    }
    Ok(None)
}

/// Mark each witnessed specialization occurrence, including repeated calls
/// with the same callee. Specialization and type flow issue the diagnostics.
pub fn add_decorations_for_generics_specialized_with_existentials(
    module: &mut IrModule,
    _sink: &mut DiagnosticSink,
) -> Result<(), IrError> {
    let mut pending = vec![module.root()];
    let mut marks = Vec::new();
    while let Some(id) = pending.pop() {
        if let Some(code) = module.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })? {
            for block in module.children(code)? {
                for inst in module.children(block)? {
                    if let Some(spec) = specialization_to_mark(module, inst)? {
                        marks.push(spec);
                    }
                }
            }
        }
        let start = pending.len();
        pending.extend(module.decorations_and_children(id)?);
        pending[start..].reverse();
    }
    IrBuilder::new(module).transact(|builder| {
        for spec in marks {
            builder.add_decoration(
                spec,
                IrOp::DisallowSpecializationWithExistentialsDecoration,
                &[],
            )?;
        }
        Ok(())
    })
}
