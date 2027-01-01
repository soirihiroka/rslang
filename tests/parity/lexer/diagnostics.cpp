#include "compiler-core/slang-core-diagnostics.h"
#include "compiler-core/slang-lexer.h"
#include "compiler-core/slang-rich-diagnostics-render.h"
#include "core/slang-blob.h"
#include "core/slang-exception.h"
#include "core/slang-signal.h"

#include <iostream>
#include <limits>
#include <string>
#include <string_view>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

void row(std::string_view label, const UnownedStringSlice& bytes)
{
    std::cout << label << '\t';
    writeHex(bytes);
    std::cout << '\n';
}

void sinkRow(std::string_view label, DiagnosticSink& sink)
{
    std::cout << sink.getErrorCount() << '\t';
    row(label, sink.outputBuffer.getUnownedSlice());
}

void blobRow(std::string_view label, ISlangBlob* blob)
{
    row(label, UnownedStringSlice((const char*)blob->getBufferPointer(), blob->getBufferSize()));
}

struct Tracker : SourceWarningStateTrackerBase
{
    int consumed = 0;

    Severity consumeWarningSeverity(SourceLoc, int id, Severity severity) override
    {
        ++consumed;
        return id == 42 ? Severity::Disable : severity;
    }
};

struct StructuredSink : DiagnosticSink
{
    using DiagnosticSink::DiagnosticSink;
    using DiagnosticSink::diagnoseRichImpl;
};

void catalogCases()
{
    auto lookup = getCoreDiagnosticsLookup();
    for (auto* entry : lookup->getDiagnostics())
    {
        std::cout << entry->id << '\t' << int(entry->severity) << '\t' << int(entry->level) << '\t'
                  << entry->name << '\t';
        row("catalog", UnownedStringSlice(entry->messageFormat));
    }

    const auto check = [&](const DiagnosticInfo* info)
    {
        std::cout << (info ? info->name : "-") << '\n';
    };
    for (auto* query : {"illegalCharacterPrint", "IllegalCharacterHex", "INVALID_UTF8_BYTE_SEQUENCE",
                        "invalid-string-escape", "oUt_of_range_code_unit", "notKnown", "_ignored"})
        check(lookup->findDiagnosticByName(UnownedStringSlice(query)));
    check(lookup->getDiagnosticById(10000));
    check(lookup->getDiagnosticById(-1));

    DiagnosticsLookup aliases;
    aliases.add(lookup->getDiagnosticById(10000));
    aliases.addAlias("badChar", "illegalCharacterPrint");
    check(aliases.findDiagnosticByName(UnownedStringSlice("BAD_CHAR")));
    check(aliases.findDiagnosticByExactName(UnownedStringSlice("BAD_CHAR")));
}
}

