#include "compiler-core/slang-include-system.h"
#include "core/slang-blob.h"
#include "slang.h"

#include <iostream>
#include <string>
#include <string_view>
#include <vector>

void writeHex(Slang::UnownedStringSlice bytes);

namespace
{
using namespace Slang;

constexpr SlangResult denied = SLANG_MAKE_ERROR(SLANG_FACILITY_WIN_API, 5);

struct FixtureFile
{
    std::string_view path;
    const char* identity;
    std::string_view data = "head";
};

constexpr FixtureFile files[] = {
    {"app/shared.h", "local-id"},
    {"lib/shared.h", "lib-id"},
    {"lib/directory", "dir-file"},
    {"sdk/extra.h", "extra-id"},
    {"/absolute.h", "abs-id"},
    {"\\root.h", "backslash-id"},
    {"plain.h", "plain-id"},
    {"app/raw.h", "bom-id", "\xef\xbb\xbf" "data"},
    {"alt/raw.h", "bom-id", "\xef\xbb\xbf" "data"},
    {"app/late.h", "late-id", "\xef\xbb\xbf" "late"},
    {"app/fail.h", "fail-id"},
    {"app/noid.h", ""},
    {"app/identity-error.h", nullptr},
    {"./unsimplified", "literal-id"},
};

const FixtureFile* find(std::string_view path)
{
    for (const auto& file : files)
        if (file.path == path)
            return &file;
    return nullptr;
}

struct FixtureFileSystem : ISlangFileSystemExt
{
    std::vector<std::string> trace;

    SLANG_NO_THROW SlangResult SLANG_MCALL queryInterface(const SlangUUID&, void**) override
    {
        return SLANG_E_NO_INTERFACE;
    }
    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override { return 1; }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return 1; }
    SLANG_NO_THROW void* SLANG_MCALL castAs(const SlangUUID&) override { return nullptr; }
    SLANG_NO_THROW void SLANG_MCALL clearCache() override {}
    SLANG_NO_THROW OSPathKind SLANG_MCALL getOSPathKind() override { return OSPathKind::None; }
    SLANG_NO_THROW SlangResult SLANG_MCALL
    enumeratePathContents(const char*, FileSystemContentsCallBack, void*) override
    {
        return SLANG_E_NOT_IMPLEMENTED;
    }

    SLANG_NO_THROW SlangResult SLANG_MCALL calcCombinedPath(
        SlangPathType type, const char* from, const char* path, ISlangBlob** out) override
    {
        const bool file = type == SLANG_PATH_TYPE_FILE;
        trace.push_back(std::string("combine:") + (file ? "f:" : "d:") + from + ":" + path);
        if (std::string_view(path) == "empty-combination")
        {
            *out = nullptr;
            return SLANG_OK;
        }
        std::string prefix = from;
        if (file)
        {
            auto slash = prefix.find_last_of('/');
            prefix = slash == std::string::npos ? "" : prefix.substr(0, slash);
        }
        auto combined = prefix.empty() ? std::string(path) : prefix + '/' + path;
        *out = StringBlob::create(String(combined.c_str())).detach();
        return SLANG_OK;
    }

    SLANG_NO_THROW SlangResult SLANG_MCALL
    getPath(PathKind kind, const char* path, ISlangBlob** out) override
    {
        trace.push_back(std::string("simplify:") + path);
        if (kind != PathKind::Simplified || std::string_view(path) == "./unsimplified")
            return SLANG_E_NOT_IMPLEMENTED;
        if (std::string_view(path) == "app/x/../shared.h")
            path = "app/shared.h";
        *out = StringBlob::create(String(path)).detach();
        return SLANG_OK;
    }

    SLANG_NO_THROW SlangResult SLANG_MCALL
    getPathType(const char* path, SlangPathType* type) override
    {
        trace.push_back(std::string("type:") + path);
        if (std::string_view(path) == "app/denied.h")
            return denied;
        if (std::string_view(path) == "app/directory")
        {
            *type = SLANG_PATH_TYPE_DIRECTORY;
            return SLANG_OK;
        }
        if (!find(path))
            return SLANG_E_NOT_FOUND;
        *type = SLANG_PATH_TYPE_FILE;
        return SLANG_OK;
    }

    SLANG_NO_THROW SlangResult SLANG_MCALL
    getFileUniqueIdentity(const char* path, ISlangBlob** out) override
    {
        trace.push_back(std::string("identity:") + path);
        const auto* file = find(path);
        if (!file || !file->identity)
            return denied;
        *out = StringBlob::create(String(file->identity)).detach();
        return SLANG_OK;
    }

