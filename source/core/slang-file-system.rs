// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-file-system.{h,cpp} and the public interfaces in
// include/slang.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    borrow::Cow,
    ffi::{CStr, CString, c_char, c_void},
    mem::offset_of,
    ptr, slice,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{
    blob::{RawBlob, ScopedAllocation, SlangBlob, StringBlob},
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid,
    },
    include_system::{Blob, IncludeFileSystem, NOT_FOUND, OK, PathType, SlangResult},
    io::{self, DirectoryEntryType},
    platform::{NOT_AVAILABLE, NOT_IMPLEMENTED},
    source_loc::c_string_prefix,
};

const INVALID_ARG: SlangResult = 0x8007_0057_u32 as i32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum OsPathKind {
    None,
    Direct,
    OperatingSystem,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum FileSystemPathKind {
    Simplified,
    Canonical,
    Display,
    OperatingSystem,
    CountOf,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(i32)]
pub enum FileSystemStyle {
    Load,
    Ext,
    Mutable,
}

impl FileSystemStyle {
    pub(crate) fn supports(self, uuid: SlangUuid) -> bool {
        match uuid {
            SlangUnknown::UUID | SlangCastable::UUID | SlangFileSystem::UUID => true,
            SlangFileSystemExt::UUID => self >= Self::Ext,
            SlangMutableFileSystem::UUID => self == Self::Mutable,
            _ => false,
        }
    }
}

type FileOperation = unsafe extern "system" fn(*mut c_void, *const c_char) -> SlangResult;
type BlobOperation =
    unsafe extern "system" fn(*mut c_void, *const c_char, *mut *mut SlangBlob) -> SlangResult;
pub(crate) type PathCallback = unsafe extern "C" fn(u32, *const c_char, *mut c_void);
type Enumerate = unsafe extern "system" fn(
    *mut c_void,
    *const c_char,
    Option<PathCallback>,
    *mut c_void,
) -> SlangResult;

#[repr(C)]
pub struct SlangFileSystemVTable {
    pub castable: SlangCastableVTable,
    pub load_file: BlobOperation,
}

#[repr(C)]
pub struct SlangFileSystemExtVTable {
    pub load: SlangFileSystemVTable,
    pub get_file_unique_identity: BlobOperation,
    pub calc_combined_path: unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const c_char,
        *const c_char,
        *mut *mut SlangBlob,
    ) -> SlangResult,
    pub get_path_type:
        unsafe extern "system" fn(*mut c_void, *const c_char, *mut u32) -> SlangResult,
    pub get_path: unsafe extern "system" fn(
        *mut c_void,
        i32,
        *const c_char,
        *mut *mut SlangBlob,
    ) -> SlangResult,
    pub clear_cache: unsafe extern "system" fn(*mut c_void),
    pub enumerate_path_contents: Enumerate,
    pub get_os_path_kind: unsafe extern "system" fn(*mut c_void) -> u8,
}

#[repr(C)]
pub struct SlangMutableFileSystemVTable {
    pub ext: SlangFileSystemExtVTable,
    pub save_file:
        unsafe extern "system" fn(*mut c_void, *const c_char, *const c_void, usize) -> SlangResult,
    pub save_file_blob:
        unsafe extern "system" fn(*mut c_void, *const c_char, *mut SlangBlob) -> SlangResult,
    pub remove: FileOperation,
    pub create_directory: FileOperation,
}

#[repr(C)]
pub struct SlangFileSystem {
    pub vtable: *const SlangFileSystemVTable,
}

unsafe impl SlangInterface for SlangFileSystem {
    const UUID: SlangUuid = SlangUuid::new(
        0x003a09fc,
        0x3a4d,
        0x4ba0,
        [0xad, 0x60, 0x1f, 0xd8, 0x63, 0xa9, 0x15, 0xab],
    );
}

#[repr(C)]
pub struct SlangFileSystemExt {
    pub vtable: *const SlangFileSystemExtVTable,
}

unsafe impl SlangInterface for SlangFileSystemExt {
    const UUID: SlangUuid = SlangUuid::new(
        0x5fb632d2,
        0x979d,
        0x4481,
        [0x9f, 0xee, 0x66, 0x3c, 0x3f, 0x14, 0x49, 0xe1],
    );
}

#[repr(C)]
pub struct SlangMutableFileSystem {
    pub vtable: *const SlangMutableFileSystemVTable,
}

unsafe impl SlangInterface for SlangMutableFileSystem {
    const UUID: SlangUuid = SlangUuid::new(
        0xa058675c,
        0x1d65,
        0x452a,
        [0x84, 0x58, 0xcc, 0xde, 0xd1, 0x42, 0x71, 0x05],
    );
}

pub(crate) fn calc_combined_path(
    kind: u32,
    from: &[u8],
    path: &[u8],
) -> Result<Vec<u8>, SlangResult> {
    let directory = match kind {
        0 => from,
        1 => io::path_parent(from),
        _ => return Err(INVALID_ARG),
    };
    Ok(io::simplify_path(&io::combine_path(directory, path)))
}

fn fix_path_delimiters(path: &[u8]) -> Cow<'_, [u8]> {
    if cfg!(windows) || !path.contains(&b'\\') {
        Cow::Borrowed(path)
    } else {
        let mut path = path.to_vec();
        for byte in &mut path {
            if *byte == b'\\' {
                *byte = b'/';
            }
        }
        Cow::Owned(path)
    }
}

fn os_file_system_path(kind: i32, path: &[u8]) -> Result<Vec<u8>, SlangResult> {
    match kind {
        0 => Ok(io::simplify_path(path)),
        1 => io::canonical_path(&fix_path_delimiters(path)),
        2 | 3 => Ok(io::canonical_path(&fix_path_delimiters(path))
            .unwrap_or_else(|_| io::simplify_path(path))),
        _ => Err(NOT_AVAILABLE),
    }
}

fn os_load_file(path: &[u8]) -> Result<ComPtr<SlangBlob>, SlangResult> {
    let path = fix_path_delimiters(path);
    if !io::file_exists(&path) {
        return Err(NOT_FOUND);
    }
    let mut allocation = ScopedAllocation::default();
    let status = io::read_all_bytes_terminated(&path, &mut allocation);
    if status < 0 {
        return Err(status);
    }
    Ok(unsafe { RawBlob::move_create(&mut allocation) })
}

