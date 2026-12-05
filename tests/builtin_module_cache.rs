// Exercises the pinned tools/slang-unit-test/unit-test-builtin-module-cache.cpp cases
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use rslang::{
    blob::ScopedAllocation,
    builtin_module_cache::BuiltinModuleCache,
    include_system::{FAIL, OK},
    io,
    shared_library::file_timestamp,
};

const TIMESTAMP: u64 = 0x0123_4567_89ab_cdef;
const PAYLOAD: &[u8] = b"\x12\x34\0\x56\xff";

struct TempFile(Vec<u8>);

impl TempFile {
    fn new() -> Self {
        Self(io::generate_temporary(b"rslang-builtin-module-cache").unwrap())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        io::remove_file(&self.0);
    }
}

#[test]
fn caches_require_a_matching_complete_timestamp() {
    let temporary = TempFile::new();
    let path = &temporary.0;
    let mut storage = ScopedAllocation::default();
    assert_eq!(BuiltinModuleCache::write(path, TIMESTAMP, PAYLOAD), OK);
    let payload = BuiltinModuleCache::read(path, TIMESTAMP, &mut storage).unwrap();
    assert_eq!(payload, PAYLOAD);
    let payload_ptr = payload.as_ptr();
    assert_eq!(payload_ptr, storage.data().wrapping_add(size_of::<u64>()));
    assert_eq!(
        BuiltinModuleCache::read(path, TIMESTAMP + 1, &mut storage),
        Err(FAIL)
    );

    assert_eq!(BuiltinModuleCache::write(path, 0, b"new data"), FAIL);
    assert_eq!(
        BuiltinModuleCache::read(path, TIMESTAMP, &mut storage),
        Ok(PAYLOAD)
    );
    assert_eq!(BuiltinModuleCache::write(path, TIMESTAMP, b""), OK);
    assert_eq!(
        BuiltinModuleCache::read(path, TIMESTAMP, &mut storage),
        Ok(b"".as_slice())
    );

    for size in 0..size_of::<u64>() {
        assert_eq!(
            io::write_all_bytes(path, &TIMESTAMP.to_ne_bytes()[..size]),
            OK
        );
        assert_eq!(
            BuiltinModuleCache::read(path, TIMESTAMP, &mut storage),
            Err(FAIL)
        );
    }
    assert_eq!(io::write_all_bytes(path, &0u64.to_ne_bytes()), OK);
    assert_eq!(
        BuiltinModuleCache::read(path, 0, &mut storage),
        Ok(b"".as_slice())
    );

    assert_ne!(file_timestamp(path), 0);
    assert_eq!(file_timestamp(b""), 0);
    assert_eq!(io::remove_file(path), OK);
    assert_eq!(file_timestamp(path), 0);
    assert!(BuiltinModuleCache::read(path, TIMESTAMP, &mut storage).is_err());
    assert_eq!(BuiltinModuleCache::write(path, 0, PAYLOAD), FAIL);
    assert!(!io::file_exists(path));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned C++ built-in module cache probe"]
fn cache_bytes_and_statuses_match_pinned_slang() {
    use std::{
        env,
        ffi::{CString, c_char},
        mem,
        os::unix::ffi::OsStrExt,
    };

    use rslang::{include_system::SlangResult, platform::SharedLibrary};

    type NativeWrite = unsafe extern "C" fn(*const c_char, u64, *const u8, usize) -> SlangResult;
    type NativeCheck =
        unsafe extern "C" fn(*const c_char, u64, *const u8, usize, *mut u32) -> SlangResult;

    let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
    let probe = CString::new(path.as_os_str().as_bytes()).unwrap();
    let probe = unsafe { SharedLibrary::load_platform(&probe) }.unwrap();
    let write = probe.symbol(c"writeNativeBuiltinModuleCache");
    let check = probe.symbol(c"checkNativeBuiltinModuleCache");
    assert!(!write.is_null() && !check.is_null());
    let write: NativeWrite = unsafe { mem::transmute(write) };
    let check: NativeCheck = unsafe { mem::transmute(check) };

    let rust_file = TempFile::new();
    let native_file = TempFile::new();
    let rust_path = CString::new(rust_file.0.as_slice()).unwrap();
    let native_path = CString::new(native_file.0.as_slice()).unwrap();
    let mut storage = ScopedAllocation::default();

    for payload in [PAYLOAD, &PAYLOAD[..0]] {
        assert_eq!(
            BuiltinModuleCache::write(&rust_file.0, TIMESTAMP, payload),
            OK
        );
        let native_status = unsafe {
            write(
                native_path.as_ptr(),
                TIMESTAMP,
                payload.as_ptr(),
                payload.len(),
            )
        };
        assert_eq!(native_status, OK);
        let mut native_bytes = Vec::new();
        let mut rust_bytes = Vec::new();
        assert_eq!(io::read_all_bytes(&native_file.0, &mut native_bytes), OK);
        assert_eq!(io::read_all_bytes(&rust_file.0, &mut rust_bytes), OK);
        assert_eq!(rust_bytes, native_bytes);
        assert_eq!(
            BuiltinModuleCache::read(&native_file.0, TIMESTAMP, &mut storage),
            Ok(payload)
        );
        let mut output_matches = 0;
        let status = unsafe {
            check(
                rust_path.as_ptr(),
                TIMESTAMP,
                payload.as_ptr(),
                payload.len(),
                &mut output_matches,
            )
        };
        assert_eq!((status, output_matches), (OK, 1));
    }

    let compare_read = |timestamp, storage: &mut ScopedAllocation| {
        let rust_status = BuiltinModuleCache::read(&rust_file.0, timestamp, storage)
            .map_or_else(|err| err, |_| OK);
        let mut output_matches = 0;
        let native_status = unsafe {
            check(
                rust_path.as_ptr(),
                timestamp,
                PAYLOAD.as_ptr(),
                0,
                &mut output_matches,
            )
        };
        assert_eq!((rust_status, 1), (native_status, output_matches));
    };
    compare_read(TIMESTAMP + 1, &mut storage);
    for size in 0..size_of::<u64>() {
        assert_eq!(
            io::write_all_bytes(&rust_file.0, &TIMESTAMP.to_ne_bytes()[..size]),
            OK
        );
        compare_read(TIMESTAMP, &mut storage);
    }
    assert_eq!(io::write_all_bytes(&rust_file.0, &0u64.to_ne_bytes()), OK);
    compare_read(0, &mut storage);
    let native_status = unsafe { write(rust_path.as_ptr(), 0, PAYLOAD.as_ptr(), PAYLOAD.len()) };
    assert_eq!(
        BuiltinModuleCache::write(&rust_file.0, 0, PAYLOAD),
        native_status
    );
    compare_read(0, &mut storage);
    assert_eq!(io::remove_file(&rust_file.0), OK);
    compare_read(TIMESTAMP, &mut storage);

    let missing_parent_path = [rust_file.0.as_slice(), b"/cache"].concat();
    let native_path = CString::new(missing_parent_path.as_slice()).unwrap();
    let native_status = unsafe {
        write(
            native_path.as_ptr(),
            TIMESTAMP,
            PAYLOAD.as_ptr(),
            PAYLOAD.len(),
        )
    };
    assert!(native_status < 0);
    assert_eq!(
        BuiltinModuleCache::write(&missing_parent_path, TIMESTAMP, PAYLOAD),
        native_status
    );
}
