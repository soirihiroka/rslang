// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-writer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_char, c_void},
    ptr,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{
    castable::{ComPtr, NO_INTERFACE, SlangInterface, SlangUnknown, SlangUnknownVTable, SlangUuid},
    include_system::{CANNOT_OPEN, FAIL, OK, SlangResult},
    string_util::{calc_formatted, calc_formatted_size},
};

pub type WriterFlags = u32;
pub struct WriterFlag;
impl WriterFlag {
    pub const IS_STATIC: WriterFlags = 1;
    pub const IS_CONSOLE: WriterFlags = 2;
    pub const IS_UNOWNED: WriterFlags = 4;
    pub const AUTO_FLUSH: WriterFlags = 8;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum WriterMode {
    Text = 0,
    Binary = 1,
}

pub type DiagnosticCallback = unsafe extern "C" fn(*const c_char, *mut c_void);

#[repr(C)]
pub struct SlangWriterVTable {
    pub unknown: SlangUnknownVTable,
    pub begin_append_buffer: unsafe extern "system" fn(*mut c_void, usize) -> *mut c_char,
    pub end_append_buffer:
        unsafe extern "system" fn(*mut c_void, *mut c_char, usize) -> SlangResult,
    pub write: unsafe extern "system" fn(*mut c_void, *const c_char, usize) -> SlangResult,
    pub flush: unsafe extern "system" fn(*mut c_void),
    pub is_console: unsafe extern "system" fn(*mut c_void) -> bool,
    pub set_mode: unsafe extern "system" fn(*mut c_void, u32) -> SlangResult,
}

#[repr(C)]
pub struct SlangWriter {
    pub vtable: *const SlangWriterVTable,
}

unsafe impl SlangInterface for SlangWriter {
    const UUID: SlangUuid = SlangUuid::new(
        0xec457f0e,
        0x9add,
        0x4e6b,
        [0x85, 0x1c, 0xd7, 0xfa, 0x71, 0x6d, 0x15, 0xfd],
    );
}

#[derive(Clone, Copy)]
pub struct WriterHelper<'a> {
    writer: &'a ComPtr<SlangWriter>,
}

impl<'a> WriterHelper<'a> {
    pub fn new(writer: &'a ComPtr<SlangWriter>) -> Self {
        assert!(!writer.is_null());
        Self { writer }
    }

    pub fn writer(self) -> *mut SlangWriter {
        self.writer.get()
    }

    fn vtable(self) -> &'a SlangWriterVTable {
        // The borrowed COM reference keeps the interface alive for the call.
        unsafe { &*(*self.writer()).vtable }
    }

    pub fn write(self, bytes: &[u8]) -> SlangResult {
        unsafe { (self.vtable().write)(self.writer().cast(), bytes.as_ptr().cast(), bytes.len()) }
    }

    pub fn put(self, text: &CStr) -> SlangResult {
        self.write(text.to_bytes())
    }

    pub fn flush(self) {
        unsafe { (self.vtable().flush)(self.writer().cast()) }
    }

    pub fn is_console(self) -> bool {
        unsafe { (self.vtable().is_console)(self.writer().cast()) }
    }

    pub fn set_mode(self, mode: WriterMode) -> SlangResult {
        unsafe { (self.vtable().set_mode)(self.writer().cast(), mode as u32) }
    }

    /// Size once, then render directly into the writer's reservation.
    ///
    /// # Safety
    /// The formatter must not access this writer or invalidate its storage
    /// during the call. It must follow the snprintf size and output contract.
    pub unsafe fn print(self, mut print: impl FnMut(&mut [u8]) -> libc::c_int) -> SlangResult {
        let len = calc_formatted_size(&mut print);
        if len == 0 {
            return OK;
        }
        // The extra byte holds the terminator and is never committed.
        unsafe { self.append_with(len + 1, len, |buffer| calc_formatted(buffer, print)) }
    }

    /// # Safety
    /// The producer may only access the reservation through its buffer
    /// argument. It must not reenter the writer during the fill.
    pub(crate) unsafe fn append_with(
        self,
        capacity: usize,
        commit: usize,
        fill: impl FnOnce(&mut [u8]),
    ) -> SlangResult {
        assert!(commit <= capacity && capacity <= isize::MAX as usize);
        let table = self.vtable();
        let this = self.writer().cast();
        let dst = unsafe { (table.begin_append_buffer)(this, capacity) };
        if dst.is_null() {
            return FAIL;
        }
        // Native writers may provide uninitialized storage. End the reservation
        // even if formatting panics, so the next writer can acquire it.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let buffer = unsafe {
                dst.write_bytes(0, capacity);
                std::slice::from_raw_parts_mut(dst.cast(), capacity)
            };
            fill(buffer);
        }));
        let count = if result.is_ok() { commit } else { 0 };
        let status = unsafe { (table.end_append_buffer)(this, dst, count) };
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
        status
    }
}

