#include "core/slang-file-system.h"
#include "core/slang-implicit-directory-collector.h"
#include "core/slang-memory-file-system.h"

#include <algorithm>
#include <cstring>
#include <iomanip>
#include <sstream>
#include <string>
#include <utility>
#include <vector>

using namespace Slang;

namespace
{
void printBlob(std::ostringstream& out, SlangResult status, ISlangBlob* blob)
{
    out << status << ':';
    if (blob)
    {
        out << blob->getBufferSize() << ':';
        const auto* bytes = static_cast<const unsigned char*>(blob->getBufferPointer());
        for (size_t i = 0; i < blob->getBufferSize(); ++i)
            out << std::hex << std::setfill('0') << std::setw(2) << unsigned(bytes[i]);
        out << std::dec;
    }
    out << '\n';
}

struct DirectoryEntries
{
    std::vector<std::pair<std::string, SlangPathType>> items;

    static void report(SlangPathType kind, const char* name, void* user)
    {
        static_cast<DirectoryEntries*>(user)->items.emplace_back(name, kind);
    }

    void print(std::ostringstream& out, SlangResult status, bool sortNames = true)
    {
        if (sortNames)
            std::sort(items.begin(), items.end());
        out << status;
        for (const auto& [name, type] : items)
            out << ':' << type << ':' << name;
        out << '\n';
    }
};

void inspect(std::ostringstream& out, ISlangFileSystem* load, int flavor, const char* root)
{
    const bool relative = flavor == 4 || flavor == 5;
    const std::string base = relative ? "" : std::string(root) + '/';
    const auto target = base + "nested/data.bin";
    const auto alias = base + "nested/./data.bin";
    const auto directory = base + "nested";
    const auto missing = base + "nested/missing.bin";

    ComPtr<ISlangUnknown> unknown;
    ComPtr<ISlangCastable> castable;
    ComPtr<ISlangFileSystemExt> ext;
    ComPtr<ISlangMutableFileSystem> writable;
    void* unsupported = load;
    out << load->queryInterface(SLANG_IID_PPV_ARGS(unknown.writeRef())) << ':'
        << (unknown.get() == load) << ':'
        << load->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())) << ':'
        << load->queryInterface(SLANG_IID_PPV_ARGS(ext.writeRef())) << ':'
        << load->queryInterface(SLANG_IID_PPV_ARGS(writable.writeRef())) << ':'
        << load->queryInterface(ISlangSharedLibrary::getTypeGuid(), &unsupported) << ':'
        << (unsupported == load) << '\n';
    auto concrete = castable->castAs(CacheFileSystem::getTypeGuid());
    out << (castable->castAs(ISlangFileSystem::getTypeGuid()) == load) << ':'
        << (castable->castAs(ISlangFileSystemExt::getTypeGuid()) == ext.get()) << ':'
        << (concrete != nullptr) << ':' << (concrete == load) << '\n';
    auto* retained = load;
    const auto increment = retained->addRef();
    out << increment << ':' << retained->release() << '\n';
    ComPtr<ISlangBlob> data;
    auto status = load->loadFile(target.c_str(), data.writeRef());
    printBlob(out, status, data);
    ComPtr<ISlangBlob> second;
    status = load->loadFile(alias.c_str(), second.writeRef());
    printBlob(out, status, second);
    out << (data != nullptr && data.get() == second.get()) << '\n';

    if (ext)
    {
        out << int(ext->getOSPathKind()) << '\n';
        auto args = [&](SlangPathType type, const char* from, const char* path)
        {
            auto result = ext->calcCombinedPath(type, from, path, second.writeRef());
            printBlob(out, result, second);
        };
        for (const auto& example : {
                 std::pair{"nested/c.slang", "../x.slang"},
                 std::pair{"nested/c.slang", "./x.slang"},
                 std::pair{"nested/c.slang", "../../x.slang"},
                 std::pair{"c.slang", "../x.slang"},
                 std::pair{"nested\\c.slang", "..\\x.slang"},
             })
            args(SLANG_PATH_TYPE_FILE, (base + example.first).c_str(), example.second);
        args(SLANG_PATH_TYPE_DIRECTORY, (base + "nested/../nested").c_str(), "probe.slang");
        args(SlangPathType(999), "a", "b");
        if (flavor != 12)
        {
            DirectoryEntries entries;
            status =
                ext->enumeratePathContents(directory.c_str(), DirectoryEntries::report, &entries);
            entries.print(out, status);
        }
        for (auto path : {target, missing})
        {
            auto kind = SlangPathType(99);
            const auto typeStatus = ext->getPathType(path.c_str(), &kind);
            out << typeStatus << ':' << int(kind) << '\n';
            status = ext->getFileUniqueIdentity(path.c_str(), second.writeRef());
            printBlob(out, status, second);
            for (auto pathKind :
                 {PathKind::Simplified,
                  PathKind::Canonical,
                  PathKind::Display,
                  PathKind::OperatingSystem,
                  PathKind::CountOf})
            {
                status = ext->getPath(pathKind, path.c_str(), second.writeRef());
                printBlob(out, status, second);
            }
        }
        ext->clearCache();
        status = load->loadFile(target.c_str(), second.writeRef());
        printBlob(out, status, second);
        out << (data != nullptr && data.get() == second.get()) << '\n';
    }

    if (writable)
    {
        const auto fresh = base + "fresh";
        const auto newFile = base + (relative ? "new.txt" : "fresh/new.txt");
        const auto duplicate = base + "copy.txt";
        const char payload[] = {'a', 0, char(0x80), 'b'};
        out << writable->createDirectory(fresh.c_str()) << ':'
            << writable->createDirectory(fresh.c_str()) << ':'
            << writable->saveFile(newFile.c_str(), payload, sizeof(payload)) << ':'
            << writable->saveFileBlob(duplicate.c_str(), nullptr) << '\n';
        status = load->loadFile(newFile.c_str(), second.writeRef());
        printBlob(out, status, second);
        out << writable->saveFileBlob(duplicate.c_str(), second) << ':'
            << writable->remove(newFile.c_str()) << ':' << writable->remove(duplicate.c_str())
            << ':' << writable->remove(fresh.c_str()) << '\n';
    }
}

