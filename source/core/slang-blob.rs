// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-blob.{h,cpp} and the blob interface in
// include/slang.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::c_void,
    marker::PhantomData,
    mem::{self, offset_of},
    ptr, slice,
    sync::atomic::{AtomicU32, Ordering},
};

use crate::castable::{
    ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
    SlangUnknownVTable, SlangUuid,
};

pub const INVALID_ARG: i32 = 0x8007_0057_u32 as i32;
pub const OUT_OF_MEMORY: i32 = 0x8007_000e_u32 as i32;
pub const TERMINATED_CHARS_UUID: SlangUuid = SlangUuid::new(
    0xbe0db1a8,
    0x3594,
    0x4603,
    [0xa7, 0x8b, 0xc4, 0x86, 0x84, 0x30, 0xdf, 0xbb],
);

#[repr(C)]
pub struct SlangBlobVTable {
    pub unknown: SlangUnknownVTable,
    pub get_buffer_pointer: unsafe extern "system" fn(*mut c_void) -> *const c_void,
    pub get_buffer_size: unsafe extern "system" fn(*mut c_void) -> usize,
}

#[repr(C)]
pub struct SlangBlob {
    pub vtable: *const SlangBlobVTable,
}

unsafe impl SlangInterface for SlangBlob {
    const UUID: SlangUuid = SlangUuid::new(
        0x8ba5fb08,
        0x5195,
        0x40e2,
        [0xac, 0x58, 0x0d, 0x98, 0x9c, 0x3a, 0x01, 0x02],
    );
}

impl ComPtr<SlangBlob> {
    pub fn buffer_pointer(&self) -> *const u8 {
        if self.is_null() {
            return ptr::null();
        }
        let blob = self.get();
        unsafe { ((*(*blob).vtable).get_buffer_pointer)(blob.cast()).cast() }
    }

    pub fn buffer_size(&self) -> usize {
        if self.is_null() {
            return 0;
        }
        let blob = self.get();
        unsafe { ((*(*blob).vtable).get_buffer_size)(blob.cast()) }
    }

    /// Borrows the buffer for the lifetime of this reference to the blob.
    /// Returns None for a null buffer or a size outside Rust's slice range.
    pub fn buffer(&self) -> Option<&[u8]> {
        let pointer = self.buffer_pointer();
        if pointer.is_null() {
            return None;
        }
        let size = self.buffer_size();
        if size > isize::MAX as usize {
            return None;
        }
        // The blob's ABI contract keeps this buffer readable while retained.
        Some(unsafe { slice::from_raw_parts(pointer, size) })
    }
}

enum Storage {
    String(Vec<u8>),
    List {
        storage: Vec<u8>,
        size: usize,
    },
    Raw(ScopedAllocation),
    Unowned {
        data: *const u8,
        size: usize,
    },
    Static {
        data: *const u8,
        size: usize,
    },
    Scope {
        castable: ComPtr<SlangCastable>,
        blob: ComPtr<SlangBlob>,
        _scope: ComPtr<SlangUnknown>,
    },
}

impl Storage {
    fn pointer(&self) -> *const u8 {
        match self {
            Self::String(bytes) if bytes.is_empty() => c"".as_ptr().cast(),
            Self::String(bytes) => bytes.as_ptr(),
            Self::List { storage, .. } if storage.capacity() != 0 => storage.as_ptr(),
            Self::List { .. } => ptr::null(),
            Self::Raw(allocation) => allocation.data(),
            Self::Unowned { data, .. } | Self::Static { data, .. } => *data,
            Self::Scope { blob, .. } => blob.buffer_pointer(),
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::String(bytes) => bytes.len().saturating_sub(1),
            Self::List { size, .. } | Self::Unowned { size, .. } | Self::Static { size, .. } => {
                *size
            }
            Self::Raw(allocation) => allocation.size_in_bytes(),
            Self::Scope { blob, .. } => blob.buffer_size(),
        }
    }
}

#[repr(C)]
struct BlobBase {
    count: AtomicU32,
    blob: SlangBlob,
    castable: SlangCastable,
    storage: Storage,
}