enum Destination {
    Null,
    File(*mut libc::FILE),
    Callback(DiagnosticCallback, *mut c_void),
    String(*mut Vec<u8>),
}

#[derive(Default)]
struct AppendBuffer {
    active: bool,
    bytes: Vec<u8>,
    start: *mut c_char,
    capacity: usize,
}

/// The single outstanding append reservation survives the gap between two
/// vtable calls. No Rust mutex guard or mutable reference crosses that gap.
#[repr(C)]
pub struct BaseWriter {
    interface: SlangWriter,
    references: AtomicU32,
    flags: WriterFlags,
    destination: Destination,
    buffer: Mutex<AppendBuffer>,
    available: Condvar,
}

impl BaseWriter {
    fn create(destination: Destination, flags: WriterFlags) -> ComPtr<SlangWriter> {
        let object = Box::new(Self {
            interface: SlangWriter {
                vtable: &WRITER_VTABLE,
            },
            references: AtomicU32::new(1),
            flags,
            destination,
            buffer: Mutex::default(),
            available: Condvar::new(),
        });
        unsafe { ComPtr::from_owned(Box::into_raw(object).cast()) }
    }

    /// # Safety
    /// The pointer must identify a Rust-created static writer after its last
    /// reference was released. No later accesses to the writer are permitted.
    pub unsafe fn destroy_static(writer: *mut SlangWriter) {
        let object = unsafe { Box::from_raw(writer.cast::<Self>()) };
        assert_ne!(object.flags & WriterFlag::IS_STATIC, 0);
        assert_eq!(object.references.load(Ordering::Acquire), 0);
    }

    fn write(&self, bytes: &[u8]) -> SlangResult {
        match self.destination {
            Destination::Null => OK,
            Destination::File(file) => {
                let count = unsafe { libc::fwrite(bytes.as_ptr().cast(), 1, bytes.len(), file) };
                if self.flags & WriterFlag::AUTO_FLUSH != 0 {
                    unsafe { libc::fflush(file) };
                }
                if count == bytes.len() { OK } else { FAIL }
            }
            Destination::String(builder) => {
                if !bytes.is_empty() {
                    unsafe { (*builder).extend_from_slice(bytes) };
                }
                OK
            }
            Destination::Callback(callback, context) => {
                if !bytes.is_empty() {
                    let mut terminated = Vec::with_capacity(bytes.len() + 1);
                    terminated.extend_from_slice(bytes);
                    terminated.push(0);
                    unsafe { callback(terminated.as_ptr().cast(), context) };
                }
                OK
            }
        }
    }
}

impl Drop for BaseWriter {
    fn drop(&mut self) {
        if let Destination::File(file) = self.destination {
            unsafe {
                libc::fflush(file);
                if self.flags & WriterFlag::IS_UNOWNED == 0 {
                    libc::fclose(file);
                }
            }
        }
    }
}

unsafe extern "system" fn query_interface(
    raw: *mut c_void,
    guid: *const SlangUuid,
    out: *mut *mut c_void,
) -> SlangResult {
    let guid = unsafe { *guid };
    if guid != SlangUnknown::UUID && guid != SlangWriter::UUID {
        return NO_INTERFACE;
    }
    unsafe {
        add_ref(raw);
        *out = raw;
    }
    OK
}

