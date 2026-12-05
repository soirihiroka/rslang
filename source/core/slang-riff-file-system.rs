// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-riff-file-system.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    mem::offset_of,
    ptr,
    rc::Rc,
    slice,
    sync::atomic::Ordering,
};

use crate::{
    archive_file_system::{
        ArchiveFileSystem, ArchiveFileSystemVTable, is_archive_file_uncompressed_size_in_bounds,
    },
    blob::{INVALID_ARG, OUT_OF_MEMORY, RawBlob, ScopedAllocation, SlangBlob},
    castable::{
        ComPtr, NO_INTERFACE, SlangCastableVTable, SlangInterface, SlangUnknownVTable, SlangUuid,
    },
    deflate_compression_system::DeflateCompressionSystem,
    file_system::{
        FileSystemStyle, SlangFileSystemExtVTable, SlangFileSystemVTable, SlangMutableFileSystem,
        SlangMutableFileSystemVTable, path_bytes, write_blob,
    },
    include_system::{FAIL, OK, PathType, SlangResult},
    lz4_compression_system::{
        CompressionStyle, CompressionSystem, CompressionSystemType, Lz4CompressionSystem,
    },
    memory_file_system::{Entry, MemoryFileSystem},
    riff::{Builder, FourCC, ListChunk, RootChunk},
};

const CONTAINER: FourCC = FourCC::from_bytes(*b"Scon");
const ENTRY: FourCC = FourCC::from_bytes(*b"Sfil");
const HEADER: FourCC = FourCC::from_bytes(*b"Shea");

#[repr(C)]
pub struct RiffFileSystem {
    memory: MemoryFileSystem,
    archive: ArchiveFileSystem,
    compression: RefCell<Option<Rc<ComPtr<CompressionSystem>>>>,
    style: Cell<CompressionStyle>,
}

impl RiffFileSystem {
    const MUTABLE_VTABLE: SlangMutableFileSystemVTable = SlangMutableFileSystemVTable {
        ext: SlangFileSystemExtVTable {
            load: SlangFileSystemVTable {
                castable: SlangCastableVTable {
                    unknown: SlangUnknownVTable {
                        query_interface: Self::query_interface,
                        add_ref: MemoryFileSystem::add_ref,
                        release: Self::release,
                    },
                    cast_as: Self::cast_as,
                },
                load_file: Self::load_file,
            },
            ..MemoryFileSystem::VTABLE.ext
        },
        save_file: Self::save_file,
        save_file_blob: Self::save_file_blob,
        ..MemoryFileSystem::VTABLE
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
        set_compression_style: Self::set_compression_style,
    };

    pub fn create(compression: ComPtr<CompressionSystem>) -> ComPtr<SlangMutableFileSystem> {
        let compression = (!compression.is_null()).then(|| Rc::new(compression));
        let object = Box::new(Self {
            memory: MemoryFileSystem::new(&Self::MUTABLE_VTABLE),
            archive: ArchiveFileSystem {
                vtable: &Self::ARCHIVE_VTABLE,
            },
            compression: RefCell::new(compression),
            style: Cell::new(CompressionStyle::default()),
        });
        // Both MemoryFileSystem and its mutable interface are leading fields.
        unsafe { ComPtr::from_owned(Box::into_raw(object).cast()) }
    }

