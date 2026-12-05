#include "compiler-core/slang-perfect-hash-codegen.h"
#include "core/slang-text-io.h"

#include <iostream>
#include <limits>
#include <string>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

String readBytes()
{
    std::string text, hex;
    std::cin >> hex;
    if (hex != "-")
    {
        for (size_t i = 0; i < hex.size(); i += 2)
            text.push_back(char(std::stoi(hex.substr(i, 2), nullptr, 16)));
    }
    return String(UnownedStringSlice(text.data(), text.size()));
}

List<String> readList()
{
    size_t count;
    std::cin >> count;
    List<String> list;
    for (size_t i = 0; i < count; ++i)
        list.add(readBytes());
    return list;
}

void printHash()
{
    const auto words = readList();
    const auto valueType = readBytes();
    const auto functionName = readBytes();
    HashParams params;
    params.saltTable.add(7);
    params.destTable.add(String("previous"));
    const auto result = minimalPerfectHash(words, params);
    std::cout << int(result) << ' ';
    for (auto salt : params.saltTable)
        std::cout << salt << ',';
    std::cout << '|';
    for (auto& word : params.destTable)
    {
        writeHex(word.getUnownedSlice());
        std::cout << ',';
    }
    std::cout << '|';
    if (result == HashFindResult::Success)
    {
        List<String> values;
        for (Index i = 0; i < params.destTable.getCount(); ++i)
            values.add(String("Tag::") + params.destTable[i]);
        writeHex(perfectHashToEmbeddableCpp(
            params, valueType.getUnownedSlice(), functionName.getUnownedSlice(), values).getUnownedSlice());
    }
    std::cout << '\n';
}

void printRead()
{
    int code;
    std::cin >> code;
    const auto input = readBytes();
    RefPtr<OwnedMemoryStream> stream = new OwnedMemoryStream(FileAccess::Read);
    stream->setContent(input.getBuffer(), input.getLength());
    StreamReader reader;
    const auto encoding = code < 0 ? nullptr : CharEncoding::getEncoding(CharEncodeType(code));
    if (SLANG_FAILED(reader.init(stream, encoding)))
    {
        std::cout << "error\n";
        return;
    }
    std::cout << reader.isEnd() << ' ' << (int)(unsigned char)reader.peek() << ' ';
    String output;
    reader.readToEnd(output);
    writeHex(output.getUnownedSlice());
    std::cout << ' ' << reader.isEnd() << '\n';
}

void printWrite()
{
    int code;
    bool numeric;
    std::cin >> code >> numeric;
    const auto inputs = readList();
    RefPtr<OwnedMemoryStream> stream = new OwnedMemoryStream(FileAccess::Write);
    StreamWriter writer;
    if (SLANG_FAILED(writer.init(stream, CharEncoding::getEncoding(CharEncodeType(code)))))
    {
        std::cout << "error\n";
        return;
    }
    for (auto& input : inputs)
    {
        if (SLANG_FAILED(writer.write(input)))
        {
            std::cout << "error\n";
            return;
        }
    }
    if (numeric)
        writer << std::numeric_limits<int>::min() << _EndLine() << 0.123456789f << ","
               << 1.234567890123;
    const auto bytes = stream->getContents();
    writeHex(UnownedStringSlice((const char*)bytes.getBuffer(), bytes.getCount()));
    std::cout << '\n';
}

void printCodegen()
{
    const auto path = readBytes();
    const auto enumName = readBytes();
    const auto prefix = readBytes();
    const auto header = readBytes();
    const auto words = readList();
    DiagnosticSink sink;
    sink.setFlags(0);
    auto status = writePerfectHashLookupCppFile(path, words, enumName, prefix, header, &sink);
    std::cout << SLANG_SUCCEEDED(status) << ' ' << sink.getErrorCount() << ' ';
    writeHex(sink.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}
}

int printPerfectHashCases()
{
    for (char command; std::cin >> command;)
    {
        switch (command)
        {
        case 'H':
            printHash();
            break;
        case 'R':
            printRead();
            break;
        case 'W':
            printWrite();
            break;
        case 'C':
            printCodegen();
            break;
        default:
            return 2;
        }
        if (!std::cin)
            return 2;
    }
    return 0;
}
