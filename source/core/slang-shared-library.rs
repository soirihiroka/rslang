// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-shared-library.{h,cpp} and related interfaces in
// include/slang.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, CString, c_char, c_void},
    mem::{MaybeUninit, offset_of},
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};

use crate::{
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid,
    },
    include_system::{OK, SlangResult},
    io::combine_path_into,
    platform::SharedLibrary,
    source_loc::c_string_prefix,
};

#[repr(C)]
pub struct SharedLibraryVTable {
    pub castable: SlangCastableVTable,
    pub find_symbol: unsafe extern "system" fn(*mut c_void, *const c_char) -> *mut c_void,
}

#[repr(C)]
pub struct SharedLibraryInterface {
    pub vtable: *const SharedLibraryVTable,
}

unsafe impl SlangInterface for SharedLibraryInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x70dbc7c4,
        0xdc3b,
        0x4a07,
        [0xae, 0x7e, 0x75, 0x2a, 0xf6, 0xa8, 0x15, 0x55],
    );
}

#[repr(C)]
pub struct SharedLibraryLoaderVTable {
    pub unknown: SlangUnknownVTable,
    pub load: unsafe extern "system" fn(
        *mut c_void,
        *const c_char,
        *mut *mut SharedLibraryInterface,
    ) -> SlangResult,
}

#[repr(C)]
pub struct SharedLibraryLoaderInterface {
    pub vtable: *const SharedLibraryLoaderVTable,
}

unsafe impl SlangInterface for SharedLibraryLoaderInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x6264ab2b,
        0xa3e8,
        0x4a06,
        [0x97, 0xf1, 0x49, 0xbc, 0x2d, 0x2a, 0xb1, 0x4d],
    );
}

// The singleton's vtable and methods are immutable.
unsafe impl Sync for SharedLibraryLoaderInterface {}

pub struct DefaultSharedLibraryLoader;

impl DefaultSharedLibraryLoader {
    const VTABLE: SharedLibraryLoaderVTable = SharedLibraryLoaderVTable {
        unknown: SlangUnknownVTable {
            query_interface: Self::query_interface,
            add_ref: Self::constant_reference_count,
            release: Self::constant_reference_count,
        },
        load: Self::load_shared_library,
    };

    pub fn singleton() -> ComPtr<SharedLibraryLoaderInterface> {
        static LOADER: SharedLibraryLoaderInterface = SharedLibraryLoaderInterface {
            vtable: &DefaultSharedLibraryLoader::VTABLE,
        };
        unsafe { ComPtr::from_borrowed(ptr::from_ref(&LOADER).cast_mut()) }
    }

    unsafe extern "system" fn constant_reference_count(_: *mut c_void) -> u32 {
        1
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if !matches!(
            unsafe { *uuid },
            SlangUnknown::UUID | SharedLibraryLoaderInterface::UUID
        ) {
            return NO_INTERFACE;
        }
        unsafe { out.write(this) };
        OK
    }

    unsafe extern "system" fn load_shared_library(
        _: *mut c_void,
        path: *const c_char,
        out: *mut *mut SharedLibraryInterface,
    ) -> SlangResult {
        let path = if path.is_null() {
            c""
        } else {
            unsafe { CStr::from_ptr(path) }
        };
        unsafe { out.write(ptr::null_mut()) };
        match unsafe { SharedLibrary::load(path) } {
            Ok(handle) => {
                let mut library = DefaultSharedLibrary::create(handle, ComPtr::default());
                unsafe { out.write(library.detach()) };
                OK
            }
            Err(status) => status,
        }
    }

    /// Loads a library whose name already uses the native platform format.
    ///
    /// # Safety
    ///
    /// The caller must trust the library and any code the platform loader runs.
    pub unsafe fn load_platform(
        path: &CStr,
    ) -> Result<ComPtr<SharedLibraryInterface>, SlangResult> {
        let handle = unsafe { SharedLibrary::load_platform(path) }?;
        Ok(DefaultSharedLibrary::create(handle, ComPtr::default()))
    }

    /// Joins an optional directory and name and delegates to the provided loader.
    /// The loader's result and output are passed through even on failure.
    ///
    /// # Safety
    ///
    /// The caller must trust the provided loader and any library it opens.
    /// The output slot must satisfy the loader's ABI contract. This function
    /// forwards the slot as provided, including any pointer already stored in it.
    pub unsafe fn load(
        loader: &ComPtr<SharedLibraryLoaderInterface>,
        path: &[u8],
        name: &[u8],
        out: *mut *mut SharedLibraryInterface,
    ) -> SlangResult {
        assert!(!loader.is_null());
        let mut combined = Vec::new();
        combine_path_into(path, name, &mut combined);
        let combined = CString::new(c_string_prefix(&combined)).unwrap();
        let loader = loader.get();
        unsafe { ((*(*loader).vtable).load)(loader.cast(), combined.as_ptr(), out) }
    }
}

#[repr(C)]
struct DefaultSharedLibrary {
    references: AtomicU32,
    interface: SharedLibraryInterface,
    handle: SharedLibrary,
    // The library must unload before the scope releases resources such as its temporary file.
    _scope: ComPtr<SlangUnknown>,
}

pub const DEFAULT_SHARED_LIBRARY_UUID: SlangUuid = SlangUuid::new(
    0xe7f2597b,
    0xf803,
    0x4b6e,
    [0xaf, 0x8b, 0xcb, 0xe3, 0xa2, 0x21, 0xfd, 0x5a],
);

