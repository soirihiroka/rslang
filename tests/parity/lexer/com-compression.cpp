#include "core/slang-deflate-compression-system.h"
#include "core/slang-lz4-compression-system.h"

#include <bit>
#include <cstddef>

using namespace Slang;

extern "C" ICompressionSystem* getNativeCompressionSystem(uint32_t kind)
{
    switch (CompressionSystemType(kind))
    {
    case CompressionSystemType::Deflate:
        return DeflateCompressionSystem::getSingleton();
    case CompressionSystemType::LZ4:
        return LZ4CompressionSystem::getSingleton();
    default:
        return nullptr;
    }
}

extern "C" void describeCompressionSystem(ICompressionSystem* system, uint32_t* result)
{
    const CompressionStyle style;
    size_t index = 0;
    result[index++] = uint32_t(system->getSystemType());
    result[index++] = sizeof(CompressionStyle);
    result[index++] = alignof(CompressionStyle);
    result[index++] = offsetof(CompressionStyle, m_level);
    result[index++] = uint32_t(style.m_type);
    result[index++] = std::bit_cast<uint32_t>(style.m_level);
    result[index++] = system->addRef();
    result[index++] = system->release();
    void* candidate = nullptr;
    const SlangUUID ids[] = {ISlangUnknown::getTypeGuid(), ICompressionSystem::getTypeGuid()};
    for (const auto& id : ids)
    {
        result[index++] = uint32_t(system->queryInterface(id, &candidate));
        result[index++] = candidate == system;
        if (candidate)
            static_cast<ISlangUnknown*>(candidate)->release();
        candidate = nullptr;
    }
    candidate = system;
    result[index++] = uint32_t(system->queryInterface(ISlangBlob::getTypeGuid(), &candidate));
    result[index++] = candidate == system;
}

extern "C" SlangResult compressThroughInterface(
    ICompressionSystem* system,
    const CompressionStyle* style,
    const uint8_t* input,
    size_t inputSize,
    ISlangBlob** output)
{
    return system->compress(style, input, inputSize, output);
}

extern "C" SlangResult decompressThroughInterface(
    ICompressionSystem* system,
    const uint8_t* input,
    size_t inputSize,
    uint8_t* output,
    size_t outputSize)
{
    return system->decompress(input, inputSize, outputSize, output);
}
