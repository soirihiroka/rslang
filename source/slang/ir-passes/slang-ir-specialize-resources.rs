// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-resources.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_clone::{IrCloneEnv, clone_inst_decorations_and_children_from},
    ir_inline::inline_call,
    ir_insts_info::IrOp,
    ir_layout::{is_cuda_target, is_d3d_target, is_metal_target},
    ir_missing_return::{is_khronos_target, is_wgpu_target},
    ir_specialize_function_call::{
        FunctionCallSpecializeCondition, SpecializationTarget,
        is_argument_suitable_for_specialization, specialize_function_calls,
    },
    ir_specialize_resource_selections::specialize_resource_selections,
    ir_ssa_simplification::{IrSimplificationOptions, simplify_ir},
    ir_util::{
        has_generic_assembly_implementation,
        is_resource_value_or_array_type_supported_for_per_invocation_replacement,
    },
    type_system_shared::{
        RESOURCE_ACCESS_RASTERIZER_ORDERED, RESOURCE_ACCESS_READ_WRITE, RESOURCE_ACCESS_WRITE_ONLY,
        TEXTURE_ACCESS_PARAMETER_INDEX,
    },
};
use indexmap::IndexSet;
use std::collections::{HashMap, HashSet};

type ResultIr<T> = Result<T, IrError>;
fn matches_type(m: &IrModule, ty: Option<InstId>, f: impl Fn(IrOp) -> bool) -> ResultIr<bool> {
    Ok(m.match_through_attributed_type(ty, |op| f(op.main_op()))?
        .is_some())
}
fn writable(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    let Some(tex) = m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::TextureType)?
    else {
        return Ok(false);
    };
    let Some(id) = m.match_id_through_attributed_type(
        tex.checked_operand(TEXTURE_ACCESS_PARAMETER_INDEX as usize)?,
        |op| op == IrOp::IntLit,
    )?
    else {
        return Ok(false);
    };
    Ok([
        RESOURCE_ACCESS_READ_WRITE,
        RESOURCE_ACCESS_RASTERIZER_ORDERED,
        RESOURCE_ACCESS_WRITE_ONLY,
    ]
    .map(i64::from)
    .contains(&m.int_value(id)?))
}
fn buffer(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstHLSLStructuredBufferTypeBase,
        IrOp::LastHLSLStructuredBufferTypeBase,
    ) || op.is_in(
        IrOp::FirstByteAddressBufferTypeBase,
        IrOp::LastByteAddressBufferTypeBase,
    )
}
fn uniform_group(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstUniformParameterGroupType,
        IrOp::LastUniformParameterGroupType,
    )
}
fn sampler(op: IrOp) -> bool {
    op.is_in(
        IrOp::FirstSamplerStateTypeBase,
        IrOp::LastSamplerStateTypeBase,
    )
}
fn resource_output(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    matches_type(m, m.unwrap_array(ty)?, |op| {
        op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
            || uniform_group(op)
            || buffer(op)
            || sampler(op)
    })
}

pub fn is_illegal_glsl_parameter_type(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    let t = m.unwrap_array(ty)?;
    Ok(matches_type(m, t, |op| {
        op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType)
            || buffer(op)
            || op.is_in(IrOp::FirstMeshOutputType, IrOp::LastMeshOutputType)
            || op.is_in(
                IrOp::FirstHLSLStreamOutputType,
                IrOp::LastHLSLStreamOutputType,
            )
            || matches!(
                op,
                IrOp::GLSLImageType
                    | IrOp::SubpassInputType
                    | IrOp::DynamicResourceType
                    | IrOp::HLSLInputPatchType
                    | IrOp::HLSLOutputPatchType
            )
    })? || writable(m, t)?)
}
pub fn is_illegal_wgsl_parameter_type(m: &IrModule, ty: Option<InstId>) -> ResultIr<bool> {
    is_illegal_glsl_parameter_type(m, ty)
}
pub fn is_illegal_spirv_parameter_type(
    m: &IrModule,
    ty: Option<InstId>,
    array: bool,
) -> ResultIr<bool> {
    Ok(is_illegal_glsl_parameter_type(m, ty)?
        || matches_type(m, ty, |op| {
            op == IrOp::TextureType || (array && sampler(op))
        })?)
}

