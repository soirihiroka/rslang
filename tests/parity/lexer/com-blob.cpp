#include "core/slang-blob.h"
#include "core/slang-castable.h"

#include <array>
#include <cstdint>
#include <limits>

using namespace Slang;

namespace
{
constexpr SlangUUID kUnknown = {0x91234001, 0, 0, {}};
constexpr SlangUUID kFirst = {0x91234002, 0, 0, {}};
constexpr SlangUUID kSecond = {0x91234003, 0, 0, {}};
constexpr uint8_t kBytes[] = {'A', 0, 'B', 255};

uint64_t byteHash(const uint8_t* bytes, size_t size)
{
    uint64_t hash = 14695981039346656037ull;
    for (size_t index = 0; index < size; ++index)
        hash = (hash ^ bytes[index]) * 1099511628211ull;
    return hash;
}

class MockUnknown : public ISlangUnknown
{
public:
    SLANG_NO_THROW SlangResult SLANG_MCALL
    queryInterface(const SlangUUID& uuid, void** out) override
    {
        ++queries;
        if (uuid == getTypeGuid() || uuid == kFirst || uuid == kSecond)
        {
            *out = this;
            ++references;
            return SLANG_OK;
        }
        return SLANG_E_NO_INTERFACE;
    }

    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override { return ++references; }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return --references; }

    uint32_t references = 1;
    uint32_t queries = 0;
};

struct FixtureValue
{
    SLANG_CLASS_GUID(0x91234004, 0, 0, {0, 1, 2, 3, 4, 5, 6, 7});
    uint32_t value;
};

bool castMatchesPointer(ICastable* castable, const SlangUUID& type, const void* pointer)
{
    return castable && castable->castAs(type) == pointer;
}
} // namespace

extern "C" void inspectBlob(ISlangBlob* blob, uint64_t* result)
{
    const auto size = blob->getBufferSize();
    const auto bytes = static_cast<const uint8_t*>(blob->getBufferPointer());
    size_t index = 0;
    result[index++] = size;
    result[index++] = bytes != nullptr;
    result[index++] = byteHash(bytes, size);

    auto unknown = ComPtr<ISlangUnknown>();
    auto castable = ComPtr<ICastable>();
    auto queriedBlob = ComPtr<ISlangBlob>();
    result[index++] = uint32_t(blob->queryInterface(SLANG_IID_PPV_ARGS(unknown.writeRef())));
    result[index++] = uint32_t(blob->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())));
    result[index++] = unknown.get() == blob;
    result[index++] = castable.get() != static_cast<void*>(blob);
    result[index++] =
        uint32_t(castable->queryInterface(SLANG_IID_PPV_ARGS(queriedBlob.writeRef())));
    result[index++] = queriedBlob.get() == blob;
    result[index++] = castMatchesPointer(castable, ISlangUnknown::getTypeGuid(), blob);
    result[index++] = castMatchesPointer(castable, ISlangBlob::getTypeGuid(), blob);
    result[index++] = castMatchesPointer(castable, ICastable::getTypeGuid(), castable.get());
    result[index++] = castMatchesPointer(castable, kUnknown, nullptr);
    void* untouched = blob;
    result[index++] = uint32_t(castable->queryInterface(kUnknown, &untouched));
    result[index++] = untouched == blob;
    const auto concrete = castable->castAs(StringBlob::getTypeGuid());
    result[index++] = concrete != nullptr;
    result[26] = concrete && concrete != blob && concrete != castable.get();
    auto terminated =
        static_cast<const uint8_t*>(castable->castAs(SlangTerminatedChars::getTypeGuid()));
    result[index++] = terminated != nullptr;
    result[index++] = terminated ? terminated[size] : 0xff;
    result[index++] = terminated && terminated == bytes;
    result[index++] = blob->addRef();
    result[index++] = castable->release();
    result[index++] = queriedBlob.detach()->release();
    result[index++] = castable.detach()->release();
    result[index++] = unknown.detach()->release();
}

