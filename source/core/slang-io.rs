// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-io.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, CString, OsStr},
    fs,
    hash::{Hash, Hasher},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path as OsPath, PathBuf},
    slice,
};

use crate::{
    blob::ScopedAllocation,
    char_encode::Encoding,
    char_util,
    include_system::{CANNOT_OPEN, FAIL, NOT_FOUND, OK, PathType, SlangResult},
    source_loc::c_string_prefix,
    text_io::{StreamReader, StreamWriter, TextReader, TextWriter},
};

const OUT_OF_MEMORY: SlangResult = 0x8007_000e_u32 as i32;
const INTERNAL_FAIL: SlangResult = 0x8200_0006_u32 as i32;
const TIME_OUT: SlangResult = 0x8200_0008_u32 as i32;

const DELIMITER: u8 = b'/';
const OS_DELIMITER: u8 = if cfg!(windows) { b'\\' } else { DELIMITER };

pub fn is_path_delimiter(byte: u8) -> bool {
    matches!(byte, b'/' | b'\\')
}

pub fn find_last_separator(path: &[u8]) -> Option<usize> {
    path.iter().rposition(|&byte| is_path_delimiter(byte))
}

pub fn has_path(path: &[u8]) -> bool {
    find_last_separator(path).is_some()
}

pub fn find_extension_index(path: &[u8]) -> Option<usize> {
    let name_start = find_last_separator(path).map_or(0, |index| index + 1);
    path[name_start..]
        .iter()
        .rposition(|&byte| byte == b'.')
        .map(|index| name_start + index)
}

pub fn path_extension(path: &[u8]) -> Option<&[u8]> {
    find_extension_index(path).map(|index| &path[index + 1..])
}

pub fn path_without_extension(path: &[u8]) -> &[u8] {
    &path[..find_extension_index(path).unwrap_or(path.len())]
}

pub fn path_file_name(path: &[u8]) -> &[u8] {
    &path[find_last_separator(path).map_or(0, |index| index + 1)..]
}

pub fn path_file_name_without_extension(path: &[u8]) -> &[u8] {
    path_without_extension(path_file_name(path))
}

pub fn path_parent(path: &[u8]) -> &[u8] {
    &path[..find_last_separator(path).unwrap_or_default()]
}

pub fn replace_extension(path: &[u8], extension: &[u8]) -> Vec<u8> {
    let mut result = path_without_extension(path).to_vec();
    result.push(b'.');
    result.extend_from_slice(c_string_prefix(extension));
    result
}

pub fn append_path(out: &mut Vec<u8>, tail: &[u8]) {
    if !out.is_empty() && !tail.is_empty() {
        if !is_path_delimiter(out[out.len() - 1]) {
            let probe = &out[..out.len().min(32)];
            out.push(if cfg!(windows) && !probe.contains(&DELIMITER) {
                OS_DELIMITER
            } else {
                DELIMITER
            });
        }
        debug_assert!(!is_path_delimiter(tail[0]));
    }
    out.extend_from_slice(tail);
}

pub fn combine_path_into(path: &[u8], tail: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(path);
    append_path(out, tail);
}

pub fn combine_path(path: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut result = path.to_vec();
    append_path(&mut result, tail);
    result
}

pub fn combine_three_paths(first: &[u8], second: &[u8], third: &[u8]) -> Vec<u8> {
    let mut result = combine_path(first, second);
    append_path(&mut result, third);
    result
}

pub fn is_drive_specification(element: &[u8]) -> bool {
    element.is_empty() || matches!(element, [letter, b':'] if letter.is_ascii_alphabetic())
}

pub fn first_path_element(path: &[u8]) -> &[u8] {
    &path[..path
        .iter()
        .position(|&byte| is_path_delimiter(byte))
        .unwrap_or(path.len())]
}

pub fn is_absolute_path(path: &[u8]) -> bool {
    path.first().is_some_and(|&byte| is_path_delimiter(byte))
        || (cfg!(windows) && is_drive_specification(first_path_element(path)))
}

