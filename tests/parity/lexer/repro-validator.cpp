#include "slang/slang-repro-validator.h"
#include "slang/slang-repro.h"

#include <cstddef>
#include <cstring>

using namespace Slang;

extern "C" void getNativeReproLayout(size_t* out)
{
    using Repro = ReproUtil;
    const size_t layout[] = {
        sizeof(Repro::RequestState),
        alignof(Repro::RequestState),
        offsetof(Repro::RequestState, files),
        offsetof(Repro::RequestState, sourceFiles),
        offsetof(Repro::RequestState, targetRequests),
        offsetof(Repro::RequestState, searchPaths),
        offsetof(Repro::RequestState, preprocessorDefinitions),
        offsetof(Repro::RequestState, pathInfoMap),
        offsetof(Repro::RequestState, translationUnits),
        offsetof(Repro::RequestState, entryPoints),
        offsetof(Repro::RequestState, areHLSLMethodsMutatingByDefault),
        sizeof(Repro::FileState),
        sizeof(Repro::PathInfoState),
        offsetof(Repro::PathInfoState, file),
        sizeof(Repro::SourceFileState),
        offsetof(Repro::SourceFileState, foundPath),
        sizeof(Repro::TargetRequestState),
        offsetof(Repro::TargetRequestState, outputStates),
        sizeof(Repro::EntryPointState),
        offsetof(Repro::EntryPointState, profile),
        offsetof(Repro::EntryPointState, translationUnitIndex),
        sizeof(Repro::TranslationUnitRequestState),
        offsetof(Repro::TranslationUnitRequestState, sourceFiles),
        sizeof(Profile),
        alignof(Profile),
        offsetof(Profile, raw),
    };
    memcpy(out, layout, sizeof(layout));
}

