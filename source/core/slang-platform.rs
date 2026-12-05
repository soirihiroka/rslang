// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-platform.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_void},
    io::Write as _,
    ptr::NonNull,
};

use crate::include_system::{FAIL, NOT_FOUND, OK, SlangResult};

pub const NOT_IMPLEMENTED: SlangResult = 0x8000_4001_u32 as i32;
pub const NOT_AVAILABLE: SlangResult = 0x8200_0007_u32 as i32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PlatformKind {
    Unknown,
    WinRt,
    XboxOne,
    Win64,
    Win32,
    X360,
    Android,
    Linux,
    Ios,
    Osx,
    Ps3,
    Ps4,
    Psp2,
    WiiU,
    CountOf,
}

impl PlatformKind {
    pub const fn flag(self) -> u32 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PlatformFamily {
    Unknown,
    Windows,
    Microsoft,
    Linux,
    Apple,
    Unix,
    CountOf,
}

impl PlatformFamily {
    pub const fn flags(self) -> u32 {
        use PlatformKind as K;
        const WINDOWS: u32 = K::WinRt.flag() | K::Win32.flag() | K::Win64.flag();
        const LINUX: u32 = K::Linux.flag() | K::Android.flag();
        const APPLE: u32 = K::Ios.flag() | K::Osx.flag();
        match self {
            Self::Unknown => 0,
            Self::Windows => WINDOWS,
            Self::Microsoft => WINDOWS | K::X360.flag() | K::XboxOne.flag(),
            Self::Linux => LINUX,
            Self::Apple => APPLE,
            Self::Unix => LINUX | APPLE,
            Self::CountOf => panic!("invalid platform family"),
        }
    }

    pub const fn contains(self, kind: PlatformKind) -> bool {
        self.flags() & kind.flag() != 0
    }
}

pub const fn platform_kind() -> PlatformKind {
    if cfg!(target_vendor = "uwp") {
        PlatformKind::WinRt
    } else if cfg!(all(windows, target_pointer_width = "64")) {
        PlatformKind::Win64
    } else if cfg!(windows) {
        PlatformKind::Win32
    } else if cfg!(target_os = "android") {
        PlatformKind::Android
    } else if cfg!(any(target_os = "linux", target_os = "cygwin")) {
        PlatformKind::Linux
    } else if cfg!(target_os = "macos") {
        PlatformKind::Osx
    } else if cfg!(target_vendor = "apple") {
        PlatformKind::Ios
    } else {
        PlatformKind::Unknown
    }
}

pub fn is_path_delimiter(byte: u8) -> bool {
    matches!(byte, b'/' | b'\\')
}

pub fn path_file_name(path: &[u8]) -> &[u8] {
    path.rsplit(|&byte| is_path_delimiter(byte))
        .next()
        .unwrap_or_default()
}

pub fn path_parent(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|&byte| is_path_delimiter(byte)) {
        Some(index) => &path[..index],
        None => b"",
    }
}

pub fn combine_path_into(parent: &[u8], name: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(parent);
    if !parent.is_empty() && !name.is_empty() {
        if !parent.last().copied().is_some_and(is_path_delimiter) {
            let prefix = &parent[..parent.len().min(32)];
            out.push(if cfg!(windows) && !prefix.contains(&b'/') {
                b'\\'
            } else {
                b'/'
            });
        }
        debug_assert!(!is_path_delimiter(name[0]));
    }
    out.extend_from_slice(name);
}

pub fn append_platform_file_name(name: &[u8], out: &mut Vec<u8>) {
    if cfg!(any(windows, target_os = "cygwin")) {
        out.extend_from_slice(name);
        out.extend_from_slice(b".dll");
    } else if cfg!(target_vendor = "apple") {
        out.extend_from_slice(b"lib");
        out.extend_from_slice(name);
        out.extend_from_slice(b".dylib");
    } else if cfg!(any(target_os = "linux", target_os = "android")) {
        if !name.starts_with(b"lib") {
            out.extend_from_slice(b"lib");
        }
        out.extend_from_slice(name);
        if !name.windows(4).any(|bytes| bytes == b".so.") {
            out.extend_from_slice(b".so");
        }
    } else {
        out.extend_from_slice(name);
    }
}

