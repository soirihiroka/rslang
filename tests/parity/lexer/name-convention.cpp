#include "compiler-core/slang-name-convention-util.h"

#include <iostream>
#include <string_view>

void writeHex(Slang::UnownedStringSlice bytes);

void writeNameConventionCases()
{
    using namespace Slang;
    using Util = NameConventionUtil;
    using Convention = NameConvention;
    using Style = NameStyle;

    constexpr Style styles[] = {
        Style::Unknown, Style::Kabab, Style::Snake, Style::Camel, Style(5), Style(0xff),
    };
    const Convention conventions[] = {
        Convention::Invalid, makeUpper(Style::Unknown),
        Convention::LowerKabab, Convention::LowerSnake, Convention::LowerCamel,
        Convention::UpperKabab, Convention::UpperSnake, Convention::UpperCamel,
        Convention(0x85), Convention(0x09), Convention(0xff),
    };
    for (auto style : styles)
        std::cout << int(style) << '\t' << int(makeUpper(style)) << '\t'
                  << int(makeLower(style)) << '\n';
    for (auto convention : conventions)
        std::cout << int(convention) << '\t' << int(getNameStyle(convention)) << '\t'
                  << isUpper(convention) << '\t' << isLower(convention) << '\n';

    const std::string_view spellings[] = {
        "", "foo-bar-baz", "foo_bar_baz", "fooBarBaz", "FooBarBaz", "singleword",
        "UPPER", "FOO-BAR", "FOO_BAR", "IAABBSystem", "parseHLSL", "lower2Upper",
        "ABC1DEF", "a-_-b", "a_-_b", "_a", "9A", "dash--tail-", "-dash-",
        "snake__tail_", "_snake_", "Bad-Case", "Bad_Case", "A---", "a1-a2",
        "a?b", "foo space", "caf\xc3\xa9", std::string_view("a\0Z-b", 5),
    };
    for (auto spelling : spellings)
    {
        auto bytes = UnownedStringSlice(spelling.data(), spelling.size());
        writeHex(bytes);
        std::cout << '\t' << int(Util::inferStyleFromText(bytes)) << '\t'
                  << int(Util::inferConventionFromText(bytes)) << '\n';
        auto printWords = [](const List<UnownedStringSlice>& words)
        {
            std::cout << words.getCount();
            for (auto word : words)
            {
                std::cout << '\t';
                writeHex(word);
            }
            std::cout << '\n';
        };
        for (auto style : styles)
        {
            List<UnownedStringSlice> words;
            words.add(UnownedStringSlice("prior"));
            Util::split(style, bytes, words);
            printWords(words);
            for (auto convention : conventions)
            {
                StringBuilder output;
                output << "prior";
                Util::convert(style, bytes, convention, output);
                writeHex(output.getUnownedSlice());
                std::cout << '\n';
            }
        }
        List<UnownedStringSlice> inferred;
        inferred.add(UnownedStringSlice("prior"));
        Util::split(bytes, inferred);
        printWords(inferred);
        for (auto convention : conventions)
        {
            StringBuilder output;
            output << "prior";
            Util::convert(bytes, convention, output);
            writeHex(output.getUnownedSlice());
            std::cout << '\n';
        }
    }

    const UnownedStringSlice parts[] = {
        UnownedStringSlice(""), UnownedStringSlice("Foo"), UnownedStringSlice(""),
        UnownedStringSlice("BAR"), UnownedStringSlice("\xc3\xa9"),
        UnownedStringSlice("baz\0W", 5), UnownedStringSlice(""),
    };
    for (auto convention : conventions)
    {
        for (Index count : {Index(0), Index(1), Index(7)})
        {
            StringBuilder output;
            output << "prior";
            Util::join(parts, count, convention, output);
            writeHex(output.getUnownedSlice());
            std::cout << '\n';
            for (auto separator : {':', '\0'})
            {
                output.clear();
                output << "prior";
                Util::join(parts, count, convention, separator, output);
                writeHex(output.getUnownedSlice());
                std::cout << '\n';
            }
        }
    }
}
