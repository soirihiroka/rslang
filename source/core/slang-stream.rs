// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-stream.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::CStr,
    ptr::{self, NonNull},
    thread,
};

use crate::{
    blob::INVALID_ARG,
    include_system::{CANNOT_OPEN, FAIL, OK, PathType, SlangResult},
    io,
    platform::{NOT_AVAILABLE, NOT_IMPLEMENTED},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum StdStreamType {
    ErrorOut,
    Out,
    In,
    CountOf,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum SeekOrigin {
    Start,
    End,
    Current,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum FileMode {
    Create,
    Open,
    CreateNew,
    Append,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum FileAccess {
    #[default]
    None,
    Read,
    Write,
    ReadWrite,
}

impl FileAccess {
    fn can_read(self) -> bool {
        matches!(self, Self::Read | Self::ReadWrite)
    }

    fn can_write(self) -> bool {
        matches!(self, Self::Write | Self::ReadWrite)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum FileShare {
    None,
    ReadOnly,
    WriteOnly,
    ReadWrite,
}

pub trait Stream: Send {
    fn position(&mut self) -> i64;
    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult;
    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult;
    fn write(&mut self, bytes: &[u8]) -> SlangResult;
    fn is_end(&self) -> bool;
    fn can_read(&self) -> bool;
    fn can_write(&self) -> bool;
    fn close(&mut self);
    fn flush(&mut self) -> SlangResult;

    fn read_exactly(&mut self, bytes: &mut [u8]) -> SlangResult {
        let mut count = 0;
        let result = self.read(bytes, &mut count);
        if result < 0 {
            return result;
        }
        if count == bytes.len() { OK } else { FAIL }
    }
}

enum MemoryStorage<'a> {
    Borrowed(&'a [u8]),
    Owned(Vec<u8>),
}

pub struct MemoryStream<'a> {
    storage: MemoryStorage<'a>,
    position: usize,
    at_end: bool,
    access: FileAccess,
}

pub type MemoryStreamBase<'a> = MemoryStream<'a>;

pub struct OwnedMemoryStream(MemoryStream<'static>);

impl<'a> MemoryStream<'a> {
    pub fn borrowed(contents: &'a [u8], access: FileAccess) -> Self {
        Self::new(MemoryStorage::Borrowed(contents), access)
    }

    fn new(storage: MemoryStorage<'a>, access: FileAccess) -> Self {
        Self {
            storage,
            position: 0,
            at_end: false,
            access,
        }
    }

    pub fn contents(&self) -> &[u8] {
        match &self.storage {
            MemoryStorage::Borrowed(bytes) => bytes,
            MemoryStorage::Owned(bytes) => bytes,
        }
    }
}

impl OwnedMemoryStream {
    pub fn new(access: FileAccess) -> Self {
        Self(MemoryStream::new(MemoryStorage::Owned(Vec::new()), access))
    }

    pub fn contents(&self) -> &[u8] {
        self.0.contents()
    }

    pub fn set_content(&mut self, bytes: &[u8]) {
        self.0.storage = MemoryStorage::Owned(bytes.to_vec());
        self.0.position = 0;
        self.0.at_end = false;
    }

    pub fn swap_contents(&mut self, bytes: &mut Vec<u8>) {
        let replacement = MemoryStorage::Owned(std::mem::take(bytes));
        let previous = std::mem::replace(&mut self.0.storage, replacement);
        *bytes = match previous {
            MemoryStorage::Owned(bytes) => bytes,
            MemoryStorage::Borrowed(_) => unreachable!("owned stream has owned storage"),
        };
        self.0.position = 0;
        self.0.at_end = false;
    }
}

impl Stream for OwnedMemoryStream {
    fn position(&mut self) -> i64 {
        self.0.position()
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        self.0.seek(origin, offset)
    }

    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        self.0.read(bytes, count)
    }

    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        self.0.write(bytes)
    }

    fn is_end(&self) -> bool {
        self.0.is_end()
    }

    fn can_read(&self) -> bool {
        self.0.can_read()
    }

    fn can_write(&self) -> bool {
        self.0.can_write()
    }

    fn close(&mut self) {
        self.0.close();
    }

    fn flush(&mut self) -> SlangResult {
        self.0.flush()
    }
}

impl Stream for MemoryStream<'_> {
    fn position(&mut self) -> i64 {
        self.position as i64
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        let length = self.contents().len() as i64;
        let base = match origin {
            SeekOrigin::Start => 0,
            SeekOrigin::End => length,
            SeekOrigin::Current => self.position as i64,
        };
        self.position = base.saturating_add(offset).clamp(0, length) as usize;
        self.at_end = false;
        OK
    }

    fn read(&mut self, destination: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        if !self.can_read() {
            return FAIL;
        }
        let remaining = &self.contents()[self.position..];
        *count = remaining.len().min(destination.len());
        destination[..*count].copy_from_slice(&remaining[..*count]);
        if *count == 0 && !destination.is_empty() {
            self.at_end = true;
        }
        self.position += *count;
        OK
    }

    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        let access = self.access;
        let MemoryStorage::Owned(storage) = &mut self.storage else {
            return NOT_IMPLEMENTED;
        };
        if !access.can_write() {
            return FAIL;
        }

        let length = storage.len();
        let Some(end) = length.checked_add(bytes.len()) else {
            return FAIL;
        };
        if storage.try_reserve(bytes.len()).is_err() {
            return FAIL;
        }
        storage.resize(end, 0);
        storage.copy_within(self.position..length, self.position + bytes.len());
        storage[self.position..self.position + bytes.len()].copy_from_slice(bytes);

        self.position += bytes.len();
        self.at_end = false;
        OK
    }

    fn is_end(&self) -> bool {
        self.at_end
    }

    fn can_read(&self) -> bool {
        self.access.can_read()
    }

    fn can_write(&self) -> bool {
        self.access.can_write()
    }

    fn close(&mut self) {
        self.access = FileAccess::None;
    }

    fn flush(&mut self) -> SlangResult {
        if self.can_write() { OK } else { NOT_AVAILABLE }
    }
}

#[derive(Default)]
pub struct FileStream {
    handle: Option<NonNull<libc::FILE>>,
    access: FileAccess,
    at_end: bool,
}

// Only this object owns its C stream, and every operation requires its exclusive borrow.
unsafe impl Send for FileStream {}

impl FileStream {
    pub fn init(&mut self, path: &[u8], mode: FileMode) -> SlangResult {
        let access = if mode == FileMode::Open {
            FileAccess::Read
        } else {
            FileAccess::Write
        };
        self.init_with_access(path, mode, access, FileShare::None)
    }

    pub fn init_with_access(
        &mut self,
        path: &[u8],
        mode: FileMode,
        access: FileAccess,
        share: FileShare,
    ) -> SlangResult {
        self.close();
        if access == FileAccess::None {
            return INVALID_ARG;
        }

        let exists = io::file_exists(path);
        if mode == FileMode::CreateNew && exists {
            return CANNOT_OPEN;
        }
        let open_mode = match (mode, access) {
            (FileMode::Open, FileAccess::Read) => c"rb",
            (FileMode::Open, FileAccess::ReadWrite) => c"r+b",
            (FileMode::Append, FileAccess::Write) => c"ab",
            (FileMode::Append, FileAccess::ReadWrite) => c"a+b",
            (FileMode::Create | FileMode::CreateNew, FileAccess::ReadWrite) => c"w+b",
            (_, FileAccess::Write) => c"wb",
            _ => return INVALID_ARG,
        };
        if exists {
            match io::path_type(path) {
                Ok(PathType::File) => {}
                Ok(_) => return CANNOT_OPEN,
                Err(status) => return status,
            }
        }

        self.handle = NonNull::new(if mode == FileMode::CreateNew {
            native::open_exclusive(path, open_mode, access, share)
        } else {
            native::open(path, open_mode, share)
        });
        if self.handle.is_none() {
            return CANNOT_OPEN;
        }
        self.access = access;
        OK
    }
}

impl Drop for FileStream {
    fn drop(&mut self) {
        self.close();
    }
}

impl Stream for FileStream {
    fn position(&mut self) -> i64 {
        self.handle.map_or(-1, |handle| native::position(handle))
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        let Some(handle) = self.handle else {
            return FAIL;
        };
        let origin = match origin {
            SeekOrigin::Start => libc::SEEK_SET,
            SeekOrigin::End => libc::SEEK_END,
            SeekOrigin::Current => libc::SEEK_CUR,
        };
        self.at_end = false;
        if native::seek(handle, offset, origin) {
            OK
        } else {
            FAIL
        }
    }

    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        let Some(handle) = self.handle else {
            return FAIL;
        };
        *count = unsafe { libc::fread(bytes.as_mut_ptr().cast(), 1, bytes.len(), handle.as_ptr()) };
        if *count != 0 || bytes.is_empty() || self.at_end {
            return OK;
        }

        let current = native::position(handle);
        if current < 0 || !native::seek_for_eof(handle, 0, libc::SEEK_END) {
            return FAIL;
        }
        let size = native::position(handle);
        if !native::seek_for_eof(handle, current, libc::SEEK_SET) || size < 0 || current < size {
            return FAIL;
        }
        self.at_end = true;
        OK
    }

    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        let Some(handle) = self.handle else {
            return FAIL;
        };
        let count = unsafe { libc::fwrite(bytes.as_ptr().cast(), 1, bytes.len(), handle.as_ptr()) };
        if count == bytes.len() { OK } else { FAIL }
    }

    fn is_end(&self) -> bool {
        self.at_end
    }

    fn can_read(&self) -> bool {
        self.access.can_read()
    }

    fn can_write(&self) -> bool {
        self.access.can_write()
    }

    fn close(&mut self) {
        if let Some(handle) = self.handle.take() {
            unsafe { libc::fclose(handle.as_ptr()) };
            self.access = FileAccess::None;
        }
    }

    fn flush(&mut self) -> SlangResult {
        match self.handle {
            Some(handle) if self.can_write() => {
                unsafe { libc::fflush(handle.as_ptr()) };
                OK
            }
            _ => NOT_AVAILABLE,
        }
    }
}

