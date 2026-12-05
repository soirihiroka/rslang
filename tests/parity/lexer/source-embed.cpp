#include "compiler-core/slang-artifact-impl.h"
#include "compiler-core/slang-source-embed-util.h"
#include "core/slang-blob.h"

#include <iostream>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

void printSourceEmbedCases()
{
    using Style = SourceEmbedUtil::Style;
    auto settings = SourceEmbedUtil::Options();
    for (auto info : SourceEmbedUtil::getStyleInfos())
    {
        std::cout << info.value << ':';
        writeHex(UnownedStringSlice(info.names));
        std::cout << ':';
        writeHex(UnownedStringSlice(info.description));
        std::cout << '\n';
    }

    for (auto language :
         {SLANG_SOURCE_LANGUAGE_C, SLANG_SOURCE_LANGUAGE_CPP, SLANG_SOURCE_LANGUAGE_HLSL})
    {
        settings.language = language;
        std::cout << int(language) << ':' << SourceEmbedUtil::isSupported(language) << ':';
        for (auto path :
             {"",
              "a.h",
              "d/a.H",
              "d/a.hpp",
              "x.hxx",
              "foo.hh",
              "a.h++",
              "x.spv",
              "file",
              "a.zip/x",
              "a."})
        {
            writeHex(SourceEmbedUtil::getPath(path, settings).getUnownedSlice());
            std::cout << ',';
        }
        std::cout << '\n';
    }

    const auto source = ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL);
    const auto spirv = ArtifactDesc::make(ArtifactKind::Executable, ArtifactPayload::SPIRV);
    const auto unknown = ArtifactDesc::make(ArtifactKind::BinaryFormat, ArtifactPayload::Unknown);
    const char numeric[] = {char(0xfe), 1, 2, 3, 4, char(0x80), 6};
    const char text[] = "alpha\r\nbeta\r\"gamma\t\n";
    for (auto item : {source, spirv, unknown})
        std::cout << int(SourceEmbedUtil::getDefaultStyle(item)) << '\n';

    auto verify = [&](ArtifactDesc desc,
                      UnownedStringSlice input,
                      SlangSourceLanguage language,
                      Style style,
                      Count lineLength,
                      const char* indent,
                      const char* name,
                      bool hasBlob = true)
    {
        auto artifact = Artifact::create(desc);
        if (hasBlob)
        {
            auto blob = StringBlob::create(String(input));
            artifact->addRepresentationUnknown(blob);
        }
        settings.language = language;
        settings.style = style;
        settings.lineLength = lineLength;
        settings.indent = indent;
        settings.variableName = name;
        ComPtr<IArtifact> result;
        auto status = SourceEmbedUtil::createEmbedded(artifact, settings, result);
        std::cout << status << ':' << (result != nullptr);
        if (result)
        {
            ComPtr<ISlangBlob> blob;
            status = result->loadBlob(ArtifactKeep::No, blob.writeRef());
            std::cout << ':' << uint32_t(result->getDesc().getPacked()) << ':' << status << ':';
            if (blob)
                writeHex(UnownedStringSlice(
                    static_cast<const char*>(blob->getBufferPointer()),
                    blob->getBufferSize()));
        }
        std::cout << '\n';
    };

    verify(source, toSlice(text), SLANG_SOURCE_LANGUAGE_C, Style::Default, 120, "    ", "");
    verify(source, toSlice("x\n\nx"), SLANG_SOURCE_LANGUAGE_CPP, Style::Text, 1, "\t", "rows");
    verify(source, {}, SLANG_SOURCE_LANGUAGE_CPP, Style::Text, 10, "", "");
    verify(source, toSlice("abcd"), SLANG_SOURCE_LANGUAGE_CPP, Style::BinaryText, 4, "", "text");
    verify(
        source,
        toSlice(
            "\0"
            "7"),
        SLANG_SOURCE_LANGUAGE_CPP,
        Style::BinaryText,
        5,
        "",
        "");
    verify(
        source,
        UnownedStringSlice(numeric, sizeof(numeric)),
        SLANG_SOURCE_LANGUAGE_C,
        Style::BinaryText,
        2,
        "  ",
        "");
    for (auto style : {Style::Default, Style::Text, Style::U8, Style::U16, Style::U32, Style::U64})
        verify(
            spirv,
            UnownedStringSlice(numeric, sizeof(numeric)),
            SLANG_SOURCE_LANGUAGE_C,
            style,
            22,
            "  ",
            "shader");
    verify(unknown, {}, SLANG_SOURCE_LANGUAGE_CPP, Style::U16, 0, "", "");
    verify(
        unknown,
        UnownedStringSlice(numeric, sizeof(numeric)),
        SLANG_SOURCE_LANGUAGE_C,
        Style::U64,
        1,
        "        ",
        "wide");
    verify(source, toSlice("unused"), SLANG_SOURCE_LANGUAGE_C, Style::None, 20, "", "");
    verify(source, toSlice("unused"), SLANG_SOURCE_LANGUAGE_C, Style::CountOf, 20, "", "");
    verify(source, toSlice("unused"), SLANG_SOURCE_LANGUAGE_HLSL, Style::Default, 20, "", "");
    verify(source, {}, SLANG_SOURCE_LANGUAGE_C, Style::None, 20, "", "", false);
}
