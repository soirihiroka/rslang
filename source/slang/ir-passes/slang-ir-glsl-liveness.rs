// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-glsl-liveness.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    type_system_shared::{AccessQualifier, AddressSpace},
};
use std::collections::HashMap;

struct Entry {
    name: InstId,
    opcode: InstId,
    functions: HashMap<Option<InstId>, InstId>,
}

impl Entry {
    fn new(b: &mut IrBuilder<'_>, name: &[u8], opcode: i64) -> Result<Self, IrError> {
        Ok(Self {
            name: b.get_string_value(name)?,
            opcode: b.get_default_int_value(opcode)?,
            functions: HashMap::new(),
        })
    }

    fn function(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: Option<InstId>,
        literal: InstId,
    ) -> Result<InstId, IrError> {
        if let Some(&func) = self.functions.get(&ty) {
            return Ok(func);
        }
        let reference =
            b.get_ref_param_type(ty, AccessQualifier::ReadWrite, AddressSpace::Generic)?;
        let func = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(void, &[reference, literal], None)?;
        b.set_data_type(func, sig)?;
        b.add_decoration(func, IrOp::NameHintDecoration, &[Some(self.name)])?;
        b.add_decoration(func, IrOp::SPIRVOpDecoration, &[Some(self.opcode)])?;
        self.functions.insert(ty, func);
        Ok(func)
    }
}

/// Lower markers to GLSL declarations for SPIR-V OpLifetimeStart and
/// OpLifetimeEnd. Each kind shares a declaration per referenced type.
pub fn apply_glsl_liveness(m: &mut IrModule) -> Result<(), IrError> {
    let mut markers = Vec::new();
    for global in m.children(m.root())? {
        let Some(func) =
            m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        for block in m.children(func)? {
            for id in m.children(block)? {
                if let Some(marker) = m.match_id_through_attributed_type(Some(id), |op| {
                    op.is_in(IrOp::FirstLiveRangeMarker, IrOp::LastLiveRangeMarker)
                })? {
                    markers.push(marker);
                }
            }
        }
    }
    if markers.is_empty() {
        return Ok(());
    }
    IrBuilder::new(m).transact(|b| {
        let int = b.get_type(IrOp::IntType, &[])?;
        let literal = b.get_type(IrOp::SPIRVLiteralType, &[Some(int)])?;
        let zero = b.get_int_value(int, 0)?;
        let mut start = Entry::new(b, b"livenessStart", 256)?;
        let mut end = Entry::new(b, b"livenessEnd", 257)?;
        for marker in markers {
            let m = b.module();
            let inst = m.require(marker)?;
            let entry = match inst.op() {
                IrOp::LiveRangeStart => &mut start,
                IrOp::LiveRangeEnd => &mut end,
                _ => unreachable!(),
            };
            let arg = inst.required_operand(0)?;
            let ty = m.data_type(arg)?.ok_or(IrError::InvalidPayload)?;
            let ty = if m.require(ty)?.op() == IrOp::PtrType {
                m.require(ty)?.checked_operand(0)?
            } else {
                Some(ty)
            };
            let func = entry.function(b, ty, literal)?;
            b.set_insert_after(marker)?;
            let void = b.get_type(IrOp::VoidType, &[])?;
            b.emit_call(Some(void), func, &[Some(arg), Some(zero)])?;
            b.retire_siblings(&[marker])?;
        }
        Ok(())
    })
}
