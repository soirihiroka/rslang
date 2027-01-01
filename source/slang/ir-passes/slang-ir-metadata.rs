// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-metadata.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    artifact_associated_impl::{
        ArtifactPostEmitMetadata as Metadata, CooperativeMatrixCombination, CooperativeMatrixType,
        CooperativeVectorCombination, CooperativeVectorTypeUsageInfo, ShaderBindingRange,
    },
    diagnostic_sink::DiagnosticSink,
    emit_hlsl_prelude::{CooperativeMatrixUse, ScalarType},
    ir::{InstId, InstPayload, IrDiagnosticError, IrError, IrModule, LayoutResourceKind as Kind},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
    slang_string::NativeString,
    type_system_shared::MemoryScope,
};

type R<T> = Result<T, IrError>;
fn arg(m: &IrModule, id: InstId, index: usize) -> R<Option<InstId>> {
    m.require(id)?.checked_operand(index)
}
fn as_op(m: &IrModule, id: Option<InstId>, expected: IrOp) -> R<Option<InstId>> {
    m.match_id_through_attributed_type(id, |op| op == expected)
}
pub(crate) fn var_layout(m: &IrModule, id: InstId) -> R<Option<InstId>> {
    let Some(decor) = m.find_decoration(id, IrOp::LayoutDecoration)? else {
        return Ok(None);
    };
    as_op(m, arg(m, decor, 0)?, IrOp::VarLayout)
}
pub(crate) fn offset(m: &IrModule, var: InstId, kind: Kind) -> R<Option<(usize, usize)>> {
    m.var_layout_find_offset_attr(var, kind)?
        .map(|a| m.var_offset_attr_values(a))
        .transpose()
}
fn space(m: &IrModule, var: InstId) -> R<usize> {
    Ok(offset(m, var, Kind::RegisterSpace)?.map_or(0, |v| v.0))
}
fn is_heap(m: &IrModule, id: InstId, bindless: usize) -> R<bool> {
    let Some(global) = as_op(m, Some(id), IrOp::GlobalParam)? else {
        return Ok(false);
    };
    let Some(var) = var_layout(m, global)? else {
        return Ok(false);
    };
    let Some((_, base)) = offset(m, var, Kind::DescriptorTableSlot)? else {
        return Ok(false);
    };
    if base.wrapping_add(space(m, var)?) != bindless {
        return Ok(false);
    }
    let Some(ty) = arg(m, var, 0)? else {
        return Ok(false);
    };
    let Some(size) = m.type_layout_find_size_attr(ty, Kind::DescriptorTableSlot)? else {
        return Ok(false);
    };
    Ok(m.type_size_attr_size(size)?.is_infinite())
}
fn uses_heap(m: &IrModule, root: InstId, bindless: usize) -> R<bool> {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if is_heap(m, id, bindless)?
            || matches!(
                m.require(id)?.op(),
                IrOp::GetDynamicResourceHeap
                    | IrOp::LoadResourceDescriptorFromHeap
                    | IrOp::LoadSamplerDescriptorFromHeap
                    | IrOp::SPIRVLoadDescriptorFromHeap
                    | IrOp::SPIRVLoadTexelPointerFromHeap
                    | IrOp::SPIRVResourceHeap
                    | IrOp::SPIRVSamplerHeap
                    | IrOp::CastDescriptorHandleToResource
                    | IrOp::CastResourceToDescriptorHandle
                    | IrOp::CastUInt2ToDescriptorHandle
                    | IrOp::CastDescriptorHandleToUInt2
                    | IrOp::CastUInt64ToDescriptorHandle
                    | IrOp::CastDescriptorHandleToUInt64
            )
        {
            return Ok(true);
        }
        let start = stack.len();
        stack.extend(m.children(id)?);
        stack[start..].reverse();
    }
    Ok(false)
}
fn bindings(m: &IrModule, var: InstId, base: usize, out: &mut Metadata) -> R<()> {
    for attr in m.type_layout_size_attrs(m.var_layout_type(var)?)? {
        let category = m.layout_attr_kind(attr)?;
        if !ShaderBindingRange::is_usage_tracked(category) {
            continue;
        }
        let Some((register_index, space)) = offset(m, var, category)? else {
            continue;
        };
        let range = ShaderBindingRange {
            category,
            space_index: base.wrapping_add(space),
            register_index,
            register_count: m.type_size_attr_size(attr)?.finite_value().unwrap_or(0),
        };
        // Upstream coalesces with the first adjacent range only.
        if let Some(old) = out.used_bindings.iter_mut().find(|r| r.adjacent_to(range)) {
            old.merge_with(range)
        } else {
            out.used_bindings.push(range)
        }
    }
    Ok(())
}
pub fn collect_metadata_from_inst(m: &IrModule, param: InstId, out: &mut Metadata) -> R<()> {
    let Some(var) = var_layout(m, param)? else {
        return Ok(());
    };
    bindings(m, var, space(m, var)?, out)?;
    if let Some(group) = as_op(
        m,
        Some(m.var_layout_type(var)?),
        IrOp::ParameterGroupTypeLayout,
    )? && let Some(container) = arg(m, group, 0)?
        && let Some((base, _)) = offset(m, var, Kind::SubElementRegisterSpace)?
    {
        bindings(m, container, base, out)?;
    }
    Ok(())
}

