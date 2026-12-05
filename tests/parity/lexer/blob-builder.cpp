// Probe for slang-blob-builder.cpp and slang-relative-ptr.h at Slang
// 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-blob-builder.h"
#include "core/slang-relative-ptr.h"

#include <iostream>
#include <string>

using namespace Slang;

static_assert(sizeof(ChunkBuilder) == 8 * sizeof(void*));
static_assert(sizeof(ShardBuilder) == 4 * sizeof(void*));

static void printBytes(const uint8_t* bytes, size_t count)
{
    constexpr char digits[] = "0123456789abcdef";
    for (size_t i = 0; i < count; ++i)
        std::cout << digits[bytes[i] >> 4] << digits[bytes[i] & 15];
    std::cout << '\n';
}

static void printBlob(BlobBuilder& builder)
{
    ComPtr<ISlangBlob> blob;
    builder.writeToBlob(blob.writeRef());
    printBytes(static_cast<const uint8_t*>(blob->getBufferPointer()), blob->getBufferSize());
}

class RecordingStream : public OwnedMemoryStream
{
public:
    RecordingStream()
        : OwnedMemoryStream(FileAccess::Write)
    {
    }

    SlangResult write(const void* buffer, size_t length) override
    {
        lengths.add(length);
        return length <= 4 ? OwnedMemoryStream::write(buffer, length) : SLANG_FAIL;
    }

    List<size_t> lengths;
};

static void printStreamWrites()
{
    BlobBuilder builder;
    auto* head = builder.addChunk();
    head->writeData("ab", 2);
    head->writeData("c", 1);
    builder.createUnparentedChunk();
    head->writeData("de", 2);
    head->writePaddingToAlignTo(8);

    auto* body = builder.addChunk();
    body->setAlignmentToAtLeast(16);
    const std::string normal(4096, 'n');
    const std::string oversized(5000, 'o');
    body->writeData(normal.data(), normal.size());
    body->writeData("!", 1);
    body->writeData(oversized.data(), oversized.size());
    body->writeData("?", 1);

    auto* receiver = builder.addChunk();
    auto* source = builder.createUnparentedChunk();
    source->writeData("qr", 2);
    receiver->addContentsOf(source);
    receiver->writeData("s", 1);

    RecordingStream stream;
    builder.writeTo(&stream);
    for (auto length : stream.lengths)
        std::cout << length << '\t';
    const auto data = stream.getContents();
    printBytes(data.getBuffer(), data.getCount());
}

static void printRelativePointers()
{
    struct Fields
    {
        RelativePtr32<uint32_t> forward;
        uint32_t value = 13;
        RelativePtr64<uint32_t> backward;
        RelativePtr32<uint32_t> copy;
    } fields;

    std::cout << sizeof(fields.forward) << '\t' << sizeof(fields.backward) << '\t'
              << (fields.copy.get() == nullptr);
    fields.forward = &fields.value;
    fields.backward = &fields.value;
    fields.copy = fields.forward;
    const auto distance = [](auto& field) { return intptr_t(field.get()) - intptr_t(&field); };
    std::cout << '\t' << distance(fields.forward) << '\t' << distance(fields.backward) << '\t'
              << distance(fields.copy) << '\t' << *fields.copy.get();
    fields.forward = nullptr;
    fields.copy = fields.forward;
    std::cout << '\t' << (fields.copy.get() == nullptr) << '\n';
}

int writeBlobBuilder()
{
    printRelativePointers();
    BlobBuilder builder;
    auto* head = builder.addChunk();
    auto* late = builder.addChunk();
    auto* gap = head->addChunkAfter();
    auto* body = builder.createUnparentedChunk();
    head->writeData("H", 1);
    head->writeTotalBlobSize<uint32_t>();
    head->writeRelativePtr<RelativePtr32<void>>(body);

    auto* prefixed = builder.createUnparentedChunk();
    const uint32_t prefix = 0xa1b2c3d4;
    prefixed->addPrefixData(&prefix, sizeof(prefix));
    prefixed->setAlignmentToAtLeast(16);
    prefixed->writeData("mid", 3);
    gap->addContentsOf(prefixed);

    auto* inner = builder.createUnparentedChunk();
    inner->writeRelativePtr<RelativePtr64<void>>(nullptr);
    inner->writeData("x", 1);
    gap->addContentsOf(inner);

    late->writeData("tail", 4);
    late->writeTotalBlobSize<uint64_t>();
    body->addPrefixRelativePtr<RelativePtr32<void>>(head);
    body->setAlignmentToAtLeast(16);
    body->writeRelativePtr<RelativePtr64<void>>(gap);
    body->writeData("$", 1);
    builder.addChunk(body);

    for (auto* chunk : {head, gap, late, body, prefixed, inner})
    {
        std::cout << chunk->getContentSize() << ':' << chunk->getPrefixSize() << ':'
                  << chunk->getAlignment() << '\t';
    }
    std::cout << '\n';
    printBlob(builder);
    late->writeData("01234567890123456789", 20);
    printBlob(builder);
    printStreamWrites();
    return 0;
}
