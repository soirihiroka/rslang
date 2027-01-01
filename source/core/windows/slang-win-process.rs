// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/windows/slang-win-process.cpp
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    command_line::{CommandLine, ExecutableLocationKind},
    include_system::{FAIL, OK, SlangResult},
    platform::NOT_AVAILABLE,
    process_util::{Process, SPAWN_LOCK},
    slang_string::SlangString,
    stream::{SeekOrigin, StdStreamType, Stream},
};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_BROKEN_PIPE, GENERIC_WRITE, GetLastError,
        HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_PIPE, FlushFileBuffers,
        GetFileType, OPEN_EXISTING, ReadFile, WriteFile,
    },
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        Pipes::{CreatePipe, PeekNamedPipe},
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, GetCurrentProcess,
            GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
            STARTUPINFOW, Sleep, TerminateProcess, WaitForSingleObject,
        },
    },
};

pub(crate) struct Child(Option<OwnedHandle>);
enum Handle {
    Owned(OwnedHandle),
    // GetStdHandle returns process-owned opaque values, never dereferenced.
    Standard(usize),
}
impl Handle {
    fn raw(&self) -> HANDLE {
        match self {
            Self::Owned(h) => h.as_raw_handle(),
            Self::Standard(h) => *h as HANDLE,
        }
    }
}
struct PipeStream {
    handle: Option<Handle>,
    pipe: bool,
    read: bool,
}
impl PipeStream {
    fn new(handle: Handle, read: bool) -> Box<dyn Stream> {
        let raw = handle.raw();
        let pipe = unsafe { GetFileType(raw) } == FILE_TYPE_PIPE;
        Box::new(Self {
            handle: (!raw.is_null()).then_some(handle),
            pipe,
            read,
        })
    }
    fn update_state(&mut self, result: i32) -> SlangResult {
        if result != 0 {
            return OK;
        }
        if unsafe { GetLastError() } == ERROR_BROKEN_PIPE {
            self.close();
            return OK;
        }
        FAIL
    }
}
impl Stream for PipeStream {
    fn position(&mut self) -> i64 {
        0
    }
    fn seek(&mut self, _: SeekOrigin, _: i64) -> SlangResult {
        NOT_AVAILABLE
    }
    fn is_end(&self) -> bool {
        self.handle.is_none()
    }
    fn can_read(&self) -> bool {
        self.read && !self.is_end()
    }
    fn can_write(&self) -> bool {
        !self.read && !self.is_end()
    }
    fn close(&mut self) {
        self.handle = None;
    }
    fn flush(&mut self) -> SlangResult {
        if !self.can_write() {
            return NOT_AVAILABLE;
        }
        unsafe {
            FlushFileBuffers(self.handle.as_ref().unwrap().raw());
        }
        OK
    }
    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        if !self.read {
            return NOT_AVAILABLE;
        }
        let Some(handle) = self.handle.as_ref().map(Handle::raw) else {
            return OK;
        };
        if self.pipe {
            let mut available = 0;
            let status = self.update_state(unsafe {
                PeekNamedPipe(
                    handle,
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            });
            if status < 0 || available == 0 || self.is_end() {
                return status;
            }
        }
        let mut read = 0;
        let status = self.update_state(unsafe {
            ReadFile(
                handle,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                &mut read,
                null_mut(),
            )
        });
        if status < 0 {
            return status;
        }
        if !self.pipe && !bytes.is_empty() && read == 0 {
            self.close();
        }
        *count = read as usize;
        OK
    }
    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        if self.read {
            return NOT_AVAILABLE;
        }
        let Some(handle) = self.handle.as_ref().map(Handle::raw) else {
            return FAIL;
        };
        let mut written = 0;
        if unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                null_mut(),
            )
        } == 0
        {
            if unsafe { GetLastError() } == ERROR_BROKEN_PIPE {
                self.close();
            }
            return FAIL;
        }
        if written as usize == bytes.len() {
            OK
        } else {
            FAIL
        }
    }
}

impl Process {
    pub fn wait_for_termination(&mut self, timeout_ms: isize) -> bool {
        let Some(handle) = &self.child.0 else {
            return true;
        };
        let timeout = if timeout_ms < 0 {
            INFINITE
        } else {
            timeout_ms as u32
        };
        if unsafe { WaitForSingleObject(handle.as_raw_handle(), timeout) } == WAIT_TIMEOUT {
            return false;
        }
        let mut code = 0;
        if unsafe { GetExitCodeProcess(handle.as_raw_handle(), &mut code) } != 0 {
            self.return_value = code as i32;
        }
        self.child.0 = None;
        true
    }
    pub fn is_terminated(&mut self) -> bool {
        self.wait_for_termination(0)
    }
    pub fn terminate(&mut self, code: i32) {
        if !self.is_terminated() {
            unsafe {
                TerminateProcess(self.child.0.as_ref().unwrap().as_raw_handle(), code as u32);
            }
        }
    }
    pub fn kill(&mut self, code: i32) {
        self.terminate(code);
        if self.child.0.take().is_some() {
            self.return_value = code;
        }
    }
    pub fn sleep_current_thread(ms: isize) {
        unsafe {
            Sleep(ms as u32);
        }
    }
    pub fn clock_frequency() -> u64 {
        static FREQUENCY: OnceLock<u64> = OnceLock::new();
        *FREQUENCY.get_or_init(|| {
            let mut hz = 0;
            unsafe {
                QueryPerformanceFrequency(&mut hz);
            }
            hz as u64
        })
    }
    pub fn clock_tick() -> u64 {
        let mut tick = 0;
        unsafe {
            QueryPerformanceCounter(&mut tick);
        }
        tick as u64
    }
    pub fn executable_suffix() -> &'static [u8] {
        b".exe"
    }
    pub fn std_stream(kind: StdStreamType) -> Result<Box<dyn Stream>, SlangResult> {
        let which = match kind {
            StdStreamType::In => STD_INPUT_HANDLE,
            StdStreamType::Out => STD_OUTPUT_HANDLE,
            StdStreamType::ErrorOut => STD_ERROR_HANDLE,
            StdStreamType::CountOf => return Err(FAIL),
        };
        let handle = unsafe { GetStdHandle(which) };
        Ok(PipeStream::new(
            Handle::Standard(handle as usize),
            kind == StdStreamType::In,
        ))
    }
}