// Both stable hashes in slang-stable-hash.h operate on platform char values.
pub(crate) fn stable_hash_code_64(contents: &[u8]) -> u64 {
    contents.iter().fold(0_u64, |hash, &byte| {
        hash.wrapping_mul(65_599)
            .wrapping_add((byte as c_char) as u64)
    })
}

fn calculate_file_identity(path: &[u8], contents: &[u8]) -> Vec<u8> {
    let hash = stable_hash_code_64(contents);
    let mut name = io::path_file_name(path).to_ascii_lowercase();
    name.push(b':');
    name.extend_from_slice(format!("{hash:016X}").as_bytes());
    name
}

#[repr(C)]
struct OsFileSystemObject {
    interface: SlangMutableFileSystem,
    style: Option<FileSystemStyle>,
}

// The OS and null singletons have immutable configuration and never free themselves.
unsafe impl Sync for OsFileSystemObject {}

impl OsFileSystemObject {
    const VTABLE: SlangMutableFileSystemVTable = SlangMutableFileSystemVTable {
        ext: SlangFileSystemExtVTable {
            load: SlangFileSystemVTable {
                castable: SlangCastableVTable {
                    unknown: SlangUnknownVTable {
                        query_interface: Self::query_interface,
                        add_ref: Self::constant_ref_count,
                        release: Self::constant_ref_count,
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

    const fn new(style: Option<FileSystemStyle>) -> Self {
        Self {
            interface: SlangMutableFileSystem {
                vtable: &Self::VTABLE,
            },
            style,
        }
    }

    unsafe fn check(this: *mut c_void, required: FileSystemStyle) -> SlangResult {
        match unsafe { (*this.cast::<Self>()).style } {
            None => NOT_AVAILABLE,
            Some(style) if style >= required => OK,
            Some(_) => NOT_IMPLEMENTED,
        }
    }

    unsafe extern "system" fn constant_ref_count(_: *mut c_void) -> u32 {
        1
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        let object = unsafe { Self::cast_as(this, uuid) };
        if object.is_null() {
            return NO_INTERFACE;
        }
        unsafe { out.write(object) };
        OK
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let style = unsafe { (*this.cast::<Self>()).style }.unwrap_or(FileSystemStyle::Mutable);
        if style.supports(unsafe { *uuid }) {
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
        let status = unsafe { Self::check(this, FileSystemStyle::Load) };
        if status < 0 {
            return status;
        }
        unsafe { write_blob(os_load_file(path_bytes(path)), out) }
    }

    unsafe extern "system" fn get_file_unique_identity(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        unsafe { Self::get_path(this, FileSystemPathKind::Canonical as i32, path, out) }
    }

    unsafe extern "system" fn calc_combined_path(
        this: *mut c_void,
        kind: u32,
        from: *const c_char,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Ext) };
        if status < 0 {
            return status;
        }
        let result = calc_combined_path(kind, unsafe { path_bytes(from) }, unsafe {
            path_bytes(path)
        });
        unsafe { write_blob(result.map(|bytes| StringBlob::create(&bytes)), out) }
    }

    unsafe extern "system" fn get_path_type(
        this: *mut c_void,
        path: *const c_char,
        out: *mut u32,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Ext) };
        if status < 0 {
            return status;
        }
        match io::path_type(&fix_path_delimiters(unsafe { path_bytes(path) })) {
            Ok(kind) => {
                unsafe { out.write(kind as u32) };
                OK
            }
            Err(status) => status,
        }
    }

    unsafe extern "system" fn get_path(
        this: *mut c_void,
        kind: i32,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Ext) };
        if status < 0 {
            return status;
        }
        let result = os_file_system_path(kind, unsafe { path_bytes(path) });
        unsafe { write_blob(result.map(|bytes| StringBlob::create(&bytes)), out) }
    }

    unsafe extern "system" fn clear_cache(_: *mut c_void) {}

    unsafe extern "system" fn enumerate_path_contents(
        this: *mut c_void,
        path: *const c_char,
        callback: Option<PathCallback>,
        data: *mut c_void,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Ext) };
        if status < 0 {
            return status;
        }
        let Some(callback) = callback else {
            return INVALID_ARG;
        };
        io::find_in_path(unsafe { path_bytes(path) }, None, |kind, name| {
            let kind = match kind {
                DirectoryEntryType::Directory => PathType::Directory,
                DirectoryEntryType::File => PathType::File,
                DirectoryEntryType::Unknown => return,
            };
            let name = CString::new(name).unwrap();
            unsafe { callback(kind as u32, name.as_ptr(), data) };
        });
        OK
    }

    unsafe extern "system" fn get_os_path_kind(this: *mut c_void) -> u8 {
        if unsafe { (*this.cast::<Self>()).style }.is_some() {
            OsPathKind::Direct as u8
        } else {
            OsPathKind::None as u8
        }
    }

    unsafe extern "system" fn save_file(
        this: *mut c_void,
        path: *const c_char,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Mutable) };
        if status < 0 {
            return status;
        }
        let bytes = if size == 0 {
            &[]
        } else if data.is_null() || size > isize::MAX as usize {
            return INVALID_ARG;
        } else {
            unsafe { slice::from_raw_parts(data.cast(), size) }
        };
        io::write_all_bytes(unsafe { path_bytes(path) }, bytes)
    }

    unsafe extern "system" fn save_file_blob(
        this: *mut c_void,
        path: *const c_char,
        data: *mut SlangBlob,
    ) -> SlangResult {
        if unsafe { (*this.cast::<Self>()).style }.is_none() {
            return NOT_AVAILABLE;
        }
        if data.is_null() {
            return INVALID_ARG;
        }
        let vtable = unsafe { &*(*data).vtable };
        let buffer = unsafe { (vtable.get_buffer_pointer)(data.cast()) };
        let size = unsafe { (vtable.get_buffer_size)(data.cast()) };
        unsafe { Self::save_file(this, path, buffer, size) }
    }

    unsafe extern "system" fn remove(this: *mut c_void, path: *const c_char) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Mutable) };
        if status < 0 {
            return status;
        }
        io::remove_path(unsafe { path_bytes(path) })
    }

    unsafe extern "system" fn create_directory(
        this: *mut c_void,
        path: *const c_char,
    ) -> SlangResult {
        let status = unsafe { Self::check(this, FileSystemStyle::Mutable) };
        if status < 0 {
            return status;
        }
        i32::from(io::create_directory(unsafe { path_bytes(path) }))
    }
}

