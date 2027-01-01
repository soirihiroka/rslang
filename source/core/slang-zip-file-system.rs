// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-zip-file-system.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    mem::{MaybeUninit, offset_of},
    ptr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{
    archive_file_system::{
        ArchiveFileSystem, ArchiveFileSystemVTable, is_archive_file_uncompressed_size_in_bounds,
    },
    blob::{
        INVALID_ARG, OUT_OF_MEMORY, RawBlob, ScopeBlob, ScopedAllocation, SlangBlob, StringBlob,
        UnownedRawBlob,
    },
    castable::{
        BoxValue, BoxValueType, ComPtr, NO_INTERFACE, SlangCastableVTable, SlangInterface,
        SlangUnknown, SlangUnknownVTable, SlangUuid,
    },
    file_system::{
        FileSystemPathKind, FileSystemStyle, OsPathKind, PathCallback, SlangFileSystemExtVTable,
        SlangFileSystemVTable, SlangMutableFileSystem, SlangMutableFileSystemVTable,
        calc_combined_path, path_bytes, write_blob,
    },
    implicit_directory_collector::{ImplicitDirectoryCollector, State},
    include_system::{FAIL, NOT_FOUND, OK, PathType, SlangResult},
    io::simplify_path,
    lz4_compression_system::{CompressionStyle, CompressionStyleType},
    memory_file_system::MemoryState,
    platform::NOT_AVAILABLE,
    string_slice_index_map::StringSliceIndexMap,
    uint_set::UIntSet,
};

const BEST_SPEED: c_uint = 1;
const BEST_COMPRESSION: c_uint = 9;
const UBER_COMPRESSION: c_uint = 10;
const DEFAULT_LEVEL: c_uint = 6;
const WRITE_ALLOW_READING: c_uint = 0x8000;

type Alloc = unsafe extern "C" fn(*mut c_void, usize, usize) -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void, *mut c_void);
type Realloc = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> *mut c_void;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> usize;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> usize;
type Keepalive = unsafe extern "C" fn(*mut c_void) -> c_int;

// miniz stores a pointer to this archive in its I/O callback context.
#[repr(C)]
struct MzZipArchive {
    archive_size: u64,
    central_directory_file_offset: u64,
    total_files: u32,
    zip_mode: c_int,
    zip_type: c_int,
    last_error: c_int,
    file_offset_alignment: u64,
    allocate: Option<Alloc>,
    free: Option<Free>,
    reallocate: Option<Realloc>,
    allocator_context: *mut c_void,
    read: Option<Read>,
    write: Option<Write>,
    keepalive: Option<Keepalive>,
    io_context: *mut c_void,
    state: *mut c_void,
}

#[repr(C)]
struct MzFileStat {
    file_index: u32,
    central_directory_offset: u64,
    version_made_by: u16,
    version_needed: u16,
    bit_flag: u16,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    internal_attributes: u16,
    external_attributes: u32,
    local_header_offset: u64,
    comment_size: u32,
    is_directory: c_int,
    is_encrypted: c_int,
    is_supported: c_int,
    filename: [c_char; 512],
    comment: [c_char; 512],
    #[cfg(windows)]
    time: i64,
    #[cfg(not(windows))]
    time: libc::time_t,
}

impl MzFileStat {
    fn filename(&self) -> &CStr {
        // miniz always terminates the filename field, including truncated names.
        unsafe { CStr::from_ptr(self.filename.as_ptr()) }
    }

    fn path_type(&self) -> PathType {
        if self.is_directory != 0 {
            PathType::Directory
        } else {
            PathType::File
        }
    }
}

