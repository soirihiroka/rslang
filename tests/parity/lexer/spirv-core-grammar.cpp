#include "compiler-core/slang-diagnostic-sink.h"
#include "compiler-core/slang-source-loc.h"
#include "compiler-core/slang-spirv-core-grammar.h"
#include "core/slang-exception.h"

#include <iostream>
#include <iterator>
#include <string>
#include <string_view>

using namespace Slang;

static std::string_view text(UnownedStringSlice name)
{
    return name.getLength() ? std::string_view(name.begin(), size_t(name.getLength()))
                            : std::string_view();
}

static void emitTables(const SPIRVCoreGrammarInfo& keys, const SPIRVCoreGrammarInfo& values)
{
    for (const auto& [key, _] : keys.opcodes.dict)
        std::cout << "opcode\t" << text(key) << '\t' << values.opcodes.lookup(key).value() << '\n';
    for (const auto& [key, _] : keys.capabilities.dict)
        std::cout << "cap\t" << text(key) << '\t' << values.capabilities.lookup(key).value()
                  << '\n';
    for (const auto& [key, _] : keys.allEnumsWithTypePrefix.dict)
        std::cout << "prefix\t" << text(key) << '\t'
                  << values.allEnumsWithTypePrefix.lookup(key).value() << '\n';
    for (const auto& [key, _] : keys.allEnums.dict)
        std::cout << "enum\t" << int(key.kind.index) << '\t' << text(key.name) << '\t'
                  << values.allEnums.lookup(key).value() << '\n';
    for (const auto& [key, _] : keys.allEnumNames.dict)
        std::cout << "enumName\t" << int(key.kind.index) << '\t' << key.value << '\t'
                  << text(values.allEnumNames.lookup(key).value()) << '\n';
    for (const auto& [key, _] : keys.opInfos.dict)
    {
        const auto value = values.opInfos.lookup(key).value();
        std::cout << "info\t" << key << '\t' << value.class_ << '\t' << int(value.resultTypeIndex)
                  << '\t' << int(value.resultIdIndex) << '\t' << value.minOperandCount << '\t'
                  << value.maxOperandCount;
        for (size_t i = 0; i < value.numOperandTypes; ++i)
            std::cout << '\t' << int(value.operandTypes[i].index);
        std::cout << '\n';
    }
    for (const auto& [key, _] : keys.opNames.dict)
        std::cout << "opName\t" << key << '\t' << text(values.opNames.lookup(key).value()) << '\n';
    for (const auto& [key, _] : keys.operandKinds.dict)
        std::cout << "kind\t" << text(key) << '\t'
                  << int(values.operandKinds.lookup(key).value().index) << '\n';
    for (const auto& [key, _] : keys.operandKindNames.dict)
        std::cout << "kindName\t" << int(key.index) << '\t'
                  << text(values.operandKindNames.lookup(key).value()) << '\n';
    for (const auto& [key, _] : keys.operandKindUnderneathIds.dict)
        std::cout << "underlying\t" << int(key.index) << '\t'
                  << int(values.operandKindUnderneathIds.lookup(key).value().index) << '\n';
}

int main(int argc, char* argv[])
{
    if (argc > 2 || (argc == 2 && std::string_view(argv[1]) != "--embedded"))
        return 2;

    const std::string contents(
        std::istreambuf_iterator<char>(std::cin),
        std::istreambuf_iterator<char>{});
    SourceManager sources;
    sources.initialize(nullptr, nullptr);
    DiagnosticSink sink(&sources, nullptr);
    auto* file = sources.createSourceFileWithString(
        PathInfo::makeFromString("grammar.json"),
        String(contents.data(), contents.data() + contents.size()));
    auto* view = sources.createSourceView(file, nullptr, SourceLoc());
    RefPtr<SPIRVCoreGrammarInfo> grammar;
    try
    {
        grammar = SPIRVCoreGrammarInfo::loadFromJSON(*view, sink);
    }
    catch (const InternalError& error)
    {
        std::cerr << text(error.Message.getUnownedSlice()) << '\n';
        return 6;
    }
    std::cout << "load\t" << (grammar != nullptr) << '\t' << sink.getErrorCount() << '\n';
    std::cerr << text(sink.outputBuffer.getUnownedSlice());

    if (!grammar)
        return 0;
    if (argc == 1)
    {
        emitTables(*grammar, *grammar);
        return 0;
    }

    const auto embedded = SPIRVCoreGrammarInfo::getEmbeddedVersion();
    if (!embedded)
        return 3;
    emitTables(*grammar, *embedded);
    if (embedded->opcodes.lookup(toSlice("OpNonexistent")) ||
        embedded->opInfos.lookup(SpvOp(0x7fffffff)) ||
        embedded->operandKinds.lookup(toSlice("Nonexistent")) ||
        embedded->allEnums.lookup({{255}, toSlice("Nonexistent")}))
        return 4;
    SPIRVCoreGrammarInfo::freeEmbeddedGrammerInfo();
    return !SPIRVCoreGrammarInfo::getEmbeddedVersion() &&
                   embedded->opcodes.lookup(toSlice("OpNop")) == SpvOpNop
               ? 0
               : 5;
}
