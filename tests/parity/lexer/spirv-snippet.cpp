#include "compiler-core/slang-diagnostic-sink.h"
#include "compiler-core/slang-source-loc.h"
#include "compiler-core/slang-spirv-core-grammar.h"
#include "core/slang-token-reader.h"
#include "slang/emission/slang-ir-spirv-snippet.h"
#include "slang/emission/slang-lookup-spirv.h"
#include "slang/slang-rich-diagnostics.h"

#include <bit>
#include <iostream>
#include <iterator>
#include <string>
#include <string_view>

namespace Slang::Misc
{
List<Token> TokenizeText(const String& fileName, const String& text);
}

using namespace Slang;

static void writeHex(UnownedStringSlice bytes)
{
    constexpr char digits[] = "0123456789abcdef";
    for (unsigned char byte : bytes)
        std::cout << digits[byte >> 4] << digits[byte & 15];
}

static void writeTokens(const String& source)
{
    using namespace Misc;
    for (const Token& token : TokenizeText("snippet.txt", source))
    {
        const auto& position = token.Position;
        std::cout << int(token.Type) << '\t' << token.flags << '\t' << position.Line << '\t'
                  << position.Col << '\t' << position.Pos << '\t';
        writeHex(position.FileName.getUnownedSlice());
        std::cout << '\t';
        writeHex(token.Content.getUnownedSlice());
        std::cout << '\n';
    }
}

static void writeGlslOpcodes(const String& source)
{
    std::string names(source.getBuffer(), size_t(source.getLength()));
    size_t start = 0;
    while (start < names.size())
    {
        auto end = names.find('\n', start);
        if (end == std::string::npos)
            end = names.size();
        GLSLstd450 opcode;
        const auto name = UnownedStringSlice(names.data() + start, names.data() + end);
        writeHex(name);
        if (lookupGLSLstd450(name, opcode))
            std::cout << '\t' << opcode;
        std::cout << '\n';
        start = end + 1;
    }
}

static void writeSnippet(const String& source)
{
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    DiagnosticSink sink(&sources, nullptr);
    auto* file =
        sources.createSourceFileWithString(PathInfo::makeFromString("snippet.txt"), source);
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    const auto grammar = SPIRVCoreGrammarInfo::getEmbeddedVersion();
    const auto result =
        SpvSnippet::parse(*grammar, source.getUnownedSlice(), view->getRange().begin, &sink);
    std::cout << "parse\t" << (result != nullptr) << '\t' << sink.getErrorCount() << '\n';
    if (sink.outputBuffer.getLength())
        std::cerr.write(sink.outputBuffer.getBuffer(), sink.outputBuffer.getLength());
    if (!result)
        return;

    std::cout << "storage\t" << SpvWord(result->resultStorageClass) << '\n';
    for (auto entry : result->usedPtrResultTypeStorageClasses)
        std::cout << "pointer\t" << SpvWord(entry) << '\n';

    for (const auto& inst : result->instructions)
    {
        std::cout << "op\t" << inst.opCode << '\n';
        for (const auto& operand : inst.operands)
        {
            std::cout << "arg\t" << int(operand.type) << '\t' << operand.content << '\t'
                      << operand.content2 << '\t' << operand.content3 << '\n';
        }
    }

    for (const auto& constant : result->constants)
    {
        std::cout << "constant\t" << SpvWord(constant.type);
        for (auto value : constant.intValues)
            std::cout << '\t' << value;
        for (auto value : constant.floatValues)
            std::cout << '\t' << std::bit_cast<uint32_t>(value);
        std::cout << '\t' << constant.getHashCode() << '\n';
    }
}

int runSpirvSnippetProbe(std::string_view mode)
{
    const std::string bytes(
        std::istreambuf_iterator<char>(std::cin),
        std::istreambuf_iterator<char>{});
    const String source(bytes.data(), bytes.data() + bytes.size());
    if (mode == "token")
        writeTokens(source);
    else if (mode == "glsl")
        writeGlslOpcodes(source);
    else if (mode == "snippet")
        writeSnippet(source);
    else
        return 2;
    return 0;
}