unsafe extern "C" {
    fn mz_zip_zero_struct(archive: *mut MzZipArchive);
    fn mz_zip_end(archive: *mut MzZipArchive) -> c_int;
    fn mz_zip_reader_init(archive: *mut MzZipArchive, size: u64, flags: c_uint) -> c_int;
    fn mz_zip_reader_init_mem(
        archive: *mut MzZipArchive,
        buffer: *const c_void,
        size: usize,
        flags: c_uint,
    ) -> c_int;
    fn mz_zip_reader_get_num_files(archive: *mut MzZipArchive) -> c_uint;
    fn mz_zip_reader_file_stat(
        archive: *mut MzZipArchive,
        index: c_uint,
        stat: *mut MzFileStat,
    ) -> c_int;
    fn mz_zip_reader_extract_to_mem(
        archive: *mut MzZipArchive,
        index: c_uint,
        out: *mut c_void,
        size: usize,
        flags: c_uint,
    ) -> c_int;
    fn mz_zip_writer_init_heap_v2(
        archive: *mut MzZipArchive,
        reserve: usize,
        initial: usize,
        flags: c_uint,
    ) -> c_int;
    fn mz_zip_writer_init_from_reader(archive: *mut MzZipArchive, filename: *const c_char)
    -> c_int;
    fn mz_zip_writer_add_from_zip_reader(
        writer: *mut MzZipArchive,
        reader: *mut MzZipArchive,
        index: c_uint,
    ) -> c_int;
    fn mz_zip_writer_add_mem(
        archive: *mut MzZipArchive,
        name: *const c_char,
        buffer: *const c_void,
        size: usize,
        level: c_uint,
    ) -> c_int;
    fn mz_zip_writer_finalize_heap_archive(
        archive: *mut MzZipArchive,
        buffer: *mut *mut c_void,
        size: *mut usize,
    ) -> c_int;
}

unsafe extern "C" fn allocate(_: *mut c_void, items: usize, size: usize) -> *mut c_void {
    items
        .checked_mul(size)
        .map_or(ptr::null_mut(), |bytes| unsafe { libc::malloc(bytes) })
}

unsafe extern "C" fn reallocate(
    _: *mut c_void,
    address: *mut c_void,
    items: usize,
    size: usize,
) -> *mut c_void {
    items
        .checked_mul(size)
        .map_or(ptr::null_mut(), |bytes| unsafe {
            libc::realloc(address, bytes)
        })
}

unsafe extern "C" fn deallocate(_: *mut c_void, address: *mut c_void) {
    unsafe { libc::free(address) };
}

struct ArchiveBytes(ScopedAllocation);

// The allocation is read-only while shared. Transferring it to a writer
// requires exclusive ownership and removes it from the reader's backing.
unsafe impl Send for ArchiveBytes {}
unsafe impl Sync for ArchiveBytes {}

struct KeepArchiveBytes {
    _backing: Arc<ArchiveBytes>,
}

impl BoxValueType for KeepArchiveBytes {
    const UUID: SlangUuid = SlangUuid::new(
        0xef01dd26,
        0x7210,
        0x4b8b,
        [0x8d, 0x0e, 0x35, 0xf9, 0xa9, 0x0d, 0x75, 0x9b],
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    None,
    Read,
    ReadWrite,
}

struct MinizArchive {
    raw: *mut MzZipArchive,
    backing: Option<Arc<ArchiveBytes>>,
}

impl MinizArchive {
    fn new() -> Self {
        // Retain the raw address used by miniz's self-referential I/O context.
        // Never reborrow the active C archive through a Rust reference.
        let raw = Box::into_raw(Box::<MzZipArchive>::new_uninit()).cast::<MzZipArchive>();
        unsafe {
            mz_zip_zero_struct(raw);
            ptr::addr_of_mut!((*raw).allocate).write(Some(allocate));
            ptr::addr_of_mut!((*raw).reallocate).write(Some(reallocate));
            ptr::addr_of_mut!((*raw).free).write(Some(deallocate));
        }
        Self { raw, backing: None }
    }

    fn reader(allocation: ScopedAllocation) -> Result<Self, SlangResult> {
        let mut archive = Self::new();
        let status = unsafe {
            mz_zip_reader_init_mem(
                archive.raw,
                allocation.data().cast(),
                allocation.size_in_bytes(),
                0,
            )
        };
        if status == 0 {
            return Err(FAIL);
        }
        archive.backing = Some(Arc::new(ArchiveBytes(allocation)));
        Ok(archive)
    }

    fn writer() -> Result<Self, SlangResult> {
        let archive = Self::new();
        // This flag installs the same memory read callback Slang recovers
        // by opening an empty finalized ZIP as a reader.
        if unsafe { mz_zip_writer_init_heap_v2(archive.raw, 0, 0, WRITE_ALLOW_READING) } == 0 {
            return Err(FAIL);
        }
        Ok(archive)
    }

