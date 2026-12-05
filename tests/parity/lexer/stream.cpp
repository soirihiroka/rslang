#include "core/slang-io.h"
#include "core/slang-stream.h"

#include <algorithm>
#include <cstring>
#include <iostream>
#include <vector>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

namespace
{
void row(Stream& stream, size_t length)
{
    std::vector<char> bytes(std::max(length, size_t(1)));
    size_t count = 0;
    const auto result = stream.read(bytes.data(), length, count);
    std::cout << result << ':' << count << ':' << stream.getPosition() << ':' << stream.isEnd()
              << ':';
    writeHex(UnownedStringSlice(bytes.data(), std::min(count, size_t(12))));
    if (count > 12)
        writeHex(UnownedStringSlice(bytes.data() + count - 4, size_t(4)));
    std::cout << '\n';
}

void printMemory()
{
    uint8_t bytes[] = {'a', 0, 'b', 'c', 'd'};
    MemoryStreamBase borrowed(FileAccess::Read, bytes, sizeof(bytes));
    std::cout << borrowed.canRead() << ':' << borrowed.canWrite() << ':' << borrowed.flush() << ':'
              << borrowed.write(bytes, 1) << '\n';
    row(borrowed, 2);
    row(borrowed, 6);
    row(borrowed, 0);
    row(borrowed, 1);
    borrowed.seek(SeekOrigin::End, -2);
    row(borrowed, 1);
    borrowed.seek(SeekOrigin::Current, -100);
    row(borrowed, 3);
    borrowed.seek(SeekOrigin::Start, 100);
    row(borrowed, 1);

    OwnedMemoryStream owned(FileAccess::ReadWrite);
    owned.setContent("ad", 2);
    owned.seek(SeekOrigin::Start, 1);
    std::cout << owned.write("bc", 2) << ':' << owned.getPosition() << ':' << owned.flush() << ':';
    writeHex(UnownedStringSlice((const char*)owned.getContents().getBuffer(), size_t(4)));
    std::cout << '\n';
    List<uint8_t> replacement;
    replacement.add('q');
    owned.swapContents(replacement);
    writeHex(UnownedStringSlice((const char*)replacement.getBuffer(), size_t(4)));
    std::cout << ':' << owned.getPosition() << ':';
    char exactly[2] = {};
    const auto shortResult = owned.readExactly(exactly, sizeof(exactly));
    std::cout << shortResult << ':' << owned.getPosition() << ':' << owned.isEnd() << '\n';
    row(owned, 1);
    owned.close();
    std::cout << owned.canRead() << ':' << owned.canWrite() << ':' << owned.flush() << '\n';
}

void printBuffered()
{
    std::vector<uint8_t> data(2800);
    for (size_t i = 0; i < data.size(); ++i)
        data[i] = uint8_t(i * 17);
    auto* memory = new MemoryStreamBase(FileAccess::Read, data.data(), data.size());
    BufferedReadStream stream(memory);
    const auto first = stream.readUntilContains(4);
    std::cout << first << ':' << stream.getCount() << ':' << stream.getPosition() << ':'
              << stream.isSourceEnd() << '\n';
    stream.getView()[2] = 'Z';
    stream.consume(1);
    const auto skipped = stream.seek(SeekOrigin::Current, 1);
    std::cout << skipped << ':' << stream.getCount() << ':' << stream.getPosition() << '\n';
    row(stream, 14);
    stream.seek(SeekOrigin::Start, 6);
    row(stream, 1100);
    row(stream, 0);
    stream.close();
    std::cout << stream.isSourceEnd() << ':' << stream.isEnd() << ':' << stream.canRead() << ':'
              << stream.canWrite() << ':' << stream.getCount() << ':' << stream.flush() << ':'
              << stream.write(data.data(), 1) << '\n';
    row(stream, 1300);
    row(stream, 3);
}

class ScriptedRead : public MemoryStreamBase
{
public:
    ScriptedRead(bool fail)
        : MemoryStreamBase(FileAccess::Read, "yes", 3), m_fail(fail)
    {
    }

    SlangResult read(void* buffer, size_t length, size_t& count) override
    {
        if (!m_first)
            return MemoryStreamBase::read(buffer, length, count);
        m_first = false;
        if (m_fail)
        {
            std::memset(buffer, '!', length);
            count = length;
            return SLANG_FAIL;
        }
        count = 0;
        return SLANG_OK;
    }

private:
    bool m_fail;
    bool m_first = true;
};

class PartialReadFailure : public MemoryStreamBase
{
public:
    explicit PartialReadFailure(int failAt)
        : MemoryStreamBase(FileAccess::Read, "abcdef", 6), m_failAt(failAt)
    {
    }