fn out_type(m: &IrModule, param: InstId) -> ResultIr<Option<InstId>> {
    m.match_id_through_attributed_type(m.data_type(param)?, |op| {
        op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
    })
}
pub fn legalize_modes_of_non_copyable_opaque_typed_params_for_glsl(
    m: &mut IrModule,
) -> ResultIr<()> {
    IrBuilder::new(m).transact(|b| {
        let m = b.module();
        let globals = m.children(m.root())?.collect::<Vec<_>>();
        for f in globals {
            if b.module().require(f)?.op() != IrOp::Func {
                continue;
            }
            let params = b.module().entry_params(f)?.collect::<Vec<_>>();
            for param in params {
                let m = b.module();
                let Some(ptr) = out_type(m, param)? else {
                    continue;
                };
                let value = m.require(ptr)?.checked_operand(0)?;
                if !matches_type(m, m.unwrap_array(value)?, |op| {
                    matches!(op, IrOp::RayQueryType | IrOp::HitObjectType)
                })? {
                    continue;
                }
                let (access, address, layout) = m.pointer_type_qualifiers(ptr)?;
                let new = b.get_pointer_type_raw(
                    IrOp::BorrowInParamType,
                    value,
                    access,
                    address,
                    layout,
                )?;
                b.set_data_type(param, new)?;
            }
        }
        Ok(())
    })
}

