#include "core/slang-blob.h"
#include "core/slang-riff.h"

#include <cstring>
#include <iostream>
#include <vector>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

namespace
{
constexpr auto rootType = SLANG_FOUR_CC('R', 'S', 'L', 'T');
constexpr auto rawType = SLANG_FOUR_CC('R', 'A', 'W', ' ');
constexpr auto subType = SLANG_FOUR_CC('S', 'U', 'B', '1');
constexpr auto moreType = SLANG_FOUR_CC('M', 'O', 'R', 'E');
constexpr auto emptyType = SLANG_FOUR_CC('E', 'M', 'P', 'T');
constexpr auto zeroType = SLANG_FOUR_CC('Z', 'E', 'R', 'O');
constexpr auto otherType = SLANG_FOUR_CC('O', 'T', 'H', 'R');

void printType(FourCC type)
{
    auto raw = type.getRawValue();
    writeHex(UnownedStringSlice(reinterpret_cast<const char*>(&raw), size_t(4)));
}

void printShards(RIFF::DataChunkBuilder* chunk)
{
    for (auto shard : chunk->getShards())
        std::cout << shard->getPayloadSize() << ',';
}

struct TraceWriter : OwnedMemoryStream
{
    explicit TraceWriter(int failAt)
        : OwnedMemoryStream(FileAccess::Write), failAt(failAt)
    {
    }

    SLANG_NO_THROW SlangResult write(const void* bytes, size_t length) override
    {
        if (calls++ == failAt)
            return SLANG_FAIL;
        return OwnedMemoryStream::write(bytes, length);
    }

    int calls = 0;
    int failAt;
};

void printBinary()
{
    const char external[] = "DE";
    RIFF::Builder builder;
    RIFF::BuildCursor cursor(builder);
    cursor.beginListChunk(rootType);
    auto root = as<RIFF::ListChunkBuilder>(cursor.getCurrentChunk());
    cursor.beginDataChunk(rawType);
    cursor.addData("a", 1);
    cursor.addData("bc", 2);
    cursor.addUnownedData(external, 2);
    cursor.addUnownedData(external, 0);
    auto first = as<RIFF::DataChunkBuilder>(cursor.getCurrentChunk());
    printShards(first);
    auto firstBorrowed = first->getShards().begin();
    ++firstBorrowed;
    std::cout << ':' << ((*firstBorrowed)->getPayload() == external) << '\n';
    cursor.endChunk();

    auto list = cursor.addListChunk(subType);
    cursor.setCurrentChunk(list);
    cursor.addDataChunk(moreType, "g", 1);
    cursor.beginListChunk(emptyType);
    cursor.endChunk();
    cursor.setCurrentChunk(root);
    cursor.beginDataChunk(otherType);
    cursor.getCurrentChunk()->setType(zeroType);
    cursor.endChunk();
    cursor.addDataChunk(RIFF::ListChunk::kTag, "TYPE", 4);
    cursor.endChunk();

    ComPtr<ISlangBlob> blob;
    auto status = builder.writeToBlob(blob.writeRef());
    auto size = blob->getBufferSize();
    auto data = static_cast<const char*>(blob->getBufferPointer());
    std::cout << status << ':' << size << ':';
    writeHex(UnownedStringSlice(data, size));
    std::cout << '\n';

    auto read = RIFF::RootChunk::getFromBlob(blob);
    std::cout << read->getTotalSize() << ':';
    printType(read->getType());
    std::cout << ':';
    for (auto child : read->getChildren())
    {
        std::cout << int(child->getKind()) << ':';
        printType(child->getType());
        std::cout << ':' << child->getTotalSize() << ',';
    }
    std::cout << '\n';

    auto found = read->findDataChunk(rawType);
    char prefix[3] = {};
    found->writePayloadInto(prefix);
    writeHex(UnownedStringSlice(prefix, sizeof(prefix)));
    std::cout << ':' << (read->findListChunk(emptyType) == nullptr) << ':'
              << (read->findListChunkRec(rootType) == read) << ':'
              << (read->findListChunkRec(otherType) == nullptr) << ':';
    auto empty = read->findListChunkRec(emptyType);
    std::cout << empty->getTotalSize() << ':' << (empty->getChildren().getFirst() == nullptr) << ':'
              << read->findListChunk(subType)->findDataChunk(moreType)->getPayloadSize() << '\n';

    std::vector<char> trailing(data, data + size);
    trailing.push_back('x');
    auto readTrailing = RIFF::RootChunk::getFromBlob(trailing.data(), trailing.size());
    std::cout << (readTrailing && readTrailing->getTotalSize() == size) << ':'
              << (RIFF::RootChunk::getFromBlob(data, size - 1) == nullptr) << ':'
              << (RIFF::RootChunk::getFromBlob(data, size_t(7)) == nullptr) << ':';
    trailing[0] = 'X';
    std::cout << (RIFF::RootChunk::getFromBlob(trailing.data(), trailing.size()) == nullptr)
              << '\n';

    for (int failAt : {0, 1, 5, 6})
    {
        TraceWriter writer(failAt);
        const auto result = builder.writeTo(&writer);
        auto contents = writer.getContents();
        std::cout << result << ':' << writer.calls << ':' << contents.getCount() << ':';
        writeHex(UnownedStringSlice(
            static_cast<const char*>(static_cast<const void*>(contents.getBuffer())),
            contents.getCount()));
        std::cout << '\n';
    }
}

void printSharding()
{
    RIFF::Builder builder;
    auto root = builder.addRootChunk(rootType);
    auto first = root->addDataChunk(rawType);
    std::vector<char> data(5000, 'x');
    for (auto size : {3800, 150, 19, 7})
        first->addData(data.data(), size);
    auto next = root->addDataChunk(moreType);
    first->addData(data.data(), 3);
    next->addData(data.data(), data.size());
    next->addData(data.data(), 4);
    next->addUnownedData(data.data(), 0);
    next->addData(data.data(), 5);
    printShards(first);
    std::cout << ':';
    printShards(next);
    std::cout << '\n';
}

void printReader()
{
    MemoryReader reader("abcdef", 6);
    char bytes[] = {'x', 'y', 'z'};
    const auto first = reader.read(bytes, size_t(2));
    const auto skipped = reader.skip(2);
    const auto refused = reader.read(bytes, sizeof(bytes));
    std::cout << first << ':' << skipped << ':' << refused << ':' << reader.getRemainingSize()
              << ':';
    writeHex(UnownedStringSlice(bytes, sizeof(bytes)));
    std::cout << ':';
    writeHex(UnownedStringSlice(
        reinterpret_cast<const char*>(reader.getRemainingData()),
        reader.getRemainingSize()));
    const auto refusedSkip = reader.skip(3);
    const auto tail = reader.read(bytes, size_t(2));
    std::cout << ':' << refusedSkip << ':' << tail << ':' << reader.getRemainingSize() << ':';
    writeHex(UnownedStringSlice(bytes, sizeof(bytes)));
    std::cout << '\n';

    RIFF::Builder builder;
    OwnedMemoryStream stream(FileAccess::Write);
    std::cout << builder.writeTo(&stream) << ':' << stream.getContents().getCount() << '\n';
}
} // namespace

void printRiffCases()
{
    printBinary();
    printSharding();
    printReader();
}
