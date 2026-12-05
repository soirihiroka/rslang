#include "compiler-core/slang-name.h"
#include "compiler-core/slang-source-map.h"
#include "compiler-core/slang-token.h"
#include "core/slang-char-encode.h"
#include "core/slang-char-util.h"
#include "core/slang-string-slice-pool.h"
#include "unit-test/slang-unit-test.h"

#include <array>
#include <cassert>
#include <cstring>
#include <iostream>
#include <limits>
#include <string>
#include <string_view>

extern "C" IUnitTestModule* slangUnitTestGetModule();

class ProbeTestReporter : public ITestReporter
{
public:
    bool passed = true;

    SLANG_NO_THROW void SLANG_MCALL startTest(const char* name) override { std::cout << name << '\n'; }
    SLANG_NO_THROW void SLANG_MCALL endTest() override {}
    SLANG_NO_THROW void SLANG_MCALL addExecutionTime(double) override {}
    SLANG_NO_THROW void SLANG_MCALL message(TestMessageType type, const char* message) override
    {
        std::cerr << message << '\n';
        passed &= type == TestMessageType::Info;
    }
    SLANG_NO_THROW void SLANG_MCALL addResult(TestResult result) override
    {
        passed &= result == TestResult::Pass;
    }
    SLANG_NO_THROW void SLANG_MCALL
    addResultWithLocation(TestResult result, const char* text, const char* file, int line) override
    {
        if (result != TestResult::Pass)
            std::cerr << file << ':' << line << ": " << text << '\n';
        addResult(result);
    }
    SLANG_NO_THROW void SLANG_MCALL
    addResultWithLocation(bool result, const char* text, const char* file, int line) override
    {
        addResultWithLocation(result ? TestResult::Pass : TestResult::Fail, text, file, line);
    }
};

int runUpstreamUnitTests()
{
    auto* module = slangUnitTestGetModule();
    if (!module->getTestCount())
        return 1;

    ProbeTestReporter reporter;
    UnitTestContext context{};
    module->setTestReporter(&reporter);
    for (SlangInt i = 0; i < module->getTestCount(); ++i)
    {
        reporter.startTest(module->getTestName(i));
        module->getTestFunc(i)(&context);
        reporter.endTest();
    }
    module->setTestReporter(nullptr);
    return reporter.passed ? 0 : 1;
}

template<typename First, typename... Rest>
void writeRow(First first, Rest... rest)
{
    std::cout << first;
    ((std::cout << '\t' << rest), ...);
    std::cout << '\n';
}

std::string hexBytes(const void* data, size_t length)
{
    constexpr std::string_view digits = "0123456789abcdef";
    const auto* bytes = static_cast<const unsigned char*>(data);
    std::string text;
    for (size_t i = 0; i < length; ++i)
    {
        text += digits[bytes[i] >> 4];
        text += digits[bytes[i] & 0xf];
    }
    return text;
}

void writeEncodingRow(std::initializer_list<Slang::Byte> input)
{
    using namespace Slang;
    // The upstream UTF-32 decoder reads through a Char32 pointer.
    std::array<Char32, 2> aligned{};
    assert(input.size() <= aligned.size() * sizeof(Char32));
    if (input.size())
        std::memcpy(aligned.data(), input.begin(), input.size());
    const auto* bytes = reinterpret_cast<const Byte*>(aligned.data());
    const UnownedStringSlice slice(reinterpret_cast<const char*>(bytes), input.size());

    bool invalid = false;
    size_t cursor = 0;
    size_t reads = 0;
    const auto point = getUnicodePointFromUTF8(
        [&]
        {
            ++reads;
            return cursor < input.size() ? bytes[cursor++] : Byte(0);
        },
        &invalid);
    size_t markLength = 0;
    const auto detected = CharEncoding::determineEncoding(bytes, input.size(), markLength);
    cursor = 0;
    const auto utf32Point = getUnicodePointFromUTF32(
        [&] { return cursor < input.size() ? bytes[cursor++] : Byte(0); });
    std::cout << "decode\t" << hexBytes(bytes, input.size()) << '\t'
              << (invalid ? -1 : int64_t(point)) << '\t' << reads << '\t' << utf32Point << '\t'
              << int(detected) << '\t'
              << markLength << '\t' << UTF8Util::calcCodePointCount(slice) << '\t'
              << UTF8Util::calcUTF16CharCount(slice);
    for (int i = 0; i < int(CharEncodeType::CountOf); ++i)
    {
        auto* encoding = CharEncoding::getEncoding(CharEncodeType(i));
        List<Byte> encoded;
        List<char> decoded;
        encoded.add(0x6d);
        decoded.add('m');
        encoding->encode(slice, encoded);
        encoding->decode(bytes, int(input.size()), decoded);
        std::cout << '\t' << hexBytes(encoded.getBuffer(), encoded.getCount()) << '\t'
                  << hexBytes(decoded.getBuffer(), decoded.getCount());
    }
    std::cout << '\n';
}

