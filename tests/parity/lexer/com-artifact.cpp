#include "compiler-core/slang-artifact-associated-impl.h"
#include "compiler-core/slang-artifact-handler-impl.h"
#include "compiler-core/slang-artifact-helper.h"
#include "compiler-core/slang-artifact-impl.h"
#include "compiler-core/slang-artifact-representation-impl.h"
#include "compiler-core/slang-artifact-util.h"
#include "compiler-core/slang-source-map.h"
#include "core/slang-castable.h"
#include "core/slang-file-system.h"
#include "core/slang-io.h"

#include <cstring>
#include <iomanip>
#include <sstream>
#include <string>

using namespace Slang;

namespace
{
size_t copyOutput(const std::ostringstream& out, char* destination, size_t capacity)
{
    const auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

void hex(std::ostringstream& out, const char* begin, size_t length)
{
    for (size_t i = 0; i < length; ++i)
        out << std::hex << std::setfill('0') << std::setw(2) << unsigned((unsigned char)begin[i]);
    out << std::dec;
}

void printBlob(std::ostringstream& out, SlangResult status, ISlangBlob* blob)
{
    out << status << ':';
    if (blob)
    {
        out << blob->getBufferSize() << ':';
        hex(out, static_cast<const char*>(blob->getBufferPointer()), blob->getBufferSize());
    }
    out << '\n';
}

ComPtr<IArtifact> create(IArtifactHelper* helper, ArtifactDesc desc, const char* name = nullptr)
{
    ComPtr<IArtifact> artifact;
    helper->createArtifact(desc, name, artifact.writeRef());
    return artifact;
}

class NullCastableBlob : public ISlangBlob
{
public:
    SLANG_NO_THROW SlangResult SLANG_MCALL
    queryInterface(const SlangUUID& uuid, void** out) override
    {
        if (uuid == ISlangCastable::getTypeGuid())
        {
            *out = nullptr;
            return SLANG_OK;
        }
        if (uuid == ISlangBlob::getTypeGuid() || uuid == ISlangUnknown::getTypeGuid())
        {
            *out = this;
            return SLANG_OK;
        }
        return SLANG_E_NO_INTERFACE;
    }
    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override { return 1; }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return 1; }
    SLANG_NO_THROW const void* SLANG_MCALL getBufferPointer() override { return "wrapped"; }
    SLANG_NO_THROW size_t SLANG_MCALL getBufferSize() override { return 7; }
};

void inspectInterfaces(
    std::ostringstream& out,
    IArtifactHelper* helper,
    IArtifactHandler* handler,
    IArtifact* artifact)
{
    ComPtr<ISlangUnknown> unknown;
    ComPtr<ICastable> castable;
    ComPtr<slang::ICompileResult> result;
    out << helper->queryInterface(SLANG_IID_PPV_ARGS(unknown.writeRef())) << ':'
        << (unknown.get() == helper) << ':'
        << helper->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())) << ':'
        << (helper->castAs(IArtifactHelper::getTypeGuid()) == helper) << ':'
        << (helper->castAs(ICastable::getTypeGuid()) == nullptr) << ':' << helper->addRef() << ':'
        << helper->release() << '\n';
    // The pinned handler's successful query asserts that its secondary interface is at offset zero.
    void* missing = nullptr;
    out << handler->queryInterface(IArtifactHelper::getTypeGuid(), &missing) << ':'
        << (missing == nullptr) << ':' << (handler->castAs(ICastable::getTypeGuid()) == handler)
        << ':' << handler->addRef() << ':' << handler->release() << '\n';
    out << artifact->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())) << ':'
        << (castable.get() == artifact) << ':'
        << artifact->queryInterface(SLANG_IID_PPV_ARGS(result.writeRef())) << ':'
        << (artifact->castAs(slang::ICompileResult::getTypeGuid()) == nullptr) << ':'
        << artifact->addRef() << ':' << artifact->release() << '\n';

    const auto desc = artifact->getDesc();
    out << uint32_t(desc.getPacked()) << ':' << artifact->getName() << ':' << artifact->exists()
        << '\n';
    out << int(helper->getKindParent(ArtifactKind::Source)) << ':'
        << int(helper->getPayloadParent(ArtifactPayload::HLSL)) << ':'
        << int(helper->getStyleParent(ArtifactStyle::Kernel)) << ':'
        << helper->isKindDerivedFrom(ArtifactKind::Source, ArtifactKind::Text) << ':'
        << helper->isPayloadDerivedFrom(ArtifactPayload::HLSL, ArtifactPayload::Source) << ':'
        << helper->isStyleDerivedFrom(ArtifactStyle::Kernel, ArtifactStyle::Unknown) << ':'
        << uint32_t(helper->makeDescForCompileTarget(SLANG_SPIRV).getPacked()) << '\n';
    for (auto slice :
         {helper->getKindName(ArtifactKind::Source),
          helper->getPayloadName(ArtifactPayload::HLSL),
          helper->getStyleName(ArtifactStyle::Kernel)})
    {
        hex(out, slice.begin(), size_t(slice.getLength()));
        out << '\n';
    }

    out << (artifact->getHandler() == nullptr) << ':';
    artifact->setHandler(handler);
    out << (artifact->getHandler() == handler) << ':';
    artifact->setHandler(nullptr);
    out << (artifact->getHandler() == nullptr) << '\n';
    artifact->setName("replaced");
    out << artifact->getName() << ':';
    artifact->setName(nullptr);
    out << artifact->getName() << '\n';
}

