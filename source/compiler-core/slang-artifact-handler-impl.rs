// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-handler-impl.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_void},
    mem::ManuallyDrop,
    ptr,
    sync::Arc,
};

use crate::{
    artifact_desc_util::{ArtifactKind, ArtifactPayload},
    artifact_helper::DefaultArtifactHelper,
    artifact_impl::{
        Artifact, ArtifactHandlerInterface, ArtifactHandlerVTable, ArtifactInterface, ArtifactKeep,
        ArtifactRepresentationInterface, ContainedKind, UNINITIALIZED,
    },
    artifact_representation_impl::{
        ExtFileArtifactRepresentationInterface, OsFileArtifactRepresentation,
        OsFileArtifactRepresentationInterface, OsFileKind,
    },
    artifact_util,
    blob::{SlangBlob, StringBlob},
    castable::{
        BoxValue, BoxValueInterface, BoxValueType, BoxValueVTable, ComPtr, NO_INTERFACE,
        SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown, SlangUnknownVTable,
        SlangUuid, artifact_castable,
    },
    file_system::{FileSystemPathKind, OsPathKind},
    include_system::{FAIL, OK, SlangResult},
    io,
    json_native::ConversionError,
    json_source_map_util,
    platform::{NOT_AVAILABLE, NOT_IMPLEMENTED, SharedLibrary},
    shared_library::{ScopeSharedLibrary, SharedLibraryInterface},
    source_map::SourceMap,
    string_util,
};

impl BoxValueType for SourceMap {
    const UUID: SlangUuid = SlangUuid::new(
        0x731383ea,
        0xe516,
        0x4cc3,
        [0xa6, 0xcf, 0x37, 0xd2, 0x8c, 0x24, 0x5c, 0x5e],
    );
}

// SourceMap is an internal object with language-specific layout. Use the
// same ABI slots as BoxValue but keep a distinct table to identify Rust storage.
static SOURCE_MAP_VTABLE: BoxValueVTable = BoxValue::<SourceMap>::VTABLE;

/// Boxes a Rust source map for conversion by artifact handlers.
pub fn box_source_map(map: SourceMap) -> ComPtr<BoxValueInterface> {
    unsafe { BoxValue::create_with_vtable(map, &SOURCE_MAP_VTABLE) }
}

// The default handler is stateless and its only instance is immutable.
unsafe impl Sync for ArtifactHandlerInterface {}

struct DefaultArtifactHandler;

impl DefaultArtifactHandler {
    const VTABLE: ArtifactHandlerVTable = ArtifactHandlerVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query_interface,
                add_ref: Self::constant_ref_count,
                release: Self::constant_ref_count,
            },
            cast_as: Self::cast_as,
        },
        expand_children: Self::expand_children,
        get_or_create_representation: Self::get_or_create_representation,
    };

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
            SlangUnknown::UUID | SlangCastable::UUID | ArtifactHandlerInterface::UUID
        ) {
            this
        } else {
            ptr::null_mut()
        }
    }

    unsafe extern "system" fn expand_children(
        _: *mut c_void,
        artifact: *mut ArtifactInterface,
    ) -> SlangResult {
        let vtable = unsafe { &*(*artifact).vtable };
        let previous = unsafe { (vtable.get_expand_children_result)(artifact.cast()) };
        if previous != UNINITIALIZED {
            return previous;
        }
        let artifact =
            ManuallyDrop::new(unsafe { ComPtr::<ArtifactInterface>::from_owned(artifact) });
        let kind = artifact.desc().kind;
        if kind == ArtifactKind::Container {
            return OK;
        }
        let raw = artifact.get();
        unsafe { (vtable.set_children)(raw.cast(), ptr::null(), 0) };
        if kind.is_derived_from(ArtifactKind::Container) {
            NOT_IMPLEMENTED
        } else {
            OK
        }
    }

    unsafe extern "system" fn get_or_create_representation(
        _: *mut c_void,
        raw: *mut ArtifactInterface,
        uuid: *const SlangUuid,
        keep: ArtifactKeep,
        out: *mut *mut SlangCastable,
    ) -> SlangResult {
        let artifact = ManuallyDrop::new(unsafe { ComPtr::<ArtifactInterface>::from_owned(raw) });
        let uuid = unsafe { *uuid };
        match convert(&artifact, uuid, keep) {
            Ok(mut representation) => {
                unsafe { out.write(representation.detach()) };
                OK
            }
            Err(status) => status,
        }
    }
}

