#include "compiler-core/slang-artifact-desc-util.h"
#include "compiler-core/slang-artifact-representation-impl.h"
#include "core/slang-exception.h"
#include "core/slang-type-convert-util.h"

#include <cstddef>
#include <iostream>
#include <limits>
#include <vector>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;
using K = ArtifactKind;
using P = ArtifactPayload;
using S = ArtifactStyle;
using U = ArtifactDescUtil;

template<typename T>
std::vector<T> hierarchyValues()
{
    std::vector<T> result;
    for (int value = 0; value <= int(T::CountOf); ++value)
        result.push_back(T(value));
    result.push_back(T(255));
    return result;
}

template<typename T>
void printHierarchy(const std::vector<T>& values)
{
    for (auto value : values)
    {
        std::cout << int(value) << ' ' << int(getParent(value)) << ' ';
        writeHex(getName(value));
        std::cout << ' ';
        for (auto parent : values)
            std::cout << isDerivedFrom(value, parent);
        std::cout << '\n';
    }
}

void printDescriptor(ArtifactDesc desc)
{
    const auto packed = uint32_t(desc.getPacked());
    std::cout << packed << ':' << (ArtifactDesc::make(ArtifactDesc::Packed(packed)) == desc) << ':'
              << U::getCompileTargetFromDesc(desc) << ':' << U::isCpuLikeTarget(desc)
              << U::isCpuBinary(desc) << U::isGpuUsable(desc) << U::isText(desc)
              << U::isLinkable(desc) << U::isKindBinaryLinkable(desc.kind) << ':';
    auto parent = ArtifactDesc::make(
        getParent(desc.kind),
        getParent(desc.payload),
        getParent(desc.style),
        desc.flags ^ 1u);
    auto disassembly = ArtifactDesc::make(K::Assembly, desc.payload, desc);
    auto otherFlags = disassembly;
    otherFlags.flags ^= 1u;
    std::cout << U::isDescDerivedFrom(desc, parent) << U::isDisassembly(desc, disassembly)
              << U::isDisassembly(disassembly, desc) << U::isDisassembly(desc, otherFlags) << ':';
    StringBuilder output;
    output << "$";
    std::cout << U::hasDefinedNameForDesc(desc) << ':' << U::appendDefaultExtension(desc, output)
              << ':';
    writeHex(output.getUnownedSlice());
    std::cout << ':';
    writeHex(U::getText(desc).getUnownedSlice());
    std::cout << '\n';
}

void targetCases()
{
    for (int value = -1; value <= SLANG_TARGET_COUNT_OF; ++value)
    {
        auto target = SlangCompileTarget(value);
        std::cout << value << ':' << TypeConvertUtil::getSourceLanguageFromTarget(target) << '\n';
        if (target != SLANG_GLSL_VULKAN_DEPRECATED &&
            target != SLANG_GLSL_VULKAN_ONE_DESC_DEPRECATED && target != SLANG_CUDA_OBJECT_CODE &&
            value >= 0 && value < SLANG_TARGET_COUNT_OF)
        {
            printDescriptor(U::makeDescForCompileTarget(target));
        }
    }
    std::cout << TypeConvertUtil::getSourceLanguageFromTarget(
                     SlangCompileTarget(std::numeric_limits<int>::max()))
              << '\n';
    for (int value = -1; value <= SLANG_SOURCE_LANGUAGE_COUNT_OF; ++value)
    {
        const auto language = SlangSourceLanguage(value);
        std::cout << value << ':' << TypeConvertUtil::getCompileTargetFromSourceLanguage(language)
                  << ':' << int(U::getPayloadForSourceLanaguage(language)) << '\n';
        printDescriptor(U::makeDescForSourceLanguage(language));
    }
    std::cout << TypeConvertUtil::getCompileTargetFromSourceLanguage(
                     SlangSourceLanguage(std::numeric_limits<int>::max()))
              << '\n';
}

void extensionCases()
{
    for (const auto value :
         {"",
          "hlsl",
          "HLSL",
          "fx",
          "vert",
          "mesh",
          "wgsl",
          "wgsl-spirv",
          "wgsl-spirv-asm",
          "spv",
          "spv-asm",
          "dxil",
          "dxil-asm",
          "dxbc",
          "dxbc-asm",
          "c++",
#if SLANG_WINDOWS_FAMILY
          "obj",
#else
          "o",
#endif
          "a",
          "lib",
          "so",
          "dll",
          "dylib",
          "exe",
          "cu",
          "cuh",
          "cuobj",
          "cxx",
          "hpp",
          "ll",
          "air",
          "metallib",
          "metalar",
          "metallib-asm",
          "ptx",
          "slang-module",
          "slang-lib",
          "slang-library",
          "slang-vm",
          "zip",
          "riff",
          "riff-lz4",
          "riff-deflate",
          "riff-weird",
          "asm",
          "pdb",
          "map",
          "json",
          "unknown"})
    {
        printDescriptor(U::getDescFromExtension(UnownedStringSlice(value)));
    }
    for (auto path :
         {"",
          "file",
          ".hlsl",
          "parent.dir/file",
          "C:\\parent.dir\\file.spv",
          "a.spv/b.glsl",
          "aa/path.",
          "a.sl/b",
          "a\\.map",
          "a/file\xff.spv",
          "a/b/"})
        printDescriptor(U::getDescFromPath(UnownedStringSlice(path)));
}