void inspectAssociated(std::ostringstream& out, IArtifactHelper* helper, IArtifact* artifact)
{
    static NullCastableBlob blob;
    ISlangBlob* unavailable = &blob;
    out << artifact->loadBlob(ArtifactKeep::No, &unavailable) << ':' << (unavailable == &blob)
        << '\n';
    artifact->addRepresentationUnknown(&blob);
    out << artifact->exists() << ':' << artifact->getRepresentations().count << ':'
        << (artifact->findRepresentation(
                IArtifact::ContainedKind::Representation,
                ISlangBlob::getTypeGuid()) == &blob)
        << '\n';

    const auto metadataDesc = ArtifactDesc::make(ArtifactKind::Instance, ArtifactPayload::Metadata);
    const auto emittedDesc =
        ArtifactDesc::make(ArtifactKind::Instance, ArtifactPayload::PostEmitMetadata);
    const auto diagnosticsDesc =
        ArtifactDesc::make(ArtifactKind::Instance, ArtifactPayload::Diagnostics);
    auto metadata = create(helper, metadataDesc, "metadata");
    auto post = create(helper, emittedDesc, "post");
    auto diagnostics = create(helper, diagnosticsDesc, "diagnostics");
    auto diag = StringBlob::create("diagnostic");
    diagnostics->addRepresentationUnknown(diag);
    ComPtr<IArtifactPostEmitMetadata> postObject(new ArtifactPostEmitMetadata);
    post->addRepresentation(postObject);
    artifact->addAssociated(metadata);
    artifact->addAssociated(diagnostics);
    artifact->addAssociated(post);
    out << artifact->getAssociated().count << ':' << artifact->getItemCount() << '\n';

    for (uint32_t index : {0, 1, 2, 10})
    {
        ComPtr<ISlangBlob> data;
        const auto status = artifact->getItemData(index, data.writeRef());
        printBlob(out, status, data);
    }
    ComPtr<slang::IMetadata> output;
    out << artifact->getMetadata(output.writeRef()) << ':' << (output.get() == postObject.get())
        << '\n';

    artifact->removeAt(IArtifact::ContainedKind::Associated, 2);
    output.setNull();
    out << artifact->getMetadata(output.writeRef()) << ':' << (output == nullptr) << ':'
        << artifact->getAssociated().count << '\n';
    artifact->clear(IArtifact::ContainedKind::Associated);
    out << artifact->getAssociated().count << ':' << artifact->getItemCount() << '\n';
    artifact->clear(IArtifact::ContainedKind::Representation);
    out << artifact->getRepresentations().count << ':' << artifact->exists() << '\n';
}