pub(crate) unsafe fn path_bytes<'a>(path: *const c_char) -> &'a [u8] {
    if path.is_null() {
        b""
    } else {
        unsafe { CStr::from_ptr(path) }.to_bytes()
    }
}

pub(crate) unsafe fn write_blob(
    result: Result<ComPtr<SlangBlob>, SlangResult>,
    out: *mut *mut SlangBlob,
) -> SlangResult {
    match result {
        Ok(mut blob) => {
            unsafe { out.write(blob.detach()) };
            OK
        }
        Err(status) => status,
    }
}

pub struct OsFileSystem;

impl OsFileSystem {
    pub fn load_singleton() -> ComPtr<SlangFileSystem> {
        static INSTANCE: OsFileSystemObject = OsFileSystemObject::new(Some(FileSystemStyle::Load));
        unsafe {
            ComPtr::from_borrowed(
                ptr::from_ref(&INSTANCE)
                    .cast_mut()
                    .cast::<SlangMutableFileSystem>()
                    .cast(),
            )
        }
    }

    pub fn ext_singleton() -> ComPtr<SlangFileSystemExt> {
        static INSTANCE: OsFileSystemObject = OsFileSystemObject::new(Some(FileSystemStyle::Ext));
        unsafe {
            ComPtr::from_borrowed(
                ptr::from_ref(&INSTANCE)
                    .cast_mut()
                    .cast::<SlangMutableFileSystem>()
                    .cast(),
            )
        }
    }

    pub fn mutable_singleton() -> ComPtr<SlangMutableFileSystem> {
        static INSTANCE: OsFileSystemObject =
            OsFileSystemObject::new(Some(FileSystemStyle::Mutable));
        unsafe {
            ComPtr::from_borrowed(
                ptr::from_ref(&INSTANCE)
                    .cast_mut()
                    .cast::<SlangMutableFileSystem>(),
            )
        }
    }
}

impl IncludeFileSystem for OsFileSystem {
    fn combined_path(
        &self,
        from_type: PathType,
        from: &[u8],
        path: &[u8],
    ) -> Result<Option<Blob>, SlangResult> {
        let combined = calc_combined_path(
            from_type as u32,
            c_string_prefix(from),
            c_string_prefix(path),
        )?;
        Ok(Some(include_string_blob(combined)))
    }

    fn simplified_path(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        Ok(Some(include_string_blob(io::simplify_path(
            c_string_prefix(path),
        ))))
    }

    fn path_type(&self, path: &[u8]) -> Result<PathType, SlangResult> {
        io::path_type(&fix_path_delimiters(c_string_prefix(path)))
    }

    fn unique_identity(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        let canonical = io::canonical_path(&fix_path_delimiters(c_string_prefix(path)))?;
        Ok(Some(include_string_blob(canonical)))
    }

    fn load_file(&self, path: &[u8], out: &mut Option<Blob>) -> SlangResult {
        match os_load_file(c_string_prefix(path)) {
            Ok(blob) => {
                *out = Some(Arc::from(blob.buffer().unwrap_or_default()));
                OK
            }
            Err(status) => status,
        }
    }
}

fn include_string_blob(mut bytes: Vec<u8>) -> Blob {
    bytes.push(0);
    Arc::from(bytes)
}

pub struct NullFileSystem;

impl NullFileSystem {
    pub fn singleton() -> ComPtr<SlangMutableFileSystem> {
        static INSTANCE: OsFileSystemObject = OsFileSystemObject::new(None);
        unsafe {
            ComPtr::from_borrowed(
                ptr::from_ref(&INSTANCE)
                    .cast_mut()
                    .cast::<SlangMutableFileSystem>(),
            )
        }
    }
}

impl ComPtr<SlangFileSystem> {
    pub fn load_file(&self, path: &CStr) -> (SlangResult, ComPtr<SlangBlob>) {
        if self.is_null() {
            return (NOT_FOUND, ComPtr::default());
        }
        let mut blob = ComPtr::default();
        let file_system = self.get();
        let status = unsafe {
            ((*(*file_system).vtable).load_file)(
                file_system.cast(),
                path.as_ptr(),
                blob.write_ref(),
            )
        };
        (status, blob)
    }
}

impl ComPtr<SlangFileSystemExt> {
    pub fn get_file_unique_identity(&self, path: &CStr) -> (SlangResult, ComPtr<SlangBlob>) {
        if self.is_null() {
            return (NOT_FOUND, ComPtr::default());
        }
        let mut identity = ComPtr::default();
        let file_system = self.get();
        let status = unsafe {
            ((*(*file_system).vtable).get_file_unique_identity)(
                file_system.cast(),
                path.as_ptr(),
                identity.write_ref(),
            )
        };
        (status, identity)
    }

    pub fn get_path(
        &self,
        kind: FileSystemPathKind,
        path: &CStr,
    ) -> (SlangResult, ComPtr<SlangBlob>) {
        if self.is_null() {
            return (NOT_FOUND, ComPtr::default());
        }
        let mut result = ComPtr::default();
        let file_system = self.get();
        let status = unsafe {
            ((*(*file_system).vtable).get_path)(
                file_system.cast(),
                kind as i32,
                path.as_ptr(),
                result.write_ref(),
            )
        };
        (status, result)
    }

    pub fn get_path_type(&self, path: &CStr, out: &mut PathType) -> SlangResult {
        let mut raw = *out as u32;
        let status = self.get_raw_path_type(path, &mut raw);
        match raw {
            0 => *out = PathType::Directory,
            1 => *out = PathType::File,
            _ => {}
        }
        status
    }

