// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-eliminate-undefined-opaque-handles.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, UseId},
    ir_insts_info::IrOp,
    ir_specialize_function_call::{
        FunctionCallSpecializeCondition, SpecializationTarget,
        is_argument_suitable_for_specialization, specialize_function_calls,
    },
    ir_util::{is_image_sampler_or_acceleration_structure_type, over_all_blocks},
    legalize_types::find_best_source_loc_from_uses,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use indexmap::IndexSet;

fn undefined(m: &IrModule, id: Option<InstId>) -> Result<bool, IrError> {
    let Some(id) = id else { return Ok(false) };
    Ok(m.match_through_attributed_type(Some(id), |op| {
        op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
    })?
    .is_some()
        && is_image_sampler_or_acceleration_structure_type(m, m.data_type(id)?)?)
}

fn handles(m: &mut IrModule) -> Result<Vec<InstId>, IrError> {
    // Hoistable poison lives at module scope. Uninitialized loads are local.
    let mut found = Vec::new();
    for global in m.children(m.root())? {
        if undefined(m, Some(global))? {
            found.push(global);
        }
    }
    over_all_blocks(&mut IrBuilder::new(m), |b, block| {
        for id in b.module().children(block)? {
            if undefined(b.module(), Some(id))? {
                found.push(id);
            }
        }
        Ok(())
    })?;
    Ok(found)
}

fn combined(m: &IrModule, id: Option<InstId>) -> Result<Option<[Option<InstId>; 2]>, IrError> {
    let Some(pair) =
        m.match_through_attributed_type(id, |op| op.main_op() == IrOp::MakeCombinedTextureSampler)?
    else {
        return Ok(None);
    };
    Ok(Some([pair.checked_operand(0)?, pair.checked_operand(1)?]))
}

struct HandleArgument;
impl FunctionCallSpecializeCondition for HandleArgument {
    fn does_param_want_specialization(
        &mut self,
        m: &mut IrModule,
        _param: InstId,
        value: Option<InstId>,
        _call: InstId,
    ) -> Result<bool, IrError> {
        if undefined(m, value)? {
            return Ok(true);
        }
        let Some([texture, sampler]) = combined(m, value)? else {
            return Ok(false);
        };
        Ok(undefined(m, texture)? || undefined(m, sampler)?)
    }

    fn is_param_suitable_for_specialization(
        &mut self,
        m: &mut IrModule,
        _param: InstId,
        value: InstId,
    ) -> Result<bool, IrError> {
        if undefined(m, Some(value))? {
            return Ok(true);
        }
        let Some(operands) = combined(m, Some(value))? else {
            return Ok(false);
        };
        for operand in operands {
            if !undefined(m, operand)?
                && !is_argument_suitable_for_specialization(
                    m,
                    operand.ok_or(IrError::InvalidOperand)?,
                )?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn replace_access(b: &mut IrBuilder<'_>, operation: InstId) -> Result<(), IrError> {
    let inst = b.module().require(operation)?;
    if inst.first_use().is_some() {
        let ty = inst.full_type();
        b.set_insert_location(InsertLocation::Before(operation));
        let result = b.emit_load_from_uninitialized_memory(ty)?;
        b.replace_uses(operation, result)?;
    }
    let mut deferred = Vec::new();
    b.detach_dead_subtree(operation, &mut deferred)?;
    b.retire_deferred(deferred)
}

fn rewrite(b: &mut IrBuilder<'_>, work: &mut IndexSet<InstId>, edge: UseId) -> Result<(), IrError> {
    let m = b.module();
    if let Some(operand) = m.match_id_through_attributed_type(Some(edge.user), |op| {
        op.is_in(IrOp::FirstSPIRVAsmOperand, IrOp::LastSPIRVAsmOperand)
    })? {
        let node = m.require(operand)?;
        if node.op().main_op() != IrOp::SPIRVAsmOperandInst {
            return Ok(());
        }
        let value = m.used_value(edge)?.ok_or(IrError::InvalidOperand)?;
        if !is_image_sampler_or_acceleration_structure_type(m, m.data_type(value)?)? {
            return Ok(());
        }
        let block = m
            .match_id_through_attributed_type(node.parent(), |op| op.main_op() == IrOp::SPIRVAsm)?
            .ok_or(IrError::InvalidControlFlow)?;
        if m.find_decoration(block, IrOp::AssumeValidResourceOperandsDecoration)?
            .is_some()
        {
            replace_access(b, block)?;
        }
        return Ok(());
    }
    if let Some(pair) = m.match_id_through_attributed_type(Some(edge.user), |op| {
        op.main_op() == IrOp::MakeCombinedTextureSampler
    })? {
        work.insert(pair);
        return Ok(());
    }
    if let Some(node) = m.match_through_attributed_type(Some(edge.user), |op| {
        matches!(
            op.main_op(),
            IrOp::ImageSubscript
                | IrOp::ImageLoad
                | IrOp::ImageStore
                | IrOp::ImageGatherOffset
                | IrOp::SubpassLoad
        ) || op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
    })? {
        let subscript = node.op().main_op() == IrOp::ImageSubscript;
        let atomic = node
            .op()
            .is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation);
        let accessed = node.checked_operand(0)?;
        if !subscript && !atomic && accessed.is_none() {
            return Ok(());
        }
        // Only the image or atomic pointer can refer to the tracked handle.
        if accessed != m.used_value(edge)? {
            return Err(IrError::InvalidOperand);
        }
        if subscript {
            work.insert(edge.user);
        } else {
            replace_access(b, edge.user)?;
        }
    }
    Ok(())
}

pub fn eliminate_undefined_opaque_handles(
    module: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<(), IrDiagnosticError> {
    if handles(module)?.is_empty() {
        return Ok(());
    }
    while specialize_function_calls(module, target, &mut HandleArgument)? {}
    let mut work = handles(module)?.into_iter().collect::<IndexSet<_>>();
    IrBuilder::new(module).transact(|b| {
        let mut index = 0;
        while let Some(&id) = work.get_index(index) {
            index += 1;
            b.traverse_uses(id, |b, edge| rewrite(b, &mut work, edge))?;
        }
        Ok(())
    })?;
    Ok(())
}

pub fn diagnose_undefined_opaque_handles(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    for id in handles(module)? {
        let ty = module.diagnostic_subject(module.data_type(id)?)?;
        let loc = find_best_source_loc_from_uses(module, id)?;
        emit_generated(
            sink,
            b"useOfUninitializedOpaqueHandle",
            &[
                ("handleType", DiagnosticValue::IrInst(&ty)),
                ("location", DiagnosticValue::Location(loc)),
            ],
        )?;
    }
    Ok(())
}
