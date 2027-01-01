// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/unix/slang-unix-process.cpp
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    command_line::{CommandLine, ExecutableLocationKind},
    include_system::{FAIL, OK, SlangResult},
    platform::NOT_AVAILABLE,
    process_util::{Process, SPAWN_LOCK},
    source_loc::c_string_prefix,
    stream::{SeekOrigin, StdStreamType, Stream},
};
use std::{
    ffi::CString,
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::ffi::OsStrExt,
    },
    ptr,
};

pub(crate) struct Child {
    pid: libc::pid_t,
    terminated: bool,
}

enum Descriptor {
    Owned(OwnedFd),
    Standard(RawFd),
}
impl Descriptor {
    fn raw(&self) -> RawFd {
        match self {
            Self::Owned(fd) => fd.as_raw_fd(),
            Self::Standard(fd) => *fd,
        }
    }
}
struct PipeStream {
    fd: Option<Descriptor>,
    read: bool,
}
impl PipeStream {
    fn new(fd: Descriptor, read: bool) -> Box<dyn Stream> {
        Box::new(Self { fd: Some(fd), read })
    }
    fn poll(fd: RawFd, events: libc::c_short) -> Result<libc::c_short, SlangResult> {
        let mut info = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        if unsafe { libc::poll(&mut info, 1, 0) } < 0 {
            Err(FAIL)
        } else {
            Ok(info.revents)
        }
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
        self.fd.is_none()
    }
    fn can_read(&self) -> bool {
        self.read && !self.is_end()
    }
    fn can_write(&self) -> bool {
        !self.read && !self.is_end()
    }
    fn close(&mut self) {
        self.fd = None;
    }
    fn flush(&mut self) -> SlangResult {
        OK
    }
    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        if !self.read {
            return NOT_AVAILABLE;
        }
        let Some(fd) = self.fd.as_ref().map(Descriptor::raw) else {
            return OK;
        };
        let Ok(events) = Self::poll(fd, libc::POLLIN | libc::POLLHUP) else {
            return FAIL;
        };
        if events & libc::POLLIN != 0 {
            let n = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            if n < 0 {
                return if io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock {
                    OK
                } else {
                    FAIL
                };
            }
            *count = n as usize;
            // HUP may accompany the last bytes of a still-readable pipe.
            if n > 0 || bytes.is_empty() {
                return OK;
            }
            self.close();
        }
        if events & libc::POLLHUP != 0 {
            self.close();
        }
        if events & (libc::POLLERR | libc::POLLNVAL) != 0 {
            FAIL
        } else {
            OK
        }
    }
    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        if self.read {
            return NOT_AVAILABLE;
        }
        let Some(fd) = self.fd.as_ref().map(Descriptor::raw) else {
            return FAIL;
        };
        let Ok(events) = Self::poll(fd, libc::POLLHUP) else {
            return FAIL;
        };
        if events & libc::POLLHUP != 0 {
            self.close();
            return FAIL;
        }
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if n < 0 || n as usize != bytes.len() {
            FAIL
        } else {
            OK
        }
    }
}

