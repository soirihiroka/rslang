// Downstream compiler comparisons against Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-artifact-associated-impl.h"
#include "compiler-core/slang-artifact-desc-util.h"
#include "compiler-core/slang-artifact-helper.h"
#include "compiler-core/slang-artifact-impl.h"
#include "compiler-core/slang-artifact-representation-impl.h"
#include "compiler-core/slang-downstream-compiler-set.h"
#include "core/slang-castable.h"

#include <cstring>
#include <filesystem>
#include <sstream>
#include <string>
using namespace Slang;
namespace
{
using Options = DownstreamCompileOptions;
using FileRep = IOSFileArtifactRepresentation;
using Desc = DownstreamCompilerDesc;

ComPtr<IArtifact> product(ArtifactDesc desc, const std::string& path, FileRep* lock)
{
    auto a = Artifact::create(desc);
    auto rep = OSFileArtifactRepresentation::create(
        FileRep::Kind::Owned,
        UnownedStringSlice(path.c_str()),
        lock);
    a->addRepresentation(rep);
    return a;
}
struct TestCompiler : CommandLineDownstreamCompiler
{
    ComPtr<IArtifact> missing;
    TestCompiler(const Desc& desc)
        : CommandLineDownstreamCompiler(
              desc,
              ExecutableLocation(ExecutableLocation::Path, "/bin/sh"))
    {
    }
    SlangResult calcArgs(const Options& o, CommandLine& cmd) override
    {
        if (o.flags == 2)
            return SLANG_E_INVALID_ARG;
        if (!o.modulePath.count || o.version.size != sizeof(Options))
            return SLANG_FAIL;
        cmd.addArg("-c");
        cmd.addArg(
            "if [ \"$2\" != 4 ]; then printf binary > \"$1.bin\"; fi; printf output; printf "
            "warning >&2; exit \"$2\"");
        cmd.addArg("downstream");
        cmd.addArg(o.modulePath.data);
        cmd.addArg(std::to_string(o.flags).c_str());
        return SLANG_OK;
    }
    SlangResult calcCompileProducts(
        const Options& o,
        DownstreamProductFlags flags,
        FileRep* lock,
        List<ComPtr<IArtifact>>& products) override
    {
        if (o.flags == 3)
            return SLANG_E_NOT_FOUND;
        if (flags != DownstreamProductFlag::All)
            return SLANG_FAIL;
        products.add(product(
            ArtifactDescUtil::makeDescForCompileTarget(o.targetType),
            std::string(o.modulePath.data) + ".bin",
            lock));
        products.add(product(
            ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::HLSL),
            std::string(o.modulePath.data) + ".unused",
            lock));
        missing = products[1];
        return SLANG_OK;
    }
    SlangResult parseOutput(const ExecuteResult& e, IArtifactDiagnostics* d) override
    {
        d->setRaw(CharSlice(e.standardOutput));
        d->appendRaw(CharSlice(e.standardError));
        missing->addRef();
        auto n = missing->release();
        auto kind = findRepresentation<FileRep>(missing)->getKind();
        auto state = std::to_string(n) + (kind == FileRep::Kind::Reference ? " 1" : " 0");
        d->appendRaw(CharSlice(state.c_str()));
        missing.setNull();
        d->setResult(e.resultCode);
        return e.resultCode == 5 ? SLANG_FAIL : SLANG_OK;
    }
};
ComPtr<IDownstreamCompiler> make(SlangPassThrough type, int major)
{
    return ComPtr<IDownstreamCompiler>(new TestCompiler(Desc(type, major, 2)));
}

