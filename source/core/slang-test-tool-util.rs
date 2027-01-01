// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-test-tool-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    include_system::{FAIL, SlangResult},
    io::{canonical_path, combine_path, executable_path, file_exists, has_path, path_parent},
    platform::NOT_AVAILABLE,
    profile::SourceLanguage,
    source_loc::c_string_prefix,
};
use std::ffi::{CStr, CString, c_char, c_void};

/// Opaque StdWriters and SlangSession handles passed through the test tool ABI.
pub type InnerMainFunc =
    unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *const *const c_char) -> SlangResult;

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolReturnCode {
    Success = 0,
    Failed = 1,
    CompilationFailed = 2,
    InternalCompilerError = 3,
    Ignored = 4,
    FailedToRun = 5,
}

impl ToolReturnCode {
    pub fn is_done(self) -> bool {
        matches!(self, Self::Ignored | Self::FailedToRun)
    }
}

pub fn get_return_code_from_int(code: i32) -> ToolReturnCode {
    use ToolReturnCode::*;
    match code {
        0 => Success,
        1 => Failed,
        2 => CompilationFailed,
        3 => InternalCompilerError,
        4 => Ignored,
        5 => FailedToRun,
        _ => {
            debug_assert!(false, "invalid tool return code");
            Failed
        }
    }
}

pub fn get_return_code(result: SlangResult) -> ToolReturnCode {
    const ABORT: SlangResult = 0x8000_4004u32 as i32;
    const INTERNAL_FAIL: SlangResult = 0x8200_0006u32 as i32;
    use ToolReturnCode::*;
    match result {
        ABORT => InternalCompilerError,
        INTERNAL_FAIL => CompilationFailed,
        NOT_AVAILABLE => Ignored,
        n if n >= 0 => Success,
        _ => Failed,
    }
}

pub fn has_deferred_core_module(args: &[&[u8]]) -> bool {
    args.iter().any(|arg| {
        matches!(
            c_string_prefix(arg),
            b"-load-core-module" | b"-compile-core-module"
        )
    })
}

pub fn get_include_path(parent: &[u8], path: &[u8]) -> Result<Vec<u8>, SlangResult> {
    let mut path = canonical_path(&combine_path(parent, c_string_prefix(path)))?;
    for byte in &mut path {
        if *byte == b'\\' {
            *byte = b'/';
        }
    }
    file_exists(&path).then_some(path).ok_or(FAIL)
}

fn canonical_or_executable_path(exe: Option<&[u8]>) -> Result<Vec<u8>, SlangResult> {
    if let Some(path) = exe.map(c_string_prefix)
        && has_path(path)
        && let Ok(canonical) = canonical_path(path)
        && file_exists(&canonical)
    {
        return Ok(canonical);
    }
    let path = executable_path();
    (!path.is_empty()).then_some(path).ok_or(FAIL)
}

pub fn get_exe_directory_path(exe: Option<&[u8]>) -> Result<Vec<u8>, SlangResult> {
    Ok(path_parent(&canonical_or_executable_path(exe)?).to_vec())
}

pub fn get_dll_directory_path(exe: Option<&[u8]>) -> Result<Vec<u8>, SlangResult> {
    let bin = get_exe_directory_path(exe)?;
    Ok(if cfg!(windows) {
        bin
    } else {
        combine_path(path_parent(&bin), b"lib")
    })
}

pub fn get_root_path(exe: Option<&[u8]>) -> Result<Vec<u8>, SlangResult> {
    let path = canonical_path(&get_exe_directory_path(exe)?)?;
    let mut root = path.as_slice();
    loop {
        if file_exists(&combine_path(root, b"include/slang-cpp-prelude.h"))
            || file_exists(&combine_path(root, b"prelude/slang-cpp-prelude.h"))
        {
            return Ok(root.to_vec());
        }
        root = path_parent(root);
        if root.is_empty() {
            return Err(NOT_AVAILABLE);
        }
    }
}

/// The callback receives the arguments of IGlobalSession::setLanguagePrelude.
pub fn set_session_default_prelude_from_root_path(
    root: &[u8],
    mut set_language_prelude: impl FnMut(SourceLanguage, &CStr),
) -> Result<(), SlangResult> {
    for (language, file) in [
        (SourceLanguage::CPP, b"slang-cpp-prelude.h".as_slice()),
        (SourceLanguage::CUDA, b"slang-cuda-prelude.h".as_slice()),
    ] {
        let path = get_include_path(&combine_path(root, b"include"), file)
            .or_else(|_| get_include_path(root, &combine_path(b"prelude", file)));
        let Ok(path) = path else {
            debug_assert!(
                false,
                "missing {language:?} prelude relative to the executable"
            );
            continue;
        };
        let mut prelude = b"#include \"".to_vec();
        prelude.extend_from_slice(&path);
        prelude.extend_from_slice(b"\"\n\n");
        set_language_prelude(language, &CString::new(prelude).unwrap());
    }
    Ok(())
}

pub fn set_session_default_prelude_from_exe_path(
    exe: Option<&[u8]>,
    set_language_prelude: impl FnMut(SourceLanguage, &CStr),
) -> Result<(), SlangResult> {
    set_session_default_prelude_from_root_path(&get_root_path(exe)?, set_language_prelude)
}

pub fn get_subtest_index(entry: &[u8], file_path: &[u8]) -> i32 {
    // Slang String::startsWith compares a C string, but the suffix
    // starts at the full counted length of the path.
    if entry.len() <= file_path.len() || !entry.starts_with(c_string_prefix(file_path)) {
        return -1;
    }
    let Some(digits) = entry[file_path.len()..].strip_prefix(b".") else {
        return -1;
    };
    if digits.is_empty() {
        return -1;
    }
    digits
        .iter()
        .try_fold(0i32, |index, &byte| {
            if !byte.is_ascii_digit() {
                return None;
            }
            index.checked_mul(10)?.checked_add(i32::from(byte - b'0'))
        })
        .unwrap_or(-1)
}

pub fn entry_matches_subtest(
    entry: &[u8],
    file_path: &[u8],
    output_stem: &[u8],
    index: isize,
) -> bool {
    match get_subtest_index(entry, file_path) {
        -1 => !file_path.is_empty() && file_path.starts_with(c_string_prefix(entry)),
        0 if index == 0 => true,
        _ => c_string_prefix(output_stem) == c_string_prefix(entry),
    }
}

pub fn is_subtest_excluded(
    exclude_prefixes: &[&[u8]],
    skip_list: &[&[u8]],
    file_path: &[u8],
    output_stem: &[u8],
    index: isize,
) -> bool {
    exclude_prefixes
        .iter()
        .chain(skip_list)
        .any(|entry| entry_matches_subtest(entry, file_path, output_stem, index))
}