impl Process {
    fn update_termination_state(&mut self, options: i32) -> bool {
        if !self.child.terminated {
            let mut status = 0;
            let result = unsafe { libc::waitpid(self.child.pid, &mut status, options) };
            if result < 0 {
                self.child.terminated = true;
                eprintln!("error: `waitpid` failed");
            } else if result == self.child.pid {
                if libc::WIFEXITED(status) {
                    self.return_value = libc::WEXITSTATUS(status) as i8 as i32;
                } else if libc::WIFSIGNALED(status) {
                    self.termination_signal = libc::WTERMSIG(status);
                }
                self.child.terminated = true;
            }
        }
        self.child.terminated
    }
    pub fn is_terminated(&mut self) -> bool {
        self.update_termination_state(libc::WNOHANG)
    }
    pub fn wait_for_termination(&mut self, mut timeout_ms: isize) -> bool {
        if timeout_ms < 0 {
            while !self.update_termination_state(0) {}
            return true;
        }
        while timeout_ms > 0 {
            if self.is_terminated() {
                return true;
            }
            let interval = timeout_ms.min(100);
            Self::sleep_current_thread(interval);
            timeout_ms -= interval;
        }
        self.is_terminated()
    }
    pub fn terminate(&mut self, _: i32) {
        if !self.is_terminated() {
            unsafe {
                libc::kill(self.child.pid, libc::SIGTERM);
            }
        }
    }
    pub fn kill(&mut self, code: i32) {
        if !self.is_terminated() {
            unsafe {
                libc::kill(self.child.pid, libc::SIGKILL);
                libc::waitpid(self.child.pid, ptr::null_mut(), 0);
            }
            self.return_value = code;
            self.child.terminated = true;
        }
    }
    pub fn executable_suffix() -> &'static [u8] {
        if cfg!(target_os = "cygwin") {
            b".exe"
        } else {
            b""
        }
    }
    pub fn clock_frequency() -> u64 {
        1_000_000_000
    }
    pub fn clock_tick() -> u64 {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        unsafe {
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now);
        }
        now.tv_sec as u64 * Self::clock_frequency() + now.tv_nsec as u64
    }
    pub fn sleep_current_thread(ms: isize) {
        let ms = ms.max(0);
        let interval = libc::timespec {
            tv_sec: (ms / 1000) as _,
            tv_nsec: ((ms % 1000) * 1_000_000) as _,
        };
        unsafe {
            libc::nanosleep(&interval, ptr::null_mut());
        }
    }
    pub fn std_stream(kind: StdStreamType) -> Result<Box<dyn Stream>, SlangResult> {
        let fd = match kind {
            StdStreamType::In => libc::STDIN_FILENO,
            StdStreamType::Out => libc::STDOUT_FILENO,
            StdStreamType::ErrorOut => libc::STDERR_FILENO,
            StdStreamType::CountOf => return Err(FAIL),
        };
        Ok(PipeStream::new(
            Descriptor::Standard(fd),
            kind == StdStreamType::In,
        ))
    }
}

fn failure(operation: &str, code: i32) -> SlangResult {
    let message = io::Error::from_raw_os_error(code).to_string();
    let detail = message.split(" (os error ").next().unwrap();
    eprintln!("error: `{operation}` failed ({detail})");
    FAIL
}