    pub fn get_raw_path_type(&self, path: &CStr, out: &mut u32) -> SlangResult {
        if self.is_null() {
            return NOT_FOUND;
        }
        let file_system = self.get();
        unsafe { ((*(*file_system).vtable).get_path_type)(file_system.cast(), path.as_ptr(), out) }
    }

    pub fn os_path_kind(&self) -> OsPathKind {
        match self.raw_os_path_kind() {
            1 => OsPathKind::Direct,
            2 => OsPathKind::OperatingSystem,
            _ => OsPathKind::None,
        }
    }

    pub fn raw_os_path_kind(&self) -> u8 {
        if self.is_null() {
            return OsPathKind::None as u8;
        }
        let file_system = self.get();
        unsafe { ((*(*file_system).vtable).get_os_path_kind)(file_system.cast()) }
    }

    pub fn clear_cache(&self) {
        if self.is_null() {
            return;
        }
        let file_system = self.get();
        unsafe { ((*(*file_system).vtable).clear_cache)(file_system.cast()) };
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum CachePathStyle {
    Default,
    Simplifiable,
    FileSystemExt,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum UniqueIdentityMode {
    Default,
    Path,
    SimplifyPath,
    Hash,
    SimplifyPathAndHash,
    FileSystemExt,
}

impl UniqueIdentityMode {
    fn normalizes_path(self) -> bool {
        matches!(self, Self::SimplifyPath | Self::SimplifyPathAndHash)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum CompressedResult {
    #[default]
    Uninitialized,
    Ok,
    NotFound,
    CannotOpen,
    Fail,
    CountOf,
}

impl CompressedResult {
    pub fn from_result(status: SlangResult) -> Self {
        match status {
            0.. => Self::Ok,
            NOT_FOUND => Self::NotFound,
            crate::include_system::CANNOT_OPEN => Self::CannotOpen,
            _ => Self::Fail,
        }
    }

    pub fn to_result(self) -> SlangResult {
        match self {
            Self::Uninitialized => 0x8200_0002_u32 as i32,
            Self::Ok => OK,
            Self::NotFound => NOT_FOUND,
            Self::CannotOpen => crate::include_system::CANNOT_OPEN,
            Self::Fail => crate::include_system::FAIL,
            Self::CountOf => panic!("invalid compressed result"),
        }
    }
}

pub struct CachePathInfo {
    pub identity: Vec<u8>,
    inner: Mutex<CacheFileState>,
}

#[derive(Clone)]
pub struct CacheFileState {
    pub load_status: CompressedResult,
    pub type_status: CompressedResult,
    pub canonical_status: CompressedResult,
    pub kind: u32,
    pub blob: Arc<ComPtr<SlangBlob>>,
    pub canonical_path: Vec<u8>,
}

impl Default for CacheFileState {
    fn default() -> Self {
        Self {
            load_status: CompressedResult::Uninitialized,
            type_status: CompressedResult::Uninitialized,
            canonical_status: CompressedResult::Uninitialized,
            kind: PathType::File as u32,
            blob: Arc::new(ComPtr::default()),
            canonical_path: Vec::new(),
        }
    }
}

impl CachePathInfo {
    pub fn new(identity: Vec<u8>, state: CacheFileState) -> Self {
        Self {
            identity,
            inner: Mutex::new(state),
        }
    }

    pub fn snapshot(&self) -> CacheFileState {
        self.inner.lock().unwrap().clone()
    }

    fn load_file(
        &self,
        backing: &CacheBacking,
        path: &CStr,
    ) -> (SlangResult, Arc<ComPtr<SlangBlob>>) {
        {
            let state = self.inner.lock().unwrap();
            if state.load_status != CompressedResult::Uninitialized {
                return (state.load_status.to_result(), Arc::clone(&state.blob));
            }
        }
        let (status, blob) = backing.load.load_file(path);
        let mut state = self.inner.lock().unwrap();
        let previous = if state.load_status == CompressedResult::Uninitialized {
            state.load_status = CompressedResult::from_result(status);
            Some(std::mem::replace(&mut state.blob, Arc::new(blob)))
        } else {
            None
        };
        let result = (state.load_status.to_result(), Arc::clone(&state.blob));
        drop(state);
        drop(previous);
        result
    }

    fn path_type(&self, backing: &CacheBacking, path: &CStr) -> (SlangResult, u32) {
        let mut kind = {
            let state = self.inner.lock().unwrap();
            if state.type_status != CompressedResult::Uninitialized {
                return (state.type_status.to_result(), state.kind);
            }
            state.kind
        };
        let status = if backing.ext.is_null() {
            kind = PathType::File as u32;
            self.load_file(backing, path).0
        } else {
            backing.ext.get_raw_path_type(path, &mut kind)
        };
        let mut state = self.inner.lock().unwrap();
        if state.type_status == CompressedResult::Uninitialized {
            state.type_status = CompressedResult::from_result(status);
            state.kind = kind;
        }
        (state.type_status.to_result(), state.kind)
    }

    fn canonical_path(&self, backing: &CacheBacking, path: &CStr) -> Result<Vec<u8>, SlangResult> {
        {
            let state = self.inner.lock().unwrap();
            if state.canonical_status != CompressedResult::Uninitialized {
                return Ok(state.canonical_path.clone());
            }
        }
        if backing.ext.is_null() {
            return Err(NOT_IMPLEMENTED);
        }
        let (mut status, blob) = backing.ext.get_path(FileSystemPathKind::Canonical, path);
        let canonical = if status < 0 {
            None
        } else {
            let path = crate::string_util::get_string(blob.buffer());
            if path.is_empty() {
                status = crate::include_system::FAIL;
            }
            Some(path)
        };
        let mut state = self.inner.lock().unwrap();
        if state.canonical_status == CompressedResult::Uninitialized {
            state.canonical_status = CompressedResult::from_result(status);
            if let Some(canonical) = canonical {
                state.canonical_path = canonical;
            }
        }
        Ok(state.canonical_path.clone())
    }
}

/// The path and identity mappings stored by the compiler's repro format.
/// Multiple paths can refer to one entry, and failed path lookups are retained.
#[derive(Clone, Default)]
pub struct FileSystemCache {
    pub paths: indexmap::IndexMap<Vec<u8>, Option<Arc<CachePathInfo>>>,
    pub identities: indexmap::IndexMap<Vec<u8>, Arc<CachePathInfo>>,
}

impl FileSystemCache {
    fn add_identity(
        &mut self,
        identity: Vec<u8>,
        contents: &Arc<ComPtr<SlangBlob>>,
    ) -> Arc<CachePathInfo> {
        let info = self
            .identities
            .entry(identity.clone())
            .or_insert_with(|| Arc::new(CachePathInfo::new(identity, CacheFileState::default())));
        if !contents.is_null() {
            let mut state = info.inner.lock().unwrap();
            if state.blob.is_null() {
                state.blob = Arc::clone(contents);
                state.load_status = CompressedResult::Ok;
            }
        }
        info.clone()
    }
}

struct CacheBacking {
    load: ComPtr<SlangFileSystem>,
    ext: ComPtr<SlangFileSystemExt>,
    os_path_kind: u8,
    identity_mode: UniqueIdentityMode,
    path_style: CachePathStyle,
}

impl CacheBacking {
    fn new(
        load: ComPtr<SlangFileSystem>,
        identity_mode: UniqueIdentityMode,
        path_style: CachePathStyle,
    ) -> Self {
        let ext = load.query::<SlangFileSystemExt>().unwrap_or_default();
        let os_path_kind = ext.raw_os_path_kind();
        let identity_mode = match identity_mode {
            UniqueIdentityMode::Default | UniqueIdentityMode::FileSystemExt => {
                if ext.is_null() {
                    UniqueIdentityMode::SimplifyPathAndHash
                } else {
                    UniqueIdentityMode::FileSystemExt
                }
            }
            mode => mode,
        };
        let path_style = match path_style {
            CachePathStyle::Default if ext.is_null() => CachePathStyle::Simplifiable,
            CachePathStyle::Default => CachePathStyle::FileSystemExt,
            style => style,
        };
        Self {
            load,
            ext,
            os_path_kind,
            identity_mode,
            path_style,
        }
    }

    fn identity(&self, path: &CStr) -> Result<(Vec<u8>, ComPtr<SlangBlob>), SlangResult> {
        match self.identity_mode {
            UniqueIdentityMode::FileSystemExt => self.identity_from_ext(path),
            UniqueIdentityMode::Path => Ok((path.to_bytes().to_vec(), ComPtr::default())),
            UniqueIdentityMode::SimplifyPath => {
                let path = io::simplify_path(path.to_bytes());
                if io::has_relative_element(&path) {
                    Err(crate::include_system::FAIL)
                } else {
                    Ok((path, ComPtr::default()))
                }
            }
            UniqueIdentityMode::Hash | UniqueIdentityMode::SimplifyPathAndHash => {
                if self.load.is_null() {
                    return Err(NOT_FOUND);
                }
                let (status, blob) = self.load.load_file(path);
                if status < 0 || blob.is_null() {
                    if !self.ext.is_null() {
                        return self
                            .identity_from_ext(path)
                            .map(|(identity, _)| (identity, blob));
                    }
                    return Err(if status < 0 { status } else { NOT_FOUND });
                }
                let identity =
                    calculate_file_identity(path.to_bytes(), blob.buffer().unwrap_or_default());
                Ok((identity, blob))
            }
            UniqueIdentityMode::Default => {
                unreachable!("cache identity mode is resolved in CacheBacking::new")
            }
        }
    }

    fn identity_from_ext(&self, path: &CStr) -> Result<(Vec<u8>, ComPtr<SlangBlob>), SlangResult> {
        let (status, identity) = self.ext.get_file_unique_identity(path);
        if status < 0 {
            return Err(status);
        }
        let identity = crate::string_util::get_slice(identity.buffer())
            .unwrap_or_default()
            .to_vec();
        Ok((identity, ComPtr::default()))
    }
}

#[repr(C)]
pub struct CacheFileSystem {
    references: AtomicU32,
    interface: SlangFileSystemExt,
    inner: Mutex<CacheState>,
}

struct CacheState {
    backing: Arc<CacheBacking>,
    cache: FileSystemCache,
    generation: u64,
}

impl CacheFileSystem {
    pub const UUID: SlangUuid = SlangUuid::new(
        0x2f4d1d03,
        0xa0d1,
        0x434b,
        [0x87, 0x7a, 0x65, 0x05, 0xa4, 0xa0, 0x9a, 0x3b],
    );

    const VTABLE: SlangFileSystemExtVTable = SlangFileSystemExtVTable {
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
    };

    pub fn create(
        load: ComPtr<SlangFileSystem>,
        identity_mode: UniqueIdentityMode,
        path_style: CachePathStyle,
    ) -> ComPtr<SlangFileSystemExt> {
        let object = Box::into_raw(Box::new(Self {
            references: AtomicU32::new(1),
            interface: SlangFileSystemExt {
                vtable: &CACHE_FILE_SYSTEM_VTABLE,
            },
            inner: Mutex::new(CacheState {
                backing: Arc::new(CacheBacking::new(load, identity_mode, path_style)),
                cache: FileSystemCache::default(),
                generation: 0,
            }),
        }));
        unsafe { ComPtr::from_owned(ptr::addr_of_mut!((*object).interface)) }
    }

    pub fn set_inner_file_system(
        &self,
        load: ComPtr<SlangFileSystem>,
        identity_mode: UniqueIdentityMode,
        path_style: CachePathStyle,
    ) {
        let backing = Arc::new(CacheBacking::new(load, identity_mode, path_style));
        let previous = {
            let mut state = self.inner.lock().unwrap();
            state.generation = state.generation.wrapping_add(1);
            std::mem::replace(&mut state.backing, backing)
        };
        drop(previous);
    }

    pub fn unique_identity_mode(&self) -> UniqueIdentityMode {
        self.inner.lock().unwrap().backing.identity_mode
    }

    pub fn path_style(&self) -> CachePathStyle {
        self.inner.lock().unwrap().backing.path_style
    }

    pub fn snapshot(&self) -> FileSystemCache {
        self.inner.lock().unwrap().cache.clone()
    }

    pub fn replace_cache(&self, cache: FileSystemCache) {
        let previous = {
            let mut state = self.inner.lock().unwrap();
            state.generation = state.generation.wrapping_add(1);
            std::mem::replace(&mut state.cache, cache)
        };
        drop(previous);
    }

    fn backing(&self) -> Arc<CacheBacking> {
        Arc::clone(&self.inner.lock().unwrap().backing)
    }

    fn resolve(&self, path: &[u8]) -> (Arc<CacheBacking>, Option<Arc<CachePathInfo>>) {
        let (backing, generation) = {
            let state = self.inner.lock().unwrap();
            if let Some(info) = state.cache.paths.get(path) {
                return (Arc::clone(&state.backing), info.clone());
            }
            (Arc::clone(&state.backing), state.generation)
        };

        let mut normalized = Cow::Borrowed(path);
        let mut aliases = Vec::new();
        let mut cached = None;
        if backing.identity_mode.normalizes_path() {
            loop {
                let next = io::simplify_path(&normalized);
                if next == normalized.as_ref() {
                    break;
                }
                aliases.push(normalized);
                normalized = Cow::Owned(next);
                let state = self.inner.lock().unwrap();
                if state.generation == generation {
                    cached = state.cache.paths.get(normalized.as_ref()).cloned();
                }
                if cached.is_some() {
                    break;
                }
            }
        }
        let mut identity = if cached.is_none() {
            backing
                .identity(&c_path(&normalized))
                .ok()
                .map(|(name, blob)| (name, Arc::new(blob)))
        } else {
            None
        };

        let mut state = self.inner.lock().unwrap();
        if state.generation != generation {
            // A backing callback can clear or replace the cache. Finish
            // this lookup without publishing it into the new cache state.
            drop(state);
            let info = cached.unwrap_or_else(|| {
                identity.take().map(|(identity, blob)| {
                    let mut fields = CacheFileState::default();
                    if !blob.is_null() {
                        fields.blob = blob;
                        fields.load_status = CompressedResult::Ok;
                    }
                    Arc::new(CachePathInfo::new(identity, fields))
                })
            });
            return (backing, info);
        }
        let mut produced_blob = None;
        let info = if let Some(info) = state.cache.paths.get(normalized.as_ref()) {
            info.clone()
        } else if let Some(info) = cached {
            info
        } else {
            identity.take().map(|(identity, contents)| {
                let info = state.cache.add_identity(identity, &contents);
                produced_blob = Some(contents);
                info
            })
        };
        state
            .cache
            .paths
            .insert(normalized.into_owned(), info.clone());
        for alias in aliases.into_iter().rev() {
            state
                .cache
                .paths
                .entry(alias.into_owned())
                .or_insert_with(|| info.clone());
        }
        drop(state);
        drop(produced_blob);
        (backing, info)
    }

    fn canonical_path(&self, path: &CStr) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let (backing, info) = self.resolve(path.to_bytes());
        let path = info.ok_or(NOT_FOUND)?.canonical_path(&backing, path)?;
        if path.is_empty() {
            Ok(ComPtr::default())
        } else {
            Ok(StringBlob::create(&path))
        }
    }

    unsafe fn owner(this: *mut c_void) -> *mut Self {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, interface)).cast() }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if !FileSystemStyle::Ext.supports(unsafe { *uuid }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            out.write(this);
        }
        OK
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let uuid = unsafe { *uuid };
        if FileSystemStyle::Ext.supports(uuid) {
            this
        } else if uuid == Self::UUID {
            unsafe { Self::owner(this).cast() }
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let owner = unsafe { Self::owner(this) };
        unsafe { (*owner).references.fetch_add(1, Ordering::SeqCst) }.wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let owner = unsafe { Self::owner(this) };
        let count = unsafe { (*owner).references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(owner)) };
        }
        count
    }

