#include "core/slang-crypto.h"
#include "core/slang-persistent-cache.h"

#include <cstring>

using namespace Slang;

extern "C" void nativeSha1Sequence(
    const uint8_t* first,
    size_t firstSize,
    const uint8_t* second,
    size_t secondSize,
    uint8_t* output)
{
    SHA1 hash;
    hash.update(first, firstSize);
    hash.update(second, secondSize);
    auto emitted = hash.finalize();
    std::memcpy(output, emitted.data, sizeof(emitted.data));
    emitted = hash.finalize();
    std::memcpy(output + 20, emitted.data, sizeof(emitted.data));
    hash.update(first, firstSize);
    emitted = hash.finalize();
    std::memcpy(output + 40, emitted.data, sizeof(emitted.data));
    hash.init();
    hash.update(second, secondSize);
    emitted = hash.finalize();
    std::memcpy(output + 60, emitted.data, sizeof(emitted.data));
}

extern "C" PersistentCache* createNativePersistentCache(const char* directory, SlangInt maximum)
{
    return new PersistentCache({directory, maximum});
}

extern "C" void destroyNativePersistentCache(PersistentCache* cache)
{
    delete cache;
}

extern "C" void describeNativePersistentCache(PersistentCache* cache, SlangInt* counts)
{
    const auto& stats = cache->getStats();
    counts[0] = stats.hitCount;
    counts[1] = stats.missCount;
    counts[2] = stats.entryCount;
}

extern "C" SlangResult writeNativePersistentCache(
    PersistentCache* cache,
    const uint8_t* key,
    const uint8_t* bytes,
    size_t length)
{
    SHA1::Digest digest;
    std::memcpy(digest.data, key, sizeof(digest.data));
    auto blob = RawBlob::create(bytes, length);
    return cache->writeEntry(digest, blob);
}

extern "C" SlangResult readNativePersistentCache(
    PersistentCache* cache,
    const uint8_t* key,
    ISlangBlob** output)
{
    SHA1::Digest digest;
    std::memcpy(digest.data, key, sizeof(digest.data));
    return cache->readEntry(digest, output);
}

extern "C" SlangResult clearNativePersistentCache(PersistentCache* cache)
{
    return cache->clear();
}