pub fn default_artifact_handler() -> ComPtr<ArtifactHandlerInterface> {
    static HANDLER: ArtifactHandlerInterface = ArtifactHandlerInterface {
        vtable: &DefaultArtifactHandler::VTABLE,
    };
    unsafe { ComPtr::from_borrowed(ptr::from_ref(&HANDLER).cast_mut()) }
}

fn convert(
    artifact: &Artifact,
    uuid: SlangUuid,
    keep: ArtifactKeep,
) -> Result<ComPtr<SlangCastable>, SlangResult> {
    let representations = artifact_util::representations(artifact);
    for rep in &representations {
        if !rep.cast_as(&uuid).is_null() {
            return Ok(rep.as_ref().clone());
        }
    }
    for castable in &representations {
        let raw = castable.cast_interface::<ArtifactRepresentationInterface>();
        if raw.is_null() {
            continue;
        }
        let mut created = ComPtr::default();
        let result = unsafe {
            ((*(*raw).vtable).create_representation)(raw.cast(), &uuid, created.write_ref())
        };
        if result >= 0 {
            assert!(!created.is_null());
            return Ok(keep_representation(artifact, keep, created));
        }
    }

    let intermediate = keep.intermediate_keep();
    let representation = if uuid == SourceMap::UUID {
        let map = load_source_map(artifact, intermediate)?;
        from_unknown(box_source_map(map))
    } else if uuid == SharedLibraryInterface::UUID {
        from_unknown(load_shared_library(artifact)?)
    } else if uuid == OsFileArtifactRepresentationInterface::UUID {
        from_unknown(create_os_file(artifact, intermediate)?)
    } else if uuid == SlangBlob::UUID {
        let found = find_representation(artifact, &SourceMap::UUID);
        if found.is_null()
            || !representations.iter().any(|rep| {
                let raw = rep.get();
                !raw.is_null()
                    && unsafe { (*raw).vtable } == &raw const SOURCE_MAP_VTABLE.castable
                    && rep.cast_as(&SourceMap::UUID) == found
            })
        {
            return Err(NOT_AVAILABLE);
        }
        let map = found.cast::<SourceMap>();
        let bytes = json_source_map_util::write(unsafe { &*map }).map_err(conversion_status)?;
        from_unknown(StringBlob::create(&bytes))
    } else {
        return Err(NOT_AVAILABLE);
    };
    Ok(keep_representation(artifact, keep, representation))
}

fn keep_representation(
    artifact: &Artifact,
    keep: ArtifactKeep,
    representation: ComPtr<SlangCastable>,
) -> ComPtr<SlangCastable> {
    if keep.can_keep() {
        let raw = artifact.get();
        unsafe { ((*(*raw).vtable).add_representation)(raw.cast(), representation.get()) };
    }
    representation
}

fn from_unknown<I: SlangInterface>(mut interface: ComPtr<I>) -> ComPtr<SlangCastable> {
    let unknown = unsafe { ComPtr::<SlangUnknown>::from_owned(interface.detach().cast()) };
    artifact_castable(&unknown)
}

fn conversion_status(error: ConversionError) -> SlangResult {
    match error {
        ConversionError::Status(status) => status,
        ConversionError::Abort(_) => FAIL,
    }
}

fn load_source_map(artifact: &Artifact, keep: ArtifactKeep) -> Result<SourceMap, SlangResult> {
    let desc = artifact.desc();
    if !desc.kind.is_derived_from(ArtifactKind::Json)
        || !desc.payload.is_derived_from(ArtifactPayload::SourceMap)
    {
        return Err(FAIL);
    }
    let blob = artifact.load_blob(keep)?;
    let bytes = blob.buffer().ok_or(FAIL)?;
    let mut map = SourceMap::default();
    json_source_map_util::read(Arc::from(bytes), &mut map).map_err(conversion_status)?;
    Ok(map)
}

