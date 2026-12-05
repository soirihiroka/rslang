// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-implicit-directory-collector.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::ffi::CStr;

use indexmap::IndexMap;

use crate::{
    include_system::{NOT_FOUND, OK, PathType, SlangResult},
    io::is_path_delimiter,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum State {
    None,
    DirectoryExists,
    HasContent,
}

pub struct ImplicitDirectoryCollector {
    children: IndexMap<Vec<u8>, PathType>,
    prefix: Vec<u8>,
    directory_exists: bool,
}

impl ImplicitDirectoryCollector {
    pub fn new(canonical_path: &[u8], directory_exists: bool) -> Self {
        let mut prefix = Vec::new();
        if !Self::is_root_path(canonical_path) {
            prefix.extend_from_slice(canonical_path);
            prefix.push(b'/');
        }
        Self {
            children: IndexMap::new(),
            prefix,
            directory_exists,
        }
    }

    pub fn is_root_path(path: &[u8]) -> bool {
        match path {
            [] => true,
            [byte] => *byte == b'.' || is_path_delimiter(*byte),
            _ => false,
        }
    }

    pub fn state(&self) -> State {
        if self.has_content() {
            State::HasContent
        } else if self.directory_exists {
            State::DirectoryExists
        } else {
            State::None
        }
    }

    pub fn has_state(&self, state: State) -> bool {
        self.state() >= state
    }

    pub fn set_directory_exists(&mut self, directory_exists: bool) {
        self.directory_exists = directory_exists;
    }

    pub fn directory_exists(&self) -> bool {
        self.directory_exists || self.has_content()
    }

    pub fn has_prefix(&self, path: &[u8]) -> bool {
        path.starts_with(&self.prefix)
    }

    pub fn has_content(&self) -> bool {
        !self.children.is_empty()
    }

    pub fn remainder<'a>(&self, path: &'a [u8]) -> &'a [u8] {
        path.strip_prefix(self.prefix.as_slice())
            .expect("path must match the directory prefix")
    }

    pub fn add_remaining_path(&mut self, path_type: PathType, remainder: &[u8]) {
        if remainder.is_empty() {
            self.directory_exists = true;
            return;
        }
        let (name, kind) = match remainder.iter().position(|&byte| byte == b'/') {
            Some(slash) => (&remainder[..slash], PathType::Directory),
            None => (remainder, path_type),
        };
        let mut terminated = Vec::with_capacity(name.len() + 1);
        terminated.extend_from_slice(name);
        terminated.push(0);
        let stored = self.children.entry(terminated).or_insert(kind);
        debug_assert_eq!(*stored, kind);
    }

    pub fn add_path(&mut self, path_type: PathType, canonical_path: &[u8]) {
        if canonical_path != b"." && self.has_prefix(canonical_path) {
            self.add_remaining_path(path_type, self.remainder(canonical_path));
        }
    }

    pub fn enumerate(&self, mut callback: impl FnMut(PathType, &CStr)) -> SlangResult {
        for (path, &kind) in &self.children {
            // The string pool appends a terminator and the native callback sees a C string.
            callback(kind, CStr::from_bytes_until_nul(path).unwrap());
        }
        if self.directory_exists() {
            OK
        } else {
            NOT_FOUND
        }
    }
}