extern "C" size_t getNativeReproValidatorCase(
    uint32_t kind,
    void* out,
    size_t capacity,
    bool* accepted)
{
    using Repro = ReproUtil;
    OffsetContainer state;
    // Initialize the backing bytes, including alignment gaps between records.
    constexpr size_t storageSize = 16 * 1024;
    SLANG_RELEASE_ASSERT(state.allocateAndZero(storageSize, 1));
    state.m_dataSize = kStartOffset;
    auto request = state.newObject<Repro::RequestState>();
    auto file = state.newObject<Repro::FileState>();
    auto source = state.newObject<Repro::SourceFileState>();
    auto pathInfo = state.newObject<Repro::PathInfoState>();
    auto files = state.newArray<Offset32Ptr<Repro::FileState>>(1);
    auto sources = state.newArray<Offset32Ptr<Repro::SourceFileState>>(1);
    auto paths = state.newArray<Repro::PathAndPathInfo>(1);
    auto defines = state.newArray<Repro::StringPair>(1);
    auto targets = state.newArray<Repro::TargetRequestState>(1);
    auto outputs = state.newArray<Repro::OutputState>(1);
    auto units = state.newArray<Repro::TranslationUnitRequestState>(1);
    auto entries = state.newArray<Repro::EntryPointState>(1);
    auto strings = state.newArray<Offset32Ptr<OffsetString>>(2);

    auto name = state.newString("shader.slang");
    auto identity = state.newString("/data/shader.slang");
    auto contents = state.newString("void main() {}");
    char longPath[4096];
    memset(longPath, 'p', sizeof(longPath));
    auto byteLength251 = state.newString(UnownedStringSlice(longPath, 251));
    auto byteLength4096 = state.newString(UnownedStringSlice(longPath, sizeof(longPath)));
    auto module = state.newString("example");
    auto defineKey = state.newString("DEFINE");
    auto defineValue = state.newString("7");
    auto entry = state.newString("main");
    auto output = state.newString("out.bin");

    state[file]->uniqueIdentity = identity;
    state[file]->uniqueName = name;
    state[file]->foundPath = name;
    state[file]->canonicalPath = identity;
    state[file]->contents = contents;
    state[source]->file = file;
    state[source]->foundPath = name;
    state[pathInfo]->file = file;
    state[files[0]] = file;
    state[sources[0]] = source;
    state[paths[0]].path = name;
    state[paths[0]].pathInfo = pathInfo;
    state[defines[0]].first = defineKey;
    state[defines[0]].second = defineValue;
    state[outputs[0]].entryPointIndex = 0;
    state[outputs[0]].outputPath = output;
    state[targets[0]].outputStates = outputs;
    state[units[0]].moduleName = module;
    state[units[0]].preprocessorDefinitions = defines;
    state[units[0]].sourceFiles = sources;
    state[entries[0]].name = entry;
    state[entries[0]].translationUnitIndex = 0;
    state[entries[0]].specializationArgStrings = strings;
    state[strings[0]] = byteLength251;
    state[strings[1]] = byteLength4096;

    state[request]->files = files;
    state[request]->sourceFiles = sources;
    state[request]->targetRequests = targets;
    state[request]->searchPaths = strings;
    state[request]->pathInfoMap = paths;
    state[request]->preprocessorDefinitions = defines;
    state[request]->translationUnits = units;
    state[request]->entryPoints = entries;

    switch (kind)
    {
    case 0:
    case 1:
        break;
    case 2:
        ++state[request]->targetRequests.m_data.m_offset;
        break;
    case 3:
        state[request]->targetRequests.m_count = 0xffffffff;
        break;
    case 4:
        state[strings[0]].m_offset = 0;
        break;
    case 5:
        state.getData()[byteLength251.m_offset + 252] = '!';
        break;
    case 6:
        {
            auto duplicate = state.newObject<Repro::FileState>();
            auto identityCopy = state.newString("/data/shader.slang");
            state[duplicate]->uniqueName = name;
            state[duplicate]->uniqueIdentity = identityCopy;
            state[pathInfo]->file = duplicate;
            break;
        }
    case 7:
        {
            auto duplicates = state.newArray<Repro::PathAndPathInfo>(2);
            auto nameCopy = state.newString("shader.slang");
            state[duplicates[0]] = state[paths[0]];
            state[duplicates[1]].path = nameCopy;
            state[duplicates[1]].pathInfo = pathInfo;
            state[request]->pathInfoMap = duplicates;
            break;
        }
    case 8:
        state[pathInfo]->loadFileResult = Repro::PathInfoState::CompressedResult::CountOf;
        break;
    case 9:
        state[file]->uniqueName.m_offset = 0;
        break;
    case 10:
        state[pathInfo]->pathType = SlangPathType(99);
        break;
    case 11:
        state[file]->contents.m_offset = 0;
        break;
    case 12:
        state[entries[0]].translationUnitIndex = 1;
        break;
    case 13:
        state[outputs[0]].entryPointIndex = -1;
        break;
    case 14:
        state[outputs[0]].entryPointIndex = 1;
        break;
    case 15:
        state[defines[0]].first.m_offset = 0;
        break;
    case 16:
        state[request]->searchPaths.m_count = 0;
        state[strings[0]].m_offset = 0;
        break;
    case 17:
        state[paths[0]].pathInfo.m_offset = 0;
        break;
    case 18:
        state[request]->searchPaths.m_count = 0;
        state[request]->searchPaths.m_data.m_offset = 0xffffffff;
        break;
    case 19:
        state[sources[0]].m_offset = 0xffffffff;
        break;
    case 20:
        {
            auto emptyIdentity = state.newString(UnownedStringSlice("", size_t(0)));
            state[file]->uniqueIdentity = emptyIdentity;
            break;
        }
    case 21:
        {
            auto* shortLength = static_cast<uint8_t*>(state.allocate(1));
            *shortLength = 255;
            state[strings[0]].m_offset = state.getOffset(shortLength);
            break;
        }
    default:
        return 0;
    }

    SLANG_RELEASE_ASSERT(state.getDataCount() <= storageSize);
    // Placement construction can leave native padding unspecified.
    auto clearGap = [&](uint32_t record, size_t begin, size_t end)
    { memset(state.getData() + record + begin, 0, end - begin); };
    using Request = Repro::RequestState;
    using Entry = Repro::EntryPointState;
    using Target = Repro::TargetRequestState;
    using Source = Repro::SourceFileState;
    using Info = Repro::PathInfoState;
    clearGap(
        request.m_offset,
        offsetof(Request, shouldDumpIntermediates) + sizeof(bool),
        offsetof(Request, lineDirectiveMode));
    clearGap(
        request.m_offset,
        offsetof(Request, legacyAllowGLSLInput) + sizeof(bool),
        offsetof(Request, searchPaths));
    clearGap(
        request.m_offset,
        offsetof(Request, obfuscateCode) + sizeof(bool),
        offsetof(Request, pathInfoMap));
    clearGap(
        request.m_offset,
        offsetof(Request, areHLSLMethodsMutatingByDefault) + sizeof(bool),
        sizeof(Request));
    clearGap(source.m_offset, sizeof(Slang::PathInfo::Type), offsetof(Source, foundPath));
    clearGap(
        pathInfo.m_offset,
        offsetof(Info, getCanonicalPathResult) + sizeof(Info::CompressedResult),
        offsetof(Info, file));
    auto clearProfileTail = [&](uint32_t record, size_t profileOffset)
    {
        clearGap(
            record,
            profileOffset + offsetof(Profile, raw) + sizeof(Profile::RawVal),
            profileOffset + sizeof(Profile));
    };
    clearProfileTail(targets[0].m_offset, offsetof(Target, profile));
    clearProfileTail(entries[0].m_offset, offsetof(Entry, profile));
    clearGap(entries[0].m_offset, sizeof(Offset32Ptr<OffsetString>), offsetof(Entry, profile));
    clearGap(
        entries[0].m_offset,
        offsetof(Entry, specializationArgStrings) +
            sizeof(state[entries[0]].specializationArgStrings),
        sizeof(Entry));
    clearGap(
        targets[0].m_offset,
        offsetof(Target, outputStates) + sizeof(state[targets[0]].outputStates),
        sizeof(Target));

    const size_t size =
        kind == 1 ? kStartOffset + sizeof(Repro::RequestState) - 1 : state.getDataCount();
    List<uint8_t> native;
    native.addRange(state.getData(), size);
    *accepted = isReproStateValid(native);
    if (capacity >= size)
        memcpy(out, native.getBuffer(), size);
    return size;
}
