// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-command-line.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    source_loc::c_string_prefix,
    string_escape_util::{EscapeStyle, append_maybe_quoted},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum ExecutableLocationKind {
    #[default]
    Unknown,
    Path,
    Name,
}

#[derive(Clone, Debug, Default)]
pub struct ExecutableLocation {
    pub kind: ExecutableLocationKind,
    pub path_or_name: Vec<u8>,
}

impl PartialEq for ExecutableLocation {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && c_string_prefix(&self.path_or_name) == c_string_prefix(&other.path_or_name)
    }
}

impl Eq for ExecutableLocation {}

fn is_path_separator(byte: u8) -> bool {
    matches!(byte, b'/' | b'\\')
}

pub(crate) fn append_command_line_word(word: &[u8], output: &mut Vec<u8>) {
    let handler = EscapeStyle::Space.handler().unwrap();
    // Slang retains the delimiters even when the space handler rejects a quoted word.
    let _ = append_maybe_quoted(handler, word, output);
}

impl ExecutableLocation {
    pub fn new(kind: ExecutableLocationKind, path_or_name: impl Into<Vec<u8>>) -> Self {
        Self {
            kind,
            path_or_name: path_or_name.into(),
        }
    }

    pub fn inferred(path_or_name: &[u8]) -> Self {
        let mut location = Self::default();
        location.set_inferred(path_or_name);
        location
    }

    pub fn in_directory(directory: &[u8], name: &[u8]) -> Self {
        let mut location = Self::default();
        location.set_in_directory(directory, name);
        location
    }

    pub fn set(&mut self, kind: ExecutableLocationKind, path_or_name: &[u8]) {
        self.kind = kind;
        self.path_or_name.clear();
        self.path_or_name.extend_from_slice(path_or_name);
    }

    pub fn set_path(&mut self, path: &[u8]) {
        self.set(ExecutableLocationKind::Path, path);
    }

    pub fn set_name(&mut self, name: &[u8]) {
        self.set(ExecutableLocationKind::Name, name);
    }

    pub fn set_inferred(&mut self, path_or_name: &[u8]) {
        if path_or_name.iter().copied().any(is_path_separator) {
            self.set_path(path_or_name);
            if cfg!(windows) && !path_or_name.ends_with(b".exe") {
                self.path_or_name.extend_from_slice(b".exe");
            }
        } else {
            self.set_name(path_or_name);
        }
    }

    pub fn set_in_directory(&mut self, directory: &[u8], name: &[u8]) {
        if directory.is_empty() {
            self.set_inferred(name);
            return;
        }
        let mut path = directory.to_vec();
        if let Some(&first) = name.first() {
            if !is_path_separator(*directory.last().unwrap()) {
                let separator =
                    if cfg!(windows) && !directory.iter().take(32).any(|&byte| byte == b'/') {
                        b'\\'
                    } else {
                        b'/'
                    };
                path.push(separator);
            }
            debug_assert!(
                !is_path_separator(first),
                "expected a relative executable name"
            );
            path.extend_from_slice(name);
        }
        self.set_inferred(&path);
    }

    pub fn append(&self, output: &mut Vec<u8>) {
        if self.kind == ExecutableLocationKind::Unknown {
            output.extend_from_slice(b"(unknown)");
        } else {
            append_command_line_word(&self.path_or_name, output);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommandLine {
    pub executable_location: ExecutableLocation,
    pub args: Vec<Vec<u8>>,
}

impl CommandLine {
    pub fn add_arg(&mut self, arg: impl Into<Vec<u8>>) {
        self.args.push(arg.into());
    }

    pub fn add_args(&mut self, args: impl IntoIterator<Item = impl Into<Vec<u8>>>) {
        self.args.extend(args.into_iter().map(Into::into));
    }

    pub fn add_arg_if_not_found(&mut self, arg: &[u8]) {
        if !self
            .args
            .iter()
            .any(|existing| c_string_prefix(existing) == c_string_prefix(arg))
        {
            self.add_arg(arg);
        }
    }

    pub fn find_arg_index(&self, arg: &[u8]) -> Option<usize> {
        self.args.iter().position(|existing| existing == arg)
    }

    pub fn add_prefix_path_arg(&mut self, prefix: &[u8], path: &[u8], postfix: Option<&[u8]>) {
        let mut arg = c_string_prefix(prefix).to_vec();
        arg.extend_from_slice(path);
        if let Some(postfix) = postfix {
            arg.extend_from_slice(c_string_prefix(postfix));
        }
        self.add_arg(arg);
    }

    pub fn arg_count(&self) -> usize {
        self.args.len()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn append_args(&self, output: &mut Vec<u8>) {
        for (index, arg) in self.args.iter().enumerate() {
            if index > 0 {
                output.push(b' ');
            }
            append_command_line_word(arg, output);
        }
    }

    pub fn append(&self, output: &mut Vec<u8>) {
        self.executable_location.append(output);
        if !self.args.is_empty() {
            output.push(b' ');
            self.append_args(output);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut output = Vec::new();
        self.append(&mut output);
        output
    }

    pub fn args_to_bytes(&self) -> Vec<u8> {
        let mut output = Vec::new();
        self.append_args(&mut output);
        output
    }

    pub fn set_executable_location(&mut self, location: ExecutableLocation) {
        self.executable_location = location;
    }
}
