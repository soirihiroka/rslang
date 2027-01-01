// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/emission/slang-emit-hlsl-prelude.cpp and slang-emit-hlsl.h
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::{DiagnosticSink, Emission},
    emit_source_writer::SourceWriter,
    ir::{InstId, IrDiagnosticError, IrModule},
    ir_insts_info::{IrOp, get_ir_op_info},
    ir_util::{IrInterpolationMode, get_work_graph_record_element_type},
    ir_util_hlsl::{
        get_known_barrier_memory_type_flags, get_known_barrier_semantic_flags,
        is_valid_barrier_memory_type_flags, is_valid_barrier_semantic_flags,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
    type_system_shared::{
        BarrierMemoryTypeFlag as Memory, BarrierSemanticFlag as Semantic, MemoryScope,
    },
};

/// Public Slang scalar type numbers from slang.h.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarType {
    None = 0,
    Void = 1,
    Bool = 2,
    Int32 = 3,
    UInt32 = 4,
    Int64 = 5,
    UInt64 = 6,
    Float16 = 7,
    Float32 = 8,
    Float64 = 9,
    Int8 = 10,
    UInt8 = 11,
    Int16 = 12,
    UInt16 = 13,
    IntPtr = 14,
    UIntPtr = 15,
    BFloat16 = 16,
    FloatE4M3 = 17,
    FloatE5M2 = 18,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CooperativeMatrixUse {
    A = 0,
    B = 1,
    Accumulator = 2,
}

pub fn get_coop_mat_component_type_name(
    op: IrOp,
    sink: &mut DiagnosticSink,
    loc: SourceLoc,
) -> Emission<Option<&'static str>> {
    Ok(Some(match op {
        IrOp::Int8Type => "dx::linalg::ComponentType::I8",
        IrOp::UInt8Type => "dx::linalg::ComponentType::U8",
        IrOp::Int16Type => "dx::linalg::ComponentType::I16",
        IrOp::UInt16Type => "dx::linalg::ComponentType::U16",
        IrOp::IntType => "dx::linalg::ComponentType::I32",
        IrOp::UIntType => "dx::linalg::ComponentType::U32",
        IrOp::Int64Type => "dx::linalg::ComponentType::I64",
        IrOp::UInt64Type => "dx::linalg::ComponentType::U64",
        IrOp::HalfType => "dx::linalg::ComponentType::F16",
        IrOp::FloatType => "dx::linalg::ComponentType::F32",
        IrOp::DoubleType => "dx::linalg::ComponentType::F64",
        IrOp::FloatE4M3Type => "dx::linalg::ComponentType::F8_E4M3",
        IrOp::FloatE5M2Type => "dx::linalg::ComponentType::F8_E5M2",
        IrOp::BFloat16Type => {
            emit_generated(
                sink,
                b"unsupportedCoopMatElementTypeForHlsl",
                &[
                    ("typeName", DiagnosticValue::Bytes(get_ir_op_info(op).name)),
                    ("location", DiagnosticValue::Location(loc)),
                ],
            )?;
            return Ok(None);
        }
        _ => panic!("unexpected cooperative matrix element type"),
    }))
}

pub fn get_coop_mat_matrix_use_name(value: i64) -> &'static str {
    match value {
        n if n == CooperativeMatrixUse::A as i64 => "dx::linalg::MatrixUse::A",
        n if n == CooperativeMatrixUse::B as i64 => "dx::linalg::MatrixUse::B",
        n if n == CooperativeMatrixUse::Accumulator as i64 => "dx::linalg::MatrixUse::Accumulator",
        _ => panic!("unexpected cooperative matrix use"),
    }
}

pub fn get_coop_mat_matrix_scope_name(
    value: i64,
    sink: &mut DiagnosticSink,
    loc: SourceLoc,
) -> Emission<Option<&'static str>> {
    Ok(Some(match value as i32 {
        n if n == MemoryScope::Subgroup as i32 => "dx::linalg::MatrixScope::Wave",
        n if n == MemoryScope::Workgroup as i32 => "dx::linalg::MatrixScope::ThreadGroup",
        n if n == MemoryScope::Invocation as i32 => "dx::linalg::MatrixScope::Thread",
        _ => {
            emit_generated(
                sink,
                b"unsupportedCoopMatScopeForHlsl",
                &[
                    ("scopeVal", DiagnosticValue::Integer(value)),
                    ("location", DiagnosticValue::Location(loc)),
                ],
            )?;
            return Ok(None);
        }
    }))
}

