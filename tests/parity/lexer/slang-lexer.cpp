#include "compiler-core/slang-lexer.h"
#include "compiler-core/slang-source-loc.h"
#include "core/slang-blob.h"
#include "../upstream-unit-tests.h"

#include <bit>
#include <iomanip>
#include <iostream>
#include <iterator>
#include <string>
#include <string_view>

void writeCoreValueCases();
void writeTextUtilityCases();
void writeIntegerCases();
void writeRandomCases();
void writeDiagnosticCases();
void writeSignalCases();
void writeStrings();
void writeRtti();
void writeRpcCases();
void writeConnectionCases();
void writeLspCases();
void writeDocCases();
void writeArtifactContainerCases();
void writeHttp();
void writeProcessCases(const char* path);
void writeIncludeCases();
void writeJsonCases();
void writeNameConventionCases();
void writeTypeTextCases();
void writeStringEscapeCases();

void writeHex(Slang::UnownedStringSlice bytes)
{
    for (auto byte : bytes)
        std::cout << std::hex << std::setw(2) << std::setfill('0') << unsigned((unsigned char)byte);
    std::cout << std::dec;
}

int writeLiteral(Slang::UnownedStringSlice input, std::string_view mode)
{
    using namespace Slang;
    DiagnosticSink sink;
    sink.setFlags(0);
    if (mode == "integer")
    {
        Token token(TokenType::IntegerLiteral, input, SourceLoc::fromRaw(1));
        UnownedStringSlice suffix;
        bool decimal = false;
        bool overflow = false;
        auto value = getIntegerLiteralValue(token, &sink, &suffix, &decimal, &overflow);
        std::cout << value << '\t' << decimal << '\t' << overflow << '\t';
        writeHex(suffix);
    }
    else if (mode == "float")
    {
        Token token(TokenType::FloatingPointLiteral, input, SourceLoc::fromRaw(1));
        FloatingPointLiteralType type;
        bool range = false;
        bool precision = false;
        UnownedStringSlice error;
        auto value = getFloatingPointLiteralValue(token, type, range, precision, error);
        std::cout << std::bit_cast<uint64_t>(value) << '\t' << int(type) << '\t'
                  << range << '\t' << precision << '\t';
        writeHex(error);
    }
    else if (mode == "char")
    {
        Token token(TokenType::CharLiteral, input, SourceLoc::fromRaw(1));
        std::cout << getCharLiteralValue(token, &sink);
    }
    else if (mode == "string")
    {
        Token token(TokenType::StringLiteral, input, SourceLoc::fromRaw(1));
        auto result = getStringLiteralTokenValue(token, &sink);
        writeHex(result.getUnownedSlice());
    }
    else if (mode == "filename")
    {
        Token token(TokenType::StringLiteral, input, SourceLoc::fromRaw(1));
        auto result = getFileNameTokenValue(token);
        writeHex(result.getUnownedSlice());
    }
    else if (mode == "highlight")
    {
        writeHex(Lexer::sourceLocationLexer(input));
    }
    else
        return 1;
    std::cout << '\n';
    std::cout.write(sink.outputBuffer.begin(), sink.outputBuffer.getLength());
    return 0;
}

