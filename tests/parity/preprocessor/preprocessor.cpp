#include "core/slang-file-system.h"
#include "slang/preprocessor/slang-preprocessor.cpp"

#include <filesystem>
#include <iomanip>
#include <iostream>

namespace
{
using namespace Slang;

void hex(UnownedStringSlice bytes)
{
    for (const auto byte : bytes)
        std::cout << std::hex << std::setw(2) << std::setfill('0') << unsigned((unsigned char)byte);
    std::cout << std::dec;
}

struct Handler : PreprocessorHandler
{
    void handleFileDependency(SourceFile* file) override
    {
        std::cout << "dependency\t";
        hex(file->getPathInfo().foundPath.getUnownedSlice());
        std::cout << '\n';
    }

    void handleEndOfTranslationUnit(Preprocessor* preprocessor) override
    {
        String value;
        SourceLoc loc;
        if (SLANG_SUCCEEDED(findMacroValue(preprocessor, "INSPECT", value, loc)))
        {
            std::cout << "macro\t" << loc.getRaw() << '\t';
            hex(value.getUnownedSlice());
            std::cout << '\n';
        }
    }
};
}

int main(int argc, char** argv)
{
    using namespace Slang;
    if (argc < 2)
        return 2;
    auto fs = OSFileSystem::getExtSingleton();
    SourceManager manager;
    manager.initialize(nullptr, fs);
    DiagnosticSink sink(&manager, Lexer::sourceLocationLexer);
    sink.setFlag(DiagnosticSink::Flag::MachineReadableDiagnostics);
    sink.setSourceWarningStateTracker(new preprocessor::WarningStateTracker(&manager));
    NamePool names;
    Dictionary<String, String> defines;
    defines.add("FROM_COMMAND_LINE", "312");
    SearchDirectoryList paths;
    const auto parent = std::filesystem::path(argv[1]).parent_path().string();
    paths.searchDirectories.add(SearchDirectory(parent.c_str()));
    IncludeSystem includes(&paths, fs, &manager);
    Handler handler;
    PreprocessorContentAssistInfo assist;

    PreprocessorDesc description;
    description.sink = &sink;
    description.namePool = &names;
    description.fileSystem = fs;
    description.sourceManager = &manager;
    description.includeSystem = &includes;
    description.defines = &defines;
    description.handler = &handler;
    description.contentAssistInfo = &assist;

    for (int i = 1; i < argc; ++i)
    {
        PathInfo path;
        SourceFile* file = nullptr;
        ComPtr<ISlangBlob> blob;
        if (SLANG_FAILED(includes.findFile(argv[i], "", path)) ||
            SLANG_FAILED(includes.loadFile(path, blob, file)))
            return 3;
        SourceLanguageDirective language;
        SlangLanguageVersion version = SLANG_LANGUAGE_VERSION_LEGACY;
        const auto tokens = preprocessSource(file, description, language, version);
        std::cout << "language\t" << int(language.language) << '\t' << language.location.getRaw()
                  << '\t' << int(language.slangLanguageVersion) << '\t' << int(version) << '\n';
        for (const auto& token : tokens.m_tokens)
        {
            const auto loc = token.loc;
            const auto human = manager.getHumaneLoc(loc);
            std::cout << "token\t" << int(token.type) << '\t' << int(token.flags) << '\t'
                      << loc.getRaw() << '\t' << manager.getAbsoluteLocation(loc) << '\t'
                      << human.line << '\t' << human.column << '\t';
            hex(human.pathInfo.getName().getUnownedSlice());
            std::cout << '\t';
            hex(token.getContent());
            std::cout << '\n';
        }
    }

    for (const auto& def : assist.macroDefinitions)
    {
        std::cout << "definition\t" << def.loc.getRaw() << '\t';
        hex(def.name->text.getUnownedSlice());
        for (const auto& param : def.params)
        {
            std::cout << '\t' << param.isVariadic << '\t';
            hex(param.name->text.getUnownedSlice());
        }
        std::cout << '\n';
        for (const auto& token : def.tokenList)
        {
            std::cout << "definition-token\t" << int(token.type) << '\t' << int(token.flags)
                      << '\t' << token.loc.getRaw() << '\t';
            hex(token.getContent());
            std::cout << '\n';
        }
    }
    for (const auto& invocation : assist.macroInvocations)
    {
        std::cout << "invocation\t" << invocation.loc.getRaw() << '\t';
        hex(invocation.name->text.getUnownedSlice());
        std::cout << '\n';
    }
    for (const auto& include : assist.fileIncludes)
    {
        std::cout << "include\t" << include.loc.getRaw() << '\t' << include.length << '\t';
        hex(include.path.getUnownedSlice());
        std::cout << '\n';
    }
    std::cout << "diagnostics\t" << sink.getErrorCount() << '\t';
    hex(sink.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}