fn pipe() -> Result<[OwnedFd; 2], SlangResult> {
    // Use close-on-exec pipes so a sibling cannot keep another child's
    // stdin alive. Only descriptors duplicated onto 0, 1 and 2 survive.
    let (reader, writer) = io::pipe().map_err(|e| failure("pipe", e.raw_os_error().unwrap()))?;
    let mut ends = [OwnedFd::from(reader), OwnedFd::from(writer)];
    for end in &mut ends {
        // If the parent closed a standard descriptor, keep the pipe outside
        // that range before scheduling dup2 and close actions.
        if end.as_raw_fd() <= libc::STDERR_FILENO {
            let duplicate = unsafe { libc::fcntl(end.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
            if duplicate < 0 {
                return Err(failure(
                    "pipe",
                    io::Error::last_os_error().raw_os_error().unwrap(),
                ));
            }
            *end = unsafe { OwnedFd::from_raw_fd(duplicate) };
        }
    }
    Ok(ends)
}

#[cfg(not(any(target_os = "emscripten", target_os = "android")))]
use libc as spawn_api;

// libc exposes Android's opaque types but neither target's spawn functions.
// See system/lib/libc/musl/include/spawn.h in Emscripten and libc/include/spawn.h
// in Android bionic. The latter exports these entry points from API level 28.
#[cfg(any(target_os = "emscripten", target_os = "android"))]
mod spawn_api {
    #[cfg(target_os = "android")]
    pub use libc::{POSIX_SPAWN_SETSIGDEF, posix_spawn_file_actions_t, posix_spawnattr_t};
    use libc::{c_char, c_int, c_short, mode_t, pid_t, sigset_t};
    #[cfg(target_os = "emscripten")]
    pub const POSIX_SPAWN_SETSIGDEF: c_short = 4;

    #[cfg(target_os = "emscripten")]
    #[repr(C)]
    pub struct posix_spawnattr_t {
        flags: c_int,
        group: pid_t,
        signals: [sigset_t; 2],
        priority: c_int,
        policy: c_int,
        function: *mut libc::c_void,
        reserved: [u8; 64 - size_of::<usize>()],
    }
    #[cfg(target_os = "emscripten")]
    #[repr(C)]
    pub struct posix_spawn_file_actions_t {
        prefix: [c_int; 2],
        actions: *mut libc::c_void,
        reserved: [c_int; 16],
    }

    type Actions = posix_spawn_file_actions_t;
    type Attr = posix_spawnattr_t;
    unsafe extern "C" {
        pub fn posix_spawn_file_actions_init(actions: *mut Actions) -> c_int;
        pub fn posix_spawn_file_actions_destroy(actions: *mut Actions) -> c_int;
        pub fn posix_spawn_file_actions_adddup2(
            actions: *mut Actions,
            from: c_int,
            to: c_int,
        ) -> c_int;
        pub fn posix_spawn_file_actions_addclose(actions: *mut Actions, fd: c_int) -> c_int;
        pub fn posix_spawn_file_actions_addopen(
            actions: *mut Actions,
            fd: c_int,
            path: *const c_char,
            flags: c_int,
            mode: mode_t,
        ) -> c_int;
        pub fn posix_spawnattr_init(attr: *mut Attr) -> c_int;
        pub fn posix_spawnattr_destroy(attr: *mut Attr) -> c_int;
        pub fn posix_spawnattr_setsigdefault(attr: *mut Attr, set: *const sigset_t) -> c_int;
        pub fn posix_spawnattr_getflags(attr: *const Attr, flags: *mut c_short) -> c_int;
        pub fn posix_spawnattr_setflags(attr: *mut Attr, flags: c_short) -> c_int;
        pub fn posix_spawn(
            pid: *mut pid_t,
            name: *const c_char,
            actions: *const Actions,
            attr: *const Attr,
            argv: *const *mut c_char,
            envp: *const *mut c_char,
        ) -> c_int;
        #[cfg(target_os = "android")]
        pub fn posix_spawnp(
            pid: *mut pid_t,
            name: *const c_char,
            actions: *const Actions,
            attr: *const Attr,
            argv: *const *mut c_char,
            envp: *const *mut c_char,
        ) -> c_int;
    }
}

struct Spawn {
    actions: spawn_api::posix_spawn_file_actions_t,
    attributes: spawn_api::posix_spawnattr_t,
}
impl Drop for Spawn {
    fn drop(&mut self) {
        unsafe {
            spawn_api::posix_spawn_file_actions_destroy(&mut self.actions);
            spawn_api::posix_spawnattr_destroy(&mut self.attributes);
        }
    }
}
fn initialized(result: i32) -> Result<(), SlangResult> {
    if result != 0 {
        Err(failure("posix_spawn init", result))
    } else {
        Ok(())
    }
}
impl Spawn {
    fn new() -> Result<Self, SlangResult> {
        let mut actions = MaybeUninit::zeroed();
        let mut attrs = MaybeUninit::zeroed();
        // The POSIX initializers write their output objects on success.
        unsafe {
            initialized(spawn_api::posix_spawn_file_actions_init(
                actions.as_mut_ptr(),
            ))?;
            if let Err(e) = initialized(spawn_api::posix_spawnattr_init(attrs.as_mut_ptr())) {
                spawn_api::posix_spawn_file_actions_destroy(actions.as_mut_ptr());
                return Err(e);
            }
            let mut spawn = Self {
                actions: actions.assume_init(),
                attributes: attrs.assume_init(),
            };
            let mut signals = MaybeUninit::zeroed();
            libc::sigemptyset(signals.as_mut_ptr());
            libc::sigaddset(signals.as_mut_ptr(), libc::SIGPIPE);
            initialized(spawn_api::posix_spawnattr_setsigdefault(
                &mut spawn.attributes,
                signals.as_ptr(),
            ))?;
            let mut flags = 0;
            initialized(spawn_api::posix_spawnattr_getflags(
                &spawn.attributes,
                &mut flags,
            ))?;
            initialized(spawn_api::posix_spawnattr_setflags(
                &mut spawn.attributes,
                flags | spawn_api::POSIX_SPAWN_SETSIGDEF as libc::c_short,
            ))?;
            Ok(spawn)
        }
    }
    fn redirect(&mut self, ends: &[OwnedFd; 2], target: RawFd) -> Result<(), SlangResult> {
        let from = ends[usize::from(target != libc::STDIN_FILENO)].as_raw_fd();
        unsafe {
            initialized(spawn_api::posix_spawn_file_actions_adddup2(
                &mut self.actions,
                from,
                target,
            ))?;
            for end in ends {
                initialized(spawn_api::posix_spawn_file_actions_addclose(
                    &mut self.actions,
                    end.as_raw_fd(),
                ))?;
            }
        }
        Ok(())
    }
    fn start(&self, command: &CommandLine) -> Result<Child, SlangResult> {
        let exe = &command.executable_location;
        let args: Vec<_> = std::iter::once(&exe.path_or_name)
            .chain(&command.args)
            .map(|arg| CString::new(c_string_prefix(arg)).unwrap())
            .collect();
        let mut env: Vec<_> = std::env::vars_os()
            .filter(|(key, _)| key != "LC_ALL")
            .map(|(key, value)| {
                CString::new([key.as_bytes(), b"=", value.as_bytes()].concat()).unwrap()
            })
            .collect();
        env.push(c"LC_ALL=C".to_owned());
        let pointers = |values: &[CString]| {
            values
                .iter()
                .map(|s| s.as_ptr().cast_mut())
                .chain(std::iter::once(ptr::null_mut()))
                .collect::<Vec<_>>()
        };
        let argv = pointers(&args);
        let envp = pointers(&env);
        let mut pid = 0;
        #[cfg(target_os = "emscripten")]
        let spawn = spawn_api::posix_spawn;
        #[cfg(not(target_os = "emscripten"))]
        let spawn = if exe.kind == ExecutableLocationKind::Name {
            spawn_api::posix_spawnp
        } else {
            spawn_api::posix_spawn
        };
        // Argument and environment buffers remain live until spawn returns.
        let result = unsafe {
            spawn(
                &mut pid,
                args[0].as_ptr(),
                &self.actions,
                &self.attributes,
                argv.as_ptr(),
                envp.as_ptr(),
            )
        };
        match result {
            0 => Ok(Child {
                pid,
                terminated: false,
            }),
            libc::ENOENT | libc::EACCES => Err(FAIL),
            e => Err(failure("posix_spawn", e)),
        }
    }
}

impl Process {
    pub fn create(command: &CommandLine, flags: u32) -> Result<Self, SlangResult> {
        let _guard = SPAWN_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let stdin = (flags & Self::UNREADABLE_STDIN == 0)
            .then(pipe)
            .transpose()?;
        let stdout = pipe()?;
        let stderr = (flags & Self::DISABLE_STD_ERR_REDIRECTION == 0)
            .then(pipe)
            .transpose()?;
        let mut spawn = Spawn::new()?;
        if let Some(input) = &stdin {
            spawn.redirect(input, libc::STDIN_FILENO)?;
        }
        spawn.redirect(&stdout, libc::STDOUT_FILENO)?;
        if let Some(error) = &stderr {
            spawn.redirect(error, libc::STDERR_FILENO)?;
        }
        if stdin.is_none() {
            // Do this last: a pipe may have reused a closed fd 0. Reading
            // the write-only device must fail, not return end of file.
            initialized(unsafe {
                spawn_api::posix_spawn_file_actions_addopen(
                    &mut spawn.actions,
                    libc::STDIN_FILENO,
                    c"/dev/null".as_ptr(),
                    libc::O_WRONLY,
                    0,
                )
            })?;
        }
        let child = spawn.start(command)?;
        let [out, _] = stdout;
        let streams = [
            stderr.map(|[read, _]| PipeStream::new(Descriptor::Owned(read), true)),
            Some(PipeStream::new(Descriptor::Owned(out), true)),
            stdin.map(|[_, write]| PipeStream::new(Descriptor::Owned(write), false)),
        ];
        Ok(Self {
            child,
            return_value: -1,
            termination_signal: 0,
            streams,
        })
    }
}