void writeSourceLocCases()
{
    using namespace Slang;
    SourceManager root;
    root.initialize(nullptr, nullptr);
    const auto path = PathInfo::makeNormal("input.slang", "input-id");
    const char raw[] = "\xef\xbb\xbf" "a\t" "\xe2\x82\xac" "\r\nb\n\rc\r";
    auto rawBlob = RawBlob::create(raw, sizeof(raw) - 1);
    auto* file = root.createSourceFileWithBlob(path, rawBlob.get());
    root.addSourceFile(path.uniqueIdentity, file);
    writeHex(file->getContent());
    std::cout << '\t' << file->getContentSize() << '\n';
    const auto digest = file->getDigest().toString();
    std::cout.write(digest.begin(), digest.getLength());
    std::cout << '\n';
    for (uint32_t offset = 0; offset <= file->getContentSize(); ++offset)
    {
        const int line = file->calcLineIndexFromOffset(offset);
        const auto range = file->getOffsetRangeAtLineIndex(line);
        std::cout << offset << '\t' << line << '\t' << range.start << '\t' << range.end
                  << '\t' << file->calcColumnOffset(line, offset) << '\t'
                  << file->calcColumnIndex(line, offset) << '\t'
                  << file->calcColumnIndex(line, offset, 4) << '\n';
    }

    auto viewPath = PathInfo::makePath("include/input.slang");
    auto* view = root.createSourceView(file, &viewPath, SourceLoc());
    const auto start = view->getRange().begin;
    view->addLineDirective(start + 1, String("directive.slang"), 91);
    view->addDefaultLineDirective(start + 9);
    view->setAbsoluteLocationBase(10);
    view->addAbsoluteSegment(start + 7, 80);
    for (SourceLocType kind : {SourceLocType::Actual, SourceLocType::Nominal})
    {
        for (Index offset : {Index(0), Index(1), Index(7), Index(8), Index(9), Index(12)})
        {
            const auto loc = start + offset;
            const auto human = view->getHumaneLoc(loc, kind);
            std::cout << offset << '\t' << human.line << '\t' << human.column << '\t';
            writeHex(human.pathInfo.getName().getUnownedSlice());
            std::cout << '\t' << root.getAbsoluteLocation(loc) << '\n';
        }
    }

    SourceManager child;
    child.initialize(&root, nullptr);
    auto* childFile = child.createSourceFileWithString(PathInfo::makePath("child.slang"), "foo\n");
    auto* childView = child.createSourceView(childFile, nullptr, start + 1);
    std::cout << childView->getRange().begin.getRaw() << '\t'
              << childView->getRange().end.getRaw() << '\t'
              << childView->getInitiatingSourceLoc().getRaw() << '\t'
              << (child.findSourceView(start) == nullptr) << '\t'
              << (child.findSourceViewRecursively(start) == view) << '\t'
              << (child.findSourceFileByContentRecursively(file->getContent().end()) == file)
              << '\t' << (child.findSourceFileRecursively("input-id") == file) << '\n';

    auto* mid = root.createSourceFileWithString(PathInfo::makePath("mid.slang"), "text");
    auto* final = root.createSourceFileWithString(PathInfo::makePath("final.slang"), "text");
    auto setMap = [](SourceFile* source, const char* next, int line, int col, SourceMapKind kind)
    {
        ComPtr<BoxValue<SourceMap>> mapped(new BoxValue<SourceMap>());
        auto& map = *mapped->getPtr();
        const auto fileIndex = map.getSourceFileIndex(UnownedStringSlice(next));
        map.addEntry({0, fileIndex, line, col, 0});
        source->setSourceMap(mapped.get(), kind);
    };
    setMap(file, "mid.slang", 0, 2, SourceMapKind::Obfuscated);
    setMap(mid, "final.slang", 12, 8, SourceMapKind::Normal);
    setMap(final, "discarded.slang", 0, 0, SourceMapKind::Normal);
    for (SourceLocType kind : {SourceLocType::Actual, SourceLocType::Nominal, SourceLocType::Emit})
    {
        const auto human = view->getHumaneLoc(start + 1, kind);
        writeHex(human.pathInfo.getName().getUnownedSlice());
        std::cout << '\t' << human.line << '\t' << human.column << '\n';
    }
    child.reset();
    std::cout << child.getNextRangeStart().getRaw() << '\t'
              << (child.findSourceFileByPath("child.slang") == nullptr) << '\n';
    SourceManager empty;
    empty.initialize(nullptr, nullptr);
    auto* ordinary = empty.createSourceFileWithString(PathInfo::makeUnknown(), "");
    auto* bomOnly = empty.createSourceFileWithString(PathInfo::makeUnknown(), "\xef\xbb\xbf");
    std::cout << ordinary->getLineBreakOffsets().getCount() << '\t'
              << bomOnly->hasContent() << '\t' << bomOnly->getLineBreakOffsets().getCount()
              << '\t' << (empty.findSourceFileByContent(nullptr) == bomOnly) << '\n';
}

void printArtifactDescriptorCases();
int classifyUnsupportedArtifactExtension(const char* extension);
void printCommandCatalogCases();
int printCommandLineCases();
void printOffsetContainerCases();
int printPerfectHashCases();
int printPrimitiveTypes();
void printSourceEmbedCases();
int printStreamCases(const char* root);
void printRiffCases();
void printStringUtilityCases();
void printIoCases(const char* executable, const char* root);
void printPlatformCases(const char* executable, const char* regular, const char* persistent);

