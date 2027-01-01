// Artifact diagnostic and metadata comparisons with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    artifact_associated_impl::*,
    artifact_diagnostic_util::*,
    castable::{ComPtr, clone_interface},
    include_system::{FAIL, OK},
    ir::ParameterCategory as P,
    slang_string::{NativeString, SlangString},
    slice_allocator::{SliceAllocator, TerminatedCharSlice},
};
use std::ffi::c_void;

fn parsed(input: &[u8]) -> ArtifactDiagnostics {
    let a = SliceAllocator::default();
    let mut result = ArtifactDiagnostics::default();
    let status = parse_colon_delimited_diagnostics(
        &a,
        input,
        1,
        |a, _, parts, d| {
            if parts.len() < 3 {
                return FAIL;
            }
            d.code = a.allocate(parts[0]);
            d.text = a.allocate(parts[2]);
            split_path_location(a, parts[1], d)
        },
        &mut result,
    );
    assert_eq!(status, OK);
    result
}

#[test]
fn artifact_diagnostics_get_raw_empty() {
    // Upstream unit-test-artifact-diagnostics.cpp, including the ABI getter.
    let d = ArtifactDiagnostics::default().into_interface();
    let raw = d.get();
    let get = unsafe { (*(*raw).vtable).get_raw };
    #[cfg(target_env = "msvc")]
    let value = unsafe {
        let mut storage = std::mem::MaybeUninit::uninit();
        get(raw.cast(), storage.as_mut_ptr());
        storage.assume_init()
    };
    #[cfg(not(target_env = "msvc"))]
    let value = unsafe { get(raw.cast()) };
    assert_eq!(value.terminated(), b"\0");
}

#[test]
fn diagnostics_have_independent_owned_text_and_match_native_equality() {
    let mut d =
        parsed(b"discard\r\nA: C:\\src\\test.fx(12,1-8):hello:rest\nextra\n\nB:next(11):world");
    assert_eq!(d.count(), 3);
    let mut first = d.entries()[0];
    assert_eq!(first.file_path.bytes(), b"C:\\src\\test.fx");
    assert_eq!(
        first.location,
        Location {
            line: 12,
            column: 0
        }
    );
    first.file_path = TerminatedCharSlice::new(b"other\0");
    assert_eq!(first, d.entries()[0]);
    assert_eq!(d.entries()[1].severity, Severity::Info);
    assert_eq!(d.entries()[2].text.bytes(), b"world");
    d.set_raw(b"message");
    d.append_raw(b"trailing\n");
    d.append_raw(b"last");
    let copy = d.clone();
    d.reset();
    assert_eq!(copy.raw().bytes(), b"message\ntrailing\nlast");
    assert_eq!(copy.entries()[0].text.bytes(), b"hello");
    let mut obj = copy.into_interface();
    let other = unsafe { clone_interface(&obj) };
    obj.clear();
    assert_eq!(other.count(), 3);
    let p = other.get();
    let row = unsafe { &*((*(*p).vtable).get_at)(p.cast(), 1) };
    assert_eq!(row.text.bytes(), b"extra");
}

fn range(
    category: P,
    space_index: usize,
    register_index: usize,
    register_count: usize,
) -> ShaderBindingRange {
    ShaderBindingRange {
        category,
        space_index,
        register_index,
        register_count,
    }
}

