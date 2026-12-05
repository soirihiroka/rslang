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

#[test]
fn memory_file_system_keeps_failed_save_slot_and_allows_retry() {
    use std::ptr;

    use rslang::{
        blob::INVALID_ARG,
        file_system::SlangFileSystem,
        include_system::{FAIL, OK},
        memory_file_system::MemoryFileSystem,
    };

    let file_system = MemoryFileSystem::create();
    let raw = file_system.get();
    let save = unsafe { (*(*raw).vtable).save_file };
    let mutable = raw.cast();
    let status = unsafe { save(mutable, c"item".as_ptr(), ptr::null(), 1) };
    assert_eq!(status, INVALID_ARG);
    let status = unsafe { save(mutable, c"item".as_ptr(), ptr::null(), usize::MAX) };
    assert_eq!(status, INVALID_ARG);
    let ext = file_system.query::<SlangFileSystemExt>().unwrap();
    let mut kind = PathType::Directory;
    assert_eq!(ext.get_path_type(c"item", &mut kind), OK);
    assert_eq!(kind, PathType::File);

    let load = file_system.query::<SlangFileSystem>().unwrap();
    let (status, contents) = load.load_file(c"item");
    assert_eq!(status, FAIL);
    assert!(contents.is_null());

    let input = b"shader\0";
    let status = unsafe {
        save(
            mutable,
            c"./item".as_ptr(),
            input.as_ptr().cast(),
            input.len(),
        )
    };
    assert_eq!(status, OK);
    let (status, contents) = load.load_file(c"/item");
    assert_eq!(status, OK);
    assert_eq!(contents.buffer().unwrap(), input);
}

