// Native GCC, Clang and Metal probes at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-artifact-associated-impl.h"
#include "compiler-core/slang-artifact-desc-util.h"
#include "compiler-core/slang-artifact-impl.h"
#include "compiler-core/slang-artifact-representation-impl.h"
#include "compiler-core/slang-gcc-compiler-util.h"
#include "compiler-core/slang-metal-compiler.h"

#include <cstring>
#include <sstream>

using namespace Slang;
namespace
{
using G = GCCDownstreamCompilerUtil;
using Opt = DownstreamCompileOptions;
using F = IOSFileArtifactRepresentation;
size_t finish(const std::ostringstream& out, char* dst, size_t size)
{
    auto s = out.str();
    if (s.size() <= size)
        std::memcpy(dst, s.data(), s.size());
    return s.size();
}
void records(std::ostream& out, IArtifactDiagnostics* d)
{
    out << d->getResult() << ' ' << d->getCount() << '\n';
    for (Index i = 0; i < d->getCount(); ++i)
    {
        auto row = d->getAt(i);
        out << int(row->stage) << ' ' << int(row->severity) << ' ' << row->location.line << ' '
            << row->location.column << ' ';
        for (auto s : {row->filePath, row->code, row->text})
        {
            out << s.count << ':';
            out.write(s.data, s.count);
        }
        out << '\n';
    }
    ComPtr<ISlangBlob> summary;
    d->calcSimplifiedSummary(summary.writeRef());
    if (summary->getBufferSize())
        out.write((const char*)summary->getBufferPointer(), summary->getBufferSize());
}
ComPtr<IArtifact> source(const char* path, bool cpp)
{
    auto artifact = Artifact::create(
        ArtifactDesc::make(ArtifactKind::Source, cpp ? ArtifactPayload::Cpp : ArtifactPayload::C));
    artifact->addRepresentation(
        OSFileArtifactRepresentation::create(
            F::Kind::Reference,
            UnownedStringSlice(path),
            nullptr));
    return artifact;
}
} // namespace
extern "C" size_t gccDiagnosticRows(
    const char* input,
    size_t count,
    int code,
    IArtifactDiagnostics* supplied,
    char* dst,
    size_t size)
{
    std::ostringstream out;
    auto d = ArtifactDiagnostics::create();
    if (!supplied)
    {
        ExecuteResult result;
        result.standardError = String(UnownedStringSlice(input, count));
        result.resultCode = code;
        G::parseOutput(result, d);
        supplied = d;
    }
    records(out, supplied);
    return finish(out, dst, size);
}
extern "C" size_t gccArguments(const Opt* options, char* dst, size_t size)
{
    CommandLine line;
    std::ostringstream out;
    out << G::calcArgs(*options, line) << '\n';
    for (auto& arg : line.m_args)
    {
        out.write(arg.getBuffer(), arg.getLength());
        out.put(0);
    }
    return finish(out, dst, size);
}
extern "C" size_t gccVersion(const char* text, const char* prefix, char* dst, size_t size)
{
    DownstreamCompilerDesc desc;
    std::ostringstream out;
    out << G::parseVersion(UnownedStringSlice(text), UnownedStringSlice(prefix), desc) << ' '
        << desc.version.m_major << ' ' << desc.version.m_minor << ' ' << desc.version.m_patch;
    return finish(out, dst, size);
}
extern "C" size_t gccCompileFixture(
    IDownstreamCompiler* compiler,
    const char* exe,
    const char* path,
    bool cpp,
    char* dst,
    size_t size)
{
    std::ostringstream out;
    ComPtr<IDownstreamCompiler> native;
    if (!compiler)
    {
        if (SLANG_FAILED(G::createCompiler(ExecutableLocation(String(exe)), native)))
            return 0;
        compiler = native;
    }
    auto desc = compiler->getDesc();
    out << int(desc.type) << ' ' << desc.getVersionValue() << '\n';
    Opt options;
    options.sourceLanguage = cpp ? SLANG_SOURCE_LANGUAGE_CPP : SLANG_SOURCE_LANGUAGE_C;
    auto a = source(path, cpp);
    auto p = a.get();
    options.sourceArtifacts = makeSlice(&p, 1);
    ComPtr<IArtifact> result;
    out << compiler->compile(options, result.writeRef()) << '\n';
    if (result)
    {
        records(out, findAssociatedRepresentation<IArtifactDiagnostics>(result));
        auto file = findRepresentation<F>(result);
        if (file)
        {
            CommandLine line;
            line.setExecutableLocation(
                ExecutableLocation(ExecutableLocation::Path, file->getPath()));
            ExecuteResult run;
            run.init();
            out << ProcessUtil::execute(line, run) << ' ' << run.resultCode << '\n'
                << run.standardOutput.getBuffer() << run.standardError.getBuffer();
        }
    }
    return finish(out, dst, size);
}
extern "C" size_t metalAdapter(
    IDownstreamCompiler* supplied,
    const char* dir,
    const char* input,
    char* dst,
    size_t size)
{
    DownstreamCompilerSet set;
    std::ostringstream out;
    if (!supplied)
    {
        if (SLANG_FAILED(MetalDownstreamCompilerUtil::locateCompilers(String(dir), nullptr, &set)))
            return 0;
        List<IDownstreamCompiler*> compilers;
        set.getCompilers(compilers);
        if (compilers.getCount() != 1)
            return 0;
        supplied = compilers[0];
    }
    auto desc = supplied->getDesc();
    out << int(desc.type) << ' ' << desc.getVersionValue() << ' ' << supplied->isFileBased() << ' ';
    auto from = ArtifactDescUtil::makeDescForCompileTarget(SLANG_METAL_LIB);
    auto to = ArtifactDescUtil::makeDescForCompileTarget(SLANG_METAL_LIB_ASM);
    auto a = Artifact::create(from);
    a->addRepresentation(
        OSFileArtifactRepresentation::create(
            F::Kind::Reference,
            UnownedStringSlice(input),
            nullptr));
    out << supplied->canConvert(from, to) << ' ' << supplied->canConvert(to, from) << ' ';
    ComPtr<IArtifact> result;
    out << supplied->convert(a, to, result.writeRef()) << ' ';
    if (result)
    {
        ComPtr<ISlangBlob> blob;
        out << result->loadBlob(ArtifactKeep::No, blob.writeRef()) << ' ';
        if (blob)
            out.write((const char*)blob->getBufferPointer(), blob->getBufferSize());
    }
    Opt o;
    o.version.identifier = 0;
    out << supplied->compile(o, result.writeRef()) << ' ' << (result.get() != nullptr);
    return finish(out, dst, size);
}

extern "C" size_t gccProductRetention(const char* module, char* dst, size_t size)
{
    auto a = source("first.c", false);
    auto b = source("second.c", false);
    std::ostringstream out;
    auto refs = [](IArtifact* p)
    {
        p->addRef();
        return p->release();
    };
    Opt o;
    o.modulePath = TerminatedCharSlice(module);
    o.targetType = SLANG_OBJECT_CODE;
    List<ComPtr<IArtifact>> products;
    products.add(a);
    products.add(b);
    for (uint32_t flags : {0, 2, 2, 0})
    {
        out << G::calcCompileProducts(o, flags, nullptr, products) << ' ' << products.getCount()
            << ' ' << refs(a) << ' ' << refs(b) << '\n';
    }
    return finish(out, dst, size);
}
