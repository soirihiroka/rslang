use std::{env, fmt::Write as _, process::Command};

use rslang::{
    base_type_info::BaseTypeInfo,
    byte_encode_util::{MSB8, calc_msb8, calc_msb32},
    type_system_shared::*,
};

fn write_values(result: &mut String, tag: &str, values: &[u64]) {
    result.push_str(tag);
    for value in values {
        write!(result, " {value}").unwrap();
    }
    result.push('\n');
}

#[test]
#[ignore = "requires the native primitive-type probe built by GitHub Actions"]
fn matches_pinned_primitive_types_and_bit_indices() {
    let program = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let native = Command::new(program)
        .arg("primitive-types")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "native probe failed: {}",
        native.status
    );

    assert!(BaseTypeInfo::check());
    let mut expected = String::new();
    for base in [
        BaseType::Void,
        BaseType::Bool,
        BaseType::Int8,
        BaseType::Int16,
        BaseType::Int,
        BaseType::Int64,
        BaseType::UInt8,
        BaseType::UInt16,
        BaseType::UInt,
        BaseType::UInt64,
        BaseType::Half,
        BaseType::Float,
        BaseType::Double,
        BaseType::Char,
        BaseType::IntPtr,
        BaseType::UIntPtr,
    ] {
        let info = BaseTypeInfo::get_info(base);
        writeln!(
            expected,
            "base {} {} {} {} {}",
            base as i32,
            info.base_type,
            info.size_in_bytes,
            info.flags,
            std::str::from_utf8(BaseTypeInfo::as_text(base)).unwrap()
        )
        .unwrap();
    }
    write_values(
        &mut expected,
        "widths",
        &[
            size_of::<BaseTypeInfo>() as u64,
            size_of::<BaseType>() as u64,
            size_of::<BarrierMemoryTypeFlag>() as u64,
            size_of::<BarrierSemanticFlag>() as u64,
            size_of::<SamplerStateFlavor>() as u64,
            size_of::<AddressSpace>() as u64,
            size_of::<MemoryScope>() as u64,
            size_of::<AccessQualifier>() as u64,
            size_of::<AnnotationKind>() as u64,
        ],
    );
    write_values(
        &mut expected,
        "base-sentinels",
        &[BaseType::CountOfPrimitives as u64, BaseType::CountOf as u64],
    );
    write_values(
        &mut expected,
        "barrier-memory",
        &[
            BarrierMemoryTypeFlag::UavMemory as u64,
            BarrierMemoryTypeFlag::GroupSharedMemory as u64,
            BarrierMemoryTypeFlag::NodeInputMemory as u64,
            BarrierMemoryTypeFlag::NodeOutputMemory as u64,
            BarrierMemoryTypeFlag::AllMemory as u64,
        ],
    );
    write_values(
        &mut expected,
        "barrier-semantics",
        &[
            BarrierSemanticFlag::Reorder as u64,
            BarrierSemanticFlag::GroupSync as u64,
            BarrierSemanticFlag::GroupScope as u64,
            BarrierSemanticFlag::DeviceScope as u64,
        ],
    );
    write_values(
        &mut expected,
        "sampler",
        &[
            SamplerStateFlavor::SamplerState as u64,
            SamplerStateFlavor::SamplerComparisonState as u64,
        ],
    );
    write_values(
        &mut expected,
        "resource",
        &[
            RESOURCE_ACCESS_READ_ONLY as u64,
            RESOURCE_ACCESS_READ_WRITE as u64,
            RESOURCE_ACCESS_WRITE_ONLY as u64,
            RESOURCE_ACCESS_RASTERIZER_ORDERED as u64,
            RESOURCE_ACCESS_FEEDBACK as u64,
        ],
    );
    write_values(
        &mut expected,
        "shape",
        &[
            SHAPE_INDEX_1D as u64,
            SHAPE_INDEX_2D as u64,
            SHAPE_INDEX_3D as u64,
            SHAPE_INDEX_CUBE as u64,
            SHAPE_INDEX_BUFFER as u64,
        ],
    );
    write_values(
        &mut expected,
        "texture",
        &[
            TEXTURE_SHAPE_PARAMETER_INDEX as u64,
            TEXTURE_IS_ARRAY_PARAMETER_INDEX as u64,
            TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX as u64,
            TEXTURE_SAMPLE_COUNT_PARAMETER_INDEX as u64,
            TEXTURE_ACCESS_PARAMETER_INDEX as u64,
            TEXTURE_IS_SHADOW_PARAMETER_INDEX as u64,
            TEXTURE_IS_COMBINED_PARAMETER_INDEX as u64,
            TEXTURE_FORMAT_PARAMETER_INDEX as u64,
        ],
    );
    write_values(
        &mut expected,
        "address",
        &[
            AddressSpace::Generic as u64,
            AddressSpace::ThreadLocal as u64,
            AddressSpace::Global as u64,
            AddressSpace::GroupShared as u64,
            AddressSpace::Uniform as u64,
            AddressSpace::MetalObjectData as u64,
            AddressSpace::Input as u64,
            AddressSpace::BuiltinInput as u64,
            AddressSpace::Output as u64,
            AddressSpace::BuiltinOutput as u64,
            AddressSpace::TaskPayloadWorkgroup as u64,
            AddressSpace::Function as u64,
            AddressSpace::StorageBuffer as u64,
            AddressSpace::PushConstant as u64,
            AddressSpace::RayPayloadKHR as u64,
            AddressSpace::IncomingRayPayload as u64,
            AddressSpace::CallableDataKHR as u64,
            AddressSpace::IncomingCallableData as u64,
            AddressSpace::HitObjectAttribute as u64,
            AddressSpace::HitAttribute as u64,
            AddressSpace::ShaderRecordBuffer as u64,
            AddressSpace::UniformConstant as u64,
            AddressSpace::Image as u64,
            AddressSpace::SpecializationConstant as u64,
            AddressSpace::NodePayloadAMDX as u64,
            AddressSpace::LaunchParameter as u64,
            AddressSpace::UserPointer as u64,
        ],
    );
    write_values(
        &mut expected,
        "scope",
        &[
            MemoryScope::CrossDevice as u64,
            MemoryScope::Device as u64,
            MemoryScope::Workgroup as u64,
            MemoryScope::Subgroup as u64,
            MemoryScope::Invocation as u64,
            MemoryScope::QueueFamily as u64,
            MemoryScope::ShaderCall as u64,
        ],
    );
    write_values(
        &mut expected,
        "access",
        &[
            AccessQualifier::ReadWrite as u64,
            AccessQualifier::Read as u64,
            AccessQualifier::Immutable as u64,
            AccessQualifier::WriteOnly as u64,
        ],
    );
    write_values(
        &mut expected,
        "annotation",
        &[
            AnnotationKind::Unknown as u64,
            AnnotationKind::ForwardDerivative as u64,
            AnnotationKind::FwdDiffForwardDerivativeWitnessTable as u64,
            AnnotationKind::FwdDiffBackwardDerivativeWitnessTable as u64,
            AnnotationKind::BackwardDerivativeApply as u64,
            AnnotationKind::BackwardDerivativeContextRemat as u64,
            AnnotationKind::BackwardDerivativeMinimalContext as u64,
            AnnotationKind::BackwardDerivativeContext as u64,
            AnnotationKind::BackwardDerivativePropagate as u64,
            AnnotationKind::DifferentialPairType as u64,
            AnnotationKind::DifferentialType as u64,
            AnnotationKind::DifferentialPtrType as u64,
            AnnotationKind::DifferentialPtrPairType as u64,
            AnnotationKind::DifferentialZero as u64,
            AnnotationKind::DifferentialAdd as u64,
            AnnotationKind::CountOf as u64,
        ],
    );
    for value in 0..=255_u32 {
        write!(
            expected,
            "{value} {} {}",
            MSB8[value as usize],
            calc_msb8(value)
        )
        .unwrap();
        for shift in [0, 8, 16, 24] {
            let lower = (1_u32 << shift) - 1;
            write!(
                expected,
                " {} {}",
                calc_msb32(value << shift),
                calc_msb32((value << shift) | lower)
            )
            .unwrap();
        }
        expected.push('\n');
    }
    let native = String::from_utf8(native.stdout).unwrap();
    let mut rows = native.lines();
    for (index, expected) in expected.lines().enumerate() {
        assert_eq!(
            rows.next(),
            Some(expected),
            "primitive type probe row {}",
            index + 1
        );
    }
    assert_eq!(rows.next(), None);
}
