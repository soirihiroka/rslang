// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-castable.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

// The COM header definitions below are shared with the blob implementation.

use std::{
    cell::{Cell, UnsafeCell},
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(C)]
pub struct SlangUuid {
    pub data_1: u32,
    pub data_2: u16,
    pub data_3: u16,
    pub data_4: [u8; 8],
}

impl SlangUuid {
    pub const fn new(data_1: u32, data_2: u16, data_3: u16, data_4: [u8; 8]) -> Self {
        Self {
            data_1,
            data_2,
            data_3,
            data_4,
        }
    }
}

pub const NO_INTERFACE: i32 = 0x8000_4002_u32 as i32;

pub type QueryInterface =
    unsafe extern "system" fn(*mut c_void, *const SlangUuid, *mut *mut c_void) -> i32;
pub type RefCount = unsafe extern "system" fn(*mut c_void) -> u32;

#[repr(C)]
pub struct SlangUnknownVTable {
    pub query_interface: QueryInterface,
    pub add_ref: RefCount,
    pub release: RefCount,
}

#[repr(C)]
pub struct SlangUnknown {
    pub vtable: *const SlangUnknownVTable,
}

/// An interface with the three SlangUnknown slots at the start of its vtable.
///
/// # Safety
///
/// The Rust layout and dispatch ABI must match the pinned C++ interface.
/// A successful query for UUID must return an owned reference with this prefix.
/// Interfaces sharing a UUID require the caller to know the actual derived type.
pub unsafe trait SlangInterface {
    const UUID: SlangUuid;
}

unsafe impl SlangInterface for SlangUnknown {
    const UUID: SlangUuid = SlangUuid::new(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
}

#[repr(C)]
pub struct SlangCastableVTable {
    pub unknown: SlangUnknownVTable,
    pub cast_as: unsafe extern "system" fn(*mut c_void, *const SlangUuid) -> *mut c_void,
}

#[repr(C)]
pub struct SlangCastable {
    pub vtable: *const SlangCastableVTable,
}

unsafe impl SlangInterface for SlangCastable {
    const UUID: SlangUuid = SlangUuid::new(
        0x87ede0e1,
        0x4852,
        0x44b0,
        [0x8b, 0xf2, 0xcb, 0x31, 0x87, 0x4d, 0xe2, 0x39],
    );
}

#[repr(transparent)]
pub struct ComPtr<I: SlangInterface> {
    raw: *mut I,
}

impl<I: SlangInterface> Default for ComPtr<I> {
    fn default() -> Self {
        Self {
            raw: ptr::null_mut(),
        }
    }
}

impl<I: SlangInterface> Clone for ComPtr<I> {
    fn clone(&self) -> Self {
        // The original owner keeps the interface valid while adding a reference.
        unsafe { Self::from_borrowed(self.raw) }
    }
}

impl<I: SlangInterface> Drop for ComPtr<I> {
    fn drop(&mut self) {
        self.clear();
    }
}

impl<I: SlangInterface> ComPtr<I> {
    /// Adopts one reference without retaining it.
    ///
    /// # Safety
    ///
    /// For a non-null interface the reference must be valid and owned by the caller.
    pub const unsafe fn from_owned(raw: *mut I) -> Self {
        Self { raw }
    }

    /// Retains an interface currently kept alive by another owner.
    ///
    /// # Safety
    ///
    /// A non-null interface must be valid for this call, and its retained
    /// reference must keep it valid until the handle is released.
    pub unsafe fn from_borrowed(raw: *mut I) -> Self {
        if let Some(vtable) = unsafe { raw_unknown_vtable(raw) } {
            unsafe { ((*vtable).add_ref)(raw.cast()) };
        }
        Self { raw }
    }

    pub const fn get(&self) -> *mut I {
        self.raw
    }

    pub const fn is_null(&self) -> bool {
        self.raw.is_null()
    }

    pub fn clear(&mut self) {
        let raw = self.detach();
        if let Some(vtable) = unsafe { raw_unknown_vtable(raw) } {
            unsafe { ((*vtable).release)(raw.cast()) };
        }
    }

    pub fn detach(&mut self) -> *mut I {
        std::mem::replace(&mut self.raw, ptr::null_mut())
    }