void inspectFiles(std::ostringstream& out, IArtifactHelper* helper, IArtifact* artifact)
{
    artifact->setName("rslang-artifact-fixture");
    auto bytes = StringBlob::create("code");
    artifact->addRepresentationUnknown(bytes);
    ComPtr<ISlangBlob> pathBlob;
    auto status =
        helper->calcArtifactDescPath(artifact->getDesc(), "folder/file", pathBlob.writeRef());
    printBlob(out, status, pathBlob);

    const auto inferredDesc = ArtifactDesc::make(ArtifactKind::Instance, ArtifactPayload::None);
    auto inferred = create(helper, inferredDesc, "src/test.custom");
    status = helper->calcArtifactPath(inferred, "folder/file", pathBlob.writeRef());
    printBlob(out, status, pathBlob);

    String path;
    String lockPath;
    {
        ComPtr<IOSFileArtifactRepresentation> file;
        const auto result = artifact->requireFile(ArtifactKeep::No, file.writeRef());
        out << result << ':' << artifact->getRepresentations().count << ':';
        if (file)
        {
            path = file->getPath();
            if (auto lock = file->getLockFile())
                lockPath = lock->getPath();
            out << int(file->getKind()) << ':' << file->exists() << ':';
            const auto extension = Path::getPathExt(path.getUnownedSlice());
            if (extension.getLength())
                out.write(extension.begin(), extension.getLength());
            out << ':' << File::exists(lockPath);
        }
        out << '\n';
    }
    out << File::exists(path) << ':' << File::exists(lockPath) << '\n';

    ComPtr<IOSFileArtifactRepresentation> held;
    ComPtr<IOSFileArtifactRepresentation> again;
    const auto initial = artifact->requireFile(ArtifactKeep::Yes, held.writeRef());
    const auto repeated = artifact->requireFile(ArtifactKeep::No, again.writeRef());
    if (held)
        path = held->getPath();
    out << initial << ':' << repeated << ':' << (held.get() == again.get()) << ':'
        << artifact->getRepresentations().count << ':' << File::exists(path) << '\n';
    artifact->removeAt(IArtifact::ContainedKind::Representation, 1);
    held.setNull();
    out << artifact->getRepresentations().count << ':' << File::exists(path) << ':';
    again.setNull();
    out << File::exists(path) << ':';
    artifact->addRepresentationUnknown(StringBlob::create("replacement"));
    out << File::exists(path) << '\n';

    ComPtr<IOSFileArtifactRepresentation> lock;
    status = helper->createLockFile(CharSlice("rslang-disown", 13), lock.writeRef());
    path = lock->getPath();
    out << status << ':' << int(lock->getKind()) << ':' << File::exists(path) << ':';
    lock->disown();
    out << int(lock->getKind()) << ':';
    lock.setNull();
    out << File::exists(path) << ':' << File::remove(path) << '\n';

    ComPtr<IOSFileArtifactRepresentation> name;
    helper->createOSFileArtifactRepresentation(
        IOSFileArtifactRepresentation::Kind::NameOnly,
        CharSlice("not-a-real-artifact", 19),
        nullptr,
        name.writeRef());
    ComPtr<ICastable> castable;
    out << name->exists() << ':'
        << name->createRepresentation(ISlangBlob::getTypeGuid(), castable.writeRef()) << '\n';
}

class VirtualFileArtifact : public Artifact
{
public:
    VirtualFileArtifact(ArtifactDesc desc, const char* path)
        : Artifact(desc)
        , representation(
              ExtFileArtifactRepresentation::create(
                  UnownedStringSlice(path),
                  OSFileSystem::getExtSingleton()))
    {
    }

