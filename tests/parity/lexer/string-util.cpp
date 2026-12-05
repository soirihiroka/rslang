#include "core/slang-blob.h"
#include "core/slang-string-util.h"

#include <bit>
#include <iostream>
#include <limits>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

void printSlices(const List<UnownedStringSlice>& fields)
{
    for (auto field : fields)
    {
        writeHex(field);
        std::cout << ',';
    }
}

void splitCases()
{
    for (auto text : {"", ",", ",a,,bc,", "abc", ",abc", ",,abc", "xy--xyz----"})
    {
        const UnownedStringSlice input(text);
        List<UnownedStringSlice> fields;
        StringUtil::split(input, ',', fields);
        printSlices(fields);
        std::cout << ' ';
        StringBuilder joined;
        joined << "start:";
        StringUtil::join(fields.getBuffer(), fields.getCount(), toSlice(" + "), joined);
        writeHex(joined.getUnownedSlice());
        std::cout << ' ';
        StringUtil::appendSplit(input, toSlice("--"), fields);
        printSlices(fields);
        std::cout << ' ';
        std::cout << StringUtil::indexOfInSplit(input, ',', toSlice("bc")) << ':';
        const auto third = StringUtil::getAtInSplit(input, ',', 2);
        std::cout << (third.begin() != nullptr) << ':';
        writeHex(third);
        std::cout << '\n';
        for (Index capacity : {0, 1, 2, 4, 5})
        {
            Index count = 99;
            UnownedStringSlice bounded[5];
            const auto result = StringUtil::split(input, ',', capacity, bounded, count);
            std::cout << SLANG_SUCCEEDED(result) << ':' << count << ':';
            for (Index index = 0; index < 5; ++index)
            {
                std::cout << (bounded[index].begin() != nullptr) << ':';
                writeHex(bounded[index]);
                std::cout << ',';
            }
            std::cout << '\n';
        }
    }

    List<UnownedStringSlice> words;
    StringUtil::splitOnWhitespace(toSlice(" \r a\vbc\f x\r\n\n\t end\t"), words);
    StringUtil::appendSplitOnWhitespace(toSlice("  tail  "), words);
    printSlices(words);
    std::cout << '\n';
    auto equal = [](const UnownedStringSlice& a, const UnownedStringSlice& b)
    { return a.caseInsensitiveEquals(b); };
    for (const auto text : {"A,B,C", "A,b,c,", "a,B,c,,", "a,,c", "a,B", "a,b,C "})
        std::cout << StringUtil::areAllEqualWithSplit(
            toSlice("a,b,c"),
            UnownedStringSlice(text),
            ',',
            equal);
    std::cout << '\n';
}

void lineCases()
{
    for (const auto input :
         {UnownedStringSlice(),
          toSlice(""),
          toSlice("\r\n"),
          toSlice("\n\r\r"),
          toSlice("a\r\nb\rc\n\rd\n"),
          toSlice("a\v\fb"),
          toSlice("one\r\r\r")})
    {
        List<UnownedStringSlice> fields;
        StringUtil::calcLines(input, fields);
        printSlices(fields);
        std::cout << ' ';
        for (auto line : LineParser(input))
        {
            writeHex(line);
            std::cout << ',';
        }
        std::cout << ' ';
        StringBuilder standardized;
        standardized << '$';
        StringUtil::appendStandardLines(input, standardized);
        writeHex(standardized.getUnownedSlice());
        std::cout << ' ';
        writeHex(StringUtil::trimEndOfLine(input));
        std::cout << '\n';
    }
    std::cout << StringUtil::areLinesEqual(toSlice("a\r\nb\n\r"), toSlice("a\rb\n"))
              << StringUtil::areLinesEqual(toSlice("a\n"), toSlice("a"))
              << StringUtil::areLinesEqual({}, toSlice("")) << StringUtil::areLinesEqual({}, {})
              << '\n';
}

