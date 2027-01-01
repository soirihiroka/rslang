// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-any-value-inference.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_layout::{LayoutError, LayoutTarget, natural_layout_in_builder},
    ir_util::{is_com_interface_type, struct_field_types},
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use indexmap::{IndexMap, IndexSet};
use petgraph::{
    algo::tarjan_scc,
    graph::{DiGraph, NodeIndex},
};
use std::collections::{HashMap, HashSet};

fn dependencies(
    m: &IrModule,
    ty: InstId,
    interfaces: &IndexMap<InstId, NodeIndex>,
) -> Result<Vec<InstId>, IrError> {
    let mut visited = HashSet::new();
    let mut stack = vec![ty];
    let mut deps = Vec::new();
    while let Some(ty) = stack.pop() {
        if !visited.insert(ty) {
            continue;
        }
        let inst = m.require(ty)?;
        let start = stack.len();
        match inst.op() {
            IrOp::InterfaceType => {
                if interfaces.contains_key(&ty) {
                    deps.push(ty);
                }
            }
            IrOp::StructType => {
                for field in struct_field_types(m, ty)? {
                    stack.push(field?.ok_or(IrError::InvalidOperand)?);
                }
            }
            IrOp::PtrType
            | IrOp::IntPtrType
            | IrOp::UIntPtrType
            | IrOp::RawPointerType
            | IrOp::NativePtrType
            | IrOp::ComPtrType
            | IrOp::PseudoPtrType
            | IrOp::RTTIPointerType
            | IrOp::OutParamType
            | IrOp::BorrowInOutParamType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::NativeStringType
            | IrOp::FuncType => {}
            _ => {
                for operand in inst.operands() {
                    if let Some(child) =
                        m.match_id_through_attributed_type(operand, is_ir_type_op)?
                    {
                        stack.push(child);
                    }
                }
            }
        }
        stack[start..].reverse();
    }
    Ok(deps)
}

fn implementations(m: &IrModule, interface: InstId) -> Result<Vec<InstId>, IrError> {
    let mut result = Vec::new();
    for usage in m.uses(interface)? {
        let Some(ty) = m.match_id_through_attributed_type(Some(usage.user), |op| {
            op.main_op() == IrOp::WitnessTableType
        })?
        else {
            continue;
        };
        if m.require(ty)?.checked_operand(0)? != Some(interface) {
            continue;
        }
        for user in m.uses(ty)? {
            let Some(table) = m.match_id_through_attributed_type(Some(user.user), |op| {
                op.main_op() == IrOp::WitnessTable
            })?
            else {
                continue;
            };
            if m.data_type(table)? != Some(ty) {
                continue;
            }
            let concrete = m.require(table)?.required_operand(0)?;
            if m.require(concrete)?.parent() == Some(m.root()) {
                result.push(concrete);
            }
        }
    }
    Ok(result)
}

struct Analysis {
    implementations: IndexMap<InstId, Vec<InstId>>,
    dependencies: HashMap<InstId, Vec<InstId>>,
    component: HashMap<InstId, usize>,
    order: Vec<InstId>,
}

impl Analysis {
    fn build(m: &IrModule) -> Result<Self, IrError> {
        let mut implemented = HashSet::new();
        for id in m.children(m.root())? {
            if m.require(id)?.op() == IrOp::WitnessTable {
                let ty = m
                    .match_id_through_attributed_type(m.data_type(id)?, |op| {
                        op.main_op() == IrOp::WitnessTableType
                    })?
                    .ok_or(IrError::InvalidOperand)?;
                implemented.insert(m.require(ty)?.required_operand(0)?);
            }
        }
        let mut graph = DiGraph::<InstId, ()>::new();
        let mut nodes = IndexMap::new();
        for id in m.children(m.root())? {
            let Some(interface) = m.match_id_through_attributed_type(Some(id), |op| {
                op.main_op() == IrOp::InterfaceType
            })?
            else {
                continue;
            };
            if !implemented.contains(&interface)
                || is_com_interface_type(m, Some(interface))?
                || m.find_decoration_matching(interface, |op| {
                    op.main_op() == IrOp::BuiltinDecoration
                })?
                .is_some()
            {
                continue;
            }
            nodes
                .entry(interface)
                .or_insert_with(|| graph.add_node(interface));
        }
        let mut by_interface = IndexMap::new();
        let mut by_type = HashMap::new();
        for (&interface, &node) in &nodes {
            let types = implementations(m, interface)?;
            let mut deps = IndexSet::new();
            for &ty in &types {
                let children = match by_type.entry(ty) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(dependencies(m, ty, &nodes)?)
                    }
                };
                deps.extend(children.iter().copied().filter(|&id| id != interface));
            }
            // DiGraph traverses the most recently added edge first.
            for dependency in deps.into_iter().rev() {
                graph.add_edge(node, nodes[&dependency], ());
            }
            by_interface.insert(interface, types);
        }
        // Tarjan yields components in dependency-first order. On acyclic
        // inputs this is the native postorder used for size inference.
        let mut component = HashMap::new();
        let mut order = Vec::new();
        for (i, group) in tarjan_scc(&graph).into_iter().enumerate() {
            for node in group {
                component.insert(graph[node], i);
                order.push(graph[node]);
            }
        }
        Ok(Self {
            implementations: by_interface,
            dependencies: by_type,
            component,
            order,
        })
    }

    fn circular(&self, interface: InstId, ty: InstId) -> bool {
        self.dependencies[&ty]
            .iter()
            .any(|dep| self.component[dep] == self.component[&interface])
    }
}

