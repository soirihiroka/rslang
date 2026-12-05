// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-deflate-compression-system.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{c_int, c_void},
    ptr,
};

use crate::{
    blob::{INVALID_ARG, OUT_OF_MEMORY, RawBlob, SlangBlob},
    castable::ComPtr,
    include_system::{FAIL, OK, SlangResult},
    lz4_compression_system::{
        CompressionSingleton, CompressionStyle, CompressionSystem, CompressionSystemType,
        CompressionSystemVTable,
    },
};

const TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF: c_int = 4;

pub struct DeflateCompressionSystem;

impl DeflateCompressionSystem {
    pub fn singleton() -> &'static CompressionSystem {
        static SYSTEM: CompressionSingleton = CompressionSingleton::new(&CompressionSystemVTable {
            unknown: CompressionSystem::SINGLETON_UNKNOWN,
            system_type: DeflateCompressionSystem::system_type,
            compress: DeflateCompressionSystem::compress,
            decompress: DeflateCompressionSystem::decompress,
        });
        &SYSTEM.0
    }

    unsafe extern "system" fn system_type(_: *mut c_void) -> CompressionSystemType {
        CompressionSystemType::DEFLATE
    }

    unsafe extern "system" fn compress(
        _: *mut c_void,
        _: *const CompressionStyle,
        source: *const c_void,
        source_size: usize,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() || (source.is_null() && source_size != 0) {
            return INVALID_ARG;
        }
        let empty_input = 0u8;
        let source = if source_size == 0 {
            ptr::from_ref(&empty_input).cast()
        } else {
            source
        };
        let mut size = 0;
        let data = unsafe { tdefl_compress_mem_to_heap(source, source_size, &mut size, 0) };
        if data.is_null() {
            return FAIL;
        }

        // Copy into a Slang-owned blob before returning the miniz allocation to miniz.
        let mut blob = ComPtr::default();
        let result = if size > isize::MAX as usize {
            OUT_OF_MEMORY
        } else {
            unsafe { RawBlob::try_create_raw(data, size, &mut blob) }
        };
        unsafe { mz_free(data) };
        if result >= 0 {
            unsafe { out.write(blob.detach()) };
        }
        result
    }

    unsafe extern "system" fn decompress(
        _: *mut c_void,
        compressed: *const c_void,
        compressed_size: usize,
        decompressed_size: usize,
        out: *mut c_void,
    ) -> SlangResult {
        if (compressed.is_null() && compressed_size != 0)
            || (out.is_null() && decompressed_size != 0)
        {
            return INVALID_ARG;
        }
        if compressed_size == 0 {
            return FAIL;
        }
        let mut empty_output = 0u8;
        let out = if decompressed_size == 0 {
            ptr::from_mut(&mut empty_output).cast()
        } else {
            out
        };
        let size = unsafe {
            tinfl_decompress_mem_to_mem(
                out,
                decompressed_size,
                compressed,
                compressed_size,
                TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            )
        };
        if size == usize::MAX { FAIL } else { OK }
    }
}

unsafe extern "C" {
    fn tdefl_compress_mem_to_heap(
        source: *const c_void,
        source_size: usize,
        result_size: *mut usize,
        flags: c_int,
    ) -> *mut c_void;
    fn mz_free(data: *mut c_void);
    fn tinfl_decompress_mem_to_mem(
        out: *mut c_void,
        out_size: usize,
        source: *const c_void,
        source_size: usize,
        flags: c_int,
    ) -> usize;
}
