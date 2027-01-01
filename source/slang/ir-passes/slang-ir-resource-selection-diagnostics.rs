// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-resource-selection-diagnostics.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilitySet,
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_util::{get_diagnostic_source_loc, is_debug_info_inst},
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use spirv::Op;
use std::collections::{HashSet, VecDeque};

#[derive(Copy, Clone, PartialEq, Eq)]
enum Dependence {
    Independent,
    Derivative,
    Unknown,
}

fn assembly(m: &IrModule, id: InstId) -> Result<Dependence, IrError> {
    let mut opcode = m.require(id)?.checked_operand(0)?;
    if let Some(global) =
        m.match_through_attributed_type(opcode, |op| op.main_op() == IrOp::GlobalValueRef)?
    {
        opcode = global.checked_operand(0)?;
    }
    let operand = m
        .match_through_attributed_type(opcode, |op| {
            matches!(
                op.main_op(),
                IrOp::SPIRVAsmOperandEnum
                    | IrOp::SPIRVAsmOperandLiteral
                    | IrOp::SPIRVAsmOperandTruncate
            )
        })?
        .ok_or(IrError::InvalidOperand)?;
    if operand.op() == IrOp::SPIRVAsmOperandTruncate {
        return Ok(Dependence::Independent);
    }
    let word = m
        .int_literal_value(operand.checked_operand(0)?)?
        .ok_or(IrError::InvalidOperand)? as u32;
    Ok(match Op::from_u32(word) {
        Some(
            Op::ImageSampleImplicitLod
            | Op::ImageSampleDrefImplicitLod
            | Op::ImageSampleProjImplicitLod
            | Op::ImageSampleProjDrefImplicitLod
            | Op::ImageSparseSampleImplicitLod
            | Op::ImageSparseSampleDrefImplicitLod
            | Op::ImageSparseSampleProjImplicitLod
            | Op::ImageSparseSampleProjDrefImplicitLod
            | Op::ImageQueryLod
            | Op::DPdx
            | Op::DPdy
            | Op::Fwidth
            | Op::DPdxFine
            | Op::DPdyFine
            | Op::FwidthFine
            | Op::DPdxCoarse
            | Op::DPdyCoarse
            | Op::FwidthCoarse,
        ) => Dependence::Derivative,
        Some(
            Op::ImageSampleExplicitLod
            | Op::ImageSampleDrefExplicitLod
            | Op::ImageSampleProjExplicitLod
            | Op::ImageSampleProjDrefExplicitLod
            | Op::ImageSparseSampleExplicitLod
            | Op::ImageSparseSampleDrefExplicitLod
            | Op::ImageSparseSampleProjExplicitLod
            | Op::ImageSparseSampleProjDrefExplicitLod
            | Op::ImageFetch
            | Op::ImageSparseFetch
            | Op::ImageRead
            | Op::ImageSparseRead
            | Op::ImageWrite
            | Op::ImageGather
            | Op::ImageDrefGather
            | Op::ImageSparseGather
            | Op::ImageSparseDrefGather
            | Op::ImageQuerySize
            | Op::ImageQuerySizeLod
            | Op::ImageQueryLevels
            | Op::ImageQuerySamples
            | Op::ImageSparseTexelsResident
            | Op::Image
            | Op::SampledImage
            | Op::Capability
            | Op::Extension
            | Op::TypeStruct
            | Op::CompositeExtract
            | Op::CompositeConstruct
            | Op::VectorShuffle
            | Op::CopyObject
            | Op::FConvert
            | Op::SConvert
            | Op::UConvert
            | Op::Bitcast
            | Op::Load
            | Op::Store,
        ) => Dependence::Independent,
        _ => Dependence::Unknown,
    })
}