    SLANG_NO_THROW void* SLANG_MCALL
    findRepresentation(ContainedKind kind, const SlangUUID& uuid) override
    {
        if (kind == ContainedKind::Representation &&
            uuid == IExtFileArtifactRepresentation::getTypeGuid())
            return representation.get();
        return Artifact::findRepresentation(kind, uuid);
    }

private:
    ComPtr<IExtFileArtifactRepresentation> representation;
};

void inspectOsBackings(
    std::ostringstream& out,
    IArtifactHelper* helper,
    IArtifactHandler* handler,
    const char* libraryPath)
{
    const auto desc = ArtifactDesc::make(ArtifactKind::SharedLibrary, ArtifactPayload::HostCPU);
    auto artifact = create(helper, desc, "rslang-compiled-fixture");
    ComPtr<IExtFileArtifactRepresentation> fromFileSystem;
    helper->createExtFileArtifactRepresentation(
        CharSlice(libraryPath, Index(std::strlen(libraryPath))),
        OSFileSystem::getExtSingleton(),
        fromFileSystem.writeRef());
    artifact->addRepresentation(fromFileSystem);
    ComPtr<IOSFileArtifactRepresentation> required;
    const auto status = artifact->requireFile(ArtifactKeep::Yes, required.writeRef());
    out << status << ':' << int(required->getKind()) << ':'
        << (String(required->getPath()) == libraryPath) << '\n';
    out << fromFileSystem->exists() << ':' << (fromFileSystem->getUniqueIdentity() != nullptr)
        << ':' << required->exists() << '\n';

    ComPtr<IArtifact> virtualArtifact(new VirtualFileArtifact(desc, libraryPath));
    virtualArtifact->setHandler(handler);
    ComPtr<IOSFileArtifactRepresentation> virtualFile;
    const auto virtualStatus =
        virtualArtifact->requireFile(ArtifactKeep::No, virtualFile.writeRef());
    out << virtualStatus << ':' << (virtualFile && String(virtualFile->getPath()) == libraryPath)
        << ':' << virtualArtifact->getRepresentations().count << '\n';

    auto generated = create(helper, desc, "rslang-runtime-fixture");
    ComPtr<ISlangBlob> bytes;
    OSFileSystem::getLoadSingleton()->loadFile(libraryPath, bytes.writeRef());
    generated->addRepresentationUnknown(bytes);
    ComPtr<ISlangSharedLibrary> library;
    const auto loaded = generated->loadSharedLibrary(ArtifactKeep::No, library.writeRef());
    const auto fileRep = findRepresentation<IOSFileArtifactRepresentation>(generated);
    auto* symbol = library ? library->findSymbolAddressByName("rslangPlatformValue") : nullptr;
    const auto generatedPath = fileRep ? String(fileRep->getPath()) : String();
    out << loaded << ':' << (symbol ? reinterpret_cast<int (*)()>(symbol)() : 0) << ':'
        << generated->getRepresentations().count << ':' << File::exists(generatedPath) << '\n';
    generated->clear(IArtifact::ContainedKind::Representation);
    out << generated->getRepresentations().count << ':' << File::exists(generatedPath) << ':';
    library.setNull();
    out << File::exists(generatedPath) << ':';
    generated.setNull();
    out << File::exists(generatedPath) << '\n';
}

void inspectSourceMap(std::ostringstream& out, IArtifactHelper* helper)
{
    auto artifact =
        create(helper, ArtifactDesc::make(ArtifactKind::Json, ArtifactPayload::SourceMap));
    auto json = StringBlob::create(
        R"({"version":3,"sources":["line.slang"],"names":[],"mappings":"AAAA"})");
    artifact->addRepresentationUnknown(json);
    ComPtr<ICastable> map;
    const auto status = artifact->getOrCreateRepresentation(
        SourceMap::getTypeGuid(),
        ArtifactKeep::Yes,
        map.writeRef());
    out << status << ':' << (map && as<SourceMap>(map) != nullptr) << ':'
        << artifact->getRepresentations().count << '\n';
    artifact->removeAt(IArtifact::ContainedKind::Representation, 0);
    ComPtr<ISlangBlob> output;
    const auto converted = artifact->loadBlob(ArtifactKeep::Yes, output.writeRef());
    printBlob(out, converted, output);
    out << artifact->getRepresentations().count << '\n';
}
} // namespace