    fn begin_writing(&mut self) -> Result<(), SlangResult> {
        let Some(backing) = &mut self.backing else {
            return Err(FAIL);
        };
        if Arc::get_mut(backing).is_none() {
            let copy = copy_archive_bytes(backing.0.data().cast(), backing.0.size_in_bytes())?;
            let mut replacement = Self::reader(copy)?;
            replacement.begin_writing()?;
            *self = replacement;
            return Ok(());
        }

        if unsafe { mz_zip_writer_init_from_reader(self.raw, ptr::null()) } == 0 {
            return Err(FAIL);
        }
        // miniz now owns this standard-allocator memory.
        Arc::get_mut(backing).unwrap().0.detach();
        self.backing = None;
        Ok(())
    }

    fn size(&mut self) -> c_uint {
        unsafe { mz_zip_reader_get_num_files(self.raw) }
    }

    fn stat(&mut self, index: c_uint) -> Option<MzFileStat> {
        // Zero the unused fields and trailing portions of the arrays as well.
        let mut stat = MaybeUninit::<MzFileStat>::zeroed();
        (unsafe { mz_zip_reader_file_stat(self.raw, index, stat.as_mut_ptr()) } != 0)
            .then(|| unsafe { stat.assume_init() })
    }

    fn finish_writing(&mut self) -> Result<ScopedAllocation, SlangResult> {
        let mut data = ptr::null_mut();
        let mut size = 0;
        if unsafe { mz_zip_writer_finalize_heap_archive(self.raw, &mut data, &mut size) } == 0 {
            return Err(FAIL);
        }
        let mut allocation = ScopedAllocation::default();
        // The archive uses Slang's standard allocator callbacks.
        unsafe { allocation.attach(data.cast(), size) };
        Ok(allocation)
    }
}

impl Drop for MinizArchive {
    fn drop(&mut self) {
        unsafe {
            mz_zip_end(self.raw);
            drop(Box::from_raw(self.raw));
        }
    }
}

fn copy_archive_bytes(data: *const c_void, size: usize) -> Result<ScopedAllocation, SlangResult> {
    if data.is_null() && size != 0 {
        return Err(INVALID_ARG);
    }
    if size == 0 || size > isize::MAX as usize {
        return Err(OUT_OF_MEMORY);
    }
    let mut allocation = ScopedAllocation::default();
    let destination = allocation.allocate(size);
    if destination.is_null() {
        return Err(OUT_OF_MEMORY);
    }
    unsafe { ptr::copy_nonoverlapping(data.cast(), destination, size) };
    Ok(allocation)
}

struct ZipState {
    mode: Mode,
    archive: MinizArchive,
    paths: StringSliceIndexMap<c_uint>,
    removed: UIntSet,
    level: c_uint,
}

impl ZipState {
    fn new() -> Self {
        Self {
            mode: Mode::None,
            archive: MinizArchive::new(),
            paths: StringSliceIndexMap::new(),
            removed: UIntSet::default(),
            level: BEST_COMPRESSION,
        }
    }

    fn rebuild_paths(&mut self) {
        self.paths.clear();
        self.removed.resize(0);
        for index in 0..self.archive.size() {
            if let Some(stat) = self.archive.stat(index) {
                let path = trim_archive_path(stat.filename().to_bytes());
                self.paths.add(path, index);
            }
        }
    }

    fn active_index(&self, canonical: &[u8]) -> Result<c_uint, SlangResult> {
        self.paths
            .get(canonical)
            .copied()
            .filter(|&index| !self.removed.contains(index as usize))
            .ok_or(NOT_FOUND)
    }

    fn copy_live_entries(&mut self) -> Result<MinizArchive, SlangResult> {
        let writer = MinizArchive::writer()?;
        for index in 0..self.archive.size() {
            if !self.removed.contains(index as usize)
                && unsafe { mz_zip_writer_add_from_zip_reader(writer.raw, self.archive.raw, index) }
                    == 0
            {
                return Err(FAIL);
            }
        }
        Ok(writer)
    }

