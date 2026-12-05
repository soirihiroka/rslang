// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-memory-file-system.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::RefCell,
    ffi::{c_char, c_void},
    ptr,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

use indexmap::IndexMap;

use crate::{
    blob::{INVALID_ARG, OUT_OF_MEMORY, RawBlob, SlangBlob, StringBlob},
    castable::{ComPtr, NO_INTERFACE, SlangCastableVTable, SlangUnknownVTable, SlangUuid},
    file_system::{
        FileSystemPathKind, FileSystemStyle, OsPathKind, PathCallback, SlangFileSystemExtVTable,
        SlangFileSystemVTable, SlangMutableFileSystem, SlangMutableFileSystemVTable,
        calc_combined_path, path_bytes, write_blob,
    },
    implicit_directory_collector::ImplicitDirectoryCollector,
    include_system::{FAIL, NOT_FOUND, OK, PathType, SlangResult},
    io::{SimplifyStyle, path_parent, simplify_path, simplify_path_into},
    platform::NOT_AVAILABLE,
};

pub(crate) struct Entry {
    pub(crate) kind: PathType,
    pub(crate) uncompressed_size: usize,
    pub(crate) contents: Option<Rc<ComPtr<SlangBlob>>>,
}

impl Entry {
    fn new(kind: PathType) -> Self {
        Self {
            kind,
            uncompressed_size: 0,
            contents: None,
        }
    }
}

pub(crate) struct MemoryState {
    pub(crate) entries: IndexMap<Vec<u8>, Entry>,
    root: Entry,
}

impl MemoryState {
    fn new() -> Self {
        Self {
            entries: IndexMap::new(),
            root: Entry::new(PathType::Directory),
        }
    }

    pub(crate) fn canonical(path: &[u8]) -> Result<Vec<u8>, SlangResult> {
        let mut canonical = Vec::new();
        let result = simplify_path_into(path, SimplifyStyle::AbsoluteOnlyAndNoRoot, &mut canonical);
        if result < 0 {
            Err(result)
        } else {
            Ok(canonical)
        }
    }

    fn entry(&self, canonical: &[u8]) -> Option<&Entry> {
        if canonical == b"." {
            Some(&self.root)
        } else {
            self.entries.get(canonical)
        }
    }

    fn canonical_with_parent(&self, path: &[u8]) -> Result<Vec<u8>, SlangResult> {
        let canonical = Self::canonical(path)?;
        let parent = path_parent(&canonical);
        if !parent.is_empty()
            && self.entry(parent).map(|entry| entry.kind) != Some(PathType::Directory)
        {
            return Err(NOT_FOUND);
        }
        Ok(canonical)
    }

    pub(crate) fn get_file(&self, path: &[u8]) -> Result<&Entry, SlangResult> {
        let canonical = Self::canonical(path).map_err(|_| NOT_FOUND)?;
        self.entry(&canonical)
            .filter(|entry| entry.kind == PathType::File)
            .ok_or(NOT_FOUND)
    }

    pub(crate) fn require_file(&mut self, path: &[u8]) -> Result<Vec<u8>, SlangResult> {
        let canonical = self.canonical_with_parent(path)?;
        if self
            .entry(&canonical)
            .is_some_and(|entry| entry.kind != PathType::File)
        {
            return Err(FAIL);
        }
        self.entries
            .entry(canonical.clone())
            .or_insert_with(|| Entry::new(PathType::File));
        Ok(canonical)
    }

    fn create_directory(&mut self, path: &[u8]) -> Result<(), SlangResult> {
        let canonical = self.canonical_with_parent(path)?;
        if self.entry(&canonical).is_some() {
            return Err(FAIL);
        }
        self.entries
            .insert(canonical, Entry::new(PathType::Directory));
        Ok(())
    }

    fn remove(&mut self, path: &[u8]) -> Result<Entry, SlangResult> {
        let canonical = Self::canonical(path).map_err(|_| NOT_FOUND)?;
        let entry = self.entries.get(&canonical).ok_or(NOT_FOUND)?;
        if entry.kind == PathType::Directory {
            let mut collector = ImplicitDirectoryCollector::new(&canonical, false);
            for (child_path, child) in &self.entries {
                collector.add_path(child.kind, child_path);
                if collector.has_content() {
                    return Err(FAIL);
                }
            }
        }
        Ok(self.entries.swap_remove(canonical.as_slice()).unwrap())
    }

