// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-representation-impl.{h,cpp}
// and slang-artifact-representation.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    any::Any,
    ffi::{CString, c_char, c_void},
    mem::offset_of,
    ptr,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicI32, AtomicU32, Ordering},
    },
};

use crate::{
    artifact_impl::{ArtifactRepresentationInterface, ArtifactRepresentationVTable},
    blob::SlangBlob,
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid, get_castable,
    },
    file_system::{OsFileSystem, SlangFileSystemExt},
    include_system::{OK, PathType, SlangResult},
    platform::NOT_AVAILABLE,
    source_loc::{PathInfo, c_string_prefix},
    string_util,
};

#[repr(C)]
pub struct PathArtifactRepresentationVTable {
    pub representation: ArtifactRepresentationVTable,
    pub get_path: unsafe extern "system" fn(*mut c_void) -> *const c_char,
    pub get_path_type: unsafe extern "system" fn(*mut c_void) -> u32,
    pub get_unique_identity: unsafe extern "system" fn(*mut c_void) -> *const c_char,
}

#[repr(C)]
pub struct PathArtifactRepresentationInterface {
    pub vtable: *const PathArtifactRepresentationVTable,
}

unsafe impl SlangInterface for PathArtifactRepresentationInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0xcb1c188c,
        0x7e48,
        0x43eb,
        [0xb0, 0x9a, 0xa1, 0x6e, 0xef, 0xd4, 0x9b, 0xef],
    );
}

#[repr(C)]
pub struct ExtFileArtifactRepresentationVTable {
    pub path: PathArtifactRepresentationVTable,
    pub get_file_system: unsafe extern "system" fn(*mut c_void) -> *mut SlangFileSystemExt,
}

#[repr(C)]
pub struct ExtFileArtifactRepresentationInterface {
    pub vtable: *const ExtFileArtifactRepresentationVTable,
}

unsafe impl SlangInterface for ExtFileArtifactRepresentationInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0xacd65576,
        0xb09d,
        0x4ac9,
        [0xa5, 0x93, 0xeb, 0xf8, 0x9b, 0xd7, 0x11, 0xfd],
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct OsFileKind(i32);

impl OsFileKind {
    pub const REFERENCE: Self = Self(0);
    pub const NAME_ONLY: Self = Self(1);
    pub const OWNED: Self = Self(2);
    pub const LOCK: Self = Self(3);
    pub const COUNT_OF: Self = Self(4);

    pub fn is_owned(self) -> bool {
        self.0 >= Self::OWNED.0
    }
}

#[repr(C)]
pub struct OsFileArtifactRepresentationVTable {
    pub path: PathArtifactRepresentationVTable,
    pub get_kind: unsafe extern "system" fn(*mut c_void) -> OsFileKind,
    pub disown: unsafe extern "system" fn(*mut c_void),
    pub get_lock_file:
        unsafe extern "system" fn(*mut c_void) -> *mut OsFileArtifactRepresentationInterface,
}

#[repr(C)]
pub struct OsFileArtifactRepresentationInterface {
    pub vtable: *const OsFileArtifactRepresentationVTable,
}

unsafe impl SlangInterface for OsFileArtifactRepresentationInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0xc7d7d3a4,
        0x8683,
        0x44b5,
        [0x87, 0x96, 0xdf, 0xba, 0x9b, 0xc3, 0xf1, 0x7b],
    );
}

enum Storage {
    Os {
        kind: AtomicI32,
        lock_file: ComPtr<OsFileArtifactRepresentationInterface>,
    },
    Extended(ComPtr<SlangFileSystemExt>),
    Source(ComPtr<SlangBlob>),
    Object {
        type_uuid: SlangUuid,
        value: Option<Rc<dyn Any>>,
    },
}

#[repr(C)]
struct Representation {
    references: AtomicU32,
    interface: ArtifactRepresentationInterface,
    path: CString,
    identity: OnceLock<CString>,
    storage: Storage,
}

