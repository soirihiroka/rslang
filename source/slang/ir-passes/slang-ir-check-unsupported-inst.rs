// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-check-unsupported-inst.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, InstPayload, IrDiagnosticError, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_layout::{is_cuda_target, is_metal_target},
    ir_missing_return::{is_khronos_target, is_wgpu_target},
    ir_util::{
        find_first_use_loc, get_atomic_image_subscript, get_diagnostic_source_loc,
        get_image_subscript_resource_type, is_image_sampler_or_acceleration_structure_type,
        is_resource_value_or_array_type_supported_for_per_invocation_replacement, struct_fields,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
    type_system_shared::{
        AddressSpace, MemoryScope, TEXTURE_IS_ARRAY_PARAMETER_INDEX,
        TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX,
    },
    type_text_util::compile_target as t,
};
use std::collections::HashSet;

type Check = Result<(), IrDiagnosticError>;

fn first_opaque(m: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    let mut work = ty.into_iter().collect::<Vec<_>>();
    let mut seen = HashSet::new();
    while let Some(id) = work.pop() {
        if is_image_sampler_or_acceleration_structure_type(m, Some(id))? {
            return Ok(Some(id));
        }
        if !seen.insert(id) {
            continue;
        }
        let Some(id) = m.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                || op.main_op() == IrOp::StructType
                || op.is_in(IrOp::FirstTupleTypeBase, IrOp::LastTupleTypeBase)
        })?
        else {
            continue;
        };
        let node = m.require(id)?;
        let start = work.len();
        match node.op().main_op() {
            op if op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase) => {
                work.extend(node.checked_operand(0)?)
            }
            IrOp::StructType => {
                for field in struct_fields(m, id)? {
                    work.extend(field?.1);
                }
            }
            op if op.is_in(IrOp::FirstTupleTypeBase, IrOp::LastTupleTypeBase) => {
                for ty in node.operands() {
                    work.extend(m.match_id_through_attributed_type(ty, is_ir_type_op)?);
                }
            }
            _ => (),
        }
        work[start..].reverse();
    }
    Ok(None)
}

fn resource_or_sampler(m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
            || op.is_in(
                IrOp::FirstSamplerStateTypeBase,
                IrOp::LastSamplerStateTypeBase,
            )
    })?
    .is_some())
}

fn unsupported_storage(m: &IrModule, ty: InstId, d3d: bool) -> Result<Option<InstId>, IrError> {
    // Metal can represent one fixed-size array of textures or samplers.
    let ty = m
        .unwrap_attributed_type(Some(ty))?
        .ok_or(IrError::InvalidOperand)?;
    if !d3d
        && let Some(array) =
            m.match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::ArrayType)?
        && resource_or_sampler(m, m.unwrap_attributed_type(array.checked_operand(0)?)?)?
    {
        return Ok(None);
    }
    let mut leaf = ty;
    let mut visited = HashSet::new();
    while let Some(array) = m.match_through_attributed_type(Some(leaf), |op| {
        op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
    })? {
        if !visited.insert(leaf) {
            return Err(IrError::CyclicDependency);
        }
        leaf = m
            .unwrap_attributed_type(array.checked_operand(0)?)?
            .ok_or(IrError::InvalidOperand)?;
    }
    let unsupported = if d3d {
        is_resource_value_or_array_type_supported_for_per_invocation_replacement(m, Some(leaf))?
    } else {
        resource_or_sampler(m, Some(leaf))?
    };
    Ok(unsupported.then_some(leaf))
}