fn ordinary(m: &IrModule, id: InstId) -> Result<Dependence, IrError> {
    let op = m.require(id)?.op();
    if matches!(op, IrOp::RequireComputeDerivative | IrOp::Sample) {
        return Ok(Dependence::Derivative);
    }
    if m.match_through_attributed_type(Some(id), |op| {
        op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
            || is_ir_type_op(op)
            || op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
    })?
    .is_some()
        || is_debug_info_inst(m, id)?
    {
        return Ok(Dependence::Independent);
    }
    Ok(match op {
        IrOp::Add
        | IrOp::Sub
        | IrOp::Mul
        | IrOp::Div
        | IrOp::IRem
        | IrOp::FRem
        | IrOp::Lsh
        | IrOp::Rsh
        | IrOp::Eql
        | IrOp::Neq
        | IrOp::Greater
        | IrOp::Less
        | IrOp::Geq
        | IrOp::Leq
        | IrOp::BitAnd
        | IrOp::BitOr
        | IrOp::BitXor
        | IrOp::And
        | IrOp::Or
        | IrOp::Neg
        | IrOp::Not
        | IrOp::BitNot
        | IrOp::Select
        | IrOp::BitfieldExtract
        | IrOp::BitfieldInsert
        | IrOp::Var
        | IrOp::Load
        | IrOp::Store
        | IrOp::SwizzledStore
        | IrOp::MatrixSwizzleStore
        | IrOp::LoadFromUninitializedMemory
        | IrOp::DefaultConstruct
        | IrOp::MakeVector
        | IrOp::MakeMatrix
        | IrOp::MakeMatrixFromScalar
        | IrOp::MakeVectorFromScalar
        | IrOp::MakeStruct
        | IrOp::MakeTuple
        | IrOp::MakeArray
        | IrOp::MakeArrayFromElement
        | IrOp::MatrixReshape
        | IrOp::VectorReshape
        | IrOp::Swizzle
        | IrOp::SwizzleSet
        | IrOp::FieldExtract
        | IrOp::FieldAddress
        | IrOp::GetElement
        | IrOp::GetElementPtr
        | IrOp::GetOffsetPtr
        | IrOp::GetTupleElement
        | IrOp::BuiltinCast
        | IrOp::BitCast
        | IrOp::Reinterpret
        | IrOp::IntCast
        | IrOp::FloatCast
        | IrOp::CastIntToFloat
        | IrOp::CastFloatToInt
        | IrOp::PtrCast
        | IrOp::CastPtrToInt
        | IrOp::CastIntToPtr
        | IrOp::CastPtrToBool
        | IrOp::CastToVoid
        | IrOp::GlobalValueRef
        | IrOp::MakeCombinedTextureSampler
        | IrOp::CombinedTextureSamplerGetTexture
        | IrOp::CombinedTextureSamplerGetSampler
        | IrOp::SampleGrad
        | IrOp::ImageGatherOffset
        | IrOp::ImageLoad
        | IrOp::ImageStore
        | IrOp::ImageSubscript
        | IrOp::ImageTexelPointer
        | IrOp::SubpassLoad
        | IrOp::GetStructuredBufferPtr
        | IrOp::GetUntypedBufferPtr
        | IrOp::SPIRVLoadTexelPointerFromHeap
        | IrOp::StructuredBufferLoad
        | IrOp::StructuredBufferLoadStatus
        | IrOp::ByteAddressBufferLoad
        | IrOp::ByteAddressBufferStore
        | IrOp::RWStructuredBufferLoad
        | IrOp::RWStructuredBufferLoadStatus
        | IrOp::RWStructuredBufferGetElementPtr
        | IrOp::RWStructuredBufferStore
        | IrOp::StructuredBufferAppend
        | IrOp::StructuredBufferConsume
        | IrOp::StructuredBufferGetDimensions
        | IrOp::NonUniformResourceIndex
        | IrOp::TreatAsDynamicUniform
        | IrOp::UnconditionalBranch
        | IrOp::ConditionalBranch
        | IrOp::Loop
        | IrOp::IfElse
        | IrOp::Switch
        | IrOp::Return
        | IrOp::Unreachable
        | IrOp::MissingReturn
        | IrOp::Discard
        | IrOp::RequirePrelude
        | IrOp::RequireTargetExtension
        | IrOp::RequireMaximallyReconverges
        | IrOp::RequireQuadDerivatives => Dependence::Independent,
        _ => Dependence::Unknown,
    })
}

fn dependence(m: &IrModule, caps: &CapabilitySet, consumer: InstId) -> Result<Dependence, IrError> {
    let mut pending = VecDeque::from([consumer]);
    let mut visited = HashSet::from([consumer]);
    let mut result = Dependence::Independent;
    while let Some(id) = pending.pop_front() {
        if let Some(call) =
            m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
        {
            let resolved = m.get_resolved_inst_for_decorations(call.checked_operand(0)?, false)?;
            let Some(func) =
                m.match_id_through_attributed_type(resolved, |op| op.main_op() == IrOp::Func)?
            else {
                result = Dependence::Unknown;
                continue;
            };
            if m.find_target_intrinsic_definition(func, caps)?.is_some()
                || m.children(func)?.next().is_none()
            {
                result = Dependence::Unknown;
                continue;
            }
            if visited.insert(func) {
                for block in m.children(func)? {
                    let mut next = m.first_ordinary_inst(block)?;
                    while let Some(child) = next {
                        if visited.insert(child) {
                            pending.push_back(child);
                        }
                        next = m.require(child)?.next();
                    }
                }
            }
            continue;
        }
        // A known derivative takes priority even after encountering an opaque operation.
        if let Some(block) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::SPIRVAsm)?
        {
            for child in m.children(block)? {
                if let Some(inst) = m.match_id_through_attributed_type(Some(child), |op| {
                    op.main_op() == IrOp::SPIRVAsmInst
                })? {
                    match assembly(m, inst)? {
                        Dependence::Derivative => return Ok(Dependence::Derivative),
                        Dependence::Unknown => result = Dependence::Unknown,
                        Dependence::Independent => {}
                    }
                }
            }
        } else {
            match ordinary(m, id)? {
                Dependence::Derivative => return Ok(Dependence::Derivative),
                Dependence::Unknown => result = Dependence::Unknown,
                Dependence::Independent => {}
            }
        }
    }
    Ok(result)
}

/// Warn once at the original resource consumer before introducing conditional execution.
pub fn diagnose_resource_selection_dispatch(
    m: &IrModule,
    caps: &CapabilitySet,
    sink: &mut DiagnosticSink,
    consumer: InstId,
) -> Result<(), IrDiagnosticError> {
    let diagnostic: &[u8] = match dependence(m, caps, consumer)? {
        Dependence::Independent => return Ok(()),
        Dependence::Derivative => b"resourceSelectionIntroducesConditionalDerivative",
        Dependence::Unknown => b"resourceSelectionIntroducesConditionalUnknownOperation",
    };
    emit_generated(
        sink,
        diagnostic,
        &[(
            "location",
            DiagnosticValue::Location(get_diagnostic_source_loc(m, consumer)?),
        )],
    )?;
    Ok(())
}