pub fn split_path(path: &[u8]) -> Vec<&[u8]> {
    if path.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<_> = path.split(|&byte| is_path_delimiter(byte)).collect();
    if path.last().is_some_and(|&byte| is_path_delimiter(byte)) {
        parts.pop();
    }
    if parts.len() > 1
        && parts.last() == Some(&b"".as_slice())
        && !(parts.len() == 2 && is_drive_specification(parts[0]))
    {
        parts.pop();
    }
    parts
}

pub fn has_relative_element(path: &[u8]) -> bool {
    split_path(path)
        .into_iter()
        .any(|part| matches!(part, b"." | b".."))
}

pub fn simplify_parts(parts: &mut Vec<&[u8]>) {
    let mut index = 0;
    while index < parts.len() {
        if parts[index] == b"." && parts.len() > 1 {
            parts.remove(index);
        } else if parts[index] == b".."
            && index > 0
            && parts[index - 1] != b".."
            && !(index == 1 && is_drive_specification(parts[0]))
        {
            parts.drain(index - 1..=index);
            index -= 1;
        } else {
            index += 1;
        }
    }
}

fn join_path_into(parts: &[&[u8]], out: &mut Vec<u8>) {
    out.clear();
    match parts {
        [] => out.push(b'.'),
        [root] if root.is_empty() => out.push(DELIMITER),
        [first, rest @ ..] => {
            out.extend_from_slice(first);
            for part in rest {
                out.push(DELIMITER);
                out.extend_from_slice(part);
            }
        }
    }
}

pub fn join_path(parts: &[&[u8]]) -> Vec<u8> {
    let mut result = Vec::new();
    join_path_into(parts, &mut result);
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum SimplifyStyle {
    Normal,
    AbsoluteOnly,
    NoRoot,
    AbsoluteOnlyAndNoRoot,
}

pub fn simplify_path_into(path: &[u8], style: SimplifyStyle, out: &mut Vec<u8>) -> SlangResult {
    if path.is_empty() {
        return FAIL;
    }
    let mut parts = split_path(path);
    simplify_parts(&mut parts);
    if style as u32 & SimplifyStyle::AbsoluteOnly as u32 != 0 && parts.contains(&b"..".as_slice()) {
        return NOT_FOUND;
    }
    let without_root = style as u32 & SimplifyStyle::NoRoot as u32 != 0
        && parts.first().is_some_and(|part| part.is_empty());
    join_path_into(&parts[usize::from(without_root)..], out);
    OK
}

pub fn simplify_path(path: &[u8]) -> Vec<u8> {
    let mut parts = split_path(path);
    simplify_parts(&mut parts);
    join_path(&parts)
}

pub fn file_exists(path: &[u8]) -> bool {
    fs::metadata(os_path(path)).is_ok()
}

pub fn make_executable(path: &[u8]) -> SlangResult {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = os_path(path);
        let Ok(metadata) = fs::metadata(&path) else {
            return FAIL;
        };
        let mode = metadata.permissions().mode();
        if mode & 0o100 == 0 {
            return if fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777 | 0o100))
                .is_ok()
            {
                OK
            } else {
                FAIL
            };
        }
    }
    #[cfg(windows)]
    let _ = path;
    OK
}

pub fn create_directory(path: &[u8]) -> bool {
    fs::create_dir(os_path(path)).is_ok()
}

pub fn create_directory_recursive(path: &[u8]) -> bool {
    let path = simplify_path(path);
    let mut pending = Vec::new();
    let mut path = path.as_slice();
    while !path.is_empty() && !file_exists(path) {
        pending.push(path);
        path = path_parent(path);
    }
    for (index, path) in pending.iter().enumerate().rev() {
        if !create_directory(path) {
            // Match Slang's success result for a failure at the final component.
            if index == 0 {
                return true;
            }
            if index != pending.len() - 1 {
                let _ = remove_path(path);
            }
            return false;
        }
    }
    true
}

pub fn path_type(path: &[u8]) -> Result<PathType, SlangResult> {
    let metadata = fs::metadata(os_path(path)).map_err(|_| NOT_FOUND)?;
    if metadata.is_dir() {
        Ok(PathType::Directory)
    } else if metadata.is_file() {
        Ok(PathType::File)
    } else {
        Err(FAIL)
    }
}

