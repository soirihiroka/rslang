// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-helper.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_char, c_void},
    mem::ManuallyDrop,
    ptr, slice,
};

use crate::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload, ArtifactStyle},
    artifact_impl::{Artifact, ArtifactInterface, ArtifactSlice},
    artifact_representation_impl::{
        ExtFileArtifactRepresentation, ExtFileArtifactRepresentationInterface,
        OsFileArtifactRepresentation, OsFileArtifactRepresentationInterface, OsFileKind,
    },
    artifact_util,
    blob::{SlangBlob, StringBlob},
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid, get_castable,
    },
    file_system::SlangFileSystemExt,
    include_system::{OK, SlangResult},
    io,
};

#[repr(C)]
pub struct StringSliceAbi {
    start: *const c_char,
    end: *const c_char,
}

impl StringSliceAbi {
    fn new(bytes: &'static [u8]) -> Self {
        Self {
            start: bytes.as_ptr().cast(),
            end: bytes.as_ptr().wrapping_add(bytes.len()).cast(),
        }
    }
}

#[cfg(target_env = "msvc")]
pub type MemberResultWithArg<T, A> = unsafe extern "system" fn(*mut c_void, *mut T, A) -> *mut T;
#[cfg(not(target_env = "msvc"))]
pub type MemberResultWithArg<T, A> = unsafe extern "system" fn(*mut c_void, A) -> T;

#[repr(C)]
pub struct ArtifactHelperVTable {
    pub castable: SlangCastableVTable,
    pub create_artifact: unsafe extern "system" fn(
        *mut c_void,
        *const ArtifactDesc,
        *const c_char,
        *mut *mut ArtifactInterface,
    ) -> SlangResult,
    pub get_kind_parent: unsafe extern "system" fn(*mut c_void, ArtifactKind) -> ArtifactKind,
    pub get_kind_name: MemberResultWithArg<StringSliceAbi, ArtifactKind>,
    pub is_kind_derived_from:
        unsafe extern "system" fn(*mut c_void, ArtifactKind, ArtifactKind) -> bool,
    pub get_payload_parent:
        unsafe extern "system" fn(*mut c_void, ArtifactPayload) -> ArtifactPayload,
    pub get_payload_name: MemberResultWithArg<StringSliceAbi, ArtifactPayload>,
    pub is_payload_derived_from:
        unsafe extern "system" fn(*mut c_void, ArtifactPayload, ArtifactPayload) -> bool,
    pub get_style_parent: unsafe extern "system" fn(*mut c_void, ArtifactStyle) -> ArtifactStyle,
    pub get_style_name: MemberResultWithArg<StringSliceAbi, ArtifactStyle>,
    pub is_style_derived_from:
        unsafe extern "system" fn(*mut c_void, ArtifactStyle, ArtifactStyle) -> bool,
    pub create_lock_file: unsafe extern "system" fn(
        *mut c_void,
        *const ArtifactSlice<c_char>,
        *mut *mut OsFileArtifactRepresentationInterface,
    ) -> SlangResult,
    pub calc_artifact_desc_path: unsafe extern "system" fn(
        *mut c_void,
        *const ArtifactDesc,
        *const c_char,
        *mut *mut SlangBlob,
    ) -> SlangResult,
    pub calc_artifact_path: unsafe extern "system" fn(
        *mut c_void,
        *mut ArtifactInterface,
        *const c_char,
        *mut *mut SlangBlob,
    ) -> SlangResult,
    pub make_desc_for_compile_target: MemberResultWithArg<ArtifactDesc, i32>,
    pub get_castable:
        unsafe extern "system" fn(*mut c_void, *mut SlangUnknown, *mut *mut SlangCastable),
    pub create_os_file_representation: unsafe extern "system" fn(
        *mut c_void,
        OsFileKind,
        *const ArtifactSlice<c_char>,
        *mut OsFileArtifactRepresentationInterface,
        *mut *mut OsFileArtifactRepresentationInterface,
    ) -> SlangResult,
    pub create_ext_file_representation: unsafe extern "system" fn(
        *mut c_void,
        *const ArtifactSlice<c_char>,
        *mut SlangFileSystemExt,
        *mut *mut ExtFileArtifactRepresentationInterface,
    ) -> SlangResult,
    pub create_os_file_artifact: unsafe extern "system" fn(
        *mut c_void,
        *const ArtifactDesc,
        *const ArtifactSlice<c_char>,
        *mut *mut ArtifactInterface,
    ) -> SlangResult,
}

#[repr(C)]
pub struct ArtifactHelperInterface {
    pub vtable: *const ArtifactHelperVTable,
}

