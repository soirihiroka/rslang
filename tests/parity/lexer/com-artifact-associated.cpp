// ABI comparisons for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-artifact-associated-impl.h"
#include "core/slang-castable.h"

#include <cstring>
#include <sstream>
#include <string>
using namespace Slang;
namespace
{
using D = ArtifactDiagnostic;
using Severity = D::Severity;
using Stage = D::Stage;
using Util = ArtifactDiagnosticUtil;

void text(std::ostream& out, TerminatedCharSlice s)
{
    out << s.count << ':';
    out.write(s.data, s.count);
    out << '/' << int(s.data[s.count]) << ' ';
}
void rows(std::ostream& out, IArtifactDiagnostics* d)
{
    out << d->getResult() << ' ' << d->getCount() << ' ';
    text(out, d->getRaw());
    for (Index i = 0; i < d->getCount(); ++i)
    {
        auto& row = *d->getAt(i);
        out << int(row.severity) << ' ' << int(row.stage) << ' ' << row.location.line << ' '
            << row.location.column << ' ';
        text(out, row.filePath);
        text(out, row.code);
        text(out, row.text);
    }
    out << '\n';
    for (auto stage : {Stage::Compile, Stage::Link})
    {
        Count counts[4];
        out << d->getCountByStage(stage, counts) << ' ';
        for (auto count : counts)
            out << count << ' ';
    }
    for (int i = 0; i < 5; ++i)
    {
        auto s = Severity(i);
        out << d->getCountAtLeastSeverity(s) << ' ' << d->getCountBySeverity(s) << ' '
            << d->hasOfAtLeastSeverity(s) << ' ';
    }
    ComPtr<ISlangBlob> blob;
    d->calcSummary(blob.writeRef());
    if (blob->getBufferSize())
        out.write((const char*)blob->getBufferPointer(), blob->getBufferSize());
    d->calcSimplifiedSummary(blob.writeRef());
    if (blob->getBufferSize())
        out.write((const char*)blob->getBufferPointer(), blob->getBufferSize());
    out << '\n';
}
void diagnostics(std::ostream& out, IArtifactDiagnostics* d)
{
    rows(out, d);
    d->setResult(SLANG_FAIL);
    d->setRaw(CharSlice("one\0x", 5));
    d->appendRaw(CharSlice("two\n"));
    d->appendRaw(CharSlice("three"));
    d->maybeAddNote(CharSlice("  "));
    d->maybeAddNote(CharSlice("note"));
    D entry;
    entry.stage = Stage::Link;
    entry.location = {17, 3};
    entry.code = TerminatedCharSlice("LNK");
    entry.text = TerminatedCharSlice("hello\0!", 7);
    for (auto severity : {Severity::Unknown, Severity::Warning, Severity::Warning})
    {
        entry.severity = severity;
        d->add(entry);
    }
    d->requireErrorDiagnostic();
    rows(out, d);
    auto clone = static_cast<IArtifactDiagnostics*>(d->clone(IArtifactDiagnostics::getTypeGuid()));
    out << clone->addRef() << ' ' << (d->clone(ISlangBlob::getTypeGuid()) == nullptr) << ' ';
    d->removeAt(0);
    d->removeBySeverity(Severity::Warning);
    d->removeBySeverity(Severity::Error);
    d->requireErrorDiagnostic();
    d->requireErrorDiagnostic();
    rows(out, d);
    d->reset();
    d->maybeAddNote(CharSlice("ignored"));
    rows(out, d);
    rows(out, clone);
    out << clone->release() << '\n';
}

SlangResult parse(
    SliceAllocator& a,
    const UnownedStringSlice&,
    List<UnownedStringSlice>& fields,
    D& d)
{
    if (fields.getCount() < 3)
        return SLANG_FAIL;
    d.code = a.allocate(fields[0]);
    d.text = a.allocate(fields[2]);
    return Util::splitPathLocation(a, fields[1], d);
}

void populate(IArtifactDiagnostics* d, const char* input)
{
    SliceAllocator a;
    Util::parseColonDelimitedDiagnostics(a, UnownedStringSlice(input), 1, parse, d);
}

ArtifactPostEmitMetadata* metadataFixture(bool filled)
{
    auto m = new ArtifactPostEmitMetadata;
    m->addRef();
    if (!filled)
        return m;
    m->m_debugBuildIdentifier = "debug-42";
    m->m_usesBindlessResourceHeap = true;
    m->m_exportedFunctionMangledNames.add(String("_S4main"));
    m->m_exportedFunctionMangledNames.add(String());
    m->m_exportedFunctionMangledNames.add(String(UnownedStringSlice("an\0id", 5)));
    m->m_usedBindings.add(ShaderBindingRange{slang::ShaderResource, 1, 3, 2});
    m->m_usedBindings.add(ShaderBindingRange{slang::ConstantBuffer, 2, 8, 0});
    m->m_coverageCounterCount = 9;
    m->m_coverageCounterByteWidth = 8;
    CoverageTracingEntry e;
    m->m_coverageEntries.add(e);
    e.file = "src/test.slang";
    e.line = 16;
    e.counterIndex = 4;
    e.kind = slang::CoverageEntryKind::Branch;
    e.counterMode = slang::CoverageCounterMode::Boolean;
    e.startColumn = 3;
    e.endLine = 20;
    e.endColumn = 9;
    e.functionName = "main";
    e.functionMangledName = "_S4main";
    e.branchSiteID = 8;
    e.branchArmID = 11;
    e.branchArmKind = slang::CoverageBranchArmKind::DefaultArm;
    m->m_coverageEntries.add(e);
    SyntheticResourceRecord r;
    m->m_syntheticResources.add(r);
    r.id = 1;
    r.bindingType = slang::BindingType::MutableRawBuffer;
    r.arraySize = ~uint32_t(0);
    r.scope = slang::SyntheticResourceScope::EntryPoint;
    r.access = slang::SyntheticResourceAccess::ReadWrite;
    r.entryPointIndex = 4;
    r.space = 6;
    r.binding = 7;
    r.uniformOffset = 64;
    r.uniformStride = 8;
    r.debugName = "coverage";
    r.bindlessIndex = 14;
    m->m_syntheticResources.add(r);
    r.space = 3;
    m->m_syntheticResources.add(r);
    m->m_cooperativeMatrixTypes.add(
        slang::CooperativeMatrixType{
            SLANG_SCALAR_TYPE_FLOAT32,
            SLANG_SCOPE_WAVE,
            8,
            16,
            SLANG_COOPERATIVE_MATRIX_USE_B});
    m->m_cooperativeMatrixCombinations.add(
        slang::CooperativeMatrixCombination{
            1,
            2,
            3,
            SLANG_SCALAR_TYPE_FLOAT32,
            SLANG_SCALAR_TYPE_UINT32,
            SLANG_SCALAR_TYPE_FLOAT32,
            SLANG_SCALAR_TYPE_UINT32,
            true,
            SLANG_SCOPE_THREAD_GROUP});
    m->m_cooperativeVectorTypes.add(
        slang::CooperativeVectorTypeUsageInfo{SLANG_SCALAR_TYPE_UINT32, 32, true});
    m->m_cooperativeVectorCombinations.add(
        slang::CooperativeVectorCombination{
            SLANG_SCALAR_TYPE_UINT32,
            SLANG_SCALAR_TYPE_FLOAT32,
            4,
            SLANG_SCALAR_TYPE_FLOAT32,
            SLANG_SCALAR_TYPE_UINT32,
            SLANG_SCALAR_TYPE_FLOAT32,
            true});
    return m;
}
template<typename T, typename Get>
void sizes(std::ostream& out, Get get)
{
    out << get(nullptr) << ' ';
    for (size_t n = 0; n <= sizeof(T) + 8; n++)
    {
        struct Slot
        {
            T value;
            unsigned char canary[8];
        } slot, second;
        std::memset(&slot, 0xa5, sizeof(slot));
        slot.value.structSize = n;
        auto status = get(&slot.value);
        std::memset(&second, 0x5a, sizeof(second));
        second.value.structSize = n;
        get(&second.value);
        auto other = reinterpret_cast<const unsigned char*>(&second);
        out << status << '/';
        // Record the changed byte positions. Never inspect a partially written pointer as a
        // pointer.
        auto bytes = reinterpret_cast<const unsigned char*>(&slot);
        for (size_t i = sizeof(size_t); i < sizeof(slot); i++)
            if (bytes[i] == other[i])
                out << i << ',';
        out << ' ';
    }
    out << '\n';
}

const char* str(const char* s)
{
    return s ? s : "<null>";
}
void inspectMetadata(std::ostream& out, IArtifactPostEmitMetadata* m)
{
    using namespace slang;
    auto b = as<IBindlessResourceMetadata>(m);
    auto c = as<ICoverageTracingMetadata>(m);
    auto r = as<ISyntheticResourceMetadata>(m);
    auto t = as<ICooperativeTypesMetadata>(m);
    out << str(m->getDebugBuildIdentifier()) << ' ' << b->usesBindlessResourceHeap() << ' ';
    for (auto face :
         {(ISlangCastable*)m,
          (ISlangCastable*)b,
          (ISlangCastable*)c,
          (ISlangCastable*)r,
          (ISlangCastable*)t})
    {
        for (auto id :
             {ISlangUnknown::getTypeGuid(),
              ISlangCastable::getTypeGuid(),
              IMetadata::getTypeGuid(),
              IArtifactPostEmitMetadata::getTypeGuid(),
              IBindlessResourceMetadata::getTypeGuid(),
              ICoverageTracingMetadata::getTypeGuid(),
              ISyntheticResourceMetadata::getTypeGuid(),
              ICooperativeTypesMetadata::getTypeGuid(),
              ArtifactPostEmitMetadata::getTypeGuid(),
              ISlangBlob::getTypeGuid()})
        {
            void* p = m;
            auto status = face->queryInterface(id, &p);
            out << status << ' ' << (p == m) << ' ' << (face->castAs(id) == p) << ' '
                << (face->castAs(id) != nullptr) << ' ';
            if (SLANG_SUCCEEDED(status))
                out << static_cast<ISlangUnknown*>(p)->release() << ' ';
        }
    }
    out << '\n';
    for (auto range : m->getUsedBindingRanges())
        out << int(range.category) << ' ' << range.spaceIndex << ' ' << range.registerIndex << ' '
            << range.registerCount << ' ';
    for (auto category :
         {SLANG_PARAMETER_CATEGORY_CONSTANT_BUFFER, SLANG_PARAMETER_CATEGORY_SHADER_RESOURCE})
        for (unsigned space : {1, 2})
            for (SlangUInt reg :
                 {SlangUInt(2),
                  SlangUInt(3),
                  SlangUInt(4),
                  SlangUInt(5),
                  SlangUInt(8),
                  ~SlangUInt(0)})
            {
                bool result = false;
                out << m->isParameterLocationUsed(category, space, reg, result) << ' ' << result
                    << ' ';
            }
    out << '\n' << c->getCounterCount() << ' ' << c->getEntryCount() << ' ';
    CoverageBufferInfo buf;
    out << c->getBufferInfo(&buf) << ' ' << buf.space << ' ' << buf.binding << ' '
        << buf.elementByteWidth << ' ';
    sizes<CoverageBufferInfo>(out, [&](CoverageBufferInfo* v) { return c->getBufferInfo(v); });
    sizes<CoverageEntryInfo>(out, [&](CoverageEntryInfo* v) { return c->getEntryInfo(1, v); });
    for (uint32_t i = 0; i <= c->getEntryCount(); i++)
    {
        CoverageEntryInfo e;
        out << c->getEntryInfo(i, &e) << ' ' << str(e.file) << ' ' << e.line << ' '
            << e.counterIndex << ' ' << int(e.kind) << ' ' << int(e.counterMode) << ' '
            << e.startColumn << ' ' << e.endLine << ' ' << e.endColumn << ' ' << str(e.functionName)
            << ' ' << str(e.functionMangledName) << ' ' << e.branchSiteID << ' ' << e.branchArmID
            << ' ' << int(e.branchArmKind) << '\n';
    }
    out << r->getResourceCount() << ' ' << r->findResourceIndexByID(1, nullptr) << ' ';
    for (uint32_t id : {0, 1, 4})
    {
        uint32_t index = 42;
        out << r->findResourceIndexByID(id, &index) << ' ' << index << ' ';
    }
    sizes<SyntheticResourceInfo>(
        out,
        [&](SyntheticResourceInfo* v) { return r->getResourceInfo(1, v); });
    for (uint32_t i = 0; i <= r->getResourceCount(); i++)
    {
        SyntheticResourceInfo e;
        out << r->getResourceInfo(i, &e) << ' ' << e.id << ' ' << int(e.bindingType) << ' '
            << e.arraySize << ' ' << int(e.scope) << ' ' << int(e.access) << ' '
            << e.entryPointIndex << ' ' << e.space << ' ' << e.binding << ' ' << e.uniformOffset
            << ' ' << e.uniformStride << ' ' << str(e.debugName) << ' ' << e.bindlessIndex << '\n';
    }
    out << t->getCooperativeMatrixTypeCount() << ' ' << t->getCooperativeMatrixCombinationCount()
        << ' ' << t->getCooperativeVectorTypeCount() << ' '
        << t->getCooperativeVectorCombinationCount() << '\n';
    out << t->getCooperativeMatrixTypeByIndex(0, nullptr) << ' '
        << t->getCooperativeMatrixCombinationByIndex(0, nullptr) << ' '
        << t->getCooperativeVectorTypeByIndex(0, nullptr) << ' '
        << t->getCooperativeVectorCombinationByIndex(0, nullptr) << '\n';
    for (SlangUInt i : {0, 1})
    {
        CooperativeMatrixType a;
        CooperativeMatrixCombination b1;
        CooperativeVectorTypeUsageInfo v;
        CooperativeVectorCombination w;
        out << t->getCooperativeMatrixTypeByIndex(i, &a) << ' ' << a.componentType << ' ' << a.scope
            << ' ' << a.rowCount << ' ' << a.columnCount << ' ' << a.use << '\n';
        out << t->getCooperativeMatrixCombinationByIndex(i, &b1) << ' ' << b1.m << ' ' << b1.n
            << ' ' << b1.k << ' ' << b1.componentTypeA << ' ' << b1.componentTypeB << ' '
            << b1.componentTypeC << ' ' << b1.componentTypeResult << ' ' << b1.saturate << ' '
            << b1.scope << '\n';
        out << t->getCooperativeVectorTypeByIndex(i, &v) << ' ' << v.componentType << ' '
            << v.maxSize << ' ' << v.usedForTrainingOp << '\n';
        out << t->getCooperativeVectorCombinationByIndex(i, &w) << ' ' << w.inputType << ' '
            << w.inputInterpretation << ' ' << w.inputPackingFactor << ' ' << w.matrixInterpretation
            << ' ' << w.biasInterpretation << ' ' << w.resultType << ' ' << w.transpose << '\n';
    }
    List<String> copies;
    for (auto& name : m->getExportedFunctionMangledNames())
        copies.add(name);
    out << m->release() << ' ';
    for (auto& name : copies)
    {
        out << name.getLength() << ' ';
        out.write(name.getBuffer(), name.getLength());
    }
    out << '\n';
}
} // namespace

extern "C" size_t compareArtifactAssociated(
    IArtifactDiagnostics* d,
    IArtifactPostEmitMetadata* m,
    const char* input,
    bool filled,
    char* dst,
    size_t size)
{
    std::ostringstream out;
    ComPtr<IArtifactDiagnostics> native;
    if (!d)
    {
        native = ArtifactDiagnostics::create();
        populate(native, input);
        d = native;
        m = metadataFixture(filled);
    }
    diagnostics(out, d);
    inspectMetadata(out, m);
    auto result = out.str();
    if (result.size() <= size)
        std::memcpy(dst, result.data(), result.size());
    return result.size();
}