void writeDiagnosticCases()
{
    using namespace Slang;
    catalogCases();
    using Flag = DiagnosticSink::Flag;
    using LocLexer = Lexer;
    constexpr std::string_view content = "#line\r\n\tint \xe7\x95\x8c" "e\xcc\x81 tokenName tail;   \r\n\t\t\n  other;\n";
    SourceManager manager;
    manager.initialize(nullptr, nullptr);
    auto file = manager.createSourceFileWithString(
        PathInfo::makeFromString("original.slang"),
        String(UnownedStringSlice(content.data(), content.size())));
    auto* view = manager.createSourceView(file, nullptr, SourceLoc());
    auto start = view->getRange().begin;
    view->addLineDirective(start, String("mapped.slang"), 40);
    const auto token = start + content.find("tokenName");
    const auto wide = start + content.find("\xe7\x95\x8c");
    const auto tail = start + content.find("tail");
    const auto other = start + content.find("other");
    const auto blank = start + content.find("\t\t");
    const DiagnosticInfo old{42, Severity::Warning, "exampleWarning", "amount $$ $1 $0", WarningLevel::All};
    const DiagnosticInfo plain{43, Severity::Note, "exampleNote", "$0"};

    DiagnosticSink legacy(&manager, LocLexer::sourceLocationLexer);
    legacy.setFlag(Flag::LanguageServer);
    legacy.setFlag(Flag::VerbosePath);
    legacy.setSourceLineMaxLength(17);
    std::cout << legacy.diagnose(token, old, "bytes", 5) << '\n';
    legacy.overrideDiagnosticSeverity(42, Severity::Warning, &old);
    std::cout << legacy.diagnose(token, old, "bytes", 5) << '\n';
    legacy.diagnoseWithoutSourceView(token, plain, "note without caret");
    sinkRow("legacy", legacy);

    auto* tracker = new Tracker;
    legacy.setSourceWarningStateTracker(tracker);
    legacy.setSeverityOverrides({});
    std::cout << legacy.diagnose(token, old, "bytes", 5) << '\t' << tracker->consumed << '\n';
    legacy.overrideDiagnosticSeverity(42, Severity::Warning, &old);
    legacy.setFlag(Flag::TreatWarningsAsErrors);
    std::cout << legacy.diagnose(token, old, "bytes", 5) << '\t' << tracker->consumed << '\n';
    sinkRow("warning", legacy);

    GenericDiagnostic diagnostic{};
    diagnostic.code = 42;
    diagnostic.severity = Severity::Warning;
    diagnostic.message = "first line\r\nsecond line\n";
    diagnostic.primarySpan = {SourceRange(token), "primary label\ncontinued"};
    diagnostic.secondarySpans.add({SourceRange(wide, wide + 6), "wide and combining"});
    diagnostic.secondarySpans.add({SourceRange(tail, tail + 4), "tail"});
    diagnostic.secondarySpans.add({SourceRange(blank), "whitespace"});
    DiagnosticNote note{};
    note.message = "a note";
    note.span = {SourceRange(other, other + 5), "note label"};
    note.secondarySpans.add({SourceRange(wide, wide + 3), "nonadjacent"});
    diagnostic.notes.add(note);
    DiagnosticNote orphan{};
    orphan.message = "orphan";
    orphan.span.message = "no location";
    diagnostic.notes.add(orphan);

    for (auto options : {DiagnosticRenderOptions{}, DiagnosticRenderOptions{true, true},
                         DiagnosticRenderOptions{true, true, SLANG_DIAGNOSTIC_FORMAT_VISUAL_STUDIO}})
    {
        row("rich", renderDiagnostic(LocLexer::sourceLocationLexer, &manager, options, diagnostic).getUnownedSlice());
    }
    row("tsv", renderDiagnosticMachineReadable(LocLexer::sourceLocationLexer, &manager, diagnostic).getUnownedSlice());

    GenericDiagnostic unlocated{};
    unlocated.code = -1;
    unlocated.severity = Severity::Note;
    unlocated.primarySpan.message = "label without source";
    row("unlocated", renderDiagnostic(nullptr, nullptr,
        {true, true, SLANG_DIAGNOSTIC_FORMAT_VISUAL_STUDIO}, unlocated).getUnownedSlice());

    auto* pasteFile = manager.createSourceFileWithString(PathInfo::makeTokenPaste(), "pastedName");
    auto* pasteView = manager.createSourceView(pasteFile, nullptr, token);
    DiagnosticSink paste(&manager, LocLexer::sourceLocationLexer);
    paste.diagnose(pasteView->getRange().begin, plain, "paste");
    sinkRow("paste", paste);

    SourceManager separate;
    separate.initialize(nullptr, nullptr);
    DiagnosticSink parent(&separate, LocLexer::sourceLocationLexer);
    parent.setDiagnosticFormat(SLANG_DIAGNOSTIC_FORMAT_VISUAL_STUDIO);
    parent.overrideDiagnosticSeverity(42, Severity::Error, &old);
    StructuredSink child(&manager, LocLexer::sourceLocationLexer);
    child.setFlag(Flag::MachineReadableDiagnostics);
    child.setParentSink(&parent);
    child.overrideDiagnosticSeverity(42, Severity::Warning, &old);
    child.diagnoseRichImpl(diagnostic, &old);
    sinkRow("child", child);
    sinkRow("parent", parent);
    child.reset();
    Slang::ComPtr<ISlangBlob> blob = StringBlob::create(String("prior"));
    auto* existing = blob.get();
    child.getBlobIfNeeded(&existing);
    blobRow("preserved", existing);
    child.getBlobIfNeeded(nullptr);

    DiagnosticSinkWriter writer(&parent);
    child.writer = &writer;
    child.setParentSink(nullptr);
    child.diagnoseRaw(Severity::Error, toSlice("raw\0error"));
    child.writer = nullptr;
    blob.setNull();
    child.getBlobIfNeeded(blob.writeRef());
    blobRow("empty error blob", blob);
    sinkRow("forwarded writer", parent);

    DiagnosticSink numbers;
    constexpr double nan = std::numeric_limits<double>::quiet_NaN();
    constexpr double inf = std::numeric_limits<double>::infinity();
    for (double value : {0.0, -0.0, 1.234565, 1.234575, 0.00009999995, 999999.5,
                         -1.23456789e-179, std::numeric_limits<double>::denorm_min(),
                         std::numeric_limits<double>::max(), inf, -inf, nan, -nan})
        numbers.diagnose(SourceLoc(), plain, value);
    sinkRow("numeric", numbers);

    std::string octals;
    for (int i = 0; i < 110; ++i)
        octals += "012 ";
    auto* octalFile = manager.createSourceFileWithString(
        PathInfo::makeFromString("octals"), String(octals.c_str()));
    auto* octalView = manager.createSourceView(octalFile, nullptr, SourceLoc());
    DiagnosticSink capped;
    capped.setFlag(Flag::TreatWarningsAsErrors);
    Lexer scanner{};
    NamePool names;
    MemoryArena arena(4096);
    scanner.initialize(octalView, &capped, &names, &arena);
    scanner.lexAllTokens();
    sinkRow("lexical cap", capped);

    DiagnosticSink fatalSink;
    const auto abort = [&](auto emit)
    {
        try
        {
            emit();
            std::cout << "missing abort\n";
        }
        catch (const AbortCompilationException& exception)
        {
            row("abort", exception.Message.getUnownedSlice());
            outputExceptionDiagnostic(exception, fatalSink, nullptr);
        }
    };
    const DiagnosticInfo fatal{58, Severity::Fatal, "fatalExample", "bad $0"};
    abort([&] { fatalSink.diagnose(SourceLoc(), fatal, toSlice("formatted\0tail")); });
    abort([&] { fatalSink.diagnoseRaw(Severity::Internal, "raw cause"); });
    fatalSink.setDiagnosticFormat(SLANG_DIAGNOSTIC_FORMAT_VISUAL_STUDIO);
    abort([&] { fatalSink.diagnose(SourceLoc(), fatal, "visual studio"); });
    sinkRow("all aborts", fatalSink);
}