    fn require_mode(&mut self, mode: Mode) -> Result<(), SlangResult> {
        if self.mode == mode {
            return Ok(());
        }
        match (self.mode, mode) {
            (_, Mode::None) => self.archive = MinizArchive::new(),
            (Mode::None, Mode::Read) => {
                // This is Slang's empty state before a writer is ever opened.
                unsafe { mz_zip_reader_init(self.archive.raw, 0, 0) };
            }
            (Mode::None, Mode::ReadWrite) => self.archive = MinizArchive::writer()?,
            (Mode::Read, Mode::ReadWrite) => {
                if self.removed.is_empty() {
                    self.archive.begin_writing()?;
                } else {
                    self.archive = self.copy_live_entries()?;
                }
            }
            (Mode::ReadWrite, Mode::Read) => {
                let bytes = if self.removed.is_empty() {
                    self.archive.finish_writing()?
                } else {
                    self.copy_live_entries()?.finish_writing()?
                };
                match MinizArchive::reader(bytes) {
                    Ok(archive) => self.archive = archive,
                    Err(status) => {
                        self.archive = MinizArchive::new();
                        self.mode = Mode::None;
                        self.rebuild_paths();
                        return Err(status);
                    }
                }
            }
            _ => unreachable!(),
        }
        self.mode = mode;
        self.rebuild_paths();
        Ok(())
    }

    fn collect_paths(
        &mut self,
        collector: &mut ImplicitDirectoryCollector,
        until: State,
    ) -> Result<(), SlangResult> {
        if self.mode == Mode::None {
            return Err(NOT_FOUND);
        }
        for index in 0..self.archive.size() {
            if !self.removed.contains(index as usize) {
                if let Some(stat) = self.archive.stat(index) {
                    collector.add_path(stat.path_type(), stat.filename().to_bytes());
                    if until != State::None && collector.has_state(until) {
                        return Ok(());
                    }
                }
            }
        }
        if collector.directory_exists() {
            Ok(())
        } else {
            Err(NOT_FOUND)
        }
    }

    fn read_file(&mut self, path: &[u8]) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let canonical = MemoryState::canonical(path)?;
        let index = self.active_index(&canonical)?;
        let stat = self
            .archive
            .stat(index)
            .filter(|stat| stat.path_type() == PathType::File)
            .ok_or(NOT_FOUND)?;
        if !is_archive_file_uncompressed_size_in_bounds(stat.uncompressed_size)
            || stat.uncompressed_size > isize::MAX as u64
        {
            return Err(OUT_OF_MEMORY);
        }
        // A zero-byte compressed record is returned as successful by miniz
        // without writing anything. A stored entry must also agree on size.
        if (stat.compressed_size == 0 || stat.method == 0)
            && stat.compressed_size != stat.uncompressed_size
        {
            return Err(FAIL);
        }
        let size = stat.uncompressed_size as usize;
        let mut allocation = ScopedAllocation::default();
        let storage = allocation.allocate_terminated(size);
        if storage.is_null() {
            return Err(OUT_OF_MEMORY);
        }
        let result = unsafe {
            mz_zip_reader_extract_to_mem(self.archive.raw, index, storage.cast(), size, 0)
        };
        if result == 0 {
            return Err(FAIL);
        }
        Ok(unsafe { RawBlob::move_create(&mut allocation) })
    }

    fn path_type(&mut self, path: &[u8]) -> Result<PathType, SlangResult> {
        if self.mode == Mode::None {
            return Err(NOT_FOUND);
        }
        let canonical = MemoryState::canonical(path)?;
        if let Ok(index) = self.active_index(&canonical) {
            return self
                .archive
                .stat(index)
                .map(|stat| stat.path_type())
                .ok_or(FAIL);
        }
        let mut collector = ImplicitDirectoryCollector::new(&canonical, false);
        self.collect_paths(&mut collector, State::DirectoryExists)?;
        Ok(PathType::Directory)
    }