impl BlobBase {
    const BLOB_VTABLE: SlangBlobVTable = SlangBlobVTable {
        unknown: SlangUnknownVTable {
            query_interface: Self::blob_query_interface,
            add_ref: Self::blob_add_ref,
            release: Self::blob_release,
        },
        get_buffer_pointer: Self::buffer_pointer,
        get_buffer_size: Self::buffer_size,
    };
    const CASTABLE_VTABLE: SlangCastableVTable = SlangCastableVTable {
        unknown: SlangUnknownVTable {
            query_interface: Self::castable_query_interface,
            add_ref: Self::castable_add_ref,
            release: Self::castable_release,
        },
        cast_as: Self::cast_as,
    };

    const fn new(storage: Storage) -> Self {
        Self {
            blob: SlangBlob {
                vtable: &Self::BLOB_VTABLE,
            },
            castable: SlangCastable {
                vtable: &Self::CASTABLE_VTABLE,
            },
            count: AtomicU32::new(1),
            storage,
        }
    }

    fn owned(storage: Storage) -> ComPtr<SlangBlob> {
        let owner = Box::into_raw(Box::new(Self::new(storage)));
        // The interface subobject belongs to the new heap allocation.
        unsafe { ComPtr::from_owned(ptr::addr_of_mut!((*owner).blob)) }
    }

    unsafe fn interface(object: *mut Self, uuid: SlangUuid) -> *mut c_void {
        match uuid {
            SlangUnknown::UUID | SlangBlob::UUID => unsafe {
                ptr::addr_of_mut!((*object).blob).cast()
            },
            SlangCastable::UUID => unsafe { ptr::addr_of_mut!((*object).castable).cast() },
            _ => ptr::null_mut(),
        }
    }

