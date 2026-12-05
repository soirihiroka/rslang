#include "compiler-core/slang-json-native.h"
#include "compiler-core/slang-json-source-map-util.h"

#include <iostream>
#include <string>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

void printDiagnostics(DiagnosticSink& sink)
{
    std::cout << "diagnostics\t" << sink.getErrorCount() << '\t';
    writeHex(sink.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}

void printValue(JSONContainer* container, const JSONValue& value)
{
    for (const auto style : {JSONWriter::IndentationStyle::Allman, JSONWriter::IndentationStyle::KNR})
    {
        JSONWriter writer(style, 7);
        container->traverseRecursively(value, &writer);
        std::cout << "json\t";
        writeHex(writer.getBuilder().getUnownedSlice());
        std::cout << '\n';
    }
}

void printMapping(const SourceMap& map)
{
    std::cout << "map\t";
    writeHex(map.m_file.getUnownedSlice());
    std::cout << '\t';
    writeHex(map.m_sourceRoot.getUnownedSlice());
    std::cout << '\n';
    for (const auto* handles : {&map.m_sources, &map.m_sourcesContent, &map.m_names})
    {
        std::cout << handles->getCount();
        for (const auto handle : *handles)
        {
            std::cout << '\t';
            if (handle == StringSlicePool::kNullHandle)
                std::cout << '-';
            else
                writeHex(map.m_slicePool.getSlice(handle));
        }
        std::cout << '\n';
    }
    std::cout << "starts";
    for (const Index start : map.m_lineStarts)
        std::cout << '\t' << start;
    std::cout << '\n';
    for (const auto& entry : map.m_lineEntries)
        std::cout << "entry\t" << entry.generatedColumn << '\t' << entry.sourceFileIndex
                  << '\t' << entry.sourceLine << '\t' << entry.sourceColumn
                  << '\t' << entry.nameIndex << '\n';
}

struct Base
{
    int32_t first = -8;

    static const StructRttiInfo g_rttiInfo;
};

const StructRttiInfo Base::g_rttiInfo = []
{
    Base object;
    StructRttiBuilder builder(&object, "Base", nullptr);
    builder.addField("first", &object.first);
    return builder.make();
}();

struct Child
{
    int32_t value = 7;

    static const StructRttiInfo g_rttiInfo;
};

const StructRttiInfo Child::g_rttiInfo = []
{
    Child object;
    StructRttiBuilder builder(&object, "Child", nullptr);
    builder.addField("value", &object.value, StructRttiInfo::Flag::Optional);
    return builder.make();
}();

struct Record : Base
{
    String field;
    JSONOptional<int32_t> maybe;
    int32_t one = 1;
    List<int32_t> values;
    int32_t fixed[2] = {-2, -3};
    JSONValue raw;
    Child direct;
    List<Child> children;

    static const StructRttiInfo g_rttiInfo;
};

const StructRttiInfo Record::g_rttiInfo = []
{
    Record object;
    StructRttiBuilder builder(&object, "Record", &Base::g_rttiInfo);
    builder.addField("field", &object.field);
    builder.addField("maybe", &object.maybe, StructRttiInfo::Flag::Optional);
    builder.addField("one", &object.one,
        combine(StructRttiInfo::Flag::Optional, RttiDefaultValue::One));
    builder.addField("values", &object.values);
    builder.addField("fixed", &object.fixed);
    builder.addField("raw", &object.raw);
    builder.addField("direct", &object.direct, StructRttiInfo::Flag::Optional);
    builder.addField("children", &object.children, StructRttiInfo::Flag::Optional);
    return builder.make();
}();
}

void writeJsonCases()
{
    using namespace Slang;
    char mode;
    std::string encoded;
    while (std::cin >> mode >> encoded)
    {
        std::string input;
        if (encoded != "-")
        {
            for (size_t i = 0; i < encoded.size(); i += 2)
                input.push_back(char(std::stoul(encoded.substr(i, 2), nullptr, 16)));
        }
        const String source(UnownedStringSlice(input.data(), input.size()));
        SourceManager manager;
        manager.initialize(nullptr, nullptr);
        DiagnosticSink sink(&manager, nullptr);
        sink.setFlags(0);
        RefPtr<JSONContainer> container(new JSONContainer(&manager));
        auto* file = manager.createSourceFileWithString(PathInfo::makeUnknown(), source);
        auto* view = manager.createSourceView(file, nullptr, SourceLoc());
        JSONLexer lexer;
        lexer.init(view, &sink);

        if (mode == 'l')
        {
            for (;;)
            {
                const auto token = lexer.peekToken();
                std::cout << int(token.type) << '\t' << token.loc.getRaw() << '\t'
                          << token.length << '\t';
                writeHex(lexer.peekLexeme());
                std::cout << '\n';
                if (token.type == JSONTokenType::Invalid || token.type == JSONTokenType::EndOfFile)
                    break;
                lexer.advance();
            }
        }
        else
        {
            JSONBuilder builder(container, mode == 'v' ? JSONBuilder::Flag::ConvertLexemes : 0);
            JSONParser parser;
            auto status = parser.parse(&lexer, view, &builder, &sink);
            const auto& root = builder.getRootValue();
            std::cout << "parse\t" << status << '\n';
            if (SLANG_SUCCEEDED(status))
            {
                if (mode == 'm')
                {
                    SourceMap map;
                    status = JSONSourceMapUtil::decode(container, root, &sink, map);
                    std::cout << "decode\t" << status << '\n';
                    if (SLANG_SUCCEEDED(status))
                    {
                        printMapping(map);
                        JSONValue result;
                        const auto write = JSONSourceMapUtil::encode(map, container, &sink, result);
                        std::cout << "encode\t" << write << '\n';
                        if (SLANG_SUCCEEDED(write))
                            printValue(container, result);
                    }
                }
                else if (mode == 'n' || mode == 'a')
                {
                    auto types = JSONNativeUtil::getTypeFuncsMap();
                    JSONToNativeConverter reader(container, &types, &sink);
                    NativeToJSONConverter writer(container, &types, &sink);
                    Record record;
                    record.maybe = int32_t(17);
                    record.values.add(42);
                    status = mode == 'n' ? reader.convert(root, &record)
                                         : reader.convertArrayToStruct(root, &record);
                    std::cout << "convert\t" << status << '\n';
                    if (SLANG_SUCCEEDED(status))
                    {
                        JSONValue object, array;
                        const auto objectStatus = writer.convert(&record, object);
                        const auto arrayStatus = writer.convertStructToArray(&record, array);
                        std::cout << "convert-back\t" << objectStatus << '\t' << arrayStatus << '\n';
                        if (SLANG_SUCCEEDED(objectStatus))
                            printValue(container, object);
                        if (SLANG_SUCCEEDED(arrayStatus))
                            printValue(container, array);
                    }
                }
                else
                    printValue(container, root);
            }
        }
        printDiagnostics(sink);
    }
}
