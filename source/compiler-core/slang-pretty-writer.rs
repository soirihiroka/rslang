// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-pretty-writer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    io::Write,
    ops::{Deref, DerefMut},
};

use crate::{
    char_util::hex_char, string_escape_util::append_cpp_quoted, string_util::append_format,
};

#[derive(Default)]
pub struct CommaState {
    pub need_comma: bool,
}

pub struct PrettyWriter {
    pub start_of_line: bool,
    pub indent: usize,
    comma_state: Option<CommaState>,
    pub builder: Vec<u8>,
}

impl Default for PrettyWriter {
    fn default() -> Self {
        Self {
            start_of_line: true,
            indent: 0,
            comma_state: None,
            builder: Vec::new(),
        }
    }
}

impl PrettyWriter {
    pub fn write_raw(&mut self, bytes: &[u8]) {
        self.builder.extend_from_slice(bytes);
    }

    pub fn write_raw_char(&mut self, c: impl Into<i32>) {
        self.builder.push(c.into() as u8);
    }

    pub fn write_hex_char(&mut self, c: u8) {
        self.write_raw_char(hex_char(c));
    }

    pub fn adjust(&mut self) {
        if self.start_of_line {
            self.builder
                .extend(std::iter::repeat_n(b' ', self.indent * 4));
            self.start_of_line = false;
        }
    }

    pub fn indent(&mut self) {
        self.indent += 1;
    }

    pub fn dedent(&mut self) {
        assert!(self.indent > 0);
        self.indent -= 1;
    }

    pub fn write(&mut self, bytes: &[u8]) {
        // Only LF resets indentation. Empty lines get no leading spaces.
        for line in bytes.split_inclusive(|&c| c == b'\n') {
            if line != b"\n" {
                self.adjust();
            }
            self.write_raw(line);
            self.start_of_line = line.ends_with(b"\n");
        }
    }

    pub fn write_escaped_string(&mut self, bytes: &[u8]) {
        self.adjust();
        append_cpp_quoted(bytes, &mut self.builder);
    }

    pub fn write_integer(&mut self, value: impl Into<i128>) {
        self.adjust();
        write!(self.builder, "{}", value.into()).unwrap();
    }

    pub fn write_float(&mut self, value: f32) {
        self.adjust();
        // SAFETY: the slice is writable for its full length. The format
        // requires one float promoted to double, and no pointer is retained.
        append_format(&mut self.builder, |buffer| unsafe {
            libc::snprintf(
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                c"%f".as_ptr(),
                f64::from(value),
            )
        });
    }

    pub fn maybe_comma(&mut self) {
        if let Some(state) = &mut self.comma_state {
            if !state.need_comma {
                state.need_comma = true;
                return;
            }
        }
        self.write(b",\n");
    }

    pub fn track_commas(&mut self) -> CommaTrackerRAII<'_> {
        let previous = self.comma_state.replace(CommaState::default());
        CommaTrackerRAII {
            writer: self,
            previous,
        }
    }
}

/// Nested lists have independent first-item state.
pub struct CommaTrackerRAII<'a> {
    writer: &'a mut PrettyWriter,
    previous: Option<CommaState>,
}

impl Deref for CommaTrackerRAII<'_> {
    type Target = PrettyWriter;

    fn deref(&self) -> &Self::Target {
        self.writer
    }
}

impl DerefMut for CommaTrackerRAII<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.writer
    }
}

impl Drop for CommaTrackerRAII<'_> {
    fn drop(&mut self) {
        self.writer.comma_state = self.previous.take();
    }
}
