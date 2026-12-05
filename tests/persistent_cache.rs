// Exercises tools/slang-unit-test/unit-test-{crypto,persistent-cache}.cpp
// at upstream revision 3024065830519bee5e45a13599ee5a6051edd90b.

use rslang::{
    blob::{RawBlob, ScopedAllocation, SlangBlob},
    castable::ComPtr,
    crypto::{DigestBuilder, DigestUtil, HashDigest, Sha1},
    include_system::{CANNOT_OPEN, NOT_FOUND, OK, PathType, SlangResult},
    io,
    persistent_cache::{Desc, Key, PersistentCache, Stats},
};

struct CacheDirectory(Vec<u8>);

impl CacheDirectory {
    fn new() -> Self {
        let path = io::generate_temporary(b"rslang-persistent-cache").unwrap();
        assert_eq!(io::remove_file(&path), OK);
        assert!(io::create_directory(&path));
        Self(path)
    }

    fn cache(&self, max_entry_count: isize) -> PersistentCache {
        PersistentCache::new(&Desc {
            directory: &self.0,
            max_entry_count,
        })
    }

    fn child(&self, name: &[u8]) -> Vec<u8> {
        io::combine_path(&self.0, name)
    }

    fn index(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        assert_eq!(io::read_all_bytes(&self.child(b"index"), &mut bytes), OK);
        bytes
    }
}

impl Drop for CacheDirectory {
    fn drop(&mut self) {
        io::remove_nonempty(&self.0);
    }
}

fn read(cache: &PersistentCache, key: &Key) -> (SlangResult, ComPtr<SlangBlob>) {
    let mut data = ComPtr::default();
    let status = cache.read_entry(key, &mut data);
    (status, data)
}