pub struct BufferedReadStream<'a> {
    stream: Option<Box<dyn Stream + 'a>>,
    buffer: Vec<u8>,
    start: usize,
}

const DEFAULT_READ_SIZE: usize = 1024;

impl<'a> BufferedReadStream<'a> {
    pub fn new(stream: Option<Box<dyn Stream + 'a>>) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            start: 0,
        }
    }

    pub fn is_source_end(&self) -> bool {
        self.stream.as_ref().is_none_or(|stream| stream.is_end())
    }

    pub fn buffered(&self) -> &[u8] {
        &self.buffer[self.start..]
    }

    pub fn buffered_mut(&mut self) -> &mut [u8] {
        &mut self.buffer[self.start..]
    }

    pub fn consume(&mut self, count: usize) {
        assert!(count <= self.buffered().len());
        self.start += count;
        if self.start == self.buffer.len() {
            self.reset_buffer();
        }
    }

    fn reset_buffer(&mut self) {
        self.start = 0;
        self.buffer.clear();
    }

    pub fn update(&mut self) -> SlangResult {
        let Some(stream) = &mut self.stream else {
            return OK;
        };
        if self.buffer.capacity() - self.buffer.len() < DEFAULT_READ_SIZE && self.start != 0 {
            self.buffer.copy_within(self.start.., 0);
            self.buffer.truncate(self.buffer.len() - self.start);
            self.start = 0;
        }

        let mut data = [0; DEFAULT_READ_SIZE];
        let mut count = 0;
        let result = stream.read(&mut data, &mut count);
        self.buffer.extend_from_slice(&data[..count]);
        result
    }

    pub fn read_until_contains(&mut self, size: usize) -> SlangResult {
        while self.buffered().len() < size {
            let previous = self.buffered().len();
            let result = self.update();
            if result < 0 {
                return result;
            }
            if self.buffered().len() == previous {
                // A closed or exhausted source cannot satisfy the requested size.
                if self.is_source_end() {
                    return FAIL;
                }
                thread::yield_now();
            }
        }
        OK
    }
}