pub fn canonical_path(path: &[u8]) -> Result<Vec<u8>, SlangResult> {
    #[cfg(unix)]
    {
        fs::canonicalize(os_path(path))
            .map(|path| os_bytes(path.as_os_str()))
            .map_err(|_| FAIL)
    }
    #[cfg(windows)]
    {
        use std::ptr;
        unsafe extern "C" {
            fn _wfullpath(absolute: *mut u16, relative: *const u16, size: usize) -> *mut u16;
        }
        let wide = crate::platform::windows_wide(path);
        let result = unsafe { _wfullpath(ptr::null_mut(), wide.as_ptr(), 0) };
        if result.is_null() {
            return Err(FAIL);
        }
        let bytes = wide_c_string(result);
        unsafe { libc::free(result.cast()) };
        Ok(bytes)
    }
}

pub fn current_path() -> Vec<u8> {
    canonical_path(b".").unwrap_or_default()
}

pub fn paths_equal(first: &[u8], second: &[u8]) -> bool {
    let first = canonical_path(first).unwrap_or_else(|_| first.to_vec());
    let second = canonical_path(second).unwrap_or_else(|_| second.to_vec());
    if cfg!(windows) {
        first.eq_ignore_ascii_case(&second)
    } else {
        c_string_prefix(&first) == c_string_prefix(&second)
    }
}

#[cfg(unix)]
fn os_path(path: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    OsStr::from_bytes(c_string_prefix(path)).into()
}

#[cfg(unix)]
fn os_bytes(path: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_bytes().to_vec()
}

#[cfg(windows)]
fn os_path(path: &[u8]) -> PathBuf {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut wide = wide_path(path);
    wide.pop();
    OsString::from_wide(&wide).into()
}

#[cfg(windows)]
fn os_bytes(path: &OsStr) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    crate::platform::windows_decode_wide(&path.encode_wide().collect::<Vec<_>>())
}

#[cfg(windows)]
fn wide_path(path: &[u8]) -> Vec<u16> {
    let mut wide = crate::platform::windows_wide(path);
    // Windows interprets the first NUL as the end of the path.
    wide.truncate(wide.iter().position(|&unit| unit == 0).unwrap() + 1);
    wide
}

#[cfg(windows)]
fn wide_c_string(path: *const u16) -> Vec<u8> {
    let mut size = 0;
    while unsafe { path.add(size).read() } != 0 {
        size += 1;
    }
    crate::platform::windows_decode_wide(unsafe { slice::from_raw_parts(path, size) })
}

fn c_path(path: &[u8]) -> CString {
    CString::new(c_string_prefix(path)).unwrap()
}

#[derive(Clone, Debug)]
pub struct Uri {
    bytes: Vec<u8>,
}

impl PartialEq for Uri {
    fn eq(&self, other: &Self) -> bool {
        c_string_prefix(&self.bytes) == c_string_prefix(&other.bytes)
    }
}

impl Eq for Uri {}

impl Hash for Uri {
    fn hash<H: Hasher>(&self, state: &mut H) {
        c_string_prefix(&self.bytes).hash(state);
    }
}

impl Uri {
    pub fn new(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn is_local_file(&self) -> bool {
        self.bytes.starts_with(b"file://")
    }

    pub fn protocol(&self) -> &[u8] {
        let separator = self.protocol_separator();
        separator.map_or(b"", |index| &self.bytes[..index])
    }

    pub fn path(&self) -> Vec<u8> {
        let Some(index) = self.protocol_separator() else {
            return Vec::new();
        };
        let start = index + 3;
        let end = self
            .bytes
            .iter()
            .position(|&byte| byte == b'?')
            .unwrap_or(self.bytes.len());
        let mut input = self.bytes.get(start..end).unwrap_or_default();
        if cfg!(windows) && input.starts_with(b"/") {
            input = &input[1..];
        }
        let mut out = Vec::with_capacity(input.len());
        while let [byte, tail @ ..] = input {
            if let [b'%', high, low, rest @ ..] = input {
                if let (Some(high), Some(low)) = (
                    char_util::hex_digit_value(*high),
                    char_util::hex_digit_value(*low),
                ) {
                    out.push(high * 16 + low);
                    input = rest;
                    continue;
                }
            }
            out.push(*byte);
            input = tail;
        }
        out
    }

    fn protocol_separator(&self) -> Option<usize> {
        c_string_prefix(&self.bytes)
            .windows(3)
            .position(|bytes| bytes == b"://")
    }

    pub fn from_local_file_path(path: &[u8]) -> Self {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut bytes = b"file://".to_vec();
        if cfg!(windows) {
            bytes.push(b'/');
        }
        for &byte in path {
            if Self::is_safe_char(byte) {
                bytes.push(byte);
            } else if byte == b'\\' {
                bytes.push(b'/');
            } else {
                bytes.extend_from_slice(&[
                    b'%',
                    HEX[(byte >> 4) as usize],
                    HEX[(byte & 15) as usize],
                ]);
            }
        }
        Self { bytes }
    }

    pub fn is_safe_char(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'/' | b'.')
    }
}

