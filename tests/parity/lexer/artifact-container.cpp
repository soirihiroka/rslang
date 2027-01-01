// Slang artifact hierarchy comparisons at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-artifact-container-util.h"
#include "compiler-core/slang-artifact-util.h"
#include "core/slang-blob.h"
#include "core/slang-castable.h"
#include "core/slang-zip-file-system.h"

#include <iostream>
#include <string>
void writeHex(Slang::UnownedStringSlice bytes);
namespace
{
using namespace Slang;
using K = ArtifactKind;
using P = ArtifactPayload;
using U = ArtifactContainerUtil;

ComPtr<IArtifact> make(K kind, P payload, const char* name = "", const char* text = nullptr)
{
    auto artifact = ArtifactUtil::createArtifact(ArtifactDesc::make(kind, payload), name);
    if (text)
        artifact->addRepresentationUnknown(RawBlob::create(text, strlen(text)));
    return artifact;
}

void trace(IArtifact* artifact)
{
    if (!artifact)
    {
        std::cout << "-\n";
        return;
    }
    auto desc = artifact->getDesc();
    std::cout << uint32_t(desc.getPacked()) << ' ';
    if (auto name = artifact->getName())
        writeHex(UnownedStringSlice(name));
    std::cout << ' ';
    if (desc.kind != K::Container)
    {
        ComPtr<ISlangBlob> blob;
        auto status = artifact->loadBlob(ArtifactKeep::No, blob.writeRef());
        std::cout << status << ' ';
        if (blob)
            writeHex(
                UnownedStringSlice((const char*)blob->getBufferPointer(), blob->getBufferSize()));
    }
    auto children = artifact->getChildren();
    auto associated = artifact->getAssociated();
    std::cout << ' ' << children.count << ' ' << associated.count << '\n';
    for (auto* child : children)
        trace(child);
    for (auto* item : associated)
        trace(item);
}
void filtered(IArtifact* src)
{
    ComPtr<IArtifact> result;
    std::cout << U::filter(src, result) << '\n';
    trace(result);
}
} // namespace
void writeArtifactContainerCases()
{
    using namespace Slang;
    auto root = make(K::Container, P::Unknown, "bundle");
    auto shader = make(K::ObjectCode, P::SPIRV, "dir/module.spv", "binary");
    shader->addAssociated(make(K::Json, P::SourceMap, "x-obfuscated.map", "{}"));
    root->addChild(shader);
    root->addChild(make(K::Source, P::HLSL, "", "code"));
    root->addAssociated(make(K::Source, P::Slang, "", "source"));
    filtered(root);
    filtered(make(K::Container, P::Unknown));
    filtered(make(K::Source, P::HLSL));
    filtered(make(K::HumanText, P::Diagnostics));
    ComPtr<ISlangMutableFileSystem> fs;
    ZipFileSystem::create(fs);
    std::cout << U::writeContainer(root, String("bundle.zip"), fs) << '\n';
    auto archive = as<IArchiveFileSystem>(fs);
    ComPtr<ISlangBlob> blob;
    std::cout << archive->storeArchive(true, blob.writeRef()) << '\n';
    auto packed = make(K::Zip, P::Unknown);
    packed->addRepresentationUnknown(blob);
    ComPtr<IArtifact> read;
    std::cout << U::readContainer(packed, read) << '\n';
    trace(read);
    if (!read)
        return;
    filtered(read);
    for (int test = 0; test < 5; ++test)
    {
        ComPtr<ISlangMutableFileSystem> memory;
        ZipFileSystem::create(memory);
        auto save = [&](const char* name) { memory->saveFile(name, "xyz", 3); };
        switch (test)
        {
        case 0:
            save("file.slang");
            save("second.hlsl");
            break;
        case 1:
            save("runner");
            break;
        case 2:
            save("ignored.unknown-extension");
            break;
        case 3:
            memory->createDirectory("children");
            save("children/stray.spv");
            break;
        case 4:
            std::cout << U::writeContainer(
                             make(K::Source, P::HLSL, "", "foo"),
                             String("dir/name.zip"),
                             memory)
                      << '\n';
            break;
        }
        ComPtr<IArtifact> item;
        std::cout << U::readContainer(memory, item) << '\n';
        trace(item);
    }
}