impl Representation {
    const VTABLE: ArtifactRepresentationVTable = ArtifactRepresentationVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::add_ref,
                release: Self::release,
            },
            cast_as: Self::cast_as,
        },
        create_representation: Self::create_representation,
        exists: Self::exists,
    };
    const PATH_VTABLE: PathArtifactRepresentationVTable = PathArtifactRepresentationVTable {
        representation: Self::VTABLE,
        get_path: Self::get_path,
        get_path_type: Self::get_path_type,
        get_unique_identity: Self::get_unique_identity,
    };
    const EXTENDED_VTABLE: ExtFileArtifactRepresentationVTable =
        ExtFileArtifactRepresentationVTable {
            path: Self::PATH_VTABLE,
            get_file_system: Self::get_file_system,
        };
    const OS_VTABLE: OsFileArtifactRepresentationVTable = OsFileArtifactRepresentationVTable {
        path: Self::PATH_VTABLE,
        get_kind: Self::get_kind,
        disown: Self::disown,
        get_lock_file: Self::get_lock_file,
    };

    fn create<I: SlangInterface>(
        storage: Storage,
        path: &[u8],
        identity: Option<&[u8]>,
    ) -> ComPtr<I> {
        let vtable = match &storage {
            Storage::Os { .. } => &Self::OS_VTABLE.path.representation,
            Storage::Extended(_) => &Self::EXTENDED_VTABLE.path.representation,
            Storage::Source(_) => &Self::PATH_VTABLE.representation,
            Storage::Object { .. } => &Self::VTABLE,
        };
        let identity = identity.map_or_else(OnceLock::new, |bytes| OnceLock::from(c_path(bytes)));
        let object = Box::into_raw(Box::new(Self {
            references: AtomicU32::new(1),
            interface: ArtifactRepresentationInterface { vtable },
            path: c_path(path),
            identity,
            storage,
        }));
        unsafe { ComPtr::from_owned(ptr::addr_of_mut!((*object).interface).cast()) }
    }

    fn supports(&self, uuid: SlangUuid) -> bool {
        match uuid {
            SlangUnknown::UUID | SlangCastable::UUID | ArtifactRepresentationInterface::UUID => {
                true
            }
            PathArtifactRepresentationInterface::UUID => {
                !matches!(self.storage, Storage::Object { .. })
            }
            OsFileArtifactRepresentationInterface::UUID => {
                matches!(self.storage, Storage::Os { .. })
            }
            ExtFileArtifactRepresentationInterface::UUID => {
                matches!(self.storage, Storage::Extended(_))
            }
            _ => false,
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
        let object = unsafe { &*Self::owner(this) };
        if !object.supports(unsafe { *uuid }) {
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
        let owner = unsafe { Self::owner(this) };
        let object = unsafe { &*owner };
        let uuid = unsafe { *uuid };
        if object.supports(uuid) {
            return this;
        }
        if let Storage::Object { type_uuid, value } = &object.storage {
            if uuid == ObjectArtifactRepresentation::UUID {
                return owner.cast();
            }
            if uuid == *type_uuid
                && let Some(value) = value
            {
                return Rc::as_ptr(value).cast::<c_void>().cast_mut();
            }
        }
        ptr::null_mut()
    }

    unsafe extern "system" fn create_representation(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut SlangCastable,
    ) -> SlangResult {
        if unsafe { *uuid } != SlangBlob::UUID {
            return NOT_AVAILABLE;
        }
        let object = unsafe { &*Self::owner(this) };
        let (status, blob) = match &object.storage {
            Storage::Os { kind, .. }
                if OsFileKind(kind.load(Ordering::Relaxed)) == OsFileKind::NAME_ONLY =>
            {
                return NOT_AVAILABLE;
            }
            Storage::Os { .. } => object.load_file(&OsFileSystem::ext_singleton()),
            Storage::Extended(file_system) => object.load_file(file_system),
            Storage::Source(blob) => (OK, blob.clone()),
            Storage::Object { .. } => return NOT_AVAILABLE,
        };
        if status < 0 {
            return status;
        }
        if blob.is_null() {
            return NOT_AVAILABLE;
        }
        let mut blob = blob;
        let unknown = unsafe { ComPtr::<SlangUnknown>::from_owned(blob.detach().cast()) };
        let mut castable = get_castable(&unknown);
        unsafe { out.write(castable.detach()) };
        OK
    }

    fn load_file(
        &self,
        file_system: &ComPtr<SlangFileSystemExt>,
    ) -> (SlangResult, ComPtr<SlangBlob>) {
        let raw = file_system.get();
        let mut blob = ComPtr::default();
        let status = unsafe {
            ((*(*raw).vtable).load.load_file)(raw.cast(), self.path.as_ptr(), blob.write_ref())
        };
        (status, blob)
    }

    unsafe extern "system" fn exists(this: *mut c_void) -> bool {
        let object = unsafe { &*Self::owner(this) };
        let file_system = match &object.storage {
            Storage::Os { kind, .. } => {
                if OsFileKind(kind.load(Ordering::Relaxed)) == OsFileKind::NAME_ONLY {
                    return true;
                }
                OsFileSystem::ext_singleton()
            }
            Storage::Extended(file_system) => file_system.clone(),
            Storage::Source(_) => return false,
            Storage::Object { value, .. } => return value.is_some(),
        };
        let mut kind = PathType::Directory as u32;
        file_system.get_raw_path_type(&object.path, &mut kind) >= 0 && kind == PathType::File as u32
    }

    unsafe extern "system" fn get_path(this: *mut c_void) -> *const c_char {
        unsafe { (*Self::owner(this)).path.as_ptr() }
    }

    unsafe extern "system" fn get_path_type(_: *mut c_void) -> u32 {
        PathType::File as u32
    }

    unsafe extern "system" fn get_unique_identity(this: *mut c_void) -> *const c_char {
        let object = unsafe { &*Self::owner(this) };
        if let Some(identity) = object.identity.get() {
            return identity.as_ptr();
        }
        let file_system = match &object.storage {
            Storage::Os { .. } => OsFileSystem::ext_singleton(),
            Storage::Extended(file_system) => file_system.clone(),
            _ => return ptr::null(),
        };
        let (status, identity) = file_system.get_file_unique_identity(&object.path);
        if status < 0 {
            return ptr::null();
        }
        let Some(bytes) =
            string_util::get_slice(identity.buffer()).filter(|bytes| !bytes.is_empty())
        else {
            return ptr::null();
        };
        object.identity.get_or_init(|| c_path(bytes)).as_ptr()
    }

    unsafe extern "system" fn get_kind(this: *mut c_void) -> OsFileKind {
        let object = unsafe { &*Self::owner(this) };
        let Storage::Os { kind, .. } = &object.storage else {
            unreachable!("non-OS file in the OS representation vtable")
        };
        OsFileKind(kind.load(Ordering::Relaxed))
    }

    unsafe extern "system" fn disown(this: *mut c_void) {
        let object = unsafe { &*Self::owner(this) };
        let Storage::Os { kind, .. } = &object.storage else {
            unreachable!("non-OS file in the OS representation vtable")
        };
        let value = kind.load(Ordering::Relaxed);
        if OsFileKind(value).is_owned() {
            kind.store(OsFileKind::REFERENCE.0, Ordering::Relaxed);
        }
    }

    unsafe extern "system" fn get_file_system(this: *mut c_void) -> *mut SlangFileSystemExt {
        let object = unsafe { &*Self::owner(this) };
        let Storage::Extended(file_system) = &object.storage else {
            unreachable!("non-extended file in the extended representation vtable")
        };
        file_system.get()
    }

    unsafe extern "system" fn get_lock_file(
        this: *mut c_void,
    ) -> *mut OsFileArtifactRepresentationInterface {
        let object = unsafe { &*Self::owner(this) };
        let Storage::Os { lock_file, .. } = &object.storage else {
            unreachable!("non-OS file in the OS representation vtable")
        };
        lock_file.get()
    }
}

impl Drop for Representation {
    fn drop(&mut self) {
        if let Storage::Os { kind, .. } = &self.storage
            && OsFileKind(kind.load(Ordering::Relaxed)).is_owned()
        {
            // Remove the file while its lock artifact still owns the temporary name.
            let file_system = OsFileSystem::mutable_singleton();
            let raw = file_system.get();
            unsafe {
                ((*(*raw).vtable).remove)(raw.cast(), self.path.as_ptr());
            }
        }
    }
}

pub struct OsFileArtifactRepresentation;

impl OsFileArtifactRepresentation {
    pub fn create(
        kind: OsFileKind,
        path: &[u8],
        lock_file: &ComPtr<OsFileArtifactRepresentationInterface>,
    ) -> ComPtr<OsFileArtifactRepresentationInterface> {
        Representation::create(
            Storage::Os {
                kind: AtomicI32::new(kind.0),
                lock_file: lock_file.clone(),
            },
            path,
            None,
        )
    }
}

pub struct ExtFileArtifactRepresentation;

impl ExtFileArtifactRepresentation {
    pub fn create(
        path: &[u8],
        file_system: &ComPtr<SlangFileSystemExt>,
    ) -> ComPtr<ExtFileArtifactRepresentationInterface> {
        assert!(!file_system.is_null());
        Representation::create(Storage::Extended(file_system.clone()), path, None)
    }
}

pub struct SourceBlobWithPathInfoArtifactRepresentation;

impl SourceBlobWithPathInfoArtifactRepresentation {
    pub fn create(
        path_info: &PathInfo,
        blob: &ComPtr<SlangBlob>,
    ) -> ComPtr<PathArtifactRepresentationInterface> {
        let identity = path_info
            .has_unique_identity()
            .then_some(path_info.unique_identity.as_slice());
        Representation::create(Storage::Source(blob.clone()), path_info.name(), identity)
    }
}

pub struct ObjectArtifactRepresentation;

impl ObjectArtifactRepresentation {
    pub const UUID: SlangUuid = SlangUuid::new(
        0xb9d5af57,
        0x725b,
        0x45f8,
        [0xac, 0xed, 0x18, 0xf4, 0xa8, 0x4b, 0xf4, 0x73],
    );

    /// # Safety
    ///
    /// The value must have the layout and lifetime promised by type_uuid.
    /// If that UUID identifies an interface, the value must expose its COM vtable.
    pub unsafe fn create(
        type_uuid: SlangUuid,
        value: Option<Rc<dyn Any>>,
    ) -> ComPtr<ArtifactRepresentationInterface> {
        Representation::create(Storage::Object { type_uuid, value }, b"", None)
    }
}

fn c_path(path: &[u8]) -> CString {
    CString::new(c_string_prefix(path)).unwrap()
}

impl ComPtr<OsFileArtifactRepresentationInterface> {
    pub fn path(&self) -> Option<&std::ffi::CStr> {
        let raw = self.get();
        if raw.is_null() {
            return None;
        }
        let path = unsafe { ((*(*raw).vtable).path.get_path)(raw.cast()) };
        if path.is_null() {
            None
        } else {
            Some(unsafe { std::ffi::CStr::from_ptr(path) })
        }
    }

    pub fn kind(&self) -> Option<OsFileKind> {
        let raw = self.get();
        if raw.is_null() {
            return None;
        }
        Some(unsafe { ((*(*raw).vtable).get_kind)(raw.cast()) })
    }

    pub fn lock_file(&self) -> ComPtr<OsFileArtifactRepresentationInterface> {
        let raw = self.get();
        if raw.is_null() {
            return ComPtr::default();
        }
        let lock_file = unsafe { ((*(*raw).vtable).get_lock_file)(raw.cast()) };
        unsafe { ComPtr::from_borrowed(lock_file) }
    }

    pub fn disown(&self) {
        let raw = self.get();
        if !raw.is_null() {
            unsafe { ((*(*raw).vtable).disown)(raw.cast()) };
        }
    }
}