    unsafe fn owner_of_blob(this: *mut c_void) -> *mut Self {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, blob)).cast() }
    }

    unsafe fn owner_of_castable(this: *mut c_void) -> *mut Self {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, castable)).cast() }
    }

    unsafe fn query_interface(
        object: *mut Self,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> i32 {
        let interface = unsafe { Self::interface(object, *uuid) };
        if interface.is_null() {
            return NO_INTERFACE;
        }
        unsafe {
            (*object).retain();
            out.write(interface);
        }
        0
    }

    fn retain(&self) -> u32 {
        if matches!(self.storage, Storage::Static { .. }) {
            1
        } else {
            self.count.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
        }
    }

    unsafe fn release_object(object: *mut Self) -> u32 {
        if matches!(unsafe { &(*object).storage }, Storage::Static { .. }) {
            return 1;
        }
        let remaining = unsafe { (*object).count.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if remaining == 0 {
            // The last reference owns the heap allocation.
            unsafe { drop(Box::from_raw(object)) };
        }
        remaining
    }

    unsafe extern "system" fn blob_query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> i32 {
        unsafe { Self::query_interface(Self::owner_of_blob(this), uuid, out) }
    }

    unsafe extern "system" fn castable_query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> i32 {
        unsafe { Self::query_interface(Self::owner_of_castable(this), uuid, out) }
    }

    unsafe extern "system" fn blob_add_ref(this: *mut c_void) -> u32 {
        unsafe { (*Self::owner_of_blob(this)).retain() }
    }

    unsafe extern "system" fn castable_add_ref(this: *mut c_void) -> u32 {
        unsafe { (*Self::owner_of_castable(this)).retain() }
    }

    unsafe extern "system" fn blob_release(this: *mut c_void) -> u32 {
        unsafe { Self::release_object(Self::owner_of_blob(this)) }
    }

    unsafe extern "system" fn castable_release(this: *mut c_void) -> u32 {
        unsafe { Self::release_object(Self::owner_of_castable(this)) }
    }

    unsafe extern "system" fn buffer_pointer(this: *mut c_void) -> *const c_void {
        unsafe { (*Self::owner_of_blob(this)).storage.pointer().cast() }
    }

    unsafe extern "system" fn buffer_size(this: *mut c_void) -> usize {
        unsafe { (*Self::owner_of_blob(this)).storage.size() }
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let owner = unsafe { Self::owner_of_castable(this) };
        let object = unsafe { &*owner };
        let uuid = unsafe { *uuid };
        let interface = unsafe { Self::interface(owner, uuid) };
        if !interface.is_null() {
            return interface;
        }
        match &object.storage {
            // The concrete UUID identifies the opaque owner, separate from both COM interfaces.
            Storage::String(_) if uuid == StringBlob::UUID => owner.cast(),
            Storage::String(_) if uuid == TERMINATED_CHARS_UUID => {
                object.storage.pointer().cast_mut().cast()
            }
            // RawBlob only exposes initialized terminators, checked by ScopedAllocation's caller.
            Storage::Raw(allocation)
                if uuid == TERMINATED_CHARS_UUID && unsafe { allocation.is_terminated() } =>
            {
                allocation.data().cast()
            }
            Storage::List { storage, size }
                if uuid == TERMINATED_CHARS_UUID && storage.get(*size) == Some(&0) =>
            {
                storage.as_ptr().cast_mut().cast()
            }
            Storage::Scope { castable, .. } => castable.cast_as(&uuid),
            _ => ptr::null_mut(),
        }
    }
}

pub struct StringBlob;

impl StringBlob {
    pub const UUID: SlangUuid = SlangUuid::new(
        0xf7e0e93c,
        0xde70,
        0x4531,
        [0x9c, 0x9f, 0xdd, 0xa3, 0xf6, 0xc6, 0xc0, 0xdd],
    );

    pub fn create(bytes: &[u8]) -> ComPtr<SlangBlob> {
        Self::from_bytes(bytes.to_vec())
    }

    pub fn move_create(bytes: &mut Vec<u8>) -> ComPtr<SlangBlob> {
        Self::from_bytes(mem::take(bytes))
    }

    fn from_bytes(mut bytes: Vec<u8>) -> ComPtr<SlangBlob> {
        if bytes.capacity() != 0 {
            bytes.push(0);
        }
        BlobBase::owned(Storage::String(bytes))
    }
}

pub struct ListBlob;

impl ListBlob {
    pub fn create(bytes: &[u8]) -> ComPtr<SlangBlob> {
        BlobBase::owned(Storage::List {
            storage: bytes.to_vec(),
            size: bytes.len(),
        })
    }

    pub fn move_create(bytes: &mut Vec<u8>) -> ComPtr<SlangBlob> {
        let size = bytes.len();
        Self::move_create_with_size(bytes, size)
    }

    /// Takes initialized list storage, including any bytes beyond the logical count.
    pub fn move_create_with_size(bytes: &mut Vec<u8>, size: usize) -> ComPtr<SlangBlob> {
        assert!(size <= bytes.len());
        BlobBase::owned(Storage::List {
            storage: mem::take(bytes),
            size,
        })
    }
}

pub struct ScopedAllocation {
    data: *mut u8,
    size: usize,
    capacity: usize,
}

impl Default for ScopedAllocation {
    fn default() -> Self {
        Self {
            data: ptr::null_mut(),
            size: 0,
            capacity: 0,
        }
    }
}

impl Drop for ScopedAllocation {
    fn drop(&mut self) {
        self.deallocate();
    }
}

impl ScopedAllocation {
    pub fn allocate(&mut self, size: usize) -> *mut u8 {
        self.deallocate();
        if size > 0 {
            // This is the C allocator used by Slang's standard allocator.
            self.data = unsafe { libc::malloc(size) }.cast();
        }
        self.size = size;
        self.capacity = size;
        self.data
    }

    pub fn allocate_terminated(&mut self, size: usize) -> *mut u8 {
        let Some(total) = size.checked_add(1) else {
            self.deallocate();
            return ptr::null_mut();
        };
        let data = self.allocate(total);
        if data.is_null() {
            self.deallocate();
            return ptr::null_mut();
        }
        unsafe { data.add(size).write(0) };
        self.size = size;
        data
    }

    pub fn deallocate(&mut self) {
        // free accepts null. Non-null pointers are owned standard allocations.
        unsafe { libc::free(self.detach().cast()) };
    }

    pub fn reallocate(&mut self, capacity: usize) {
        if capacity == self.capacity {
            return;
        }
        let old = self.data;
        let replacement: *mut u8 = unsafe { libc::realloc(old.cast(), capacity) }.cast();
        if replacement.is_null() && capacity != 0 {
            // A failed realloc with a nonzero size leaves ownership of the old allocation with us.
            unsafe { libc::free(old.cast()) };
        }
        self.data = replacement;
        self.size = capacity;
        self.capacity = capacity;
    }

    pub fn detach(&mut self) -> *mut u8 {
        self.size = 0;
        self.capacity = 0;
        mem::replace(&mut self.data, ptr::null_mut())
    }

    /// Adopts a buffer allocated by the standard allocator.
    ///
    /// # Safety
    ///
    /// A non-null pointer must come from malloc or realloc and be owned by the caller.
    /// Its allocation must hold at least `size` bytes.
    pub unsafe fn attach(&mut self, data: *mut u8, size: usize) {
        self.deallocate();
        self.data = data;
        self.size = size;
        self.capacity = size;
    }

    pub fn set(&mut self, bytes: &[u8]) -> *mut u8 {
        let data = self.allocate(bytes.len());
        if !data.is_null() {
            unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        }
        data
    }

    pub const fn data(&self) -> *mut u8 {
        self.data
    }

    pub const fn size_in_bytes(&self) -> usize {
        self.size
    }

    pub const fn capacity_in_bytes(&self) -> usize {
        self.capacity
    }

    pub fn set_size_in_bytes(&mut self, size: usize) {
        assert!(size <= self.capacity);
        self.size = size;
    }

    pub fn swap(&mut self, other: &mut Self) {
        mem::swap(self, other);
    }

    /// # Safety
    ///
    /// If there are bytes beyond the logical size, the first such byte must be initialized.
    pub unsafe fn is_terminated(&self) -> bool {
        !self.data.is_null()
            && self.capacity > self.size
            && unsafe { self.data.add(self.size).read() == 0 }
    }
}

pub struct RawBlob;

impl RawBlob {
    /// # Safety
    ///
    /// The allocation's logical bytes must be initialized. If capacity exceeds
    /// the size, the byte at the size index must also be initialized for casts.
    pub unsafe fn move_create(allocation: &mut ScopedAllocation) -> ComPtr<SlangBlob> {
        BlobBase::owned(Storage::Raw(mem::take(allocation)))
    }

    pub fn create(bytes: &[u8]) -> ComPtr<SlangBlob> {
        let mut result = ComPtr::default();
        unsafe { Self::try_create_raw(bytes.as_ptr().cast(), bytes.len(), &mut result) };
        result
    }

    /// # Safety
    ///
    /// A non-null source must contain `size` readable bytes if allocation succeeds.
    /// The source may be the buffer of the previous value in `out`.
    pub unsafe fn try_create_raw(
        data: *const c_void,
        size: usize,
        out: &mut ComPtr<SlangBlob>,
    ) -> i32 {
        if size != 0 && data.is_null() {
            out.clear();
            return INVALID_ARG;
        }
        let mut allocation = ScopedAllocation::default();
        let destination = allocation.allocate_terminated(size);
        if destination.is_null() {
            out.clear();
            return OUT_OF_MEMORY;
        }
        if size != 0 {
            unsafe { ptr::copy_nonoverlapping(data.cast::<u8>(), destination, size) };
        }
        *out = BlobBase::owned(Storage::Raw(allocation));
        0
    }
}

pub struct UnownedRawBlob;

impl UnownedRawBlob {
    /// # Safety
    ///
    /// The referenced storage must remain accessible and immutable throughout
    /// the lifetime of every reference to the blob.
    pub unsafe fn create(data: *const u8, size: usize) -> ComPtr<SlangBlob> {
        BlobBase::owned(Storage::Unowned { data, size })
    }
}

pub struct StaticBlob<'a> {
    inner: BlobBase,
    _lifetime: PhantomData<&'a [u8]>,
}

// This constructor only accepts immutable borrowed storage, and its vtables
// never mutate the object or perform reference-counted destruction.
unsafe impl Sync for StaticBlob<'_> {}

impl<'a> StaticBlob<'a> {
    pub const fn new(data: &'a [u8]) -> Self {
        Self {
            inner: BlobBase::new(Storage::Static {
                data: data.as_ptr(),
                size: data.len(),
            }),
            _lifetime: PhantomData,
        }
    }

    /// Returns a pointer kept alive by the StaticBlob's owner.
    pub fn get(&self) -> *mut SlangBlob {
        let owner = ptr::from_ref(&self.inner).cast_mut();
        unsafe { ptr::addr_of_mut!((*owner).blob) }
    }
}

pub struct ScopeBlob;

impl ScopeBlob {
    pub fn create(blob: &ComPtr<SlangBlob>, scope: &ComPtr<SlangUnknown>) -> ComPtr<SlangBlob> {
        assert!(!blob.is_null());
        let scope = scope.clone();
        let blob = blob.clone();
        let castable = blob.query().unwrap_or_default();
        BlobBase::owned(Storage::Scope {
            castable,
            blob,
            _scope: scope,
        })
    }
}