pub fn get_coop_vec_component_type_enum(
    scalar: ScalarType,
    packing: i64,
    sm610_or_above: bool,
) -> &'static str {
    use ScalarType::*;
    let (modern, legacy) = match (scalar, packing == 1) {
        (Int8, false) => ("I8", "DATA_TYPE_SINT8_T4_PACKED"),
        (UInt8, false) => ("U8", "DATA_TYPE_UINT8_T4_PACKED"),
        (FloatE4M3, true) => ("F8_E4M3", "DATA_TYPE_FLOAT8_E4M3"),
        (FloatE5M2, true) => ("F8_E5M2", "DATA_TYPE_FLOAT8_E5M2"),
        (Float16, true) => ("F16", "DATA_TYPE_FLOAT16"),
        (Float32, true) => ("F32", "DATA_TYPE_FLOAT32"),
        (Int8, true) => ("I8", "DATA_TYPE_SINT8"),
        (Int16, true) => ("I16", "DATA_TYPE_SINT16"),
        (Int32, true) => ("I32", "DATA_TYPE_SINT32"),
        (UInt8, true) => ("U8", "DATA_TYPE_UINT8"),
        (UInt16, true) => ("U16", "DATA_TYPE_UINT16"),
        (UInt32, true) => ("U32", "DATA_TYPE_UINT32"),
        _ => panic!("unsupported cooperative vector component type or packing"),
    };
    if sm610_or_above { modern } else { legacy }
}

pub fn emit_work_graph_record_type(
    writer: &mut SourceWriter<'_>,
    m: &IrModule,
    ty: InstId,
    emit_type: impl FnOnce(&mut SourceWriter<'_>, InstId) -> Result<(), IrDiagnosticError>,
) -> Result<(), IrDiagnosticError> {
    writer.emit(match m.require(ty)?.op() {
        IrOp::DispatchNodeInputRecordType => "DispatchNodeInputRecord",
        IrOp::ThreadNodeInputRecordType => "ThreadNodeInputRecord",
        IrOp::GroupNodeInputRecordsType => "GroupNodeInputRecords",
        IrOp::EmptyNodeInputType => "EmptyNodeInput",
        IrOp::ThreadNodeOutputRecordsType => "ThreadNodeOutputRecords",
        IrOp::GroupNodeOutputRecordsType => "GroupNodeOutputRecords",
        IrOp::NodeOutputType => "NodeOutput",
        IrOp::NodeOutputArrayType => "NodeOutputArray",
        IrOp::EmptyNodeOutputType => "EmptyNodeOutput",
        IrOp::EmptyNodeOutputArrayType => "EmptyNodeOutputArray",
        _ => panic!("unrecognized work-graph record type"),
    });
    if let Some(element) = get_work_graph_record_element_type(m, ty)? {
        writer.emit("<");
        emit_type(writer, element)?;
        writer.emit(">");
    }
    Ok(())
}

fn emit_flags(
    writer: &mut SourceWriter<'_>,
    value: u32,
    flags: &[(u32, &str)],
    known: u32,
    special: (u32, &str),
) {
    assert_eq!(flags.iter().fold(0, |acc, (bit, _)| acc | bit), known);
    writer.emit("(");
    if value == special.0 {
        writer.emit(special.1);
    } else {
        let mut first = true;
        for &(bit, name) in flags {
            if value & bit == 0 {
                continue;
            }
            if !first {
                writer.emit(" | ");
            }
            writer.emit(name);
            first = false;
        }
        assert!(!first);
    }
    writer.emit(")");
}
pub fn emit_named_memory_type_flag_set(writer: &mut SourceWriter<'_>, value: u32) {
    assert!(is_valid_barrier_memory_type_flags(value));
    emit_flags(
        writer,
        value,
        &[
            (Memory::UavMemory as u32, "UAV_MEMORY"),
            (Memory::GroupSharedMemory as u32, "GROUP_SHARED_MEMORY"),
            (Memory::NodeInputMemory as u32, "NODE_INPUT_MEMORY"),
            (Memory::NodeOutputMemory as u32, "NODE_OUTPUT_MEMORY"),
        ],
        get_known_barrier_memory_type_flags(),
        (Memory::AllMemory as u32, "ALL_MEMORY"),
    );
}
pub fn emit_named_semantic_flag_set(writer: &mut SourceWriter<'_>, value: u32) {
    assert!(is_valid_barrier_semantic_flags(value));
    emit_flags(
        writer,
        value,
        &[
            (Semantic::GroupSync as u32, "GROUP_SYNC"),
            (Semantic::GroupScope as u32, "GROUP_SCOPE"),
            (Semantic::DeviceScope as u32, "DEVICE_SCOPE"),
        ],
        get_known_barrier_semantic_flags(),
        (Semantic::Reorder as u32, "REORDER"),
    );
}
pub fn get_interpolation_modifier_keyword(value: i32) -> &'static str {
    use IrInterpolationMode::*;
    match value {
        v if v == PerVertex as i32 || v == NoInterpolation as i32 => "nointerpolation",
        v if v == NoPerspective as i32 => "noperspective",
        v if v == Linear as i32 => "linear",
        v if v == Sample as i32 => "sample",
        v if v == Centroid as i32 => "centroid",
        _ => "",
    }
}