/// Report circular implementations before specialization can traverse their witnesses.
pub fn diagnose_circular_conformances(
    m: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let analysis = Analysis::build(m)?;
    for (&interface, types) in &analysis.implementations {
        let mut count = 0;
        for &ty in types {
            if analysis.circular(interface, ty) {
                let concrete = m.diagnostic_subject(ty)?;
                let name = m.diagnostic_subject(interface)?;
                emit_generated(
                    sink,
                    b"circularConformance",
                    &[
                        ("type", DiagnosticValue::IrInst(&concrete)),
                        ("interfaceType", DiagnosticValue::IrInst(&name)),
                        (
                            "location",
                            DiagnosticValue::Location(m.require(ty)?.source_loc),
                        ),
                    ],
                )?;
                count += 1;
            }
        }
        if count > 0 && count == types.len() {
            let name = m.diagnostic_subject(interface)?;
            emit_generated(
                sink,
                b"cyclicInterfaceDependency",
                &[("interfaceType", DiagnosticValue::IrInst(&name))],
            )?;
        }
    }
    Ok(())
}

fn size_decoration(m: &IrModule, interface: InstId) -> Result<Option<(InstId, i64)>, IrError> {
    m.find_decoration_matching(interface, |op| op.main_op() == IrOp::AnyValueSizeDecoration)?
        .map(|id| Ok((id, m.int_value(m.require(id)?.required_operand(0)?)?)))
        .transpose()
}

fn measure(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    sink: &mut DiagnosticSink,
    ty: InstId,
    limit: i64,
) -> Result<i64, IrDiagnosticError> {
    let size = match natural_layout_in_builder(b, target, ty) {
        Ok(layout) => layout.size,
        Err(LayoutError::Ir(error)) => return Err(error.into()),
        // The native query leaves its zero-initialized output on failure.
        Err(LayoutError::Unavailable | LayoutError::RecursiveType | LayoutError::Indeterminate) => {
            0
        }
    };
    if size > limit {
        let concrete = b.module().diagnostic_subject(ty)?;
        let loc = b.module().require(ty)?.source_loc;
        emit_generated(
            sink,
            b"typeDoesNotFitAnyValueSize",
            &[
                ("type", DiagnosticValue::IrInst(&concrete)),
                ("location", DiagnosticValue::Location(loc)),
            ],
        )?;
        emit_generated(
            sink,
            b"typeAndLimit",
            &[
                ("type", DiagnosticValue::IrInst(&concrete)),
                ("size", DiagnosticValue::Integer(size)),
                ("limit", DiagnosticValue::Integer(limit)),
                ("location", DiagnosticValue::Location(loc)),
            ],
        )?;
    }
    Ok(size)
}

fn add_size(b: &mut IrBuilder<'_>, interface: InstId, size: i64) -> Result<(), IrError> {
    let value = b.get_default_int_value(size)?;
    b.add_decoration(interface, IrOp::AnyValueSizeDecoration, &[Some(value)])?;
    Ok(())
}

/// Compute storage sizes in dependency order. A direct self-reference can
/// be measured once the other implementations establish an initial size.
pub fn infer_any_value_size_where_necessary(
    module: &mut IrModule,
    target: LayoutTarget,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let analysis = Analysis::build(module)?;
    for (&interface, types) in &analysis.implementations {
        let mut only_self = !types.is_empty();
        for ty in types {
            let deps = &analysis.dependencies[ty];
            if deps.iter().any(|&dep| {
                dep != interface && analysis.component[&dep] == analysis.component[&interface]
            }) {
                return Ok(());
            }
            only_self &= deps.contains(&interface);
        }
        if only_self {
            return Ok(());
        }
    }
    IrBuilder::new(module).transact_result(|b| {
        for &interface in &analysis.order {
            let existing = size_decoration(b.module(), interface)?;
            let limit = existing.map_or(isize::MAX as i64, |(_, size)| size);
            let mut max_size = -1;
            for recursive in [false, true] {
                for &ty in &analysis.implementations[&interface] {
                    if analysis.dependencies[&ty].contains(&interface) == recursive {
                        max_size = max_size.max(measure(b, target, sink, ty, limit)?);
                    }
                }
                if max_size < 0 {
                    continue;
                }
                if let Some((decor, size)) = size_decoration(b.module(), interface)? {
                    if !recursive || size >= max_size {
                        continue;
                    }
                    b.retire_siblings(&[decor])?;
                }
                add_size(b, interface, max_size)?;
            }
        }
        Ok(())
    })
}