    unsafe extern "system" fn load_file(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        unsafe { out.write(ptr::null_mut()) };
        let owner = unsafe { &*Self::owner(this) };
        let path = unsafe { path_bytes(path) };
        let (backing, info) = owner.resolve(path);
        let Some(info) = info else {
            return crate::include_system::FAIL;
        };
        let (status, blob) = info.load_file(&backing, &c_path(path));
        unsafe { out.write(blob.as_ref().clone().detach()) };
        status
    }

    unsafe extern "system" fn get_file_unique_identity(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        unsafe { out.write(ptr::null_mut()) };
        let owner = unsafe { &*Self::owner(this) };
        let (_, info) = owner.resolve(unsafe { path_bytes(path) });
        let Some(info) = info.filter(|item| !item.identity.is_empty()) else {
            return NOT_FOUND;
        };
        unsafe { out.write(StringBlob::create(&info.identity).detach()) };
        OK
    }

    unsafe extern "system" fn calc_combined_path(
        this: *mut c_void,
        kind: u32,
        from: *const c_char,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let backing = unsafe { &*Self::owner(this) }.backing();
        if backing.path_style == CachePathStyle::FileSystemExt {
            let ext = backing.ext.get();
            if ext.is_null() {
                return NOT_IMPLEMENTED;
            }
            return unsafe {
                ((*(*ext).vtable).calc_combined_path)(ext.cast(), kind, from, path, out)
            };
        }
        let result = calc_combined_path(kind, unsafe { path_bytes(from) }, unsafe {
            path_bytes(path)
        });
        unsafe { write_blob(result.map(|bytes| StringBlob::create(&bytes)), out) }
    }