// Generated by tools/generate-emission-tables.py hlsl from pinned Slang.
pub const BUILTIN_PRELUDE64_BIT_CAST: &str = r#"
uint64_t _slang_asuint64(double x)
{
    uint32_t low;
    uint32_t high;
    asuint(x, low, high);
    return ((uint64_t)high << 32) | low;
}

double _slang_asdouble(uint64_t x)
{
    uint32_t low = x & 0xFFFFFFFF;
    uint32_t high = x >> 32;
    return asdouble(low, high);
}
"#;
pub const COOP_VEC_PRELUDE_SM610: &str = r#"
template<
    typename OutElTy,
    dx::linalg::ComponentEnum MatDT,
    uint MatM,
    uint MatK,
    dx::linalg::MatrixLayoutEnum LoadLayout,
    dx::linalg::ComponentEnum InputDT,
    uint InputVecDim,
    typename BufTy,
    typename InElTy>
vector<OutElTy, MatM> __slang_linalg_Mul(
    BufTy matBuf,
    uint matOff,
    uint matStr,
    vector<InElTy, InputVecDim> input)
{
    using MatTy = dx::linalg::Matrix<
        MatDT,
        MatM,
        MatK,
        dx::linalg::MatrixUse::A,
        dx::linalg::MatrixScope::Thread>;
    MatTy mat = MatTy::template Load<LoadLayout>(matBuf, matOff, matStr);
    return dx::linalg::MultiplyAdd<OutElTy>(
        mat,
        dx::linalg::MakeInterpretedVector<InputDT>(input),
        (vector<OutElTy, MatM>)0);
}

template<
    typename OutElTy,
    dx::linalg::ComponentEnum MatDT,
    uint MatM,
    uint MatK,
    dx::linalg::MatrixLayoutEnum LoadLayout,
    dx::linalg::ComponentEnum InputDT,
    uint InputVecDim,
    typename BiasElTy,
    uint BiasVecDim,
    typename MatBufTy,
    typename BiasBufTy,
    typename InElTy>
vector<OutElTy, MatM> __slang_linalg_MulAdd(
    MatBufTy matBuf,
    uint matOff,
    uint matStr,
    BiasBufTy biasBuf,
    uint biasOff,
    vector<InElTy, InputVecDim> input)
{
    using MatTy = dx::linalg::Matrix<
        MatDT,
        MatM,
        MatK,
        dx::linalg::MatrixUse::A,
        dx::linalg::MatrixScope::Thread>;
    MatTy mat = MatTy::template Load<LoadLayout>(matBuf, matOff, matStr);
    using BiasVecTy = vector<BiasElTy, BiasVecDim>;
    BiasVecTy biasVec = biasBuf.template Load<BiasVecTy>(biasOff);
    return dx::linalg::MultiplyAdd<OutElTy>(
        mat,
        dx::linalg::MakeInterpretedVector<InputDT>(input),
        biasVec);
}

