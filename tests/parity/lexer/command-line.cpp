#include "compiler-core/slang-command-line-args.h"
#include "compiler-core/slang-core-diagnostics.h"
#include "core/slang-command-line.h"
#include "core/slang-exception.h"

#include <iostream>
#include <string>
#include <vector>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

std::string readBytes()
{
    std::string bytes, hex;
    std::cin >> hex;
    if (hex != "-")
    {
        for (size_t i = 0; i < hex.size(); i += 2)
            bytes.push_back(char(std::stoi(hex.substr(i, 2), nullptr, 16)));
    }
    return bytes;
}

String asString(const std::string& bytes)
{
    return String(UnownedStringSlice(bytes.data(), bytes.size()));
}

std::vector<std::string> readArgs()
{
    size_t count;
    std::cin >> count;
    std::vector<std::string> args;
    args.reserve(count);
    for (size_t i = 0; i < count; ++i)
        args.push_back(readBytes());
    return args;
}

std::vector<const char*> cArgs(const std::vector<std::string>& args)
{
    std::vector<const char*> pointers;
    pointers.reserve(args.size());
    for (auto& arg : args)
        pointers.push_back(arg.c_str());
    return pointers;
}

void printArg(const CommandLineArg& arg)
{
    std::cout << arg.loc.getRaw() << ':';
    writeHex(arg.value.getUnownedSlice());
}

void printArgs(CommandLineArgs& args)
{
    std::cout << args.getArgCount();
    for (auto& arg : args)
    {
        std::cout << ' ';
        printArg(arg);
    }
    std::cout << '|';
    writeHex(args.serialize().getUnownedSlice());
    std::cout << '\n';
}

void printView(SourceView* view)
{
    const auto range = view->getRange();
    std::cout << range.begin.getRaw() << ' ' << range.end.getRaw() << ' ';
    writeHex(view->getContent());
    std::cout << '\n';
}

void printSink(DiagnosticSink& sink)
{
    std::cout << sink.getErrorCount() << ' ';
    writeHex(sink.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}

void printCommand()
{
    unsigned mode;
    std::cin >> mode;
    const auto first = asString(readBytes());
    const auto second = asString(readBytes());
    const auto args = readArgs();
    CommandLine command;
    if (mode == 1)
        command.setExecutableLocation(ExecutableLocation(first));
    else if (mode == 2)
        command.setExecutableLocation(ExecutableLocation(first, second));
    else if (mode == 3)
        command.m_executableLocation.setPath(first);
    else if (mode == 4)
        command.m_executableLocation.setName(first);

    for (auto& arg : args)
        command.addArg(asString(arg));
    command.addArgIfNotFound(first);
    const auto findFirst = command.findArgIndex(first.getUnownedSlice());
    const auto equal = ExecutableLocation(ExecutableLocation::Name, first) ==
                       ExecutableLocation(ExecutableLocation::Name, second);
    command.addPrefixPathArg("-I", second, ":tail");
    std::cout << int(command.m_executableLocation.m_type) << ' ' << command.getArgCount()
              << ' ' << findFirst << ' ' << equal << ' ';
    writeHex(command.m_executableLocation.m_pathOrName.getUnownedSlice());
    std::cout << ' ';
    writeHex(command.toStringArgs().getUnownedSlice());
    std::cout << ' ';
    writeHex(command.toString().getUnownedSlice());
    std::cout << '\n';
}

void printDownstream()
{
    uint32_t flags;
    bool fatal;
    std::cin >> flags >> fatal;
    const auto input = readArgs();
    const auto pointers = cArgs(input);
    RefPtr<CommandLineContext> context = new CommandLineContext;
    CommandLineArgs args(context);
    args.setArgs(pointers.data(), pointers.size());
    args.deserialize(asString(readBytes()));
    printView(context->getSourceManager()->getSourceViews().getLast());
    printArgs(args);

    DiagnosticSink sink(context->getSourceManager(), nullptr);
    sink.setFlags(0);
    DownstreamArgs downstream(context);
    if (fatal)
        sink.overrideDiagnosticSeverity(MiscDiagnostics::expectedArgumentForOption.id, Severity::Fatal);
    try
    {
        std::cout << SLANG_SUCCEEDED(downstream.stripDownstreamArgs(args, flags, &sink)) << '\n';
    }
    catch (const AbortCompilationException&)
    {
        std::cout << "abort\n";
    }
    printArgs(args);
    printSink(sink);
    for (auto& entry : downstream.m_entries)
    {
        writeHex(entry.name.getUnownedSlice());
        std::cout << ' ';
        printArgs(entry.args);
    }
}

void printDeserialize()
{
    const auto input = readArgs();
    const auto pointers = cArgs(input);
    const auto content = asString(readBytes());
    RefPtr<CommandLineContext> context = new CommandLineContext;
    CommandLineArgs args(context);
    args.setArgs(pointers.data(), pointers.size());
    args.deserialize(content);
    printArgs(args);
    const auto expected = readArgs();
    const auto expectedPointers = cArgs(expected);
    std::cout << args.hasArgs(expectedPointers.data(), expectedPointers.size()) << '\n';
}

void printReader()
{
    const auto input = readArgs();
    const auto pointers = cArgs(input);
    RefPtr<CommandLineContext> context = new CommandLineContext;
    CommandLineArgs args(context);
    args.setArgs(pointers.data(), pointers.size());
    DiagnosticSink sink(context->getSourceManager(), nullptr);
    sink.setFlags(0);
    CommandLineReader reader(&args, &sink);
    const auto first = reader.getArgAndAdvance();
    const auto second = reader.getValueAndAdvance();
    printArg(first);
    std::cout << ' ';
    writeHex(second.getUnownedSlice());
    std::cout << ' ' << reader.getIndex() << ' ' << reader.peekLoc().getRaw() << '\n';
    reader.removeArg();
    reader.setIndex(1);
    CommandLineArg last;
    std::cout << SLANG_SUCCEEDED(reader.expectArg(last)) << ' ';
    printArg(last);
    String value;
    std::cout << ' ' << SLANG_SUCCEEDED(reader.expectArg(value)) << ' ' << reader.atEnd()
              << ' ' << reader.peekLoc().getRaw() << '\n';
    printArgs(args);
    printSink(sink);
}
}

int printCommandLineCases()
{
    for (char command; std::cin >> command;)
    {
        switch (command)
        {
        case 'L':
            printCommand();
            break;
        case 'S':
            printDownstream();
            break;
        case 'D':
            printDeserialize();
            break;
        case 'R':
            printReader();
            break;
        default:
            return 2;
        }
        if (!std::cin)
            return 2;
    }
    return 0;
}
