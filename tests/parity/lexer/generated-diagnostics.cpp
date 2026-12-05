#include "compiler-core/slang-name.h"
#include "slang/slang-diagnostics.h"
#include "slang/slang-rich-diagnostics.h"

#include <algorithm>
#include <iostream>
#include <string_view>
#include <vector>

namespace
{
using namespace Slang;

void writeBytes(const UnownedStringSlice& bytes)
{
    constexpr char hex[] = "0123456789abcdef";
    for (unsigned char byte : bytes)
        std::cout << hex[byte >> 4] << hex[byte & 15];
}

void writeSpan(const DiagnosticSpan& span)
{
    std::cout << span.range.begin.getRaw() << '\t' << span.range.end.getRaw() << '\t';
    writeBytes(span.message.getUnownedSlice());
    std::cout << '\n';
}

void writeDiagnostic(const GenericDiagnostic& diagnostic)
{
    std::cout << diagnostic.code << '\t' << int(diagnostic.severity) << '\t';
    writeBytes(diagnostic.message.getUnownedSlice());
    std::cout << '\n';
    writeSpan(diagnostic.primarySpan);
    std::cout << diagnostic.secondarySpans.getCount() << '\t' << diagnostic.notes.getCount() << '\n';
    for (const auto& span : diagnostic.secondarySpans)
        writeSpan(span);
    for (const auto& note : diagnostic.notes)
    {
        writeBytes(note.message.getUnownedSlice());
        std::cout << '\n';
        writeSpan(note.span);
        std::cout << note.secondarySpans.getCount() << '\n';
        for (const auto& span : note.secondarySpans)
            writeSpan(span);
    }
}

void writeCatalog()
{
    const auto* lookup = getDiagnosticsLookup();
    for (const auto* info : lookup->getDiagnostics())
    {
        std::cout << info->id << '\t' << int(info->severity) << '\t' << int(info->level) << '\t';
        writeBytes(UnownedStringSlice(info->name));
        std::cout << '\t';
        writeBytes(UnownedStringSlice(info->messageFormat));
        std::cout << '\n';
    }
    for (auto query : {"OVERLAPPING_BINDINGS", "overlapping-bindings", "MacroRedefinition",
                       "invalid-UTF8-byte_sequence", "invalid-utf8-byte-sequence",
                       "_octal_literal", "includeFailed", "none-of-these"})
    {
        auto info = findDiagnosticByName(UnownedStringSlice(query));
        std::cout << (info ? info->name : "-") << '\n';
    }
    for (auto id : {-1, 99999, 10000, 10002, 15300, 39001, 876543})
    {
        auto info = lookup->getDiagnosticById(id);
        std::cout << (info ? info->name : "-") << '\n';
    }
}

void writeOverrides()
{
    DiagnosticSink target;
    DiagnosticSink output;
    const char* queries[] = {
        "overlapping-bindings", "0x9859", "39001", "999999", "0x100000001",
        "-0x80000000", "99999999999999999999", "+39001", "31111",
        "macro-redefinition", "10002,39001,", "10002,unknown,15400",
        "0x", "-0x", "-", "", ",39001", "10002,,15400", " 39001",
    };
    for (size_t i = 0; i < SLANG_COUNT_OF(queries); ++i)
    {
        const auto query = UnownedStringSlice(queries[i]);
        const auto severity = i == 2 ? Severity::Warning : Severity::Disable;
        const auto result = i >= 10
            ? overrideDiagnostics(&target, &output, query, Severity::Warning, severity)
            : overrideDiagnostic(&target, &output, query, Severity::Warning, severity);
        std::cout << result << '\t' << output.getErrorCount() << '\t';
        writeBytes(output.outputBuffer.getUnownedSlice());
        std::cout << '\n';
        output.reset();
    }
    auto result = overrideDiagnostic(&target, &output, toSlice("31111"), Severity::Disable, Severity::Fatal);
    std::cout << result << '\n';
    std::vector<std::pair<int, int>> entries;
    for (auto [id, severity] : target.getSeverityOverrides())
        entries.emplace_back(id, int(severity));
    std::sort(entries.begin(), entries.end());
    for (auto [id, severity] : entries)
        std::cout << id << '\t' << severity << '\n';

    DiagnosticSink shared;
    result = overrideDiagnostics(&shared, &shared, toSlice("10002,unknown,15400"), Severity::Warning, Severity::Disable);
    std::cout << result << '\t' << shared.getErrorCount() << '\t'
              << shared.getSeverityOverrides().containsKey(10002) << '\t'
              << shared.getSeverityOverrides().containsKey(15400) << '\t';
    writeBytes(shared.outputBuffer.getUnownedSlice());
    std::cout << '\n';
}
}

int runSpirvSnippetProbe(std::string_view mode);

int main(int argc, char* argv[])
{
    if (argc == 3 && std::string_view(argv[1]) == "spirv")
        return runSpirvSnippetProbe(argv[2]);
    if (argc != 1)
        return 2;

    using namespace Slang;
    using namespace Slang::Diagnostics;
    writeCatalog();
    writeOverrides();

    const auto location = SourceLoc::fromRaw(15);
    const auto related = SourceLoc::fromRaw(43);
    writeDiagnostic(IncludeFailed{.path = String(toSlice("path\0file")), .location = location}.toGenericDiagnostic());
    writeDiagnostic(UserDefinedWarning{.message = String(toSlice("one\r\ntwo")), .location = location}.toGenericDiagnostic());
    writeDiagnostic(InternalCompilerError{.location = location}.toGenericDiagnostic());
    writeDiagnostic(DirectiveAfterElse{
        .directive = "elif", .elseDirective = "else", .location = location, .elseLoc = related,
    }.toGenericDiagnostic());
    writeDiagnostic(DirectiveAfterElse{
        .directive = "elif", .elseDirective = "else", .location = location,
    }.toGenericDiagnostic());
    writeDiagnostic(ExpectedTokenInPreprocessorExpression{
        .expectedToken = "')'", .openingToken = "'('", .location = location, .openingLoc = related,
    }.toGenericDiagnostic());
    writeDiagnostic(ExpectedTokenInPreprocessorExpression{
        .expectedToken = "')'", .openingToken = "'('", .location = location,
    }.toGenericDiagnostic());

    NamePool names;
    auto* name = names.getName(toSlice("FROZEN"));
    writeDiagnostic(MacroRedefinition{.name = name, .location = location, .originalLocation = related}.toGenericDiagnostic());
    writeDiagnostic(MacroRedefinition{.location = location, .originalLocation = related}.toGenericDiagnostic());
}
