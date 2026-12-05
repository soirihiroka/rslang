// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-lz4-compression-system.{h,cpp}
// and slang-compression-system.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{c_char, c_int, c_void},
    ptr,
};

use crate::{
    blob::{INVALID_ARG, OUT_OF_MEMORY, RawBlob, ScopedAllocation, SlangBlob},
    castable::{ComPtr, NO_INTERFACE, SlangInterface, SlangUnknown, SlangUnknownVTable, SlangUuid},
    include_system::{FAIL, OK, SlangResult},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct CompressionStyleType(pub i32);

impl CompressionStyleType {
    pub const LEVEL: Self = Self(0);
    pub const BEST_SPEED: Self = Self(1);
    pub const BEST_COMPRESSION: Self = Self(2);
    pub const DEFAULT: Self = Self(3);
}

impl Default for CompressionStyleType {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct CompressionStyle {
    pub kind: CompressionStyleType,
    pub level: f32,
}

impl Default for CompressionStyle {
    fn default() -> Self {
        Self {
            kind: CompressionStyleType::DEFAULT,
            level: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct CompressionSystemType(pub i32);

impl CompressionSystemType {
    pub const NONE: Self = Self(0);
    pub const DEFLATE: Self = Self(1);
    pub const LZ4: Self = Self(2);
    pub const COUNT_OF: Self = Self(3);
}

#[repr(C)]
pub(crate) struct CompressionSystemVTable {
    pub unknown: SlangUnknownVTable,
    pub system_type: unsafe extern "system" fn(*mut c_void) -> CompressionSystemType,
    pub compress: unsafe extern "system" fn(
        *mut c_void,
        *const CompressionStyle,
        *const c_void,
        usize,
        *mut *mut SlangBlob,
    ) -> SlangResult,
    pub decompress: unsafe extern "system" fn(
        *mut c_void,
        *const c_void,
        usize,
        usize,
        *mut c_void,
    ) -> SlangResult,
}

/// The interface prefix of a process-lifetime compression singleton.
#[repr(C)]
pub struct CompressionSystem {
    vtable: *const CompressionSystemVTable,
}

unsafe impl SlangInterface for CompressionSystem {
    const UUID: SlangUuid = SlangUuid::new(
        0xcc935840,
        0xe059,
        0x4bb8,
        [0xa2, 0x2d, 0x92, 0x7b, 0x3c, 0x73, 0x8f, 0x85],
    );
}

// The singleton's vtable and pointer are immutable. The callbacks operate only
// on caller-owned data and temporary allocations.
pub(crate) struct CompressionSingleton(pub CompressionSystem);

unsafe impl Sync for CompressionSingleton {}

impl CompressionSingleton {
    pub(crate) const fn new(vtable: &'static CompressionSystemVTable) -> Self {
        Self(CompressionSystem { vtable })
    }
}

impl CompressionSystem {
    pub fn system_type(&self) -> CompressionSystemType {
        unsafe { ((*self.vtable).system_type)(ptr::from_ref(self).cast_mut().cast()) }
    }

    pub fn compress(
        &self,
        style: &CompressionStyle,
        input: &[u8],
    ) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let mut blob = ComPtr::default();
        let result = unsafe {
            ((*self.vtable).compress)(
                ptr::from_ref(self).cast_mut().cast(),
                style,
                input.as_ptr().cast(),
                input.len(),
                blob.write_ref(),
            )
        };
        if result < 0 { Err(result) } else { Ok(blob) }
    }

    /// Writes decompressed data into the caller's buffer.
    ///
    /// Deflate can succeed after filling only the decoded prefix. The buffer
    /// must already be initialized so the remaining bytes stay defined.
    pub fn decompress(&self, input: &[u8], output: &mut [u8]) -> SlangResult {
        unsafe {
            ((*self.vtable).decompress)(
                ptr::from_ref(self).cast_mut().cast(),
                input.as_ptr().cast(),
                input.len(),
                output.len(),
                output.as_mut_ptr().cast(),
            )
        }
    }

    pub(crate) const SINGLETON_UNKNOWN: SlangUnknownVTable = SlangUnknownVTable {
        query_interface: Self::query_interface,
        add_ref: Self::constant_ref_count,
        release: Self::constant_ref_count,
    };

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if uuid.is_null() || out.is_null() {
            return INVALID_ARG;
        }
        let uuid = unsafe { *uuid };
        if uuid != Self::UUID && uuid != SlangUnknown::UUID {
            return NO_INTERFACE;
        }
        unsafe { out.write(this) };
        OK
    }

    unsafe extern "system" fn constant_ref_count(_: *mut c_void) -> u32 {
        1
    }
}

pub struct Lz4CompressionSystem;

impl Lz4CompressionSystem {
    pub fn singleton() -> &'static CompressionSystem {
        static SYSTEM: CompressionSingleton = CompressionSingleton::new(&CompressionSystemVTable {
            unknown: CompressionSystem::SINGLETON_UNKNOWN,
            system_type: Lz4CompressionSystem::system_type,
            compress: Lz4CompressionSystem::compress,
            decompress: Lz4CompressionSystem::decompress,
        });
        &SYSTEM.0
    }

    unsafe extern "system" fn system_type(_: *mut c_void) -> CompressionSystemType {
        CompressionSystemType::LZ4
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
        let Ok(source_size) = c_int::try_from(source_size) else {
            return FAIL;
        };
        let bound = unsafe { LZ4_compressBound(source_size) };
        if bound <= 0 {
            return FAIL;
        }
        let mut allocation = ScopedAllocation::default();
        let destination = allocation.allocate(bound as usize);
        if destination.is_null() {
            return OUT_OF_MEMORY;
        }
        let size =
            unsafe { LZ4_compress_default(source.cast(), destination.cast(), source_size, bound) };
        if size <= 0 {
            return FAIL;
        }
        allocation.reallocate(size as usize);
        if allocation.data().is_null() {
            return OUT_OF_MEMORY;
        }
        let mut blob = unsafe { RawBlob::move_create(&mut allocation) };
        unsafe { out.write(blob.detach()) };
        OK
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
        let (Ok(compressed_size), Ok(decompressed_size)) = (
            c_int::try_from(compressed_size),
            c_int::try_from(decompressed_size),
        ) else {
            return FAIL;
        };
        let actual_size = unsafe {
            LZ4_decompress_safe(
                compressed.cast(),
                out.cast(),
                compressed_size,
                decompressed_size,
            )
        };
        if actual_size < 0 || actual_size != decompressed_size {
            FAIL
        } else {
            OK
        }
    }
}

unsafe extern "C" {
    fn LZ4_compressBound(input_size: c_int) -> c_int;
    fn LZ4_compress_default(
        src: *const c_char,
        dst: *mut c_char,
        src_size: c_int,
        dst_capacity: c_int,
    ) -> c_int;
    fn LZ4_decompress_safe(
        src: *const c_char,
        dst: *mut c_char,
        compressed_size: c_int,
        dst_capacity: c_int,
    ) -> c_int;
}
