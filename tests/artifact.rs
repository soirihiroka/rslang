#![cfg(target_os = "linux")]

use std::{
    env,
    ffi::{CStr, CString, c_char, c_void},
    mem,
    os::unix::ffi::OsStrExt,
};

use rslang::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_handler_impl::{box_source_map, default_artifact_handler},
    artifact_helper::{ArtifactHelperInterface, DefaultArtifactHelper},
    artifact_impl::{Artifact, ArtifactHandlerInterface, ArtifactKeep},
    artifact_representation_impl::{
        PathArtifactRepresentationInterface, SourceBlobWithPathInfoArtifactRepresentation,
    },
    artifact_util::{FindStyle, find_by_name, find_significant},
    blob::StringBlob,
    castable::SlangCastable,
    json_source_map_util,
    platform::{NOT_AVAILABLE, SharedLibrary},
    source_loc::PathInfo,
    source_map::SourceMap,
};

fn symbol(probe: &SharedLibrary, name: &CStr) -> *mut c_void {
    let pointer = probe.symbol(name);
    assert!(!pointer.is_null(), "missing artifact probe symbol {name:?}");
    pointer
}

fn capture(mut fill: impl FnMut(*mut c_char, usize) -> usize) -> String {
    let mut bytes = vec![0; 16384];
    let length = fill(bytes.as_mut_ptr().cast(), bytes.len());
    assert!(length > 0 && length <= bytes.len());
    bytes.truncate(length);
    String::from_utf8(bytes).unwrap()
}

fn compare_rows(label: &str, rust: &str, native: &str) {
    assert_eq!(
        rust.lines().count(),
        native.lines().count(),
        "{label}\nRust\n{rust}\nC++\n{native}"
    );
    let differences: Vec<_> = rust
        .lines()
        .zip(native.lines())
        .enumerate()
        .filter(|(_, (actual, expected))| actual != expected)
        .map(|(index, (actual, expected))| (index + 1, actual, expected))
        .collect();
    assert!(
        differences.is_empty(),
        "{label} (row, Rust, C++)\n{differences:#?}"
    );
}