    fn get_path(&mut self, kind: i32, path: &[u8]) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let bytes = match kind {
            kind if kind == FileSystemPathKind::Simplified as i32 => simplify_path(path),
            kind if kind == FileSystemPathKind::Display as i32
                || kind == FileSystemPathKind::Canonical as i32 =>
            {
                let fixed = MemoryState::canonical(path)?;
                if let Ok(index) = self.active_index(&fixed) {
                    self.archive
                        .stat(index)
                        .ok_or(FAIL)?
                        .filename()
                        .to_bytes()
                        .to_vec()
                } else {
                    fixed
                }
            }
            _ => return Err(NOT_AVAILABLE),
        };
        Ok(StringBlob::create(&bytes))
    }

    fn add_entry(
        &mut self,
        canonical: Vec<u8>,
        is_directory: bool,
        data: *const c_void,
        size: usize,
    ) -> Result<(), SlangResult> {
        let existing = self.active_index(&canonical).ok();
        if is_directory && existing.is_some() {
            return Err(FAIL);
        }
        if !is_directory {
            if let Some(index) = existing {
                self.removed.add(index as usize);
            }
        }
        self.require_mode(Mode::ReadWrite)?;
        let name = if is_directory {
            let mut name = canonical.clone();
            name.push(b'/');
            CString::new(name).map_err(|_| INVALID_ARG)?
        } else {
            CString::new(canonical.as_slice()).map_err(|_| INVALID_ARG)?
        };
        let index = self.archive.size();
        if unsafe { mz_zip_writer_add_mem(self.archive.raw, name.as_ptr(), data, size, self.level) }
            == 0
        {
            return Err(FAIL);
        }
        self.paths.add(&canonical, index);
        Ok(())
    }

    fn remove(&mut self, path: &[u8]) -> Result<(), SlangResult> {
        let fixed = MemoryState::canonical(path)?;
        let index = self.active_index(&fixed)?;
        let stat = self.archive.stat(index).ok_or(FAIL)?;
        if stat.path_type() == PathType::Directory {
            let mut collector = ImplicitDirectoryCollector::new(&fixed, false);
            self.collect_paths(&mut collector, State::HasContent)?;
            if collector.has_content() {
                return Err(FAIL);
            }
        }
        self.removed.add(index as usize);
        Ok(())
    }

    fn load_archive(&mut self, data: *const c_void, size: usize) -> Result<(), SlangResult> {
        self.require_mode(Mode::None)?;
        let allocation = copy_archive_bytes(data, size)?;
        self.archive = MinizArchive::reader(allocation)?;
        self.mode = Mode::Read;
        self.rebuild_paths();
        Ok(())
    }

    fn store_archive(&mut self, own_contents: bool) -> Result<ComPtr<SlangBlob>, SlangResult> {
        if self.mode == Mode::Read && !self.removed.is_empty() {
            self.require_mode(Mode::ReadWrite)?;
        }
        self.require_mode(Mode::Read)?;
        let backing = self.archive.backing.as_ref();
        let (data, size) = backing.map_or((ptr::null(), 0), |archive| {
            (archive.0.data().cast_const(), archive.0.size_in_bytes())
        });
        if size > isize::MAX as usize {
            return Err(OUT_OF_MEMORY);
        }
        if own_contents {
            let mut blob = ComPtr::default();
            let status = unsafe { RawBlob::try_create_raw(data.cast(), size, &mut blob) };
            return if status < 0 { Err(status) } else { Ok(blob) };
        }
        // Keep shared archive bytes alive for the returned blob even if the
        // filesystem later changes mode or is released.
        let blob = unsafe { UnownedRawBlob::create(data, size) };
        if let Some(backing) = backing {
            let scope = BoxValue::create(KeepArchiveBytes {
                _backing: backing.clone(),
            })
            .query::<SlangUnknown>()
            .map_err(|_| FAIL)?;
            Ok(ScopeBlob::create(&blob, &scope))
        } else {
            Ok(blob)
        }
    }
}

fn trim_archive_path(mut path: &[u8]) -> &[u8] {
    while let Some(rest) = path.strip_prefix(b"/") {
        path = rest;
    }
    while let Some(rest) = path.strip_suffix(b"/") {
        path = rest;
    }
    path
}

#[repr(C)]
pub struct ZipFileSystem {
    mutable: SlangMutableFileSystem,
    archive: ArchiveFileSystem,
    references: AtomicU32,
    zip: RefCell<ZipState>,
}