template<
    typename ElTy,
    dx::linalg::ComponentEnum MatDT,
    uint MatM,
    uint MatN,
    dx::linalg::MatrixLayoutEnum /*IgnoredMemoryLayout*/,
    typename BufTy>
void __slang_linalg_OuterProductAccumulate(
    vector<ElTy, MatM> a,
    vector<ElTy, MatN> b,
    BufTy matBuf,
    uint matOff,
    uint /*IgnoredMatrixStride*/)
{
    using AccTy = dx::linalg::Matrix<
        MatDT,
        MatM,
        MatN,
        dx::linalg::MatrixUse::Accumulator,
        dx::linalg::MatrixScope::Thread>;
    AccTy acc = dx::linalg::OuterProduct<MatDT>(a, b);
    acc.InterlockedAccumulate(matBuf, matOff);
}

template<typename ElTy, uint N, typename BufTy>
void __slang_linalg_VectorAccumulate(vector<ElTy, N> inputVec, BufTy buffer, uint offset)
{
    dx::linalg::InterlockedAccumulate(buffer, offset, inputVec);
}
"#;
pub const COOP_VEC_PRELUDE_SM609: &str = r#"
template<
    typename OutElTy,
    dx::linalg::DataType MatDT,
    uint MatM,
    uint MatK,
    dx::linalg::MatrixLayout MatML,
    bool MatTranspose,
    dx::linalg::DataType InputDT,
    uint InputVecDim,
    typename BufTy,
    typename InElTy,
    bool OutputIsUnsigned,
    bool InputIsUnsigned>
vector<OutElTy, MatM> __slang_linalg_Mul(
    BufTy matBuf,
    uint matOff,
    uint matStr,
    vector<InElTy, InputVecDim> input)
{
    vector<OutElTy, MatM> __slang_r = (vector<OutElTy, MatM>)0;
    __builtin_MatVecMul(__slang_r, OutputIsUnsigned, input, InputIsUnsigned, InputDT, matBuf, matOff,
        MatDT, MatM, MatK, MatML, MatTranspose, matStr);
    return __slang_r;
}

template<
    typename OutElTy,
    dx::linalg::DataType MatDT,
    uint MatM,
    uint MatK,
    dx::linalg::MatrixLayout MatML,
    bool MatTranspose,
    dx::linalg::DataType InputDT,
    uint InputVecDim,
    dx::linalg::DataType BiasDT,
    typename MatBufTy,
    typename BiasBufTy,
    typename InElTy,
    bool OutputIsUnsigned,
    bool InputIsUnsigned>
vector<OutElTy, MatM> __slang_linalg_MulAdd(
    MatBufTy matBuf,
    uint matOff,
    uint matStr,
    BiasBufTy biasBuf,
    uint biasOff,
    vector<InElTy, InputVecDim> input)
{
    vector<OutElTy, MatM> __slang_r = (vector<OutElTy, MatM>)0;
    __builtin_MatVecMulAdd(__slang_r, OutputIsUnsigned, input, InputIsUnsigned, InputDT, matBuf,
        matOff, MatDT, MatM, MatK, MatML, MatTranspose, matStr, biasBuf, biasOff, BiasDT);
    return __slang_r;
}

template<typename ElTy, dx::linalg::DataType MatDT, uint MatM, uint MatN, dx::linalg::MatrixLayout MatML, typename BufTy>
void __slang_linalg_OuterProductAccumulate(
    vector<ElTy, MatM> a,
    vector<ElTy, MatN> b,
    BufTy matBuf,
    uint matOff,
    uint matStr)
{
    __builtin_OuterProductAccumulate(a, b, matBuf, matOff, MatDT, MatML, matStr);
}

template<typename ElTy, uint N, typename BufTy>
void __slang_linalg_VectorAccumulate(vector<ElTy, N> inputVec, BufTy buffer, uint offset)
{
    __builtin_VectorAccumulate(inputVec, buffer, offset);
}
"#;
pub const COOP_MAT_PRELUDE: &str = r#"
template<
    dx::linalg::ComponentEnum CT,
    int M,
    int N,
    dx::linalg::MatrixUseEnum U,
    dx::linalg::MatrixScopeEnum S>
