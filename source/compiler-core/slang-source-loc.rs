// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-source-loc.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, OnceLock, RwLock, Weak},
};

use sha1::{Digest, Sha1};

use crate::char_encode::{Encoding, code_point_count};
use crate::source_map::SourceMap;
use crate::string_slice_pool::{Handle, StringSlicePool, Style};

/// A byte location in Slang's combined source space. Zero is invalid.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct SourceLoc(u32);

impl SourceLoc {
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn is_valid(self) -> bool {
        self.0 != 0
    }

    pub const fn offset(self, bytes: i64) -> Self {
        Self(self.0.wrapping_add(bytes as u32))
    }
}

/// A source range includes both endpoints, including the end-of-file location.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourceRange {
    pub begin: SourceLoc,
    pub end: SourceLoc,
}

impl SourceRange {
    pub const fn contains(self, loc: SourceLoc) -> bool {
        self.begin.raw() <= loc.raw() && loc.raw() <= self.end.raw()
    }

    pub const fn size(self) -> u32 {
        self.end.raw().wrapping_sub(self.begin.raw())
    }

    pub const fn offset_of(self, loc: SourceLoc) -> Option<i32> {
        if self.contains(loc) {
            Some((loc.raw() - self.begin.raw()) as i32)
        } else {
            None
        }
    }

