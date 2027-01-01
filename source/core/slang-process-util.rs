// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-process-util.{h,cpp} and slang-process.h
// at 3024065830519bee5e45a13599ee5a6051edd90b.

#[cfg(unix)]
use crate::unix_process::Child;
#[cfg(windows)]
use crate::win_process::Child;
use crate::{
    command_line::CommandLine,
    include_system::{OK, SlangResult},
    slang_string::{SlangString, StringBuilder},
    stream::{StdStreamType, Stream, StreamUtil},
    string_escape_util::{EscapeHandler, EscapeStyle},
    string_util::standard_line_chunks,
};

// Some platforms temporarily expose inheritable pipe handles during setup.
pub(crate) static SPAWN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Process {
    pub(crate) child: Child,
    pub(crate) return_value: i32,
    pub(crate) termination_signal: i32,
    pub(crate) streams: [Option<Box<dyn Stream>>; StdStreamType::CountOf as usize],
}
impl Process {
    pub const ATTACH_DEBUGGER: u32 = 1;
    pub const DISABLE_STD_ERR_REDIRECTION: u32 = 2;
    pub const UNREADABLE_STDIN: u32 = 4;

    pub fn stream(&mut self, kind: StdStreamType) -> Option<&mut (dyn Stream + 'static)> {
        self.streams[kind as usize].as_deref_mut()
    }
    pub fn take_stream(&mut self, kind: StdStreamType) -> Option<Box<dyn Stream>> {
        self.streams[kind as usize].take()
    }
    pub fn return_value(&self) -> i32 {
        self.return_value
    }
    pub fn termination_signal(&self) -> i32 {
        self.termination_signal
    }
    pub fn escape_handler() -> &'static dyn EscapeHandler {
        EscapeStyle::Space.handler().unwrap()
    }
    pub fn id() -> u32 {
        std::process::id()
    }
}

#[derive(Default, Debug)]
pub struct ExecuteResult {
    pub result_code: i32,
    pub standard_output: SlangString,
    pub standard_error: SlangString,
    pub debug_layer: SlangString,
}

impl ExecuteResult {
    pub fn init(&mut self) {
        *self = Self::default();
    }
}

pub fn execute(command: &CommandLine, out: &mut ExecuteResult) -> SlangResult {
    match Process::create(command, 0) {
        Ok(mut process) => read_until_termination(&mut process, out),
        Err(error) => error,
    }
}

fn text(bytes: &[u8]) -> SlangString {
    let mut out = StringBuilder::default();
    standard_line_chunks(bytes, |chunk| out.append(chunk));
    out.produce_string()
}

pub fn read_until_termination(process: &mut Process, out: &mut ExecuteResult) -> SlangResult {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let result = read_until_termination_bytes(process, Some(&mut stdout), Some(&mut stderr));
    if result < 0 {
        return result;
    }
    out.result_code = process.return_value();
    out.standard_output = text(&stdout);
    out.standard_error = text(&stderr);
    OK
}

pub fn read_until_termination_bytes(
    process: &mut Process,
    mut stdout: Option<&mut Vec<u8>>,
    mut stderr: Option<&mut Vec<u8>>,
) -> SlangResult {
    fn count(buf: &Option<&mut Vec<u8>>) -> usize {
        buf.as_ref().map_or(0, |v| v.len())
    }
    let mut exited = false;
    loop {
        exited = exited || process.is_terminated();
        let before = count(&stdout) + count(&stderr);
        for (kind, output) in [
            (StdStreamType::Out, stdout.as_deref_mut()),
            (StdStreamType::ErrorOut, stderr.as_deref_mut()),
        ] {
            if let Some(stream) = process.stream(kind) {
                let status = StreamUtil::read_or_discard(stream, 0, output);
                // After exit Slang drains remaining bytes even when one pipe fails.
                if !exited && status < 0 {
                    return status;
                }
            }
        }
        if count(&stdout) + count(&stderr) == before {
            if exited {
                return OK;
            }
            Process::sleep_current_thread(0);
        }
    }
}