extern "C" void inspectNativeBlob(uint32_t kind, uint64_t* result)
{
    ComPtr<ISlangBlob> blob;
    switch (kind)
    {
    case 0:
        blob = StringBlob::create(UnownedStringSlice((const char*)kBytes, 4));
        break;
    case 1:
        blob = StringBlob::create(toSlice(""));
        break;
    case 2:
        {
            StringBuilder text;
            text.append((const char*)kBytes, 4);
            String bytes = text.produceString();
            blob = StringBlob::moveCreate(bytes);
            result[24] = bytes.getLength();
            break;
        }
    case 3:
    case 4:
        {
            List<uint8_t> bytes;
            bytes.addRange(kBytes, 4);
            if (kind == 3)
            {
                // Fill the copied list's full initial allocation. Otherwise the native
                // terminator query can inspect uninitialized spare capacity.
                for (int i = 0; i < 3; ++i)
                    bytes.addRange(kBytes, 4);
                blob = ListBlob::create(bytes);
            }
            else
            {
                bytes.add(0);
                bytes.setCount(4);
                blob = ListBlob::moveCreate(bytes);
                result[24] = bytes.getCount();
            }
            break;
        }
    case 5:
        blob = RawBlob::create(kBytes, 4);
        break;
    case 6:
        blob = RawBlob::create(nullptr, 0);
        break;
    case 7:
        {
            ScopedAllocation alloc;
            alloc.allocateTerminated(4);
            memcpy(alloc.getData(), kBytes, 4);
            auto before = alloc.getData();
            blob = RawBlob::moveCreate(alloc);
            result[24] = alloc.getSizeInBytes();
            result[25] = blob->getBufferPointer() == before;
            break;
        }
    case 8:
        blob = UnownedRawBlob::create(kBytes, 4);
        break;
    case 9:
        {
            StaticBlob staticBlob(kBytes, 4);
            inspectBlob(&staticBlob, result);
            return;
        }
    case 10:
        {
            auto original = StringBlob::create(UnownedStringSlice((const char*)kBytes, 4));
            auto scope = RawBlob::create(kBytes, 4);
            blob = ScopeBlob::create(original, scope);
            result[24] = blob->getBufferPointer() == original->getBufferPointer();
            break;
        }
    case 11:
        blob = UnownedRawBlob::create(nullptr, 0);
        break;
    default:
        return;
    }
    inspectBlob(blob, result);
}

extern "C" void inspectAdapter(ICastable* castable, ISlangUnknown* contained, uint64_t* result)
{
    auto adapter = ComPtr<IUnknownCastableAdapter>();
    result[0] = uint32_t(castable->queryInterface(SLANG_IID_PPV_ARGS(adapter.writeRef())));
    result[1] = adapter && adapter->getContained() == contained;
    result[2] = castable->castAs(ISlangUnknown::getTypeGuid()) == castable;
    result[3] = castable->castAs(ICastable::getTypeGuid()) == castable;
    result[4] = castable->castAs(kFirst) == contained;
    result[5] = castable->castAs(kFirst) == contained;
    result[6] = castable->castAs(kUnknown) == nullptr;
    result[7] = castable->castAs(kFirst) == contained;
    result[8] = castable->castAs(kSecond) == contained;
    result[9] = castable->castAs(kFirst) == contained;
}

extern "C" void inspectNativeAdapter(uint64_t* result)
{
    MockUnknown mock;
    auto castable = CastableUtil::getCastable(&mock);
    inspectAdapter(castable, &mock, result);
    result[10] = mock.queries;
    result[11] = mock.references;
    castable.setNull();
    result[12] = mock.references;
}

extern "C" void inspectBoxValue(ICastable* castable, uint64_t* result)
{
    auto* box = asBoxValue<FixtureValue>(castable);
    result[0] = box != nullptr;
    result[1] = box ? box->getValueTypeGuid().data1 : 0;
    result[2] = box ? box->get().value : 0;
    result[3] = dynamicCast<FixtureValue>(castable) == (box ? box->getPtr() : nullptr);
    result[4] = castable->castAs(ICastable::getTypeGuid()) == castable;
}

extern "C" void inspectNativeBoxValue(uint64_t* result)
{
    ComPtr<IBoxValueBase> box(new BoxValue<FixtureValue>(FixtureValue{0xf00d}));
    inspectBoxValue(box, result);
}

extern "C" void inspectNativeRawAllocation(uint64_t* result)
{
    ScopedAllocation allocation;
    auto* pointer = allocation.allocateTerminated(4);
    memcpy(pointer, kBytes, 4);
    result[0] = allocation.getSizeInBytes();
    result[1] = allocation.getCapacityInBytes();
    result[2] = allocation.isTerminated();
    allocation.reallocate(32);
    result[3] = allocation.getSizeInBytes();
    result[4] = byteHash((const uint8_t*)allocation.getData(), 4);
    ScopedAllocation swapped;
    allocation.swap(swapped);
    result[5] = allocation.getData() == nullptr;
    result[6] = swapped.getCapacityInBytes();
    pointer = swapped.detach();
    result[7] = swapped.getData() == nullptr;
    allocation.attach(pointer, 32);
    result[8] = allocation.getData() == pointer;
    result[9] = allocation.allocateTerminated(std::numeric_limits<size_t>::max()) == nullptr;
    result[10] = allocation.getSizeInBytes();
    result[11] = allocation.getCapacityInBytes();

    ComPtr<ISlangBlob> blob = RawBlob::create(kBytes, 4);
    result[12] =
        uint32_t(RawBlob::tryCreate(blob->getBufferPointer(), blob->getBufferSize(), blob));
    result[13] = byteHash((const uint8_t*)blob->getBufferPointer(), blob->getBufferSize());
    result[14] = uint32_t(RawBlob::tryCreate(nullptr, 1, blob));
    result[15] = blob == nullptr;
    result[16] = uint32_t(RawBlob::tryCreate(kBytes, std::numeric_limits<size_t>::max(), blob));
    result[17] = blob == nullptr;

    allocation.attach(nullptr, 32);
    allocation.reallocate(0);
    result[18] = allocation.getData() != nullptr;
    result[19] = allocation.getSizeInBytes();
    allocation.allocate(8);
    allocation.reallocate(0);
    result[20] = allocation.getData() != nullptr;
}