unsafe extern "system" fn add_ref(raw: *mut c_void) -> u32 {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    object.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(raw: *mut c_void) -> u32 {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    let count = object.references.fetch_sub(1, Ordering::AcqRel) - 1;
    if count == 0 && object.flags & WriterFlag::IS_STATIC == 0 {
        unsafe { drop(Box::from_raw(raw.cast::<BaseWriter>())) };
    }
    count
}

unsafe extern "system" fn begin_append_buffer(raw: *mut c_void, max: usize) -> *mut c_char {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    let mut buffer = object.buffer.lock().unwrap();
    // Only AppendBufferWriter serializes reservations. The string and callback
    // overrides permit a new begin when an unused reservation was abandoned.
    if matches!(object.destination, Destination::File(_) | Destination::Null) {
        buffer = object.available.wait_while(buffer, |b| b.active).unwrap();
    }
    buffer.active = true;
    buffer.capacity = max;
    buffer.start = match object.destination {
        Destination::String(builder) => {
            // The caller guarantees exclusive access to the builder throughout
            // the reservation. Only committed bytes will contribute to its length.
            let builder = unsafe { &mut *builder };
            builder.reserve(max);
            builder.spare_capacity_mut().as_mut_ptr().cast()
        }
        _ => {
            let extra = usize::from(matches!(object.destination, Destination::Callback(..)));
            buffer.bytes.resize(max + extra, 0);
            buffer.bytes.as_mut_ptr().cast()
        }
    };
    buffer.start
}

unsafe extern "system" fn end_append_buffer(
    raw: *mut c_void,
    start: *mut c_char,
    count: usize,
) -> SlangResult {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    let mut buffer = object.buffer.lock().unwrap();
    if !buffer.active || start != buffer.start || count > buffer.capacity {
        return FAIL;
    }
    let result = match object.destination {
        Destination::String(builder) => {
            // SAFETY: the append contract initializes count bytes in the reserved space.
            let builder = unsafe { &mut *builder };
            unsafe { builder.set_len(builder.len() + count) };
            OK
        }
        Destination::Callback(callback, context) if count != 0 => {
            // The callback observes exactly the pointer returned by begin.
            // Keep its storage alive outside the lock during callback dispatch.
            let mut bytes = std::mem::take(&mut buffer.bytes);
            bytes[count] = 0;
            buffer.active = false;
            object.available.notify_one();
            drop(buffer);
            unsafe { callback(bytes.as_ptr().cast(), context) };
            return OK;
        }
        _ => object.write(&buffer.bytes[..count]),
    };
    buffer.active = false;
    buffer.bytes.clear();
    object.available.notify_one();
    result
}

unsafe extern "system" fn write(
    raw: *mut c_void,
    text: *const c_char,
    count: usize,
) -> SlangResult {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    // NullWriter never inspects the pointer, even for a nonzero count.
    if matches!(object.destination, Destination::Null) {
        return OK;
    }
    if count > isize::MAX as usize || (count != 0 && text.is_null()) {
        return FAIL;
    }
    if count != 0
        && let Destination::Callback(callback, context) = object.destination
    {
        let buffer = object.buffer.lock().unwrap();
        if buffer.active
            && let Some(offset) = text.addr().checked_sub(buffer.start.addr())
            && let Some(end) = offset.checked_add(count)
            && end <= buffer.capacity
        {
            // The callback reservation includes a spare byte even at full
            // capacity. As in Slang, a slice of it must retain pointer identity.
            unsafe { *buffer.start.add(end) = 0 };
            drop(buffer);
            unsafe { callback(text, context) };
            return OK;
        }
    }
    let bytes = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(text.cast(), count) }
    };
    object.write(bytes)
}

unsafe extern "system" fn flush(raw: *mut c_void) {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    if let Destination::File(file) = object.destination {
        unsafe { libc::fflush(file) };
    }
}

unsafe extern "system" fn is_console(raw: *mut c_void) -> bool {
    let object = unsafe { &*raw.cast::<BaseWriter>() };
    object.flags & WriterFlag::IS_CONSOLE != 0
}

unsafe extern "system" fn set_mode(_raw: *mut c_void, _mode: u32) -> SlangResult {
    #[cfg(windows)]
    if _mode == WriterMode::Binary as u32 {
        let object = unsafe { &*_raw.cast::<BaseWriter>() };
        if let Destination::File(file) = object.destination {
            unsafe extern "C" {
                fn _setmode(fd: libc::c_int, mode: libc::c_int) -> libc::c_int;
            }
            unsafe { _setmode(libc::fileno(file), libc::O_BINARY) };
            return OK;
        }
    }
    FAIL
}