void valueCases()
{
    for (const auto value :
         {"",
          "+",
          "--0",
          " 17x",
          "-0x100",
          "+0X55",
          "0x",
          "0x12g",
          "-2147483648;",
          " 2147483648end",
          "  -x",
          "9223372036854775807",
          "-9223372036854775808",
          "+9223372036854775808",
          "-0x8000000000000000",
          "1230000000000000000000000000000000x",
          "007"})
    {
        const UnownedStringSlice text(value);
        Int native = 999;
        int64_t wide = 999;
        const bool nativeOk = SLANG_SUCCEEDED(StringUtil::parseInt(text, native));
        const bool wideOk = SLANG_SUCCEEDED(StringUtil::parseInt64(text, wide));
        std::cout << nativeOk << ':' << native << ' ' << wideOk << ':' << wide << ' ';
        for (Index start : {0, 1, 2})
        {
            auto next = start;
            auto parsed = StringUtil::parseIntAndAdvancePos(text, next);
            std::cout << parsed << ':' << next << ',';
        }
        std::cout << '\n';
    }

    for (const auto text :
         {toSlice(""),
          toSlice("word"),
          toSlice("-0"),
          toSlice("1.5\0x"),
          toSlice("4.5tail"),
          toSlice("  0x1.2p-4"),
          toSlice("1.2345678912345678912345678912345678912349999"),
          toSlice("-inf"),
          toSlice("  \v   1e2"),
          toSlice("1e900"),
          toSlice("1e-900")})
    {
        double value = -1;
        const auto result = StringUtil::parseDouble(text, value);
        std::cout << SLANG_SUCCEEDED(result) << ':' << std::bit_cast<uint64_t>(value) << '\n';
    }

    for (const uint64_t bits :
         {0ull,
          1ull,
          2ull,
          0xfffffffffffffull,
          0x10000000000000ull,
          0x3fe8000000000000ull,
          0x3fffffffffffffffull,
          0x8000000000000000ull,
          0xfff0000000000000ull,
          0x7ff0000000000000ull,
          0x7ff8140000000000ull,
          0xfff8140000000000ull,
          0x7fefffffffffffffull,
          0xc337ffffffffffffull})
    {
        writeHex(StringUtil::makeMinimalHexFloat(std::bit_cast<double>(bits)).getUnownedSlice());
        std::cout << '\n';
    }
}

void formatCases()
{
    const char* text = "shader";
    const char* missing = nullptr;
    int small = -7;
    int alpha = 'H';
    uint32_t hex = 0xab;
    int64_t large = -3000000000ll;
    float single = 7.75f;
    double wide = 0.0003125;
    const void* all[] = {&text, &small, &alpha, &hex, &large, &single, &wide, &missing};
    const void* integers[] = {&small, &hex};
    for (auto format :
         {"[%s] %4d %c %04X %lld %.2f %.4lg |%s| %%!", "%s", "%-4.2s%S%p%n%d", "x%", "y%%", "%s%%"})
    {
        const auto result =
            StringUtil::makeStringWithFormatFromArgArray(format, makeArrayView(all));
        writeHex(result.getUnownedSlice());
        std::cout << '\n';
    }
    for (auto format : {"%ld %lu!", "%d %% work", "%-4d %x %d!", "%d", "x%07", "%n%d!"})
    {
        writeHex(
            StringUtil::makeStringWithFormatFromArgArray(format, makeArrayView(integers))
                .getUnownedSlice());
        std::cout << '\n';
    }
    auto capital = StringUtil::makeStringWithFormat("<%s:%04x:%c>", text, hex, 0);
    StringBuilder builder;
    builder << capital;
    StringUtil::appendFormat(builder, " %.2f", double(single));
    writeHex(builder.getUnownedSlice());
    std::cout << '\n';
}

void blobCases()
{
    List<uint8_t> bytes;
    for (uint8_t byte : {uint8_t('a'), uint8_t(0), uint8_t('b'), uint8_t(0)})
        bytes.add(byte);
    auto raw = ListBlob::create(bytes);
    auto empty = StringUtil::createStringBlob(String(""));
    auto str = StringUtil::createStringBlob(String(toSlice("x\0y\0")));
    for (auto blob : {static_cast<ISlangBlob*>(nullptr), raw.get(), empty.get(), str.get()})
    {
        auto slice = StringUtil::getSlice(blob);
        std::cout << (blob ? Index(blob->getBufferSize()) : -1) << ':' << (slice.begin() != nullptr)
                  << ':';
        writeHex(slice);
        std::cout << ':';
        writeHex(StringUtil::getString(blob).getUnownedSlice());
        std::cout << '\n';
    }
    auto chars = StringUtil::calcCharReplaced(
        toSlice(
            "\xff"
            "b\0b"),
        'b',
        '!');
    auto replaced = StringUtil::replaceAll(toSlice("aabaabaab"), toSlice("aab"), toSlice("xy"));
    writeHex(chars.getUnownedSlice());
    std::cout << ':';
    writeHex(replaced.getUnownedSlice());
    std::cout << '\n';
    for (auto text :
         {toSlice(""), toSlice("Abc"), toSlice("axcc"), toSlice("abcdef"), toSlice("Ab\xff")})
        std::cout << StringUtil::calcLevenshteinDistance(text, toSlice("abc")) << ':'
                  << StringUtil::calcLevenshteinDistanceCaseInsensitive(text, toSlice("abc"))
                  << ',';
    std::cout << '\n';
}
} // namespace

void printStringUtilityCases()
{
    splitCases();
    lineCases();
    valueCases();
    formatCases();
    blobCases();
}