struct Parameters<'a>(SpecializationTarget<'a>);
impl FunctionCallSpecializeCondition for Parameters<'_> {
    fn does_param_want_specialization(
        &mut self,
        m: &mut IrModule,
        param: InstId,
        _value: Option<InstId>,
        _call: InstId,
    ) -> ResultIr<bool> {
        let original = m.data_type(param)?;
        let ty = m.unwrap_array(original)?;
        if matches_type(m, ty, uniform_group)? {
            return Ok(true);
        }
        let target = self.0.program.layout.target;
        if is_khronos_target(target) {
            // This policy tests the compiler option, even on a GLSL target.
            if self.0.options.should_emit_spirv_directly() {
                is_illegal_spirv_parameter_type(m, ty, ty != original)
            } else {
                is_illegal_glsl_parameter_type(m, ty)
            }
        } else if is_wgpu_target(target) {
            is_illegal_wgsl_parameter_type(m, ty)
        } else if is_cuda_target(target) {
            writable(m, ty)
        } else {
            Ok(false)
        }
    }
}
pub fn specialize_resource_parameters(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<bool, IrDiagnosticError> {
    let mut condition = Parameters(target);
    let mut changed = false;
    while specialize_function_calls(m, target, &mut condition)? {
        changed = true;
    }
    Ok(changed)
}
fn direct_callee(m: &IrModule, call: InstId) -> ResultIr<Option<InstId>> {
    m.match_id_through_attributed_type(m.require(call)?.checked_operand(0)?, |op| op == IrOp::Func)
}
fn recursive(m: &IrModule, target: InstId) -> ResultIr<bool> {
    if !m.is_definition(target)? {
        return Ok(false);
    }
    let mut todo = vec![target];
    let mut visited = HashSet::new();
    while let Some(f) = todo.pop() {
        if !visited.insert(f) {
            continue;
        }
        for block in m.children(f)? {
            for id in m.children(block)? {
                if m.require(id)?.op() != IrOp::Call {
                    continue;
                }
                if let Some(callee) = direct_callee(m, id)?
                    && m.is_definition(callee)?
                {
                    if callee == target {
                        return Ok(true);
                    }
                    todo.push(callee);
                }
            }
        }
    }
    Ok(false)
}
fn direct_calls(m: &IrModule, f: InstId) -> ResultIr<Vec<InstId>> {
    let mut calls = Vec::new();
    for edge in m.uses(f)? {
        let user = m.require(edge.user)?;
        if user.op() == IrOp::Call && user.checked_operand(0)? == Some(f) {
            calls.push(edge.user);
        }
    }
    Ok(calls)
}
fn forwarded(m: &IrModule, call: InstId, arg: InstId) -> ResultIr<bool> {
    let node = m.require(arg)?;
    if node.op() != IrOp::Param {
        return Ok(false);
    }
    let Some(f) = m.parent_func(call)? else {
        return Ok(false);
    };
    Ok(node.parent() == m.children(f)?.next())
}
fn inline_inputs(m: &mut IrModule, target: SpecializationTarget<'_>) -> ResultIr<bool> {
    if !is_d3d_target(target.program.layout.target) {
        return Ok(false);
    }
    let mut recursion = HashMap::new();
    let mut calls = Vec::new();
    m.visit_children_preorder(m.root(), |call| -> ResultIr<()> {
        if m.require(call)?.op() != IrOp::Call {
            return Ok(());
        }
        let Some(f) = direct_callee(m, call)? else {
            return Ok(());
        };
        if !m.is_definition(f)?
            || m.find_target_intrinsic_definition(f, target.capabilities)?
                .is_some()
            || has_generic_assembly_implementation(m, f)?
        {
            return Ok(());
        }
        for (i, p) in m.entry_params(f)?.enumerate() {
            if !is_resource_value_or_array_type_supported_for_per_invocation_replacement(
                m,
                m.data_type(p)?,
            )? {
                continue;
            }
            let arg = m.require(call)?.required_operand(i + 1)?;
            if is_argument_suitable_for_specialization(m, arg)? || forwarded(m, call, arg)? {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(entry) = recursion.entry(f) {
                entry.insert(recursive(m, f)?);
            }
            if !recursion[&f] {
                calls.push(call);
            }
            break;
        }
        Ok(())
    })?;
    let mut changed = false;
    for call in calls {
        changed |= inline_call(m, call)?;
    }
    Ok(changed)
}

// At this revision only a single shared global shader parameter can be
// reconstructed at all call sites. An unwritten output needs no store.
#[derive(Clone, Copy, Default)]
enum Output {
    #[default]
    Keep,
    Undefined,
    Global(InstId),
}
impl Output {
    fn accept(&mut self, m: &IrModule, value: InstId) -> ResultIr<bool> {
        if m.require(value)?.op() != IrOp::GlobalParam {
            return Ok(false);
        }
        if let Self::Global(old) = *self {
            return Ok(old == value);
        }
        *self = Self::Global(value);
        Ok(true)
    }
}
enum Mode {
    Keep,
    Ignore,
    Deref,
}
#[derive(Default)]
struct Function {
    params: Vec<(Mode, Output)>,
    result: Output,
}
enum Attempt {
    Success(Function),
    FailedHere,
    FailedChild,
}
struct Outputs<'a> {
    target: SpecializationTarget<'a>,
    failed: IndexSet<InstId>,
    specialized: HashSet<InstId>,
}
fn candidate(m: &IrModule, target: SpecializationTarget<'_>, f: InstId) -> ResultIr<bool> {
    if !m.is_definition(f)?
        || m.find_target_intrinsic_definition(f, target.capabilities)?
            .is_some()
    {
        return Ok(false);
    }
    for p in m.entry_params(f)? {
        if let Some(out) = out_type(m, p)?
            && resource_output(m, m.require(out)?.checked_operand(0)?)?
        {
            return Ok(true);
        }
    }
    resource_output(m, m.function_result_type(f)?)
}
impl Outputs<'_> {
    fn process(&mut self, b: &mut IrBuilder<'_>, old: InstId) -> ResultIr<bool> {
        if self.specialized.contains(&old) {
            return Ok(true);
        }
        let m = b.module();
        if self.failed.contains(&old) || !candidate(m, self.target, old)? || recursive(m, old)? {
            return Ok(false);
        }
        let ty = m.require(old)?.full_type().ok_or(IrError::InvalidPayload)?;
        b.set_insert_location(InsertLocation::Before(old));
        let new = b.create_func()?;
        b.set_full_type(new, ty)?;
        clone_inst_decorations_and_children_from(None, &mut IrCloneEnv::default(), b, old, new)?;
        let attempt = self.specialize(b, new)?;
        let info = match attempt {
            Attempt::Success(info) => info,
            failure => {
                b.retire_siblings(&[new])?;
                if matches!(failure, Attempt::FailedHere) && b.module().inst_has_uses(old)? {
                    self.failed.insert(old);
                }
                return Ok(false);
            }
        };
        b.set_insert_location(InsertLocation::Before(old));
        let result = if matches!(info.result, Output::Keep) {
            b.module().function_result_type(old)?
        } else {
            Some(b.get_type(IrOp::VoidType, &[])?)
        };
        b.fix_up_func_type_with_result(new, result)?;
        for call in direct_calls(b.module(), old)? {
            b.with_fresh_context(|b| rewrite_call(b, call, new, &info))?;
        }
        self.specialized.insert(old);
        if let Some(marker) = b.module().find_decoration(old, IrOp::KeepAliveDecoration)? {
            b.retire_siblings(&[marker])?;
        }
        Ok(true)
    }

    fn specialize(&mut self, b: &mut IrBuilder<'_>, func: InstId) -> ResultIr<Attempt> {
        let mut info = Function::default();
        let params = b.module().entry_params(func)?.collect::<Vec<_>>();
        for p in params {
            let m = b.module();
            let Some(out) = out_type(m, p)? else {
                info.params.push((Mode::Keep, Output::Keep));
                continue;
            };
            let ty = m.require(out)?.required_operand(0)?;
            if !resource_output(m, Some(ty))? {
                info.params.push((Mode::Keep, Output::Keep));
                continue;
            }
            let block = m.require(p)?.parent().ok_or(IrError::InvalidControlFlow)?;
            let first = m
                .first_ordinary_inst(block)?
                .ok_or(IrError::InvalidControlFlow)?;
            b.set_insert_location(InsertLocation::Before(first));
            let var = b.emit_var(ty, None)?;
            let mode = if b.module().require(out)?.op() == IrOp::BorrowInOutParamType {
                let input = b.create_param(Some(ty))?;
                b.insert_with_undo(input, InsertLocation::Before(p))?;
                b.transfer_decorations(p, input)?;
                b.emit_store(var, input)?;
                Mode::Deref
            } else {
                Mode::Ignore
            };
            // A nested specialization rewrites calls in the clone and may add
            // stores, so collect the stores only after all callees are processed.
            let mut failed = false;
            b.traverse_uses(p, |b, edge| {
                if b.module().require(edge.user)?.op() == IrOp::Call
                    && let Some(callee) = direct_callee(b.module(), edge.user)?
                {
                    failed |= !b.with_fresh_context(|b| self.process(b, callee))?;
                }
                Ok(())
            })?;
            if failed {
                return Ok(Attempt::FailedChild);
            }
            let mut output = Output::Undefined;
            let mut stores = Vec::new();
            for edge in b.module().uses(p)? {
                let inst = b.module().require(edge.user)?;
                if inst.op() == IrOp::Store && inst.checked_operand(0)? == Some(p) {
                    stores.push(edge.user);
                }
            }
            for store in stores {
                let value = b.module().require(store)?.required_operand(1)?;
                if !output.accept(b.module(), value)? {
                    return Ok(Attempt::FailedHere);
                }
                b.retire_siblings(&[store])?;
            }
            b.replace_uses(p, var)?;
            b.retire_siblings(&[p])?;
            info.params.push((mode, output));
        }
        if resource_output(b.module(), b.module().function_result_type(func)?)? {
            info.result = Output::Undefined;
            let blocks = b.module().children(func)?.collect::<Vec<_>>();
            for block in blocks {
                let Some(term) = b.module().block_terminator(block)? else {
                    continue;
                };
                let inst = b.module().require(term)?;
                if inst.op() != IrOp::Return {
                    continue;
                }
                if !info.result.accept(b.module(), inst.required_operand(0)?)? {
                    return Ok(Attempt::FailedHere);
                }
                b.set_insert_location(InsertLocation::Before(term));
                b.emit_return()?;
                b.retire_siblings(&[term])?;
            }
        }
        Ok(Attempt::Success(info))
    }
}
fn rewrite_call(b: &mut IrBuilder<'_>, call: InstId, new: InstId, info: &Function) -> ResultIr<()> {
    b.set_insert_location(InsertLocation::Before(call));
    let mut args = Vec::new();
    for (i, (mode, _)) in info.params.iter().enumerate() {
        let arg = b.module().require(call)?.checked_operand(i + 1)?;
        match mode {
            Mode::Keep => args.push(arg),
            Mode::Ignore => (),
            Mode::Deref => args.push(Some(b.emit_load(arg.ok_or(IrError::InvalidOperand)?)?)),
        }
    }
    let replacement = b.emit_call(b.module().function_result_type(new)?, new, &args)?;
    b.transfer_decorations(call, replacement)?;
    for (i, (_, output)) in info.params.iter().enumerate() {
        if let Output::Global(value) = *output {
            let dst = b.module().require(call)?.required_operand(i + 1)?;
            b.emit_store(dst, value)?;
        }
    }
    let value = match info.result {
        Output::Keep => replacement,
        Output::Global(value) => value,
        Output::Undefined => return Err(IrError::InvalidControlFlow),
    };
    b.replace_uses(call, value)?;
    b.retire_siblings(&[call])
}
fn specialize_outputs(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
    failed: &mut IndexSet<InstId>,
) -> ResultIr<bool> {
    let format = target.program.layout.target;
    failed.clear();
    if !(is_d3d_target(format)
        || is_khronos_target(format)
        || is_wgpu_target(format)
        || is_metal_target(format))
    {
        return Ok(false);
    }
    let mut pass = Outputs {
        target,
        failed: std::mem::take(failed),
        specialized: HashSet::new(),
    };
    let globals = m.children(m.root())?.collect::<Vec<_>>();
    let mut changed = false;
    for f in globals {
        if m.require(f)?.op() == IrOp::Func {
            changed |= IrBuilder::new(m).transact(|b| pass.process(b, f))?;
        }
    }
    *failed = pass.failed;
    Ok(changed)
}

pub fn specialize_resource_usage(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
    sink: &mut DiagnosticSink,
) -> Result<bool, IrDiagnosticError> {
    let simplify = |m: &mut IrModule| {
        simplify_ir(
            m,
            Some(target.program),
            IrSimplificationOptions::fast(Some(target.options)),
            None,
        )
    };
    let mut any = false;
    let mut failed = IndexSet::new();
    loop {
        loop {
            let mut changed = specialize_resource_selections(m, target, sink)?;
            changed |= specialize_outputs(m, target, &mut failed)?;
            changed |= specialize_resource_parameters(m, target)?;
            if !changed {
                break;
            }
            simplify(m)?;
            any = true;
        }
        let mut inlined = false;
        for &func in &failed {
            if recursive(m, func)? {
                continue;
            }
            for call in direct_calls(m, func)? {
                if m.inst(call).is_some() {
                    inlined |= inline_call(m, call)?;
                }
            }
        }
        if !inlined && !inline_inputs(m, target)? {
            return Ok(any);
        }
        simplify(m)?;
        any = true;
    }
}