    fn collect_directory(&self, path: &[u8]) -> Result<ImplicitDirectoryCollector, SlangResult> {
        let canonical = Self::canonical(path).map_err(|_| NOT_FOUND)?;
        if self.entry(&canonical).map(|entry| entry.kind) != Some(PathType::Directory) {
            return Err(NOT_FOUND);
        }
        let mut collector = ImplicitDirectoryCollector::new(&canonical, true);
        for (path, entry) in &self.entries {
            collector.add_path(entry.kind, path);
        }
        Ok(collector)
    }
}

#[repr(C)]
pub struct MemoryFileSystem {
    pub(crate) interface: SlangMutableFileSystem,
    pub(crate) references: AtomicU32,
    pub(crate) state: RefCell<MemoryState>,
}

impl MemoryFileSystem {
    pub(crate) const VTABLE: SlangMutableFileSystemVTable = SlangMutableFileSystemVTable {
        ext: SlangFileSystemExtVTable {
            load: SlangFileSystemVTable {
                castable: SlangCastableVTable {
                    unknown: SlangUnknownVTable {
                        query_interface: Self::query_interface,
                        add_ref: Self::add_ref,
                        release: Self::release,
                    },
                    cast_as: Self::cast_as,
                },
                load_file: Self::load_file,
            },
            get_file_unique_identity: Self::get_file_unique_identity,
            calc_combined_path: Self::calc_combined_path,
            get_path_type: Self::get_path_type,
            get_path: Self::get_path,
            clear_cache: Self::clear_cache,
            enumerate_path_contents: Self::enumerate_path_contents,
            get_os_path_kind: Self::get_os_path_kind,
        },
        save_file: Self::save_file,
        save_file_blob: Self::save_file_blob,
        remove: Self::remove,
        create_directory: Self::create_directory,
    };

    pub(crate) fn new(vtable: &'static SlangMutableFileSystemVTable) -> Self {
        Self {
            interface: SlangMutableFileSystem { vtable },
            references: AtomicU32::new(1),
            state: RefCell::new(MemoryState::new()),
        }
    }

    pub fn create() -> ComPtr<SlangMutableFileSystem> {
        let object = Box::into_raw(Box::new(Self::new(&Self::VTABLE)));
        // The interface is the leading field of the owned object.
        unsafe { ComPtr::from_owned(object.cast()) }
    }

    pub(crate) fn snapshot_file(
        &self,
        path: &[u8],
    ) -> Result<(usize, Rc<ComPtr<SlangBlob>>), SlangResult> {
        let state = self.state.borrow();
        let entry = state.get_file(path)?;
        let blob = entry.contents.as_ref().ok_or(FAIL)?.clone();
        Ok((entry.uncompressed_size, blob))
    }

    pub(crate) fn replace_contents(
        &self,
        canonical: &[u8],
        size: usize,
        contents: ComPtr<SlangBlob>,
    ) -> SlangResult {
        let previous = {
            let mut state = self.state.borrow_mut();
            let Some(entry) = state.entries.get_mut(canonical) else {
                return NOT_FOUND;
            };
            if entry.kind != PathType::File {
                return FAIL;
            }
            entry.uncompressed_size = size;
            entry.contents.replace(Rc::new(contents))
        };
        // A foreign Release can call this filesystem again.
        drop(previous);
        OK
    }

    /// Removes the stored entries while keeping the root directory.
    pub fn reset(&self) {
        let entries = std::mem::take(&mut self.state.borrow_mut().entries);
        drop(entries);
    }

