#![cfg(target_os = "linux")]

use std::{
    env,
    ffi::{CStr, CString, c_void},
    fmt::Write as _,
    mem,
    os::unix::ffi::OsStrExt,
    path::Path,
    process::Command,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rslang::{
    castable::{BoxValue, BoxValueType, ComPtr, SlangUnknown, SlangUuid},
    include_system::{FAIL, OK},
    platform::{
        PlatformFamily, PlatformKind, SharedLibrary, append_platform_file_name, append_result,
        calc_platform_path, calc_platform_path_into, environment_variable, instance_path,
        is_unclosable, output_debug_message, path_parent, platform_kind,
    },
    shared_library::{
        DefaultSharedLibraryLoader, ScopeSharedLibrary, SharedLibraryInterface,
        SharedLibraryLoaderInterface, file_timestamp, shared_library_file_name,
        shared_library_timestamp,
    },
};

fn append_hex(out: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn is_loaded(path: &CStr) -> bool {
    let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD) };
    if handle.is_null() {
        return false;
    }
    unsafe { libc::dlclose(handle) };
    true
}

fn library_fixture(out: &mut String, library: &ComPtr<SharedLibraryInterface>, path: &CStr) {
    let symbol = library.find_symbol(c"rslangPlatformValue");
    let value = if symbol.is_null() {
        -1
    } else {
        let symbol =
            unsafe { mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(symbol) };
        unsafe { symbol() }
    };
    let missing = library.find_symbol(c"rslangUnknownSymbol").is_null();
    write!(out, "{value}:{}:", u8::from(missing)).unwrap();
    append_hex(out, &unsafe { shared_library_file_name(symbol) });
    writeln!(
        out,
        ":{}:{}",
        unsafe { shared_library_timestamp(symbol) },
        file_timestamp(path.to_bytes()),
    )
    .unwrap();
}

fn platform_cases(regular: &CStr, persistent: &CStr) -> String {
    use PlatformKind as Kind;
    let kinds = [
        Kind::Unknown,
        Kind::WinRt,
        Kind::XboxOne,
        Kind::Win64,
        Kind::Win32,
        Kind::X360,
        Kind::Android,
        Kind::Linux,
        Kind::Ios,
        Kind::Osx,
        Kind::Ps3,
        Kind::Ps4,
        Kind::Psp2,
        Kind::WiiU,
    ];
    assert_eq!(kinds.len(), Kind::CountOf as usize);
    let families = [
        PlatformFamily::Unknown,
        PlatformFamily::Windows,
        PlatformFamily::Microsoft,
        PlatformFamily::Linux,
        PlatformFamily::Apple,
        PlatformFamily::Unix,
    ];
    assert_eq!(families.len(), PlatformFamily::CountOf as usize);
    let mut rows = String::new();
    for family in families {
        write!(&mut rows, "{}:", family.flags()).unwrap();
        for kind in kinds {
            write!(&mut rows, "{}", u8::from(family.contains(kind))).unwrap();
        }
        rows.push('\n');
    }
    writeln!(&mut rows, "{}", platform_kind() as u8).unwrap();
    for path in [
        "",
        "/",
        "/abc",
        "abc",
        "libabc",
        "libabc.so",
        "libabc.so.1",
        "a/b/c",
        "a\\b\\c",
        "a/b/",
        "/tmp/libslang-llvm.so",
        "C:\\dir\\slang-llvm.dll",
        "SLANG-LLVM.DLL",
        "libdxcompiler-extra.so.4",
        "libdxvk_d3d11.so",
        "libdxvk_dxgi.so",
        "notslang-llvm.dll",
    ] {
        let path = path.as_bytes();
        let mut name = vec![b'$'];
        append_platform_file_name(path, &mut name);
        append_hex(&mut rows, &name);
        rows.push(':');
        append_hex(&mut rows, &calc_platform_path(path));
        rows.push(':');
        name.truncate(1);
        calc_platform_path_into(path, &mut name);
        append_hex(&mut rows, &name);
        writeln!(&mut rows, ":{}", u8::from(is_unclosable(path))).unwrap();
    }

    let mut out = vec![b'$'];
    write!(
        &mut rows,
        "{}:",
        environment_variable(b"RSLANG_PLATFORM_VALUE", &mut out)
    )
    .unwrap();
    append_hex(&mut rows, &out);
    write!(
        &mut rows,
        ":{}:",
        environment_variable(b"RSLANG_PLATFORM_IMPOSSIBLY_UNSET", &mut out)
    )
    .unwrap();
    append_hex(&mut rows, &out);
    write!(&mut rows, ":{}:", append_result(FAIL, &mut out)).unwrap();
    append_hex(&mut rows, &out);
    writeln!(&mut rows, ":{}", output_debug_message(c"unused")).unwrap();
    out = vec![b'$'];
    let exe = env::current_exe().unwrap();
    writeln!(
        &mut rows,
        "{}:{}",
        instance_path(&mut out),
        u8::from(out == path_parent(exe.as_os_str().as_bytes())),
    )
    .unwrap();

    let loader = DefaultSharedLibraryLoader::singleton();
    let mut library = ComPtr::default();
    let status = unsafe {
        DefaultSharedLibraryLoader::load(
            &loader,
            path_parent(regular.to_bytes()),
            b"rslang-platform-sample",
            library.write_ref(),
        )
    };
    write!(&mut rows, "{status}:{}:", u8::from(!library.is_null())).unwrap();
    library_fixture(&mut rows, &library, regular);
    drop(library);
    writeln!(&mut rows, "{}", u8::from(is_loaded(regular))).unwrap();

    let library = unsafe { DefaultSharedLibraryLoader::load_platform(persistent) }.unwrap();
    write!(&mut rows, "{OK}:{}:", u8::from(!library.is_null())).unwrap();
    library_fixture(&mut rows, &library, persistent);
    drop(library);
    writeln!(&mut rows, "{}", u8::from(is_loaded(persistent))).unwrap();

    let missing = c"/rslang_nonexistent_dir/unknown.so";
    let result = unsafe { DefaultSharedLibraryLoader::load_platform(missing) };
    let status = result.as_ref().err().copied().unwrap_or(OK);
    let main = unsafe { SharedLibrary::load_platform(c"") }.unwrap();
    writeln!(
        &mut rows,
        "{status}:{}:{OK}:{}:{}:{}:{}",
        u8::from(result.is_err()),
        u8::from(!main.symbol(c"malloc").is_null()),
        file_timestamp(b""),
        file_timestamp(missing.to_bytes()),
        unsafe { shared_library_file_name(ptr::null()) }.len(),
    )
    .unwrap();
    rows
}