pub fn calc_platform_path_into(path: &[u8], out: &mut Vec<u8>) {
    let parent = path_parent(path);
    let filename = path_file_name(path);
    if !parent.is_empty() {
        let mut platform_name = Vec::new();
        append_platform_file_name(filename, &mut platform_name);
        combine_path_into(parent, &platform_name, out);
    } else if !filename.is_empty() {
        append_platform_file_name(filename, out);
    }
}

pub fn calc_platform_path(path: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    calc_platform_path_into(path, &mut result);
    result
}

pub fn is_unclosable(path: &[u8]) -> bool {
    const PREFIXES: &[&[u8]] = &[
        b"slang-llvm",
        b"libslang-llvm",
        b"libdxcompiler",
        b"libdxvk_d3d11",
        b"libdxvk_dxgi",
    ];
    let filename = path_file_name(path);
    PREFIXES.iter().any(|prefix| {
        filename.get(..prefix.len()).is_some_and(|start| {
            if cfg!(windows) {
                start.eq_ignore_ascii_case(prefix)
            } else {
                start == *prefix
            }
        })
    })
}

pub struct SharedLibrary(NonNull<c_void>);

impl SharedLibrary {
    /// Loads a library after applying Slang's platform prefix and suffix rules.
    ///
    /// # Safety
    ///
    /// The caller must trust the library and any code the platform loader runs.
    pub unsafe fn load(path: &CStr) -> Result<Self, SlangResult> {
        let platform_path = std::ffi::CString::new(calc_platform_path(path.to_bytes())).unwrap();
        unsafe { Self::load_platform(&platform_path) }
    }

    /// Loads a fully decorated path or the current process for an empty path.
    ///
    /// # Safety
    ///
    /// The caller must trust the library and any code the platform loader runs.
    pub unsafe fn load_platform(path: &CStr) -> Result<Self, SlangResult> {
        unsafe { native::load(path) }.map(Self)
    }

    pub fn symbol(&self, name: &CStr) -> *mut c_void {
        unsafe { native::symbol(self.0, name) }
    }
}

impl Drop for SharedLibrary {
    fn drop(&mut self) {
        unsafe { native::unload(self.0) };
    }
}

pub fn instance_path(out: &mut Vec<u8>) -> SlangResult {
    native::instance_path(out)
}

pub fn append_result(result: SlangResult, out: &mut Vec<u8>) -> SlangResult {
    native::append_result(result, out)
}

pub fn environment_variable(name: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let name = crate::source_loc::c_string_prefix(name);
    let name = std::ffi::CString::new(name).unwrap();
    native::environment_variable(&name, out)
}

pub fn output_debug_message(message: &CStr) -> SlangResult {
    native::output_debug_message(message)
}

