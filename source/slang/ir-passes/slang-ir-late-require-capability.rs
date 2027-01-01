// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-late-require-capability.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilitySet, atom_set_diagnostic_text},
    compiler_options::{CompilerOptionName, CompilerOptionSet},
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrDiagnosticError, IrModule},
    ir_call_graph::{EntryPointReferenceGraph, build_entry_point_reference_graph},
    ir_insts_info::IrOp,
    profile::Profile,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    uint_set::UIntSet,
};
use std::collections::HashSet;

struct Context<'a> {
    target: &'a CapabilitySet,
    options: &'a CompilerOptionSet,
    sink: &'a mut DiagnosticSink,
    diagnosed: HashSet<(InstId, Vec<u8>)>,
}

impl Context<'_> {
    fn check(
        &mut self,
        m: &IrModule,
        entry: InstId,
        profile: Profile,
        id: InstId,
    ) -> Result<(), IrDiagnosticError> {
        let mut available = self.target.clone();
        let stage = profile.capability_name();
        let inst = m.require(id)?;
        let mut required = m.capability_value(inst.required_operand(0)?)?;
        available.join(&stage);
        required.join(&stage);
        if available.at_least_one_set_implied_in_other(&required) {
            return Ok(());
        }

        // Slang reports only the difference between the first two alternatives.
        let mut delta = UIntSet::default();
        if let (Some(have), Some(need)) =
            (available.atom_sets().next(), required.atom_sets().next())
        {
            delta.calc_subtract(need, have);
        }
        let missing = atom_set_diagnostic_text(&delta);
        if !self.diagnosed.insert((entry, missing.clone())) {
            return Ok(());
        }
        let mut name = Vec::new();
        m.append_diagnostic_arg(Some(entry), &mut name)?;
        let diagnostic: &[u8] = if self
            .options
            .get_bool_option(CompilerOptionName::RestrictiveCapabilityCheck)
        {
            b"profileImplicitlyUpgradedRestrictive"
        } else {
            b"profileImplicitlyUpgraded"
        };
        emit_generated(
            self.sink,
            diagnostic,
            &[
                ("entryPoint", DiagnosticValue::Bytes(&name)),
                (
                    "profile",
                    DiagnosticValue::Bytes(self.options.profile().name()),
                ),
                ("capabilities", DiagnosticValue::Bytes(&missing)),
                (
                    "location",
                    DiagnosticValue::Location(m.require(entry)?.source_loc),
                ),
            ],
        )?;
        emit_generated(
            self.sink,
            b"seeCallOfFunc",
            &[
                ("name", DiagnosticValue::Bytes(b"__requireCapability")),
                ("location", DiagnosticValue::Location(inst.source_loc)),
            ],
        )?;
        m.diagnose_call_stack(id, self.sink)
    }
}

/// Check reachable late requirements with the target capabilities and option
/// set from the code generation context. Consume directives even when ignored.
pub fn process_late_require_capability_insts(
    module: &mut IrModule,
    target: &CapabilitySet,
    options: &CompilerOptionSet,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut graph = EntryPointReferenceGraph::new();
    build_entry_point_reference_graph(&mut graph, module)?;
    let mut context = Context {
        target,
        options,
        sink,
        diagnosed: HashSet::new(),
    };
    IrBuilder::new(module).transact_result(|b| {
        let mut global = b.module().children(b.module().root())?.next();
        while let Some(id) = global {
            let m = b.module();
            global = m.require(id)?.next();
            let Some(func) =
                m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            else {
                continue;
            };
            let mut remove = Vec::new();
            for block in m.children(func)? {
                for child in m.children(block)? {
                    let Some(inst) = m.match_id_through_attributed_type(Some(child), |op| {
                        op.main_op() == IrOp::LateRequireCapability
                    })?
                    else {
                        continue;
                    };
                    remove.push(inst);
                    if options.get_bool_option(CompilerOptionName::IgnoreCapabilities) {
                        continue;
                    }
                    if let Some(entries) = graph.get(&func) {
                        for &entry in entries {
                            if let Some(profile) = m.entry_point_profile(entry)? {
                                context.check(m, entry, profile, inst)?;
                            }
                        }
                    }
                }
            }
            if !remove.is_empty() {
                b.retire_siblings(&remove)?;
            }
        }
        Ok(())
    })
}
