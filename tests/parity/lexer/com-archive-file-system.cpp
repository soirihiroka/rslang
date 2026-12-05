#include "core/slang-archive-file-system.h"
#include "core/slang-blob.h"

#define MINIZ_NO_ZLIB_COMPATIBLE_NAMES 1
#include <cstddef>
#include <miniz.h>

using namespace Slang;

extern "C" SlangResult createNativeArchiveFixture(
    SlangArchiveType kind,
    ISlangMutableFileSystem** outFileSystem)
{
    ComPtr<ISlangMutableFileSystem> fileSystem;
    SLANG_RETURN_ON_FAIL(createArchiveFileSystem(kind, fileSystem));
    *outFileSystem = fileSystem.detach();
    return SLANG_OK;
}

extern "C" SlangResult loadNativeArchiveFixture(
    const void* data,
    size_t size,
    ISlangFileSystemExt** outFileSystem)
{
    ComPtr<ISlangFileSystemExt> fileSystem;
    SLANG_RETURN_ON_FAIL(loadArchiveFileSystem(data, size, fileSystem));
    *outFileSystem = fileSystem.detach();
    return SLANG_OK;
}

extern "C" SlangResult writeArchiveFixture(
    ISlangMutableFileSystem* fileSystem,
    bool update,
    ISlangBlob** outBlob)
{
    if (!fileSystem)
        return SLANG_E_INVALID_ARG;
    auto* archive =
        static_cast<IArchiveFileSystem*>(fileSystem->castAs(IArchiveFileSystem::getTypeGuid()));
    if (!archive)
        return SLANG_E_NO_INTERFACE;

    CompressionStyle level;
    level.m_type = CompressionStyle::Type::Level;
    level.m_level = 0.45f;
    archive->setCompressionStyle(level);
    // Unknown fixed-underlying style values leave ZIP's current level intact.
    level.m_type = static_cast<CompressionStyle::Type>(77);
    archive->setCompressionStyle(level);

    if (update)
    {
        const char text[] = "next\0entry";
        SLANG_RETURN_ON_FAIL(fileSystem->saveFile("work/../work/next", text, sizeof(text)));
    }
    else
    {
        SLANG_RETURN_ON_FAIL(fileSystem->createDirectory("work"));
        SLANG_RETURN_ON_FAIL(fileSystem->createDirectory("work/empty"));
        const char binary[] = {'R', 0, char(0xff), 'S'};
        auto blob = RawBlob::create(binary, sizeof(binary));
        SLANG_RETURN_ON_FAIL(fileSystem->saveFileBlob("work\\./code", blob.get()));
        SLANG_RETURN_ON_FAIL(fileSystem->saveFile("zero", binary, 0));
        constexpr char pattern[] = "shader payload to compress repetitively";
        List<char> content;
        for (int index = 0; index < 200; ++index)
            content.addRange(pattern, sizeof(pattern) - 1);
        SLANG_RETURN_ON_FAIL(
            fileSystem->saveFile("work/pattern", content.getBuffer(), content.getCount()));
    }

    return archive->storeArchive(true, outBlob);
}

extern "C" void getMinizZipLayout(size_t* out)
{
    const size_t layout[] = {
        sizeof(mz_zip_archive),
        alignof(mz_zip_archive),
        offsetof(mz_zip_archive, m_zip_mode),
        offsetof(mz_zip_archive, m_file_offset_alignment),
        offsetof(mz_zip_archive, m_pAlloc),
        offsetof(mz_zip_archive, m_pRealloc),
        offsetof(mz_zip_archive, m_pRead),
        offsetof(mz_zip_archive, m_pIO_opaque),
        offsetof(mz_zip_archive, m_pState),
        sizeof(mz_zip_archive_file_stat),
        alignof(mz_zip_archive_file_stat),
        offsetof(mz_zip_archive_file_stat, m_comp_size),
        offsetof(mz_zip_archive_file_stat, m_uncomp_size),
        offsetof(mz_zip_archive_file_stat, m_is_directory),
        offsetof(mz_zip_archive_file_stat, m_filename),
        offsetof(mz_zip_archive_file_stat, m_comment),
        offsetof(mz_zip_archive_file_stat, m_time),
        offsetof(mz_zip_archive_file_stat, m_method),
    };
    for (size_t index = 0; index < sizeof(layout) / sizeof(layout[0]); ++index)
        out[index] = layout[index];
}
