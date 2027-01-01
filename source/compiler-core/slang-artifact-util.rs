// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_void},
    ptr,
    rc::Rc,
    slice,
};

use crate::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_impl::{
        Artifact, ArtifactInterface, ArtifactSlice, MemberResult, associated_snapshot,
        child_snapshot, representation_snapshot,
    },
    artifact_representation_impl::{
        ExtFileArtifactRepresentationInterface, PathArtifactRepresentationInterface,
    },
    castable::{ComPtr, SlangCastable, SlangInterface},
    include_system::{OK, PathType, SlangResult},
    io,
    source_loc::c_string_prefix,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FindStyle {
    SelfOnly,
    SelfOrChildren,
    Recursive,
    Children,
    ChildrenRecursive,
}

impl FindStyle {
    fn includes_self(self) -> bool {
        matches!(self, Self::SelfOnly | Self::SelfOrChildren)
    }

    fn includes_children(self) -> bool {
        self != Self::SelfOnly
    }

    fn is_recursive(self) -> bool {
        matches!(self, Self::Recursive | Self::ChildrenRecursive)
    }
}

pub(crate) unsafe fn member_result<T>(this: *mut c_void, method: MemberResult<T>) -> T {
    #[cfg(not(target_env = "msvc"))]
    unsafe {
        method(this)
    }
    #[cfg(target_env = "msvc")]
    {
        let mut out = std::mem::MaybeUninit::uninit();
        unsafe {
            method(this, out.as_mut_ptr());
            out.assume_init()
        }
    }
}

unsafe fn retain_slice<I: SlangInterface>(slice: ArtifactSlice<*mut I>) -> Vec<Rc<ComPtr<I>>> {
    if slice.count <= 0 {
        return Vec::new();
    }
    // A foreign artifact lends its elements until mutation. Copy the raw
    // array before retaining any element through its foreign vtable.
    let pointers = unsafe { slice::from_raw_parts(slice.data, slice.count as usize) }.to_vec();
    pointers
        .into_iter()
        .map(|pointer| Rc::new(unsafe { ComPtr::from_borrowed(pointer) }))
        .collect()
}

pub(crate) fn representations(artifact: &Artifact) -> Vec<Rc<ComPtr<SlangCastable>>> {
    if let Some(representations) = representation_snapshot(artifact) {
        return representations;
    }
    let raw = artifact.get();
    assert!(!raw.is_null());
    let slice = unsafe { member_result(raw.cast(), (*(*raw).vtable).get_representations) };
    unsafe { retain_slice(slice) }
}

pub fn children(artifact: &Artifact) -> Vec<Rc<Artifact>> {
    let raw = artifact.get();
    assert!(!raw.is_null());
    let vtable = unsafe { &*(*raw).vtable };
    if let Some(children) = child_snapshot(artifact) {
        return children;
    }
    let slice = unsafe { member_result(raw.cast(), vtable.get_children) };
    unsafe { retain_slice(slice) }
}

pub fn associated(artifact: &Artifact) -> Vec<Rc<Artifact>> {
    if let Some(items) = associated_snapshot(artifact) {
        return items;
    }
    let raw = artifact.get();
    assert!(!raw.is_null());
    let slice = unsafe { member_result(raw.cast(), (*(*raw).vtable).get_associated) };
    unsafe { retain_slice(slice) }
}

pub fn name(artifact: &Artifact) -> Option<Vec<u8>> {
    let raw = artifact.get();
    assert!(!raw.is_null());
    let pointer = unsafe { ((*(*raw).vtable).get_name)(raw.cast()) };
    if pointer.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec())
    }
}

pub fn create_artifact(desc: ArtifactDesc) -> Artifact {
    Artifact::new(desc)
}

pub fn create_named_artifact(desc: ArtifactDesc, name: Option<&CStr>) -> Artifact {
    match name {
        Some(name) => Artifact::named(desc, name.to_bytes()),
        None => Artifact::new(desc),
    }
}

pub fn create_artifact_for_compile_target(target: i32) -> Artifact {
    create_artifact(ArtifactDesc::for_compile_target(target))
}

pub fn is_significant(desc: ArtifactDesc) -> bool {
    if desc.kind.is_derived_from(ArtifactKind::Container)
        || matches!(
            desc.payload,
            ArtifactPayload::None | ArtifactPayload::Invalid
        )
    {
        return false;
    }
    if desc.kind.is_derived_from(ArtifactKind::CompileBinary)
        || matches!(desc.kind, ArtifactKind::Assembly | ArtifactKind::Source)
    {
        return true;
    }
    !desc.payload.is_derived_from(ArtifactPayload::Metadata)
        && !desc.payload.is_derived_from(ArtifactPayload::Diagnostics)
}

pub fn find_significant(artifact: &Artifact) -> Option<Artifact> {
    find_by_predicate(artifact, FindStyle::SelfOrChildren, |item| {
        is_significant(item.desc())
    })
}