void writeEncodingCases()
{
    using namespace Slang;
    writeEncodingRow({});
    for (int byte = 0; byte < 256; ++byte)
    {
        writeEncodingRow({Byte(byte)});
        writeEncodingRow({Byte(byte), 0x80, 'A'});
        writeEncodingRow({Byte(byte), 0xbf, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf, 'B'});
    }
    writeEncodingRow({'A', 0, 'B', 0});
    writeEncodingRow({0, 'A', 0, 'B'});
    writeEncodingRow({0xef, 0xbb, 0xbf, 'A'});
    writeEncodingRow({0xff, 0xfe, 'A', 0});
    writeEncodingRow({0xfe, 0xff, 0, 'A'});
    writeEncodingRow({0xff, 0xfe, 'A'});
    writeEncodingRow({0x3d, 0xd8, 0x00, 0xde});
    writeEncodingRow({0xd8, 0x3d, 0xde, 0x00});
    writeEncodingRow({0x00, 0xd8});
    writeEncodingRow({'A', 0, 0, 0});
    writeEncodingRow({0, 0, 0, 'A'});
    writeEncodingRow({0x0a, 0xf6, 0x01, 0, 0xff});
    writeEncodingRow({0, 0x01, 0xf6, 0x0a, 0xff});
    writeEncodingRow({0xed, 0xa0, 0x80});
    writeEncodingRow({0xf4, 0x90, 0x80, 0x80});
    writeEncodingRow({0xf8, 0x88, 0x80, 0x80, 0x80});
    writeEncodingRow({0xfc, 0x84, 0x80, 0x80, 0x80, 0x80});
    writeEncodingRow({0xfe, 0x82, 0x80, 0x80, 0x80, 0x80, 0x80});
    writeEncodingRow({0xfe, 0x83, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf});
    writeEncodingRow({0xfe, 0x84, 0x80, 0x80, 0x80, 0x80, 0x80});

    for (Char32 point : {0u, 0x7fu, 0x80u, 0x7ffu, 0x800u, 0xd800u, 0xffffu,
                         0x10000u, 0x10ffffu, 0x1fffffu, 0x200000u, 0xffffffffu})
    {
        char buffer[4] = {'m', 'm', 'm', 'm'};
        int length = encodeUnicodePointToUTF8(point, buffer);
        Char16 normal[2] = {0x6d6d, 0x6d6d};
        Char16 reversed[2] = {0x6d6d, 0x6d6d};
        int normalLength = encodeUnicodePointToUTF16(point, normal);
        int reversedLength = encodeUnicodePointToUTF16Reversed(point, reversed);
        writeRow("encode", point, length, hexBytes(buffer, sizeof(buffer)),
                 normalLength, normal[0], normal[1], reversedLength, reversed[0], reversed[1]);
    }
}

void writeNameCases()
{
    using namespace Slang;
    std::cout << std::boolalpha;
    const auto nullOwned = getText(nullptr);
    const auto nullSlice = getUnownedStringSliceText(nullptr);
    writeRow("missing", nullOwned.getLength(), nullSlice.getLength(), getCstr(nullptr) == nullptr);

    NamePool pool;
    NamePool separate;
    for (std::string_view bytes : {std::string_view(""), std::string_view("probe"),
                                  std::string_view("x"), std::string_view("x\0y", 3),
                                  std::string_view("x\0z", 3), std::string_view("\0x", 2),
                                  std::string_view("\x80", 1)})
    {
        const UnownedStringSlice slice(bytes.data(), bytes.size());
        const String string(slice);
        bool missing = pool.tryGetName(string) == nullptr;
        auto* name = pool.getName(slice);
        const auto owned = getText(name);
        const auto borrowed = getUnownedStringSliceText(name);
        const auto* cstr = getCstr(name);
        writeRow("name", hexBytes(bytes.data(), bytes.size()), missing,
                 pool.tryGetName(string) == name, pool.getName(string) == name,
                 separate.getName(slice) == name, hexBytes(owned.getBuffer(), owned.getLength()),
                 hexBytes(borrowed.begin(), borrowed.getLength()), hexBytes(cstr, std::strlen(cstr)));
    }
}

