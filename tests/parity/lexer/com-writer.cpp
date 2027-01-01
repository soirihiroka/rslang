// Native ABI and byte comparisons against Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-hex-dump-util.h"
#include "core/slang-std-writers.h"

#include <cstring>
#include <string>

using namespace Slang;

extern "C" void inspectWriter(ISlangWriter* writer, uint32_t* result, int kind)
{
    *result++ = writer->addRef();
    *result++ = writer->release();
    SlangUUID ids[] = {ISlangWriter::getTypeGuid(), ISlangUnknown::getTypeGuid(), {}};
    for (const auto& id : ids)
    {
        void* sentinel = result;
        void* found = sentinel;
        auto status = writer->queryInterface(id, &found);
        *result++ = status;
        *result = SLANG_SUCCEEDED(status) ? found == writer : found == sentinel;
        ++result;
        if (SLANG_SUCCEEDED(status))
            static_cast<ISlangUnknown*>(found)->release();
    }
    *result++ = kind == 1 ? writer->write(nullptr, 1) : SLANG_OK;
    *result++ = writer->isConsole();
    *result++ = writer->setMode(SLANG_WRITER_MODE_TEXT);
    *result++ = writer->setMode(SLANG_WRITER_MODE_BINARY);
    *result++ = writer->write("x\0y", 3);
    *result++ = writer->write("", 0);
    if (kind == 0)
        writer->beginAppendBuffer(0);
    auto dst = writer->beginAppendBuffer(8);
    memcpy(dst, "abc???", 6);
    *result++ = writer->endAppendBuffer(dst, 3);
    WriterHelper helper(writer);
    *result++ = helper.print("%s", "");
    *result++ = helper.print("%s-%04d", "end", 7);
    helper.flush();
    *result++ = writer->addRef();
    *result++ = writer->release();
}

extern "C" size_t inspectNativeWriter(int kind, uint32_t* result, char* bytes)
{
    StringBuilder builder;
    ComPtr<ISlangWriter> writer;
    auto file = kind == 2 ? tmpfile() : nullptr;
    switch (kind)
    {
    case 0:
        writer = new StringWriter(&builder, WriterFlag::IsConsole);
        break;
    case 1:
        writer = new NullWriter(0);
        break;
    case 2:
        writer = new FileWriter(file, WriterFlag::IsUnowned | WriterFlag::AutoFlush);
        break;
    }
    inspectWriter(writer, result, kind);
    writer.setNull();
    if (file)
    {
        rewind(file);
        const auto count = fread(bytes, 1, 64, file);
        fclose(file);
        return count;
    }
    if (builder.getLength())
        memcpy(bytes, builder.getBuffer(), builder.getLength());
    return builder.getLength();
}

extern "C" void inspectStdWriters(uint32_t* result)
{
    auto previous = StdWriters::getSingleton();
    StdWriters::setSingleton(nullptr);
    auto first = StdWriters::initDefaultSingleton();
    auto second = StdWriters::initDefaultSingleton();
    *result++ = first.Ptr() == second.Ptr();
    *result++ = SLANG_WRITER_CHANNEL_COUNT_OF;
    *result++ = SLANG_WRITER_CHANNEL_DIAGNOSTIC;
    *result++ = SLANG_WRITER_CHANNEL_STD_OUTPUT;
    *result++ = SLANG_WRITER_CHANNEL_STD_ERROR;
    *result++ = first->getWriter(SLANG_WRITER_CHANNEL_DIAGNOSTIC) == nullptr;
    *result++ = first->getDebugCallback() == nullptr;
    *result++ = StdWriters::getOut().getWriter()->isConsole();
    *result++ = StdWriters::getError().getWriter()->isConsole();
    first->flushWriters();
    StdWriters::setSingleton(previous);
}

extern "C" size_t dumpHex(
    int kind,
    const uint8_t* data,
    size_t size,
    int width,
    char* output,
    size_t capacity)
{
    StringBuilder builder;
    StringWriter writer(&builder);
    switch (kind)
    {
    case 0:
        HexDumpUtil::dump(data, size, width, &writer);
        break;
    case 1:
        HexDumpUtil::dumpSourceBytes(data, size, width, &writer);
        break;
    case 2:
        HexDumpUtil::dumpWithMarkers(data, size, width, &writer);
        break;
    case 3:
        HexDumpUtil::dump(0xf0e1abcd, &writer);
        break;
    }
    const auto length = builder.getLength();
    if (length && length <= capacity)
        memcpy(output, builder.getBuffer(), length);
    return length;
}

extern "C" size_t parseHex(
    bool markers,
    const char* data,
    size_t size,
    uint8_t* output,
    int32_t* status)
{
    UnownedStringSlice input(data, size);
    List<uint8_t> bytes;
    bytes.add(73);
    *status =
        markers ? HexDumpUtil::parseWithMarkers(input, bytes) : HexDumpUtil::parse(input, bytes);
    if (bytes.getCount())
        memcpy(output, bytes.getBuffer(), bytes.getCount());
    return bytes.getCount();
}

static void recordCallback(const char* message, void* context)
{
    auto text = static_cast<std::string*>(context);
    text->append(message);
    text->push_back('|');
}

extern "C" size_t inspectCallback(ISlangWriter* writer, char* bytes)
{
    std::string text;
    CallbackWriter native(recordCallback, &text, 0);
    if (!writer)
        writer = &native;
    writer->write("a\0b", 3);
    writer->write("", 0);
    writer->write("final", 5);
    writer->beginAppendBuffer(0);
    auto reserved = writer->beginAppendBuffer(5);
    memcpy(reserved, "xabc!", 5);
    writer->write(reserved + 1, 3);
    if (reserved[4] != 0)
        return 0;
    if (!text.empty())
        memcpy(bytes, text.data(), text.size());
    return text.size();
}

// Exercise Rust dumping through native vtable slots and fail each write in turn.
class RecordingWriter : public NullWriter
{
public:
    RecordingWriter(int failAt, int32_t* log)
        : NullWriter(WriterFlag::IsStatic), failAt(failAt), log(log)
    {
    }
    char* SLANG_MCALL beginAppendBuffer(size_t capacity) override
    {
        *log++ = int32_t(capacity);
        return NullWriter::beginAppendBuffer(capacity);
    }
    SlangResult SLANG_MCALL write(const char*, size_t count) override
    {
        *log++ = -int32_t(count);
        return ++calls == failAt ? SLANG_E_INVALID_ARG : SLANG_OK;
    }
    int calls = 0;
    int failAt;
    int32_t* log;
};

extern "C" void compareWriterFailure(
    int failAt,
    int32_t* log,
    SlangResult (*rustDump)(ISlangWriter*))
{
    const uint8_t bytes[] = {0, 1, 2};
    RecordingWriter writer(failAt, log + 1);
    log[0] = rustDump ? rustDump(&writer) : HexDumpUtil::dumpWithMarkers(bytes, 3, 2, &writer);
}