fn local_type(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    m.match_through_attributed_type(m.unwrap_attributed_type(m.data_type(id)?)?, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    .ok_or(IrError::InvalidOperand)?
    .required_operand(0)
}

pub fn check_unsupported_resource_locals(
    m: &IrModule,
    target: i32,
    sink: &mut DiagnosticSink,
) -> Check {
    let d3d = matches!(target, t::DXBC | t::DXBC_ASM | t::DXIL | t::DXIL_ASM);
    if !d3d && !is_metal_target(target) {
        return Ok(());
    }
    for global in m.children(m.root())? {
        let Some(func) = m.global_function_or_generic_result(global)? else {
            continue;
        };
        let mut diagnosed = HashSet::new();
        for block in m.children(func)? {
            for id in m.children(block)? {
                if m.require(id)?.op() != IrOp::Var {
                    continue;
                }
                let Some(ty) = unsupported_storage(m, local_type(m, id)?, d3d)? else {
                    continue;
                };
                let loc = get_diagnostic_source_loc(m, id)?;
                if loc.is_valid() && !diagnosed.insert(loc.raw()) {
                    continue;
                }
                let subject = m.diagnostic_subject(ty)?;
                emit_generated(
                    sink,
                    b"opaqueLocalStorageNotSupportedForTarget",
                    &[
                        ("type", DiagnosticValue::IrInst(&subject)),
                        ("target", DiagnosticValue::CodeGenTarget(target)),
                        ("location", DiagnosticValue::Location(loc)),
                    ],
                )?;
            }
        }
    }
    Ok(())
}

fn supports_function_values(target: i32) -> bool {
    !matches!(
        target,
        t::CPP_SOURCE
            | t::CPP_HEADER
            | t::CUDA_SOURCE
            | t::CUDA_HEADER
            | t::PTX
            | t::SHADER_SHARED_LIBRARY
            | t::SHADER_HOST_CALLABLE
            | t::SHADER_LLVM_IR
    ) && !is_metal_target(target)
        && !is_wgpu_target(target)
}

fn references_string(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let is_string = |ty| {
        m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::StringType)
            .map(|x| x.is_some())
    };
    if is_string(m.data_type(id)?)? {
        return Ok(true);
    }
    if let Some(call) =
        m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
        && let Some(callee) = call.checked_operand(0)?
        && let Some(sig) = m
            .match_id_through_attributed_type(m.require(callee)?.full_type(), |op| {
                op.main_op() == IrOp::FuncType
            })?
    {
        if is_string(m.require(sig)?.checked_operand(0)?)? {
            return Ok(true);
        }
        for ty in m.function_type_params(sig)? {
            if is_string(ty)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn diagnose_type(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    name: &[u8],
    ty: InstId,
    loc: SourceLoc,
) -> Check {
    let subject = m.diagnostic_subject(ty)?;
    emit_generated(
        sink,
        name,
        &[
            ("type", DiagnosticValue::IrInst(&subject)),
            ("location", DiagnosticValue::Location(loc)),
        ],
    )?;
    Ok(())
}

fn check_function_value(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    id: Option<InstId>,
    ty: Option<InstId>,
    local: bool,
) -> Check {
    if m.match_through_attributed_type(m.unwrap_array_and_pointers(ty)?, |op| {
        op.main_op() == IrOp::FuncType
    })?
    .is_some()
    {
        let loc = get_diagnostic_source_loc(m, id.ok_or(IrError::InvalidOperand)?)?;
        if !local || loc.is_valid() {
            emit_generated(
                sink,
                b"funcTypeNotSupportedOnTarget",
                &[("location", DiagnosticValue::Location(loc))],
            )?;
        }
    }
    Ok(())
}

pub fn check_unsupported_inst_in_function(
    m: &IrModule,
    target: i32,
    func: InstId,
    sink: &mut DiagnosticSink,
) -> Check {
    let opaque = is_khronos_target(target) || is_wgpu_target(target);
    let reject_string = matches!(
        target,
        t::CPP_SOURCE
            | t::CPP_HEADER
            | t::CPP_PYTORCH_BINDING
            | t::CUDA_SOURCE
            | t::CUDA_HEADER
            | t::PTX
    );
    let reject_func = !supports_function_values(target);
    if reject_func {
        for param in m.entry_params(func)? {
            check_function_value(m, sink, Some(param), m.data_type(param)?, true)?;
        }
    }
    for block in m.children(func)? {
        for id in m.children(block)? {
            let inst = m.require(id)?;
            if reject_func && inst.op() == IrOp::Var {
                check_function_value(m, sink, Some(id), m.data_type(id)?, true)?;
            }
            match inst.op() {
                IrOp::GetArrayLength => {
                    emit_generated(
                        sink,
                        b"attemptToQuerySizeOfUnsizedArray",
                        &[("location", DiagnosticValue::Location(inst.source_loc))],
                    )?;
                }
                IrOp::Var | IrOp::DefaultConstruct if opaque => {
                    let ty = if inst.op() == IrOp::Var {
                        Some(local_type(m, id)?)
                    } else {
                        m.data_type(id)?
                    };
                    if let Some(handle) = first_opaque(m, ty)? {
                        diagnose_type(
                            m,
                            sink,
                            b"opaqueTypeInLocalVariableNotAllowedOnKhronos",
                            handle,
                            get_diagnostic_source_loc(m, id)?,
                        )?;
                    }
                }
                _ => (),
            }
            if reject_string && references_string(m, id)? {
                emit_generated(
                    sink,
                    b"stringTypeNotSupportedOnKernelTarget",
                    &[(
                        "location",
                        DiagnosticValue::Location(get_diagnostic_source_loc(m, id)?),
                    )],
                )?;
            }
        }
    }
    Ok(())
}
fn metal_atomic_reason(m: &IrModule, atomic: InstId) -> Result<Option<&'static [u8]>, IrError> {
    let inst = m.require(atomic)?;
    if !matches!(
        inst.op(),
        IrOp::AtomicLoad
            | IrOp::AtomicExchange
            | IrOp::AtomicCompareExchange
            | IrOp::AtomicMin
            | IrOp::AtomicMax
    ) {
        return Ok(None);
    }
    let ty = m.data_type(atomic)?;
    if !m.is_floating_type(ty)? {
        return Ok(None);
    }
    if matches!(inst.op(), IrOp::AtomicMin | IrOp::AtomicMax) {
        return Ok(Some(b"floating point atomic min or max"));
    }
    if m.require(ty.ok_or(IrError::InvalidOperand)?)?.op() != IrOp::FloatType {
        return Ok(Some(
            b"floating point atomic operation on a type other than 32-bit float",
        ));
    }
    if get_atomic_image_subscript(m, atomic)?.is_some() {
        return Ok(Some(b"floating point atomic operation on a texture"));
    }
    let ptr = m
        .match_through_attributed_type(m.data_type(inst.required_operand(0)?)?, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .ok_or(IrError::InvalidOperand)?;
    let (space, _) = m.pointer_type_address_and_layout(ptr)?;
    if space == AddressSpace::Global as u64 || space == AddressSpace::UserPointer as u64 {
        return Ok(None);
    }
    Ok(Some(
        b"floating point atomic operation outside device memory",
    ))
}

fn unsupported_atomic(sink: &mut DiagnosticSink, loc: SourceLoc, reason: &[u8]) -> Check {
    emit_generated(
        sink,
        b"unsupportedTargetIntrinsic",
        &[
            ("operation", DiagnosticValue::Bytes(reason)),
            ("location", DiagnosticValue::Location(loc)),
        ],
    )?;
    Ok(())
}

fn metal_texture(m: &IrModule, sub: InstId, sink: &mut DiagnosticSink) -> Check {
    let Some(resource) = get_image_subscript_resource_type(m, sub)? else {
        return Ok(());
    };
    let node = m.require(sub)?;
    let vector = |ty| {
        m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::VectorType)
            .map(|v| v.is_some())
    };
    if let Some(texture) =
        m.match_through_attributed_type(Some(resource), |op| op.main_op() == IrOp::TextureType)?
        && vector(texture.checked_operand(0)?)?
    {
        unsupported_atomic(
            sink,
            node.source_loc,
            b"atomic operation on non-scalar texture",
        )?;
    }
    if m.int_value(
        m.require(resource)?
            .required_operand(TEXTURE_IS_ARRAY_PARAMETER_INDEX as usize)?,
    )? != 0
        && !vector(m.data_type(node.required_operand(1)?)?)?
    {
        unsupported_atomic(
            sink,
            node.source_loc,
            b"invalid image coordinate for atomic operation",
        )?;
    }
    Ok(())
}

fn metal_matrix_issue(sink: &mut DiagnosticSink, loc: SourceLoc, feature: &[u8]) -> Check {
    emit_generated(
        sink,
        b"unimplemented",
        &[
            ("feature", DiagnosticValue::Bytes(feature)),
            ("location", DiagnosticValue::Location(loc)),
        ],
    )?;
    Ok(())
}

fn check_metal(m: &IrModule, sink: &mut DiagnosticSink) -> Check {
    for global in m.children(m.root())? {
        if let Some(matrix) = m.match_through_attributed_type(Some(global), |op| {
            op.main_op() == IrOp::CoopMatrixType
        })? {
            let loc = matrix.source_loc;
            let rows = m.int_value(matrix.required_operand(2)?)?;
            let cols = m.int_value(matrix.required_operand(3)?)?;
            if rows != 8 || cols != 8 {
                metal_matrix_issue(
                    sink,
                    loc,
                    b"Metal cooperative matrices (simdgroup_matrix) only support 8x8 dimensions",
                )?;
            }
            if m.int_value(matrix.required_operand(1)?)? != MemoryScope::Subgroup as i64 {
                metal_matrix_issue(
                    sink,
                    loc,
                    b"Metal cooperative matrices (simdgroup_matrix) only support Subgroup scope",
                )?;
            }
            if !matches!(
                m.require(matrix.required_operand(0)?)?.op(),
                IrOp::HalfType | IrOp::FloatType
            ) {
                metal_matrix_issue(
                    sink,
                    loc,
                    b"Metal cooperative matrices only support half and float element types",
                )?;
            }
            continue;
        }
        let Some(f) =
            m.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
        else {
            continue;
        };
        for block in m.children(f)? {
            for id in m.children(block)? {
                if let Some(mad) = m.match_through_attributed_type(Some(id), |op| {
                    op.main_op() == IrOp::CoopMatMulAdd
                })? {
                    if let Some(lit) = m
                        .match_through_attributed_type(mad.checked_operand(3)?, |op| {
                            op.main_op() == IrOp::BoolLit
                        })?
                        && matches!(lit.payload(),InstPayload::Integer(bits) if *bits!=0)
                    {
                        metal_matrix_issue(sink,mad.source_loc,b"saturating accumulation for Metal cooperative matrices (simdgroup_matrix)")?;
                    }
                    continue;
                }
                let Some(atomic) = m.match_id_through_attributed_type(Some(id), |op| {
                    op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
                })?
                else {
                    continue;
                };
                if let Some(reason) = metal_atomic_reason(m, atomic)? {
                    unsupported_atomic(sink, m.require(atomic)?.source_loc, reason)?;
                }
                if let Some(sub) = get_atomic_image_subscript(m, atomic)? {
                    metal_texture(m, sub, sink)?;
                }
            }
        }
    }
    Ok(())
}

pub fn check_unsupported_inst(m: &IrModule, target: i32, sink: &mut DiagnosticSink) -> Check {
    if is_metal_target(target) {
        check_metal(m, sink)?;
    }
    let reject_func = !supports_function_values(target);
    for global in m.children(m.root())? {
        let node = m.require(global)?;
        if reject_func {
            if let Some(structure) = m.match_id_through_attributed_type(Some(global), |op| {
                op.main_op() == IrOp::StructType
            })? {
                for field in struct_fields(m, structure)? {
                    let (field, ty) = field?;
                    check_function_value(
                        m,
                        sink,
                        m.require(field)?.checked_operand(0)?,
                        ty,
                        false,
                    )?;
                }
            } else if node.op() == IrOp::GlobalVar {
                check_function_value(m, sink, Some(global), m.data_type(global)?, false)?;
            }
        }
        match node.op() {
            IrOp::VectorType | IrOp::MatrixType => {
                if m.match_through_attributed_type(node.checked_operand(0)?, |op| {
                    op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                        || op.is_in(IrOp::FirstPackedFloatType, IrOp::LastPackedFloatType)
                })?
                .is_none()
                {
                    diagnose_type(
                        m,
                        sink,
                        b"unsupportedBuiltinType",
                        global,
                        find_first_use_loc(m, global)?,
                    )?;
                }
            }
            IrOp::TextureType
                if is_cuda_target(target)
                    && m.int_value(
                        node.required_operand(TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX as usize)?,
                    )? != 0 =>
            {
                diagnose_type(
                    m,
                    sink,
                    b"multisampledTextureNotSupportedOnTarget",
                    global,
                    find_first_use_loc(m, global)?,
                )?;
            }
            IrOp::Func | IrOp::Generic => {
                if let Some(f) = m.global_function_or_generic_result(global)? {
                    check_unsupported_inst_in_function(m, target, f, sink)?;
                }
            }
            _ => (),
        }
    }
    Ok(())
}