    fn root(data: &[u8]) -> Option<ListChunk<'_>> {
        let root = RootChunk::from_bytes(data)?.list();
        (root.chunk().type_code() == CONTAINER).then_some(root)
    }

    pub fn is_archive(data: &[u8]) -> bool {
        Self::root(data).is_some()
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
            MemoryFileSystem::add_ref(this);
            out.write(requested);
        }
        OK
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let object = this.cast::<Self>();
        let count =
            unsafe { (*object).memory.references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(object)) };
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
        unsafe { MemoryFileSystem::add_ref(Self::owner_from_archive(this)) }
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
        let result = owner.read_file(unsafe { path_bytes(path) });
        unsafe { write_blob(result, out) }
    }

    fn read_file(&self, path: &[u8]) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let (size, contents) = self.memory.snapshot_file(path)?;
        let compression = self.compression.borrow().clone();
        let Some(compression) = compression else {
            return Ok((*contents).clone());
        };
        if !is_archive_file_uncompressed_size_in_bounds(size as u64) || size > isize::MAX as usize {
            return Err(OUT_OF_MEMORY);
        }
        let encoded = contents.buffer().ok_or(FAIL)?;
        let mut allocation = ScopedAllocation::default();
        let dst = allocation.allocate_terminated(size);
        if dst.is_null() {
            return Err(OUT_OF_MEMORY);
        }
        // Native Deflate permits a shorter decoded payload. Initialize the full
        // allocation before giving a Rust slice to the decoder.
        unsafe { dst.write_bytes(0, size) };
        let decoded = unsafe { slice::from_raw_parts_mut(dst, size) };
        let result = unsafe { &*compression.get() }.decompress(encoded, decoded);
        if result < 0 {
            return Err(result);
        }
        Ok(unsafe { RawBlob::move_create(&mut allocation) })
    }

    unsafe extern "system" fn save_file(
        this: *mut c_void,
        path: *const c_char,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let owner = unsafe { &*this.cast::<Self>() };
        let compression = owner.compression.borrow().clone();
        let Some(compression) = compression else {
            return unsafe { (MemoryFileSystem::VTABLE.save_file)(this, path, data, size) };
        };
        let canonical = match owner
            .memory
            .state
            .borrow_mut()
            .require_file(unsafe { path_bytes(path) })
        {
            Ok(canonical) => canonical,
            Err(status) => return status,
        };
        let source = match unsafe { input_bytes(data, size) } {
            Ok(source) => source,
            Err(status) => return status,
        };
        let style = owner.style.get();
        let contents = match unsafe { &*compression.get() }.compress(&style, source) {
            Ok(contents) => contents,
            Err(status) => return status,
        };
        owner.memory.replace_contents(&canonical, size, contents)
    }

    unsafe extern "system" fn save_file_blob(
        this: *mut c_void,
        path: *const c_char,
        blob: *mut SlangBlob,
    ) -> SlangResult {
        if blob.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*this.cast::<Self>() };
        if owner.compression.borrow().is_none() {
            return unsafe { (MemoryFileSystem::VTABLE.save_file_blob)(this, path, blob) };
        }
        // The caller keeps its blob alive while we read and compress a copy.
        let vtable = unsafe { &*(*blob).vtable };
        let data = unsafe { (vtable.get_buffer_pointer)(blob.cast()) };
        let size = unsafe { (vtable.get_buffer_size)(blob.cast()) };
        unsafe { Self::save_file(this, path, data, size) }
    }

    unsafe extern "system" fn load_archive(
        this: *mut c_void,
        data: *const c_void,
        size: usize,
    ) -> SlangResult {
        let bytes = match unsafe { input_bytes(data, size) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
        owner
            .read_archive(bytes)
            .map_or_else(|status| status, |()| OK)
    }

    fn read_archive(&self, data: &[u8]) -> Result<(), SlangResult> {
        let root = Self::root(data).ok_or(FAIL)?;
        self.memory.reset();
        let header = root.find_data(HEADER)?.ok_or(FAIL)?.read_payload::<4>()?;
        let compression = match CompressionSystemType(i32::from_ne_bytes(header)) {
            CompressionSystemType::NONE => None,
            CompressionSystemType::DEFLATE => Some(DeflateCompressionSystem::singleton()),
            CompressionSystemType::LZ4 => Some(Lz4CompressionSystem::singleton()),
            _ => return Err(FAIL),
        };
        let retained = compression.map(|system| {
            Rc::new(unsafe { ComPtr::from_borrowed(ptr::from_ref(system).cast_mut()) })
        });
        let old = self.compression.replace(retained);
        drop(old);

        for chunk in root.children() {
            let Some(chunk) = chunk?
                .as_data()
                .filter(|chunk| chunk.chunk().type_code() == ENTRY)
            else {
                continue;
            };
            let header = chunk.read_payload::<16>()?;
            let word = |offset| u32::from_ne_bytes(header[offset..offset + 4].try_into().unwrap());
            let compressed_size = word(0) as usize;
            let uncompressed_size = word(4) as usize;
            let path_size = word(8) as usize;
            let path_type = word(12);
            let body = &chunk.payload()[header.len()..];
            if path_size == 0 || path_size.checked_add(compressed_size) != Some(body.len()) {
                return Err(FAIL);
            }
            let (path, content) = body.split_at(path_size);
            let path = &path[..path.len() - 1];
            let (kind, contents) = match path_type {
                kind if kind == PathType::File as u32 => {
                    let mut blob = ComPtr::default();
                    let status = unsafe {
                        RawBlob::try_create_raw(content.as_ptr().cast(), content.len(), &mut blob)
                    };
                    if status < 0 {
                        return Err(status);
                    }
                    (PathType::File, Some(Rc::new(blob)))
                }
                kind if kind == PathType::Directory as u32 => (PathType::Directory, None),
                _ => return Err(FAIL),
            };
            if path == b"." {
                continue;
            }
            let mut state = self.memory.state.borrow_mut();
            if !state.entries.contains_key(path) {
                state.entries.insert(
                    path.to_vec(),
                    Entry {
                        kind,
                        uncompressed_size,
                        contents,
                    },
                );
            }
        }
        Ok(())
    }

    unsafe extern "system" fn store_archive(
        this: *mut c_void,
        _: bool,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        if out.is_null() {
            return INVALID_ARG;
        }
        let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
        unsafe { write_blob(owner.write_archive(), out) }
    }

    fn write_archive(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let entries: Vec<_> = self
            .memory
            .state
            .borrow()
            .entries
            .iter()
            .map(|(path, entry)| {
                (
                    path.clone(),
                    entry.kind,
                    entry.uncompressed_size,
                    entry.contents.clone(),
                )
            })
            .collect();
        let compression = self.compression.borrow().clone();
        let compression_type = compression.map_or(CompressionSystemType::NONE, |system| {
            unsafe { &*system.get() }.system_type()
        });
        let mut builder = Builder::default();
        let root = builder.add_root(CONTAINER);
        let header = builder.add_data_chunk(root, HEADER);
        builder.add_data(header, &compression_type.0.to_ne_bytes());
        for (path, kind, uncompressed_size, blob) in &entries {
            if path == b"." {
                continue;
            }
            let contents = match blob {
                Some(blob) => Some(blob.buffer().ok_or(FAIL)?),
                None if *kind == PathType::Directory => None,
                None => return Err(FAIL),
            };
            let path_size = u32::try_from(path.len())
                .ok()
                .and_then(|size| size.checked_add(1))
                .ok_or(FAIL)?;
            let (compressed_size, uncompressed_size) = if let Some(contents) = contents {
                (
                    u32::try_from(contents.len()).map_err(|_| FAIL)?,
                    u32::try_from(*uncompressed_size).map_err(|_| FAIL)?,
                )
            } else {
                (0, 0)
            };
            let entry = builder.add_data_chunk(root, ENTRY);
            let mut header = [0; 16];
            for (field, word) in header.chunks_exact_mut(4).zip([
                compressed_size,
                uncompressed_size,
                path_size,
                *kind as u32,
            ]) {
                field.copy_from_slice(&word.to_ne_bytes());
            }
            builder.add_data(entry, &header);
            let mut path = path.clone();
            path.push(0);
            builder.add_data(entry, &path);
            if let Some(contents) = contents {
                builder.add_unowned_data(entry, contents);
            }
        }
        builder.write_to_blob()
    }

    unsafe extern "system" fn set_compression_style(
        this: *mut c_void,
        style: *const CompressionStyle,
    ) {
        if !style.is_null() {
            let owner = unsafe { &*Self::owner_from_archive(this).cast::<Self>() };
            owner.style.set(unsafe { style.read() });
        }
    }
}

/// The caller must keep the nonempty buffer readable during the operation.
unsafe fn input_bytes<'a>(data: *const c_void, size: usize) -> Result<&'a [u8], SlangResult> {
    if size == 0 {
        return Ok(&[]);
    }
    if data.is_null() {
        return Err(INVALID_ARG);
    }
    if size > isize::MAX as usize {
        return Err(OUT_OF_MEMORY);
    }
    Ok(unsafe { slice::from_raw_parts(data.cast(), size) })
}
