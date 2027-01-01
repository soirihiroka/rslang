// GCC/Clang diagnostic, invocation and Metal parity with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    artifact_associated_impl::{ArtifactDiagnostics, DiagnosticStore, Severity, Stage},
    command_line::CommandLine,
    downstream_compiler::{DownstreamCompileOptions as Options, flag},
    gcc_compiler_util as gcc,
    include_system::OK,
    process_util::ExecuteResult,
    semantic_version::SemanticVersion,
    slang_string::SlangString,
    slice_allocator::TerminatedCharSlice,
    type_text_util::compile_target as target,
};
fn command(o: &Options<'_>) -> (i32, CommandLine) {
    let mut cmd = CommandLine::default();
    // All option arrays in this module outlive the synchronous call.
    let status = unsafe { gcc::calc_args(o, &mut cmd) };
    (status, cmd)
}

#[test]
fn metal_compile_args() {
    // Corresponds to upstream unit-test-metal-compile-args.cpp.
    let mut options = Options {
        target_type: target::METAL_LIB,
        module_path: TerminatedCharSlice::new(b"test-module\0"),
        ..Default::default()
    };
    let has = |o: &Options<'_>, arg: &[u8]| {
        let (status, cmd) = command(o);
        assert_eq!(status, OK);
        cmd.args.iter().any(|v| v == arg)
    };
    assert!(has(&options, b"-std=metal3.1"));
    assert!(!has(&options, b"-fmetal-enable-logging"));
    options.metal_language_version = SemanticVersion::new(3, 2, 0);
    options.flags |= flag::ENABLE_LOGGING;
    assert!(has(&options, b"-std=metal3.2"));
    assert!(!has(&options, b"-std=metal3.1"));
    assert!(has(&options, b"-fmetal-enable-logging"));
    options.target_type = target::SHADER_SHARED_LIBRARY;
    assert!(!has(&options, b"-std=metal3.2"));
    assert!(!has(&options, b"-fmetal-enable-logging"));
}