    pub const fn loc_at(self, offset: u32) -> Option<SourceLoc> {
        if offset <= self.size() {
            Some(self.begin.offset(offset as i64))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum PathKind {
    #[default]
    Unknown,
    Normal,
    FoundPath,
    FromString,
    TokenPaste,
    TypeParse,
    CommandLine,
}

#[derive(Clone, Debug, Default)]
pub struct PathInfo {
    pub kind: PathKind,
    pub found_path: Vec<u8>,
    pub unique_identity: Vec<u8>,
}

impl PathInfo {
    pub fn normal(found_path: Vec<u8>, unique_identity: Vec<u8>) -> Self {
        assert!(!found_path.is_empty() && !unique_identity.is_empty());
        Self {
            kind: PathKind::Normal,
            found_path,
            unique_identity,
        }
    }

    pub fn found(path: Vec<u8>) -> Self {
        assert!(!path.is_empty());
        Self::with_path(PathKind::FoundPath, path)
    }

    pub fn from_string(path: Vec<u8>) -> Self {
        Self::with_path(PathKind::FromString, path)
    }

    pub fn token_paste() -> Self {
        Self::with_path(PathKind::TokenPaste, b"token paste".to_vec())
    }

    pub fn type_parse() -> Self {
        Self::with_path(PathKind::TypeParse, b"type string".to_vec())
    }

    pub fn command_line() -> Self {
        Self::with_path(PathKind::CommandLine, b"command line".to_vec())
    }

    fn with_path(kind: PathKind, found_path: Vec<u8>) -> Self {
        Self {
            kind,
            found_path,
            unique_identity: Vec::new(),
        }
    }

    pub fn has_unique_identity(&self) -> bool {
        self.kind == PathKind::Normal && !self.unique_identity.is_empty()
    }

    pub fn has_found_path(&self) -> bool {
        !self.name().is_empty()
    }

    pub fn has_file_found_path(&self) -> bool {
        matches!(self.kind, PathKind::Normal | PathKind::FoundPath) && !self.found_path.is_empty()
    }

    pub fn most_unique_identity(&self) -> &[u8] {
        match self.kind {
            PathKind::Normal => &self.unique_identity,
            PathKind::FoundPath | PathKind::FromString => &self.found_path,
            _ => &[],
        }
    }

    pub fn name(&self) -> &[u8] {
        match self.kind {
            PathKind::Normal | PathKind::FoundPath | PathKind::FromString => &self.found_path,
            _ => &[],
        }
    }

    pub fn append_display_name(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(match self.kind {
            PathKind::TokenPaste => b"[Token Paste]",
            PathKind::TypeParse => b"[Type Parse]",
            PathKind::Unknown => b"[Unknown]",
            PathKind::CommandLine => b"[Command Line]",
            PathKind::Normal | PathKind::FoundPath | PathKind::FromString => {
                append_cpp_quoted_path(&self.found_path, output);
                return;
            }
        });
    }
}

pub(crate) fn c_string_prefix(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or_default()
}

pub(crate) fn blob_string_bytes(blob: &[u8]) -> &[u8] {
    blob.strip_suffix(&[0]).unwrap_or(blob)
}

impl PartialEq for PathInfo {
    fn eq(&self, other: &Self) -> bool {
        if self.kind != other.kind {
            return false;
        }
        let path_matches =
            || c_string_prefix(&self.found_path) == c_string_prefix(&other.found_path);
        match self.kind {
            PathKind::Normal => {
                path_matches()
                    && c_string_prefix(&self.unique_identity)
                        == c_string_prefix(&other.unique_identity)
            }
            PathKind::FromString | PathKind::FoundPath => path_matches(),
            _ => true,
        }
    }
}

impl Eq for PathInfo {}

pub(crate) fn append_cpp_quoted_path(bytes: &[u8], output: &mut Vec<u8>) {
    output.push(b'"');
    append_cpp_escaped(bytes, output);
    output.push(b'"');
}

pub(crate) fn append_cpp_escaped(bytes: &[u8], output: &mut Vec<u8>) {
    for (index, &byte) in bytes.iter().enumerate() {
        let escape = match byte {
            7 => b'a',
            8 => b'b',
            b'\t' => b't',
            b'\n' => b'n',
            11 => b'v',
            12 => b'f',
            b'\r' => b'r',
            b'\'' | b'"' | b'\\' => byte,
            _ => 0,
        };
        if escape != 0 {
            output.extend_from_slice(&[b'\\', escape]);
        } else if !(b' '..=b'~').contains(&byte) {
            output.push(b'\\');
            if byte == 0 && !matches!(bytes.get(index + 1), Some(b'0'..=b'7')) {
                output.push(b'0');
            } else {
                output.extend_from_slice(&[
                    b'0' + (byte >> 6),
                    b'0' + ((byte >> 3) & 7),
                    b'0' + (byte & 7),
                ]);
            }
        } else {
            output.push(byte);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OffsetRange {
    pub start: u32,
    pub end: u32,
}

impl OffsetRange {
    pub const INVALID: Self = Self {
        start: u32::MAX,
        end: u32::MAX,
    };

    pub const fn is_valid(self) -> bool {
        self.start != u32::MAX && self.start <= self.end
    }

    pub const fn contains_inclusive(self, offset: u32) -> bool {
        self.start <= offset && offset <= self.end
    }

    pub const fn size(self) -> u32 {
        self.end.wrapping_sub(self.start)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceMapKind {
    Normal,
    Obfuscated,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SourceLocType {
    #[default]
    Nominal,
    Actual,
    Emit,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HumaneSourceLoc {
    pub path: PathInfo,
    pub line: isize,
    pub column: isize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HandleSourceLoc {
    pub path: Handle,
    pub line: isize,
    pub column: isize,
}

pub struct SourceFile {
    manager: Weak<SourceManagerInner>,
    path: PathInfo,
    content: Option<Arc<[u8]>>,
    content_size: usize,
    content_has_storage: bool,
    digest: OnceLock<[u8; 20]>,
    line_break_offsets: OnceLock<Vec<u32>>,
    source_map: Option<Arc<SourceMap>>,
    source_map_kind: SourceMapKind,
    included: bool,
}

impl SourceFile {
    fn new(manager: &SourceManager, path: PathInfo, content_size: usize) -> Self {
        Self {
            manager: Arc::downgrade(&manager.0),
            path,
            content: None,
            content_size,
            content_has_storage: false,
            digest: OnceLock::new(),
            line_break_offsets: OnceLock::new(),
            source_map: None,
            source_map_kind: SourceMapKind::Normal,
            included: false,
        }
    }

    pub fn source_manager(&self) -> SourceManager {
        SourceManager(
            self.manager
                .upgrade()
                .expect("the source manager owns this file"),
        )
    }

    pub fn path(&self) -> &PathInfo {
        &self.path
    }

    pub fn has_content(&self) -> bool {
        self.content.is_some()
    }

    pub fn content_blob(&self) -> Option<&Arc<[u8]>> {
        self.content.as_ref()
    }

    pub fn content(&self) -> &[u8] {
        self.content.as_deref().unwrap_or_default()
    }

    pub fn content_address_range(&self) -> Range<*const u8> {
        if self.content_has_storage {
            self.content().as_ptr_range()
        } else {
            std::ptr::null()..std::ptr::null()
        }
    }

    pub fn content_size(&self) -> usize {
        self.content_size
    }

    pub fn decode_content_blob(raw: Arc<[u8]>) -> Arc<[u8]> {
        Self::decode_content(raw).0
    }

    fn decode_content(raw: Arc<[u8]>) -> (Arc<[u8]>, bool) {
        let (encoding, bom) = Encoding::determine(&raw);
        if encoding == Encoding::Utf8 && bom == 0 {
            return (raw, true);
        }
        let mut decoded = Vec::new();
        encoding.decode(&raw[bom..], &mut decoded);
        let has_storage = !decoded.is_empty();
        (decoded.into(), has_storage)
    }

    pub fn set_contents(&mut self, raw: Arc<[u8]>) {
        assert_eq!(raw.len(), self.content_size);
        let (decoded, has_storage) = Self::decode_content(raw);
        self.content_size = decoded.len();
        self.content_has_storage = has_storage;
        self.content = Some(decoded);
        self.digest.take();
        self.line_break_offsets.take();
    }

    pub fn digest(&self) -> [u8; 20] {
        *self
            .digest
            .get_or_init(|| Sha1::digest(self.content()).into())
    }

    pub fn set_line_break_offsets(&mut self, offsets: &[u32]) {
        self.line_break_offsets.take();
        if !offsets.is_empty() {
            let _ = self.line_break_offsets.set(offsets.to_vec());
        }
    }

    pub fn line_break_offsets(&self) -> &[u32] {
        self.line_break_offsets.get_or_init(|| {
            if !self.content_has_storage {
                return Vec::new();
            }
            let bytes = self.content();
            let mut offsets = vec![0];
            let mut cursor = 0;
            while let Some(&byte) = bytes.get(cursor) {
                cursor += 1;
                if matches!(byte, b'\n' | b'\r') {
                    if bytes
                        .get(cursor)
                        .is_some_and(|&next| byte ^ next == b'\r' ^ b'\n')
                    {
                        cursor += 1;
                    }
                    offsets.push(cursor as u32);
                }
            }
            offsets
        })
    }

    pub fn offset_range_at_line(&self, line: usize) -> OffsetRange {
        let offsets = self.line_break_offsets();
        let end = self.content_size as u32;
        OffsetRange {
            start: offsets.get(line).copied().unwrap_or(end),
            end: offsets.get(line + 1).copied().unwrap_or(end),
        }
    }

    pub fn line_at(&self, line: usize) -> Option<&[u8]> {
        let range = self.offset_range_at_line(line);
        if !range.is_valid() || !self.content_has_storage {
            return None;
        }
        let content = self.content.as_ref()?;
        Some(&content[range.start as usize..range.end as usize])
    }

    pub fn line_containing_offset(&self, offset: u32) -> Option<&[u8]> {
        self.line_at(self.line_index_from_offset(offset))
    }

    pub fn is_offset_on_line(&self, offset: u32, line: usize) -> bool {
        let range = self.offset_range_at_line(line);
        range.is_valid() && range.contains_inclusive(offset)
    }

    pub fn line_index_from_offset(&self, offset: u32) -> usize {
        assert!(offset as usize <= self.content_size);
        self.line_break_offsets()
            .partition_point(|&line| line <= offset)
            .saturating_sub(1)
    }

    pub fn column_offset(&self, line: usize, byte_offset: u32) -> i32 {
        byte_offset.wrapping_sub(self.line_break_offsets()[line]) as i32
    }

    pub fn column_index(&self, line: usize, byte_offset: u32, tab_width: i32) -> i32 {
        let offset = self.column_offset(line, byte_offset);
        let Some(line) = self.line_at(line) else {
            return offset;
        };
        let head = &line[..offset as usize];
        let mut count = code_point_count(head) as i64;
        if tab_width >= 0 {
            let tabs = head.iter().filter(|&&byte| byte == b'\t').count() as i64;
            count += tabs * (i64::from(tab_width) - 1);
        }
        count as i32
    }

    pub fn set_source_map(&mut self, source_map: Option<Arc<SourceMap>>, kind: SourceMapKind) {
        self.source_map = source_map;
        self.source_map_kind = kind;
    }

    pub fn source_map(&self) -> Option<&Arc<SourceMap>> {
        self.source_map.as_ref()
    }

    pub fn source_map_kind(&self) -> SourceMapKind {
        self.source_map_kind
    }

    pub fn mark_included(&mut self) {
        self.included = true;
    }

    pub fn is_included(&self) -> bool {
        self.included
    }

    pub fn verbose_path(&self) -> Vec<u8> {
        self.source_manager()
            .resolve_verbose_path(&self.path.found_path)
    }
}

/// Keep the originating source manager alive when using a file's path services.
pub type SourceFileRef = Arc<RwLock<SourceFile>>;
/// Keep the originating source manager alive when rendering a view's locations.
pub type SourceViewRef = Arc<RwLock<SourceView>>;
pub type DisplayPathResolver = Arc<dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Clone)]
pub struct SourceManager(Arc<SourceManagerInner>);

struct SourceManagerInner {
    parent: Option<SourceManager>,
    state: RwLock<SourceManagerState>,
    paths: Mutex<StringSlicePool>,
    display_path_resolver: RwLock<Option<DisplayPathResolver>>,
}

struct SourceManagerState {
    start: SourceLoc,
    next: SourceLoc,
    files: Vec<SourceFileRef>,
    views: Vec<(SourceRange, SourceViewRef)>,
    files_by_identity: HashMap<Vec<u8>, SourceFileRef>,
}

impl Default for SourceManager {
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl SourceManager {
    /// Finish allocating ranges and identities on the parent before constructing
    /// or resetting the child.
    pub fn new(parent: Option<Self>, display_path_resolver: Option<DisplayPathResolver>) -> Self {
        let start = parent
            .as_ref()
            .map_or(SourceLoc::from_raw(1), Self::next_range_start);
        Self(Arc::new(SourceManagerInner {
            parent,
            state: RwLock::new(SourceManagerState {
                start,
                next: start,
                files: Vec::new(),
                views: Vec::new(),
                files_by_identity: HashMap::new(),
            }),
            paths: Mutex::new(StringSlicePool::new(Style::Default)),
            display_path_resolver: RwLock::new(display_path_resolver),
        }))
    }

    pub fn parent(&self) -> Option<&Self> {
        self.0.parent.as_ref()
    }

    pub fn display_path_resolver(&self) -> Option<DisplayPathResolver> {
        self.0.display_path_resolver.read().unwrap().clone()
    }

    pub fn set_display_path_resolver(&self, resolver: Option<DisplayPathResolver>) {
        *self.0.display_path_resolver.write().unwrap() = resolver;
    }

    pub(crate) fn resolve_verbose_path(&self, path: &[u8]) -> Vec<u8> {
        self.display_path_resolver()
            .and_then(|resolve| resolve(c_string_prefix(path)))
            .map(|bytes| blob_string_bytes(&bytes).to_vec())
            .filter(|path| !path.is_empty())
            .unwrap_or_else(|| path.to_vec())
    }

    pub fn reset(&self) {
        let start = self
            .parent()
            .map_or(SourceLoc::from_raw(1), Self::next_range_start);
        let mut state = self.0.state.write().unwrap();
        state.files_by_identity.clear();
        state.views.clear();
        state.files.clear();
        state.start = start;
        state.next = start;
    }

    /// Copies the bytes to storage owned by the returned slice.
    pub fn allocate_string_slice(&self, bytes: &[u8]) -> Arc<[u8]> {
        Arc::from(bytes)
    }

    pub fn next_range_start(&self) -> SourceLoc {
        self.0.state.read().unwrap().next
    }

    pub fn source_range(&self) -> SourceRange {
        let state = self.0.state.read().unwrap();
        SourceRange {
            begin: state.start,
            end: state.next,
        }
    }

    pub fn allocate_source_range(&self, size: usize) -> SourceRange {
        self.0.state.write().unwrap().allocate_range(size)
    }

    pub fn source_files(&self) -> Vec<SourceFileRef> {
        self.0.state.read().unwrap().files.clone()
    }

    pub fn source_views(&self) -> Vec<SourceViewRef> {
        self.0
            .state
            .read()
            .unwrap()
            .views
            .iter()
            .map(|(_, view)| Arc::clone(view))
            .collect()
    }

    pub fn add_path(&self, path: &[u8]) -> Handle {
        self.0.paths.lock().unwrap().add(path)
    }

    pub fn get_path_from_handle(&self, handle: Handle) -> Option<Vec<u8>> {
        self.0.paths.lock().unwrap().get(handle).map(<[u8]>::to_vec)
    }

    pub fn create_source_file_with_size(&self, path: PathInfo, size: usize) -> SourceFileRef {
        self.register_file(SourceFile::new(self, path, size))
    }

    pub fn create_source_file_with_string(&self, path: PathInfo, bytes: &[u8]) -> SourceFileRef {
        self.create_source_file_with_blob(path, Arc::from(bytes))
    }

    pub fn create_source_file_with_blob(&self, path: PathInfo, blob: Arc<[u8]>) -> SourceFileRef {
        self.register_file(self.source_file_from_blob(path, blob))
    }

    fn source_file_from_blob(&self, path: PathInfo, blob: Arc<[u8]>) -> SourceFile {
        let mut file = SourceFile::new(self, path, blob.len());
        file.set_contents(blob);
        file
    }

    /// Publishes a loaded file and its identity together. If another include
    /// published the identity first, return that file without adding another.
    pub(crate) fn cache_source_file_with_blob(
        &self,
        path: &PathInfo,
        blob: Arc<[u8]>,
    ) -> (SourceFileRef, bool) {
        if let Some(existing) = self.find_source_file_recursively(&path.unique_identity) {
            return (existing, false);
        }
        let file = Arc::new(RwLock::new(self.source_file_from_blob(path.clone(), blob)));
        let mut state = self.0.state.write().unwrap();
        if let Some(existing) = state.files_by_identity.get(&path.unique_identity) {
            return (Arc::clone(existing), false);
        }
        state
            .files_by_identity
            .insert(path.unique_identity.clone(), Arc::clone(&file));
        state.files.push(Arc::clone(&file));
        (file, true)
    }

    fn register_file(&self, file: SourceFile) -> SourceFileRef {
        let file = Arc::new(RwLock::new(file));
        self.0.state.write().unwrap().files.push(Arc::clone(&file));
        file
    }

    pub fn create_source_view(
        &self,
        file: SourceFileRef,
        path: Option<&PathInfo>,
        initiating_loc: SourceLoc,
    ) -> SourceViewRef {
        let (size, view_path) = {
            let source_file = file.read().unwrap();
            let view_path = path.filter(|path| {
                !path.found_path.is_empty()
                    && c_string_prefix(&path.found_path)
                        != c_string_prefix(&source_file.path().found_path)
            });
            (
                source_file.content_size(),
                view_path.map(|path| path.found_path.clone()),
            )
        };
        let mut state = self.0.state.write().unwrap();
        let range = state.allocate_range(size);
        let view = Arc::new(RwLock::new(SourceView::new(
            file,
            range,
            view_path,
            initiating_loc,
        )));
        state.views.push((range, Arc::clone(&view)));
        view
    }

    pub fn find_source_view(&self, loc: SourceLoc) -> Option<SourceViewRef> {
        let state = self.0.state.read().unwrap();
        let range = SourceRange {
            begin: state.start,
            end: state.next,
        };
        if !range.contains(loc) {
            return None;
        }
        if state.views.len() <= 8 {
            return state
                .views
                .iter()
                .find_map(|(range, view)| range.contains(loc).then(|| Arc::clone(view)));
        }
        let index = state
            .views
            .partition_point(|(range, _)| range.begin <= loc)
            .checked_sub(1)?;
        let (range, view) = &state.views[index];
        if range.contains(loc) {
            Some(Arc::clone(view))
        } else {
            None
        }
    }

    fn find_recursively<R>(&self, find: impl Fn(&Self) -> Option<R>) -> Option<R> {
        std::iter::successors(Some(self), |manager| manager.parent()).find_map(find)
    }

    pub fn find_source_view_recursively(&self, loc: SourceLoc) -> Option<SourceViewRef> {
        self.find_recursively(|manager| manager.find_source_view(loc))
    }

    pub fn find_source_file(&self, unique_identity: &[u8]) -> Option<SourceFileRef> {
        self.0
            .state
            .read()
            .unwrap()
            .files_by_identity
            .get(unique_identity)
            .cloned()
    }

    pub fn find_source_file_recursively(&self, unique_identity: &[u8]) -> Option<SourceFileRef> {
        self.find_recursively(|manager| manager.find_source_file(unique_identity))
    }

    pub fn find_source_file_by_path(&self, path: &[u8]) -> Option<SourceFileRef> {
        self.source_files().into_iter().find(|file| {
            c_string_prefix(&file.read().unwrap().path.found_path) == c_string_prefix(path)
        })
    }

    pub fn find_source_file_by_path_recursively(&self, path: &[u8]) -> Option<SourceFileRef> {
        self.find_recursively(|manager| manager.find_source_file_by_path(path))
    }

    pub fn find_source_file_by_content(&self, address: *const u8) -> Option<SourceFileRef> {
        self.source_files().into_iter().find(|file| {
            let range = file.read().unwrap().content_address_range();
            range.start.addr() <= address.addr() && address.addr() <= range.end.addr()
        })
    }

    pub fn find_source_file_by_content_recursively(
        &self,
        address: *const u8,
    ) -> Option<SourceFileRef> {
        self.find_recursively(|manager| manager.find_source_file_by_content(address))
    }

    pub fn add_source_file(&self, unique_identity: Vec<u8>, file: SourceFileRef) {
        let inserted = self.add_source_file_if_not_exist(unique_identity, file);
        assert!(inserted);
    }

    pub fn add_source_file_if_not_exist(
        &self,
        unique_identity: Vec<u8>,
        file: SourceFileRef,
    ) -> bool {
        if self.parent().is_some_and(|parent| {
            parent
                .find_source_file_recursively(&unique_identity)
                .is_some()
        }) {
            return false;
        }
        let mut state = self.0.state.write().unwrap();
        if let std::collections::hash_map::Entry::Vacant(entry) =
            state.files_by_identity.entry(unique_identity)
        {
            entry.insert(file);
            true
        } else {
            false
        }
    }

    pub fn humane_loc(&self, loc: SourceLoc, kind: SourceLocType) -> HumaneSourceLoc {
        self.find_source_view_recursively(loc)
            .map_or_else(HumaneSourceLoc::default, |view| {
                view.read().unwrap().humane_loc(loc, kind)
            })
    }

    pub fn path_info(&self, loc: SourceLoc, kind: SourceLocType) -> PathInfo {
        self.find_source_view_recursively(loc)
            .map_or_else(PathInfo::default, |view| {
                view.read().unwrap().path_info(loc, kind)
            })
    }

    pub fn absolute_location(&self, loc: SourceLoc) -> u32 {
        self.find_source_view(loc)
            .map_or(0, |view| view.read().unwrap().absolute_location(loc))
    }
}

impl SourceManagerState {
    fn allocate_range(&mut self, size: usize) -> SourceRange {
        let begin = self.next;
        let end = begin.offset(size as i64);
        self.next = end.offset(1);
        SourceRange { begin, end }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineDirective {
    pub start: SourceLoc,
    pub path: Handle,
    pub line_adjustment: i32,
}

impl LineDirective {
    pub fn is_default(self) -> bool {
        self.path == Handle::NULL
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AbsoluteSegment {
    pub begin: SourceLoc,
    pub absolute_begin: u32,
}

pub struct SourceView {
    file: SourceFileRef,
    range: SourceRange,
    view_path: Option<Vec<u8>>,
    initiating_loc: SourceLoc,
    directives: Vec<LineDirective>,
    absolute_base: u32,
    absolute_segments: Vec<AbsoluteSegment>,
}

impl SourceView {
    fn new(
        file: SourceFileRef,
        range: SourceRange,
        view_path: Option<Vec<u8>>,
        initiating_loc: SourceLoc,
    ) -> Self {
        Self {
            file,
            range,
            view_path,
            initiating_loc,
            directives: Vec::new(),
            absolute_base: 0,
            absolute_segments: Vec::new(),
        }
    }

    pub fn file(&self) -> &SourceFileRef {
        &self.file
    }

    pub fn source_manager(&self) -> SourceManager {
        self.file.read().unwrap().source_manager()
    }

    pub fn range(&self) -> SourceRange {
        self.range
    }

    pub fn initiating_loc(&self) -> SourceLoc {
        self.initiating_loc
    }

    pub fn content(&self) -> Option<Arc<[u8]>> {
        self.file.read().unwrap().content_blob().cloned()
    }

    pub fn content_size(&self) -> usize {
        self.file.read().unwrap().content_size()
    }

    pub fn directives(&self) -> &[LineDirective] {
        &self.directives
    }

    pub fn set_directives(&mut self, directives: &[LineDirective]) {
        self.directives.clear();
        self.directives.extend_from_slice(directives);
    }

    pub fn find_entry_index(&self, location: SourceLoc) -> Option<usize> {
        if !self.range.contains(location) {
            return None;
        }
        self.directives
            .partition_point(|entry| entry.start <= location)
            .checked_sub(1)
    }

    fn check_directive_location(&self, directive: SourceLoc) {
        assert!(self.range.contains(directive));
        assert!(
            self.directives
                .last()
                .is_none_or(|entry| entry.start < directive)
        );
    }

    pub fn add_line_directive(&mut self, directive: SourceLoc, path: &[u8], line: i32) {
        let path = self.source_manager().add_path(path);
        self.add_line_directive_with_handle(directive, path, line);
    }

    pub fn add_line_directive_with_handle(
        &mut self,
        directive: SourceLoc,
        path: Handle,
        line: i32,
    ) {
        self.check_directive_location(directive);
        assert_ne!(path, Handle::NULL);
        let offset = self.range.offset_of(directive).unwrap() as u32;
        let original = self.file.read().unwrap().line_index_from_offset(offset) as i32;
        self.directives.push(LineDirective {
            start: directive,
            path,
            line_adjustment: line - (original + 2),
        });
    }

    pub fn add_default_line_directive(&mut self, directive: SourceLoc) {
        self.check_directive_location(directive);
        if self
            .directives
            .last()
            .is_some_and(|entry| !entry.is_default())
        {
            self.directives.push(LineDirective {
                start: directive,
                path: Handle::NULL,
                line_adjustment: 0,
            });
        }
    }

    pub fn set_absolute_location_base(&mut self, base: u32) {
        self.absolute_base = base;
    }

    pub fn last_absolute_segment(&self) -> AbsoluteSegment {
        self.absolute_segments
            .last()
            .copied()
            .unwrap_or_else(|| self.base_absolute_segment())
    }

    fn base_absolute_segment(&self) -> AbsoluteSegment {
        AbsoluteSegment {
            begin: self.range.begin,
            absolute_begin: self.absolute_base,
        }
    }

    pub fn add_absolute_segment(&mut self, begin: SourceLoc, absolute_begin: u32) {
        assert!(self.range.contains(begin) && self.last_absolute_segment().begin < begin);
        self.absolute_segments.push(AbsoluteSegment {
            begin,
            absolute_begin,
        });
    }

    pub fn absolute_location(&self, location: SourceLoc) -> u32 {
        let index = self
            .absolute_segments
            .partition_point(|segment| segment.begin <= location);
        let segment = index.checked_sub(1).map_or_else(
            || self.base_absolute_segment(),
            |index| self.absolute_segments[index],
        );
        segment
            .absolute_begin
            .wrapping_add(location.raw().wrapping_sub(segment.begin.raw()))
    }

    pub fn view_path_info(&self) -> PathInfo {
        let mut path = self.file.read().unwrap().path().clone();
        if let Some(override_path) = &self.view_path {
            path.found_path.clone_from(override_path);
        }
        path
    }

    fn path_info_from_handle(&self, handle: Handle) -> PathInfo {
        if handle == Handle::NULL {
            self.view_path_info()
        } else {
            PathInfo::found(self.source_manager().get_path_from_handle(handle).unwrap())
        }
    }

    fn position(&self, file: &SourceFile, location: SourceLoc) -> (usize, i32) {
        let offset = self
            .range
            .offset_of(location)
            .expect("source location belongs to this view") as u32;
        let line = file.line_index_from_offset(offset);
        (line, file.column_index(line, offset, -1))
    }

    fn find_source_map_loc(
        &self,
        map: &SourceMap,
        line: usize,
        column: i32,
        kind: SourceLocType,
    ) -> Option<HandleSourceLoc> {
        let entry = map.entry(map.find_entry(line, column as isize)?);
        let name = map
            .source_file_name(entry.source_file_index as usize)
            .unwrap_or_default();
        let manager = self.source_manager();

        // The pinned implementation follows at most one additional source map.
        if !name.is_empty() {
            if let Some(next_file) = manager.find_source_file_by_path_recursively(name) {
                if !Arc::ptr_eq(&self.file, &next_file) {
                    if let Some(next_map) = get_followable_map(&next_file.read().unwrap(), kind) {
                        if let Some(index) =
                            next_map.find_entry(entry.source_line as usize, entry.source_column)
                        {
                            return Some(mapped_position(&manager, &next_map, index));
                        }
                    }
                }
            }
        }
        Some(HandleSourceLoc {
            path: manager.add_path(name),
            line: entry.source_line + 1,
            column: entry.source_column + 1,
        })
    }

    pub fn handle_loc(&self, loc: SourceLoc, kind: SourceLocType) -> HandleSourceLoc {
        let (map, line, column) = {
            let file = self.file.read().unwrap();
            let (line, column) = self.position(&file, loc);
            (get_followable_map(&file, kind).cloned(), line, column)
        };
        if let Some(mapped) = map.and_then(|map| self.find_source_map_loc(&map, line, column, kind))
        {
            return mapped;
        }
        let mut result = HandleSourceLoc {
            path: Handle::NULL,
            line: line as isize + 1,
            column: column as isize + 1,
        };
        if kind != SourceLocType::Actual {
            if let Some(index) = self.find_entry_index(loc) {
                let entry = self.directives[index];
                result.path = entry.path;
                result.line += entry.line_adjustment as isize;
            }
        }
        result
    }

    pub fn humane_loc(&self, loc: SourceLoc, kind: SourceLocType) -> HumaneSourceLoc {
        let spot = self.handle_loc(loc, kind);
        HumaneSourceLoc {
            path: self.path_info_from_handle(spot.path),
            line: spot.line,
            column: spot.column,
        }
    }

    pub fn path_info(&self, loc: SourceLoc, kind: SourceLocType) -> PathInfo {
        if kind == SourceLocType::Actual {
            return self.view_path_info();
        }
        let snapshot = {
            let file = self.file.read().unwrap();
            get_followable_map(&file, kind).map(|map| (Arc::clone(map), self.position(&file, loc)))
        };
        if let Some(mapped) = snapshot
            .and_then(|(map, (line, column))| self.find_source_map_loc(&map, line, column, kind))
        {
            return self.path_info_from_handle(mapped.path);
        }
        let handle = self
            .find_entry_index(loc)
            .map_or(Handle::NULL, |index| self.directives[index].path);
        self.path_info_from_handle(handle)
    }
}

fn mapped_position(manager: &SourceManager, map: &SourceMap, index: usize) -> HandleSourceLoc {
    let entry = map.entry(index);
    let path = map
        .source_file_name(entry.source_file_index as usize)
        .unwrap_or_default();
    HandleSourceLoc {
        path: manager.add_path(path),
        line: entry.source_line + 1,
        column: entry.source_column + 1,
    }
}

fn get_followable_map(file: &SourceFile, kind: SourceLocType) -> Option<&Arc<SourceMap>> {
    if kind == SourceLocType::Actual
        || (kind == SourceLocType::Emit && file.source_map_kind() == SourceMapKind::Obfuscated)
    {
        return None;
    }
    file.source_map()
}