pub fn backtrace() {
    native::backtrace();
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::ptr;

    pub unsafe fn load(path: &CStr) -> Result<NonNull<c_void>, SlangResult> {
        let mut mode = libc::RTLD_NOW | libc::RTLD_LOCAL;
        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "cygwin",
            target_os = "emscripten",
            target_vendor = "apple"
        ))]
        if is_unclosable(path.to_bytes()) {
            mode |= libc::RTLD_NODELETE;
        }
        let raw = if path.is_empty() {
            ptr::null()
        } else {
            path.as_ptr()
        };
        NonNull::new(unsafe { libc::dlopen(raw, mode) }).ok_or(FAIL)
    }

    pub unsafe fn unload(handle: NonNull<c_void>) {
        unsafe { libc::dlclose(handle.as_ptr()) };
    }

    pub unsafe fn symbol(handle: NonNull<c_void>, name: &CStr) -> *mut c_void {
        unsafe { libc::dlsym(handle.as_ptr(), name.as_ptr()) }
    }

    pub fn instance_path(out: &mut Vec<u8>) -> SlangResult {
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "cygwin"))]
        {
            let mut path = [0; libc::PATH_MAX as usize];
            let limit = path.len() - 1;
            let size = unsafe {
                libc::readlink(c"/proc/self/exe".as_ptr(), path.as_mut_ptr().cast(), limit)
            };
            if size < 0 {
                return FAIL;
            }
            out.clear();
            out.extend_from_slice(path_parent(&path[..size as usize]));
            if out.is_empty() { FAIL } else { OK }
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "cygwin")))]
        {
            let _ = out;
            NOT_IMPLEMENTED
        }
    }

    pub fn append_result(_: SlangResult, _: &mut Vec<u8>) -> SlangResult {
        NOT_IMPLEMENTED
    }

    pub fn environment_variable(name: &CStr, out: &mut Vec<u8>) -> SlangResult {
        let value = unsafe { libc::getenv(name.as_ptr()) };
        if value.is_null() {
            return NOT_FOUND;
        }
        out.extend_from_slice(unsafe { CStr::from_ptr(value) }.to_bytes());
        OK
    }

    pub fn output_debug_message(_: &CStr) -> SlangResult {
        NOT_AVAILABLE
    }

    pub fn backtrace() {
        let mut output = std::io::stdout().lock();

        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            print_trace(&mut output, libc::backtrace, libc::backtrace_symbols);
        }
        #[cfg(slang_android_has_backtrace)]
        {
            unsafe extern "C" {
                fn backtrace(buffer: *mut *mut c_void, count: i32) -> i32;
                fn backtrace_symbols(
                    buffer: *const *mut c_void,
                    count: i32,
                ) -> *mut *mut std::ffi::c_char;
            }
            print_trace(&mut output, backtrace, backtrace_symbols);
        }
        #[cfg(not(any(
            all(target_os = "linux", target_env = "gnu"),
            slang_android_has_backtrace
        )))]
        let _ = output.write_all(b"Stack trace not available on this platform.\n");
    }

    #[cfg(any(
        all(target_os = "linux", target_env = "gnu"),
        slang_android_has_backtrace
    ))]
    type Backtrace = unsafe extern "C" fn(*mut *mut c_void, i32) -> i32;
    #[cfg(any(
        all(target_os = "linux", target_env = "gnu"),
        slang_android_has_backtrace
    ))]
    type BacktraceSymbols =
        unsafe extern "C" fn(*const *mut c_void, i32) -> *mut *mut std::ffi::c_char;

    #[cfg(any(
        all(target_os = "linux", target_env = "gnu"),
        slang_android_has_backtrace
    ))]
    fn print_trace(output: &mut impl std::io::Write, trace: Backtrace, symbols: BacktraceSymbols) {
        let mut frames = [ptr::null_mut(); 64];
        let count = unsafe { trace(frames.as_mut_ptr(), frames.len() as i32) };
        let symbols = unsafe { symbols(frames.as_ptr(), count) };
        if !symbols.is_null() {
            for index in 0..count as usize {
                let symbol = unsafe { CStr::from_ptr(*symbols.add(index)) };
                let _ = output.write_all(symbol.to_bytes());
                let _ = output.write_all(b"\n");
            }
            unsafe { libc::free(symbols.cast()) };
        }
        let _ = output.write_all(b"\n");
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{ffi::c_char, ptr, slice};
    use windows_sys::Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_INVALID_ACCESS, ERROR_INVALID_DATA,
            ERROR_MOD_NOT_FOUND, ERROR_PATH_NOT_FOUND, FreeLibrary, GetLastError, LocalFree,
        },
        System::{
            Diagnostics::Debug::{
                FORMAT_MESSAGE_ALLOCATE_BUFFER, FORMAT_MESSAGE_FROM_SYSTEM, FormatMessageW,
                OutputDebugStringW,
            },
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
                GetModuleHandleExW, GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                LoadLibraryExW, LoadLibraryW,
            },
        },
    };

    use crate::{char_encode::Encoding, include_system::CANNOT_OPEN};

    pub(super) fn wide(bytes: &[u8]) -> Vec<u16> {
        let mut encoded = Vec::new();
        Encoding::Utf16.encode(bytes, &mut encoded);
        let mut wide: Vec<_> = encoded
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        wide.push(0);
        wide
    }

    pub(crate) fn decode_wide(units: &[u16]) -> Vec<u8> {
        let bytes: Vec<_> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let mut decoded = Vec::new();
        Encoding::Utf16.decode(&bytes, &mut decoded);
        decoded
    }

    fn hresult(code: u32) -> SlangResult {
        if (code as i32) <= 0 {
            code as i32
        } else {
            ((code & 0xffff) | 0x8007_0000) as i32
        }
    }

    pub unsafe fn load(path: &CStr) -> Result<NonNull<c_void>, SlangResult> {
        if path.is_empty() {
            let mut handle = ptr::null_mut();
            if unsafe { GetModuleHandleExW(0, ptr::null(), &mut handle) } == 0 {
                return Err(FAIL);
            }
            return NonNull::new(handle).ok_or(FAIL);
        }
        let name = wide(path.to_bytes());
        let mut handle = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        if handle.is_null() {
            handle = unsafe { LoadLibraryW(name.as_ptr()) };
        }
        let Some(handle) = NonNull::new(handle) else {
            return Err(match unsafe { GetLastError() } {
                ERROR_MOD_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_FILE_NOT_FOUND => NOT_FOUND,
                ERROR_INVALID_ACCESS | ERROR_ACCESS_DENIED | ERROR_INVALID_DATA => CANNOT_OPEN,
                code => hresult(code),
            });
        };

        if is_unclosable(path.to_bytes()) {
            let mut pinned = ptr::null_mut();
            let flags = GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
            if unsafe { GetModuleHandleExW(flags, handle.as_ptr().cast(), &mut pinned) } == 0 {
                let code = unsafe { GetLastError() };
                unsafe { FreeLibrary(handle.as_ptr()) };
                return Err(hresult(code));
            }
            debug_assert_eq!(pinned, handle.as_ptr());
        }
        Ok(handle)
    }

    pub unsafe fn unload(handle: NonNull<c_void>) {
        unsafe { FreeLibrary(handle.as_ptr()) };
    }

    pub unsafe fn symbol(handle: NonNull<c_void>, name: &CStr) -> *mut c_void {
        unsafe { GetProcAddress(handle.as_ptr(), name.as_ptr().cast()) }
            .map_or(ptr::null_mut(), |function| function as *mut c_void)
    }

    pub fn instance_path(out: &mut Vec<u8>) -> SlangResult {
        let path = windows_module_file_name(ptr::null_mut());
        out.clear();
        out.extend_from_slice(path_parent(&path));
        if out.is_empty() { FAIL } else { OK }
    }

    pub(crate) fn windows_module_file_name(
        handle: windows_sys::Win32::Foundation::HMODULE,
    ) -> Vec<u8> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;

        let mut name = vec![0; 1024];
        loop {
            let len = unsafe { GetModuleFileNameW(handle, name.as_mut_ptr(), name.len() as u32) }
                as usize;
            if len == 0 {
                return Vec::new();
            }
            if len < name.len() {
                return decode_wide(&name[..len]);
            }
            name.resize(name.len() + name.len() / 2, 0);
        }
    }

    pub fn append_result(result: SlangResult, out: &mut Vec<u8>) -> SlangResult {
        if result >= 0 || result == FAIL {
            return FAIL;
        }
        let mut buffer: *mut u16 = ptr::null_mut();
        let size = unsafe {
            FormatMessageW(
                FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_ALLOCATE_BUFFER,
                ptr::null(),
                result as u32,
                1 << 10,
                ptr::from_mut(&mut buffer).cast(),
                0,
                ptr::null(),
            )
        };
        if buffer.is_null() {
            return FAIL;
        }
        out.push(b' ');
        out.extend_from_slice(&decode_wide(unsafe {
            slice::from_raw_parts(buffer, size as usize)
        }));
        unsafe { LocalFree(buffer.cast()) };
        OK
    }

    pub fn environment_variable(name: &CStr, out: &mut Vec<u8>) -> SlangResult {
        unsafe extern "C" {
            fn _dupenv_s(value: *mut *mut c_char, size: *mut usize, name: *const c_char) -> i32;
        }
        let mut value = ptr::null_mut();
        let mut size = 0;
        if unsafe { _dupenv_s(&mut value, &mut size, name.as_ptr()) } != 0 || value.is_null() {
            return NOT_FOUND;
        }
        out.extend_from_slice(unsafe { CStr::from_ptr(value) }.to_bytes());
        unsafe { libc::free(value.cast()) };
        OK
    }

    pub fn output_debug_message(message: &CStr) -> SlangResult {
        let message = wide(message.to_bytes());
        unsafe { OutputDebugStringW(message.as_ptr()) };
        OK
    }

    pub fn backtrace() {
        let _ = std::io::stdout().write_all(b"Stack trace not available on this platform.\n");
    }
}

#[cfg(windows)]
pub(crate) use native::windows_module_file_name;

#[cfg(not(any(unix, windows)))]
compile_error!("Slang platform support requires a Unix or Windows target");