void writeSignalCases()
{
    using namespace Slang;
    auto emit = [](const char* kind, const char* message)
    {
        std::cout << kind << '\t';
        writeHex(UnownedStringSlice(message));
        std::cout << '\t';
        writeHex(UnownedStringSlice(getLastSignalMessage()));
        std::cout << '\n';
    };
    auto run = [&](auto f)
    {
        try
        {
            f();
            emit("return", "");
        }
        catch (const InternalError& e)
        {
            emit("internal", e.Message.getBuffer());
        }
        catch (const InvalidOperationException& e)
        {
            emit("invalid", e.Message.getBuffer());
        }
        catch (const AbortCompilationException& e)
        {
            emit("abort", e.Message.getBuffer());
        }
    };
    emit("start", "");
    for (auto type :
         {SignalType::Unexpected,
          SignalType::Unimplemented,
          SignalType::AssertFailure,
          SignalType::Unreachable,
          SignalType::InvalidOperation,
          SignalType::AbortCompilation,
          SignalType(1234)})
    {
        run([&] { handleSignal(type, nullptr); });
        run([&] { handleSignal(type, ""); });
        run([&] { handleSignal(type, "text\xff\0tail"); });
    }
    run([&] { handleAssert("guard", "a\\b/c\\source.cpp", 45, false); });
    run([&] { handleAssert("guard", "a\\b/c\\source.cpp", -25, true); });
    run([&] { handleAssert(nullptr, nullptr, 0, true); });
    std::string longMessage(1200, 'M');
    run([&] { handleAssert(longMessage.c_str(), "source.cpp", 123, true); });
    std::string longPath(1030, 'x');
    run([&] { handleAssert("guard", longPath.c_str(), 7, true); });
    DiagnosticSink sink;
    run([&] { sink.diagnoseRaw(Severity::Fatal, "raw cause"); });
}
