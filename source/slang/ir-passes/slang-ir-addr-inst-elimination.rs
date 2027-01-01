// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-addr-inst-elimination.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_util::get_root_addr,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_system_shared::AddressSpace,
};
use std::collections::HashMap;

/// Only field and indexed addresses participate in aggregate updates. The
/// root-address eligibility check also looks through node-output records.
struct Path {
    root: InstId,
    steps: Vec<InstId>,
    keys: Vec<Option<InstId>>,
}

fn pointee(m: &IrModule, addr: InstId) -> Result<Option<InstId>, IrError> {
    let ty = m
        .require(addr)?
        .full_type()
        .ok_or(IrError::InvalidPayload)?;
    m.require(ty)?.checked_operand(0)
}

impl Path {
    fn new(m: &IrModule, mut addr: InstId) -> Result<Self, IrError> {
        let mut steps = Vec::new();
        let mut keys = Vec::new();
        loop {
            let inst = m.require(addr)?;
            if !matches!(inst.op(), IrOp::GetElementPtr | IrOp::FieldAddress) {
                break;
            }
            steps.push(addr);
            keys.push(inst.checked_operand(1)?);
            addr = inst.required_operand(0)?;
        }
        steps.reverse();
        keys.reverse();
        Ok(Self {
            root: addr,
            steps,
            keys,
        })
    }

    fn load(&self, b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        let mut value = b.emit_load(self.root)?;
        for (&addr, &key) in self.steps.iter().zip(&self.keys) {
            let op = if b.module().require(addr)?.op() == IrOp::GetElementPtr {
                IrOp::GetElement
            } else {
                IrOp::FieldExtract
            };
            let ty = pointee(b.module(), addr)?;
            value = b.emit_inst(op, ty, &[Some(value), key])?;
        }
        Ok(value)
    }

    fn store(&self, b: &mut IrBuilder<'_>, value: Option<InstId>) -> Result<(), IrError> {
        if self.keys.is_empty() {
            b.emit_store(self.root, value)?;
        } else {
            let old = b.emit_load(self.root)?;
            let update = b.emit_update_element_chain(old, &self.keys, value)?;
            b.emit_store(self.root, update)?;
        }
        Ok(())
    }
}

fn borrowed(op: IrOp) -> bool {
    op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
}

type Copies = HashMap<(InstId, InstId), InstId>;

fn reference(
    b: &mut IrBuilder<'_>,
    edge: UseId,
    path: &Path,
    copies: &mut Copies,
) -> Result<(), IrError> {
    let Some(root) = b
        .module()
        .match_id_through_attributed_type(Some(path.root), |op| op.main_op() == IrOp::Var)?
    else {
        return Ok(());
    };
    // Arguments pointing into the same variable must continue to alias.
    let copy = if let Some(&id) = copies.get(&(edge.user, root)) {
        id
    } else {
        b.set_insert_location(InsertLocation::Before(edge.user));
        let ty = b.module().data_type(root)?.ok_or(IrError::InvalidPayload)?;
        let copy = b.emit_var(b.module().require(ty)?.required_operand(0)?, None)?;
        let value = b.emit_load(root)?;
        b.emit_store(copy, value)?;
        b.set_insert_after(edge.user)?;
        let result = b.emit_load(copy)?;
        b.emit_store(root, result)?;
        copies.insert((edge.user, root), copy);
        copy
    };
    b.set_insert_location(InsertLocation::Before(edge.user));
    let address = b.emit_element_address_chain_impl(copy, &path.keys, None)?;
    b.set_use_exact(edge, Some(address))
}