    unsafe extern "system" fn get_path_type(
        this: *mut c_void,
        path: *const c_char,
        out: *mut u32,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let path = unsafe { path_bytes(path) };
        let (backing, info) = owner.resolve(path);
        let Some(info) = info else {
            return NOT_FOUND;
        };
        let (status, kind) = info.path_type(&backing, &c_path(path));
        unsafe { out.write(kind) };
        status
    }

    unsafe extern "system" fn get_path(
        this: *mut c_void,
        kind: i32,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let backing = owner.backing();
        let ext = backing.ext.get();
        let path_bytes = unsafe { path_bytes(path) };
        match kind {
            0 if backing.path_style == CachePathStyle::FileSystemExt => {
                if ext.is_null() {
                    NOT_IMPLEMENTED
                } else {
                    unsafe { ((*(*ext).vtable).get_path)(ext.cast(), kind, path, out) }
                }
            }
            0 => unsafe {
                out.write(StringBlob::create(&io::simplify_path(path_bytes)).detach());
                OK
            },
            1 => unsafe {
                out.write(ptr::null_mut());
                write_blob(owner.canonical_path(&c_path(path_bytes)), out)
            },
            _ if !ext.is_null() => unsafe {
                ((*(*ext).vtable).get_path)(ext.cast(), kind, path, out)
            },
            _ => unsafe {
                out.write(ptr::null_mut());
                if let Ok(mut result) = owner.canonical_path(&c_path(path_bytes)) {
                    out.write(result.detach());
                } else {
                    out.write(StringBlob::create(&io::simplify_path(path_bytes)).detach());
                }
                OK
            },
        }
    }