void writeSlicePoolCases()
{
    using namespace Slang;
    using Pool = StringSlicePool;
    std::cout << std::boolalpha;
    for (auto style : {Pool::Style::Default, Pool::Style::Empty})
    {
        Pool pool(style);
        writeRow("initial", pool.getSlicesCount(), pool.getFirstAddedIndex(),
                 pool.findIndex(UnownedStringSlice::fromLiteral("")));
        if (style == Pool::Style::Default)
            writeRow("default handles", unsigned(pool.add((const char*)nullptr)),
                     pool.getSlice(Pool::kNullHandle).begin() == nullptr,
                     pool.isDefaultHandle(Pool::kEmptyHandle));
        writeRow("null representation", unsigned(pool.add((StringRepresentation*)nullptr)));
        writeRow("empty c string", unsigned(pool.add("")));
        auto held = pool.addAndGetSlice("held");
        for (std::string_view bytes : {std::string_view("blue"), std::string_view(""),
                                      std::string_view("a\0b", 3), std::string_view("blue"),
                                      std::string_view("\x80", 1), std::string_view("a\0c", 3)})
        {
            Pool::Handle handle;
            const UnownedStringSlice slice(bytes.data(), bytes.size());
            bool found = pool.findOrAdd(slice, handle);
            const auto& stored = pool.getSlice(handle);
            writeRow("slice", hexBytes(bytes.data(), bytes.size()), unsigned(handle), found,
                     pool.findIndex(slice), hexBytes(stored.begin(), stored.getLength() + 1),
                     pool.getSlice(Pool::Handle(unsigned(handle))) == stored);
        }
        writeRow("held", hexBytes(held.begin(), held.getLength()));
        auto copy = pool;
        Pool assigned(style == Pool::Style::Default ? Pool::Style::Empty : Pool::Style::Default);
        assigned = pool;
        const auto blue = UnownedStringSlice::fromLiteral("blue");
        writeRow("copy", copy == pool, assigned == pool, copy.findIndex(blue),
                 assigned.has(UnownedStringSlice::fromLiteral("held")));
        for (auto slice : copy.getAdded())
            writeRow("added", hexBytes(slice.begin(), slice.getLength()));
        pool.clear();
        writeRow("cleared", pool == copy, pool.getSlicesCount());
        pool.swapWith(copy);
        writeRow("swapped", pool == assigned, copy.getSlicesCount());
        Pool opposite(style == Pool::Style::Default ? Pool::Style::Empty : Pool::Style::Default);
        opposite.add("other");
        pool.swapWith(opposite);
        writeRow("cross-style swap", int(pool.getStyle()), int(opposite.getStyle()),
                 pool.findIndex(UnownedStringSlice::fromLiteral("other")), opposite.findIndex(blue));
    }
}

