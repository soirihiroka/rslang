#include "core/slang-string-escape-util.h"

#include <iostream>
#include <string>

void writeHex(Slang::UnownedStringSlice bytes);

void writeStringEscapeCases()
{
    using namespace Slang;
    int styleValue;
    char operation;
    std::string encoded;
    while (std::cin >> styleValue >> operation >> encoded)
    {
        std::string input;
        if (encoded != "-")
        {
            for (size_t i = 0; i < encoded.size(); i += 2)
                input.push_back(char(std::stoul(encoded.substr(i, 2), nullptr, 16)));
        }
        const auto bytes = UnownedStringSlice(input.data(), input.size());
        auto* handler = StringEscapeUtil::getHandler(StringEscapeUtil::Style(styleValue));
        StringBuilder output;
        switch (operation)
        {
        case 'b':
            {
                std::cout << handler->isQuotingNeeded(bytes) << '\t'
                          << handler->isEscapingNeeded(bytes) << '\t'
                          << handler->isUnescapingNeeeded(bytes) << '\t';
                const auto escaped = handler->appendEscaped(bytes, output);
                std::cout << SLANG_SUCCEEDED(escaped) << '\t';
                writeHex(output.getUnownedSlice());
                output.clear();
                const auto unescaped = handler->appendUnescaped(bytes, output);
                std::cout << '\t' << SLANG_SUCCEEDED(unescaped) << '\t';
                writeHex(output.getUnownedSlice());
                break;
            }
        case 'q':
            {
                const auto quoted = StringEscapeUtil::appendMaybeQuoted(handler, bytes, output);
                std::cout << SLANG_SUCCEEDED(quoted) << '\t';
                writeHex(output.getUnownedSlice());
                output.clear();
                const auto unquoted = StringEscapeUtil::appendMaybeUnquoted(handler, bytes, output);
                std::cout << '\t' << SLANG_SUCCEEDED(unquoted) << '\t';
                writeHex(output.getUnownedSlice());
                std::cout << '\t';
                writeHex(StringEscapeUtil::maybeUnquoteCommandLineArg(bytes));
                break;
            }
        case 'l':
            {
                const char* end = nullptr;
                if (SLANG_SUCCEEDED(handler->lexQuoted(input.c_str(), &end)))
                    std::cout << end - input.c_str();
                else
                    std::cout << '-';
                break;
            }
        case 's':
            {
                std::cout << (StringEscapeUtil::isUnescapeShellLikeNeeded(handler, bytes) != 0)
                          << '\t';
                const auto result = StringEscapeUtil::unescapeShellLike(handler, bytes, output);
                std::cout << SLANG_SUCCEEDED(result) << '\t';
                writeHex(output.getUnownedSlice());
                break;
            }
        }
        std::cout << '\n';
    }
}
