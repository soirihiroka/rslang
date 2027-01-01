// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-std-writers.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{c_char, c_void},
    ptr,
    rc::Rc,
    sync::atomic::{AtomicPtr, Ordering},
};

use crate::{
    castable::ComPtr,
    stream::{StdStreamType, standard_stream},
    writer::{FileWriter, SlangWriter, WriterFlag, WriterHelper},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum WriterChannel {
    Diagnostic = 0,
    StdOutput = 1,
    StdError = 2,
}
pub const WRITER_CHANNEL_COUNT: usize = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum DebugMessageType {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum DebugMessageSource {
    Layer,
    Driver,
    Slang,
}

#[repr(C)]
pub struct DebugCallbackVTable {
    pub handle_message:
        unsafe extern "system" fn(*mut c_void, DebugMessageType, DebugMessageSource, *const c_char),
}

#[repr(C)]
pub struct DebugCallback {
    pub vtable: *const DebugCallbackVTable,
}

#[derive(Default)]
pub struct StdWriters {
    writers: [ComPtr<SlangWriter>; WRITER_CHANNEL_COUNT],
    debug_callback: *mut DebugCallback,
}

// As in Slang, the singleton pointer is non-owning. The owner controls its
// lifetime. Channel access and Rc operations are confined to that thread.
static SINGLETON: AtomicPtr<StdWriters> = AtomicPtr::new(ptr::null_mut());

impl StdWriters {
    pub fn writer(&self, channel: WriterChannel) -> &ComPtr<SlangWriter> {
        &self.writers[channel as usize]
    }

    pub fn set_writer(&mut self, channel: WriterChannel, writer: ComPtr<SlangWriter>) {
        self.writers[channel as usize] = writer;
    }

    pub fn debug_callback(&self) -> *mut DebugCallback {
        self.debug_callback
    }

    pub fn set_debug_callback(&mut self, callback: *mut DebugCallback) {
        self.debug_callback = callback;
    }

    pub fn flush_writers(&self) {
        for writer in &self.writers {
            let writer = writer.clone();
            if !writer.is_null() {
                WriterHelper::new(&writer).flush();
            }
        }
    }

    pub fn create_default() -> Rc<Self> {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::{
                Globalization::CP_UTF8,
                System::Console::{SetConsoleCP, SetConsoleOutputCP},
            };
            SetConsoleCP(CP_UTF8);
            SetConsoleOutputCP(CP_UTF8);
        }
        let mut context = Self::default();
        for (channel, stream) in [
            (WriterChannel::StdError, StdStreamType::ErrorOut),
            (WriterChannel::StdOutput, StdStreamType::Out),
        ] {
            // The process owns both standard streams.
            context.set_writer(channel, unsafe {
                FileWriter::from_file(
                    standard_stream(stream),
                    WriterFlag::AUTO_FLUSH | WriterFlag::IS_UNOWNED,
                )
            });
        }
        Rc::new(context)
    }

    pub fn singleton() -> *const Self {
        SINGLETON.load(Ordering::Acquire)
    }

    pub fn set_singleton(context: Option<&Rc<Self>>) {
        let raw = context.map_or(ptr::null_mut(), |rc| {
            let raw = Rc::into_raw(Rc::clone(rc));
            // Store an address suitable for Rc::increment_strong_count without
            // retaining the context. The caller still owns the original Rc.
            unsafe { Rc::decrement_strong_count(raw) };
            raw.cast_mut()
        });
        SINGLETON.store(raw, Ordering::Release);
    }

    /// # Safety
    /// Serialize singleton changes and use the owning thread. Any registered
    /// context must still be held in the original Rc allocation. Keep the returned
    /// Rc at a stable address (do not move its contents out or use make_mut)
    /// until the singleton has been cleared.
    pub unsafe fn init_default_singleton() -> Rc<Self> {
        let existing = Self::singleton();
        if existing.is_null() {
            let defaults = Self::create_default();
            Self::set_singleton(Some(&defaults));
            defaults
        } else {
            unsafe {
                Rc::increment_strong_count(existing);
                Rc::from_raw(existing)
            }
        }
    }

    unsafe fn helper<'a>(channel: WriterChannel) -> WriterHelper<'a> {
        let context = Self::singleton();
        assert!(!context.is_null());
        WriterHelper::new(unsafe { &*context }.writer(channel))
    }

    /// # Safety
    /// Use on the owning thread with an initialized error channel. Keep the
    /// context alive and unmodified for the lifetime of the helper.
    pub unsafe fn error<'a>() -> WriterHelper<'a> {
        unsafe { Self::helper(WriterChannel::StdError) }
    }

    /// # Safety
    /// Use on the owning thread with an initialized output channel. Keep the
    /// context alive and unmodified for the lifetime of the helper.
    pub unsafe fn out<'a>() -> WriterHelper<'a> {
        unsafe { Self::helper(WriterChannel::StdOutput) }
    }

    /// # Safety
    /// Use on the owning thread with an initialized diagnostic channel. Keep
    /// the context alive and unmodified for the lifetime of the helper.
    pub unsafe fn diagnostic<'a>() -> WriterHelper<'a> {
        unsafe { Self::helper(WriterChannel::Diagnostic) }
    }
}

impl Drop for StdWriters {
    fn drop(&mut self) {
        let _ =
            SINGLETON.compare_exchange(self, ptr::null_mut(), Ordering::AcqRel, Ordering::Relaxed);
    }
}