#[test]
fn digest_formats_and_builder_inputs_follow_native_bytes() {
    type Digest = HashDigest<8>;
    let data = Digest::from_hex(b"0123456789ABcdEF");
    assert_eq!(data.to_string(), "0123456789abcdef");
    assert_eq!(
        data.hash_code(),
        u32::from_ne_bytes([0x01, 0x23, 0x45, 0x67])
    );
    let blob = data.to_blob();
    assert_eq!(blob.buffer(), Some(data.as_bytes().as_slice()));
    assert_eq!(Digest::from_blob(&blob), data);
    assert_eq!(
        Digest::from_blob(&RawBlob::create(b"short")),
        Digest::default()
    );
    for invalid in [
        b"".as_slice(),
        b"invalid",
        b"0123456789abcdef0",
        b"1234567890abcdeX",
    ] {
        let mut output = [0xff; 8];
        assert!(!DigestUtil::string_to_digest(invalid, &mut output));
        assert_eq!(output, [0; 8]);
    }

    assert_eq!(
        Sha1::compute(b"").to_string(),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    assert_eq!(
        Sha1::compute(b"abc").to_string(),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );

    let mut builder = DigestBuilder::<Sha1>::default();
    builder.append_scalar(-1i64);
    builder.append_list(&[1i16, 2, 3, 4]);
    builder.append_blob(&blob);
    let mut empty_storage = ScopedAllocation::default();
    // An empty allocation has no logical bytes or terminator to initialize.
    let empty_blob = unsafe { RawBlob::move_create(&mut empty_storage) };
    assert!(empty_blob.buffer_pointer().is_null());
    assert_eq!(empty_blob.buffer_size(), 0);
    builder.append_blob(&empty_blob);
    builder.append_digest(&data);
    builder.append(b"text");
    let bytes = [
        (-1i64).to_ne_bytes().as_slice(),
        1i16.to_ne_bytes().as_slice(),
        2i16.to_ne_bytes().as_slice(),
        3i16.to_ne_bytes().as_slice(),
        4i16.to_ne_bytes().as_slice(),
        data.as_bytes(),
        data.as_bytes(),
        b"text",
    ]
    .concat();
    assert_eq!(builder.finalize(), Sha1::compute(&bytes));
}

#[test]
fn persistent_cache_rewrites_eviction_and_recovery() {
    let directory = CacheDirectory::new();
    let cache = directory.cache(2);
    let keys = [
        Sha1::compute(b"one"),
        Sha1::compute(b"two"),
        Sha1::compute(b"three"),
    ];
    assert_eq!(read(&cache, &keys[0]).0, NOT_FOUND);
    assert_eq!(cache.write_entry(&keys[0], &RawBlob::create(b"a")), OK);
    assert_eq!(cache.write_entry(&keys[1], &RawBlob::create(b"b")), OK);

    let mut duplicate_index = directory.index();
    let duplicate = duplicate_index[16..40].to_vec();
    duplicate_index[8..12].copy_from_slice(&3u32.to_ne_bytes());
    duplicate_index.extend_from_slice(&duplicate);
    assert_eq!(
        io::write_all_bytes(&directory.child(b"index"), &duplicate_index),
        OK
    );

    assert_eq!(
        cache.write_entry(&keys[0], &RawBlob::create(b"updated")),
        OK
    );
    assert_eq!(cache.stats().entry_count, 2);
    assert_eq!(directory.index().len(), 16 + 2 * 24);
    assert_eq!(cache.write_entry(&keys[2], &RawBlob::create(b"")), OK);
    assert_eq!(read(&cache, &keys[1]).0, NOT_FOUND);
    let (status, data) = read(&cache, &keys[0]);
    assert_eq!(status, OK);
    assert_eq!(data.buffer(), Some(b"updated".as_slice()));
    let (status, data) = read(&cache, &keys[2]);
    assert_eq!(status, OK);
    assert_eq!(data.buffer(), Some(b"".as_slice()));

    let reopened = directory.cache(2);
    assert_eq!(
        reopened.stats(),
        Stats {
            entry_count: 2,
            ..Stats::default()
        }
    );
    assert_eq!(
        io::remove_file(&directory.child(keys[2].to_string().as_bytes())),
        OK
    );
    assert_eq!(read(&reopened, &keys[2]).0, CANNOT_OPEN);
    assert_eq!(read(&reopened, &keys[2]).0, NOT_FOUND);
    assert_eq!(
        reopened.stats(),
        Stats {
            hit_count: 0,
            miss_count: 2,
            entry_count: 1
        }
    );

    assert_eq!(
        io::write_all_bytes(&directory.child(b"index"), b"invalid"),
        OK
    );
    assert!(read(&reopened, &keys[0]).0 < 0);
    assert_eq!(
        reopened.write_entry(&keys[1], &RawBlob::create(b"recovered")),
        OK
    );
    assert_eq!(reopened.stats().entry_count, 1);
    assert_eq!(
        io::write_all_bytes(&directory.child(b"orphan"), b"file"),
        OK
    );
    assert!(io::create_directory(&directory.child(b"subdir")));
    assert_eq!(reopened.clear(), OK);
    assert!(io::file_exists(&directory.child(b"lock")));
    assert!(!io::file_exists(&directory.child(b"orphan")));
    assert_eq!(
        io::path_type(&directory.child(b"subdir")),
        Ok(PathType::Directory)
    );
    assert_eq!(read(&reopened, &keys[1]).0, NOT_FOUND);
    reopened.reset_stats();
    assert_eq!(reopened.stats(), Stats::default());
}

#[test]
fn concurrent_writers_keep_all_index_entries_across_cache_handles() {
    let directory = CacheDirectory::new();
    let caches = [directory.cache(0), directory.cache(0)];
    let payload = |worker: u8, index: u8| [worker, index, 0xff];
    std::thread::scope(|threads| {
        for worker in 0..4u8 {
            let cache = &caches[usize::from(worker / 2)];
            threads.spawn(move || {
                for index in 0..12u8 {
                    let data = payload(worker, index);
                    assert_eq!(
                        cache.write_entry(&Sha1::compute(&data), &RawBlob::create(&data)),
                        OK
                    );
                }
            });
        }
    });

    let reopened = directory.cache(0);
    assert_eq!(reopened.stats().entry_count, 48);
    for worker in 0..4u8 {
        for index in 0..12u8 {
            let data = payload(worker, index);
            let (status, blob) = read(&reopened, &Sha1::compute(&data));
            assert_eq!(status, OK);
            assert_eq!(blob.buffer(), Some(data.as_slice()));
        }
    }
    assert_eq!(reopened.stats().hit_count, 48);
}

#[cfg(unix)]
#[test]
fn failed_index_updates_keep_rewritten_blobs_and_remove_unindexed_writes() {
    use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};

    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let directory = CacheDirectory::new();
    let cache = directory.cache(0);
    let original = Sha1::compute(b"original");
    let new = Sha1::compute(b"new");
    assert_eq!(cache.write_entry(&original, &RawBlob::create(b"old")), OK);

    let index = directory.child(b"index");
    let index_path = OsStr::from_bytes(&index);
    let original_permissions = fs::metadata(index_path).unwrap().permissions();
    let mut read_only = original_permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(index_path, read_only).unwrap();

    let rewrite_status = cache.write_entry(&original, &RawBlob::create(b"rewritten"));
    let new_status = cache.write_entry(&new, &RawBlob::create(b"new"));
    let (read_status, rewritten) = read(&cache, &original);
    fs::set_permissions(index_path, original_permissions).unwrap();

    assert_eq!(rewrite_status, CANNOT_OPEN);
    assert_eq!(new_status, CANNOT_OPEN);
    assert_eq!(read_status, CANNOT_OPEN);
    assert_eq!(rewritten.buffer(), Some(b"rewritten".as_slice()));
    assert!(!io::file_exists(
        &directory.child(new.to_string().as_bytes())
    ));
    assert_eq!(read(&cache, &new).0, NOT_FOUND);
    assert_eq!(read(&cache, &original).0, OK);
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{
        env,
        ffi::{CString, c_char, c_void},
        mem,
        os::unix::ffi::OsStrExt,
        ptr,
    };

    use super::*;
    use rslang::platform::SharedLibrary;

    fn probe() -> SharedLibrary {
        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        unsafe { SharedLibrary::load_platform(&path) }.unwrap()
    }

    #[test]
    #[ignore = "requires pinned Slang SHA-1 probe"]
    fn sha1_stream_boundaries_and_in_place_finalization_match_native() {
        type Sequence = unsafe extern "C" fn(*const u8, usize, *const u8, usize, *mut u8);
        let probe = probe();
        let symbol = probe.symbol(c"nativeSha1Sequence");
        assert!(!symbol.is_null());
        let sequence: Sequence = unsafe { mem::transmute(symbol) };

        let input: Vec<u8> = (0..300).map(|n| (n * 71) as u8).collect();
        for len in [0, 1, 55, 56, 57, 63, 64, 65, 127, 128, 129, 256] {
            for split in 0..=len {
                let (first, second) = input[..len].split_at(split);
                let mut native = [0; 80];
                unsafe {
                    sequence(
                        first.as_ptr(),
                        first.len(),
                        second.as_ptr(),
                        second.len(),
                        native.as_mut_ptr(),
                    )
                };
                let mut sha = Sha1::default();
                sha.update(first);
                sha.update(second);
                assert_eq!(
                    sha.finalize().as_bytes().as_slice(),
                    &native[..20],
                    "{len} at {split}"
                );
                assert_eq!(
                    sha.finalize().as_bytes().as_slice(),
                    &native[20..40],
                    "{len} at {split}"
                );
                sha.update(first);
                assert_eq!(
                    sha.finalize().as_bytes().as_slice(),
                    &native[40..60],
                    "{len} at {split}"
                );
                sha.init();
                sha.update(second);
                assert_eq!(
                    sha.finalize().as_bytes().as_slice(),
                    &native[60..],
                    "{len} at {split}"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires pinned Slang persistent cache probe"]
    fn cache_index_files_and_shared_access_match_native() {
        type Create = unsafe extern "C" fn(*const c_char, isize) -> *mut c_void;
        type Destroy = unsafe extern "C" fn(*mut c_void);
        type Read =
            unsafe extern "C" fn(*mut c_void, *const u8, *mut *mut SlangBlob) -> SlangResult;
        type Write = unsafe extern "C" fn(*mut c_void, *const u8, *const u8, usize) -> SlangResult;
        type Describe = unsafe extern "C" fn(*mut c_void, *mut isize);
        type Clear = unsafe extern "C" fn(*mut c_void) -> SlangResult;

        let probe = probe();
        let create = probe.symbol(c"createNativePersistentCache");
        let destroy = probe.symbol(c"destroyNativePersistentCache");
        let native_read = probe.symbol(c"readNativePersistentCache");
        let native_write = probe.symbol(c"writeNativePersistentCache");
        let describe = probe.symbol(c"describeNativePersistentCache");
        let clear = probe.symbol(c"clearNativePersistentCache");
        for symbol in [create, destroy, native_read, native_write, describe, clear] {
            assert!(!symbol.is_null());
        }
        let create: Create = unsafe { mem::transmute(create) };
        let destroy: Destroy = unsafe { mem::transmute(destroy) };
        let native_read: Read = unsafe { mem::transmute(native_read) };
        let native_write: Write = unsafe { mem::transmute(native_write) };
        let describe: Describe = unsafe { mem::transmute(describe) };
        let clear: Clear = unsafe { mem::transmute(clear) };

        struct NativeCache(*mut c_void, Destroy);
        impl Drop for NativeCache {
            fn drop(&mut self) {
                unsafe { (self.1)(self.0) };
            }
        }

        let rust_directory = CacheDirectory::new();
        let native_directory = CacheDirectory::new();
        let native_path = CString::new(native_directory.0.as_slice()).unwrap();
        let rust_path = CString::new(rust_directory.0.as_slice()).unwrap();
        let rust = rust_directory.cache(2);
        let native = NativeCache(unsafe { create(native_path.as_ptr(), 2) }, destroy);
        let keys = [
            Sha1::compute(b"one"),
            Sha1::compute(b"two"),
            Sha1::compute(b"three"),
        ];
        let payload = b"a\0\xff";
        let run_write = |index: usize, bytes: &[u8]| {
            let key = &keys[index];
            let actual = rust.write_entry(key, &RawBlob::create(bytes));
            let expected = unsafe {
                native_write(
                    native.0,
                    key.as_bytes().as_ptr(),
                    bytes.as_ptr(),
                    bytes.len(),
                )
            };
            assert_eq!(actual, expected);
            assert_eq!(rust_directory.index(), native_directory.index());
        };
        run_write(0, payload);
        run_write(1, &payload[..0]);
        run_write(0, b"rewritten");
        run_write(2, b"another");

        let compare = rust.stats();
        let mut counts = [0; 3];
        unsafe { describe(native.0, counts.as_mut_ptr()) };
        assert_eq!(
            counts,
            [compare.hit_count, compare.miss_count, compare.entry_count]
        );

        let native_on_rust = NativeCache(unsafe { create(rust_path.as_ptr(), 2) }, destroy);
        let rust_on_native = native_directory.cache(2);
        for key in &keys {
            let (actual_status, rust_blob) = read(&rust_on_native, key);
            let mut native_blob = ptr::null_mut();
            let expected_status =
                unsafe { native_read(native_on_rust.0, key.as_bytes().as_ptr(), &mut native_blob) };
            let mut expected_blob = ComPtr::default();
            unsafe { expected_blob.attach(native_blob) };
            assert_eq!(actual_status, expected_status);
            assert_eq!(rust_blob.buffer(), expected_blob.buffer());
            assert_eq!(rust_directory.index(), native_directory.index());
        }
        assert_eq!(rust.clear(), unsafe { clear(native.0) });
        assert!(!io::file_exists(&rust_directory.child(b"index")));
        assert!(!io::file_exists(&native_directory.child(b"index")));
    }
}