    /// Replaces the pointer without adjusting reference counts.
    ///
    /// # Safety
    ///
    /// The caller must transfer an owned reference for a non-null pointer and
    /// handle any reference previously stored here.
    pub unsafe fn attach(&mut self, raw: *mut I) {
        self.raw = raw;
    }

    pub fn write_ref(&mut self) -> *mut *mut I {
        self.clear();
        ptr::from_mut(&mut self.raw)
    }

    pub fn read_ref(&self) -> *const *mut I {
        ptr::from_ref(&self.raw)
    }

    pub fn swap(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.raw, &mut other.raw);
    }

    pub fn query<T: SlangInterface>(&self) -> Result<ComPtr<T>, i32> {
        let vtable = unsafe { raw_unknown_vtable(self.raw) }.ok_or(NO_INTERFACE)?;
        let mut target = ComPtr::<T>::default();
        let result = unsafe {
            ((*vtable).query_interface)(self.raw.cast(), &T::UUID, target.write_ref().cast())
        };
        if result < 0 { Err(result) } else { Ok(target) }
    }
}

/// The caller guarantees a valid interface pointer or null.
unsafe fn raw_unknown_vtable<I: SlangInterface>(raw: *mut I) -> Option<*const SlangUnknownVTable> {
    if raw.is_null() {
        None
    } else {
        Some(unsafe { (*raw.cast::<SlangUnknown>()).vtable })
    }
}

#[repr(C)]
pub struct UnknownCastableAdapterVTable {
    pub base: SlangCastableVTable,
    pub get_contained: unsafe extern "system" fn(*mut c_void) -> *mut SlangUnknown,
}

#[repr(C)]
pub struct UnknownCastableAdapterInterface {
    pub vtable: *const UnknownCastableAdapterVTable,
}

unsafe impl SlangInterface for UnknownCastableAdapterInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x8b4aad81,
        0x4934,
        0x4a67,
        [0xb2, 0xe2, 0xe9, 0x17, 0xfc, 0x29, 0x12, 0x54],
    );
}

#[repr(C)]
struct UnknownCastableAdapter {
    interface: UnknownCastableAdapterInterface,
    reference_count: AtomicU32,
    contained: ComPtr<SlangUnknown>,
    found: Cell<Option<(SlangUuid, *mut SlangUnknown)>>,
}

impl UnknownCastableAdapter {
    const VTABLE: UnknownCastableAdapterVTable = UnknownCastableAdapterVTable {
        base: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::add_ref,
                release: Self::release,
            },
            cast_as: Self::cast_as,
        },
        get_contained: Self::get_contained,
    };

    fn create(contained: ComPtr<SlangUnknown>) -> ComPtr<SlangCastable> {
        let object = Box::new(Self {
            interface: UnknownCastableAdapterInterface {
                vtable: &Self::VTABLE,
            },
            reference_count: AtomicU32::new(1),
            contained,
            found: Cell::new(None),
        });
        // The interface header is at offset zero. Its vtable extends SlangCastable.
        unsafe { ComPtr::from_owned(Box::into_raw(object).cast()) }
    }

    fn interface_matches(uuid: SlangUuid) -> bool {
        matches!(
            uuid,
            SlangUnknown::UUID | SlangCastable::UUID | UnknownCastableAdapterInterface::UUID
        )
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        output: *mut *mut c_void,
    ) -> i32 {
        if !Self::interface_matches(unsafe { *uuid }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            output.write(this);
        }
        0
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let adapter = unsafe { &*this.cast::<Self>() };
        adapter
            .reference_count
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let adapter = unsafe { &*this.cast::<Self>() };
        let remaining = adapter
            .reference_count
            .fetch_sub(1, Ordering::SeqCst)
            .wrapping_sub(1);
        if remaining == 0 {
            unsafe { drop(Box::from_raw(this.cast::<Self>())) };
        }
        remaining
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let uuid = unsafe { *uuid };
        if Self::interface_matches(uuid) {
            return this;
        }
        let adapter = unsafe { &*this.cast::<Self>() };
        if let Some((last_uuid, interface)) = adapter.found.get()
            && last_uuid == uuid
        {
            return interface.cast();
        }

        let unknown = adapter.contained.get();
        let mut queried = ComPtr::<SlangUnknown>::default();
        let result = unsafe {
            ((*(*unknown).vtable).query_interface)(
                unknown.cast(),
                &uuid,
                queried.write_ref().cast(),
            )
        };
        if result < 0 || queried.is_null() {
            return ptr::null_mut();
        }

        // The native adapter caches a borrowed pointer and releases the query's
        // temporary reference. The contained object keeps that interface alive.
        let found = queried.get();
        adapter.found.set(Some((uuid, found)));
        found.cast()
    }

    unsafe extern "system" fn get_contained(this: *mut c_void) -> *mut SlangUnknown {
        let adapter = unsafe { &*this.cast::<Self>() };
        adapter.contained.get()
    }
}

