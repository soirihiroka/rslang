#include "slang/slang-markdown.h"

#include <fstream>
#include <iostream>
#include <iterator>
#include <string>
#include <string_view>

namespace
{
using namespace Slang;

void hex(const UnownedStringSlice& slice)
{
    const char* digits = "0123456789abcdef";
    for (const auto ch : slice)
    {
        const auto byte = uint8_t(ch);
        std::cout << digits[byte >> 4] << digits[byte & 15];
    }
}

void printBlocks(std::string_view source)
{
    for (const auto& block : extractSlangCodeBlocks(source.data(), source.size()))
    {
        std::cout << block.startLine << ':' << block.startColumn << ':';
        hex(block.content.getUnownedSlice());
        std::cout << ',';
    }
    std::cout << '\n';
}

void printCases()
{
    for (const auto path :
         {"",
          ".md",
          "page.md",
          "fixture.slang.md",
          "fixture.slang.MD",
          "dir.md/page",
          "dir.md/page.md",
          "dir\\p.slang.md",
          "file\xff.md"})
    {
        String name(path);
        std::cout << hasLiterateFileExtension(name) << ':';
        hex(maybeStripLiterateFileExtension(name).getUnownedSlice());
        std::cout << '\n';
    }
}
} // namespace

int main(int argc, char** argv)
{
    if (argc == 1)
        printCases();
    else if (argc == 2 && std::string_view(argv[1]) == "--stdin")
    {
        std::string input((std::istreambuf_iterator<char>(std::cin)), {});
        printBlocks(input);
    }
    else
    {
        for (int index = 1; index < argc; ++index)
        {
            std::ifstream file(argv[index], std::ios::binary);
            if (!file)
                return 1;
            std::string input((std::istreambuf_iterator<char>(file)), {});
            printBlocks(input);
        }
    }
}