    pub(crate) unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        object
            .references
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let object = this.cast::<Self>();
        let count = unsafe { (*object).references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(object)) };
        }
        count
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if unsafe { Self::cast_as(this, uuid) }.is_null() {
            return NO_INTERFACE;
        }
        if out.is_null() {
            return INVALID_ARG;
        }
        unsafe {
            Self::add_ref(this);
            out.write(this);
        }
        OK
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        if !uuid.is_null() && FileSystemStyle::Mutable.supports(unsafe { *uuid }) {
            this
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn load_file(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        let result = owner
            .snapshot_file(unsafe { path_bytes(path) })
            .map(|(_, blob)| (*blob).clone());
        unsafe { write_blob(result, out) }
    }

    unsafe extern "system" fn get_file_unique_identity(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        unsafe { Self::get_path(this, FileSystemPathKind::Canonical as i32, path, out) }
    }

    unsafe extern "system" fn calc_combined_path(
        _: *mut c_void,
        from_kind: u32,
        from: *const c_char,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let combined = unsafe { calc_combined_path(from_kind, path_bytes(from), path_bytes(path)) };
        unsafe {
            write_blob(
                combined.map(|mut path| StringBlob::move_create(&mut path)),
                out,
            )
        }
    }

    unsafe extern "system" fn get_path_type(
        this: *mut c_void,
        path: *const c_char,
        out: *mut u32,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let Ok(canonical) = MemoryState::canonical(unsafe { path_bytes(path) }) else {
            return NOT_FOUND;
        };
        let owner = unsafe { &*this.cast::<Self>() };
        let state = owner.state.borrow();
        let Some(entry) = state.entry(&canonical) else {
            return NOT_FOUND;
        };
        unsafe { out.write(entry.kind as u32) };
        OK
    }

    unsafe extern "system" fn get_path(
        _: *mut c_void,
        kind: i32,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let path = unsafe { path_bytes(path) };
        let result = match kind {
            kind if kind == FileSystemPathKind::Simplified as i32 => Ok(simplify_path(path)),
            kind if kind == FileSystemPathKind::Display as i32
                || kind == FileSystemPathKind::Canonical as i32 =>
            {
                MemoryState::canonical(path)
            }
            _ => Err(NOT_AVAILABLE),
        };
        unsafe {
            write_blob(
                result.map(|mut path| StringBlob::move_create(&mut path)),
                out,
            )
        }
    }

    unsafe extern "system" fn clear_cache(_: *mut c_void) {}

    unsafe extern "system" fn enumerate_path_contents(
        this: *mut c_void,
        path: *const c_char,
        callback: Option<PathCallback>,
        user: *mut c_void,
    ) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        let collector = match owner
            .state
            .borrow()
            .collect_directory(unsafe { path_bytes(path) })
        {
            Ok(collector) => collector,
            Err(status) => return status,
        };
        let Some(callback) = callback else {
            return if collector.has_content() {
                INVALID_ARG
            } else {
                OK
            };
        };
        collector.enumerate(|kind, name| unsafe { callback(kind as u32, name.as_ptr(), user) })
    }

    unsafe extern "system" fn get_os_path_kind(_: *mut c_void) -> u8 {
        OsPathKind::None as u8
    }

    unsafe extern "system" fn save_file(
        this: *mut c_void,
        path: *const c_char,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        let canonical = match owner
            .state
            .borrow_mut()
            .require_file(unsafe { path_bytes(path) })
        {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        if data.is_null() && size != 0 {
            return INVALID_ARG;
        }
        if size > isize::MAX as usize {
            return OUT_OF_MEMORY;
        }
        let mut contents = ComPtr::default();
        let status = unsafe { RawBlob::try_create_raw(data, size, &mut contents) };
        if status < 0 {
            return status;
        }
        owner.replace_contents(&canonical, size, contents)
    }

    unsafe extern "system" fn save_file_blob(
        this: *mut c_void,
        path: *const c_char,
        data: *mut SlangBlob,
    ) -> SlangResult {
        if data.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        let canonical = match owner
            .state
            .borrow_mut()
            .require_file(unsafe { path_bytes(path) })
        {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        // The caller owns the input throughout this call. Read the size before
        // retaining it, in the same order as the native setContents call.
        let size = unsafe { ((*(*data).vtable).get_buffer_size)(data.cast()) };
        let contents = unsafe { ComPtr::from_borrowed(data) };
        owner.replace_contents(&canonical, size, contents)
    }

    unsafe extern "system" fn remove(this: *mut c_void, path: *const c_char) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        let removed = owner.state.borrow_mut().remove(unsafe { path_bytes(path) });
        removed.map_or_else(|status| status, |_| OK)
    }

    unsafe extern "system" fn create_directory(
        this: *mut c_void,
        path: *const c_char,
    ) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        owner
            .state
            .borrow_mut()
            .create_directory(unsafe { path_bytes(path) })
            .map_or_else(|status| status, |()| OK)
    }
}