    unsafe extern "system" fn clear_cache(this: *mut c_void) {
        let owner = unsafe { &*Self::owner(this) };
        owner.replace_cache(FileSystemCache::default());
        let backing = owner.backing();
        if !backing.ext.is_null() {
            backing.ext.clear_cache();
        }
    }

    unsafe extern "system" fn enumerate_path_contents(
        this: *mut c_void,
        path: *const c_char,
        callback: Option<PathCallback>,
        data: *mut c_void,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let (backing, cache) = {
            let state = owner.inner.lock().unwrap();
            let backing = Arc::clone(&state.backing);
            let cache = (backing.ext.is_null() && backing.identity_mode.normalizes_path())
                .then(|| state.cache.clone());
            (backing, cache)
        };
        if !backing.ext.is_null() {
            let ext = backing.ext.get();
            return unsafe {
                ((*(*ext).vtable).enumerate_path_contents)(ext.cast(), path, callback, data)
            };
        }
        let Some(cache) = cache else {
            return NOT_IMPLEMENTED;
        };
        let Some(callback) = callback else {
            return INVALID_ARG;
        };
        let mut simplified = io::simplify_path(unsafe { path_bytes(path) });
        if simplified == b"." {
            simplified.clear();
        }
        for (path, info) in cache.paths {
            if path.is_empty() {
                continue;
            }
            let Some(suffix) = path.strip_prefix(&simplified[..]) else {
                continue;
            };
            let suffix = suffix.strip_prefix(b"/").unwrap_or(suffix);
            let Some(info) = info.filter(|_| !io::has_path(suffix)) else {
                continue;
            };
            let (status, kind) = info.path_type(&backing, &c_path(&path));
            if status >= 0 {
                unsafe { callback(kind, c_path(suffix).as_ptr(), data) };
            }
        }
        OK
    }

    unsafe extern "system" fn get_os_path_kind(this: *mut c_void) -> u8 {
        unsafe { &*Self::owner(this) }.backing().os_path_kind
    }
}

static CACHE_FILE_SYSTEM_VTABLE: SlangFileSystemExtVTable = CacheFileSystem::VTABLE;

impl ComPtr<SlangFileSystemExt> {
    pub fn cache_file_system(&self) -> Option<&CacheFileSystem> {
        let interface = self.get();
        if interface.is_null()
            || unsafe { (*interface).vtable } != &raw const CACHE_FILE_SYSTEM_VTABLE
        {
            None
        } else {
            Some(unsafe { &*CacheFileSystem::owner(interface.cast()) })
        }
    }
}

fn c_path(path: &[u8]) -> CString {
    CString::new(c_string_prefix(path)).unwrap()
}

#[repr(C)]
pub struct RelativeFileSystem {
    references: AtomicU32,
    interface: SlangMutableFileSystem,
    style: FileSystemStyle,
    strip_path: bool,
    file_system: ComPtr<SlangFileSystem>,
    relative_path: CString,
    os_path_kind: u8,
}

