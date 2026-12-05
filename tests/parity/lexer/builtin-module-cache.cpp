#include "core/slang-builtin-module-cache.h"

#include <cstring>

using namespace Slang;

extern "C" SlangResult writeNativeBuiltinModuleCache(
    const char* path,
    uint64_t timestamp,
    const uint8_t* payload,
    size_t size)
{
    return BuiltinModuleCache::write(path, timestamp, payload, size);
}

extern "C" SlangResult checkNativeBuiltinModuleCache(
    const char* path,
    uint64_t timestamp,
    const uint8_t* expected,
    size_t expectedSize,
    uint32_t* outputMatches)
{
    ScopedAllocation storage;
    const void* data = expected;
    size_t size = 1;
    const SlangResult status = BuiltinModuleCache::read(path, timestamp, storage, data, size);
    if (SLANG_SUCCEEDED(status))
    {
        const auto* payload = static_cast<const uint8_t*>(storage.getData()) + sizeof(timestamp);
        *outputMatches =
            data == payload && size == expectedSize && std::memcmp(data, expected, size) == 0;
    }
    else
    {
        *outputMatches = data == nullptr && size == 0;
    }
    return status;
}