/// Pass the existing program layout's bindless space, or None if no layout was generated.
pub fn collect_metadata(
    m: &IrModule,
    bindless_space_index: Option<isize>,
    out: &mut Metadata,
) -> R<()> {
    let space = bindless_space_index.and_then(|x| usize::try_from(x).ok());
    let mut used = false;
    for id in m.children(m.root())? {
        if !used && let Some(index) = space {
            used = uses_heap(m, id, index)?
        }
        if let Some(func) = as_op(m, Some(id), IrOp::Func)? {
            if m.find_decoration(func, IrOp::DownstreamModuleExportDecoration)?
                .is_some()
            {
                let export = m
                    .find_decoration(func, IrOp::ExportDecoration)?
                    .ok_or(IrError::InvalidPayload)?;
                let name = m.string_value(m.require(export)?.required_operand(0)?)?;
                out.exported_function_mangled_names
                    .push(NativeString::new(name));
            }
            for param in m.entry_params(func)? {
                collect_metadata_from_inst(m, param, out)?
            }
        }
        if let Some(param) = as_op(m, Some(id), IrOp::GlobalParam)? {
            collect_metadata_from_inst(m, param, out)?
        }
    }
    out.uses_bindless_resource_heap = used;
    Ok(())
}

fn component(m: &IrModule, ty: InstId) -> R<u32> {
    let id = m.require(ty)?.required_operand(0)?;
    Ok(match m.require(id)?.op() {
        IrOp::HalfType => ScalarType::Float16,
        IrOp::FloatType => ScalarType::Float32,
        IrOp::DoubleType => ScalarType::Float64,
        IrOp::Int8Type => ScalarType::Int8,
        IrOp::Int16Type => ScalarType::Int16,
        IrOp::IntType => ScalarType::Int32,
        IrOp::Int64Type => ScalarType::Int64,
        IrOp::UInt8Type => ScalarType::UInt8,
        IrOp::UInt16Type => ScalarType::UInt16,
        IrOp::UIntType => ScalarType::UInt32,
        IrOp::UInt64Type => ScalarType::UInt64,
        IrOp::BFloat16Type => ScalarType::BFloat16,
        IrOp::FloatE4M3Type => ScalarType::FloatE4M3,
        IrOp::FloatE5M2Type => ScalarType::FloatE5M2,
        _ => ScalarType::None,
    } as u32)
}
fn interpretation(value: i64) -> u32 {
    u32::try_from(value)
        .ok()
        .filter(|&x| x <= ScalarType::FloatE5M2 as u32)
        .unwrap_or(ScalarType::None as u32)
}
fn int(m: &IrModule, id: InstId, index: usize) -> R<Option<i64>> {
    m.int_literal_value(arg(m, id, index)?)
}
fn boolean(m: &IrModule, id: InstId, index: usize) -> R<Option<bool>> {
    let Some(value) = as_op(m, arg(m, id, index)?, IrOp::BoolLit)? else {
        return Ok(None);
    };
    match m.require(value)?.payload() {
        InstPayload::Integer(bits) => Ok(Some(*bits != 0)),
        _ => Err(IrError::InvalidPayload),
    }
}
fn unsigned(m: &IrModule, id: InstId, index: usize) -> R<Option<u32>> {
    Ok(int(m, id, index)?.and_then(|v| u32::try_from(v).ok()))
}