int main(int argc, char** argv)
{
    using namespace Slang;
    if (argc == 2 && std::string_view(argv[1]) == "http")
    {
        writeHttp();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "artifact-container")
    {
        writeArtifactContainerCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "doc-extractor")
    {
        writeDocCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "lsp")
    {
        writeLspCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "rpc-connection")
    {
        writeConnectionCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "json-rpc")
    {
        writeRpcCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "rtti")
    {
        writeRtti();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "strings")
    {
        writeStrings();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "signals")
    {
        writeSignalCases();
        return 0;
    }
    if (argc == 3 && std::string_view(argv[1]) == "io")
    {
        printIoCases(argv[0], argv[2]);
        return 0;
    }
    if (argc == 3 && std::string_view(argv[1]) == "stream")
        return printStreamCases(argv[2]);
    if (argc == 2 && std::string_view(argv[1]) == "riff")
    {
        printRiffCases();
        return 0;
    }
    if (argc == 4 && std::string_view(argv[1]) == "platform")
    {
        printPlatformCases(argv[0], argv[2], argv[3]);
        return 0;
    }
    if (argc == 3 && std::string_view(argv[1]) == "process")
    {
        writeProcessCases(argv[2]);
        return 0;
    }
    if (argc == 3 && std::string_view(argv[1]) == "upstream-unit-tests")
        return runUpstreamUnitTests(argv[2]);
    if (argc == 3 && std::string_view(argv[1]) == "artifact-unsupported-extension")
        return classifyUnsupportedArtifactExtension(argv[2]);
    if (argc == 2 && std::string_view(argv[1]) == "artifact-descriptors")
    {
        printArtifactDescriptorCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "source-embed")
    {
        printSourceEmbedCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "offset-container")
    {
        printOffsetContainerCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "source-loc")
    {
        writeSourceLocCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "include-system")
    {
        writeIncludeCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "type-text")
    {
        writeTypeTextCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "name-convention")
    {
        writeNameConventionCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "diagnostics")
    {
        writeDiagnosticCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "string-escape")
    {
        writeStringEscapeCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "string-util")
    {
        printStringUtilityCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "json")
    {
        writeJsonCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "command-options")
    {
        printCommandCatalogCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "command-line")
        return printCommandLineCases();
    if (argc == 2 && std::string_view(argv[1]) == "perfect-hash")
        return printPerfectHashCases();
    if (argc == 2 && std::string_view(argv[1]) == "primitive-types")
        return printPrimitiveTypes();
    if (argc == 2 && std::string_view(argv[1]) == "math-int-ops")
    {
        writeIntegerCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "random-generator")
    {
        writeRandomCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "text-utilities")
    {
        writeTextUtilityCases();
        return 0;
    }
    if (argc == 2 && std::string_view(argv[1]) == "core-values")
    {
        writeCoreValueCases();
        return 0;
    }
    if (argc != 4)
        return 1;

    std::string input;
    if (std::string_view(argv[1]) == "-")
        input.assign(std::istreambuf_iterator<char>(std::cin), {});
    else
    {
        const std::string hex(argv[1]);
        for (size_t i = 0; i < hex.size(); i += 2)
            input.push_back(char(std::stoi(hex.substr(i, 2), nullptr, 16)));
    }
    const std::string_view mode(argv[2]);
    if (mode != "all" && mode != "semantic" && mode != "markup")
        return writeLiteral(UnownedStringSlice(input.data(), input.size()), mode);

    // Give diagnostics a source view without content so they report byte
    // offsets as columns on one line, including for malformed UTF-8 input.
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    auto* file = sources.createSourceFileWithSize(PathInfo::makeFromString("probe"), input.size());
    const uint32_t firstLineOffset = 0;
    file->setLineBreakOffsets(&firstLineOffset, 1);
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());

    // This probe compares the lexer after file decoding. Set the already
    // decoded input directly, with std::string providing the trailing NUL
    // expected by upstream lookahead.
    Lexer lexer{};
    lexer.m_begin = lexer.m_cursor = input.data();
    lexer.m_end = input.data() + input.size();
    lexer.m_sourceView = view;
    lexer.m_startLoc = view->getRange().begin;
    lexer.m_lexerFlags = std::string_view(argv[3]) == "true" ? kLexerFlag_SuppressDiagnostics : 0;
    lexer.m_tokenFlags = TokenFlag::AtStartOfLine | TokenFlag::AfterWhitespace;

    DiagnosticSink sink(&sources, nullptr);
    sink.setFlags(DiagnosticSink::Flag::HumaneLoc | DiagnosticSink::Flag::LanguageServer);
    lexer.m_sink = &sink;
    NamePool names;
    lexer.m_namePool = &names;
    MemoryArena arena(4096);
    lexer.m_memoryArena = &arena;

    auto tokens = mode == "semantic" ? lexer.lexAllSemanticTokens()
                : mode == "markup"   ? lexer.lexAllMarkupTokens()
                                     : lexer.lexAllTokens();
    TokenReader reader(tokens);
    const auto bookmark = reader.getCursor();
    reader.advanceToken();
    reader.setCursor(bookmark);
    std::cout << "reader\t" << reader.isAtCursor(bookmark) << '\t' << reader.isAtEnd()
              << '\t' << reader.getCount() << '\t' << reader.peekLoc().getRaw() << '\n';
    if (tokens.m_tokens.getCount() >= 3)
    {
        TokenReader span(tokens.begin(), tokens.begin() + 1);
        TokenReader copied = span;
        span.advanceToken();
        const auto sentinel = span.peekToken();
        std::cout << "span\t" << copied.getCount() << '\t' << span.isAtEnd()
                  << '\t' << int(sentinel.type) << '\t' << sentinel.loc.getRaw()
                  << '\t' << int(sentinel.flags) << '\t';
        writeHex(sentinel.getContent());
        std::cout << '\n';
    }
    for (const auto& token : tokens.m_tokens)
    {
        std::cout << "token\t" << int(token.type) << '\t' << token.loc.getRaw() << '\t'
                  << int(token.flags) << '\t';
        writeHex(token.getContent());
        std::cout << '\n';
    }
    std::cout << sink.outputBuffer.getBuffer();
    if (mode == "all" && lexer.m_lexerFlags == 0)
    {
        for (size_t offset = 0; offset <= input.size() + 1; ++offset)
        {
            for (UInt count = 0; count < 4; ++count)
            {
                UInt remaining = count;
                auto location = lexer.findNextLineEnd(lexer.m_startLoc + offset, remaining);
                std::cout << "line\t" << offset << '\t' << count << '\t' << location.getRaw()
                          << '\t' << remaining << '\n';
            }
        }
    }
}