impl RelativeFileSystem {
    const VTABLE: SlangMutableFileSystemVTable = SlangMutableFileSystemVTable {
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

    pub fn create(
        file_system: &ComPtr<SlangFileSystem>,
        relative_path: &[u8],
        strip_path: bool,
    ) -> ComPtr<SlangFileSystem> {
        assert!(!file_system.is_null());
        let (style, load) = if let Ok(mut mutable) = file_system.query::<SlangMutableFileSystem>() {
            let load = unsafe { ComPtr::from_owned(mutable.detach().cast()) };
            (FileSystemStyle::Mutable, load)
        } else if let Ok(mut ext) = file_system.query::<SlangFileSystemExt>() {
            let load = unsafe { ComPtr::from_owned(ext.detach().cast()) };
            (FileSystemStyle::Ext, load)
        } else {
            (FileSystemStyle::Load, file_system.clone())
        };
        let os_path_kind = match file_system.query::<SlangFileSystemExt>() {
            Ok(ext) if !ext.is_null() => {
                let kind = ext.raw_os_path_kind();
                if kind == OsPathKind::Direct as u8 && !relative_path.is_empty() {
                    OsPathKind::OperatingSystem as u8
                } else {
                    kind
                }
            }
            _ => OsPathKind::None as u8,
        };

        let object = Box::into_raw(Box::new(Self {
            references: AtomicU32::new(1),
            interface: SlangMutableFileSystem {
                vtable: &Self::VTABLE,
            },
            style,
            strip_path,
            file_system: load,
            relative_path: c_path(relative_path),
            os_path_kind,
        }));
        unsafe { ComPtr::from_owned(ptr::addr_of_mut!((*object).interface).cast()) }
    }

    fn ext(&self) -> Result<*mut SlangFileSystemExt, SlangResult> {
        if self.style >= FileSystemStyle::Ext {
            Ok(self.file_system.get().cast())
        } else {
            Err(NOT_IMPLEMENTED)
        }
    }

    fn mutable(&self) -> Result<*mut SlangMutableFileSystem, SlangResult> {
        if self.style == FileSystemStyle::Mutable {
            Ok(self.file_system.get().cast())
        } else {
            Err(NOT_IMPLEMENTED)
        }
    }

    fn canonical_path(&self, path: &[u8]) -> Result<Vec<u8>, SlangResult> {
        if self.strip_path {
            return Ok(io::path_file_name(path).to_vec());
        }
        let mut out = Vec::new();
        let status =
            io::simplify_path_into(path, io::SimplifyStyle::AbsoluteOnlyAndNoRoot, &mut out);
        if status < 0 { Err(status) } else { Ok(out) }
    }

    fn fixed_path(&self, path: &[u8]) -> Result<CString, SlangResult> {
        let canonical = self.canonical_path(path)?;
        if let Ok(ext) = self.ext() {
            let canonical = c_path(&canonical);
            let mut combined = ComPtr::<SlangBlob>::default();
            let status = unsafe {
                ((*(*ext).vtable).calc_combined_path)(
                    ext.cast(),
                    PathType::Directory as u32,
                    self.relative_path.as_ptr(),
                    canonical.as_ptr(),
                    combined.write_ref(),
                )
            };
            if status < 0 {
                return Err(status);
            }
            return Ok(c_path(
                crate::string_util::get_slice(combined.buffer()).unwrap_or_default(),
            ));
        }
        calc_combined_path(
            PathType::Directory as u32,
            self.relative_path.to_bytes(),
            &canonical,
        )
        .map(|path| c_path(&path))
    }

    unsafe fn owner(this: *mut c_void) -> *mut Self {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, interface)).cast() }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if unsafe { Self::cast_as(this, uuid) }.is_null() {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            out.write(this);
        }
        OK
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let owner = unsafe { &*Self::owner(this) };
        if owner.style.supports(unsafe { *uuid }) {
            this
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let owner = unsafe { Self::owner(this) };
        unsafe { (*owner).references.fetch_add(1, Ordering::SeqCst) }.wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let owner = unsafe { Self::owner(this) };
        let count = unsafe { (*owner).references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(owner)) };
        }
        count
    }

    unsafe extern "system" fn load_file(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let fixed = match owner.fixed_path(unsafe { path_bytes(path) }) {
            Ok(path) => path,
            Err(status) => return status,
        };
        let load = owner.file_system.get();
        unsafe { ((*(*load).vtable).load_file)(load.cast(), fixed.as_ptr(), out) }
    }

    unsafe extern "system" fn get_file_unique_identity(
        this: *mut c_void,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let ext = owner.ext()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe {
                ((*(*ext).vtable).get_file_unique_identity)(ext.cast(), fixed.as_ptr(), out)
            })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn calc_combined_path(
        this: *mut c_void,
        kind: u32,
        from: *const c_char,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let ext = owner.ext()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(from) })?;
            Ok(unsafe {
                ((*(*ext).vtable).calc_combined_path)(ext.cast(), kind, fixed.as_ptr(), path, out)
            })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn get_path_type(
        this: *mut c_void,
        path: *const c_char,
        out: *mut u32,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let ext = owner.ext()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe { ((*(*ext).vtable).get_path_type)(ext.cast(), fixed.as_ptr(), out) })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn get_path(
        this: *mut c_void,
        kind: i32,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let ext = match owner.ext() {
            Ok(ext) => ext,
            Err(status) => return status,
        };
        let kind = if kind == FileSystemPathKind::Display as i32 {
            if unsafe { ((*(*ext).vtable).get_os_path_kind)(ext.cast()) } == OsPathKind::None as u8
            {
                FileSystemPathKind::Simplified as i32
            } else {
                FileSystemPathKind::OperatingSystem as i32
            }
        } else {
            kind
        };
        match kind {
            0 => unsafe { ((*(*ext).vtable).get_path)(ext.cast(), kind, path, out) },
            1 => unsafe {
                write_blob(
                    owner
                        .canonical_path(path_bytes(path))
                        .map(|mut path| StringBlob::move_create(&mut path)),
                    out,
                )
            },
            3 => match owner.fixed_path(unsafe { path_bytes(path) }) {
                Ok(fixed) => unsafe {
                    ((*(*ext).vtable).get_path)(ext.cast(), kind, fixed.as_ptr(), out)
                },
                Err(status) => status,
            },
            _ => crate::include_system::FAIL,
        }
    }

    unsafe extern "system" fn clear_cache(this: *mut c_void) {
        let owner = unsafe { &*Self::owner(this) };
        if let Ok(ext) = owner.ext() {
            unsafe { ((*(*ext).vtable).clear_cache)(ext.cast()) };
        }
    }

    unsafe extern "system" fn enumerate_path_contents(
        this: *mut c_void,
        path: *const c_char,
        callback: Option<PathCallback>,
        data: *mut c_void,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let ext = owner.ext()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe {
                ((*(*ext).vtable).enumerate_path_contents)(
                    ext.cast(),
                    fixed.as_ptr(),
                    callback,
                    data,
                )
            })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn get_os_path_kind(this: *mut c_void) -> u8 {
        unsafe { (*Self::owner(this)).os_path_kind }
    }

    unsafe extern "system" fn save_file(
        this: *mut c_void,
        path: *const c_char,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let mutable = owner.mutable()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe {
                ((*(*mutable).vtable).save_file)(mutable.cast(), fixed.as_ptr(), data, size)
            })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn save_file_blob(
        this: *mut c_void,
        path: *const c_char,
        blob: *mut SlangBlob,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let mutable = owner.mutable()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe {
                ((*(*mutable).vtable).save_file_blob)(mutable.cast(), fixed.as_ptr(), blob)
            })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn remove(this: *mut c_void, path: *const c_char) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let mutable = owner.mutable()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe { ((*(*mutable).vtable).remove)(mutable.cast(), fixed.as_ptr()) })
        })();
        result.unwrap_or_else(|status| status)
    }

    unsafe extern "system" fn create_directory(
        this: *mut c_void,
        path: *const c_char,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner(this) };
        let result = (|| {
            let mutable = owner.mutable()?;
            let fixed = owner.fixed_path(unsafe { path_bytes(path) })?;
            Ok(unsafe { ((*(*mutable).vtable).create_directory)(mutable.cast(), fixed.as_ptr()) })
        })();
        result.unwrap_or_else(|status| status)
    }
}