// SlangScope values from include/slang.h.
const THREAD: u32 = 1;
const WAVE: u32 = 2;
const THREAD_GROUP: u32 = 3;
fn matrix_type(m: &IrModule, ty: InstId) -> R<Option<CooperativeMatrixType>> {
    let component_type = component(m, ty)?;
    if component_type == 0 {
        return Ok(None);
    }
    let scope = match int(m, ty, 1)? {
        Some(v) if v == MemoryScope::Workgroup as i64 => THREAD_GROUP,
        Some(v) if v == MemoryScope::Subgroup as i64 => WAVE,
        Some(v) if v == MemoryScope::Invocation as i64 => THREAD,
        _ => return Ok(None),
    };
    let (Some(row_count), Some(column_count), Some(usage)) = (
        unsigned(m, ty, 2)?,
        unsigned(m, ty, 3)?,
        unsigned(m, ty, 4)?,
    ) else {
        return Ok(None);
    };
    if usage > CooperativeMatrixUse::Accumulator as u32 {
        return Ok(None);
    }
    Ok(Some(CooperativeMatrixType {
        component_type,
        scope,
        row_count,
        column_count,
        usage,
    }))
}

fn insert<T, K: Ord>(list: &mut Vec<T>, value: T, key: impl Fn(&T) -> K) {
    let k = key(&value);
    let i = list.partition_point(|x| key(x) < k);
    if list.get(i).is_none_or(|x| key(x) != k) {
        list.insert(i, value)
    }
}
fn vector_usage(out: &mut Metadata, component_type: u32, max_size: u32, training: bool) {
    if component_type == 0 {
        return;
    }
    let list = &mut out.cooperative_vector_types;
    let i = list.partition_point(|x| x.component_type < component_type);
    if let Some(v) = list
        .get_mut(i)
        .filter(|v| v.component_type == component_type)
    {
        v.max_size = v.max_size.max(max_size);
        v.used_for_training_op |= training;
    } else {
        list.insert(
            i,
            CooperativeVectorTypeUsageInfo {
                component_type,
                max_size,
                used_for_training_op: training,
            },
        )
    }
}
fn vector_type(m: &IrModule, ty: InstId, training: bool, out: &mut Metadata) -> R<()> {
    let c = component(m, ty)?;
    if c != 0
        && let Some(size) = unsigned(m, ty, 1)?
    {
        vector_usage(out, c, size, training)
    }
    Ok(())
}

fn operand_type(m: &IrModule, id: InstId, index: usize) -> R<Option<InstId>> {
    let Some(operand) = arg(m, id, index)? else {
        return Ok(None);
    };
    m.data_type(operand)
}

type Validation = R<Option<&'static [u8]>>;

