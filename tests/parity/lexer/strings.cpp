// Native string comparisons for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-string.h"

#include <bit>
#include <sstream>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

void dump(const String& s)
{
    auto* rep = s.getStringRepresentation();
    std::cout << (rep ? rep->capacity : 0) << ' ' << s.getLength() << ' ' << int(s.end()[0]) << ' '
              << s.startsWith("") << s.endsWith("") << ' ';
    writeHex(s.getUnownedSlice());
    std::cout << '\n';
}

void storage()
{
    String a;
    dump(a);
    a.appendRepeatedChar('Z', 0);
    a.append("hello");
    String b;
    b.append(a);
    std::cout << (a.begin() == b.begin()) << '\n';
    StringSlice part(a, 1, 4);
    a.reduceLength(2);
    dump(a);
    b.append(part);
    dump(b);
    auto* p = b.prepareForAppend(41);
    memcpy(p, "a\0bcd", 5);
    b.appendInPlace(p, 3);
    dump(b);
    b.reduceLength(0);
    dump(b);
    a = String(part);
    a.appendRepeatedChar('!', 18);
    dump(a);
    RefPtr<StringRepresentation> rep;
    rep.attach(a.detachStringRepresentation());
    dump(a);
    rep->setContents(UnownedStringSlice(rep->getData() + 1, 3));
    dump(String(rep.get()));
    StringBuilder builder;
    dump(builder);
    builder << "hello" << EndLine;
    auto old = builder.produceString();
    builder.ensureCapacity(8);
    builder << int32_t(-2) << ' ' << uint32_t(3);
    dump(old);
    dump(builder);
    builder.clear();
    dump(builder);
}

void numbers()
{
    for (int radix = 2; radix <= 36; ++radix)
    {
        String value;
        value.append(INT32_MIN, radix);
        value.append(UINT32_MAX, radix);
        value.append(INT64_MIN, radix);
        value.append(UINT64_MAX, radix);
        char temp[64];
        int len = intToAscii(temp, -255, radix, 9);
        value.append(temp, len);
        dump(value);
    }
    String value;
    value.append(StableHashCode32{0x12abc});
    value.append(StableHashCode64{0xfedcba9876543210ULL});
    value.append(0.75f);
    value.append(-123456.789, "%.12e");
    value.append(0.0, "%140g");
    dump(value);
    for (const char* s :
         {"",
          "0xFa",
          "0XFa",
          "  -037junk",
          "3.141592653589793",
          "9999999999999999999999",
          "-4294967295",
          "1.75e-8",
          "0x1.2p3"})
    {
        for (int radix : {0, 8, 10, 16, 36})
        {
            std::cout << stringToInt(s, radix) << ' ' << stringToUInt(s, radix) << ' ';
        }
        std::cout << std::bit_cast<uint64_t>(stringToDouble(s)) << ' '
                  << std::bit_cast<uint32_t>(stringToFloat(s)) << '\n';
    }
}

void slices()
{
    auto slice = toSlice(" \t\rAB\0xAb!\n ");
    String s(slice);
    dump(String(s.trim()));
    dump(String(s.trimStart()));
    dump(String(s.trimEnd()));
    dump(String(slice.trim()));
    dump(String(slice.trimStart()));
    dump(String(slice.trim(' ')));
    dump(String(s.subString(5, 90)));
    dump(String(slice.subString(2, 50)));
    dump(s.toLower());
    dump(s.toUpper());
    dump("+" + s);
    dump(s + "+");
    dump(s + s);
    std::cout << s.indexOf("x") << ' ' << s.indexOf("x", 6) << ' ' << s.indexOf("", s.getLength())
              << ' ' << s.indexOf('x') << ' ' << s.lastIndexOf('A') << ' '
              << slice.indexOf(toSlice("\0x")) << ' ' << slice.indexOf(toSlice("")) << ' '
              << slice.lastIndexOf('b') << '\n';
    String other(" \t\rAB");
    std::cout << (s == other) << (s == other.getUnownedSlice()) << s.equals(other.toLower(), false)
              << s.contains("Ab") << s.endsWith("Ab!\n ") << s.startsWith(" \t")
              << slice.startsWithCaseInsensitive(toSlice(" \t\rab"))
              << slice.endsWithCaseInsensitive("AB!\n ")
              << slice.caseInsensitiveEquals(s.toLower().getUnownedSlice())
              << slice.isMemoryContained(slice.tail(2)) << slice.isMemoryContained(slice.end())
              << ' ' << compare(slice, slice.head(2)) << '\n';
    std::ostringstream stream;
    stream << s;
    dump(String(stream.str().c_str()));
    char bytes[105];
    for (int i = 0; i <= 104; ++i)
    {
        bytes[i] = char(193 * i);
        UnownedStringSlice part(bytes, i);
        String text(part);
        ImmutableHashedString copied(text);
        ImmutableHashedString moved{String(part)};
        std::cout << part.getHashCode() << ' ' << text.getHashCode() << ' ' << copied.getHashCode()
                  << ' ' << moved.getHashCode() << ' ' << (copied == moved) << (moved == part)
                  << '\n';
    }
}

void wide()
{
    wchar_t input[] = {65, 0xE9, 0, 0x20AC, 0x1F642, 0};
    for (auto s :
         {String(),
          String::fromWChar(0xE9),
          String::fromWString(input),
          String::fromWString(input, input + 5),
          String::fromUnicodePoint(0x1F642)})
    {
        dump(s);
        Index count = 999;
        auto w = s.toWString(&count);
        OSString copy = w;
        std::cout << count << ' ' << copy.getLength();
        for (auto p = copy.begin(); p <= copy.end(); ++p)
            std::cout << ' ' << int(*p);
        std::cout << '\n';
    }
}
} // namespace
void writeStrings()
{
    storage();
    numbers();
    slices();
    wide();
}