void namingCases()
{
    auto descriptors = {
        U::makeDescForCompileTarget(SLANG_HOST_EXECUTABLE),
        U::makeDescForCompileTarget(SLANG_HOST_SHARED_LIBRARY),
        U::makeDescForCompileTarget(SLANG_HLSL),
        U::makeDescForCompileTarget(SLANG_TARGET_NONE),
        U::makeDescForCompileTarget(SLANG_METAL_LIB_ASM),
        ArtifactDesc::make(K::Library, P::HostCPU),
        ArtifactDesc::make(K::RiffLz4Container, P::CompileResults),
        ArtifactDesc::make(K::CompileBinary, P::SlangAST),
        ArtifactDesc::make(K::Json, P::SourceMap, S::Obfuscated),
        ArtifactDesc::make(K::Source, P::WGSL),
    };
    for (auto desc : descriptors)
    {
        for (const auto input : {
                 toSlice(""),
                 toSlice("file"),
                 toSlice(".hidden"),
                 toSlice("libshort.so"),
                 toSlice("library.so"),
                 toSlice("p.q/liba.hlsl"),
                 toSlice("libdir\\libb.spv"),
                 toSlice("x/x.y.z"),
                 toSlice("dir/"),
                 toSlice("one\\two/three\xff.slang"),
                 toSlice("lib"),
                 toSlice("dir/pre.hlsl\0nested/after.spv"),
             })
        {
            writeHex(U::getBaseNameFromPath(desc, input).getUnownedSlice());
            std::cout << ':';
            writeHex(U::getBaseNameFromName(desc, input).getUnownedSlice());
            std::cout << ':';
            auto rep = SourceBlobWithPathInfoArtifactRepresentation::create(
                PathInfo::makeFromString(String(input)),
                nullptr);
            writeHex(U::getBaseName(desc, rep.get()).getUnownedSlice());
            std::cout << ':';
            StringBuilder name, resultPath;
            name << "$";
            resultPath << "$";
            std::cout << U::calcNameForDesc(desc, input, name) << ':';
            writeHex(name.getUnownedSlice());
            std::cout << ':' << U::calcPathForDesc(desc, input, resultPath) << ':';
            writeHex(resultPath.getUnownedSlice());
            std::cout << '\n';
        }
    }
}
} // namespace

void printArtifactDescriptorCases()
{
    std::cout << sizeof(ArtifactDesc) << ':' << alignof(ArtifactDesc) << ':'
              << offsetof(ArtifactDesc, kind) << offsetof(ArtifactDesc, payload)
              << offsetof(ArtifactDesc, style) << offsetof(ArtifactDesc, flags) << '\n';
    const auto kinds = hierarchyValues<K>();
    const auto payloads = hierarchyValues<P>();
    const auto styles = hierarchyValues<S>();
    printHierarchy(kinds);
    printHierarchy(payloads);
    printHierarchy(styles);
    for (auto kind : kinds)
    {
        StringBuilder extension;
        extension << "$";
        std::cout << int(kind) << ':' << U::appendCpuExtensionForKind(kind, extension) << ':';
        writeHex(extension.getUnownedSlice());
        std::cout << '\n';
        for (auto payload : payloads)
        {
            for (auto style : {S::Unknown, S::Kernel, S::Host, S(255)})
            {
                auto flags = uint8_t(int(kind) ^ int(payload) ^ int(style));
                printDescriptor(ArtifactDesc::make(kind, payload, style, flags));
            }
        }
    }
    targetCases();
    extensionCases();
    namingCases();
}

int classifyUnsupportedArtifactExtension(const char* value)
{
    using namespace Slang;
#if SLANG_HAS_EXCEPTIONS
    try
    {
#endif
        (void)U::getDescFromExtension(UnownedStringSlice(value));
        return 0;
#if SLANG_HAS_EXCEPTIONS
    }
    catch (const InternalError&)
    {
        return 1;
    }
#endif
}