void trace(std::ostream& out, IDownstreamCompiler* c, const char* base)
{
    auto provider = as<IDownstreamCompilerPathProvider>(c);
    void* missing = c;
    ISlangBlob* blob = reinterpret_cast<ISlangBlob*>(c);
    auto desc = ArtifactDesc::make(ArtifactKind::Source, ArtifactPayload::Slang);
    String text = "kept";
    uint32_t data = 0;
    IArtifact* output = nullptr;
    out << c->getDesc().getHashCode() << ' ' << c->getDesc().getVersionValue() << ' '
        << c->isFileBased() << '\n';
    out << c->queryInterface(IDownstreamCompilerPathProvider::getTypeGuid(), &missing) << ' '
        << (missing == c) << ' ' << provider->getPath(&blob) << ' ' << (blob != nullptr) << ' '
        << c->getVersionString(&blob) << ' ' << (blob == nullptr) << '\n';
    out << c->canConvert(desc, desc) << ' ' << c->convert(nullptr, desc, &output) << ' '
        << c->validate(&data, 4) << ' ' << c->disassemble(&data, 4) << ' '
        << c->disassembleWithResult(&data, 4, text) << ' ' << text.getBuffer() << ' '
        << c->link(nullptr, nullptr, 0, &output) << '\n';
    ComPtr<FileRep> lock;
    auto helper = DefaultArtifactHelper::getSingleton();
    helper->createLockFile(CharSlice("downstream-source"), lock.writeRef());
    auto source = product(desc, std::string(lock->getPath()) + ".slang", lock);
    IArtifact* sourcePtr = source;
    for (uint32_t mode = 1; mode <= 9; mode++)
    {
        Options o;
        o.flags = mode;
        o.targetType = SLANG_OBJECT_CODE;
        o.sourceArtifacts = makeSlice(&sourcePtr, 1);
        if (mode == 6)
            o.version.identifier = 0;
        if (mode == 7)
            o.version.size = offsetof(Options, denormalModeFp16);
        if (mode == 8)
            o.version.size += 16;
        if (mode == 9)
            o.modulePath = TerminatedCharSlice(base);
        ComPtr<IArtifact> result;
        out << mode << ' ' << c->compile(o, result.writeRef()) << ' '
            << uint32_t(result->getDesc().getPacked()) << ' ';
        auto diagnostics = findAssociatedRepresentation<IArtifactDiagnostics>(result);
        auto raw = diagnostics->getRaw();
        out << diagnostics->getResult() << ' ' << raw.count << ' ';
        out.write(raw.data, raw.count);
        out << ' ' << result->getAssociated().count << ' ' << result->exists() << '\n';
        std::string path;
        auto rep = findRepresentation<FileRep>(result);
        if (rep)
        {
            path = rep->getPath();
            ComPtr<ISlangBlob> bytes;
            out << result->loadBlob(ArtifactKeep::No, bytes.writeRef()) << ' ';
            if (bytes)
                out.write((const char*)bytes->getBufferPointer(), bytes->getBufferSize());
            out << ' ' << (rep->getLockFile() != nullptr) << '\n';
        }
        for (auto a : result->getAssociated())
        {
            out << uint32_t(a->getDesc().getPacked()) << ' ';
            for (auto child : a->getChildren())
                out << uint32_t(child->getDesc().getPacked()) << ':' << (child == sourcePtr) << ' ';
            out << '\n';
        }
        result.setNull();
        out << (path.empty() || !std::filesystem::exists(path)) << '\n';
    }
}

unsigned refs(IDownstreamCompiler* c)
{
    c->addRef();
    return c->release();
}
void registry(std::ostream& out)
{
    auto a = make(SLANG_PASS_THROUGH_GCC, 8);
    auto b = make(SLANG_PASS_THROUGH_CLANG, 9);
    auto c = make(SLANG_PASS_THROUGH_GCC, 10);
    auto d = make(SLANG_PASS_THROUGH_GCC, 8);
    auto e = make(SLANG_PASS_THROUGH_DXC, 3);
    {
        DownstreamCompilerSet set;
        auto snapshot = [&]
        {
            List<Desc> descriptions;
            set.getCompilerDescs(descriptions);
            List<IDownstreamCompiler*> values;
            set.getCompilers(values);
            out << values.getCount() << ' ' << set.hasCompiler(SLANG_PASS_THROUGH_GCC) << ' '
                << (set.getDefaultCompiler(SLANG_SOURCE_LANGUAGE_CPP) == a.get()) << ' '
                << (set.getCompiler(d->getDesc()) == d.get()) << ' ';
            for (auto& item : descriptions)
                out << int(item.type) << '.' << item.getVersionValue() << ' ';
            for (auto ptr : {a.get(), b.get(), c.get(), d.get(), e.get()})
                out << refs(ptr) << ' ';
            out << '\n';
        };
        set.addCompiler(a);
        set.addCompiler(b);
        set.addCompiler(c);
        set.addCompiler(e);
        set.setDefaultCompiler(SLANG_SOURCE_LANGUAGE_CPP, a);
        snapshot();
        set.addCompiler(d);
        snapshot();
        set.remove(SLANG_PASS_THROUGH_GCC);
        snapshot();
        set.clear();
        snapshot();
        set.addCompiler(a);
        snapshot();
    }
    out << refs(a) << ' ' << refs(b) << ' ' << refs(c) << ' ' << refs(d) << ' ' << refs(e) << '\n';
}
} // namespace
extern "C" size_t compareDownstream(
    IDownstreamCompiler* compiler,
    const char* base,
    char* dst,
    size_t size)
{
    std::ostringstream out;
    if (compiler)
        trace(out, compiler, base);
    else
    {
        auto native = make(SLANG_PASS_THROUGH_GCC, 8);
        trace(out, native, base);
        registry(out);
    }
    auto value = out.str();
    if (value.size() <= size)
        std::memcpy(dst, value.data(), value.size());
    return value.size();
}