    SlangResult read(void* buffer, size_t length, size_t& count) override
    {
        const auto result = MemoryStreamBase::read(buffer, std::min(length, size_t(3)), count);
        return m_reads++ == m_failAt ? SLANG_FAIL : result;
    }

private:
    int m_failAt;
    int m_reads = 0;
};

void printUtilities()
{
    for (int failAt : {0, 1})
    {
        BufferedReadStream stream(new PartialReadFailure(failAt));
        row(stream, 8);
        std::cout << stream.getCount() << '\n';
    }

    ScriptedRead paused(false);
    List<uint8_t> output;
    output.add('[');
    const auto first = StreamUtil::readOrDiscard(&paused, 2, &output);
    std::cout << first << ':' << output.getCount() << ':' << paused.isEnd() << '\n';
    const auto resumed = StreamUtil::readOrDiscardAll(&paused, 2, &output);
    std::cout << resumed << ':' << paused.isEnd() << ':';
    writeHex(UnownedStringSlice((const char*)output.getBuffer(), output.getCount()));
    std::cout << '\n';

    ScriptedRead failure(true);
    const auto failed = StreamUtil::read(&failure, 2, output);
    std::cout << failed << ':' << output.getCount() << ':';
    writeHex(UnownedStringSlice((const char*)output.getBuffer(), output.getCount()));
    std::cout << '\n';

    ScriptedRead discard(false);
    const auto discarded = StreamUtil::readOrDiscard(&discard, 1, nullptr);
    std::cout << discarded << ':' << discard.isEnd() << ':';
    const auto discardedAll = StreamUtil::readOrDiscardAll(&discard, 1, nullptr);
    std::cout << discardedAll << ':' << discard.isEnd() << '\n';

    OwnedMemoryStream writer(FileAccess::ReadWrite);
    ScriptedRead reader(false);
    MemoryStreamBase errors(FileAccess::Read, "err", 3);
    uint8_t input[] = {'i', 'n'};
    List<uint8_t> read;
    List<uint8_t> err;
    const auto result =
        StreamUtil::readAndWrite(&writer, makeArrayView(input, 2), &reader, read, &errors, err);
    std::cout << result << ':' << writer.canWrite() << ':';
    const auto contents = writer.getContents();
    writeHex(UnownedStringSlice((const char*)contents.getBuffer(), contents.getCount()));
    std::cout << ':';
    writeHex(UnownedStringSlice((const char*)read.getBuffer(), read.getCount()));
    std::cout << ':';
    writeHex(UnownedStringSlice((const char*)err.getBuffer(), err.getCount()));
    std::cout << '\n';

    for (bool failPrimary : {false, true})
    {
        MemoryStreamBase ignoredWriter(FileAccess::Read, "A", 1);
        ScriptedRead primary(failPrimary);
        ScriptedRead failedError(true);
        read.clear();
        err.clear();
        const auto primaryResult = StreamUtil::readAndWrite(
            &ignoredWriter,
            makeArrayView(input, 2),
            &primary,
            read,
            &failedError,
            err);
        std::cout << primaryResult << ':' << ignoredWriter.canRead() << ':' << read.getCount()
                  << ':' << err.getCount() << '\n';
    }
}

int printFile(const char* root)
{
    const auto path = Path::combine(root, "file.bin");
    FileStream stream;
    const auto opened =
        stream.init(path, FileMode::CreateNew, FileAccess::ReadWrite, FileShare::ReadOnly);
    if (SLANG_FAILED(opened))
        return 1;
    std::cout << opened << ':' << stream.canRead() << ':' << stream.canWrite() << ':'
              << stream.write("abc", 3) << ':' << stream.flush() << '\n';
    stream.seek(SeekOrigin::Start, 0);
    row(stream, 5);
    row(stream, 0);
    row(stream, 1);
    stream.close();
    if (SLANG_FAILED(stream.init(path)))
        return 1;
    row(stream, 1);
    stream.seek(SeekOrigin::End, -1);
    row(stream, 2);
    stream.close();
    std::cout << stream.canRead() << ':' << stream.canWrite() << ':' << stream.flush() << ':';
    std::cout << stream.init(path, FileMode::CreateNew) << '\n';

    if (SLANG_FAILED(
            stream.init(path, FileMode::Append, FileAccess::ReadWrite, FileShare::ReadWrite)))
        return 1;
    stream.seek(SeekOrigin::Start, 0);
    std::cout << stream.write("def", 3) << ':' << stream.flush() << '\n';
    stream.seek(SeekOrigin::Start, 0);
    row(stream, 8);
    stream.close();
    if (SLANG_FAILED(stream.init(path)))
        return 1;
    std::cout << stream.canRead() << ':' << stream.canWrite() << ':' << stream.flush() << '\n';
    row(stream, 1);
    stream.close();
    if (SLANG_FAILED(stream.init(path, FileMode::Open, FileAccess::Write, FileShare::WriteOnly)))
        return 1;
    std::cout << stream.canRead() << ':' << stream.canWrite() << ':' << stream.getPosition() << ':'
              << stream.write("z", 1) << '\n';
    stream.close();
    if (SLANG_FAILED(stream.init(path)))
        return 1;
    row(stream, 8);
    stream.close();
    const auto missing = Path::combine(root, "missing.bin");
    std::cout << stream.init(missing) << ':' << stream.init(root) << '\n';
    std::cout << StreamUtil::setStreamBufferStyle(StdStreamType::CountOf, StreamBufferStyle::None)
              << '\n';
    return 0;
}
} // namespace

int printStreamCases(const char* root)
{
    printMemory();
    printBuffered();
    printUtilities();
    return printFile(root);
}
