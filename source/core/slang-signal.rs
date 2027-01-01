// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-signal.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::source_loc::c_string_prefix;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct SignalType(pub i32);

impl SignalType {
    pub const UNEXPECTED: Self = Self(0);
    pub const UNIMPLEMENTED: Self = Self(1);
    pub const ASSERT_FAILURE: Self = Self(2);
    pub const UNREACHABLE: Self = Self(3);
    pub const INVALID_OPERATION: Self = Self(4);
    pub const ABORT_COMPILATION: Self = Self(5);

    fn text(self) -> &'static [u8] {
        match self {
            Self::UNEXPECTED => b"unexpected",
            Self::UNIMPLEMENTED => b"unimplemented",
            Self::ASSERT_FAILURE => b"assert failure",
            Self::UNREACHABLE => b"hit unreachable code",
            Self::INVALID_OPERATION => b"invalid operation",
            Self::ABORT_COMPILATION => b"abort compilation",
            _ => b"unhandled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Signal {
    InternalError(Vec<u8>),
    InvalidOperation(Vec<u8>),
    AbortCompilation(Vec<u8>),
}

impl Signal {
    pub fn message(&self) -> &[u8] {
        match self {
            Self::InternalError(msg)
            | Self::InvalidOperation(msg)
            | Self::AbortCompilation(msg) => msg,
        }
    }
}

thread_local! {
    static LAST_SIGNAL: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

pub fn get_last_signal_message() -> Vec<u8> {
    LAST_SIGNAL.with_borrow(Clone::clone)
}

/// Also used by fatal diagnostics which return the abort through Result.
pub(crate) fn record_signal(kind: SignalType, message: Option<&[u8]>) -> Vec<u8> {
    let mut text = kind.text().to_vec();
    if let Some(message) = message {
        text.extend_from_slice(b": ");
        text.extend_from_slice(c_string_prefix(message));
    }
    LAST_SIGNAL.with_borrow_mut(|last| last.clone_from(&text));
    text
}

#[cold]
pub fn handle_signal(kind: SignalType, message: Option<&[u8]>) -> ! {
    let text = record_signal(kind, message);
    #[cfg(panic = "unwind")]
    {
        let error = match kind {
            SignalType::INVALID_OPERATION => Signal::InvalidOperation(text),
            SignalType::ABORT_COMPILATION => Signal::AbortCompilation(text),
            _ => Signal::InternalError(text),
        };
        // Like throwing a Slang exception, this skips the process panic hook.
        std::panic::resume_unwind(Box::new(error))
    }
    #[cfg(panic = "abort")]
    {
        drop(text);
        breakpoint()
    }
}

// Match SLANG_BREAKPOINT in builds without exception handling.
#[cfg(all(panic = "abort", windows, target_env = "msvc"))]
fn breakpoint() -> ! {
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::DebugBreak();
    }
    std::process::exit(crate::test_tool_util::ToolReturnCode::InternalCompilerError as i32)
}

#[cfg(all(panic = "abort", not(all(windows, target_env = "msvc"))))]
fn breakpoint() -> ! {
    // These are the compiler trap instructions on Slang's hosted targets.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    unsafe {
        std::arch::asm!("ud2", options(noreturn, nostack))
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("brk #1", options(noreturn, nostack))
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    std::process::abort()
}

// Keep assert mode lookup independent of the compiler's allocating containers.
#[cfg(not(all(windows, target_env = "msvc")))]
fn assert_mode(buffer: &mut [u8; 64]) -> &[u8] {
    let value = unsafe { libc::getenv(c"SLANG_ASSERT".as_ptr()) };
    if value.is_null() {
        return &[];
    }
    let bytes = unsafe { std::ffi::CStr::from_ptr(value) }.to_bytes();
    if bytes.len() >= buffer.len() {
        return &[];
    }
    buffer[..bytes.len()].copy_from_slice(bytes);
    &buffer[..bytes.len()]
}

#[cfg(all(windows, target_env = "msvc"))]
fn assert_mode(buffer: &mut [u8; 64]) -> &[u8] {
    use std::ffi::c_char;
    unsafe extern "C" {
        fn getenv_s(
            size: *mut usize,
            buffer: *mut c_char,
            capacity: usize,
            name: *const c_char,
        ) -> i32;
    }
    let mut len = 0;
    let status = unsafe {
        getenv_s(
            &mut len,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c"SLANG_ASSERT".as_ptr(),
        )
    };
    if status != 0 || len == 0 {
        return &[];
    }
    &buffer[..len - 1]
}

#[cfg(all(windows, target_env = "msvc"))]
fn system_assert(mode: &[u8]) {
    use windows_sys::Win32::System::Diagnostics::Debug::{DebugBreak, IsDebuggerPresent};
    let stop = mode.eq_ignore_ascii_case(b"debugbreak");
    if stop && unsafe { IsDebuggerPresent() } != 0 {
        unsafe {
            DebugBreak();
        }
    } else if cfg!(debug_assertions) && (stop || mode.eq_ignore_ascii_case(b"system")) {
        unsafe extern "C" {
            fn _wassert(expr: *const u16, file: *const u16, line: u32);
        }
        let expression = if stop {
            windows_sys::core::w!(r#"!"SLANG_ASSERT triggered (no debugger attached)""#)
        } else {
            windows_sys::core::w!(r#"!"SLANG_ASSERT triggered""#)
        };
        unsafe {
            _wassert(
                expression,
                windows_sys::core::w!("slang-signal.rs"),
                line!(),
            );
        }
    }
}

#[cold]
pub fn handle_assert(message: Option<&[u8]>, file: Option<&[u8]>, line: i32, release: bool) {
    let mut env = [0u8; 64];
    let mode = assert_mode(&mut env);
    if !release
        && (mode.eq_ignore_ascii_case(b"release-asserts-only")
            || mode.eq_ignore_ascii_case(b"release-assert-only"))
    {
        return;
    }
    #[cfg(all(windows, target_env = "msvc"))]
    system_assert(mode);

    let path = c_string_prefix(file.unwrap_or(b"unknown"));
    let basename = path.rsplit(|&b| b == b'/' || b == b'\\').next().unwrap();
    let message = c_string_prefix(message.unwrap_or(b"unknown assert"));
    // Reproduce snprintf's 1023-byte limit, including arbitrary non-UTF8 bytes.
    use std::io::Write;
    let mut buffer = [0u8; 1024];
    let mut out = &mut buffer[..1023];
    let _ = out.write_all(basename);
    let _ = write!(out, "({line}): ");
    let _ = out.write_all(message);
    handle_signal(SignalType::ASSERT_FAILURE, Some(&buffer))
}

#[macro_export]
macro_rules! slang_assert_failure {
    ($message:expr) => {
        $crate::signal::handle_assert($message, Some(file!().as_bytes()), line!() as i32, false)
    };
}