class PartialFileSystem : public ISlangFileSystemExt
{
public:
    ISlangFileSystemExt* reenter = nullptr;
    unsigned loadCalls = 0;
    unsigned kindCalls = 0;
    bool clearDuringIdentity = false;
    SLANG_IUNKNOWN_QUERY_INTERFACE
    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override { return 1; }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return 1; }
    SLANG_NO_THROW void* SLANG_MCALL castAs(const SlangUUID& uuid) override
    {
        return getInterface(uuid);
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL loadFile(const char*, ISlangBlob** out) override
    {
        ++loadCalls;
        *out = StringBlob::create("partial").detach();
        return SLANG_FAIL;
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL
    getFileUniqueIdentity(const char*, ISlangBlob** out) override
    {
        if (reenter && reenter->getOSPathKind() != OSPathKind::None)
            return SLANG_FAIL;
        if (reenter && clearDuringIdentity)
            reenter->clearCache();
        *out = StringBlob::create("identity").detach();
        return SLANG_OK;
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL
    calcCombinedPath(SlangPathType, const char*, const char*, ISlangBlob**) override
    {
        return SLANG_E_NOT_IMPLEMENTED;
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL getPathType(const char*, SlangPathType* out) override
    {
        ++kindCalls;
        *out = SlangPathType(99);
        return SLANG_E_NOT_IMPLEMENTED;
    }
    SLANG_NO_THROW SlangResult SLANG_MCALL getPath(PathKind, const char*, ISlangBlob**) override
    {
        return SLANG_E_NOT_IMPLEMENTED;
    }
    SLANG_NO_THROW void SLANG_MCALL clearCache() override {}
    SLANG_NO_THROW SlangResult SLANG_MCALL
    enumeratePathContents(const char*, FileSystemContentsCallBack, void*) override
    {
        return SLANG_E_NOT_IMPLEMENTED;
    }
    SLANG_NO_THROW OSPathKind SLANG_MCALL getOSPathKind() override { return OSPathKind::None; }

private:
    ISlangUnknown* getInterface(const SlangUUID& uuid)
    {
        if (uuid == ISlangUnknown::getTypeGuid() || uuid == ISlangCastable::getTypeGuid() ||
            uuid == ISlangFileSystem::getTypeGuid() || uuid == ISlangFileSystemExt::getTypeGuid())
            return this;
        return nullptr;
    }
};

PartialFileSystem partial;
} // namespace

extern "C" size_t inspectFileSystem(
    ISlangFileSystem* fileSystem,
    int flavor,
    const char* root,
    char* destination,
    size_t capacity)
{
    std::ostringstream out;
    inspect(out, fileSystem, flavor, root);
    auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

extern "C" size_t inspectNativeFileSystem(
    int flavor,
    const char* root,
    char* destination,
    size_t capacity)
{
    ComPtr<ISlangFileSystem> fileSystem;
    static NULLFileSystem empty;
    switch (flavor)
    {
    case 0:
        fileSystem = OSFileSystem::getLoadSingleton();
        break;
    case 1:
        fileSystem = OSFileSystem::getExtSingleton();
        break;
    case 2:
        fileSystem = OSFileSystem::getMutableSingleton();
        break;
    case 3:
        fileSystem = &empty;
        break;
    case 4:
    case 5:
        fileSystem = new RelativeFileSystem(OSFileSystem::getMutableSingleton(), root, flavor == 5);
        break;
    case 6:
        fileSystem = new CacheFileSystem(OSFileSystem::getExtSingleton());
        break;
    case 7:
        fileSystem = new CacheFileSystem(OSFileSystem::getExtSingleton(), CacheFileSystem::Path);
        break;
    case 8:
        fileSystem =
            new CacheFileSystem(OSFileSystem::getExtSingleton(), CacheFileSystem::SimplifyPath);
        break;
    case 9:
        fileSystem = new CacheFileSystem(OSFileSystem::getExtSingleton(), CacheFileSystem::Hash);
        break;
    case 10:
        fileSystem = new CacheFileSystem(
            OSFileSystem::getLoadSingleton(),
            CacheFileSystem::SimplifyPathAndHash);
        break;
    case 11:
        fileSystem =
            new CacheFileSystem(OSFileSystem::getExtSingleton(), CacheFileSystem::FileSystemExt);
        break;
    case 12:
        fileSystem = new CacheFileSystem(nullptr);
        break;
    default:
        return 0;
    }
    return inspectFileSystem(fileSystem, flavor, root, destination, capacity);
}

extern "C" ISlangFileSystem* partialBlobFileSystem()
{
    partial.loadCalls = 0;
    partial.kindCalls = 0;
    return &partial;
}

extern "C" size_t inspectPartialBlobCache(
    ISlangFileSystemExt* cache,
    char* destination,
    size_t capacity)
{
    partial.reenter = cache;
    ComPtr<ISlangBlob> blob;
    std::ostringstream out;
    auto status = cache->getFileUniqueIdentity("partial.bin", blob.writeRef());
    printBlob(out, status, blob);
    status = cache->loadFile("partial.bin", blob.writeRef());
    printBlob(out, status, blob);
    out << partial.loadCalls << '\n';
    for (int attempt = 0; attempt < 2; ++attempt)
    {
        auto kind = SLANG_PATH_TYPE_FILE;
        status = cache->getPathType("partial.bin", &kind);
        out << status << ':' << int(kind) << '\n';
    }
    out << partial.kindCalls << '\n';
    partial.reenter = nullptr;
    auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

extern "C" size_t inspectNativePartialBlobCache(char* destination, size_t capacity)
{
    ComPtr<ISlangFileSystemExt> cache(
        new CacheFileSystem(partialBlobFileSystem(), CacheFileSystem::Hash));
    return inspectPartialBlobCache(cache, destination, capacity);
}

extern "C" size_t inspectNativeCacheReconfigure(char* destination, size_t capacity)
{
    std::ostringstream out;
    auto* cache = new CacheFileSystem(nullptr, CacheFileSystem::Path);
    ComPtr<ISlangFileSystemExt> scope(cache);
    ComPtr<ISlangBlob> blob;
    auto status = cache->getFileUniqueIdentity("a/", blob.writeRef());
    printBlob(out, status, blob);
    cache->setInnerFileSystem(nullptr, CacheFileSystem::SimplifyPath);
    status = cache->getFileUniqueIdentity("a///", blob.writeRef());
    printBlob(out, status, blob);

    cache->getPathMap().getValue("a/")->m_canonicalPath = "saved/from-repro";
    cache->setInnerFileSystem(partialBlobFileSystem(), CacheFileSystem::SimplifyPath);
    status = cache->getPath(PathKind::Canonical, "a///", blob.writeRef());
    printBlob(out, status, blob);

    auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

extern "C" size_t inspectReentrantCache(
    ISlangFileSystemExt* cache,
    char* destination,
    size_t capacity)
{
    partial.reenter = cache;
    partial.clearDuringIdentity = true;
    ComPtr<ISlangBlob> result;
    const auto status = cache->getFileUniqueIdentity("clear.bin", result.writeRef());
    partial.clearDuringIdentity = false;
    partial.reenter = nullptr;

    std::ostringstream out;
    printBlob(out, status, result);
    auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

extern "C" size_t inspectMemoryFileSystem(
    ISlangMutableFileSystem* fs,
    char* destination,
    size_t capacity)
{
    std::ostringstream out;
    auto snapshot = [&](const char* path)
    {
        DirectoryEntries entries;
        const auto status = fs->enumeratePathContents(path, DirectoryEntries::report, &entries);
        entries.print(out, status, false);
    };
    auto kind = [&](const char* path)
    {
        auto type = SlangPathType(99);
        const auto status = fs->getPathType(path, &type);
        out << status << ':' << type << '\n';
    };
    void* unsupported = fs;
    {
        ComPtr<ISlangUnknown> unknown;
        ComPtr<ISlangCastable> castable;
        ComPtr<ISlangFileSystem> load;
        ComPtr<ISlangFileSystemExt> ext;
        ComPtr<ISlangMutableFileSystem> writable;
        out << fs->queryInterface(SLANG_IID_PPV_ARGS(unknown.writeRef())) << ':'
            << fs->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())) << ':'
            << fs->queryInterface(SLANG_IID_PPV_ARGS(load.writeRef())) << ':'
            << fs->queryInterface(SLANG_IID_PPV_ARGS(ext.writeRef())) << ':'
            << fs->queryInterface(SLANG_IID_PPV_ARGS(writable.writeRef())) << ':'
            << (unknown.get() == fs && castable.get() == fs && load.get() == fs &&
                ext.get() == fs && writable.get() == fs)
            << ':' << fs->queryInterface(ISlangBlob::getTypeGuid(), &unsupported) << ':'
            << (unsupported == fs) << ':' << (fs->castAs(ISlangUnknown::getTypeGuid()) == fs) << ':'
            << (fs->castAs(ISlangBlob::getTypeGuid()) == nullptr) << '\n';
    }
    out << fs->addRef() << ':' << fs->release() << ':' << int(fs->getOSPathKind()) << '\n';

    constexpr char bytes[] = {'A', 0, char(0xff), 'Z'};
    out << fs->saveFile("d/b", bytes, sizeof(bytes)) << ':' << fs->createDirectory("d") << ':'
        << fs->createDirectory("d") << ':' << fs->createDirectory("d/sub") << ':'
        << fs->saveFile("/d/./b", bytes, sizeof(bytes)) << ':'
        << fs->saveFile("d/sub/item", nullptr, 0) << ':' << fs->saveFile("d", bytes, sizeof(bytes))
        << ':' << fs->saveFile("d/b/child", bytes, sizeof(bytes)) << '\n';

    ComPtr<ISlangBlob> first;
    auto status = fs->loadFile("d\\b", first.writeRef());
    printBlob(out, status, first);
    out << fs->saveFileBlob("d/alias", first.get()) << ':' << fs->saveFileBlob("d/no-blob", nullptr)
        << ':' << fs->saveFile("d/partial", nullptr, 1) << '\n';
    kind("d/no-blob");
    kind("d/partial");
    out << fs->saveFile("d/partial", nullptr, 0) << '\n';
    fs->clearCache();
    ComPtr<ISlangBlob> second;
    status = fs->loadFile("d/alias", second.writeRef());
    printBlob(out, status, second);
    out << (first.get() == second.get()) << '\n';
    status = fs->loadFile("d/partial", second.writeRef());
    printBlob(out, status, second);

    for (const auto* path : {".", "/", "d/./b", "d/missing", "../escape", ""})
    {
        kind(path);
        status = fs->getFileUniqueIdentity(path, second.writeRef());
        printBlob(out, status, second);
        for (auto pathKind : {PathKind::Simplified, PathKind::Display, PathKind::OperatingSystem})
        {
            status = fs->getPath(pathKind, path, second.writeRef());
            printBlob(out, status, second);
        }
    }
    status = fs->calcCombinedPath(SLANG_PATH_TYPE_FILE, "/d/sub/item", ".././b", second.writeRef());
    printBlob(out, status, second);
    auto raw = reinterpret_cast<ISlangBlob*>(uintptr_t(1));
    status = fs->loadFile("d/missing", &raw);
    out << status << ':' << (raw == reinterpret_cast<ISlangBlob*>(uintptr_t(1))) << '\n';

    snapshot(".");
    snapshot("d");
    snapshot("d/sub");
    snapshot("d/b");
    out << fs->remove("d") << ':' << fs->remove("/") << ':' << fs->remove("d/./b") << ':'
        << fs->remove("d/./b") << ':' << fs->createDirectory("d/b") << '\n';
    snapshot("d");

    struct ReentrantListing
    {
        ISlangMutableFileSystem* system;
        DirectoryEntries entries;
        SlangResult removed = SLANG_FAIL;

        static void report(SlangPathType type, const char* name, void* user)
        {
            auto& list = *static_cast<ReentrantListing*>(user);
            if (list.entries.items.empty())
                list.removed = list.system->remove("d/alias");
            DirectoryEntries::report(type, name, &list.entries);
        }
    };
    ReentrantListing listing{fs};
    status = fs->enumeratePathContents("d", ReentrantListing::report, &listing);
    listing.entries.print(out, status, false);
    out << listing.removed << '\n';
    snapshot("d");
    printBlob(out, SLANG_OK, first);

    const auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}

extern "C" size_t inspectNativeMemoryFileSystem(char* destination, size_t capacity)
{
    ComPtr<ISlangMutableFileSystem> fs(new MemoryFileSystem);
    return inspectMemoryFileSystem(fs.get(), destination, capacity);
}

extern "C" size_t inspectNativeImplicitDirectoryCollector(char* destination, size_t capacity)
{
    std::ostringstream out;
    for (const char* path : {"", ".", "/", "\\", "root", "other"})
    {
        ImplicitDirectoryCollector collector{String(path)};
        DirectoryEntries entries;
        auto report = [&]()
        {
            auto status = collector.enumerate(DirectoryEntries::report, &entries);
            out << int(collector.getState()) << ':' << collector.getDirectoryExists() << ':'
                << collector.hasState(ImplicitDirectoryCollector::State::HasContent) << ':';
            entries.print(out, status, false);
            entries.items.clear();
        };
        out << collector.isRootPath(UnownedStringSlice(path)) << ':';
        report();
        collector.addRemainingPath(SLANG_PATH_TYPE_FILE, toSlice(""));
        report();
        collector.setDirectoryExists(false);
        for (const char* candidate : {".", "root/a", "root/sub/x", "root/sub/y", "root2/r"})
            collector.addPath(SLANG_PATH_TYPE_FILE, UnownedStringSlice(candidate));
        collector.addPath(SLANG_PATH_TYPE_DIRECTORY, toSlice("root/sub"));
        collector.addRemainingPath(SLANG_PATH_TYPE_FILE, toSlice("z"));
        report();
    }
    const auto rows = out.str();
    if (rows.size() <= capacity)
        std::memcpy(destination, rows.data(), rows.size());
    return rows.size();
}
