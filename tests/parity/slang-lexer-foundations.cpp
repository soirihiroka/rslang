#include "compiler-core/slang-token.h"
#include "core/slang-char-util.h"

#include <iostream>

template<typename First, typename... Rest>
void writeRow(First first, Rest... rest)
{
    std::cout << first;
    ((std::cout << '\t' << rest), ...);
    std::cout << '\n';
}

int main()
{
    using Slang::CharUtil;
    using Slang::TokenFlag;
    using Slang::TokenType;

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
            CharUtil::getOctalDigitValue(byte));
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
