// Native HTTP framing probe for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-http.h"

#include <algorithm>
#include <iostream>
#include <iterator>

void writeHex(Slang::UnownedStringSlice bytes);
namespace
{
using namespace Slang;

void header(const HTTPHeader& h)
{
    std::cout << (h.m_header.begin() != nullptr) << ' ' << h.m_contentLength << ' '
              << h.indexOfKey(toSlice("X")) << ' ';
    writeHex(h.m_header);
    std::cout << ' ';
    writeHex(h.m_mimeType);
    std::cout << ' ';
    writeHex(h.m_encoding);
    std::cout << ' ';
    for (auto pair : h.m_valuePairs)
    {
        writeHex(pair.key);
        std::cout << '=';
        writeHex(pair.value);
        std::cout << ',';
    }
    StringBuilder b;
    h.append(b);
    std::cout << ' ';
    writeHex(b.getUnownedSlice());
    std::cout << '\n';
}

class ProbeStream : public MemoryStreamBase
{
public:
    ProbeStream(const std::string& input, size_t limit)
        : MemoryStreamBase(FileAccess::Read, input.data(), input.size()), m_limit(limit)
    {
    }
    SlangResult read(void* dst, size_t length, size_t& count) override
    {
        if (m_idle)
        {
            m_idle = false;
            count = 0;
            return SLANG_OK;
        }
        if (m_limit == 0)
        {
            count = 0;
            return SLANG_E_NOT_AVAILABLE;
        }
        return MemoryStreamBase::read(dst, std::min(m_limit, length), count);
    }
    bool isEnd() override { return getPosition() == Int64(getContents().getCount()); }

private:
    size_t m_limit;
    bool m_idle = m_limit == 7;

public:
    int writes = 0;
    bool canWrite() override { return true; }
    SlangResult write(const void*, size_t) override
    {
        return ++writes == 1 ? SLANG_OK : SLANG_E_NOT_AVAILABLE;
    }
};

void packets(const std::string& bytes, size_t limit)
{
    RefPtr<BufferedReadStream> in = new BufferedReadStream(new ProbeStream(bytes, limit));
    RefPtr<OwnedMemoryStream> out = new OwnedMemoryStream(FileAccess::Write);
    HTTPPacketConnection conn(in, out);
    auto state = [&](SlangResult result)
    {
        std::cout << result << ' ' << int(conn.getReadState()) << ' ' << int(conn.getReadError())
                  << ' ' << conn.isActive() << conn.hasHeader() << conn.hasContent() << '\n';
    };
    state(conn.waitForResult(0));
    for (int i = 0; i < 8 && conn.isActive(); ++i)
    {
        state(conn.waitForResult(1000));
        if (!conn.hasContent())
            break;
        header(conn.getReadHeader());
        auto data = conn.getContent();
        std::cout << conn.write(data.begin(), data.getCount()) << '\n';
        conn.consumeContent();
    }
    state(conn.update());
    state(conn.waitForResult(0));
    state(conn.update());
    const auto wire = out->getContents();
    if (wire.getCount())
        writeHex(UnownedStringSlice((const char*)wire.begin(), wire.getCount()));
    std::cout << '\n';
}
} // namespace
void writeHttp()
{
    using namespace Slang;
    const std::string input(std::istreambuf_iterator<char>(std::cin), {});
    RefPtr<ProbeStream> sink = new ProbeStream(input, 1);
    HTTPPacketConnection failedWrite(new BufferedReadStream(nullptr), sink);
    const auto status = failedWrite.write("abc", 3);
    std::cout << status << ' ' << sink->writes << '\n';
    HTTPHeader h;
    h.reset();
    header(h);
    std::cout << HTTPHeader::parse(UnownedStringSlice(input.data(), input.size()), h) << '\n';
    header(h);
    if (input.find("\r\n\r\n") != std::string::npos || input.empty())
    {
        BufferedReadStream stream(new ProbeStream(input, 3));
        std::cout << HTTPHeader::read(&stream, h) << ' ' << stream.getCount() << '\n';
        header(h);
    }
    for (auto n : {0, 1, 7, 1024})
        packets(input, n);
}
