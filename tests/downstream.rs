// Downstream compiler contracts at 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_impl::{Artifact, ArtifactSlice, NOT_AVAILABLE, NOT_IMPLEMENTED},
    artifact_representation_impl::{OsFileArtifactRepresentation, OsFileKind},
    artifact_util::associated,
    blob::INVALID_ARG,
    command_line::{CommandLine, ExecutableLocation},
    downstream_compiler::*,
    downstream_compiler_set::DownstreamCompilerSet,
    include_system::{FAIL, NOT_FOUND, OK, SlangResult},
    process_util::ExecuteResult,
    profile::SourceLanguage,
};
use std::fmt::Write as _;

struct ShellTool(std::cell::RefCell<Artifact>);
fn product(desc: ArtifactDesc, path: &[u8], lock: &FileRepresentation) -> Artifact {
    let file = OsFileArtifactRepresentation::create(OsFileKind::OWNED, path, lock);
    let a = Artifact::new(desc);
    let p = a.get();
    unsafe { ((*(*p).vtable).add_representation)(p.cast(), file.get().cast()) };
    a
}
impl CommandLineTool for ShellTool {
    unsafe fn calc_args(
        &self,
        o: &DownstreamCompileOptions<'_>,
        cmd: &mut CommandLine,
    ) -> SlangResult {
        if o.flags == 2 {
            return INVALID_ARG;
        }
        if o.module_path.bytes().is_empty() || o.version != DownstreamCompileOptions::VERSION {
            return FAIL;
        }
        cmd.add_arg(b"-c".to_vec());
        cmd.add_arg(br#"if [ "$2" != 4 ]; then printf binary > "$1.bin"; fi; printf output; printf warning >&2; exit "$2""#.to_vec());
        cmd.add_arg(b"downstream".to_vec());
        cmd.add_arg(o.module_path.bytes().to_vec());
        cmd.add_arg(o.flags.to_string().into_bytes());
        OK
    }
    unsafe fn calc_compile_products(
        &self,
        o: &DownstreamCompileOptions<'_>,
        flags: u32,
        lock: &FileRepresentation,
        products: &mut Vec<Artifact>,
    ) -> SlangResult {
        if o.flags == 3 {
            return NOT_FOUND;
        }
        if flags != product_flag::ALL {
            return FAIL;
        }
        let path = o.module_path.bytes();
        *products = vec![
            product(
                ArtifactDesc::for_compile_target(o.target_type),
                &[path, b".bin"].concat(),
                lock,
            ),
            product(
                ArtifactDesc::new(ArtifactKind::Source, ArtifactPayload::HLSL),
                &[path, b".unused"].concat(),
                lock,
            ),
        ];
        self.0.replace(products[1].clone());
        OK
    }
    fn parse_output(&self, e: &ExecuteResult, d: &mut Diagnostics) -> SlangResult {
        let missing = self.0.take();
        let m = missing.get();
        let base = unsafe { &(*(*m).vtable).result.castable.unknown };
        let n = unsafe {
            (base.add_ref)(m.cast());
            (base.release)(m.cast())
        };
        use rslang::{
            artifact_impl::ContainedKind,
            artifact_representation_impl::OsFileArtifactRepresentationInterface as File,
            castable::SlangInterface,
        };
        let file = unsafe {
            ((*(*m).vtable).find_representation)(
                m.cast(),
                ContainedKind::Representation,
                &File::UUID,
            )
        }
        .cast::<File>();
        let kind = unsafe { ((*(*file).vtable).get_kind)(file.cast()) };
        let p = d.get();
        let vt = unsafe { &*(*p).vtable };
        for (method, text) in [
            (vt.set_raw, &e.standard_output),
            (vt.append_raw, &e.standard_error),
        ] {
            let slice = ArtifactSlice {
                data: text.bytes().as_ptr(),
                count: text.len() as isize,
            };
            unsafe { method(p.cast(), &slice) };
        }
        let state = format!("{} {}", n, u8::from(kind == OsFileKind::REFERENCE));
        let bytes = ArtifactSlice {
            data: state.as_ptr(),
            count: state.len() as isize,
        };
        unsafe {
            (vt.append_raw)(p.cast(), &bytes);
            (vt.set_result)(p.cast(), e.result_code)
        };
        if e.result_code == 5 { FAIL } else { OK }
    }
}
fn make(kind: PassThrough, major: i32) -> Compiler {
    let mut cmd = CommandLine::default();
    cmd.set_executable_location(ExecutableLocation::inferred(b"/bin/sh"));
    CommandLineDownstreamCompiler::create(
        DownstreamCompilerDesc::new(kind, major, 2),
        cmd,
        ShellTool(Default::default()),
    )
}
fn refs(c: &Compiler) -> u32 {
    let p = c.get();
    let vt = unsafe { &(*(*p).vtable).castable.unknown };
    unsafe {
        (vt.add_ref)(p.cast());
        (vt.release)(p.cast())
    }
}
fn registry() -> String {
    let a = make(PassThrough::GCC, 8);
    let b = make(PassThrough::CLANG, 9);
    let c = make(PassThrough::GCC, 10);
    let d = make(PassThrough::GCC, 8);
    let e = make(PassThrough::DXC, 3);
    let mut out = String::new();
    {
        let mut set = DownstreamCompilerSet::default();
        let mut snapshot = |set: &DownstreamCompilerSet| {
            write!(
                out,
                "{} {} {} {} ",
                set.compilers().len(),
                u8::from(set.has_compiler(PassThrough::GCC)),
                u8::from(set.default_compiler(SourceLanguage::CPP).get() == a.get()),
                u8::from(set.compiler(d.desc()).is_some_and(|v| v.get() == d.get()))
            )
            .unwrap();
            for desc in set.compiler_descs() {
                write!(out, "{}.{} ", desc.kind.0, desc.version_value()).unwrap();
            }
            for ptr in [&a, &b, &c, &d, &e] {
                write!(out, "{} ", refs(ptr)).unwrap();
            }
            out.push('\n');
        };
        for item in [&a, &b, &c, &e] {
            set.add_compiler(item);
        }
        set.set_default_compiler(SourceLanguage::CPP, &a);
        snapshot(&set);
        set.add_compiler(&d);
        snapshot(&set);
        set.remove(PassThrough::GCC);
        snapshot(&set);
        set.clear();
        snapshot(&set);
        set.add_compiler(&a);
        snapshot(&set);
    }
    writeln!(
        out,
        "{} {} {} {} {}",
        refs(&a),
        refs(&b),
        refs(&c),
        refs(&d),
        refs(&e)
    )
    .unwrap();
    out
}
#[test]
fn versioned_options_and_failure_artifacts() {
    let c = make(PassThrough::GCC, 8);
    assert_eq!(c.desc().version_value(), 802);
    assert!(c.desc().has_version());
    assert!(c.is_file_based());
    assert_eq!(c.path().err(), Some(NOT_AVAILABLE));
    let mut old = DownstreamCompileOptions {
        denormal_mode_fp16: FloatingPointDenormalMode::PRESERVE,
        ..Default::default()
    };
    old.version.size =
        std::mem::offset_of!(DownstreamCompileOptions<'_>, denormal_mode_fp16) as u32;
    let restored = unsafe { DownstreamCompileOptions::compatible(&old) };
    assert_eq!(restored.denormal_mode_fp16, FloatingPointDenormalMode::ANY);
    assert_eq!(restored.version, DownstreamCompileOptions::VERSION);
    old.version.identifier = 0;
    let (status, result) = unsafe { c.compile(&old) };
    assert_eq!(status, NOT_IMPLEMENTED);
    assert_eq!(
        associated(&result)[0].desc().payload,
        ArtifactPayload::Diagnostics
    );
    let bad = DownstreamCompileOptions {
        flags: 2,
        ..Default::default()
    };
    let (status, result) = unsafe { c.compile(&bad) };
    assert_eq!(status, INVALID_ARG);
    assert_eq!(associated(&result).len(), 1);
    assert!(registry().ends_with("1 1 1 1 1\n"));
}
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires native downstream compiler probe"]
fn command_line_compilation_and_registry_lifetimes_match_slang() {
    use rslang::platform::SharedLibrary;
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
        ptr,
    };
    let name = std::env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
    let name = CString::new(name.as_os_str().as_bytes()).unwrap();
    let lib = unsafe { SharedLibrary::load_platform(&name) }.unwrap();
    let symbol = lib.symbol(c"compareDownstream");
    assert!(!symbol.is_null());
    let path = unsafe { DownstreamCompilerBase::path_from_symbol(symbol) }.unwrap();
    assert_eq!(path.buffer(), Some(name.to_bytes()));
    type Inspect = unsafe extern "C" fn(
        *mut DownstreamCompilerInterface,
        *const c_char,
        *mut u8,
        usize,
    ) -> usize;
    let inspect: Inspect = unsafe { std::mem::transmute(symbol) };
    let lock =
        rslang::artifact_helper::DefaultArtifactHelper::create_lock_file(b"downstream compare")
            .unwrap();
    let capture = |compiler| {
        let mut buf = vec![0; 8192];
        let n = unsafe {
            inspect(
                compiler,
                lock.path().unwrap().as_ptr(),
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        assert!(n > 0 && n <= buf.len());
        buf.truncate(n);
        String::from_utf8(buf).unwrap()
    };
    let expected = capture(ptr::null_mut());
    let c = make(PassThrough::GCC, 8);
    let mut actual = capture(c.get());
    actual.push_str(&registry());
    assert_eq!(actual, expected);
    let library = rslang::shared_library::ScopeSharedLibrary::create(lib, &Default::default());
    let mut set = DownstreamCompilerSet::default();
    let raw = library.get();
    let count = || unsafe {
        let table = &(*(*raw).vtable).castable.unknown;
        (table.add_ref)(raw.cast());
        (table.release)(raw.cast())
    };
    assert!(!set.has_shared_library(&library));
    let before = count();
    set.add_shared_library(&library);
    set.add_shared_library(&library);
    set.clear();
    assert!(set.has_shared_library(&library));
    assert_eq!(count(), before + 1);
    drop(set);
    assert_eq!(count(), before);
}
