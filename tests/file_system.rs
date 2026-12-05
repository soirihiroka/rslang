use rslang::{
    castable::ComPtr,
    file_system::{FileSystemPathKind, OsPathKind, SlangFileSystemExt},
    include_system::{NOT_FOUND, PathType},
};

#[test]
fn absent_extended_interface_has_no_dispatch_target() {
    let missing = ComPtr::<SlangFileSystemExt>::default();
    let (status, blob) = missing.get_file_unique_identity(c"file");
    assert_eq!(status, NOT_FOUND);
    assert!(blob.is_null());
    let (status, blob) = missing.get_path(FileSystemPathKind::Canonical, c"file");
    assert_eq!(status, NOT_FOUND);
    assert!(blob.is_null());
    let mut kind = PathType::File;
    assert_eq!(missing.get_path_type(c"file", &mut kind), NOT_FOUND);
    assert_eq!(kind, PathType::File);
    assert_eq!(missing.os_path_kind(), OsPathKind::None);
    missing.clear_cache();
}

#[cfg(target_os = "linux")]
mod native {
    use std::{
        env,
        ffi::{CStr, CString, c_char, c_int, c_void},
        fs, mem,
        os::unix::ffi::OsStrExt,
        path::PathBuf,
        sync::Arc,
    };

    use rslang::{
        blob::SlangBlob,
        castable::ComPtr,
        file_system::{
            CacheFileSystem, CachePathInfo, CachePathStyle, FileSystemPathKind, NullFileSystem,
            OsFileSystem, RelativeFileSystem, SlangFileSystem, SlangFileSystemExt,
            UniqueIdentityMode,
        },
        include_system::{IncludeMode, IncludeSystem, OK},
        platform::SharedLibrary,
        source_loc::PathInfo,
    };

