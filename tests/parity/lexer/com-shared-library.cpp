#include "core/slang-shared-library.h"

#include <cstdint>
#include <cstring>

using namespace Slang;

extern "C" void inspectSharedLibraryLoader(
    ISlangSharedLibraryLoader* loader,
    const char* undecorated,
    uint64_t* out)
{
    ComPtr<ISlangUnknown> loaderUnknown;
    void* unsupported = loader;
    out[0] = uint32_t(loader->queryInterface(SLANG_IID_PPV_ARGS(loaderUnknown.writeRef())));
    out[1] = loaderUnknown.get() == loader;
    out[2] = uint32_t(loader->queryInterface(ISlangCastable::getTypeGuid(), &unsupported));
    out[3] = unsupported == loader;
    out[4] = loader->addRef();
    out[5] = loader->release();

    ComPtr<ISlangSharedLibrary> library;
    out[6] = uint32_t(loader->loadSharedLibrary(undecorated, library.writeRef()));
    if (!library)
        return;
    ComPtr<ICastable> castable;
    out[7] = uint32_t(library->queryInterface(SLANG_IID_PPV_ARGS(castable.writeRef())));
    out[8] = static_cast<void*>(castable.get()) == library.get();
    out[9] = castable->castAs(ISlangSharedLibrary::getTypeGuid()) == library.get();
    const auto concrete = castable->castAs(DefaultSharedLibrary::getTypeGuid());
    out[10] = concrete && concrete != library.get();
    const auto fn = library->findFuncByName("rslangPlatformValue");
    out[11] = fn ? reinterpret_cast<int (*)()>(fn)() : 0;
    out[12] = library->findSymbolAddressByName("unknownSymbol") == nullptr;
    out[13] = library->addRef();
    out[14] = library->release();
    out[15] = castable.detach()->release();
    out[16] = library.detach()->release();
}

extern "C" void inspectNativeSharedLibraryLoader(const char* undecorated, uint64_t* out)
{
    inspectSharedLibraryLoader(DefaultSharedLibraryLoader::getSingleton(), undecorated, out);
}

namespace
{
class PreservingSharedLibraryLoader : public ISlangSharedLibraryLoader
{
public:
    SLANG_IUNKNOWN_QUERY_INTERFACE
    SLANG_NO_THROW uint32_t SLANG_MCALL addRef() override { return 1; }
    SLANG_NO_THROW uint32_t SLANG_MCALL release() override { return 1; }

    SLANG_NO_THROW SlangResult SLANG_MCALL
    loadSharedLibrary(const char* path, ISlangSharedLibrary**) override
    {
        return std::strcmp(path, "fixture-dir/fixture-name") == 0 ? SLANG_E_NOT_IMPLEMENTED
                                                                  : SLANG_FAIL;
    }

private:
    ISlangUnknown* getInterface(const SlangUUID& uuid)
    {
        return uuid == ISlangUnknown::getTypeGuid() || uuid == getTypeGuid() ? this : nullptr;
    }
};
} // namespace

extern "C" ISlangSharedLibraryLoader* preservingSharedLibraryLoader()
{
    static PreservingSharedLibraryLoader loader;
    return &loader;
}
