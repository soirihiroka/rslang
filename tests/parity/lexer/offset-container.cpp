#include "core/slang-offset-container.h"

#include <cstring>
#include <iostream>
#include <limits>
#include <string>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

namespace
{
struct Record
{
    Offset32Ptr<OffsetString> text;
    Offset32Array<uint32_t> values;
    int32_t id;
};

struct PaddedRecord
{
    uint8_t tag;
    uint8_t padding[3];
    uint32_t value;
};

void printSizeEncoding()
{
    for (uint32_t length :
         {0u, 1u, 251u, 252u, 255u, 256u, 65535u, 65536u, 16777215u, 16777216u, kMax32Offset})
    {
        uint8_t encoded[OffsetString::kMaxSizeEncodeSize];
        const auto used = OffsetString::calcEncodedSize(length, encoded);
        size_t decoded = 0;
        OffsetString::decodeSize(reinterpret_cast<const char*>(encoded), decoded);
        writeHex(UnownedStringSlice(reinterpret_cast<const char*>(encoded), used));
        std::cout << ':' << decoded << ':' << OffsetString::calcAllocationSize(length) << '\n';
    }
}

void printRecord()
{
    OffsetContainer container;
    auto& base = container.asBase();
    std::cout << container.getDataCount() << ':' << container.getCapacity() << ':'
              << (base.getFirst() == container.getData() + kStartOffset) << '\n';
    const auto record = container.newObject<Record>();
    auto values = container.newArray<uint32_t>(3);
    const char bytes[] = {'A', 0, 'B'};
    auto text = container.newString(UnownedStringSlice(bytes, sizeof(bytes)));
    auto* item = base.asRaw(record);
    std::cout << sizeof(Record) << ':' << alignof(Record) << ':' << record.m_offset << ':'
              << item->text.isNull() << ':' << item->values.getCount() << ':' << item->id << '\n';
    *item = {text, values, -14};
    for (Index index = 0; index < values.getCount(); ++index)
        base.asRaw(values[index]) = uint32_t(17 + index);
    std::cout << item->values.begin().m_offset << ':' << item->values.end().m_offset << ':'
              << text.m_offset << ':';
    writeHex(UnownedStringSlice(
        reinterpret_cast<const char*>(container.getData()),
        container.getDataCount()));
    std::cout << '\n';

    const std::string longer(252, 'x');
    const auto string = container.newString(UnownedStringSlice(longer.data(), longer.size()));
    const auto empty = container.newString("");
    auto* relocated = container.allocateAndZero(2500, 1);
    std::cout << string.m_offset << ':' << base.asRaw(string)->getSlice().getLength() << ':'
              << empty.m_offset << ':' << base.asRaw(empty)->getSlice().getLength() << ':'
              << container.newString(nullptr).isNull() << ':' << container.getOffset(relocated)
              << ':' << container.getDataCount() << ':' << container.getCapacity() << '\n';

    container.fixAlignment(32);
    const auto last = container.allocate(1024, 16);
    std::cout << container.getOffset(last) << ':' << container.getDataCount() << ':'
              << container.getCapacity() << ':' << base.asRaw(record)->id << ':'
              << base.asRaw(base.asRaw(record)->values[2]) << ':';
    writeHex(base.asRaw(base.asRaw(record)->text)->getSlice());
    std::cout << ':' << base.asRaw(base.asRaw(record)->text)->getCstr() << '\n';

    const auto count = container.getDataCount();
    auto* original = container.getData();
    for (size_t alignment : {size_t(0), size_t(3), size_t(5)})
        std::cout << (container.allocate(1, alignment) == nullptr) << ':';
    if constexpr (sizeof(size_t) > sizeof(uint32_t))
        std::cout << (container.allocate(1, size_t(uint64_t(1) << 33)) == nullptr) << ':';
    std::cout << (container.allocate(std::numeric_limits<size_t>::max()) == nullptr) << ':'
              << (container.allocate(kMax32Offset) == nullptr) << ':'
              << container.newArray<uint32_t>(kMax32Offset).getCount() << ':'
              << container.newArray<uint32_t>(0).getCount() << ':'
              << (container.getDataCount() == count) << ':' << (container.getData() == original)
              << '\n';
}

void printPaddedRecord()
{
    OffsetContainer container;
    const auto offset = container.newObject<PaddedRecord>();
    auto* record = container.asRaw(offset);
    record->tag = 7;
    record->value = 0x12345678u;
    alignas(PaddedRecord) uint8_t bytes[kStartOffset + sizeof(PaddedRecord)];
    std::memcpy(bytes, container.getData(), sizeof(bytes));

    MemoryOffsetBase reloaded;
    reloaded.set(bytes, sizeof(bytes));
    const auto* item = reloaded.asRaw(offset);
    writeHex(UnownedStringSlice(reinterpret_cast<const char*>(bytes), sizeof(bytes)));
    std::cout << ':' << int(item->tag) << ':' << item->value << '\n';
}

void printBounds()
{
    uint8_t bytes[16] = {};
    MemoryOffsetBase base;
    std::cout << (base.getFirst() == nullptr) << ':'
              << (base.asRaw(Offset32Ptr<uint8_t>(1)) == nullptr) << ':';
    base.set(bytes, sizeof(bytes));
    for (uint32_t offset : {0u, 8u, 12u, 13u, 16u, 17u, kMax32Offset})
        std::cout << (base.asRaw(Offset32Ptr<uint32_t>(offset)) != nullptr) << ':';
    std::cout << base.asPtr(bytes + 9).m_offset << ':' << base.getOffset(nullptr) << '\n';
}
} // namespace

void printOffsetContainerCases()
{
    printSizeEncoding();
    printRecord();
    printPaddedRecord();
    printBounds();
}