pub fn get_castable(unknown: &ComPtr<SlangUnknown>) -> ComPtr<SlangCastable> {
    assert!(!unknown.is_null());
    match unknown.query::<SlangCastable>() {
        Ok(castable) => {
            debug_assert!(!castable.is_null());
            castable
        }
        Err(_) => UnknownCastableAdapter::create(unknown.clone()),
    }
}

pub(crate) fn artifact_castable(unknown: &ComPtr<SlangUnknown>) -> ComPtr<SlangCastable> {
    match unknown.query::<SlangCastable>() {
        Ok(castable) if !castable.is_null() => castable,
        _ => UnknownCastableAdapter::create(unknown.clone()),
    }
}

impl ComPtr<SlangCastable> {
    /// Returns a borrowed pointer valid while the interface owner keeps it alive.
    pub fn cast_as(&self, uuid: &SlangUuid) -> *mut c_void {
        if self.is_null() {
            return ptr::null_mut();
        }
        let interface = self.get();
        unsafe { ((*(*interface).vtable).cast_as)(interface.cast(), uuid) }
    }

    pub fn cast_interface<I: SlangInterface>(&self) -> *mut I {
        self.cast_as(&I::UUID).cast()
    }

    /// # Safety
    ///
    /// The object must not expose UnknownCastableAdapterInterface as a BoxValue.
    /// The two interfaces have the same UUID in Slang's ABI.
    pub unsafe fn as_box_value<T: BoxValueType>(&self) -> *mut BoxValueInterface {
        let base = self.cast_interface::<BoxValueInterface>();
        if !base.is_null() && unsafe { boxed_value_uuid(base) } == T::UUID {
            base
        } else {
            ptr::null_mut()
        }
    }
}

#[repr(C)]
pub struct SlangClonableVTable {
    pub castable: SlangCastableVTable,
    pub clone: unsafe extern "system" fn(*mut c_void, *const SlangUuid) -> *mut c_void,
}

#[repr(C)]
pub struct SlangClonable {
    pub vtable: *const SlangClonableVTable,
}

unsafe impl SlangInterface for SlangClonable {
    const UUID: SlangUuid = SlangUuid::new(
        0x1ec36168,
        0xe9f4,
        0x430d,
        [0xbb, 0x17, 0x04, 0x8a, 0x80, 0x46, 0xb3, 0x1f],
    );
}

/// Clones an interface that inherits from SlangClonable.
///
/// # Safety
///
/// `interface` must be a clonable interface whose vtable starts with the
/// SlangClonable slots. The clone must provide the same type and be retainable.
pub unsafe fn clone_interface<T: SlangInterface>(interface: &ComPtr<T>) -> ComPtr<T> {
    assert!(!interface.is_null());
    let clonable = interface.get().cast::<SlangClonable>();
    let cloned = unsafe { ((*(*clonable).vtable).clone)(clonable.cast(), &T::UUID) };
    debug_assert!(!cloned.is_null());
    unsafe { ComPtr::from_borrowed(cloned.cast()) }
}

pub trait BoxValueType: 'static {
    const UUID: SlangUuid;
}

// On the Microsoft C++ ABI, a virtual member returning a struct receives
// its return-storage pointer immediately after this.
#[cfg(target_env = "msvc")]
pub type GetValueTypeUuid =
    unsafe extern "system" fn(*mut c_void, *mut SlangUuid) -> *mut SlangUuid;
#[cfg(not(target_env = "msvc"))]
pub type GetValueTypeUuid = unsafe extern "system" fn(*mut c_void) -> SlangUuid;

#[repr(C)]
pub struct BoxValueVTable {
    pub castable: SlangCastableVTable,
    pub get_value_ptr: unsafe extern "system" fn(*mut c_void) -> *mut c_void,
    pub get_value_type_uuid: GetValueTypeUuid,
}