unsafe impl SlangInterface for ArtifactHelperInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x882b25d7,
        0xe300,
        0x4b20,
        [0xbe, 0x0b, 0x26, 0xd2, 0x52, 0x3e, 0x70, 0x20],
    );
}

// Only the singleton stores this interface as a static object.
unsafe impl Sync for ArtifactHelperInterface {}

macro_rules! hierarchy_methods {
    ($kind:ty, $parent:ident, $name:ident, $derived:ident) => {
        unsafe extern "system" fn $parent(_: *mut c_void, value: $kind) -> $kind {
            value.parent()
        }

        #[cfg(not(target_env = "msvc"))]
        unsafe extern "system" fn $name(_: *mut c_void, value: $kind) -> StringSliceAbi {
            StringSliceAbi::new(value.name())
        }

        #[cfg(target_env = "msvc")]
        unsafe extern "system" fn $name(
            _: *mut c_void,
            out: *mut StringSliceAbi,
            value: $kind,
        ) -> *mut StringSliceAbi {
            unsafe { out.write(StringSliceAbi::new(value.name())) };
            out
        }

        unsafe extern "system" fn $derived(_: *mut c_void, value: $kind, base: $kind) -> bool {
            value.is_derived_from(base)
        }
    };
}

pub struct DefaultArtifactHelper;