pub fn find_path(artifact: &Artifact) -> Vec<u8> {
    if let Some(name) = name(artifact).filter(|name| !name.is_empty()) {
        return name;
    }

    let reps = representations(artifact);
    let mut best = ptr::null_mut::<PathArtifactRepresentationInterface>();
    for rep in &reps {
        let path = rep.cast_interface::<PathArtifactRepresentationInterface>();
        if path.is_null() {
            continue;
        }
        let kind = unsafe { ((*(*path).vtable).get_path_type)(path.cast()) };
        if kind == PathType::File as u32
            && (best.is_null()
                || !rep
                    .cast_interface::<ExtFileArtifactRepresentationInterface>()
                    .is_null())
        {
            best = path;
        }
    }
    if best.is_null() {
        return Vec::new();
    }
    let path = unsafe { ((*(*best).vtable).get_path)(best.cast()) };
    if path.is_null() {
        Vec::new()
    } else {
        unsafe { CStr::from_ptr(path) }.to_bytes().to_vec()
    }
}

pub fn infer_extension(artifact: &Artifact) -> Option<Vec<u8>> {
    io::path_extension(&find_path(artifact))
        .filter(|ext| !ext.is_empty())
        .map(<[u8]>::to_vec)
}

pub fn find_name(artifact: &Artifact) -> Vec<u8> {
    io::path_file_name(&find_path(artifact)).to_vec()
}

fn calc_inferred(artifact: &Artifact, base: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let extension = infer_extension(artifact);
    let extension = extension.as_deref().unwrap_or(b"unknown");
    out.clear();
    out.extend_from_slice(base);
    if !extension.is_empty() {
        out.push(b'.');
        out.extend_from_slice(extension);
    }
    OK
}

pub fn calc_path(artifact: &Artifact, base: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let desc = artifact.desc();
    if desc.has_defined_name() != 0 {
        desc.calc_path(base, out)
    } else {
        calc_inferred(artifact, base, out)
    }
}

pub fn calc_name(artifact: &Artifact, base: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let desc = artifact.desc();
    if desc.has_defined_name() != 0 {
        desc.calc_name(base, out)
    } else {
        calc_inferred(artifact, base, out)
    }
}

pub fn find_by_derived_desc(
    artifact: &Artifact,
    style: FindStyle,
    desc: ArtifactDesc,
) -> Option<Artifact> {
    find_by_predicate(artifact, style, |item| item.desc().is_derived_from(desc))
}

pub fn find_by_name(
    artifact: &Artifact,
    style: FindStyle,
    target: Option<&[u8]>,
) -> Option<Artifact> {
    let target = target.map(c_string_prefix);
    find_by_predicate(artifact, style, |item| name(item).as_deref() == target)
}

pub fn find_by_desc(artifact: &Artifact, style: FindStyle, desc: ArtifactDesc) -> Option<Artifact> {
    find_by_predicate(artifact, style, |item| item.desc() == desc)
}

pub fn find_by_predicate(
    artifact: &Artifact,
    style: FindStyle,
    mut predicate: impl FnMut(&Artifact) -> bool,
) -> Option<Artifact> {
    find(artifact, style, &mut predicate)
}

fn find(
    artifact: &Artifact,
    style: FindStyle,
    predicate: &mut impl FnMut(&Artifact) -> bool,
) -> Option<Artifact> {
    if style.includes_self() && predicate(artifact) {
        return Some(artifact.clone());
    }
    if !style.includes_children() {
        return None;
    }

    let raw = artifact.get();
    assert!(!raw.is_null());
    unsafe { ((*(*raw).vtable).expand_children)(raw.cast()) };
    let children = children(artifact);
    if let Some(matching) = children.iter().find(|child| predicate(child)) {
        return Some(matching.as_ref().clone());
    }
    if style.is_recursive() {
        return children
            .iter()
            .find_map(|child| find(child, FindStyle::ChildrenRecursive, predicate));
    }
    None
}

pub fn add_associated_metadata(artifact: &Artifact, metadata: &ComPtr<SlangCastable>) {
    add_associated(artifact, metadata, ArtifactPayload::PostEmitMetadata);
}

pub fn add_associated_diagnostics(artifact: &Artifact, diagnostics: &ComPtr<SlangCastable>) {
    add_associated(artifact, diagnostics, ArtifactPayload::Diagnostics);
}

fn add_associated(
    artifact: &Artifact,
    representation: &ComPtr<SlangCastable>,
    payload: ArtifactPayload,
) {
    if representation.is_null() {
        return;
    }
    let associated = create_artifact(ArtifactDesc::new(ArtifactKind::Instance, payload));
    let raw: *mut ArtifactInterface = associated.get();
    let parent = artifact.get();
    assert!(!parent.is_null());
    unsafe {
        ((*(*raw).vtable).add_representation)(raw.cast(), representation.get());
        ((*(*parent).vtable).add_associated)(parent.cast(), raw);
    }
}