fn duplicate(handle: HANDLE, inherit: bool) -> Result<OwnedHandle, SlangResult> {
    let process = unsafe { GetCurrentProcess() };
    let mut copy = null_mut();
    if unsafe {
        DuplicateHandle(
            process,
            handle,
            process,
            &mut copy,
            0,
            i32::from(inherit),
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(FAIL);
    }
    // The new handle belongs exclusively to this process.
    Ok(unsafe { OwnedHandle::from_raw_handle(copy) })
}

fn pipe(
    attrs: &SECURITY_ATTRIBUTES,
    input: bool,
) -> Result<(OwnedHandle, OwnedHandle), SlangResult> {
    let (mut r, mut w) = (null_mut(), null_mut());
    if unsafe { CreatePipe(&mut r, &mut w, attrs, 0) } == 0 {
        return Err(FAIL);
    }
    // CreatePipe transfers both ends. Keep only the child's end inheritable.
    let (read, write) = unsafe {
        (
            OwnedHandle::from_raw_handle(r),
            OwnedHandle::from_raw_handle(w),
        )
    };
    let (parent, child) = if input { (write, read) } else { (read, write) };
    Ok((duplicate(parent.as_raw_handle(), false)?, child))
}

impl Process {
    pub fn create(command: &CommandLine, flags: u32) -> Result<Self, SlangResult> {
        let _guard = SPAWN_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 1,
        };
        let (stdout, out) = pipe(&attrs, false)?;
        let (stderr, err) = if flags & Self::DISABLE_STD_ERR_REDIRECTION == 0 {
            let (parent, child) = pipe(&attrs, false)?;
            (Some(parent), Some(child))
        } else {
            let raw = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
            let child = if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                None
            } else {
                duplicate(raw, true).ok()
            };
            (None, child)
        };
        let (stdin, input) = if flags & Self::UNREADABLE_STDIN == 0 {
            let (parent, child) = pipe(&attrs, true)?;
            (Some(parent), child)
        } else {
            let raw = unsafe {
                CreateFileW(
                    windows_sys::w!("NUL"),
                    GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    &attrs,
                    OPEN_EXISTING,
                    0,
                    null_mut(),
                )
            };
            if raw == INVALID_HANDLE_VALUE {
                return Err(FAIL);
            }
            (None, unsafe { OwnedHandle::from_raw_handle(raw) })
        };
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            hStdInput: input.as_raw_handle(),
            hStdOutput: out.as_raw_handle(),
            hStdError: err.as_ref().map_or(null_mut(), AsRawHandle::as_raw_handle),
            dwFlags: STARTF_USESTDHANDLES,
            ..Default::default()
        };
        let exe = &command.executable_location;
        let path = (exe.kind == ExecutableLocationKind::Path)
            .then(|| SlangString::new(&exe.path_or_name).to_wide(None));
        let mut args = SlangString::new(&command.to_bytes())
            .to_wide(None)
            .terminated()
            .to_vec();
        let mut info = PROCESS_INFORMATION::default();
        let mut creation = CREATE_NO_WINDOW;
        if flags & Self::ATTACH_DEBUGGER != 0 {
            creation |= CREATE_SUSPENDED;
        }
        // CreateProcessW can modify the command line. All handles, buffers and
        // startup information are retained for the duration of the call.
        let success = unsafe {
            CreateProcessW(
                path.as_ref().map_or(null(), |p| p.terminated().as_ptr()),
                args.as_mut_ptr(),
                null(),
                null(),
                1,
                creation,
                null(),
                null(),
                &startup,
                &mut info,
            )
        };
        if success == 0 {
            return Err(FAIL);
        }
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(info.hProcess),
                OwnedHandle::from_raw_handle(info.hThread),
            )
        };
        if creation & CREATE_SUSPENDED != 0 {
            unsafe {
                ResumeThread(thread.as_raw_handle());
            }
        }
        let streams = [
            stderr.map(|h| PipeStream::new(Handle::Owned(h), true)),
            Some(PipeStream::new(Handle::Owned(stdout), true)),
            stdin.map(|h| PipeStream::new(Handle::Owned(h), false)),
        ];
        Ok(Self {
            child: Child(Some(process)),
            return_value: 0,
            termination_signal: 0,
            streams,
        })
    }
}