#[test]
fn source_and_linker_diagnostics_keep_their_boundaries() {
    let mut d = ArtifactDiagnostics::default().into_interface();
    let result=ExecuteResult{standard_error:SlangString::new(b"ignored\nC:\\abc.cpp:4:8: warning: issue\n  source\nmold: error: link: failed\nignored?"),..Default::default()};
    assert_eq!(gcc::parse_output(&result, &mut d), OK);
    assert_eq!(d.count(), 2);
    let p = d.get();
    let vt = unsafe { &*(*p).vtable };
    let first = unsafe { &*(vt.get_at)(p.cast(), 0) };
    assert_eq!(first.severity, Severity::Warning);
    assert_eq!(first.file_path.bytes(), b"C:\\abc.cpp");
    assert_eq!(first.text.bytes(), b" issue\n  source");
    assert_eq!(first.location.column, 8);
    let last = unsafe { &*(vt.get_at)(p.cast(), 1) };
    assert_eq!(last.stage, Stage::Link);
    assert_eq!(last.text.bytes(), b" link: failed\nignored?");
    assert!(unsafe { (vt.get_result)(p.cast()) } < 0);
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use rslang::{
        artifact_associated_impl::ArtifactDiagnosticsInterface,
        artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
        artifact_impl::{Artifact, ArtifactSlice},
        artifact_representation_impl::{OsFileArtifactRepresentation, OsFileKind},
        command_line::ExecutableLocation,
        downstream_compiler::{
            DebugInfoType, Define, DownstreamCompilerDesc, DownstreamCompilerInterface,
            FloatingPointMode, OptimizationLevel, PassThrough,
        },
        downstream_compiler_set::DownstreamCompilerSet,
        metal_compiler,
        platform::{PlatformKind, SharedLibrary},
        profile::SourceLanguage,
    };
    use std::{
        ffi::{CString, c_char},
        os::unix::{ffi::OsStrExt, fs::PermissionsExt},
        path::Path,
        ptr,
    };
    fn capture(f: impl FnOnce(*mut u8, usize) -> usize) -> Vec<u8> {
        let mut buf = vec![0; 65536];
        let n = f(buf.as_mut_ptr(), buf.len());
        assert!(n > 0 && n <= buf.len());
        buf.truncate(n);
        buf
    }
    fn assert_equal(a: &[u8], b: &[u8]) {
        assert_eq!(String::from_utf8_lossy(a), String::from_utf8_lossy(b));
        assert_eq!(a, b);
    }
    macro_rules! load {
        ($lib:expr,$name:expr,$ty:ty) => {{
            let p = $lib.symbol($name);
            assert!(!p.is_null());
            unsafe { std::mem::transmute::<*mut std::ffi::c_void, $ty>(p) }
        }};
    }
    fn versions_and_messages(lib: &SharedLibrary) {
        type Version = unsafe extern "C" fn(*const c_char, *const c_char, *mut u8, usize) -> usize;
        let version = load!(lib, c"gccVersion", Version);
        for (text, prefix) in [
            (c"compiler\ngcc version 13.3.0-7 (distro)", c"gcc version"),
            (c"Ubuntu clang version 14.2.3.4", c"clang version"),
            (c"Apple LLVM version 12.0", c"Apple LLVM version"),
            (c"Apple metal version 31001.42.1", c"Apple metal version"),
            (c"gcc version 9", c"gcc version"),
            (c"gcc version 9..3", c"gcc version"),
            (c"prefix bad\nprefix 3.2.1", c"prefix"),
            (c"nothing", c"gcc version"),
        ] {
            let expected = capture(|p, n| unsafe { version(text.as_ptr(), prefix.as_ptr(), p, n) });
            let mut d = DownstreamCompilerDesc::default();
            let status = gcc::parse_version(text.to_bytes(), prefix.to_bytes(), &mut d);
            assert_equal(
                format!(
                    "{status} {} {} {}",
                    d.version.major, d.version.minor, d.version.patch
                )
                .as_bytes(),
                &expected,
            );
        }
        type Messages = unsafe extern "C" fn(
            *const u8,
            usize,
            i32,
            *mut ArtifactDiagnosticsInterface,
            *mut u8,
            usize,
        ) -> usize;
        let rows = load!(lib, c"gccDiagnosticRows", Messages);
        let mut d = ArtifactDiagnostics::default().into_interface();
        for (text,code) in [
 (b"".as_slice(),0),(b"file.o\0suffix:path.c:section: text",0),(b"unclassified output",1),
 (b"error: invalid\nstray\ninfo: hello\nnote: xx\nwarning: end\n",0),
 (b"C:\\test.cpp:2:4: fatal error: dep.h: file missing\r\n  #include <dep.h>\r\n  ^\r\n",1),
 (b"ld: not found\n  additional\nld:file:42:(.text): undefined reference:x\nextra\nld.lld:file:bad:(section): other:detail",1),
 (b"mold: error: f: bad\nnext\ngcc 13.3: : link error : missing\nabc.o:src.c:section: undefined reference\nextra",0),
 (b"file:7:other: undefined reference\nfile:8: undefined reference\nfile:(.text+0x19): undefined reference\nfile:(.text): fail",1),
 (b"clang-17: warning: arg\nextra\nClang: error: linker command failed here\nmetal: note: foo\ng++: error: ld returned code\ngcc: info: x",0),
 (b"foo:3:7: warning: a:b:\nfoo:x:7: warning: invalid\nignored",0)]{
 let expected=capture(|p,n|unsafe{rows(text.as_ptr(),text.len(),code,ptr::null_mut(),p,n)});
 let e=ExecuteResult{standard_error:SlangString::new(text),result_code:code,..Default::default()};
 assert_eq!(gcc::parse_output(&e,&mut d),OK);
 let actual=capture(|p,n|unsafe{rows(text.as_ptr(),text.len(),code,d.get(),p,n)});
 assert_equal(&actual,&expected);
 }
    }

    fn slice<T>(s: &[T]) -> ArtifactSlice<T> {
        ArtifactSlice {
            data: s.as_ptr(),
            count: s.len() as isize,
        }
    }
    fn reference(desc: ArtifactDesc, path: &[u8]) -> Artifact {
        let file =
            OsFileArtifactRepresentation::create(OsFileKind::REFERENCE, path, &Default::default());
        let artifact = Artifact::new(desc);
        let p = artifact.get();
        unsafe { ((*(*p).vtable).add_representation)(p.cast(), file.get().cast()) };
        artifact
    }
    fn product_retention(lib: &SharedLibrary) {
        use rslang::downstream_compiler::CompileProducts;
        use std::fmt::Write as _;
        type Retention = unsafe extern "C" fn(*const c_char, *mut u8, usize) -> usize;
        let retention = load!(lib, c"gccProductRetention", Retention);
        let lock =
            rslang::artifact_helper::DefaultArtifactHelper::create_lock_file(b"reuse-products")
                .unwrap();
        let module = lock.path().unwrap();
        let expected = capture(|p, n| unsafe { retention(module.as_ptr(), p, n) });
        let desc = ArtifactDesc::new(ArtifactKind::Source, ArtifactPayload::C);
        let a = Artifact::new(desc);
        let b = Artifact::new(desc);
        let refs = |item: &Artifact| {
            let p = item.get();
            let vt = unsafe { &(*(*p).vtable).result.castable.unknown };
            unsafe {
                (vt.add_ref)(p.cast());
                (vt.release)(p.cast())
            }
        };
        let mut products = CompileProducts::default();
        products.push(a.clone());
        products.push(b.clone());
        let mut actual = String::new();
        let o = Options {
            module_path: TerminatedCharSlice::new(module.to_bytes_with_nul()),
            target_type: target::OBJECT_CODE,
            ..Default::default()
        };
        for flags in [0, 2, 2, 0] {
            let status = gcc::calc_compile_products(&o, flags, &Default::default(), &mut products);
            writeln!(
                actual,
                "{status} {} {} {}",
                products.len(),
                refs(&a),
                refs(&b)
            )
            .unwrap();
        }
        assert_equal(actual.as_bytes(), &expected);
    }
    fn arguments(lib: &SharedLibrary) {
        type Args = for<'a> unsafe extern "C" fn(*const Options<'a>, *mut u8, usize) -> usize;
        let args = load!(lib, c"gccArguments", Args);
        let s = TerminatedCharSlice::new;
        let defines = [
            Define {
                name_with_sig: s(b"FOO\0"),
                value: s(b"1\0"),
            },
            Define {
                name_with_sig: s(b"MACRO(x)\0"),
                value: s(b"\0"),
            },
        ];
        let paths = [s(b"lib dir\0suffix\0"), s(b"lib dir\0"), s(b"third\0")];
        let flags = [s(b"-pipe\0"), s(b"--custom\0")];
        let liba = reference(
            ArtifactDesc::new(ArtifactKind::Library, ArtifactPayload::HostCPU),
            b"dir/libtest.a",
        );
        let libraries = [liba.get()];
        for target_type in [
            target::HOST_EXECUTABLE,
            target::OBJECT_CODE,
            target::HOST_SHARED_LIBRARY,
            target::SHADER_SHARED_LIBRARY,
            target::METAL_LIB,
        ] {
            for (i, platform) in [
                PlatformKind::Unknown,
                PlatformKind::Win64,
                PlatformKind::Linux,
                PlatformKind::Osx,
            ]
            .into_iter()
            .enumerate()
            {
                let o = Options {
                    target_type,
                    source_language: if i == 0 {
                        SourceLanguage::C
                    } else {
                        SourceLanguage::CPP
                    } as i32,
                    module_path: s(b"out dir/test\0"),
                    platform: platform as u8,
                    flags: flag::VERBOSE | flag::ENABLE_LOGGING,
                    optimization_level: OptimizationLevel(i as u8),
                    debug_info_type: DebugInfoType(i as u8),
                    floating_point_mode: FloatingPointMode((i % 3) as u8),
                    metal_language_version: SemanticVersion::new(3, 2, 0),
                    defines: slice(&defines),
                    library_paths: slice(&paths),
                    include_paths: slice(&paths),
                    libraries: slice(&libraries),
                    compiler_specific_arguments: slice(&flags),
                    ..Default::default()
                };
                let expected = capture(|p, n| unsafe { args(&o, p, n) });
                let (status, cmd) = command(&o);
                let mut actual = format!("{status}\n").into_bytes();
                for arg in cmd.args {
                    actual.extend(arg);
                    actual.push(0);
                }
                assert_equal(&actual, &expected);
            }
        }
    }

    fn compile(lib: &SharedLibrary) {
        type Call = unsafe extern "C" fn(
            *mut DownstreamCompilerInterface,
            *const c_char,
            *const c_char,
            bool,
            *mut u8,
            usize,
        ) -> usize;
        let call = load!(lib, c"gccCompileFixture", Call);
        for (cc, cxx) in [(c"gcc", c"g++"), (c"clang", c"clang++")] {
            for (fixture, cpp, error) in [
                (c"tests/cpp-compiler/c-compile.c", false, false),
                (c"tests/cpp-compiler/c-compile-error.c", false, true),
                (c"tests/cpp-compiler/cpp-compile.cpp", true, false),
            ] {
                let exe = if cpp { cxx } else { cc };
                let compiler =
                    gcc::create_compiler(&ExecutableLocation::inferred(exe.to_bytes())).unwrap();
                let run = |c| {
                    capture(|p, n| unsafe { call(c, exe.as_ptr(), fixture.as_ptr(), cpp, p, n) })
                };
                let expected = run(ptr::null_mut());
                let actual = run(compiler.get());
                assert_equal(&actual, &expected);
                let result = String::from_utf8_lossy(&actual);
                if error {
                    // GCC also reports a note, which adds Info to Slang's summary.
                    // The two undeclared identifiers are at fixed source locations.
                    for column in [13, 17] {
                        let prefix =
                            format!("{} {} 8 {column} ", Stage::Compile.0, Severity::Error.0);
                        assert!(
                            result.lines().any(|line| line.starts_with(&prefix)),
                            "{result}"
                        );
                    }
                } else {
                    assert!(result.ends_with("0 0\nHello World!\n"), "{result}");
                }
            }
        }
    }
    fn metal(lib: &SharedLibrary) {
        type Call = unsafe extern "C" fn(
            *mut DownstreamCompilerInterface,
            *const c_char,
            *const c_char,
            *mut u8,
            usize,
        ) -> usize;
        let call = load!(lib, c"metalAdapter", Call);
        let base = std::env::temp_dir().join(format!("rslang-metal-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        struct Cleanup<'a>(&'a Path);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(self.0);
            }
        }
        let _cleanup = Cleanup(&base);
        for (name, script) in [
            ("metal", "echo 'Apple metal version 321.5.1' >&2"),
            ("metal-objdump", "printf '%s ' \"$1\"; cat \"$2\"; exit 4"),
            ("g++", "echo 'gcc version 8.1.2' >&2"),
            ("clang++", "echo 'clang version 16.0.1' >&2"),
        ] {
            let path = base.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let file = base.join("in.air");
        std::fs::write(&file, b"air-data").unwrap();
        let file = CString::new(file.as_os_str().as_bytes()).unwrap();
        let directory = CString::new(base.as_os_str().as_bytes()).unwrap();
        let mut set = DownstreamCompilerSet::default();
        assert_eq!(
            gcc::locate_gcc_compilers(directory.to_bytes(), &mut set),
            OK
        );
        assert!(set.compilers().is_empty());
        assert_eq!(
            gcc::locate_clang_compilers(directory.to_bytes(), &mut set),
            OK
        );
        assert!(set.has_compiler(PassThrough::CLANG));
        assert_eq!(
            metal_compiler::locate_compilers(directory.to_bytes(), &mut set),
            OK
        );
        let compiler = set
            .compiler(DownstreamCompilerDesc::new(PassThrough::METAL, 321, 5))
            .unwrap();
        let run =
            |p| capture(|dst, n| unsafe { call(p, directory.as_ptr(), file.as_ptr(), dst, n) });
        let actual = run(compiler.get());
        assert_equal(&actual, &run(ptr::null_mut()));
        assert!(String::from_utf8_lossy(&actual).contains("--disassemble air-data"));
    }
    #[test]
    #[ignore = "requires native Slang, GCC and Clang"]
    fn toolchains_match_slang() {
        let path = std::env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let lib = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        let root = std::env::var_os("SLANG_TEST_ROOT").unwrap();
        let old = std::env::current_dir().unwrap();
        std::env::set_current_dir(Path::new(&root).parent().unwrap()).unwrap();
        versions_and_messages(&lib);
        arguments(&lib);
        product_retention(&lib);
        compile(&lib);
        metal(&lib);
        std::env::set_current_dir(old).unwrap();
    }
}