fn matrix_combination(m: &IrModule, id: InstId, out: &mut Metadata) -> Validation {
    if m.require(id)?.operand_count() != 4 {
        return Ok(Some(b"Malformed CoopMatMulAdd operand list"));
    }
    let matrix = |ty| as_op(m, ty, IrOp::CoopMatrixType);
    let (Some(a), Some(b), Some(c), Some(result)) = (
        matrix(operand_type(m, id, 0)?)?,
        matrix(operand_type(m, id, 1)?)?,
        matrix(operand_type(m, id, 2)?)?,
        matrix(m.data_type(id)?)?,
    ) else {
        return Ok(Some(
            b"CoopMatMulAdd input and result operands must have cooperative matrix types",
        ));
    };
    let Some(saturate) = boolean(m, id, 3)? else {
        return Ok(Some(
            b"CoopMatMulAdd saturatingAccumulation operand must be a bool literal",
        ));
    };
    let values = |index| -> R<_> {
        Ok([
            int(m, a, index)?,
            int(m, b, index)?,
            int(m, c, index)?,
            int(m, result, index)?,
        ])
    };
    let [Some(ua), Some(ub), Some(uc), Some(ur)] = values(4)? else {
        return Ok(Some(
            b"CoopMatMulAdd cooperative matrix uses must be integer literals",
        ));
    };
    if ua != CooperativeMatrixUse::A as i64
        || ub != CooperativeMatrixUse::B as i64
        || uc != CooperativeMatrixUse::Accumulator as i64
        || ur != uc
    {
        return Ok(Some(
            b"CoopMatMulAdd requires MatrixA, MatrixB, and accumulator matrix operands",
        ));
    }
    let [Some(sa), Some(sb), Some(sc), Some(sr)] = values(1)? else {
        return Ok(Some(b"CoopMatMulAdd scopes must be integer literals"));
    };
    if sa != sb || sa != sc || sa != sr {
        return Ok(Some(
            b"CoopMatMulAdd requires all cooperative matrix operands to use the same scope",
        ));
    }
    let ([Some(ar), Some(br), Some(cr), Some(rr)], [Some(ac), Some(bc), Some(cc), Some(rc)]) =
        (values(2)?, values(3)?)
    else {
        return Ok(Some(
            b"CoopMatMulAdd row and column counts must be integer literals",
        ));
    };
    if ar != cr || ar != rr || ac != br || bc != cc || bc != rc {
        return Ok(Some(
            b"CoopMatMulAdd operand dimensions must satisfy A(MxK), B(KxN), and C/result(MxN)",
        ));
    }
    let (Some(a), Some(b), Some(c), Some(result)) = (
        matrix_type(m, a)?,
        matrix_type(m, b)?,
        matrix_type(m, c)?,
        matrix_type(m, result)?,
    ) else {
        return Ok(None);
    };
    let combo = CooperativeMatrixCombination {
        m: a.row_count,
        n: b.column_count,
        k: a.column_count,
        component_type_a: a.component_type,
        component_type_b: b.component_type,
        component_type_c: c.component_type,
        component_type_result: result.component_type,
        saturate,
        scope: a.scope,
    };
    insert(&mut out.cooperative_matrix_combinations, combo, |x| {
        (
            x.m,
            x.n,
            x.k,
            x.component_type_a,
            x.component_type_b,
            x.component_type_c,
            x.component_type_result,
            x.saturate,
            x.scope,
        )
    });
    Ok(None)
}

fn valid_data(m: &IrModule, id: InstId, index: usize, accumulate: bool) -> R<bool> {
    let ty = m.unwrap_array(m.without_rate(operand_type(m, id, index)?)?)?;
    if m.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    .is_some()
    {
        return Ok(true);
    }
    if accumulate {
        let Some(ty) = ty else { return Ok(false) };
        return Ok(matches!(
            m.require(ty)?.op(),
            IrOp::HLSLRWStructuredBufferType
                | IrOp::HLSLUnsizedRWStructuredBufferType
                | IrOp::HLSLRasterizerOrderedStructuredBufferType
                | IrOp::HLSLRWByteAddressBufferType
                | IrOp::HLSLUnsizedRWByteAddressBufferType
                | IrOp::HLSLRasterizerOrderedByteAddressBufferType
        ));
    }
    Ok(m.match_id_through_attributed_type(ty, |op| {
        op.is_in(
            IrOp::FirstHLSLStructuredBufferTypeBase,
            IrOp::LastHLSLStructuredBufferTypeBase,
        ) || op.is_in(
            IrOp::FirstByteAddressBufferTypeBase,
            IrOp::LastByteAddressBufferTypeBase,
        )
    })?
    .is_some())
}
fn vector_operand(m: &IrModule, id: InstId, index: usize) -> R<Option<InstId>> {
    as_op(m, operand_type(m, id, index)?, IrOp::CoopVectorType)
}