    const CONTENTS: &[u8] = b"sample\0\x80\xff";

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let parent = env::temp_dir().join("rslang-file-system-XXXXXX");
            let mut template = CString::new(parent.as_os_str().as_bytes())
                .unwrap()
                .into_bytes_with_nul();
            let raw = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
            assert!(!raw.is_null());
            let path = std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(raw) }.to_bytes());
            Self(path.into())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_file_system(flavor: c_int, root: &CStr) -> ComPtr<SlangFileSystem> {
        let cache = |backing, mode| {
            CacheFileSystem::create(backing, mode, CachePathStyle::Default)
                .query::<SlangFileSystem>()
                .unwrap()
        };
        let load_backing = || OsFileSystem::load_singleton();
        let ext_backing = || {
            OsFileSystem::ext_singleton()
                .query::<SlangFileSystem>()
                .unwrap()
        };
        let mutable_backing = || {
            OsFileSystem::mutable_singleton()
                .query::<SlangFileSystem>()
                .unwrap()
        };
        use UniqueIdentityMode::{
            Default, FileSystemExt, Hash, Path, SimplifyPath, SimplifyPathAndHash,
        };
        match flavor {
            0 => load_backing(),
            1 => ext_backing(),
            2 => mutable_backing(),
            3 => NullFileSystem::singleton().query().unwrap(),
            4 | 5 => RelativeFileSystem::create(&mutable_backing(), root.to_bytes(), flavor == 5),
            6 => cache(ext_backing(), Default),
            7 => cache(ext_backing(), Path),
            8 => cache(ext_backing(), SimplifyPath),
            9 => cache(ext_backing(), Hash),
            10 => cache(load_backing(), SimplifyPathAndHash),
            11 => cache(ext_backing(), FileSystemExt),
            12 => cache(ComPtr::default(), Default),
            _ => unreachable!("unknown fixture flavor {flavor}"),
        }
    }

    fn lookup(probe: &SharedLibrary, name: &CStr) -> *mut c_void {
        let address = probe.symbol(name);
        assert!(
            !address.is_null(),
            "missing native ABI probe function {name:?}"
        );
        address
    }

    fn capture(mut fill: impl FnMut(*mut c_char, usize) -> usize) -> String {
        let mut bytes = vec![0; 16 * 1024];
        let len = fill(bytes.as_mut_ptr().cast(), bytes.len());
        assert_ne!(len, 0);
        assert!(len <= bytes.len());
        bytes.truncate(len);
        String::from_utf8(bytes).unwrap()
    }

    fn assert_rows(actual: &str, expected: &str, fixture: impl std::fmt::Display) {
        assert_eq!(
            actual.lines().count(),
            expected.lines().count(),
            "{fixture}"
        );
        for (index, (actual, expected)) in actual.lines().zip(expected.lines()).enumerate() {
            assert_eq!(actual, expected, "{fixture} row {}", index + 1);
        }
    }

    fn compare_partial_blob_cache(probe: &SharedLibrary) {
        type Create = unsafe extern "C" fn() -> *mut SlangFileSystem;
        type Inspect = unsafe extern "C" fn(*mut SlangFileSystemExt, *mut c_char, usize) -> usize;
        type InspectNative = unsafe extern "C" fn(*mut c_char, usize) -> usize;
        let native: InspectNative =
            unsafe { mem::transmute(lookup(probe, c"inspectNativePartialBlobCache")) };
        let create: Create = unsafe { mem::transmute(lookup(probe, c"partialBlobFileSystem")) };
        let inspect: Inspect = unsafe { mem::transmute(lookup(probe, c"inspectPartialBlobCache")) };

        let expected = capture(|out, size| unsafe { native(out, size) });
        let backing = unsafe { ComPtr::from_borrowed(create()) };
        let cache =
            CacheFileSystem::create(backing, UniqueIdentityMode::Hash, CachePathStyle::Default);
        let actual = capture(|out, size| unsafe { inspect(cache.get(), out, size) });
        assert!(expected.contains("0:8:7061727469616c00\n1\n"), "{expected}");
        assert_rows(&actual, &expected, "partial backing blob");

        let inspect_reentrant: Inspect =
            unsafe { mem::transmute(lookup(probe, c"inspectReentrantCache")) };
        let output = capture(|out, size| unsafe { inspect_reentrant(cache.get(), out, size) });
        assert_eq!(output, "0:9:6964656e7469747900\n");
        assert!(
            cache
                .cache_file_system()
                .unwrap()
                .snapshot()
                .paths
                .is_empty()
        );
    }

    fn compare_reconfigure(probe: &SharedLibrary) {
        type Inspect = unsafe extern "C" fn(*mut c_char, usize) -> usize;
        let native: Inspect =
            unsafe { mem::transmute(lookup(probe, c"inspectNativeCacheReconfigure")) };
        let expected = capture(|out, size| unsafe { native(out, size) });

        let cache = CacheFileSystem::create(
            ComPtr::default(),
            UniqueIdentityMode::Path,
            CachePathStyle::Default,
        );
        let object = cache.cache_file_system().unwrap();
        let first = cache.get_file_unique_identity(c"a/");
        object.set_inner_file_system(
            ComPtr::default(),
            UniqueIdentityMode::SimplifyPath,
            CachePathStyle::Default,
        );
        let second = cache.get_file_unique_identity(c"a///");
        fn row((status, blob): (i32, ComPtr<SlangBlob>)) -> String {
            use std::fmt::Write as _;
            let bytes = blob.buffer().unwrap();
            let mut row = format!("{status}:{}:", bytes.len());
            for byte in bytes {
                write!(row, "{byte:02x}").unwrap();
            }
            row.push('\n');
            row
        }
        let mut saved = object.snapshot();
        assert!(saved.paths.contains_key(b"a/".as_slice()));
        assert!(saved.paths.contains_key(b"a///".as_slice()));
        cache.clear_cache();
        assert!(object.snapshot().paths.is_empty());
        let old_entry = saved.identities.get(b"a/".as_slice()).unwrap();
        let mut state = old_entry.snapshot();
        state.canonical_path = b"saved/from-repro".to_vec();
        let seeded = Arc::new(CachePathInfo::new(old_entry.identity.clone(), state));
        for entry in saved.paths.values_mut().flatten() {
            if Arc::ptr_eq(old_entry, entry) {
                *entry = Arc::clone(&seeded);
            }
        }
        saved.identities.insert(b"a/".to_vec(), seeded);
        object.replace_cache(saved);
        let (_, restored) = cache.get_file_unique_identity(c"a///");
        assert_eq!(restored.buffer().unwrap(), b"a/\0");

        type Create = unsafe extern "C" fn() -> *mut SlangFileSystem;
        let create: Create = unsafe { mem::transmute(lookup(probe, c"partialBlobFileSystem")) };
        object.set_inner_file_system(
            unsafe { ComPtr::from_borrowed(create()) },
            UniqueIdentityMode::SimplifyPath,
            CachePathStyle::Default,
        );
        let canonical = cache.get_path(FileSystemPathKind::Canonical, c"a///");
        assert_rows(
            &(row(first) + &row(second) + &row(canonical)),
            &expected,
            "reconfigured alias and restored path",
        );
    }

    #[test]
    #[ignore = "requires the native ABI caller built against pinned Slang"]
    fn upstream_calls_rust_file_systems_through_all_interface_levels() {
        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        type Inspect = unsafe extern "C" fn(
            *mut SlangFileSystem,
            c_int,
            *const c_char,
            *mut c_char,
            usize,
        ) -> usize;
        type InspectNative =
            unsafe extern "C" fn(c_int, *const c_char, *mut c_char, usize) -> usize;
        let inspect: Inspect = unsafe { mem::transmute(lookup(&probe, c"inspectFileSystem")) };
        let native: InspectNative =
            unsafe { mem::transmute(lookup(&probe, c"inspectNativeFileSystem")) };
        let scratch = Scratch::new();
        fs::create_dir(scratch.0.join("nested")).unwrap();
        fs::write(scratch.0.join("nested/data.bin"), CONTENTS).unwrap();
        fs::write(scratch.0.join("data.bin"), CONTENTS).unwrap();
        let root = CString::new(scratch.0.as_os_str().as_bytes()).unwrap();
        for flavor in 0..=12 {
            let expected = capture(|out, size| unsafe { native(flavor, root.as_ptr(), out, size) });
            let rust = create_file_system(flavor, &root);
            let actual = capture(|out, size| unsafe {
                inspect(rust.get(), flavor, root.as_ptr(), out, size)
            });
            assert_rows(
                &actual,
                &expected,
                format_args!("filesystem flavor {flavor}"),
            );
        }
        compare_partial_blob_cache(&probe);
        compare_reconfigure(&probe);
    }

    #[test]
    fn include_system_resolves_and_loads_with_os_file_system() {
        let scratch = Scratch::new();
        let nested = scratch.0.join("nested");
        fs::create_dir(&nested).unwrap();
        let included_from = nested.join("parent.slang");
        let file = nested.join("header.slang");
        fs::write(&file, CONTENTS).unwrap();

        let includes = IncludeSystem::new(None, &OsFileSystem, None);
        let mut info = PathInfo::default();
        let mut blob = None;
        let status = includes.find_and_load_file(
            b"sub/../header.slang",
            included_from.as_os_str().as_bytes(),
            &mut info,
            &mut blob,
            IncludeMode::Quote,
        );
        assert_eq!(status, OK);
        assert_eq!(info.found_path, file.as_os_str().as_bytes());
        assert_eq!(
            info.unique_identity,
            fs::canonicalize(&file).unwrap().as_os_str().as_bytes()
        );
        assert_eq!(blob.as_deref(), Some(CONTENTS));
    }
}