pub fn generate_temporary(prefix: &[u8]) -> Result<Vec<u8>, SlangResult> {
    #[cfg(unix)]
    {
        let mut template = b"/tmp/".to_vec();
        template.extend_from_slice(prefix);
        template.extend_from_slice(b"-XXXXXX");
        let mut buffer = c_path(&template).into_bytes_with_nul();
        let handle = unsafe { libc::mkstemp(buffer.as_mut_ptr().cast()) };
        if handle < 0 {
            return Err(FAIL);
        }
        unsafe { libc::close(handle) };
        buffer.pop();
        Ok(buffer)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::MAX_PATH,
            Storage::FileSystem::{GetTempFileNameW, GetTempPathW},
        };

        let mut directory = vec![0; MAX_PATH as usize + 1];
        loop {
            let limit = directory.len() as u32 - 1;
            let count = unsafe { GetTempPathW(limit, directory.as_mut_ptr()) };
            if count == 0 {
                return Err(FAIL);
            }
            if count > limit {
                directory.resize(count as usize + 1, 0);
            } else {
                break;
            }
        }
        if !file_exists(&wide_c_string(directory.as_ptr())) {
            return Err(FAIL);
        }
        let mut temp_file = vec![0; MAX_PATH as usize + 1];
        let prefix = crate::platform::windows_wide(prefix);
        if unsafe {
            GetTempFileNameW(
                directory.as_ptr(),
                prefix.as_ptr(),
                0,
                temp_file.as_mut_ptr(),
            )
        } == 0
        {
            return Err(FAIL);
        }
        Ok(wide_c_string(temp_file.as_ptr()))
    }
}

pub fn remove_file(path: &[u8]) -> SlangResult {
    #[cfg(unix)]
    let removed = unsafe { libc::remove(c_path(path).as_ptr()) == 0 };
    #[cfg(windows)]
    let removed = unsafe {
        windows_sys::Win32::Storage::FileSystem::DeleteFileW(wide_path(path).as_ptr()) != 0
    };
    if removed { OK } else { FAIL }
}

pub fn remove_path(path: &[u8]) -> SlangResult {
    #[cfg(unix)]
    return remove_file(path);
    #[cfg(windows)]
    {
        match path_type(path) {
            Ok(PathType::File) => remove_file(path),
            Ok(PathType::Directory) => {
                let removed = unsafe {
                    windows_sys::Win32::Storage::FileSystem::RemoveDirectoryW(
                        wide_path(path).as_ptr(),
                    ) != 0
                };
                if removed { OK } else { FAIL }
            }
            Err(result) => result,
        }
    }
}