fn vector_combination(m: &IrModule, id: InstId, out: &mut Metadata) -> Validation {
    let count = m.require(id)?.operand_count();
    if !matches!(count, 10 | 13) {
        return Ok(Some(b"Malformed CoopVecMatMulAdd operand list"));
    }
    let (Some(input), Some(result)) = (
        vector_operand(m, id, 0)?,
        as_op(m, m.data_type(id)?, IrOp::CoopVectorType)?,
    ) else {
        return Ok(Some(
            b"CoopVecMatMulAdd input and result operands must have cooperative vector types",
        ));
    };
    let Some(input_interp) = int(m, id, 1)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd inputInterpretation operand must be an integer literal",
        ));
    };
    let Some(matrix_interp) = int(m, id, 5)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd matrixInterpretation operand must be an integer literal",
        ));
    };
    if !valid_data(m, id, 3, false)? {
        return Ok(Some(b"CoopVecMatMulAdd matrix operand must be a pointer, ByteAddressBuffer, or StructuredBuffer"));
    }
    let bias_interpretation = if count == 13 {
        let Some(bias) = int(m, id, 12)? else {
            return Ok(Some(
                b"CoopVecMatMulAdd biasInterpretation operand must be an integer literal",
            ));
        };
        if !valid_data(m, id, 10, false)? {
            return Ok(Some(b"CoopVecMatMulAdd bias operand must be a pointer, ByteAddressBuffer, or StructuredBuffer"));
        }
        interpretation(bias)
    } else {
        ScalarType::None as u32
    };
    if int(m, id, 7)?.is_none() {
        return Ok(Some(
            b"CoopVecMatMulAdd memoryLayout operand must be an integer literal",
        ));
    }
    let Some(transpose) = boolean(m, id, 8)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd transpose operand must be a bool literal",
        ));
    };
    let Some(k) = int(m, id, 6)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd k operand must be an integer literal",
        ));
    };
    let Some(factor) = int(m, id, 2)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd inputInterpretationPackingFactor operand must be an integer literal",
        ));
    };
    let Some(elements) = int(m, input, 1)? else {
        return Ok(Some(
            b"CoopVecMatMulAdd input element count must be known at compile time",
        ));
    };
    let packed =
        matches!(input_interp as i32,v if v==ScalarType::Int8 as i32||v==ScalarType::UInt8 as i32);
    if factor != 1 && !(packed && factor == 4) {
        return Ok(Some(
            b"CoopVecMatMulAdd input interpretation is invalid for the specified packing factor",
        ));
    }
    if factor == 1 {
        if k != elements {
            return Ok(Some(b"CoopVecMatMulAdd k operand must match input vector element count for non-packed input interpretations"));
        }
    } else if k > factor.wrapping_mul(elements) {
        return Ok(Some(b"CoopVecMatMulAdd k operand must be less than or equal to the input vector element count times the packing factor for packed input interpretations"));
    }
    let combo = CooperativeVectorCombination {
        input_type: component(m, input)?,
        input_interpretation: interpretation(input_interp),
        input_packing_factor: factor as u32,
        matrix_interpretation: interpretation(matrix_interp),
        bias_interpretation,
        result_type: component(m, result)?,
        transpose,
    };
    if combo.input_type != 0
        && combo.input_interpretation != 0
        && combo.matrix_interpretation != 0
        && combo.result_type != 0
    {
        insert(&mut out.cooperative_vector_combinations, combo, |x| {
            (
                x.input_type,
                x.input_interpretation,
                x.input_packing_factor,
                x.matrix_interpretation,
                x.bias_interpretation,
                x.result_type,
                x.transpose,
            )
        })
    }
    Ok(None)
}