impl DefaultArtifactHelper {
    const VTABLE: ArtifactHelperVTable = ArtifactHelperVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::constant_ref_count,
                release: Self::constant_ref_count,
            },
            cast_as: Self::cast_as,
        },
        create_artifact: Self::create_artifact,
        get_kind_parent: Self::get_kind_parent,
        get_kind_name: Self::get_kind_name,
        is_kind_derived_from: Self::is_kind_derived_from,
        get_payload_parent: Self::get_payload_parent,
        get_payload_name: Self::get_payload_name,
        is_payload_derived_from: Self::is_payload_derived_from,
        get_style_parent: Self::get_style_parent,
        get_style_name: Self::get_style_name,
        is_style_derived_from: Self::is_style_derived_from,
        create_lock_file: Self::create_lock_file_abi,
        calc_artifact_desc_path: Self::calc_artifact_desc_path,
        calc_artifact_path: Self::calc_artifact_path,
        make_desc_for_compile_target: Self::make_desc_for_compile_target,
        get_castable: Self::get_castable,
        create_os_file_representation: Self::create_os_file_representation,
        create_ext_file_representation: Self::create_ext_file_representation,
        create_os_file_artifact: Self::create_os_file_artifact,
    };

    pub fn singleton() -> ComPtr<ArtifactHelperInterface> {
        static INSTANCE: ArtifactHelperInterface = ArtifactHelperInterface {
            vtable: &DefaultArtifactHelper::VTABLE,
        };
        unsafe { ComPtr::from_borrowed(ptr::from_ref(&INSTANCE).cast_mut()) }
    }

    unsafe extern "system" fn constant_ref_count(_: *mut c_void) -> u32 {
        1
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> SlangResult {
        let result = unsafe { Self::cast_as(this, uuid) };
        if result.is_null() {
            return NO_INTERFACE;
        }
        unsafe { out.write(result) };
        OK
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, uuid: *const SlangUuid) -> *mut c_void {
        if matches!(
            unsafe { *uuid },
            SlangUnknown::UUID | ArtifactHelperInterface::UUID
        ) {
            this
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn create_artifact(
        _: *mut c_void,
        desc: *const ArtifactDesc,
        name: *const c_char,
        out: *mut *mut ArtifactInterface,
    ) -> SlangResult {
        let desc = unsafe { *desc };
        let mut artifact = if name.is_null() {
            Artifact::new(desc)
        } else {
            Artifact::named(desc, unsafe { CStr::from_ptr(name) }.to_bytes())
        };
        unsafe { out.write(artifact.detach()) };
        OK
    }

    hierarchy_methods!(
        ArtifactKind,
        get_kind_parent,
        get_kind_name,
        is_kind_derived_from
    );
    hierarchy_methods!(
        ArtifactPayload,
        get_payload_parent,
        get_payload_name,
        is_payload_derived_from
    );
    hierarchy_methods!(
        ArtifactStyle,
        get_style_parent,
        get_style_name,
        is_style_derived_from
    );

    pub fn create_lock_file(
        name: &[u8],
    ) -> Result<ComPtr<OsFileArtifactRepresentationInterface>, SlangResult> {
        let path = io::generate_temporary(if name.is_empty() { b"unknown" } else { name })?;
        Ok(OsFileArtifactRepresentation::create(
            OsFileKind::LOCK,
            &path,
            &ComPtr::default(),
        ))
    }

    unsafe extern "system" fn create_lock_file_abi(
        _: *mut c_void,
        name: *const ArtifactSlice<c_char>,
        out: *mut *mut OsFileArtifactRepresentationInterface,
    ) -> SlangResult {
        let name = unsafe { slice_bytes(*name) };
        match Self::create_lock_file(name) {
            Ok(mut artifact) => {
                unsafe { out.write(artifact.detach()) };
                OK
            }
            Err(status) => status,
        }
    }

    unsafe extern "system" fn calc_artifact_desc_path(
        _: *mut c_void,
        desc: *const ArtifactDesc,
        base: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let mut path = Vec::new();
        let status = unsafe { (*desc).calc_path(c_bytes(base), &mut path) };
        if status < 0 {
            return status;
        }
        unsafe { out.write(StringBlob::move_create(&mut path).detach()) };
        OK
    }

    unsafe extern "system" fn calc_artifact_path(
        _: *mut c_void,
        artifact: *mut ArtifactInterface,
        base: *const c_char,
        out: *mut *mut SlangBlob,
    ) -> SlangResult {
        let artifact = ManuallyDrop::new(unsafe { ComPtr::from_owned(artifact) });
        let mut path = Vec::new();
        let status = artifact_util::calc_path(&artifact, unsafe { c_bytes(base) }, &mut path);
        if status < 0 {
            return status;
        }
        unsafe { out.write(StringBlob::move_create(&mut path).detach()) };
        OK
    }

    #[cfg(not(target_env = "msvc"))]
    unsafe extern "system" fn make_desc_for_compile_target(
        _: *mut c_void,
        target: i32,
    ) -> ArtifactDesc {
        ArtifactDesc::for_compile_target(target)
    }

    #[cfg(target_env = "msvc")]
    unsafe extern "system" fn make_desc_for_compile_target(
        _: *mut c_void,
        out: *mut ArtifactDesc,
        target: i32,
    ) -> *mut ArtifactDesc {
        unsafe { out.write(ArtifactDesc::for_compile_target(target)) };
        out
    }

    unsafe extern "system" fn get_castable(
        _: *mut c_void,
        unknown: *mut SlangUnknown,
        out: *mut *mut SlangCastable,
    ) {
        let unknown = ManuallyDrop::new(unsafe { ComPtr::from_owned(unknown) });
        unsafe { out.write(get_castable(&unknown).detach()) };
    }

    unsafe extern "system" fn create_os_file_representation(
        _: *mut c_void,
        kind: OsFileKind,
        path: *const ArtifactSlice<c_char>,
        lock_file: *mut OsFileArtifactRepresentationInterface,
        out: *mut *mut OsFileArtifactRepresentationInterface,
    ) -> SlangResult {
        let lock_file = ManuallyDrop::new(unsafe { ComPtr::from_owned(lock_file) });
        let mut representation =
            OsFileArtifactRepresentation::create(kind, unsafe { slice_bytes(*path) }, &lock_file);
        unsafe { out.write(representation.detach()) };
        OK
    }

    unsafe extern "system" fn create_ext_file_representation(
        _: *mut c_void,
        path: *const ArtifactSlice<c_char>,
        file_system: *mut SlangFileSystemExt,
        out: *mut *mut ExtFileArtifactRepresentationInterface,
    ) -> SlangResult {
        let file_system = ManuallyDrop::new(unsafe { ComPtr::from_owned(file_system) });
        let mut representation =
            ExtFileArtifactRepresentation::create(unsafe { slice_bytes(*path) }, &file_system);
        unsafe { out.write(representation.detach()) };
        OK
    }

    unsafe extern "system" fn create_os_file_artifact(
        _: *mut c_void,
        desc: *const ArtifactDesc,
        path: *const ArtifactSlice<c_char>,
        out: *mut *mut ArtifactInterface,
    ) -> SlangResult {
        let mut artifact = Artifact::new(unsafe { *desc });
        let representation = OsFileArtifactRepresentation::create(
            OsFileKind::REFERENCE,
            unsafe { slice_bytes(*path) },
            &ComPtr::default(),
        );
        let raw = artifact.get();
        unsafe {
            ((*(*raw).vtable).add_representation)(raw.cast(), representation.get().cast());
            out.write(artifact.detach());
        }
        OK
    }
}

unsafe fn slice_bytes<'a>(data: ArtifactSlice<c_char>) -> &'a [u8] {
    if data.count <= 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(data.data.cast(), data.count as usize) }
    }
}

unsafe fn c_bytes<'a>(data: *const c_char) -> &'a [u8] {
    if data.is_null() {
        &[]
    } else {
        unsafe { CStr::from_ptr(data) }.to_bytes()
    }
}