fn call(
    b: &mut IrBuilder<'_>,
    addr: InstId,
    edge: UseId,
    copies: &mut Copies,
) -> Result<(), IrError> {
    let m = b.module();
    let root = get_root_addr(m, addr)?;
    if m.match_through_attributed_type(m.data_type(root)?, borrowed)?
        .is_some()
    {
        return Ok(());
    }
    let callee = m.require(edge.user)?.required_operand(0)?;
    let sig = m
        .match_id_through_attributed_type(m.data_type(callee)?, |op| {
            op.main_op() == IrOp::FuncType
        })?
        .ok_or(IrError::InvalidPayload)?;
    let UseSlot::Operand(slot) = edge.slot else {
        return Err(IrError::InvalidOperand);
    };
    let arg = slot.checked_sub(1).ok_or(IrError::InvalidOperand)?;
    let param = m
        .function_type_params(sig)?
        .nth(arg as usize)
        .ok_or(IrError::InvalidOperand)?;
    let param = m.unwrap_attributed_type(param)?;
    let path = Path::new(m, addr)?;
    if m.match_through_attributed_type(param, |op| op.main_op() == IrOp::RefParamType)?
        .is_some()
    {
        return reference(b, edge, &path, copies);
    }

    b.set_insert_location(InsertLocation::Before(edge.user));
    let temp = b.emit_var(
        pointee(b.module(), addr)?.ok_or(IrError::InvalidPayload)?,
        None,
    )?;
    let value = path.load(b)?;
    b.emit_store(temp, value)?;
    b.set_insert_after(edge.user)?;
    let result = b.emit_load(temp)?;
    path.store(b, Some(result))?;
    b.set_use_exact(edge, Some(temp))
}

fn eligible(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let root = get_root_addr(m, id)?;
    if m.match_through_attributed_type(m.data_type(root)?, |op| {
        borrowed(op) || op.main_op() == IrOp::RefParamType
    })?
    .is_some()
    {
        return Ok(false);
    }
    let Some(ptr) = m.match_through_attributed_type(m.data_type(id)?, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    else {
        return Ok(false);
    };
    let value = m.unwrap_attributed_type(ptr.checked_operand(0)?)?;
    let resolved = m
        .get_resolved_inst_for_decorations(value, false)?
        .ok_or(IrError::InvalidOperand)?;
    if m.find_decoration_matching(resolved, |op| {
        op.main_op() == IrOp::NonCopyableTypeDecoration
    })?
    .is_some()
    {
        return Ok(false);
    }
    Ok(m.pointer_type_address_and_layout(ptr)?.0 != AddressSpace::UserPointer as u64)
}

fn transform(
    b: &mut IrBuilder<'_>,
    addr: InstId,
    edge: UseId,
    copies: &mut Copies,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let m = b.module();
    let inst = m.require(edge.user)?;
    let op = inst.op();
    if m.match_through_attributed_type(Some(edge.user), |op| {
        op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
    })?
    .is_some()
    {
        return Ok(());
    }
    let loc = inst.source_loc;
    b.with_source_loc(loc, |b| {
        match op {
            IrOp::Load => {
                b.set_insert_location(InsertLocation::Before(edge.user));
                let value = Path::new(b.module(), addr)?.load(b)?;
                b.replace_uses(edge.user, value)?;
                b.retire_siblings(&[edge.user])?;
            }
            IrOp::Store => {
                b.set_insert_location(InsertLocation::Before(edge.user));
                let value = b.module().require(edge.user)?.checked_operand(1)?;
                Path::new(b.module(), addr)?.store(b, value)?;
                b.retire_siblings(&[edge.user])?;
            }
            IrOp::Call => call(b, addr, edge, copies)?,
            IrOp::GetElementPtr
            | IrOp::FieldAddress
            | IrOp::Unmodified
            | IrOp::DebugValue
            | IrOp::DebugDeclare
            | IrOp::GetOffsetPtr => {}
            _ => {
                if b.module()
                    .match_through_attributed_type(Some(edge.user), |op| {
                        op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
                    })?
                    .is_none()
                {
                    emit_generated(
                        sink,
                        b"unsupportedUseOfLValueForAutoDiff",
                        &[("location", DiagnosticValue::Location(loc))],
                    )?;
                }
            }
        }
        Ok(())
    })
}

/// Convert address operations to aggregate values for automatic differentiation.
/// Unsupported uses diagnose and leave the other rewrites in effect.
pub fn eliminate_address_insts(
    module: &mut IrModule,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut work = Vec::new();
    for block in module.children(func)? {
        for inst in module.children(block)? {
            if eligible(module, inst)? {
                work.push(inst)
            }
        }
    }
    IrBuilder::new(module).transact_result(|b| {
        let mut copies = Copies::new();
        for addr in work {
            // An earlier transformation can consume a pointer-valued load
            // that is itself queued. Its uses have already been redirected.
            if b.module().inst(addr).is_none() {
                continue;
            }
            let uses = b.module().uses(addr)?.collect::<Vec<_>>();
            for edge in uses {
                if b.module().used_value(edge) == Ok(Some(addr)) {
                    b.with_fresh_context(|b| transform(b, addr, edge, &mut copies, sink))?;
                }
            }
        }
        Ok(())
    })
}
