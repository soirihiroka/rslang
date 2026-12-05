#include "core/slang-byte-encode-util.h"
#include "slang/slang-base-type-info.h"

#include <initializer_list>
#include <iostream>

using namespace Slang;

namespace
{
void printValues(const char* tag, std::initializer_list<uint64_t> values)
{
    std::cout << tag;
    for (auto value : values)
        std::cout << ' ' << value;
    std::cout << '\n';
}
}

int printPrimitiveTypes()
{
    if (!BaseTypeInfo::check())
        return 2;

    for (int index = 0; index < int(BaseType::CountOfPrimitives); ++index)
    {
        auto type = BaseType(index);
        auto& info = BaseTypeInfo::getInfo(type);
        auto text = BaseTypeInfo::asText(type);
        std::cout << "base " << index << ' ' << int(info.baseType) << ' ' << int(info.sizeInBytes)
                  << ' ' << int(info.flags) << ' ';
        std::cout.write(text.begin(), text.getLength());
        std::cout << '\n';
    }

    printValues("widths", {
        sizeof(BaseTypeInfo), sizeof(BaseType), sizeof(BarrierMemoryTypeFlags::Enum),
        sizeof(BarrierSemanticFlags::Enum), sizeof(SamplerStateFlavor), sizeof(AddressSpace),
        sizeof(MemoryScope), sizeof(AccessQualifier), sizeof(AnnotationKind),
    });
    printValues("base-sentinels", {uint64_t(BaseType::CountOfPrimitives), uint64_t(BaseType::CountOf)});
    printValues("barrier-memory", {
        BarrierMemoryTypeFlags::UavMemory, BarrierMemoryTypeFlags::GroupSharedMemory,
        BarrierMemoryTypeFlags::NodeInputMemory, BarrierMemoryTypeFlags::NodeOutputMemory,
        BarrierMemoryTypeFlags::AllMemory,
    });
    printValues("barrier-semantics", {
        BarrierSemanticFlags::Reorder, BarrierSemanticFlags::GroupSync,
        BarrierSemanticFlags::GroupScope, BarrierSemanticFlags::DeviceScope,
    });
    printValues("sampler", {
        uint64_t(SamplerStateFlavor::SamplerState), uint64_t(SamplerStateFlavor::SamplerComparisonState),
    });
    printValues("resource", {
        kCoreModule_ResourceAccessReadOnly, kCoreModule_ResourceAccessReadWrite,
        kCoreModule_ResourceAccessWriteOnly, kCoreModule_ResourceAccessRasterizerOrdered,
        kCoreModule_ResourceAccessFeedback,
    });
    printValues("shape", {
        kCoreModule_ShapeIndex1D, kCoreModule_ShapeIndex2D, kCoreModule_ShapeIndex3D,
        kCoreModule_ShapeIndexCube, kCoreModule_ShapeIndexBuffer,
    });
    printValues("texture", {
        kCoreModule_TextureShapeParameterIndex, kCoreModule_TextureIsArrayParameterIndex,
        kCoreModule_TextureIsMultisampleParameterIndex, kCoreModule_TextureSampleCountParameterIndex,
        kCoreModule_TextureAccessParameterIndex, kCoreModule_TextureIsShadowParameterIndex,
        kCoreModule_TextureIsCombinedParameterIndex, kCoreModule_TextureFormatParameterIndex,
    });
    printValues("address", {
        uint64_t(AddressSpace::Generic), uint64_t(AddressSpace::ThreadLocal),
        uint64_t(AddressSpace::Global), uint64_t(AddressSpace::GroupShared),
        uint64_t(AddressSpace::Uniform), uint64_t(AddressSpace::MetalObjectData),
        uint64_t(AddressSpace::Input), uint64_t(AddressSpace::BuiltinInput),
        uint64_t(AddressSpace::Output), uint64_t(AddressSpace::BuiltinOutput),
        uint64_t(AddressSpace::TaskPayloadWorkgroup), uint64_t(AddressSpace::Function),
        uint64_t(AddressSpace::StorageBuffer), uint64_t(AddressSpace::PushConstant),
        uint64_t(AddressSpace::RayPayloadKHR), uint64_t(AddressSpace::IncomingRayPayload),
        uint64_t(AddressSpace::CallableDataKHR), uint64_t(AddressSpace::IncomingCallableData),
        uint64_t(AddressSpace::HitObjectAttribute), uint64_t(AddressSpace::HitAttribute),
        uint64_t(AddressSpace::ShaderRecordBuffer), uint64_t(AddressSpace::UniformConstant),
        uint64_t(AddressSpace::Image), uint64_t(AddressSpace::SpecializationConstant),
        uint64_t(AddressSpace::NodePayloadAMDX), uint64_t(AddressSpace::LaunchParameter),
        uint64_t(AddressSpace::UserPointer),
    });
    printValues("scope", {
        uint64_t(MemoryScope::CrossDevice), uint64_t(MemoryScope::Device),
        uint64_t(MemoryScope::Workgroup), uint64_t(MemoryScope::Subgroup),
        uint64_t(MemoryScope::Invocation), uint64_t(MemoryScope::QueueFamily),
        uint64_t(MemoryScope::ShaderCall),
    });
    printValues("access", {
        uint64_t(AccessQualifier::ReadWrite), uint64_t(AccessQualifier::Read),
        uint64_t(AccessQualifier::Immutable), uint64_t(AccessQualifier::WriteOnly),
    });
    printValues("annotation", {
        uint64_t(AnnotationKind::Unknown), uint64_t(AnnotationKind::ForwardDerivative),
        uint64_t(AnnotationKind::FwdDiffForwardDerivativeWitnessTable),
        uint64_t(AnnotationKind::FwdDiffBackwardDerivativeWitnessTable),
        uint64_t(AnnotationKind::BackwardDerivativeApply),
        uint64_t(AnnotationKind::BackwardDerivativeContextRemat),
        uint64_t(AnnotationKind::BackwardDerivativeMinimalContext),
        uint64_t(AnnotationKind::BackwardDerivativeContext),
        uint64_t(AnnotationKind::BackwardDerivativePropagate),
        uint64_t(AnnotationKind::DifferentialPairType), uint64_t(AnnotationKind::DifferentialType),
        uint64_t(AnnotationKind::DifferentialPtrType), uint64_t(AnnotationKind::DifferentialPtrPairType),
        uint64_t(AnnotationKind::DifferentialZero), uint64_t(AnnotationKind::DifferentialAdd),
        uint64_t(AnnotationKind::CountOf),
    });
    for (uint32_t value = 0; value < 256; ++value)
    {
        std::cout << value << ' ' << int(ByteEncodeUtil::s_msb8[value])
                  << ' ' << ByteEncodeUtil::calcMsb8(value);
        for (uint32_t shift = 0; shift < 32; shift += 8)
        {
            const uint32_t lower = (uint32_t(1) << shift) - uint32_t(1);
            std::cout << ' ' << ByteEncodeUtil::calcMsb32(value << shift)
                      << ' ' << ByteEncodeUtil::calcMsb32((value << shift) | lower);
        }
        std::cout << '\n';
    }
    return 0;
}