impl Stream for BufferedReadStream<'_> {
    fn position(&mut self) -> i64 {
        let buffered = self.buffered().len() as i64;
        self.stream
            .as_mut()
            .map_or(0, |stream| stream.position() - buffered)
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        if self.stream.is_none() {
            return FAIL;
        }
        if origin == SeekOrigin::Current && (0..self.buffered().len() as i64).contains(&offset) {
            self.consume(offset as usize);
            return OK;
        }
        self.reset_buffer();
        self.stream.as_mut().unwrap().seek(origin, offset)
    }

    fn read(&mut self, destination: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        if self.buffered().is_empty() && destination.len() > DEFAULT_READ_SIZE {
            return self
                .stream
                .as_mut()
                .map_or(OK, |stream| stream.read(destination, count));
        }

        let result = self.update();
        if result < 0 {
            return result;
        }
        let buffered_count = self.buffered().len().min(destination.len());
        destination[..buffered_count].copy_from_slice(&self.buffered()[..buffered_count]);
        self.consume(buffered_count);
        *count = buffered_count;
        let remainder = &mut destination[buffered_count..];
        if remainder.is_empty() {
            return OK;
        }
        let Some(stream) = &mut self.stream else {
            return OK;
        };

        let mut added = 0;
        let result = stream.read(remainder, &mut added);
        *count += added;
        result
    }

    fn write(&mut self, _: &[u8]) -> SlangResult {
        NOT_AVAILABLE
    }

    fn is_end(&self) -> bool {
        self.buffered().is_empty() && self.is_source_end()
    }

    fn can_read(&self) -> bool {
        !self.buffered().is_empty() || self.stream.as_ref().is_some_and(|stream| stream.can_read())
    }

    fn can_write(&self) -> bool {
        false
    }

    fn close(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            stream.close();
        }
    }

    fn flush(&mut self) -> SlangResult {
        NOT_AVAILABLE
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum StreamBufferStyle {
    None,
    Line,
    Full,
}

pub struct StreamUtil;

impl StreamUtil {
    pub fn read_and_write(
        write_stream: &mut dyn Stream,
        input: &[u8],
        read_stream: &mut dyn Stream,
        output: &mut Vec<u8>,
        error_stream: &mut dyn Stream,
        errors: &mut Vec<u8>,
    ) -> SlangResult {
        thread::scope(|scope| {
            scope.spawn(move || {
                write_stream.write(input);
                write_stream.close();
            });
            scope.spawn(move || Self::read_all(error_stream, DEFAULT_READ_SIZE, errors));
            scope
                .spawn(move || Self::read_all(read_stream, DEFAULT_READ_SIZE, output))
                .join()
                .unwrap()
        })
    }

    pub fn read_all(stream: &mut dyn Stream, size: usize, output: &mut Vec<u8>) -> SlangResult {
        while !stream.is_end() {
            let result = Self::read(stream, size, output);
            if result < 0 {
                return result;
            }
        }
        OK
    }

    pub fn read(stream: &mut dyn Stream, size: usize, output: &mut Vec<u8>) -> SlangResult {
        let size = if size == 0 { DEFAULT_READ_SIZE } else { size };
        loop {
            let old = output.len();
            let Some(end) = old.checked_add(size) else {
                return FAIL;
            };
            if output.try_reserve(size).is_err() {
                return FAIL;
            }
            output.resize(end, 0);
            let mut count = 0;
            let result = stream.read(&mut output[old..], &mut count);
            if result < 0 {
                return result;
            }
            output.truncate(old + count);
            if count == 0 {
                return OK;
            }
        }
    }

    pub fn discard(stream: &mut dyn Stream) -> SlangResult {
        let mut data = [0; DEFAULT_READ_SIZE];
        loop {
            let mut count = 0;
            let result = stream.read(&mut data, &mut count);
            if result < 0 {
                return result;
            }
            if count == 0 {
                return OK;
            }
        }
    }

    pub fn discard_all(stream: &mut dyn Stream) -> SlangResult {
        while !stream.is_end() {
            let result = Self::discard(stream);
            if result < 0 {
                return result;
            }
        }
        OK
    }

    pub fn read_or_discard(
        stream: &mut dyn Stream,
        size: usize,
        output: Option<&mut Vec<u8>>,
    ) -> SlangResult {
        match output {
            Some(output) => Self::read(stream, size, output),
            None => Self::discard(stream),
        }
    }

    pub fn read_or_discard_all(
        stream: &mut dyn Stream,
        size: usize,
        output: Option<&mut Vec<u8>>,
    ) -> SlangResult {
        match output {
            Some(output) => Self::read_all(stream, size, output),
            None => Self::discard_all(stream),
        }
    }

    /// # Safety
    /// The standard stream must be unused since opening, and no other thread may access it during
    /// this call. The underlying C library imposes these requirements on setvbuf.
    pub unsafe fn set_stream_buffer_style(
        stream: StdStreamType,
        style: StreamBufferStyle,
    ) -> SlangResult {
        let file = native::standard_stream(stream);
        if file.is_null() {
            return NOT_AVAILABLE;
        }
        let flags = match style {
            StreamBufferStyle::None => libc::_IONBF,
            StreamBufferStyle::Line => libc::_IOLBF,
            StreamBufferStyle::Full => libc::_IOFBF,
        };
        if unsafe { libc::setvbuf(file, std::ptr::null_mut(), flags, 0) } == 0 {
            OK
        } else {
            FAIL
        }
    }
}

fn file_from_descriptor(descriptor: libc::c_int, mode: &CStr) -> *mut libc::FILE {
    if descriptor < 0 {
        return ptr::null_mut();
    }
    let file = unsafe { libc::fdopen(descriptor, mode.as_ptr()) };
    if file.is_null() {
        unsafe { libc::close(descriptor) };
    }
    file
}

pub(crate) use native::standard_stream;

#[cfg(unix)]
mod native {
    use super::*;
    use std::ffi::{CString, c_int};

    unsafe extern "C" {
        #[cfg_attr(target_vendor = "apple", link_name = "__stdinp")]
        static mut stdin: *mut libc::FILE;
        #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
        static mut stdout: *mut libc::FILE;
        #[cfg_attr(target_vendor = "apple", link_name = "__stderrp")]
        static mut stderr: *mut libc::FILE;
    }

    pub fn open(path: &[u8], mode: &CStr, _: FileShare) -> *mut libc::FILE {
        let path = CString::new(crate::source_loc::c_string_prefix(path)).unwrap();
        unsafe { libc::fopen(path.as_ptr(), mode.as_ptr()) }
    }

    pub fn open_exclusive(
        path: &[u8],
        mode: &CStr,
        access: FileAccess,
        _: FileShare,
    ) -> *mut libc::FILE {
        let path = CString::new(crate::source_loc::c_string_prefix(path)).unwrap();
        let flags = if access.can_read() {
            libc::O_RDWR
        } else {
            libc::O_WRONLY
        };
        let fd = unsafe {
            libc::open(
                path.as_ptr(),
                flags | libc::O_CREAT | libc::O_EXCL,
                0o666 as libc::c_uint,
            )
        };
        file_from_descriptor(fd, mode)
    }

    pub fn position(file: NonNull<libc::FILE>) -> i64 {
        unsafe { libc::ftello(file.as_ptr()) as i64 }
    }

    pub fn seek(file: NonNull<libc::FILE>, offset: i64, origin: c_int) -> bool {
        unsafe { libc::fseek(file.as_ptr(), offset as libc::c_long, origin) == 0 }
    }

    pub fn seek_for_eof(file: NonNull<libc::FILE>, offset: i64, origin: c_int) -> bool {
        let Ok(offset) = libc::off_t::try_from(offset) else {
            return false;
        };
        unsafe { libc::fseeko(file.as_ptr(), offset, origin) == 0 }
    }

    pub fn standard_stream(stream: StdStreamType) -> *mut libc::FILE {
        unsafe {
            match stream {
                StdStreamType::ErrorOut => stderr,
                StdStreamType::Out => stdout,
                StdStreamType::In => stdin,
                StdStreamType::CountOf => std::ptr::null_mut(),
            }
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::c_int;

    unsafe extern "C" {
        fn _wfsopen(name: *const u16, mode: *const u16, share: c_int) -> *mut libc::FILE;
        fn _wsopen_s(
            descriptor: *mut c_int,
            name: *const u16,
            flags: c_int,
            share: c_int,
            permissions: c_int,
        ) -> c_int;
        fn _ftelli64(file: *mut libc::FILE) -> i64;
        fn _fseeki64(file: *mut libc::FILE, offset: i64, origin: c_int) -> c_int;
        fn __acrt_iob_func(index: u32) -> *mut libc::FILE;
    }

    pub fn open(path: &[u8], mode: &CStr, share: FileShare) -> *mut libc::FILE {
        let path = crate::platform::windows_wide(crate::source_loc::c_string_prefix(path));
        if path.first() == Some(&0) {
            return ptr::null_mut();
        }
        let mode: Vec<u16> = mode
            .to_bytes_with_nul()
            .iter()
            .copied()
            .map(u16::from)
            .collect();
        unsafe { _wfsopen(path.as_ptr(), mode.as_ptr(), share_flag(share)) }
    }

    pub fn open_exclusive(
        path: &[u8],
        mode: &CStr,
        access: FileAccess,
        share: FileShare,
    ) -> *mut libc::FILE {
        let path = crate::platform::windows_wide(crate::source_loc::c_string_prefix(path));
        if path.first() == Some(&0) {
            return ptr::null_mut();
        }
        let mut fd = -1;
        let access = if access.can_read() {
            libc::O_RDWR
        } else {
            libc::O_WRONLY
        };
        let flags = access | libc::O_BINARY | libc::O_CREAT | libc::O_EXCL;
        let result = unsafe {
            _wsopen_s(
                &mut fd,
                path.as_ptr(),
                flags,
                share_flag(share),
                libc::S_IREAD | libc::S_IWRITE,
            )
        };
        if result != 0 {
            return ptr::null_mut();
        }
        file_from_descriptor(fd, mode)
    }

    fn share_flag(share: FileShare) -> c_int {
        match share {
            FileShare::None | FileShare::ReadWrite => 0x40,
            FileShare::ReadOnly => 0x20,
            FileShare::WriteOnly => 0x30,
        }
    }

    pub fn position(file: NonNull<libc::FILE>) -> i64 {
        unsafe { _ftelli64(file.as_ptr()) }
    }

    pub fn seek(file: NonNull<libc::FILE>, offset: i64, origin: c_int) -> bool {
        unsafe { _fseeki64(file.as_ptr(), offset, origin) == 0 }
    }

    pub use seek as seek_for_eof;

    pub fn standard_stream(stream: StdStreamType) -> *mut libc::FILE {
        let index = match stream {
            StdStreamType::ErrorOut => 2,
            StdStreamType::Out => 1,
            StdStreamType::In => 0,
            StdStreamType::CountOf => return std::ptr::null_mut(),
        };
        unsafe { __acrt_iob_func(index) }
    }
}
