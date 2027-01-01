// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-recursion.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashSet;

use crate::{
    artifact_desc_util::ArtifactDesc,
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::struct_fields,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};

#[derive(Clone, Copy)]
enum Traversal {
    Types,
    Functions,
}

struct Edge {
    target: InstId,
    site: InstId,
}

type Edges<'a> = Box<dyn Iterator<Item = Result<Edge, IrError>> + 'a>;

fn call_edge(m: &IrModule, inst: InstId) -> Result<Option<Edge>, IrError> {
    let Some(call) =
        m.match_id_through_attributed_type(Some(inst), |op| op.main_op() == IrOp::Call)?
    else {
        return Ok(None);
    };
    let callee = m
        .require(call)?
        .operands()
        .next()
        .ok_or(IrError::InvalidOperand)?;
    Ok(
        m.match_id_through_attributed_type(callee, |op| op.main_op() == IrOp::Func)?
            .map(|target| Edge { target, site: call }),
    )
}

impl Traversal {
    fn edges(self, m: &IrModule, id: InstId, site: InstId) -> Result<Edges<'_>, IrError> {
        match self {
            Self::Types => {
                if let Some(array) = m.match_through_attributed_type(Some(id), |op| {
                    op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                })? {
                    let element = array.operands().next().ok_or(IrError::InvalidOperand)?;
                    return Ok(Box::new(
                        element
                            .into_iter()
                            .map(move |target| Ok(Edge { target, site })),
                    ));
                }
                if let Some(structure) = m.match_id_through_attributed_type(Some(id), |op| {
                    op.main_op() == IrOp::StructType
                })? {
                    return Ok(Box::new(struct_fields(m, structure)?.filter_map(|field| {
                        field
                            .map(|(site, ty)| ty.map(|target| Edge { target, site }))
                            .transpose()
                    })));
                }
                Ok(Box::new(std::iter::empty()))
            }
            Self::Functions => {
                let insts = m.children(id)?.flat_map(move |block| {
                    m.children(block).expect("linked block belongs to module")
                });
                Ok(Box::new(
                    insts.filter_map(move |inst| call_edge(m, inst).transpose()),
                ))
            }
        }
    }

    // A back edge ends only the current invocation. Its caller resumes at
    // the next field or call, even if that invocation emitted a diagnostic.
    fn walk<E: From<IrError>>(
        self,
        m: &IrModule,
        root: InstId,
        checked: &mut HashSet<InstId>,
        mut report: impl FnMut(InstId, &Edge) -> Result<(), E>,
    ) -> Result<bool, E> {
        if !checked.insert(root) {
            return Ok(false);
        }
        let mut active = HashSet::from([root]);
        let mut stack = vec![(root, self.edges(m, root, root)?)];
        while let Some((current, edges)) = stack.last_mut() {
            if let Some(edge) = edges.next() {
                let edge = edge?;
                if active.contains(&edge.target) {
                    report(*current, &edge)?;
                    if *current == root {
                        return Ok(true);
                    }
                } else {
                    if checked.insert(edge.target) {
                        active.insert(edge.target);
                        stack.push((edge.target, self.edges(m, edge.target, edge.site)?));
                    }
                    continue;
                }
            }
            active.remove(current);
            stack.pop();
        }
        Ok(false)
    }

    fn check(self, m: &IrModule, sink: &mut DiagnosticSink) -> Result<(), IrDiagnosticError> {
        let (op, name, field) = match self {
            Self::Types => (IrOp::StructType, b"recursiveType".as_slice(), "typeName"),
            Self::Functions => (IrOp::Func, b"unsupportedRecursion".as_slice(), "callee"),
        };
        let mut checked = HashSet::new();
        for root in m.children(m.root())? {
            if m.require(root)?.op() != op {
                continue;
            }
            self.walk(
                m,
                root,
                &mut checked,
                |current, edge| -> Result<(), IrDiagnosticError> {
                    let ty = match self {
                        Self::Types => current,
                        Self::Functions => edge.target,
                    };
                    let subject = m.diagnostic_subject(ty)?;
                    let location = m.require(edge.site)?.source_loc;
                    emit_generated(
                        sink,
                        name,
                        &[
                            (field, DiagnosticValue::IrInst(&subject)),
                            ("location", DiagnosticValue::Location(location)),
                        ],
                    )?;
                    Ok(())
                },
            )?;
        }
        Ok(())
    }
}

/// The pinned query returns the outer invocation's result. Only a cycle
/// detected by that invocation changes the boolean. The module check also
/// diagnoses cycles detected while descending through nested types.
pub fn is_type_recursive(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Traversal::Types.walk(module, ty, &mut HashSet::new(), |_, _| Ok(()))
}

pub fn check_for_recursive_types(
    module: &IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    Traversal::Types.check(module, sink)
}

pub fn check_for_recursive_functions(
    module: &IrModule,
    target: i32,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    if !ArtifactDesc::for_compile_target(target).is_cpu_like_target() {
        Traversal::Functions.check(module, sink)?;
    }
    Ok(())
}