    SLANG_NO_THROW SlangResult SLANG_MCALL loadFile(const char* path, ISlangBlob** out) override
    {
        trace.push_back(std::string("load:") + path);
        if (std::string_view(path) == "app/fail.h")
        {
            *out = RawBlob::create("partial", 7).detach();
            return denied;
        }
        const auto* file = find(path);
        if (!file)
            return denied;
        *out = RawBlob::create(file->data.data(), file->data.size()).detach();
        return 7;
    }
};

void writePath(const PathInfo& path)
{
    std::cout << '\t' << int(path.type) << '\t';
    writeHex(path.foundPath.getUnownedSlice());
    std::cout << '\t';
    writeHex(path.uniqueIdentity.getUnownedSlice());
}

void writeBlob(ISlangBlob* blob)
{
    if (!blob)
        std::cout << '-';
    else
        writeHex(UnownedStringSlice(
            static_cast<const char*>(blob->getBufferPointer()), blob->getBufferSize()));
}
} // namespace

void writeIncludeCases()
{
    using namespace Slang;
    using Mode = IncludeSystem::Mode;
    FixtureFileSystem fs;
    SearchDirectoryList inherited;
    inherited.searchDirectories.add(SearchDirectory("sdk"));
    SearchDirectoryList directories;
    directories.parent = &inherited;
    directories.searchDirectories.add(SearchDirectory("missing"));
    directories.searchDirectories.add(SearchDirectory("lib"));
    SourceManager manager;
    manager.initialize(nullptr, nullptr);
    auto* late = manager.createSourceFileWithSize(PathInfo::makeNormal("app/late.h", "late-id"), 7);
    manager.addSourceFile("late-id", late);
    auto* fail = manager.createSourceFileWithSize(PathInfo::makeNormal("app/fail.h", "fail-id"), 4);
    manager.addSourceFile("fail-id", fail);

    IncludeSystem includes(&directories, &fs, &manager);
    auto search = [&](const char* target, const char* base, Mode mode)
    {
        auto result = PathInfo::makeNormal("previous", "previous-id");
        const auto status = includes.findFile(target, base, result, mode);
        std::cout << "find\t" << status;
        writePath(result);
        std::cout << '\n';
    };
    search("shared.h", "app/main.slang", Mode::Quote);
    search("shared.h", "app/main.slang", Mode::System);
    search("x/../shared.h", "app/main.slang", Mode::Quote);
    search("extra.h", "app/main.slang", Mode::System);
    search("/absolute.h", "app/main.slang", Mode::System);
    search("\\root.h", "app/main.slang", Mode::Quote);
    search("plain.h", "", Mode::Quote);
    search("./unsimplified", "", Mode::Quote);
    search("directory", "app/main.slang", Mode::Quote);
    search("denied.h", "app/main.slang", Mode::Quote);
    search("noid.h", "app/main.slang", Mode::Quote);
    search("identity-error.h", "app/main.slang", Mode::Quote);
    search("empty-combination", "app/main.slang", Mode::Quote);
    search("unavailable.h", "app/main.slang", Mode::Quote);

    IncludeSystem withoutManager(&directories, &fs);
    auto load = [&](IncludeSystem& system, const char* path, const char* identity)
    {
        auto blob = RawBlob::create("prior", 5);
        SourceFile* file = late;
        auto status = system.loadFile(PathInfo::makeNormal(path, identity), blob, file);
        std::cout << "load\t" << status << '\t';
        writeBlob(blob);
        std::cout << '\t';
        if (file)
            writeHex(file->getPathInfo().foundPath.getUnownedSlice());
        else
            std::cout << '-';
        std::cout << '\n';
    };
    load(includes, "app/raw.h", "bom-id");
    load(includes, "app/late.h", "late-id");
    load(includes, "app/late.h", "late-id");
    load(includes, "app/fail.h", "fail-id");
    load(includes, "app/absent.h", "absent-id");

    SourceManager child;
    child.initialize(&manager, nullptr);
    IncludeSystem childIncludes(&directories, &fs, &child);
    load(childIncludes, "alt/raw.h", "bom-id");
    load(withoutManager, "app/raw.h", "bom-id");
    load(withoutManager, "app/fail.h", "fail-id");
    load(withoutManager, "app/absent.h", "absent-id");

    PathInfo path;
    ComPtr<ISlangBlob> blob;
    auto status = withoutManager.findAndLoadFile("shared.h", "app/main.slang", path, blob);
    std::cout << "find and load\t" << status;
    writePath(path);
    std::cout << '\t';
    writeBlob(blob);
    std::cout << '\n' << "counts\t" << manager.getSourceFiles().getCount()
              << '\t' << child.getSourceFiles().getCount() << '\n';
    for (const auto& call : fs.trace)
        std::cout << call << '\n';
}