void writeSourceMapCases()
{
    using namespace Slang;
    std::cout << std::boolalpha;
    SourceMap map;
    const auto alpha = UnownedStringSlice::fromLiteral("alpha.slang");
    const auto beta = UnownedStringSlice::fromLiteral("beta.slang");
    const auto alphaIndex = map.getSourceFileIndex(alpha);
    const auto betaNameIndex = map.getNameIndex(beta);
    const auto betaSourceIndex = map.getSourceFileIndex(beta);
    const auto alphaNameIndex = map.getNameIndex(alpha);
    writeRow("indices", alphaIndex, betaNameIndex, betaSourceIndex, alphaNameIndex,
             map.getSourceFileIndex(alpha), map.getNameIndex(beta));
    const auto file = map.getSourceFileName(betaSourceIndex);
    writeRow("file", hexBytes(file.begin(), file.getLength()));
    map.addEntry({8, alphaIndex, 1, 2, betaNameIndex});
    map.addEntry({2, betaSourceIndex, 3, 4, alphaNameIndex});
    map.addEntry({8, betaSourceIndex, 5, 6, alphaNameIndex});
    map.advanceToLine(2);
    map.advanceToLine(2);
    map.addEntry({8, alphaIndex, 7, 8, betaNameIndex});
    writeRow("lines", map.getGeneratedLineCount(), map.getEntriesForLine(0).getCount(),
             map.getEntriesForLine(1).getCount(), map.getEntriesForLine(2).getCount());
    for (Index line = 0; line < map.getGeneratedLineCount(); ++line)
    {
        for (Index col : {Index(8) - 0x7fffffff, Index(-1), Index(2), Index(5), Index(8),
                          std::numeric_limits<Index>::max()})
            writeRow("lookup", line, col, map.findEntry(line, col));
    }
    const auto& entry = map.getEntryByIndex(1);
    writeRow("entry", entry.generatedColumn, entry.sourceFileIndex, entry.sourceLine,
             entry.sourceColumn, entry.nameIndex);

    auto changed = map;
    writeRow("clone", map == changed);
    std::swap(changed.m_lineEntries[0], changed.m_lineEntries[1]);
    writeRow("entry order", map == changed);
    changed = map;
    changed.m_file = String("out");
    const char fileWithNul[] = {'o', 'u', 't', 0, 'x'};
    map.m_file = String(UnownedStringSlice(fileWithNul, sizeof(fileWithNul)));
    writeRow("file metadata", map == changed);
    changed.m_sourceRoot = String("root");
    writeRow("root metadata", map == changed);
    map.swapWith(changed);
    changed.clear();
    writeRow("swapped and cleared", map.getGeneratedLineCount(), changed.getGeneratedLineCount(),
             changed.findEntry(0, 0));

    // Only the reserved handles have well-defined remap values in the pinned
    // implementation. Keep these comparisons in that domain.
    SourceMap emptyName;
    emptyName.getSourceFileIndex(UnownedStringSlice::fromLiteral(""));
    SourceMap otherName;
    otherName.getSourceFileIndex(alpha);
    for (auto* candidate : {&emptyName, &otherName})
    {
        candidate->m_sources.add(StringSlicePool::kNullHandle);
        candidate->m_names.add(StringSlicePool::kEmptyHandle);
        candidate->m_names.add(StringSlicePool::kNullHandle);
    }
    writeRow("different pools", emptyName == otherName);
    emptyName.addEntry({5, 1, 2, 3, 1});
    otherName.addEntry({5, 1, 2, 3, 1});
    writeRow("different pools with entries", emptyName == otherName);
    otherName.m_lineEntries[0].nameIndex = 0;
    writeRow("different mapped entry", emptyName == otherName);
}

int main(int argc, char** argv)
{
    using Slang::CharUtil;
    using Slang::TokenFlag;
    using Slang::TokenType;

    if (argc == 2 && std::string_view(argv[1]) == "upstream-unit-tests")
        return runUpstreamUnitTests();

    if (argc == 2 && std::string_view(argv[1]) == "name")
    {
        writeNameCases();
        return 0;
    }

    if (argc == 2 && std::string_view(argv[1]) == "string-slice-pool")
    {
        writeSlicePoolCases();
        return 0;
    }

    if (argc == 2 && std::string_view(argv[1]) == "source-map")
    {
        writeSourceMapCases();
        return 0;
    }

    if (argc == 2 && std::string_view(argv[1]) == "char-encode")
    {
        writeEncodingCases();
        return 0;
    }

    std::cout << std::boolalpha;
    for (int value = 0; value < 256; ++value)
    {
        const auto byte = static_cast<char>(value);
        writeRow(
            "byte",
            value,
            int(CharUtil::getFlags(byte)),
            CharUtil::isDigit(byte),
            CharUtil::isLower(byte),
            CharUtil::isUpper(byte),
            CharUtil::isHorizontalWhitespace(byte),
            CharUtil::isVerticalWhitespace(byte),
            CharUtil::isWhitespace(byte),
            CharUtil::isAlpha(byte),
            CharUtil::isAlphaOrDigit(byte),
            CharUtil::isHexDigit(byte),
            CharUtil::isOctalDigit(byte),
            int(static_cast<unsigned char>(CharUtil::toLower(byte))),
            int(static_cast<unsigned char>(CharUtil::toUpper(byte))),
            CharUtil::getDecimalDigitValue(byte),
            CharUtil::getHexDigitValue(byte),
            CharUtil::getOctalDigitValue(byte),
            Slang::isUtf8LeadingByte(byte),
            Slang::isUtf8ContinuationByte(byte));
    }
    for (int value = 0; value < 16; ++value)
        writeRow("hex", value, int(CharUtil::getHexChar(value)));

#define TOKEN(NAME, DESC) \
    writeRow("token", int(TokenType::NAME), #NAME, Slang::TokenTypeToString(TokenType::NAME));
#include "compiler-core/slang-token-defs.h"

    writeRow(
        "token flags",
        int(TokenFlag::AtStartOfLine),
        int(TokenFlag::AfterWhitespace),
        int(TokenFlag::ScrubbingNeeded),
        int(TokenFlag::Name));
}
