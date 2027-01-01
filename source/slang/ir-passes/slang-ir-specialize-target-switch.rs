// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-target-switch.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilityName, CapabilitySet},
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_dce::eliminate_dead_code_from,
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::HashSet;

fn code_value(m: &IrModule, id: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(id, |op| {
        op.is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        )
    })
}

fn select_case(
    m: &IrModule,
    target: &CapabilitySet,
    switch: InstId,
    sink: &mut DiagnosticSink,
) -> Result<Option<InstId>, IrDiagnosticError> {
    let inst = m.require(switch)?;
    let mut best = CapabilitySet::make_invalid();
    let mut chosen = None;
    let mut failed_implication = false;
    let mut operands = inst.operands();
    operands.next().ok_or(IrError::InvalidOperand)?;
    while let (Some(value), Some(block)) = (operands.next(), operands.next()) {
        let name = m.capability_name_from_literal(value.ok_or(IrError::InvalidOperand)?)?;
        if target.is_incompatible_with_name(name) {
            continue;
        }
        let candidate = if name == CapabilityName::INVALID {
            CapabilitySet::make_empty()
        } else {
            CapabilitySet::from_capability(name)
        };
        let mut equal = false;
        if candidate.is_better_for_target(&best, target, &mut equal) {
            if target.at_least_one_set_implied_in_other(&candidate) || candidate.is_empty() {
                chosen = block;
                best = candidate;
            } else {
                failed_implication = true;
            }
        }
    }
    // A switch naming only unrelated targets is allowed to have no match.
    if chosen.is_none() && failed_implication {
        let profile = target.diagnostic_text();
        emit_generated(
            sink,
            b"profileIncompatibleWithTargetSwitch",
            &[
                ("profile", DiagnosticValue::Bytes(&profile)),
                ("location", DiagnosticValue::Location(inst.source_loc)),
            ],
        )?;
    }
    Ok(chosen)
}

fn specialize(
    b: &mut IrBuilder<'_>,
    target: &CapabilitySet,
    mut code: InstId,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let m = b.module();
    let mut seen = HashSet::new();
    while m.require(code)?.op().main_op() == IrOp::Generic {
        if !seen.insert(code) {
            return Err(IrError::CyclicDependency.into());
        }
        let Some(inner) = code_value(m, m.generic_return_value(code)?)? else {
            break;
        };
        code = inner;
    }
    let mut changed = false;
    let blocks = m.children(code)?.collect::<Vec<_>>();
    for block in blocks {
        let m = b.module();
        let Some(switch) = m
            .match_id_through_attributed_type(m.block_terminator(block)?, |op| {
                op.main_op() == IrOp::TargetSwitch
            })?
        else {
            continue;
        };
        let selected = select_case(m, target, switch, sink)?;
        b.set_insert_location(InsertLocation::Before(switch));
        if let Some(selected) = selected {
            b.emit_branch(selected, &[])?;
        } else {
            b.emit_missing_return()?;
        }
        b.retire_siblings(&[switch])?;
        changed = true;
    }
    if changed {
        eliminate_dead_code_from(b, code, Default::default())?;
    }
    Ok(())
}

/// Use the target request's resolved capability set for every switch.
pub fn specialize_target_switch(
    target: &CapabilitySet,
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(module).transact_result(|b| {
        let mut current = b.module().children(b.module().root())?.next();
        while let Some(id) = current {
            if let Some(code) = code_value(b.module(), Some(id))? {
                specialize(b, target, code, sink)?;
            }
            current = b.module().require(id)?.next();
        }
        Ok(())
    })
}