extern "C" size_t inspectArtifactHelpers(
    IArtifactHelper* helper,
    IArtifactHandler* handler,
    const char* libraryPath,
    char* destination,
    size_t capacity)
{
    std::ostringstream out;
    auto source =
        create(helper, ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL), "initial");
    inspectInterfaces(out, helper, handler, source);
    inspectAssociated(out, helper, source);
    inspectFiles(out, helper, source);
    inspectOsBackings(out, helper, handler, libraryPath);
    inspectSourceMap(out, helper);
    return copyOutput(out, destination, capacity);
}

extern "C" size_t inspectNativeArtifactHelpers(
    const char* libraryPath,
    char* destination,
    size_t capacity)
{
    return inspectArtifactHelpers(
        DefaultArtifactHelper::getSingleton(),
        DefaultArtifactHandler::getSingleton(),
        libraryPath,
        destination,
        capacity);
}

extern "C" size_t inspectArtifactChildren(
    IArtifactHelper* helper,
    char* destination,
    size_t capacity)
{
    std::ostringstream out;
    auto generic =
        create(helper, ArtifactDesc::make(ArtifactKind::Container, ArtifactPayload::None));
    auto zip = create(helper, ArtifactDesc::make(ArtifactKind::Zip, ArtifactPayload::None));
    out << generic->getExpandChildrenResult() << ':' << generic->expandChildren() << ':'
        << generic->getChildren().count << ':' << generic->getExpandChildrenResult() << '\n';
    out << zip->getExpandChildrenResult() << ':' << zip->expandChildren() << ':'
        << zip->getChildren().count << ':' << zip->getExpandChildrenResult() << ':'
        << zip->expandChildren() << '\n';

    auto first =
        create(helper, ArtifactDesc::make(ArtifactKind::Text, ArtifactPayload::Unknown), "first");
    auto second =
        create(helper, ArtifactDesc::make(ArtifactKind::Text, ArtifactPayload::Unknown), "second");
    auto bytes = StringBlob::create("child");
    second->addRepresentationUnknown(bytes);
    IArtifact* children[] = {first.get(), second.get()};
    zip->setChildren(children, 2);
    out << zip->getChildren().count << ':' << zip->getChildren()[0]->getName() << ':'
        << (zip->findRepresentation(
                IArtifact::ContainedKind::Children,
                ISlangBlob::getTypeGuid()) == bytes.get())
        << '\n';
    zip->removeAt(IArtifact::ContainedKind::Children, 0);
    out << zip->getChildren().count << ':' << zip->getChildren()[0]->getName() << '\n';
    zip->addChild(first);
    out << zip->getChildren().count << ':' << zip->getChildren()[1]->getName() << '\n';
    zip->clear(IArtifact::ContainedKind::Children);
    out << zip->getChildren().count << ':' << zip->getExpandChildrenResult() << '\n';
    return copyOutput(out, destination, capacity);
}

extern "C" size_t inspectNativeArtifactChildren(char* destination, size_t capacity)
{
    return inspectArtifactChildren(DefaultArtifactHelper::getSingleton(), destination, capacity);
}

extern "C" uint32_t inspectNativeRecursiveSearch()
{
    const auto desc = ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL);
    auto root = Artifact::create(desc, toSlice("same"));
    auto child = Artifact::create(desc, toSlice("same"));
    root->addChild(child);
    using Find = ArtifactUtil::FindStyle;
    uint32_t flags = 0;
    flags |= ArtifactUtil::findArtifactByName(root, Find::Self, "same") == root.get() ? 1 : 0;
    flags |= ArtifactUtil::findArtifactByName(root, Find::Recursive, "same") == child.get() ? 2 : 0;
    flags |= ArtifactUtil::findArtifactByName(root, Find::ChildrenRecursive, "same") == child.get()
                 ? 4
                 : 0;
    flags |= ArtifactUtil::findSignificant(root) == root.get() ? 8 : 0;
    return flags;
}