#[test]
fn memory_file_system_installs_new_contents_before_reentrant_release() {
    use std::{cell::Cell, ffi::c_void, ptr};

    use rslang::{
        blob::{SlangBlob, SlangBlobVTable},
        castable::{NO_INTERFACE, SlangUnknownVTable, SlangUuid},
        file_system::SlangMutableFileSystem,
        include_system::OK,
        memory_file_system::MemoryFileSystem,
    };

    #[repr(C)]
    struct ObservingBlob {
        interface: SlangBlob,
        owner: *mut SlangMutableFileSystem,
        references: Cell<u32>,
        references_seen_by_size: Cell<u32>,
        observed: Cell<bool>,
        checking: Cell<bool>,
    }

    impl ObservingBlob {
        const VTABLE: SlangBlobVTable = SlangBlobVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query,
                add_ref: Self::add_ref,
                release: Self::release,
            },
            get_buffer_pointer: Self::data,
            get_buffer_size: Self::size,
        };

        unsafe extern "system" fn query(
            _: *mut c_void,
            _: *const SlangUuid,
            _: *mut *mut c_void,
        ) -> i32 {
            NO_INTERFACE
        }

        unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
            let blob = unsafe { &*this.cast::<Self>() };
            let count = blob.references.get() + 1;
            blob.references.set(count);
            count
        }

        unsafe extern "system" fn release(this: *mut c_void) -> u32 {
            let blob = unsafe { &*this.cast::<Self>() };
            let count = blob.references.get() - 1;
            blob.references.set(count);
            if count == 1 && !blob.checking.replace(true) {
                let owner = blob.owner;
                let mut current = ComPtr::<SlangBlob>::default();
                let load = unsafe { (*(*owner).vtable).ext.load.load_file };
                let status = unsafe { load(owner.cast(), c"same".as_ptr(), current.write_ref()) };
                blob.observed
                    .set(status == OK && current.buffer() == Some(b"new"));
            }
            count
        }

        unsafe extern "system" fn data(_: *mut c_void) -> *const c_void {
            b"old".as_ptr().cast()
        }

        unsafe extern "system" fn size(this: *mut c_void) -> usize {
            let blob = unsafe { &*this.cast::<Self>() };
            blob.references_seen_by_size.set(blob.references.get());
            3
        }
    }

    let mut old = ObservingBlob {
        interface: SlangBlob {
            vtable: &ObservingBlob::VTABLE,
        },
        owner: ptr::null_mut(),
        references: Cell::new(1),
        references_seen_by_size: Cell::new(0),
        observed: Cell::new(false),
        checking: Cell::new(false),
    };
    let file_system = MemoryFileSystem::create();
    let owner = file_system.get();
    old.owner = owner;
    let write = unsafe { &*(*owner).vtable };
    let previous = unsafe {
        (write.save_file_blob)(
            owner.cast(),
            c"same".as_ptr(),
            ptr::from_mut(&mut old).cast(),
        )
    };
    assert_eq!(previous, OK);
    assert_eq!(old.references.get(), 2);
    assert_eq!(old.references_seen_by_size.get(), 1);
    let result =
        unsafe { (write.save_file)(owner.cast(), c"same".as_ptr(), b"new".as_ptr().cast(), 3) };
    assert_eq!(result, OK);
    assert_eq!(old.references.get(), 1);
    assert!(old.observed.get());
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

    #[test]
    #[ignore = "requires a C++ caller built against the pinned Slang filesystem interfaces"]
    fn memory_and_implicit_directories_match_pinned_slang() {
        use std::fmt::Write;

        use rslang::{
            file_system::SlangMutableFileSystem,
            implicit_directory_collector::{ImplicitDirectoryCollector, State},
            include_system::PathType,
            memory_file_system::MemoryFileSystem,
        };

        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        type Inspect =
            unsafe extern "C" fn(*mut SlangMutableFileSystem, *mut c_char, usize) -> usize;
        type InspectNative = unsafe extern "C" fn(*mut c_char, usize) -> usize;
        let native: InspectNative =
            unsafe { mem::transmute(lookup(&probe, c"inspectNativeMemoryFileSystem")) };
        let inspect: Inspect =
            unsafe { mem::transmute(lookup(&probe, c"inspectMemoryFileSystem")) };

        let expected = capture(|out, size| unsafe { native(out, size) });
        let memory = MemoryFileSystem::create();
        let actual = capture(|out, size| unsafe { inspect(memory.get(), out, size) });
        assert_rows(&actual, &expected, "memory filesystem");

        let native: InspectNative =
            unsafe { mem::transmute(lookup(&probe, c"inspectNativeImplicitDirectoryCollector")) };
        let expected = capture(|out, size| unsafe { native(out, size) });
        let mut actual = String::new();
        let report = |out: &mut String, collector: &ImplicitDirectoryCollector| {
            let mut entries = String::new();
            let status = collector.enumerate(|kind, path| {
                write!(entries, ":{}:{}", kind as u32, path.to_str().unwrap()).unwrap();
            });
            writeln!(
                out,
                "{}:{}:{}:{status}{entries}",
                collector.state() as u32,
                u8::from(collector.directory_exists()),
                u8::from(collector.has_state(State::HasContent))
            )
            .unwrap();
        };
        for path in ["", ".", "/", "\\", "root", "other"] {
            let mut collector = ImplicitDirectoryCollector::new(path.as_bytes(), false);
            write!(
                actual,
                "{}:",
                u8::from(ImplicitDirectoryCollector::is_root_path(path.as_bytes()))
            )
            .unwrap();
            report(&mut actual, &collector);
            collector.add_remaining_path(PathType::File, b"");
            report(&mut actual, &collector);
            collector.set_directory_exists(false);
            for path in [
                b".".as_slice(),
                b"root/a",
                b"root/sub/x",
                b"root/sub/y",
                b"root2/r",
            ] {
                collector.add_path(PathType::File, path);
            }
            collector.add_path(PathType::Directory, b"root/sub");
            collector.add_remaining_path(PathType::File, b"z");
            report(&mut actual, &collector);
        }
        assert_rows(&actual, &expected, "implicit directory collector");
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
        assert!(expected.contains("0:7:7061727469616c\n1\n"), "{expected}");
        assert_rows(&actual, &expected, "partial backing blob");

        let inspect_reentrant: Inspect =
            unsafe { mem::transmute(lookup(probe, c"inspectReentrantCache")) };
        let output = capture(|out, size| unsafe { inspect_reentrant(cache.get(), out, size) });
        assert_eq!(output, "0:8:6964656e74697479\n");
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
        assert_eq!(restored.buffer().unwrap(), b"a/");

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