fn metadata() -> ArtifactPostEmitMetadata {
    ArtifactPostEmitMetadata {
        used_bindings: vec![
            range(P::ShaderResource, 1, 3, 2),
            range(P::ConstantBuffer, 2, 8, 0),
        ],
        exported_function_mangled_names: vec![
            NativeString::new(b"_S4main"),
            NativeString::new(b""),
            NativeString::new(b"an\0id"),
        ],
        debug_build_identifier: SlangString::new(b"debug-42"),
        uses_bindless_resource_heap: true,
        coverage_counter_count: 9,
        coverage_counter_byte_width: 8,
        coverage_entries: vec![
            CoverageTracingEntry::default(),
            CoverageTracingEntry {
                file: SlangString::new(b"src/test.slang"),
                line: 16,
                counter_index: 4,
                kind: CoverageEntryKind::Branch,
                counter_mode: CoverageCounterMode::Boolean,
                start_column: 3,
                end_line: 20,
                end_column: 9,
                function_name: SlangString::new(b"main"),
                function_mangled_name: SlangString::new(b"_S4main"),
                branch_site_id: 8,
                branch_arm_id: 11,
                branch_arm_kind: CoverageBranchArmKind::DefaultArm,
            },
        ],
        synthetic_resources: [0, 6, 3]
            .into_iter()
            .map(|space| {
                if space == 0 {
                    SyntheticResourceRecord::default()
                } else {
                    SyntheticResourceRecord {
                        id: 1,
                        binding_type: BindingType::MutableRawBuffer,
                        array_size: u32::MAX,
                        scope: SyntheticResourceScope::EntryPoint,
                        access: SyntheticResourceAccess::ReadWrite,
                        entry_point_index: 4,
                        space,
                        binding: 7,
                        uniform_offset: 64,
                        uniform_stride: 8,
                        debug_name: SlangString::new(b"coverage"),
                        bindless_index: 14,
                    }
                }
            })
            .collect(),
        cooperative_matrix_types: vec![CooperativeMatrixType {
            component_type: 8,
            scope: 2,
            row_count: 8,
            column_count: 16,
            usage: 1,
        }],
        cooperative_matrix_combinations: vec![CooperativeMatrixCombination {
            m: 1,
            n: 2,
            k: 3,
            component_type_a: 8,
            component_type_b: 4,
            component_type_c: 8,
            component_type_result: 4,
            saturate: true,
            scope: 3,
        }],
        cooperative_vector_types: vec![CooperativeVectorTypeUsageInfo {
            component_type: 4,
            max_size: 32,
            used_for_training_op: true,
        }],
        cooperative_vector_combinations: vec![CooperativeVectorCombination {
            input_type: 4,
            input_interpretation: 8,
            input_packing_factor: 4,
            matrix_interpretation: 8,
            bias_interpretation: 4,
            result_type: 8,
            transpose: true,
        }],
    }
}
#[test]
fn binding_ranges_and_versioned_metadata() {
    let mut first = range(P::ConstantBuffer, 2, 3, 5);
    let m = metadata();
    let tail = m.used_bindings[1];
    assert!(!first.intersects_with(tail));
    assert!(tail.adjacent_to(first));
    first.merge_with(tail);
    assert!(first.is_infinite());
    assert!(first.contains_binding(P::ConstantBuffer, 2, usize::MAX));
    assert!(!first.adjacent_to(m.used_bindings[0]));
    let name = m.exported_function_mangled_names[2].clone();
    let primary = m.into_interface();
    let coverage: ComPtr<CoverageTracingMetadata> = primary.query().unwrap();
    drop(primary);
    assert_eq!(name.bytes(), b"an\0id");
    let p = coverage.get();
    let vt = unsafe { &*(*p).vtable };
    let this = p.cast::<c_void>();
    assert_eq!(unsafe { (vt.get_entry_count)(this) }, 2);
    assert_eq!(unsafe { (vt.get_counter_count)(this) }, 9);
    #[repr(C)]
    struct V1 {
        size: usize,
        space: i32,
        binding: i32,
    }
    let mut v1 = V1 {
        size: size_of::<V1>(),
        space: 0,
        binding: 0,
    };
    assert_eq!(
        unsafe { (vt.get_buffer_info)(this, std::ptr::from_mut(&mut v1).cast()) },
        OK
    );
    assert_eq!((v1.space, v1.binding), (6, 7));
    let synthetic = coverage.query::<SyntheticResourceMetadata>().unwrap();
    drop(coverage);
    let raw = synthetic.get();
    assert_eq!(
        unsafe { ((*(*raw).vtable).get_resource_count)(raw.cast()) },
        3
    );
    drop(synthetic);
    assert_eq!(name.bytes(), b"an\0id");
}
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned Slang C++ caller"]
fn diagnostic_and_post_emit_metadata_abis_match_slang() {
    use rslang::platform::SharedLibrary;
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
        ptr,
    };
    let path = std::env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let library = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
    type Inspect = unsafe extern "C" fn(
        *mut ArtifactDiagnosticsInterface,
        *mut ArtifactPostEmitMetadataInterface,
        *const c_char,
        bool,
        *mut u8,
        usize,
    ) -> usize;
    let symbol = library.symbol(c"compareArtifactAssociated");
    assert!(!symbol.is_null());
    let inspect: Inspect = unsafe { std::mem::transmute(symbol) };
    for (filled,input) in [(false,c""),(true,c"ignored\nA: C:\\src(12,9-12):first:rest\r\n\t note\nB:folder(test)/file(7):msg\nC:broken(bad):malformed\nD:file():empty\nE:file(38:missing\nF: plain :tail")]{
 let mut d=parsed(input.to_bytes()).into_interface();
 let mut m=if filled{metadata()}else{ArtifactPostEmitMetadata::default()}.into_interface();
 let capture=|diag,meta|{
 let mut buf=vec![0;131072];
 let n=unsafe{inspect(diag,meta,input.as_ptr(),filled,buf.as_mut_ptr(),buf.len())};
 assert!(n>0 && n<=buf.len());
 buf.truncate(n);
 String::from_utf8(buf).unwrap()
 };
 let expected=capture(ptr::null_mut(),ptr::null_mut());
 // The caller releases the metadata before reading its retained copies.
 let actual=capture(d.get(),m.detach());
 assert_eq!(actual.lines().count(),expected.lines().count());
 for (line,(a,b)) in actual.lines().zip(expected.lines()).enumerate(){
 assert_eq!(a,b,"filled={filled} row={line}");
 }
 assert_eq!(actual,expected);
 d.clear();
 }
}

#[test]
fn associated_metadata_survives_its_artifact() {
    use rslang::{
        artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
        artifact_impl::Artifact,
        artifact_util::{add_associated_diagnostics, add_associated_metadata},
        castable::SlangCastable,
    };
    let artifact = Artifact::new(ArtifactDesc::new(
        ArtifactKind::ObjectCode,
        ArtifactPayload::SPIRV,
    ));
    let diagnostics = ArtifactDiagnostics::default().into_interface();
    add_associated_diagnostics(&artifact, &diagnostics.query::<SlangCastable>().unwrap());
    let metadata = metadata().into_interface();
    add_associated_metadata(&artifact, &metadata.query::<SlangCastable>().unwrap());
    let p = artifact.get();
    let mut out = std::ptr::null_mut();
    assert_eq!(
        unsafe { ((*(*p).vtable).result.get_metadata)(p.cast(), &mut out) },
        OK
    );
    assert_eq!(out, metadata.get().cast());
    let owner = unsafe { ComPtr::<MetadataInterface>::from_owned(out.cast()) };
    drop(metadata);
    drop(artifact);
    let b = owner.query::<BindlessResourceMetadata>().unwrap();
    drop(owner);
    assert!(unsafe { ((*(*b.get()).vtable).uses_bindless_resource_heap)(b.get().cast()) });
}