struct Scope {
    path: CString,
    saw_unloaded_library: Arc<AtomicBool>,
}

impl BoxValueType for Scope {
    const UUID: SlangUuid = SlangUuid::new(0x91234005, 0, 0, [0; 8]);
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.saw_unloaded_library
            .store(!is_loaded(&self.path), Ordering::Relaxed);
    }
}

fn compare_com_loaders(regular: &CStr) {
    let probe = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
    let probe = CString::new(probe.as_bytes()).unwrap();
    let probe = unsafe { SharedLibrary::load_platform(&probe) }.unwrap();
    let symbol = probe.symbol(c"inspectSharedLibraryLoader");
    assert!(!symbol.is_null());
    type InspectLoader =
        unsafe extern "C" fn(*mut SharedLibraryLoaderInterface, *const std::ffi::c_char, *mut u64);
    let inspect_rust = unsafe { mem::transmute::<*mut c_void, InspectLoader>(symbol) };
    let symbol = probe.symbol(c"inspectNativeSharedLibraryLoader");
    assert!(!symbol.is_null());
    type InspectNativeLoader = unsafe extern "C" fn(*const std::ffi::c_char, *mut u64);
    let inspect_cpp = unsafe { mem::transmute::<*mut c_void, InspectNativeLoader>(symbol) };
    let mut undecorated = path_parent(regular.to_bytes()).to_vec();
    undecorated.extend_from_slice(b"/rslang-platform-sample");
    let undecorated = CString::new(undecorated).unwrap();
    let loader = DefaultSharedLibraryLoader::singleton();
    let mut cpp = [u64::MAX; 17];
    let mut rust = cpp;
    unsafe {
        inspect_cpp(undecorated.as_ptr(), cpp.as_mut_ptr());
        inspect_rust(loader.get(), undecorated.as_ptr(), rust.as_mut_ptr());
    }
    assert_eq!(cpp[11], 0x1eaf);
    assert_eq!(rust, cpp);

    let symbol = probe.symbol(c"preservingSharedLibraryLoader");
    assert!(!symbol.is_null());
    type PreservingLoader = unsafe extern "C" fn() -> *mut SharedLibraryLoaderInterface;
    let preserving_loader = unsafe { mem::transmute::<*mut c_void, PreservingLoader>(symbol) };
    let preserving_loader = unsafe { ComPtr::from_borrowed(preserving_loader()) };
    let library = unsafe { DefaultSharedLibraryLoader::load_platform(regular) }.unwrap();
    let mut raw = library.get();
    let status = unsafe {
        DefaultSharedLibraryLoader::load(
            &preserving_loader,
            b"fixture-dir",
            b"fixture-name",
            &mut raw,
        )
    };
    assert_eq!(status, rslang::platform::NOT_IMPLEMENTED);
    assert_eq!(raw, library.get());
}

#[test]
#[ignore = "requires the platform samples and callers built from pinned Slang"]
fn platform_and_shared_libraries_match_cpp() {
    let probe = env::var_os("SLANG_LEXER_PROBE").unwrap();
    let regular = env::var_os("RSLANG_PLATFORM_LIBRARY").unwrap();
    let persistent = env::var_os("RSLANG_PLATFORM_UNCLOSABLE_LIBRARY").unwrap();
    assert!(Path::new(&regular).is_file() && Path::new(&persistent).is_file());
    let output = Command::new(&probe)
        .arg("platform")
        .arg(&regular)
        .arg(&persistent)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let regular = CString::new(regular.as_bytes()).unwrap();
    let persistent = CString::new(persistent.as_bytes()).unwrap();
    let cpp = String::from_utf8(output.stdout).unwrap();
    let rust = platform_cases(&regular, &persistent);
    assert_eq!(rust.lines().count(), cpp.lines().count());
    for (index, (actual, expected)) in rust.lines().zip(cpp.lines()).enumerate() {
        assert_eq!(actual, expected, "platform case {}", index + 1);
    }
    compare_com_loaders(&regular);

    let saw_unloaded_library = Arc::new(AtomicBool::new(false));
    let scope = BoxValue::create(Scope {
        path: regular.clone(),
        saw_unloaded_library: saw_unloaded_library.clone(),
    })
    .query::<SlangUnknown>()
    .unwrap();
    let handle = unsafe { SharedLibrary::load_platform(&regular) }.unwrap();
    let library = ScopeSharedLibrary::create(handle, &scope);
    drop(scope);
    assert!(!saw_unloaded_library.load(Ordering::Relaxed));
    drop(library);
    assert!(saw_unloaded_library.load(Ordering::Relaxed));
}