fn training(m: &IrModule, id: InstId, out: &mut Metadata) -> Validation {
    let inst = m.require(id)?;
    let is_void = || -> R<_> {
        Ok(m.data_type(id)?
            .is_some_and(|ty| m.inst(ty).is_some_and(|v| v.op() == IrOp::VoidType)))
    };
    if inst.op() == IrOp::CoopVecOuterProductAccumulate {
        if inst.operand_count() != 7 {
            return Ok(Some(
                b"Malformed CoopVecOuterProductAccumulate operand list",
            ));
        }
        if vector_operand(m, id, 2)?.is_none() || vector_operand(m, id, 3)?.is_none() {
            return Ok(Some(b"CoopVecOuterProductAccumulate a and b operands must have cooperative vector types"));
        }
        if int(m, id, 4)?.is_none() {
            return Ok(Some(
                b"CoopVecOuterProductAccumulate memoryLayout operand must be an integer literal",
            ));
        }
        let Some(interp) = int(m, id, 5)? else {
            return Ok(Some(b"CoopVecOuterProductAccumulate matrixInterpretation operand must be an integer literal"));
        };
        if !valid_data(m, id, 0, true)? {
            return Ok(Some(b"CoopVecOuterProductAccumulate matrix operand must be a writable pointer, RWByteAddressBuffer, or RWStructuredBuffer"));
        }
        if !is_void()? {
            return Ok(Some(
                b"CoopVecOuterProductAccumulate result type must be void",
            ));
        }
        vector_usage(out, interpretation(interp), 0, true);
    } else {
        if inst.operand_count() != 3 {
            return Ok(Some(b"Malformed CoopVecReduceSumAccumulate operand list"));
        }
        let Some(ty) = vector_operand(m, id, 2)? else {
            return Ok(Some(
                b"CoopVecReduceSumAccumulate value operand must have a cooperative vector type",
            ));
        };
        if !valid_data(m, id, 0, true)? {
            return Ok(Some(b"CoopVecReduceSumAccumulate buffer operand must be a writable pointer, RWByteAddressBuffer, or RWStructuredBuffer"));
        }
        if !is_void()? {
            return Ok(Some(b"CoopVecReduceSumAccumulate result type must be void"));
        }
        vector_type(m, ty, true, out)?;
    }
    Ok(None)
}

/// Resolve types for metadata, but validate operations at their original source locations.
pub fn collect_cooperative_metadata(
    m: &IrModule,
    sink: &mut DiagnosticSink,
    out: &mut Metadata,
) -> Result<(), IrDiagnosticError> {
    let mut insts = Vec::new();
    m.find_all_insts_breadth_first(m.root(), &mut insts)?;
    for id in insts {
        let inst = m.require(id)?;
        if inst.is_decoration() {
            continue;
        }
        let resolved = m.get_resolved_inst_for_decorations(Some(id), false)?;
        if let Some(ty) = as_op(m, resolved, IrOp::CoopMatrixType)? {
            if let Some(t) = matrix_type(m, ty)? {
                insert(&mut out.cooperative_matrix_types, t, |x| {
                    (
                        x.component_type,
                        x.scope,
                        x.row_count,
                        x.column_count,
                        x.usage,
                    )
                })
            }
        } else if let Some(ty) = as_op(m, resolved, IrOp::CoopVectorType)? {
            vector_type(m, ty, false, out)?;
        }
        let message = match inst.op() {
            IrOp::CoopMatMulAdd => matrix_combination(m, id, out)?,
            IrOp::CoopVecMatMulAdd => vector_combination(m, id, out)?,
            IrOp::CoopVecOuterProductAccumulate | IrOp::CoopVecReduceSumAccumulate => {
                training(m, id, out)?
            }
            _ => None,
        };
        if let Some(message) = message {
            emit_generated(
                sink,
                b"irValidationFailed",
                &[
                    ("message", Value::Bytes(message)),
                    ("location", Value::Location(inst.source_loc)),
                ],
            )?;
        }
    }
    Ok(())
}