pub fn remove_nonempty(path: &[u8]) -> SlangResult {
    if !file_exists(path) {
        return OK;
    }

    #[cfg(unix)]
    {
        use std::ffi::{c_char, c_int, c_void};

        const FTW_PHYS: c_int = 1;
        const FTW_DEPTH: c_int = if cfg!(any(
            target_vendor = "apple",
            target_os = "cygwin",
            target_os = "android"
        )) {
            4
        } else {
            8
        };

        // libc does not expose nftw. Slang only consumes the callback's filename.
        unsafe extern "C" {
            #[cfg_attr(
                all(target_os = "macos", target_arch = "x86_64"),
                link_name = "nftw$INODE64"
            )]
            fn nftw(
                path: *const c_char,
                visit: unsafe extern "C" fn(
                    *const c_char,
                    *const c_void,
                    c_int,
                    *mut c_void,
                ) -> c_int,
                max_open: c_int,
                flags: c_int,
            ) -> c_int;
        }

        unsafe extern "C" fn remove_entry(
            path: *const c_char,
            _: *const c_void,
            _: c_int,
            _: *mut c_void,
        ) -> c_int {
            let status = unsafe { libc::remove(path) };
            if status != 0 {
                unsafe { libc::perror(path) };
            }
            status
        }

        let status = unsafe {
            nftw(
                c_path(path).as_ptr(),
                remove_entry,
                64,
                FTW_DEPTH | FTW_PHYS,
            )
        };
        if status == 0 { OK } else { FAIL }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{
            FO_DELETE, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
            SHFileOperationW,
        };
        let mut path = wide_path(path);
        path.push(0);
        let mut operation = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: path.as_ptr(),
            fFlags: (FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
            ..unsafe { std::mem::zeroed() }
        };
        if unsafe { SHFileOperationW(&mut operation) } == 0 {
            OK
        } else {
            FAIL
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum DirectoryEntryType {
    Unknown,
    File,
    Directory,
}

impl DirectoryEntryType {
    pub const fn flag(self) -> u32 {
        1 << self as u32
    }
}

pub fn find_in_path(
    path: &[u8],
    pattern: Option<&CStr>,
    mut accept: impl FnMut(DirectoryEntryType, &[u8]),
) -> SlangResult {
    #[cfg(unix)]
    {
        let Ok(entries) = fs::read_dir(os_path(path)) else {
            return NOT_FOUND;
        };
        for entry in entries.map_while(Result::ok) {
            let name = os_bytes(&entry.file_name());
            if let Some(pattern) = pattern {
                let name = c_path(&name);
                if unsafe { libc::fnmatch(pattern.as_ptr(), name.as_ptr(), 0) } != 0 {
                    continue;
                }
            }
            let Ok(metadata) = fs::metadata(os_path(&combine_path(path, &name))) else {
                continue;
            };
            let kind = if metadata.is_dir() {
                DirectoryEntryType::Directory
            } else if metadata.is_file() {
                DirectoryEntryType::File
            } else {
                DirectoryEntryType::Unknown
            };
            accept(kind, &name);
        }
        OK
    }
    #[cfg(windows)]
    {
        use std::mem::MaybeUninit;
        use windows_sys::Win32::{
            Foundation::{HANDLE, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{
                FILE_ATTRIBUTE_DIRECTORY, FindClose, FindFirstFileW, FindNextFileW,
                WIN32_FIND_DATAW,
            },
        };
        struct Search(HANDLE);
        impl Drop for Search {
            fn drop(&mut self) {
                unsafe { FindClose(self.0) };
            }
        }
        let pattern = pattern.unwrap_or(c"*");
        let search = crate::platform::windows_wide(&combine_path(path, pattern.to_bytes()));
        let mut entry = MaybeUninit::<WIN32_FIND_DATAW>::uninit();
        let handle = unsafe { FindFirstFileW(search.as_ptr(), entry.as_mut_ptr()) };
        if handle == INVALID_HANDLE_VALUE {
            return NOT_FOUND;
        }
        let search = Search(handle);
        loop {
            let data = unsafe { entry.assume_init_ref() };
            let name = wide_c_string(data.cFileName.as_ptr());
            if !matches!(name.as_slice(), b"." | b"..") {
                let kind = if data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
                    DirectoryEntryType::File
                } else {
                    DirectoryEntryType::Directory
                };
                accept(kind, &name);
            }
            if unsafe { FindNextFileW(search.0, entry.as_mut_ptr()) } == 0 {
                break;
            }
        }
        OK
    }
}

pub fn executable_path() -> Vec<u8> {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "cygwin"))]
    {
        fs::read_link("/proc/self/exe")
            .map(|path| os_bytes(path.as_os_str()))
            .unwrap_or_default()
    }
    #[cfg(target_vendor = "apple")]
    {
        let mut path = vec![0; 1024];
        loop {
            let mut len = path.len() as u32;
            match unsafe { libc::_NSGetExecutablePath(path.as_mut_ptr().cast(), &mut len) } {
                0 => {
                    path.truncate(c_string_prefix(&path).len());
                    return path;
                }
                -1 if len as usize > path.len() => path.resize(len as usize, 0),
                _ => return Vec::new(),
            }
        }
    }
    #[cfg(windows)]
    {
        String::from_utf16_lossy(&crate::platform::windows_module_path_wide(
            std::ptr::null_mut(),
        ))
        .into_bytes()
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "cygwin",
        target_vendor = "apple",
        windows
    )))]
    Vec::new()
}