impl ZipFileSystem {
    const MUTABLE_VTABLE: SlangMutableFileSystemVTable = SlangMutableFileSystemVTable {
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

    const ARCHIVE_VTABLE: ArchiveFileSystemVTable = ArchiveFileSystemVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_archive,
                add_ref: Self::add_ref_archive,
                release: Self::release_archive,
            },
            cast_as: Self::cast_archive,
        },
        load_archive: Self::load_archive,
        store_archive: Self::store_archive,
        set_compression_style: Self::set_style,
    };

    pub fn create() -> Result<ComPtr<SlangMutableFileSystem>, SlangResult> {
        let object = Box::new(Self {
            mutable: SlangMutableFileSystem {
                vtable: &Self::MUTABLE_VTABLE,
            },
            archive: ArchiveFileSystem {
                vtable: &Self::ARCHIVE_VTABLE,
            },
            references: AtomicU32::new(1),
            zip: RefCell::new(ZipState::new()),
        });
        Ok(unsafe { ComPtr::from_owned(Box::into_raw(object).cast()) })
    }

    pub fn is_archive(data: &[u8]) -> bool {
        matches!(
            data.get(..4),
            Some(b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x07\x08")
        )
    }

    unsafe fn owner_from_archive(this: *mut c_void) -> *mut c_void {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, archive)).cast() }
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        if uuid.is_null() {
            return ptr::null_mut();
        }
        let uuid = unsafe { *uuid };
        if FileSystemStyle::Mutable.supports(uuid) {
            this
        } else if uuid == ArchiveFileSystem::UUID {
            unsafe { ptr::addr_of_mut!((*this.cast::<Self>()).archive).cast() }
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        let requested = unsafe { Self::cast_as(this, uuid) };
        if requested.is_null() {
            return NO_INTERFACE;
        }
        if out.is_null() {
            return INVALID_ARG;
        }
        unsafe {
            Self::add_ref(this);
            out.write(requested);
        }
        OK
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let owner = unsafe { &*this.cast::<Self>() };
        owner
            .references
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let owner = this.cast::<Self>();
        let count = unsafe { (*owner).references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(owner)) };
        }
        count
    }

    unsafe extern "system" fn query_archive(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        unsafe { Self::query_interface(Self::owner_from_archive(this), uuid, out) }
    }

    unsafe extern "system" fn add_ref_archive(this: *mut c_void) -> u32 {
        unsafe { Self::add_ref(Self::owner_from_archive(this)) }
    }

    unsafe extern "system" fn release_archive(this: *mut c_void) -> u32 {
        unsafe { Self::release(Self::owner_from_archive(this)) }
    }

    unsafe extern "system" fn cast_archive(
        this: *mut c_void,
        uuid: *const SlangUuid,
    ) -> *mut c_void {
        unsafe { Self::cast_as(Self::owner_from_archive(this), uuid) }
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
            .zip
            .borrow_mut()
            .read_file(unsafe { path_bytes(path) });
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
        kind: u32,
        from: *const c_char,
        path: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let combined = unsafe { calc_combined_path(kind, path_bytes(from), path_bytes(path)) };
        unsafe { write_blob(combined.map(|path| StringBlob::create(&path)), out) }
    }

    unsafe extern "system" fn get_path_type(
        this: *mut c_void,
        path: *const c_char,
        out: *mut u32,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        match owner
            .zip
            .borrow_mut()
            .path_type(unsafe { path_bytes(path) })
        {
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
        if out.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        let result = owner
            .zip
            .borrow_mut()
            .get_path(kind, unsafe { path_bytes(path) });
        unsafe { write_blob(result, out) }
    }

    unsafe extern "system" fn clear_cache(_: *mut c_void) {}

    unsafe extern "system" fn enumerate_path_contents(
        this: *mut c_void,
        path: *const c_char,
        callback: Option<PathCallback>,
        user: *mut c_void,
    ) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        if owner.zip.borrow().mode == Mode::None {
            return NOT_FOUND;
        }
        let canonical = match MemoryState::canonical(unsafe { path_bytes(path) }) {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        let mut collector = ImplicitDirectoryCollector::new(&canonical, false);
        if let Err(status) = owner
            .zip
            .borrow_mut()
            .collect_paths(&mut collector, State::None)
        {
            return status;
        }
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

    unsafe extern "system" fn save_file_blob(
        this: *mut c_void,
        path: *const c_char,
        data: *mut SlangBlob,
    ) -> SlangResult {
        if data.is_null() {
            return INVALID_ARG;
        }
        let vtable = unsafe { &*(*data).vtable };
        let buffer = unsafe { (vtable.get_buffer_pointer)(data.cast()) };
        let size = unsafe { (vtable.get_buffer_size)(data.cast()) };
        unsafe { Self::save_file(this, path, buffer, size) }
    }

    unsafe extern "system" fn save_file(
        this: *mut c_void,
        path: *const c_char,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let canonical = match MemoryState::canonical(unsafe { path_bytes(path) }) {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        if size > isize::MAX as usize {
            return OUT_OF_MEMORY;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        owner
            .zip
            .borrow_mut()
            .add_entry(canonical, false, data, size)
            .map_or_else(|status| status, |()| OK)
    }

    unsafe extern "system" fn remove(this: *mut c_void, path: *const c_char) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        owner
            .zip
            .borrow_mut()
            .remove(unsafe { path_bytes(path) })
            .map_or_else(|status| status, |()| OK)
    }

    unsafe extern "system" fn create_directory(
        this: *mut c_void,
        path: *const c_char,
    ) -> SlangResult {
        let canonical = match MemoryState::canonical(unsafe { path_bytes(path) }) {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        let owner = unsafe { &*this.cast::<Self>() };
        owner
            .zip
            .borrow_mut()
            .add_entry(canonical, true, ptr::null(), 0)
            .map_or_else(|status| status, |()| OK)
    }

    unsafe extern "system" fn load_archive(
        this: *mut c_void,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
        owner
            .zip
            .borrow_mut()
            .load_archive(data, size)
            .map_or_else(|status| status, |()| OK)
    }

    unsafe extern "system" fn store_archive(
        this: *mut c_void,
        own_contents: bool,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
        let result = owner.zip.borrow_mut().store_archive(own_contents);
        unsafe { write_blob(result, out) }
    }

    unsafe extern "system" fn set_style(this: *mut c_void, style: *const CompressionStyle) {
        if let Some(style) = unsafe { style.as_ref() } {
            let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
            owner.zip.borrow_mut().level = match style.kind {
                CompressionStyleType::DEFAULT => DEFAULT_LEVEL,
                CompressionStyleType::BEST_SPEED => BEST_SPEED,
                CompressionStyleType::BEST_COMPRESSION => BEST_COMPRESSION,
                CompressionStyleType::LEVEL => ((f64::from(style.level * 10.0) + 0.5) as i32)
                    .clamp(0, UBER_COMPRESSION as i32)
                    as c_uint,
                _ => return,
            };
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::{env, ffi::CString, mem, os::unix::ffi::OsStrExt};

    use crate::platform::SharedLibrary;

    use super::*;

    #[test]
    #[ignore = "requires the ABI probe built against Slang's pinned miniz headers"]
    fn miniz_zip_layout_matches_native() {
        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        let symbol = probe.symbol(c"getMinizZipLayout");
        assert!(!symbol.is_null());
        let layout: unsafe extern "C" fn(*mut usize) = unsafe { mem::transmute(symbol) };
        let actual = [
            size_of::<MzZipArchive>(),
            align_of::<MzZipArchive>(),
            offset_of!(MzZipArchive, zip_mode),
            offset_of!(MzZipArchive, file_offset_alignment),
            offset_of!(MzZipArchive, allocate),
            offset_of!(MzZipArchive, reallocate),
            offset_of!(MzZipArchive, read),
            offset_of!(MzZipArchive, io_context),
            offset_of!(MzZipArchive, state),
            size_of::<MzFileStat>(),
            align_of::<MzFileStat>(),
            offset_of!(MzFileStat, compressed_size),
            offset_of!(MzFileStat, uncompressed_size),
            offset_of!(MzFileStat, is_directory),
            offset_of!(MzFileStat, filename),
            offset_of!(MzFileStat, comment),
            offset_of!(MzFileStat, time),
            offset_of!(MzFileStat, method),
        ];
        let mut expected = [0; 18];
        unsafe { layout(expected.as_mut_ptr()) };
        assert_eq!(actual, expected);
    }
}
