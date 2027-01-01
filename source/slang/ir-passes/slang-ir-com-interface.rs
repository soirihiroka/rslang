// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-com-interface.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_desc_util::ArtifactStyle,
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_lower_com_methods::{is_com_interface, lower_com_methods},
};

fn can_replace(op: IrOp) -> bool {
    !matches!(
        op,
        IrOp::WitnessTableIDType
            | IrOp::WitnessTableType
            | IrOp::RTTIPointerType
            | IrOp::RTTIHandleType
            | IrOp::ComPtrType
            | IrOp::NativePtrType
    )
}

pub fn lower_com_interfaces(
    module: &mut IrModule,
    style: ArtifactStyle,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    lower_com_methods(module, sink)?;
    let root = module.root();
    let mut interfaces = Vec::new();
    for child in module.children(root)? {
        if let Some(id) = module.match_id_through_attributed_type(Some(child), |op| {
            op.main_op() == IrOp::InterfaceType
        })? && is_com_interface(module, id)?
        {
            interfaces.push(id);
        }
    }
    IrBuilder::new(module).transact(|b| -> Result<(), IrError> {
        b.set_insert_location(InsertLocation::AtEnd(root));
        for interface in interfaces {
            let mut uses = Vec::new();
            // Snapshot old uses before constructing the pointer, which uses
            // the same interface as its pointee.
            for edge in b.module().uses(interface)? {
                if can_replace(b.module().require(edge.user)?.op()) {
                    uses.push(edge);
                }
            }
            if uses.is_empty() {
                continue;
            }
            let op = if style == ArtifactStyle::Host {
                IrOp::ComPtrType
            } else {
                IrOp::NativePtrType
            };
            let ptr = b.get_type(op, &[Some(interface)])?;
            for edge in uses {
                b.replace_operand(edge, Some(ptr))?;
            }
        }
        Ok(())
    })?;
    Ok(())
}