fn find_representation(artifact: &Artifact, uuid: &SlangUuid) -> *mut c_void {
    let raw = artifact.get();
    unsafe {
        ((*(*raw).vtable).find_representation)(raw.cast(), ContainedKind::Representation, uuid)
    }
}

fn find_os_path(artifact: &Artifact) -> Option<Vec<u8>> {
    let path_rep = find_representation(artifact, &ExtFileArtifactRepresentationInterface::UUID)
        .cast::<ExtFileArtifactRepresentationInterface>();
    if path_rep.is_null() {
        return None;
    }
    let path_rep = unsafe { ComPtr::from_borrowed(path_rep) };
    let raw = path_rep.get();
    let vtable = unsafe { &*(*raw).vtable };
    let file_system = unsafe { (vtable.get_file_system)(raw.cast()) };
    if file_system.is_null() {
        return None;
    }
    let file_system =
        unsafe { ComPtr::<crate::file_system::SlangFileSystemExt>::from_borrowed(file_system) };
    let kind = file_system.os_path_kind();
    if kind == OsPathKind::None {
        return None;
    }
    let path = unsafe { (vtable.path.get_path)(raw.cast()) };
    if path.is_null() {
        return None;
    }
    let path = unsafe { CStr::from_ptr(path) }.to_owned();
    if kind == OsPathKind::Direct {
        Some(path.into_bytes())
    } else {
        let (status, blob) = file_system.get_path(FileSystemPathKind::OperatingSystem, &path);
        if status >= 0 {
            Some(string_util::get_string(blob.buffer()))
        } else {
            None
        }
    }
}

fn create_os_file(
    artifact: &Artifact,
    keep: ArtifactKeep,
) -> Result<ComPtr<OsFileArtifactRepresentationInterface>, SlangResult> {
    if let Some(path) = find_os_path(artifact).filter(|bytes| !bytes.is_empty()) {
        let representation =
            OsFileArtifactRepresentation::create(OsFileKind::REFERENCE, &path, &ComPtr::default());
        let raw = representation.get();
        if unsafe { ((*(*raw).vtable).path.representation.exists)(raw.cast()) } {
            return Ok(representation);
        }
    }

    let blob = artifact.load_blob(keep.intermediate_keep())?;
    let name = artifact_util::find_name(artifact);
    let lock_file = DefaultArtifactHelper::create_lock_file(&name)?;
    let base = lock_file.path().ok_or(FAIL)?.to_bytes();
    let mut path = Vec::new();
    let status = artifact_util::calc_path(artifact, base, &mut path);
    if status < 0 {
        return Err(status);
    }
    let status = io::write_all_bytes(&path, blob.buffer().unwrap_or_default());
    if status < 0 {
        return Err(status);
    }
    if artifact.desc().kind == ArtifactKind::Executable {
        let status = io::make_executable(&path);
        if status < 0 {
            return Err(status);
        }
    }
    if path == base {
        Ok(lock_file)
    } else {
        Ok(OsFileArtifactRepresentation::create(
            OsFileKind::OWNED,
            &path,
            &lock_file,
        ))
    }
}

fn load_shared_library(artifact: &Artifact) -> Result<ComPtr<SharedLibraryInterface>, SlangResult> {
    let desc = artifact.desc();
    if (!desc.kind.is_derived_from(ArtifactKind::HostCallable)
        && !desc.kind.is_derived_from(ArtifactKind::SharedLibrary))
        || !desc.payload.is_derived_from(ArtifactPayload::CPULike)
    {
        return Err(FAIL);
    }

    let raw = artifact.get();
    let mut file: ComPtr<OsFileArtifactRepresentationInterface> = ComPtr::default();
    let status = unsafe {
        ((*(*raw).vtable).require_file)(raw.cast(), ArtifactKeep::Yes, file.write_ref().cast())
    };
    if status < 0 {
        return Err(status);
    }
    let path = file.path().ok_or(FAIL)?;
    let handle = unsafe { SharedLibrary::load_platform(path) }.map_err(|_| FAIL)?;
    let scope = unsafe { ComPtr::<SlangUnknown>::from_owned(file.detach().cast()) };
    Ok(ScopeSharedLibrary::create(handle, &scope))
}
