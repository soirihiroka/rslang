// Paired documentation markup at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-diagnostic-sink.h"
#include "compiler-core/slang-doc-extractor.h"

#include <iostream>
#include <string>
void writeHex(Slang::UnownedStringSlice bytes);

void writeDocCases()
{
    using namespace Slang;
    using D = DocMarkupExtractor;
    SourceManager manager;
    manager.initialize(nullptr, nullptr);
    SourceView* views[3];
    auto readFile = [&]()
    {
        size_t length;
        std::cin >> length;
        std::cin.get();
        std::string text(length, '\0');
        std::cin.read(text.data(), length);
        return manager.createSourceFileWithString(
            PathInfo::makeUnknown(),
            String(UnownedStringSlice(text.data(), length)));
    };
    auto* first = readFile();
    auto* second = readFile();
    views[0] = manager.createSourceView(first, nullptr, SourceLoc());
    views[1] = manager.createSourceView(second, nullptr, SourceLoc());
    views[2] = manager.createSourceView(first, nullptr, SourceLoc());
    int view, style;
    uint32_t offset;
    List<D::SearchItemInput> inputs;
    while (std::cin >> view >> offset >> style)
    {
        SourceLoc loc =
            view < 0 ? SourceLoc() : views[view]->getRange().getSourceLocFromOffset(offset);
        inputs.add(D::SearchItemInput{loc, D::SearchStyle(style)});
    }
    for (bool ordinary : {false, true})
    {
        DiagnosticSink sink(&manager, nullptr);
        sink.setFlags(0);
        List<SourceView*> outputViews;
        List<D::SearchItemOutput> results;
        D extractor;
        extractor.setSearchInOrdinaryComments(ordinary);
        auto status = extractor.extract(
            inputs.getBuffer(),
            inputs.getCount(),
            &manager,
            &sink,
            outputViews,
            results);
        std::cout << status << ' ' << sink.getErrorCount() << ' ';
        writeHex(sink.outputBuffer.getUnownedSlice());
        std::cout << '\n';
        for (auto* v : outputViews)
            std::cout << v->getRange().begin.getRaw() << ' ';
        std::cout << '\n';
        for (const auto& row : results)
        {
            std::cout << row.viewIndex << ' ' << row.inputIndex << ' ' << int(row.visibilty) << ' ';
            writeHex(row.text.getUnownedSlice());
            std::cout << '\n';
        }
    }
}
