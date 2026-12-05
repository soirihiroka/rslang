// SPDX-FileCopyrightText: The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-builtin-module-cache.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::slice;

use crate::{
    blob::ScopedAllocation,
    include_system::{FAIL, OK, SlangResult},
    io,
    stream::{FileMode, FileStream, Stream},
};

/// Reads and writes serialized built-in modules prefixed with a host-endian library timestamp.
pub struct BuiltinModuleCache;

impl BuiltinModuleCache {
    /// Borrows the module payload from `storage` after checking the library timestamp.
    /// A cache with only a matching timestamp contains an empty payload.
    pub fn read<'storage>(
        path: &[u8],
        expected_library_timestamp: u64,
        storage: &'storage mut ScopedAllocation,
    ) -> Result<&'storage [u8], SlangResult> {
        let status = io::read_all_bytes_terminated(path, storage);
        if status < 0 {
            return Err(status);
        }

        // A successful read allocated and initialized every byte of the file in storage.
        let bytes = unsafe { slice::from_raw_parts(storage.data(), storage.size_in_bytes()) };
        let Some((header, payload)) = bytes.split_first_chunk::<{ size_of::<u64>() }>() else {
            return Err(FAIL);
        };
        if u64::from_ne_bytes(*header) != expected_library_timestamp {
            return Err(FAIL);
        }
        Ok(payload)
    }

    /// Writes the library timestamp followed by the module payload.
    /// A zero timestamp signifies an unavailable library timestamp and leaves the file untouched.
    pub fn write(path: &[u8], library_timestamp: u64, payload: &[u8]) -> SlangResult {
        if library_timestamp == 0 {
            return FAIL;
        }

        let mut stream = FileStream::default();
        let status = stream.init(path, FileMode::Create);
        if status < 0 {
            return status;
        }
        let status = stream.write(&library_timestamp.to_ne_bytes());
        if status < 0 {
            return status;
        }
        let status = stream.write(payload);
        if status < 0 { status } else { OK }
    }
}