static WRITER_VTABLE: SlangWriterVTable = SlangWriterVTable {
    unknown: SlangUnknownVTable {
        query_interface,
        add_ref,
        release,
    },
    begin_append_buffer,
    end_append_buffer,
    write,
    flush,
    is_console,
    set_mode,
};

pub struct NullWriter;
impl NullWriter {
    pub fn create(flags: WriterFlags) -> ComPtr<SlangWriter> {
        BaseWriter::create(Destination::Null, flags)
    }
}

pub struct StringWriter;
impl StringWriter {
    /// # Safety
    /// Keep the builder valid and stationary while the writer is live. Calls
    /// require exclusive access to the builder, including the entire interval
    /// from beginAppendBuffer to endAppendBuffer.
    pub unsafe fn create(builder: *mut Vec<u8>, flags: WriterFlags) -> ComPtr<SlangWriter> {
        BaseWriter::create(Destination::String(builder), flags)
    }
}

pub struct CallbackWriter;
impl CallbackWriter {
    /// # Safety
    /// The callback and its context must remain valid until the final release.
    /// The callback may read the C string only during the call. An append
    /// reservation is exclusive until committed or abandoned. A message can
    /// borrow that reservation. During dispatch the callback must not begin,
    /// end, modify, or allow concurrent or reentrant access to any reservation
    /// on this writer.
    pub unsafe fn create(
        callback: DiagnosticCallback,
        context: *mut c_void,
        flags: WriterFlags,
    ) -> ComPtr<SlangWriter> {
        BaseWriter::create(Destination::Callback(callback, context), flags)
    }
}

pub struct FileWriter;
impl FileWriter {
    /// # Safety
    /// The file must be open and valid for the call.
    pub unsafe fn is_file_console(file: *mut libc::FILE) -> bool {
        unsafe { libc::isatty(libc::fileno(file)) != 0 }
    }

    /// # Safety
    /// The file must be open and valid for the call.
    pub unsafe fn default_flags(file: *mut libc::FILE) -> WriterFlags {
        if unsafe { Self::is_file_console(file) } {
            WriterFlag::IS_CONSOLE
        } else {
            0
        }
    }

    /// # Safety
    /// Pass an open file. Transfer ownership unless IS_UNOWNED is set, in
    /// which case the caller must keep it open for the writer's lifetime.
    pub unsafe fn from_file(file: *mut libc::FILE, flags: WriterFlags) -> ComPtr<SlangWriter> {
        let flags = flags | unsafe { Self::default_flags(file) };
        BaseWriter::create(Destination::File(file), flags)
    }

    pub fn create(
        path: &CStr,
        options: &CStr,
        flags: WriterFlags,
    ) -> Result<ComPtr<SlangWriter>, SlangResult> {
        #[cfg(windows)]
        let file = {
            unsafe extern "C" {
                fn fopen_s(
                    file: *mut *mut libc::FILE,
                    path: *const c_char,
                    mode: *const c_char,
                ) -> libc::c_int;
            }
            let mut file = ptr::null_mut();
            if unsafe { fopen_s(&mut file, path.as_ptr(), options.as_ptr()) } != 0 {
                return Err(CANNOT_OPEN);
            }
            file
        };
        #[cfg(not(windows))]
        let file = unsafe { libc::fopen(path.as_ptr(), options.as_ptr()) };
        if file.is_null() {
            return Err(CANNOT_OPEN);
        }
        Ok(unsafe { Self::from_file(file, flags & !WriterFlag::IS_UNOWNED) })
    }

    pub fn create_binary(
        path: &CStr,
        flags: WriterFlags,
    ) -> Result<ComPtr<SlangWriter>, SlangResult> {
        Self::create(path, c"wb", flags)
    }

    pub fn create_text(
        path: &CStr,
        flags: WriterFlags,
    ) -> Result<ComPtr<SlangWriter>, SlangResult> {
        Self::create(path, c"w", flags)
    }
}
