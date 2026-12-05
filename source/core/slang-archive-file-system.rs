// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-archive-file-system.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{ffi::c_void, ptr};

use crate::{
    blob::SlangBlob,
    castable::{ComPtr, SlangCastableVTable, SlangInterface, SlangUuid},
    deflate_compression_system::DeflateCompressionSystem,
    file_system::{SlangFileSystemExt, SlangMutableFileSystem},
    include_system::{FAIL, SlangResult},
    lz4_compression_system::{CompressionStyle, Lz4CompressionSystem},
    riff_file_system::RiffFileSystem,
    zip_file_system::ZipFileSystem,
};

pub const MAX_ARCHIVE_FILE_UNCOMPRESSED_SIZE: u64 = {
    const DEFAULT: u64 = 256 * 1024 * 1024;
    match option_env!("SLANG_ARCHIVE_FILE_SYSTEM_MAX_UNCOMPRESSED_FILE_SIZE") {
        Some(value) => match u64::from_str_radix(value, 10) {
            Ok(bytes) => bytes,
            Err(_) => panic!("archive entry cap must be specified in bytes"),
        },
        None => match option_env!("SLANG_ZIP_FILE_SYSTEM_MAX_UNCOMPRESSED_FILE_SIZE") {
            Some(value) => match u64::from_str_radix(value, 10) {
                Ok(bytes) => bytes,
                Err(_) => panic!("archive entry cap must be specified in bytes"),
            },
            None => DEFAULT,
        },
    }
};

pub fn is_archive_file_uncompressed_size_in_bounds(size: u64) -> bool {
    size <= MAX_ARCHIVE_FILE_UNCOMPRESSED_SIZE && size <= (usize::MAX - 1) as u64
}

#[repr(C)]
pub struct ArchiveFileSystemVTable {
    pub castable: SlangCastableVTable,
    pub load_archive: unsafe extern "system" fn(*mut c_void, *const c_void, usize) -> SlangResult,
    pub store_archive:
        unsafe extern "system" fn(*mut c_void, bool, *mut *mut SlangBlob) -> SlangResult,
    pub set_compression_style: unsafe extern "system" fn(*mut c_void, *const CompressionStyle),
}

#[repr(C)]
pub struct ArchiveFileSystem {
    pub vtable: *const ArchiveFileSystemVTable,
}

unsafe impl SlangInterface for ArchiveFileSystem {
    const UUID: SlangUuid = SlangUuid::new(
        0x5c565aac,
        0xe834,
        0x41fc,
        [0x8b, 0x0b, 0x7d, 0x4c, 0xf3, 0x8b, 0x89, 0x50],
    );
}

pub const ARCHIVE_TYPE_UNDEFINED: i32 = 0;
pub const ARCHIVE_TYPE_ZIP: i32 = 1;
pub const ARCHIVE_TYPE_RIFF: i32 = 2;
pub const ARCHIVE_TYPE_RIFF_DEFLATE: i32 = 3;
pub const ARCHIVE_TYPE_RIFF_LZ4: i32 = 4;
pub const ARCHIVE_TYPE_COUNT_OF: i32 = 5;

pub fn load_archive_file_system(data: &[u8]) -> Result<ComPtr<SlangFileSystemExt>, SlangResult> {
    let mut system = if ZipFileSystem::is_archive(data) {
        ZipFileSystem::create()?
    } else if RiffFileSystem::is_archive(data) {
        RiffFileSystem::create(ComPtr::default())
    } else {
        return Err(FAIL);
    };
    let file_system = system.get();
    let cast = unsafe { (*(*file_system).vtable).ext.load.castable.cast_as };
    let archive =
        unsafe { cast(file_system.cast(), &ArchiveFileSystem::UUID) }.cast::<ArchiveFileSystem>();
    if archive.is_null() {
        return Err(FAIL);
    }
    let status = unsafe {
        ((*(*archive).vtable).load_archive)(archive.cast(), data.as_ptr().cast(), data.len())
    };
    if status < 0 {
        return Err(status);
    }
    // SlangMutableFileSystem derives from SlangFileSystemExt with the same prefix.
    Ok(unsafe { ComPtr::from_owned(system.detach().cast()) })
}

pub fn create_archive_file_system(
    kind: i32,
) -> Result<ComPtr<SlangMutableFileSystem>, SlangResult> {
    let compression = match kind {
        ARCHIVE_TYPE_ZIP => return ZipFileSystem::create(),
        ARCHIVE_TYPE_RIFF => ptr::null_mut(),
        ARCHIVE_TYPE_RIFF_DEFLATE => {
            ptr::from_ref(DeflateCompressionSystem::singleton()).cast_mut()
        }
        ARCHIVE_TYPE_RIFF_LZ4 => ptr::from_ref(Lz4CompressionSystem::singleton()).cast_mut(),
        _ => return Err(FAIL),
    };
    Ok(RiffFileSystem::create(unsafe {
        ComPtr::from_borrowed(compression)
    }))
}