#[test]
#[ignore = "requires a native ABI probe built against pinned Slang"]
fn artifact_helpers_and_representations_match_pinned_slang() {
    let probe = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
    let probe = CString::new(probe.as_os_str().as_bytes()).unwrap();
    let probe = unsafe { SharedLibrary::load_platform(&probe) }.unwrap();
    let sample = env::var_os("RSLANG_PLATFORM_LIBRARY").unwrap();
    let sample = CString::new(sample.as_os_str().as_bytes()).unwrap();
    let helper = DefaultArtifactHelper::singleton();
    let handler = default_artifact_handler();
    let handler_castable = handler.query::<SlangCastable>().unwrap();
    assert_eq!(handler_castable.get(), handler.get().cast());

    type Inspect = unsafe extern "C" fn(
        *mut ArtifactHelperInterface,
        *mut ArtifactHandlerInterface,
        *const c_char,
        *mut c_char,
        usize,
    ) -> usize;
    type InspectNative = unsafe extern "C" fn(*const c_char, *mut c_char, usize) -> usize;
    let inspect: Inspect = unsafe { mem::transmute(symbol(&probe, c"inspectArtifactHelpers")) };
    let native: InspectNative =
        unsafe { mem::transmute(symbol(&probe, c"inspectNativeArtifactHelpers")) };
    let expected = capture(|buffer, size| unsafe { native(sample.as_ptr(), buffer, size) });
    let actual = capture(|buffer, size| unsafe {
        inspect(helper.get(), handler.get(), sample.as_ptr(), buffer, size)
    });
    compare_rows("artifact helpers and conversions", &actual, &expected);

    type InspectChildren =
        unsafe extern "C" fn(*mut ArtifactHelperInterface, *mut c_char, usize) -> usize;
    type InspectNativeChildren = unsafe extern "C" fn(*mut c_char, usize) -> usize;
    let inspect: InspectChildren =
        unsafe { mem::transmute(symbol(&probe, c"inspectArtifactChildren")) };
    let native: InspectNativeChildren =
        unsafe { mem::transmute(symbol(&probe, c"inspectNativeArtifactChildren")) };
    let expected = capture(|buffer, size| unsafe { native(buffer, size) });
    let actual = capture(|buffer, size| unsafe { inspect(helper.get(), buffer, size) });
    compare_rows("artifact children", &actual, &expected);

    let inspect: InspectChildren =
        unsafe { mem::transmute(symbol(&probe, c"inspectArtifactReentry")) };
    let native: InspectNativeChildren =
        unsafe { mem::transmute(symbol(&probe, c"inspectNativeArtifactReentry")) };
    compare_rows(
        "reentrant artifact callback",
        &capture(|buffer, size| unsafe { inspect(helper.get(), buffer, size) }),
        &capture(|buffer, size| unsafe { native(buffer, size) }),
    );

    type InspectSource = unsafe extern "C" fn(
        *mut ArtifactHelperInterface,
        *mut PathArtifactRepresentationInterface,
        *mut c_char,
        usize,
    ) -> usize;
    let inspect: InspectSource =
        unsafe { mem::transmute(symbol(&probe, c"inspectSourceArtifact")) };
    let native: InspectNativeChildren =
        unsafe { mem::transmute(symbol(&probe, c"inspectNativeSourceArtifact")) };
    let source = SourceBlobWithPathInfoArtifactRepresentation::create(
        &PathInfo::normal(b"virtual/source.slang".to_vec(), b"fixture-source".to_vec()),
        &StringBlob::create(b"source data"),
    );
    compare_rows(
        "source artifact keep modes",
        &capture(|buffer, size| unsafe { inspect(helper.get(), source.get(), buffer, size) }),
        &capture(|buffer, size| unsafe { native(buffer, size) }),
    );

    type Search = unsafe extern "C" fn() -> u32;
    let search: Search = unsafe { mem::transmute(symbol(&probe, c"inspectNativeRecursiveSearch")) };
    let desc = ArtifactDesc::new(ArtifactKind::Source, ArtifactPayload::HLSL);
    let root = Artifact::named(desc, b"same");
    let child = Artifact::named(desc, b"same");
    let raw = root.get();
    unsafe { ((*(*raw).vtable).add_child)(raw.cast(), child.get()) };
    let mut flags = 0;
    for (bit, style, expected) in [
        (1, FindStyle::SelfOnly, root.get()),
        (2, FindStyle::Recursive, child.get()),
        (4, FindStyle::ChildrenRecursive, child.get()),
    ] {
        let matched = find_by_name(&root, style, Some(b"same")).unwrap();
        if matched.get() == expected {
            flags |= bit;
        }
    }
    if find_significant(&root).unwrap().get() == root.get() {
        flags |= 8;
    }
    assert_eq!(flags, unsafe { search() });

    type Foreign = unsafe extern "C" fn(*mut ArtifactHelperInterface) -> i32;
    let foreign: Foreign =
        unsafe { mem::transmute(symbol(&probe, c"requestBlobFromForeignSourceMap")) };
    assert_eq!(unsafe { foreign(helper.get()) }, NOT_AVAILABLE);
}

#[test]
fn source_map_producer_can_box_a_map_for_blob_conversion() {
    let mut map = SourceMap::default();
    map.file = b"compiled.wgsl".to_vec();
    let expected = json_source_map_util::write(&map).unwrap();
    let representation = box_source_map(map).query::<SlangCastable>().unwrap();
    let artifact = Artifact::new(ArtifactDesc::new(
        ArtifactKind::Json,
        ArtifactPayload::SourceMap,
    ));
    let raw = artifact.get();
    unsafe { ((*(*raw).vtable).add_representation)(raw.cast(), representation.get()) };
    let blob = artifact.load_blob(ArtifactKeep::No).unwrap();
    assert_eq!(blob.buffer(), Some(expected.as_ref()));
}
