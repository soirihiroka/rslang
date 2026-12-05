#include "core/slang-io.h"
#include "core/slang-platform.h"
#include "core/slang-shared-library.h"

#include <dlfcn.h>
#include <iostream>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

namespace
{
bool isLoaded(const char* path)
{
    void* handle = dlopen(path, RTLD_NOW | RTLD_NOLOAD);
    if (!handle)
        return false;
    dlclose(handle);
    return true;
}

void printLibrary(ISlangSharedLibrary* library, const char* path)
{
    void* symbol = library->findSymbolAddressByName("rslangPlatformValue");
    std::cout << (symbol ? reinterpret_cast<int (*)()>(symbol)() : -1) << ':'
              << (library->findSymbolAddressByName("rslangUnknownSymbol") == nullptr) << ':';
    writeHex(SharedLibraryUtils::getSharedLibraryFileName(symbol).getUnownedSlice());
    std::cout << ':' << SharedLibraryUtils::getSharedLibraryTimestamp(symbol) << ':'
              << SharedLibraryUtils::getFileTimestamp(path) << '\n';
}
} // namespace

void printPlatformCases(const char* executable, const char* regular, const char* persistent)
{
    for (int family = 0; family < int(PlatformFamily::CountOf); ++family)
    {
        std::cout << PlatformUtil::getPlatformFlags(PlatformFamily(family)) << ':';
        for (int kind = 0; kind < int(PlatformKind::CountOf); ++kind)
            std::cout << PlatformUtil::isFamily(PlatformFamily(family), PlatformKind(kind));
        std::cout << '\n';
    }
    std::cout << int(PlatformUtil::getPlatformKind()) << '\n';
    for (const auto path :
         {"",
          "/",
          "/abc",
          "abc",
          "libabc",
          "libabc.so",
          "libabc.so.1",
          "a/b/c",
          "a\\b\\c",
          "a/b/",
          "/tmp/libslang-llvm.so",
          "C:\\dir\\slang-llvm.dll",
          "SLANG-LLVM.DLL",
          "libdxcompiler-extra.so.4",
          "libdxvk_d3d11.so",
          "libdxvk_dxgi.so",
          "notslang-llvm.dll"})
    {
        StringBuilder name;
        name << "$";
        SharedLibrary::appendPlatformFileName(UnownedStringSlice(path), name);
        writeHex(name.getUnownedSlice());
        std::cout << ':';
        writeHex(SharedLibrary::calcPlatformPath(UnownedStringSlice(path)).getUnownedSlice());
        std::cout << ':';
        name.clear();
        name << "$";
        SharedLibrary::calcPlatformPath(UnownedStringSlice(path), name);
        writeHex(name.getUnownedSlice());
        std::cout << ':' << SharedLibrary::isUnclosable(UnownedStringSlice(path)) << '\n';
    }

    StringBuilder out;
    out << "$";
    std::cout << PlatformUtil::getEnvironmentVariable(toSlice("RSLANG_PLATFORM_VALUE"), out) << ':';
    writeHex(out.getUnownedSlice());
    std::cout << ':'
              << PlatformUtil::getEnvironmentVariable(
                     toSlice("RSLANG_PLATFORM_IMPOSSIBLY_UNSET"),
                     out)
              << ':';
    writeHex(out.getUnownedSlice());
    std::cout << ':' << PlatformUtil::appendResult(SLANG_FAIL, out) << ':';
    writeHex(out.getUnownedSlice());
    std::cout << ':' << PlatformUtil::outputDebugMessage("unused") << '\n';
    out.clear();
    out << "$";
    std::cout << PlatformUtil::getInstancePath(out) << ':'
              << (out.getUnownedSlice() == Path::getParentDirectory(executable).getUnownedSlice())
              << '\n';

    auto* loader = DefaultSharedLibraryLoader::getSingleton();
    ComPtr<ISlangSharedLibrary> library;
    const auto parent = Path::getParentDirectory(regular);
    std::cout << DefaultSharedLibraryLoader::load(
                     loader,
                     parent,
                     "rslang-platform-sample",
                     library.writeRef())
              << ':' << (library != nullptr) << ':';
    printLibrary(library, regular);
    library.setNull();
    std::cout << isLoaded(regular) << '\n';

    std::cout << loader->loadPlatformSharedLibrary(persistent, library.writeRef()) << ':'
              << (library != nullptr) << ':';
    printLibrary(library, persistent);
    library.setNull();
    std::cout << isLoaded(persistent) << '\n';

    std::cout << loader->loadPlatformSharedLibrary(
                     "/rslang_nonexistent_dir/unknown.so",
                     library.writeRef())
              << ':' << (library == nullptr) << ':';
    SharedLibrary::Handle main = nullptr;
    std::cout << SharedLibrary::loadWithPlatformPath("", main) << ':'
              << (SharedLibrary::findSymbolAddressByName(main, "malloc") != nullptr) << ':';
    SharedLibrary::unload(main);
    std::cout << SharedLibraryUtils::getFileTimestamp("") << ':'
              << SharedLibraryUtils::getFileTimestamp("/rslang_nonexistent_dir/unknown.so") << ':'
              << SharedLibraryUtils::getSharedLibraryFileName(nullptr).getLength() << '\n';
}