extern "C" SlangResult requestBlobFromForeignSourceMap(IArtifactHelper* helper)
{
    auto artifact =
        create(helper, ArtifactDesc::make(ArtifactKind::Json, ArtifactPayload::SourceMap));
    ComPtr<ICastable> map(new BoxValue<SourceMap>);
    artifact->addRepresentation(map);
    ComPtr<ISlangBlob> blob;
    return artifact->loadBlob(ArtifactKeep::No, blob.writeRef());
}

extern "C" size_t inspectSourceArtifact(
    IArtifactHelper* helper,
    IPathArtifactRepresentation* representation,
    char* destination,
    size_t capacity)
{
    std::ostringstream out;
    auto desc = ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL);
    out << representation->exists() << ':' << representation->getPath() << ':'
        << representation->getUniqueIdentity() << ':' << int(representation->getPathType()) << '\n';
    for (auto keep : {ArtifactKeep::No, ArtifactKeep::Yes, ArtifactKeep::All})
    {
        auto artifact = create(helper, desc);
        artifact->addRepresentation(representation);
        ComPtr<IOSFileArtifactRepresentation> file;
        const auto status = artifact->requireFile(keep, file.writeRef());
        out << status << ':' << artifact->getRepresentations().count << '\n';
        ComPtr<ISlangBlob> blob;
        const auto read = artifact->loadBlob(ArtifactKeep::No, blob.writeRef());
        printBlob(out, read, blob);
    }
    return copyOutput(out, destination, capacity);
}

extern "C" size_t inspectNativeSourceArtifact(char* destination, size_t capacity)
{
    const auto path = PathInfo::makeNormal("virtual/source.slang", "fixture-source");
    auto blob = StringBlob::create("source data");
    auto source = SourceBlobWithPathInfoArtifactRepresentation::create(path, blob);
    return inspectSourceArtifact(
        DefaultArtifactHelper::getSingleton(),
        source,
        destination,
        capacity);
}

namespace
{
class ReenteringRepresentation : public IArtifactRepresentation
{
public:
    IArtifact* artifact = nullptr;
    ComPtr<ISlangBlob> blob = StringBlob::create("added");

    SLANG_IUNKNOWN_QUERY_INTERFACE
    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override
    {
        if (artifact)
            artifact->getName();
        return 1;
    }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return 1; }
    SLANG_NO_THROW void* SLANG_MCALL castAs(const SlangUUID& uuid) override
    {
        return getInterface(uuid);
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL
    createRepresentation(const SlangUUID&, ICastable**) override
    {
        return SLANG_E_NOT_AVAILABLE;
    }
    SLANG_NO_THROW bool SLANG_MCALL exists() override
    {
        artifact->addRepresentationUnknown(blob);
        artifact->setName("called");
        return true;
    }

private:
    ISlangUnknown* getInterface(const SlangUUID& uuid)
    {
        if (uuid == ISlangUnknown::getTypeGuid() || uuid == ICastable::getTypeGuid() ||
            uuid == IArtifactRepresentation::getTypeGuid())
            return this;
        return nullptr;
    }
};
} // namespace

extern "C" size_t inspectArtifactReentry(
    IArtifactHelper* helper,
    char* destination,
    size_t capacity)
{
    ReenteringRepresentation representation;
    auto artifact =
        create(helper, ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL), "before");
    representation.artifact = artifact.get();
    artifact->addRepresentation(&representation);

    std::ostringstream out;
    out << artifact->exists() << ':' << artifact->getName() << ':'
        << artifact->getRepresentations().count << '\n';
    artifact->clear(IArtifact::ContainedKind::Representation);
    representation.artifact = nullptr;
    return copyOutput(out, destination, capacity);
}

extern "C" size_t inspectNativeArtifactReentry(char* destination, size_t capacity)
{
    return inspectArtifactReentry(DefaultArtifactHelper::getSingleton(), destination, capacity);
}