fn open_file(path: &[u8], write: bool) -> Result<fs::File, SlangResult> {
    let path_type = path_type(path);
    match path_type {
        Ok(PathType::Directory) => return Err(CANNOT_OPEN),
        Err(error) if error != NOT_FOUND => return Err(error),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    if write {
        options.write(true).create(true).truncate(true);
    } else {
        options.read(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    options.open(os_path(path)).map_err(|_| CANNOT_OPEN)
}

pub fn read_all_text(path: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let file = match open_file(path, false) {
        Ok(file) => file,
        Err(status) => return status,
    };
    match StreamReader::new(file, None) {
        Ok(mut reader) => {
            *out = reader.read_to_end();
            OK
        }
        Err(_) => FAIL,
    }
}

fn read_sized_file(path: &[u8]) -> Result<(fs::File, usize), SlangResult> {
    let mut file = open_file(path, false)?;
    let size = file.seek(SeekFrom::End(0)).map_err(|_| FAIL)?;
    file.rewind().map_err(|_| FAIL)?;
    let size = usize::try_from(size).map_err(|_| FAIL)?;
    Ok((file, size))
}

pub fn read_all_bytes(path: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let (mut file, size) = match read_sized_file(path) {
        Ok(file) => file,
        Err(status) => return status,
    };
    if size > isize::MAX as usize {
        return FAIL;
    }
    if out.try_reserve(size.saturating_sub(out.len())).is_err() {
        return OUT_OF_MEMORY;
    }
    out.resize(size, 0);
    if file.read_exact(out).is_ok() {
        OK
    } else {
        FAIL
    }
}

pub fn read_all_bytes_terminated(path: &[u8], out: &mut ScopedAllocation) -> SlangResult {
    let (mut file, size) = match read_sized_file(path) {
        Ok(file) => file,
        Err(status) => return status,
    };
    if size >= isize::MAX as usize {
        return OUT_OF_MEMORY;
    }
    let data = out.allocate_terminated(size);
    if data.is_null() {
        return OUT_OF_MEMORY;
    }
    let bytes = unsafe {
        data.write_bytes(0, size);
        slice::from_raw_parts_mut(data, size)
    };
    if file.read_exact(bytes).is_ok() {
        OK
    } else {
        FAIL
    }
}

pub fn write_all_bytes(path: &[u8], bytes: &[u8]) -> SlangResult {
    match open_file(path, true) {
        Ok(mut file) => {
            if file.write_all(bytes).is_ok() {
                OK
            } else {
                FAIL
            }
        }
        Err(status) => status,
    }
}

pub fn write_all_text(path: &[u8], text: &[u8]) -> SlangResult {
    let file = match open_file(path, true) {
        Ok(file) => file,
        Err(status) => return status,
    };
    let result =
        StreamWriter::new(file, Encoding::Utf8).and_then(|mut writer| writer.write_slice(text));
    if result.is_ok() { OK } else { FAIL }
}

pub fn write_all_text_if_changed(path: &[u8], text: &[u8]) -> SlangResult {
    let mut existing = Vec::new();
    if read_all_text(path, &mut existing) == OK && existing == text {
        return OK;
    }
    write_native_text(path, text)
}

pub fn write_native_text(path: &[u8], bytes: &[u8]) -> SlangResult {
    let path = c_path(path);
    let file = unsafe { libc::fopen(path.as_ptr(), c"w".as_ptr()) };
    if file.is_null() {
        return FAIL;
    }
    let count = unsafe { libc::fwrite(bytes.as_ptr().cast(), bytes.len(), 1, file) };
    unsafe { libc::fclose(file) };
    if count == 1 { OK } else { FAIL }
}

fn is_missing_path(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

fn weakly_canonical(path: &OsPath) -> io::Result<(PathBuf, bool)> {
    if path.as_os_str().is_empty() {
        return Ok((PathBuf::new(), false));
    }
    match fs::canonicalize(path) {
        Ok(canonical) => return Ok((canonical, false)),
        Err(error) if is_missing_path(&error) => {}
        Err(error) => return Err(error),
    }

    // Resolve symlinks only in the part of the path that exists. The rest
    // uses lexical dot and parent handling, including a final separator.
    let mut prefix = PathBuf::new();
    let mut remaining = path.components().peekable();
    while let Some(&component) = remaining.peek() {
        let next = prefix.join(component);
        match fs::metadata(&next) {
            Ok(_) => {
                prefix = next;
                remaining.next();
            }
            Err(error) if is_missing_path(&error) => break,
            Err(error) => return Err(error),
        }
    }
    let mut result = if prefix.as_os_str().is_empty() {
        prefix
    } else {
        fs::canonicalize(prefix)?
    };

    let mut popped_parent = false;
    for part in remaining {
        popped_parent = false;
        if part == Component::ParentDir {
            match result.components().next_back() {
                Some(Component::Normal(_)) => {
                    result.pop();
                    popped_parent = true;
                }
                Some(Component::RootDir) => {}
                _ => result.push(part),
            }
        } else if part != Component::CurDir {
            result.push(part);
        }
    }

    let bytes = path.as_os_str().as_encoded_bytes();
    let is_separator = |byte| byte == DELIMITER || (cfg!(windows) && byte == OS_DELIMITER);
    let explicit_separator = bytes.last().copied().is_some_and(is_separator)
        || (bytes.ends_with(b".") && bytes.iter().rev().nth(1).copied().is_some_and(is_separator));
    let trailing_separator = (popped_parent || explicit_separator)
        && matches!(result.components().next_back(), Some(Component::Normal(_)));
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    Ok((result, trailing_separator))
}

#[cfg(unix)]
fn relative_os_path(path: &[u8]) -> Option<PathBuf> {
    Some(os_path(path))
}

#[cfg(windows)]
fn relative_os_path(path: &[u8]) -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::Win32::{
        Globalization::{CP_ACP, CP_OEMCP, CP_UTF8, MB_ERR_INVALID_CHARS, MultiByteToWideChar},
        Storage::FileSystem::AreFileApisANSI,
    };

    // The upstream C++ filesystem path constructor consumes narrow CRT strings.
    #[cfg(target_env = "msvc")]
    let utf8_locale = {
        unsafe extern "C" {
            fn ___lc_codepage_func() -> u32;
        }
        (unsafe { ___lc_codepage_func() }) == CP_UTF8
    };
    #[cfg(not(target_env = "msvc"))]
    let utf8_locale = false;
    let code_page = if utf8_locale {
        CP_UTF8
    } else if unsafe { AreFileApisANSI() } != 0 {
        CP_ACP
    } else {
        CP_OEMCP
    };

    let bytes = c_string_prefix(path);
    if bytes.is_empty() {
        return Some(PathBuf::new());
    }
    let length = i32::try_from(bytes.len()).ok()?;
    let convert = |target, capacity| unsafe {
        MultiByteToWideChar(
            code_page,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            length,
            target,
            capacity,
        )
    };
    let size = convert(ptr::null_mut(), 0);
    if size == 0 {
        return None;
    }
    let mut wide = vec![0; size as usize];
    (convert(wide.as_mut_ptr(), size) == size).then(|| OsString::from_wide(&wide).into())
}

pub fn relative_path(base: &[u8], path: &[u8]) -> Vec<u8> {
    let resolve = |path| weakly_canonical(&relative_os_path(path)?).ok();
    let (Some((base, _)), Some((target, trailing_separator))) = (resolve(base), resolve(path))
    else {
        return path.to_vec();
    };
    if base.has_root() != target.has_root() {
        return path.to_vec();
    }

    let mut from = base.components().peekable();
    let mut to = target.components().peekable();
    while from.peek().is_some() && from.peek() == to.peek() {
        from.next();
        to.next();
    }
    let mut parents = 0_isize;
    for component in from {
        match component {
            Component::Normal(_) => parents += 1,
            Component::ParentDir => parents -= 1,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return path.to_vec(),
        }
    }
    if parents < 0 {
        return path.to_vec();
    }

    let mut result = Vec::new();
    let mut append_relative = |part: &[u8]| {
        if !result.is_empty() {
            result.push(DELIMITER);
        }
        result.extend_from_slice(part);
    };
    for _ in 0..parents {
        append_relative(b"..");
    }
    for component in to {
        if matches!(component, Component::RootDir | Component::Prefix(_)) {
            return path.to_vec();
        }
        append_relative(&os_bytes(component.as_os_str()));
    }
    if result.is_empty() {
        result.push(b'.');
    } else if trailing_separator {
        result.push(DELIMITER);
    }
    result
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum LockType {
    #[default]
    Exclusive,
    Shared,
}

#[derive(Default)]
pub struct LockFile {
    file: Option<fs::File>,
}

impl LockFile {
    pub fn open(&mut self, path: &[u8]) -> SlangResult {
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            options
                .truncate(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        }
        self.file = options.open(os_path(path)).ok();
        if self.is_open() { OK } else { CANNOT_OPEN }
    }

    pub fn close(&mut self) {
        self.file = None;
    }

    pub fn is_open(&self) -> bool {
        self.file.is_some()
    }

    pub fn try_lock(&self, kind: LockType) -> SlangResult {
        self.acquire(kind, false)
    }

    pub fn lock(&self, kind: LockType) -> SlangResult {
        self.acquire(kind, true)
    }

    fn acquire(&self, kind: LockType, wait: bool) -> SlangResult {
        let Some(file) = &self.file else {
            return CANNOT_OPEN;
        };
        #[cfg(unix)]
        let acquired = {
            use std::os::fd::AsRawFd;
            let mut flags = if kind == LockType::Shared {
                libc::LOCK_SH
            } else {
                libc::LOCK_EX
            };
            if !wait {
                flags |= libc::LOCK_NB;
            }
            unsafe { libc::flock(file.as_raw_fd(), flags) == 0 }
        };
        #[cfg(windows)]
        let acquired = windows_acquire_lock(file, kind, wait);
        if acquired {
            OK
        } else if wait {
            INTERNAL_FAIL
        } else {
            TIME_OUT
        }
    }

    pub fn unlock(&self) -> SlangResult {
        let Some(file) = &self.file else {
            return CANNOT_OPEN;
        };
        #[cfg(unix)]
        let success = {
            use std::os::fd::AsRawFd;
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) == 0 }
        };
        #[cfg(windows)]
        let success = {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::{Storage::FileSystem::UnlockFileEx, System::IO::OVERLAPPED};

            let mut state = OVERLAPPED::default();
            unsafe { UnlockFileEx(file.as_raw_handle(), 0, u32::MAX, u32::MAX, &mut state) != 0 }
        };
        if success { OK } else { INTERNAL_FAIL }
    }
}

#[cfg(windows)]
fn windows_acquire_lock(file: &fs::File, kind: LockType, wait: bool) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx},
        System::IO::OVERLAPPED,
    };
    let mut flags = if kind == LockType::Exclusive {
        LOCKFILE_EXCLUSIVE_LOCK
    } else {
        0
    };
    if !wait {
        flags |= LOCKFILE_FAIL_IMMEDIATELY;
    }
    // A synchronous file handle lets the OS own the blocking wait while the
    // OVERLAPPED storage remains valid through the call.
    let mut state = OVERLAPPED::default();
    unsafe {
        LockFileEx(
            file.as_raw_handle(),
            flags,
            0,
            u32::MAX,
            u32::MAX,
            &mut state,
        ) != 0
    }
}

pub struct LockFileGuard<'a>(&'a LockFile);

impl<'a> LockFileGuard<'a> {
    pub fn new(file: &'a LockFile, kind: LockType) -> Self {
        file.lock(kind);
        Self(file)
    }

    pub fn try_new(file: &'a LockFile, kind: LockType) -> Result<Self, SlangResult> {
        let status = file.lock(kind);
        if status < 0 {
            Err(status)
        } else {
            Ok(Self(file))
        }
    }
}

impl Drop for LockFileGuard<'_> {
    fn drop(&mut self) {
        self.0.unlock();
    }
}