#[repr(C)]
pub struct BoxValueInterface {
    pub vtable: *const BoxValueVTable,
}

unsafe impl SlangInterface for BoxValueInterface {
    // Slang assigns the same UUID to this and UnknownCastableAdapterInterface.
    const UUID: SlangUuid = UnknownCastableAdapterInterface::UUID;
}

#[repr(C)]
pub struct BoxValue<T: BoxValueType> {
    interface: BoxValueInterface,
    reference_count: AtomicU32,
    value: UnsafeCell<T>,
}

impl<T: BoxValueType> BoxValue<T> {
    pub(crate) const VTABLE: BoxValueVTable = BoxValueVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::add_ref,
                release: Self::release,
            },
            cast_as: Self::cast_as,
        },
        get_value_ptr: Self::get_value_ptr,
        get_value_type_uuid: Self::get_value_type_uuid,
    };

    pub fn create(value: T) -> ComPtr<BoxValueInterface> {
        unsafe { Self::create_with_vtable(value, &Self::VTABLE) }
    }

    /// # Safety
    ///
    /// The vtable must dispatch to the methods of this exact BoxValue type.
    pub(crate) unsafe fn create_with_vtable(
        value: T,
        vtable: &'static BoxValueVTable,
    ) -> ComPtr<BoxValueInterface> {
        let boxed = Box::new(Self {
            interface: BoxValueInterface { vtable },
            reference_count: AtomicU32::new(1),
            value: UnsafeCell::new(value),
        });
        // The boxed-value interface is the first field and owns one reference.
        unsafe { ComPtr::from_owned(Box::into_raw(boxed).cast()) }
    }

    fn interface_matches(uuid: SlangUuid) -> bool {
        matches!(
            uuid,
            SlangUnknown::UUID | SlangCastable::UUID | BoxValueInterface::UUID
        )
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        output: *mut *mut c_void,
    ) -> i32 {
        if !Self::interface_matches(unsafe { *uuid }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            output.write(this);
        }
        0
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        object
            .reference_count
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        let remaining = object
            .reference_count
            .fetch_sub(1, Ordering::SeqCst)
            .wrapping_sub(1);
        if remaining == 0 {
            unsafe { drop(Box::from_raw(this.cast::<Self>())) };
        }
        remaining
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let uuid = unsafe { *uuid };
        if uuid == T::UUID {
            return unsafe { Self::get_value_ptr(this) };
        }
        if Self::interface_matches(uuid) {
            this
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn get_value_ptr(this: *mut c_void) -> *mut c_void {
        let object = unsafe { &*this.cast::<Self>() };
        object.value.get().cast()
    }

    #[cfg(not(target_env = "msvc"))]
    unsafe extern "system" fn get_value_type_uuid(_: *mut c_void) -> SlangUuid {
        T::UUID
    }

    #[cfg(target_env = "msvc")]
    unsafe extern "system" fn get_value_type_uuid(
        _: *mut c_void,
        result: *mut SlangUuid,
    ) -> *mut SlangUuid {
        unsafe { result.write(T::UUID) };
        result
    }
}

unsafe fn boxed_value_uuid(base: *mut BoxValueInterface) -> SlangUuid {
    let get_uuid = unsafe { (*(*base).vtable).get_value_type_uuid };
    #[cfg(not(target_env = "msvc"))]
    unsafe {
        get_uuid(base.cast())
    }
    #[cfg(target_env = "msvc")]
    {
        let mut uuid = std::mem::MaybeUninit::uninit();
        unsafe {
            get_uuid(base.cast(), uuid.as_mut_ptr());
            uuid.assume_init()
        }
    }
}

impl ComPtr<BoxValueInterface> {
    /// Gets a borrowed pointer to the contained value.
    ///
    /// # Safety
    ///
    /// The handle must be an actual BoxValueInterface despite its UUID being
    /// shared with UnknownCastableAdapterInterface.
    pub unsafe fn get_boxed_value_ptr<T: BoxValueType>(&self) -> *mut T {
        let base = self.get();
        if base.is_null() {
            return ptr::null_mut();
        }
        unsafe {
            let vtable = (*base).vtable;
            if boxed_value_uuid(base) != T::UUID {
                return ptr::null_mut();
            }
            ((*vtable).get_value_ptr)(base.cast()).cast()
        }
    }
}
