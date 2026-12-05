// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-include-system.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::Arc;

use crate::{
    source_loc::{PathInfo, PathKind, SourceFileRef, SourceManager, c_string_prefix},
    string_util::get_slice,
};

pub type Blob = Arc<[u8]>;
pub type SlangResult = i32;

pub const OK: SlangResult = 0;
pub const FAIL: SlangResult = 0x8000_4005_u32 as i32;
pub const CANNOT_OPEN: SlangResult = 0x8200_0004_u32 as i32;
pub const NOT_FOUND: SlangResult = 0x8200_0005_u32 as i32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PathType {
    Directory = 0,
    File = 1,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IncludeMode {
    #[default]
    Quote,
    System,
}

#[derive(Clone, Debug, Default)]
pub struct SearchDirectory {
    pub path: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchDirectoryList {
    pub parent: Option<Arc<Self>>,
    pub directories: Vec<SearchDirectory>,
}

/// The extended filesystem operations used by include resolution. Combined
/// paths, simplified paths and identities use Slang's string-blob convention.
/// The `Err` variant carries negative Slang status codes.
pub trait IncludeFileSystem: Send + Sync {
    fn combined_path(
        &self,
        from_type: PathType,
        from: &[u8],
        path: &[u8],
    ) -> Result<Option<Blob>, SlangResult>;
    fn simplified_path(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult>;
    fn path_type(&self, path: &[u8]) -> Result<PathType, SlangResult>;
    fn unique_identity(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult>;
    fn load_file(&self, path: &[u8], out_blob: &mut Option<Blob>) -> SlangResult;
}

pub struct IncludeSystem<'a> {
    search_directories: Option<&'a SearchDirectoryList>,
    file_system: &'a dyn IncludeFileSystem,
    source_manager: Option<&'a SourceManager>,
}

impl<'a> IncludeSystem<'a> {
    pub fn new(
        search_directories: Option<&'a SearchDirectoryList>,
        file_system: &'a dyn IncludeFileSystem,
        source_manager: Option<&'a SourceManager>,
    ) -> Self {
        Self {
            search_directories,
            file_system,
            source_manager,
        }
    }

    pub fn search_directories(&self) -> Option<&'a SearchDirectoryList> {
        self.search_directories
    }

    pub fn file_system(&self) -> &'a dyn IncludeFileSystem {
        self.file_system
    }

    pub fn source_manager(&self) -> Option<&'a SourceManager> {
        self.source_manager
    }

    pub fn simplify_path(&self, path: &[u8]) -> Vec<u8> {
        match self.file_system.simplified_path(c_string_prefix(path)) {
            Ok(blob) => decoded_blob(&blob).to_vec(),
            Err(_) => path.to_vec(),
        }
    }

    pub fn find_relative(
        &self,
        from_type: PathType,
        from_path: &[u8],
        path: &[u8],
    ) -> Result<PathInfo, SlangResult> {
        let combined = if from_path.is_empty() || is_absolute(path) {
            self.simplify_path(path)
        } else {
            let blob = self.file_system.combined_path(
                from_type,
                c_string_prefix(from_path),
                c_string_prefix(path),
            )?;
            let combined = decoded_blob(&blob);
            if combined.is_empty() {
                return Err(FAIL);
            }
            self.simplify_path(combined)
        };
        let file_system_path = c_string_prefix(&combined);
        if self.file_system.path_type(file_system_path)? != PathType::File {
            return Err(NOT_FOUND);
        }
        let identity = self.file_system.unique_identity(file_system_path)?;
        let identity = decoded_blob(&identity);
        if identity.is_empty() {
            return Err(FAIL);
        }
        Ok(PathInfo::normal(combined, identity.to_vec()))
    }

    pub fn find_file(
        &self,
        path: &[u8],
        included_from: &[u8],
        out: &mut PathInfo,
        mode: IncludeMode,
    ) -> SlangResult {
        out.kind = PathKind::Unknown;
        let resolved = self.search(path, included_from, mode);
        match resolved {
            Ok(path) => {
                *out = path;
                OK
            }
            Err(error) => error,
        }
    }

    fn search(
        &self,
        path: &[u8],
        included_from: &[u8],
        mode: IncludeMode,
    ) -> Result<PathInfo, SlangResult> {
        if is_absolute(path) {
            return self.find_relative(PathType::Directory, b"", path);
        }
        if mode == IncludeMode::Quote {
            let result = self.find_relative(PathType::File, included_from, path);
            if !matches!(result, Err(NOT_FOUND)) {
                return result;
            }
        }
        for directories in
            std::iter::successors(self.search_directories, |list| list.parent.as_deref())
        {
            for directory in &directories.directories {
                let result = self.find_relative(PathType::Directory, &directory.path, path);
                if !matches!(result, Err(NOT_FOUND)) {
                    return result;
                }
            }
        }
        Err(NOT_FOUND)
    }

    pub fn load_file(
        &self,
        path: &PathInfo,
        out_blob: &mut Option<Blob>,
        out_file: &mut Option<SourceFileRef>,
    ) -> SlangResult {
        let file_system_path = c_string_prefix(&path.found_path);
        let Some(manager) = self.source_manager else {
            *out_file = None;
            *out_blob = None;
            return self.file_system.load_file(file_system_path, out_blob);
        };

        let existing = manager.find_source_file_recursively(&path.unique_identity);
        out_file.clone_from(&existing);
        if let Some(blob) = existing
            .as_ref()
            .and_then(|file| file.read().unwrap().content_blob().cloned())
        {
            *out_blob = Some(blob);
            return OK;
        }

        let mut loaded = None;
        if self.file_system.load_file(file_system_path, &mut loaded) < 0 {
            return CANNOT_OPEN;
        }
        let loaded = loaded.expect("a successful file load must supply a blob");
        let (file, inserted) = existing.map_or_else(
            || manager.cache_source_file_with_blob(path, Arc::clone(&loaded)),
            |file| (file, false),
        );
        if inserted {
            *out_blob = Some(loaded);
        } else {
            let mut source = file.write().unwrap();
            if let Some(blob) = source.content_blob() {
                *out_blob = Some(Arc::clone(blob));
            } else {
                source.set_contents(Arc::clone(&loaded));
                *out_blob = Some(loaded);
            }
        }
        *out_file = Some(file);
        OK
    }

    pub fn find_and_load_file(
        &self,
        path: &[u8],
        included_from: &[u8],
        out_path: &mut PathInfo,
        out_blob: &mut Option<Blob>,
        mode: IncludeMode,
    ) -> SlangResult {
        let result = self.find_file(path, included_from, out_path, mode);
        if result < 0 {
            return result;
        }
        let result = self.load_file(out_path, out_blob, &mut None);
        if result < 0 { result } else { OK }
    }
}

fn decoded_blob(blob: &Option<Blob>) -> &[u8] {
    get_slice(blob.as_deref()).unwrap_or_default()
}

fn is_absolute(path: &[u8]) -> bool {
    let delimiter = |byte| matches!(byte, b'/' | b'\\');
    if path.first().copied().is_some_and(delimiter) {
        return true;
    }
    if cfg!(windows) {
        let first = path
            .split(|&byte| delimiter(byte))
            .next()
            .unwrap_or_default();
        return first.is_empty() || matches!(first, [letter, b':'] if letter.is_ascii_alphabetic());
    }
    false
}
