// Native language-server protocol at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-json-native.h"
#include "compiler-core/slang-json-rpc.h"
#include "compiler-core/slang-language-server-protocol.h"

#include <iostream>
#include <string>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;
namespace Lsp = Slang::LanguageServerProtocol;
template<typename T>
void record(const std::string* input = nullptr)
{
    SourceManager manager;
    manager.initialize(nullptr, nullptr);
    DiagnosticSink sink(&manager, nullptr);
    sink.setFlags(0);
    RefPtr<JSONContainer> container(new JSONContainer(&manager));
    T value{};
    std::cout << T::g_rttiInfo.m_name << ' ';
    if constexpr (requires { T::methodName; })
        writeHex(T::methodName);
    std::cout << ' ';
    SlangResult result = SLANG_OK;
    if (input)
    {
        JSONValue root;
        result = JSONRPCUtil::parseJSON(
            UnownedStringSlice(input->data(), input->size()),
            container,
            &sink,
            root);
        if (SLANG_SUCCEEDED(result))
            result = JSONRPCUtil::convertToNative(container, root, &sink, value);
    }
    if (SLANG_SUCCEEDED(result))
    {
        auto map = JSONNativeUtil::getTypeFuncsMap();
        NativeToJSONConverter converter(container, &map, &sink);
        JSONValue json;
        result = converter.convert(GetRttiInfo<T>::get(), &value, json);
        if (SLANG_SUCCEEDED(result))
        {
            JSONWriter writer(JSONWriter::IndentationStyle::Allman);
            container->traverseRecursively(json, &writer);
            writeHex(writer.getBuilder().getUnownedSlice());
        }
    }
    std::cout << ' ' << result << ' ';
    writeHex(sink.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}
} // namespace

void writeLspCases()
{
    using namespace Slang;
    namespace Lsp = Slang::LanguageServerProtocol;
    Lsp::Diagnostic d;
    d.code = -120;
    d.range.start.line = -7;
    d.message = "syntax";
    auto other = d;
    other.range.start.character = 20;
    other.severity = 4;
    std::cout << (d == other) << ' ' << d.getHashCode() << ' ';
    d.message = String(UnownedStringSlice("syntax\0a", 8));
    other.message = String(UnownedStringSlice("syntax\0b", 8));
    std::cout << (d == other) << ' ' << d.getHashCode() << ' ' << other.getHashCode() << ' ';
    writeHex(Lsp::ShutdownParams::methodName);
    std::cout << ' ';
    writeHex(Lsp::ExitParams::methodName);
    std::cout << '\n';
    record<Lsp::TextDocumentSyncOptions>();
    record<Lsp::WorkDoneProgressParams>();
    record<Lsp::InlayHintOptions>();
    record<Lsp::DocumentOnTypeFormattingOptions>();
    record<Lsp::CompletionOptions>();
    record<Lsp::SemanticTokensLegend>();
    record<Lsp::SemanticTokensOptions>();
    record<Lsp::SignatureHelpOptions>();
    record<Lsp::TextDocumentItem>();
    record<Lsp::TextDocumentIdentifier>();
    record<Lsp::VersionedTextDocumentIdentifier>();
    record<Lsp::Position>();
    record<Lsp::Range>();
    record<Lsp::TextEdit>();
    record<Lsp::DidOpenTextDocumentParams>();
    record<Lsp::TextDocumentContentChangeEvent>();
    record<Lsp::DidChangeTextDocumentParams>();
    record<Lsp::DidCloseTextDocumentParams>();
    record<Lsp::WorkspaceFoldersServerCapabilities>();
    record<Lsp::WorkspaceCapabilities>();
    record<Lsp::ServerCapabilities>();
    record<Lsp::VSServerCapabilities>();
    record<Lsp::ServerInfo>();
    record<Lsp::InitializeResult>();
    record<Lsp::VSInitializeResult>();
    record<Lsp::WorkspaceFolder>();
    record<Lsp::InitializeParams>();
    record<Lsp::Location>();
    record<Lsp::DiagnosticRelatedInformation>();
    record<Lsp::Diagnostic>();
    record<Lsp::PublishDiagnosticsParams>();
    record<Lsp::TextDocumentPositionParams>();
    record<Lsp::HoverParams>();
    record<Lsp::MarkupContent>();
    record<Lsp::Hover>();
    record<Lsp::CompletionContext>();
    record<Lsp::DefinitionParams>();
    record<Lsp::CompletionParams>();
    record<Lsp::CompletionItem>();
    record<Lsp::TextEditCompletionItem>();
    record<Lsp::SemanticTokensParams>();
    record<Lsp::SemanticTokens>();
    record<Lsp::SignatureHelpParams>();
    record<Lsp::ParameterInformation>();
    record<Lsp::SignatureInformation>();
    record<Lsp::SignatureHelp>();
    record<Lsp::DidChangeConfigurationParams>();
    record<Lsp::ConfigurationItem>();
    record<Lsp::ConfigurationParams>();
    record<Lsp::Registration>();
    record<Lsp::RegistrationParams>();
    record<Lsp::CancelParams>();
    record<Lsp::LogMessageParams>();
    record<Lsp::DocumentSymbolParams>();
    record<Lsp::DocumentSymbol>();
    record<Lsp::InlayHintParams>();
    record<Lsp::InlayHint>();
    record<Lsp::DocumentFormattingParams>();
    record<Lsp::DocumentRangeFormattingParams>();
    record<Lsp::DocumentOnTypeFormattingParams>();
    std::string line;
    while (std::getline(std::cin, line))
    {
        auto input = line.substr(1);
        switch (line[0])
        {
        case 'C':
            record<Lsp::CompletionParams>(&input);
            break;
        case 'D':
            record<Lsp::DocumentSymbol>(&input);
            break;
        case 'I':
            record<Lsp::InitializeParams>(&input);
            break;
        case 'P':
            record<Lsp::ParameterInformation>(&input);
            break;
        case 'S':
            record<Lsp::DidChangeConfigurationParams>(&input);
            break;
        case 'T':
            record<Lsp::DidChangeTextDocumentParams>(&input);
            break;
        }
    }
}
