// Probe for slang-serialize-source-loc.cpp from Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-blob.h"
#include "slang/serialization/slang-serialize-source-loc.h"

#include <iostream>

using namespace Slang;

static SourceLoc at(SourceView* view, uint32_t offset)
{
    return SourceLoc::fromRaw(view->getRange().begin.getRaw() + offset);
}

static void printBytes(ISlangBlob* blob)
{
    constexpr char digits[] = "0123456789abcdef";
    const auto* data = static_cast<const uint8_t*>(blob->getBufferPointer());
    for (size_t i = 0; i < blob->getBufferSize(); ++i)
        std::cout << digits[data[i] >> 4] << digits[data[i] & 15];
}

static void printHumane(const HumaneSourceLoc& loc)
{
    std::cout << '\t' << loc.pathInfo.foundPath.getBuffer() << ':' << loc.line << ':' << loc.column;
}

int writeSourceLocations()
{
    SourceManager manager;
    manager.initialize(nullptr, nullptr);
    auto* primary = manager.createSourceFileWithString(
        PathInfo::makeFromString("first.slang"),
        "aa\nbb\ncc\ndd\nee\n");
    auto* secondary = manager.createSourceFileWithString(
        PathInfo::makeFromString("second.slang"),
        "one\r\ntwo\nthree");
    auto* first = manager.createSourceView(primary, nullptr, SourceLoc());
    auto* second = manager.createSourceView(secondary, nullptr, SourceLoc());
    auto* duplicate = manager.createSourceView(primary, nullptr, SourceLoc());
    first->addLineDirective(at(first, 6), String("mapped.slang"), 120);
    first->addDefaultLineDirective(at(first, 12));
    duplicate->addLineDirective(at(duplicate, 6), String("alternate.slang"), 500);

    SerialSourceLocWriter writer(&manager);
    const SourceLoc input[] = {
        {},
        at(second, 6),
        at(first, 0),
        at(first, 7),
        at(duplicate, 8),
        at(first, 10),
        at(first, 15),
        at(second, 14),
    };
    uint32_t samples[SLANG_COUNT_OF(input)]{};
    std::cout << "samples";
    for (size_t i = 0; i < SLANG_COUNT_OF(input); ++i)
    {
        samples[i] = writer.addSourceLoc(input[i]);
        std::cout << '\t' << samples[i];
    }
    std::cout << '\n';

    SerialSourceLocData saved;
    writer.write(&saved);
    RIFF::Builder builder;
    RIFF::BuildCursor cursor(builder);
    cursor.beginListChunk(SerialBinary::kContainerFourCc);
    const auto written = saved.writeTo(cursor);
    cursor.endChunk();
    ComPtr<ISlangBlob> blob;
    const auto blobStatus = builder.writeToBlob(blob.writeRef());
    if (SLANG_FAILED(written) || SLANG_FAILED(blobStatus))
        return 1;

    const auto* root = RIFF::RootChunk::getFromBlob(blob);
    SerialSourceLocData restored;
    const auto read = restored.readFrom(root->findListChunk(SerialSourceLocData::kDebugFourCc));
    std::cout << "debug\t" << saved.calcSizeInBytes() << '\t' << read << '\t' << (saved == restored)
              << '\t';
    printBytes(blob);
    std::cout << '\n';

    SourceManager destination;
    destination.initialize(nullptr, nullptr);
    auto* existing =
        destination.createSourceFileWithString(PathInfo::makeFromString("seed"), "049");
    destination.createSourceView(existing, nullptr, SourceLoc());
    SerialSourceLocReader reader;
    std::cout << "read\t" << reader.read(&restored, &destination) << '\n';
    for (const auto sample : samples)
    {
        SerialSourceLocData::SourceRange range;
        const auto fix = reader.calcFixSourceLoc(sample, range);
        const auto loc = reader.getSourceLoc(sample);
        std::cout << "loc\t" << restored.findSourceInfoIndex(sample) << '\t'
                  << reader.findViewIndex(sample) << '\t' << loc.getRaw() << '\t' << fix << '\t'
                  << range.m_start << ':' << range.m_end;
        if (loc.isValid())
        {
            std::cout << '\t' << SerialSourceLocReader::calcFixedLoc(sample, fix, range).getRaw();
            printHumane(destination.getHumaneLoc(loc));
            printHumane(destination.getHumaneLoc(loc, SourceLocType::Actual));
        }
        std::cout << '\n';
    }
    return 0;
}