dx::linalg::Matrix<CT, M, N, U, S> __slang_cm_add(
    dx::linalg::Matrix<CT, M, N, U, S> a,
    dx::linalg::Matrix<CT, M, N, U, S> b)
{
    dx::linalg::Matrix<CT, M, N, U, S> c;
    int len = a.Length();
    for (int i = 0; i < len; i++)
        c.Set(i, a.Get(i) + b.Get(i));
    return c;
}

template<
    dx::linalg::ComponentEnum CT,
    int M,
    int N,
    dx::linalg::MatrixUseEnum U,
    dx::linalg::MatrixScopeEnum S>
dx::linalg::Matrix<CT, M, N, U, S> __slang_cm_sub(
    dx::linalg::Matrix<CT, M, N, U, S> a,
    dx::linalg::Matrix<CT, M, N, U, S> b)
{
    dx::linalg::Matrix<CT, M, N, U, S> c;
    int len = a.Length();
    for (int i = 0; i < len; i++)
        c.Set(i, a.Get(i) - b.Get(i));
    return c;
}

template<
    dx::linalg::ComponentEnum CT,
    int M,
    int N,
    dx::linalg::MatrixUseEnum U,
    dx::linalg::MatrixScopeEnum S>
dx::linalg::Matrix<CT, M, N, U, S> __slang_cm_mul(
    dx::linalg::Matrix<CT, M, N, U, S> a,
    dx::linalg::Matrix<CT, M, N, U, S> b)
{
    dx::linalg::Matrix<CT, M, N, U, S> c;
    int len = a.Length();
    for (int i = 0; i < len; i++)
        c.Set(i, a.Get(i) * b.Get(i));
    return c;
}

template<
    dx::linalg::ComponentEnum CT,
    int M,
    int N,
    dx::linalg::MatrixUseEnum U,
    dx::linalg::MatrixScopeEnum S>
dx::linalg::Matrix<CT, M, N, U, S> __slang_cm_div(
    dx::linalg::Matrix<CT, M, N, U, S> a,
    dx::linalg::Matrix<CT, M, N, U, S> b)
{
    dx::linalg::Matrix<CT, M, N, U, S> c;
    int len = a.Length();
    for (int i = 0; i < len; i++)
        c.Set(i, a.Get(i) / b.Get(i));
    return c;
}

template<
    dx::linalg::ComponentEnum CT,
    int M,
    int N,
    dx::linalg::MatrixUseEnum U,
    dx::linalg::MatrixScopeEnum S>
dx::linalg::Matrix<CT, M, N, U, S> __slang_cm_neg(dx::linalg::Matrix<CT, M, N, U, S> a)
{
    dx::linalg::Matrix<CT, M, N, U, S> c;
    int len = a.Length();
    for (int i = 0; i < len; i++)
        c.Set(i, -a.Get(i));
    return c;
}

// dx::linalg::Matrix::MultiplyAccumulate() is a void mutating method, but kIROp_CoopMatMulAdd
// is a value-producing IR instruction whose result may be consumed by subsequent instructions.
// This wrapper adapts the void mutation into a value-returning function so the emitter can
// treat the operation as a single expression.
template<
    dx::linalg::ComponentEnum CT_A,
    dx::linalg::ComponentEnum CT_B,
    dx::linalg::ComponentEnum CT_D,
    int RM,
    int RK,
    int RN,
    dx::linalg::MatrixScopeEnum RS>
dx::linalg::Matrix<CT_D, RM, RN, dx::linalg::MatrixUse::Accumulator, RS>
__slang_cm_muladd(
    dx::linalg::Matrix<CT_A, RM, RK, dx::linalg::MatrixUse::A, RS> a,
    dx::linalg::Matrix<CT_B, RK, RN, dx::linalg::MatrixUse::B, RS> b,
    dx::linalg::Matrix<CT_D, RM, RN, dx::linalg::MatrixUse::Accumulator, RS> c)
{
    c.MultiplyAccumulate(a, b);
    return c;
}
"#;