impl DefaultSharedLibrary {
    const VTABLE: SharedLibraryVTable = SharedLibraryVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::add_ref,
                release: Self::release,
            },
            cast_as: Self::cast_as,
        },
        find_symbol: Self::find_symbol,
    };

    fn create(
        handle: SharedLibrary,
        scope: ComPtr<SlangUnknown>,
    ) -> ComPtr<SharedLibraryInterface> {
        let object = Box::into_raw(Box::new(Self {
            references: AtomicU32::new(1),
            interface: SharedLibraryInterface {
                vtable: &Self::VTABLE,
            },
            handle,
            _scope: scope,
        }));
        unsafe { ComPtr::from_owned(ptr::addr_of_mut!((*object).interface)) }
    }

    fn matches(uuid: SlangUuid) -> bool {
        matches!(
            uuid,
            SlangUnknown::UUID | SlangCastable::UUID | SharedLibraryInterface::UUID
        )
    }

    unsafe fn owner(this: *mut c_void) -> *mut Self {
        unsafe { this.cast::<u8>().sub(offset_of!(Self, interface)).cast() }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        if !Self::matches(unsafe { *uuid }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            out.write(this);
        }
        OK
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let object = unsafe { &*Self::owner(this) };
        object
            .references
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let owner = unsafe { Self::owner(this) };
        let count = unsafe { (*owner).references.fetch_sub(1, Ordering::SeqCst) }.wrapping_sub(1);
        if count == 0 {
            unsafe { drop(Box::from_raw(owner)) };
        }
        count
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        let uuid = unsafe { *uuid };
        if Self::matches(uuid) {
            this
        } else if uuid == DEFAULT_SHARED_LIBRARY_UUID {
            unsafe { Self::owner(this).cast() }
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn find_symbol(this: *mut c_void, name: *const c_char) -> *mut c_void {
        if name.is_null() {
            return ptr::null_mut();
        }
        let object = unsafe { &*Self::owner(this) };
        object.handle.symbol(unsafe { CStr::from_ptr(name) })
    }
}

pub struct ScopeSharedLibrary;

impl ScopeSharedLibrary {
    pub fn create(
        handle: SharedLibrary,
        scope: &ComPtr<SlangUnknown>,
    ) -> ComPtr<SharedLibraryInterface> {
        DefaultSharedLibrary::create(handle, scope.clone())
    }
}

impl ComPtr<SharedLibraryLoaderInterface> {
    /// Delegates to this loader for an unadorned path.
    ///
    /// # Safety
    ///
    /// The caller must trust the library and any code the platform loader runs.
    pub unsafe fn load_shared_library(
        &self,
        path: &CStr,
    ) -> Result<ComPtr<SharedLibraryInterface>, SlangResult> {
        assert!(!self.is_null());
        let raw = self.get();
        let mut library = ComPtr::default();
        let status =
            unsafe { ((*(*raw).vtable).load)(raw.cast(), path.as_ptr(), library.write_ref()) };
        if status < 0 { Err(status) } else { Ok(library) }
    }
}

impl ComPtr<SharedLibraryInterface> {
    pub fn find_symbol(&self, name: &CStr) -> *mut c_void {
        if self.is_null() {
            return ptr::null_mut();
        }
        let library = self.get();
        unsafe { ((*(*library).vtable).find_symbol)(library.cast(), name.as_ptr()) }
    }
}

/// Finds the path to the module containing an address.
///
/// # Safety
///
/// If the address belongs to a loaded module, the caller must keep that
/// module loaded for the duration of the call.
pub unsafe fn shared_library_file_name(symbol: *const c_void) -> Vec<u8> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleHandleExA,
        };
        let mut module = ptr::null_mut();
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        if unsafe { GetModuleHandleExA(flags, symbol.cast(), &mut module) } == 0 {
            return Vec::new();
        }
        return crate::platform::windows_module_file_name(module);
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "cygwin",
        target_vendor = "apple"
    ))]
    {
        let mut info = MaybeUninit::uninit();
        if unsafe { libc::dladdr(symbol, info.as_mut_ptr()) } == 0 {
            return Vec::new();
        }
        let info = unsafe { info.assume_init() };
        if info.dli_fname.is_null() {
            return Vec::new();
        }
        unsafe { CStr::from_ptr(info.dli_fname) }
            .to_bytes()
            .to_vec()
    }

    #[cfg(not(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_os = "cygwin",
        target_vendor = "apple"
    )))]
    {
        let _ = symbol;
        Vec::new()
    }
}

pub fn file_timestamp(path: &[u8]) -> u64 {
    if path.is_empty() {
        return 0;
    }
    let path = CString::new(c_string_prefix(path)).unwrap();
    #[cfg(any(unix, windows))]
    {
        let mut result = MaybeUninit::uninit();
        if unsafe { libc::stat(path.as_ptr(), result.as_mut_ptr()) } == 0 {
            return unsafe { result.assume_init() }.st_mtime as u64;
        }
        0
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        0
    }
}

/// Gets the filesystem modification stamp of the module containing an address.
///
/// # Safety
///
/// If the address belongs to a loaded module, the caller must keep that
/// module loaded for the duration of the call.
pub unsafe fn shared_library_timestamp(symbol: *const c_void) -> u64 {
    file_timestamp(&unsafe { shared_library_file_name(symbol) })
}
