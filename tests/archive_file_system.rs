use std::{ffi::CStr, ptr};

use rslang::{
    archive_file_system::{
        ARCHIVE_TYPE_RIFF, ARCHIVE_TYPE_RIFF_DEFLATE, ARCHIVE_TYPE_RIFF_LZ4, ARCHIVE_TYPE_ZIP,
        ArchiveFileSystem, MAX_ARCHIVE_FILE_UNCOMPRESSED_SIZE, create_archive_file_system,
        load_archive_file_system,
    },
    blob::{OUT_OF_MEMORY, SlangBlob},
    castable::ComPtr,
    file_system::{SlangFileSystem, SlangFileSystemExt, SlangMutableFileSystem},
    include_system::{FAIL, NOT_FOUND, OK, PathType},
    riff::{Builder, FourCC},
};

const FORMATS: [i32; 4] = [
    ARCHIVE_TYPE_ZIP,
    ARCHIVE_TYPE_RIFF,
    ARCHIVE_TYPE_RIFF_DEFLATE,
    ARCHIVE_TYPE_RIFF_LZ4,
];

const CONTENT: &[u8] = b"payload with an embedded nul\0and trailing bytes";

fn create_directory(file_system: &ComPtr<SlangMutableFileSystem>, path: &CStr) {
    let raw = file_system.get();
    assert_eq!(
        unsafe { ((*(*raw).vtable).create_directory)(raw.cast(), path.as_ptr()) },
        OK
    );
}

fn save(file_system: &ComPtr<SlangMutableFileSystem>, path: &CStr, data: &[u8]) {
    let raw = file_system.get();
    assert_eq!(
        unsafe {
            ((*(*raw).vtable).save_file)(
                raw.cast(),
                path.as_ptr(),
                data.as_ptr().cast(),
                data.len(),
            )
        },
        OK
    );
}

fn remove(file_system: &ComPtr<SlangMutableFileSystem>, path: &CStr) {
    let raw = file_system.get();
    assert_eq!(
        unsafe { ((*(*raw).vtable).remove)(raw.cast(), path.as_ptr()) },
        OK
    );
}

fn store(file_system: &ComPtr<SlangMutableFileSystem>, own: bool) -> ComPtr<SlangBlob> {
    let archive = file_system.query::<ArchiveFileSystem>().unwrap();
    let raw = archive.get();
    let mut output = ComPtr::default();
    assert_eq!(
        unsafe { ((*(*raw).vtable).store_archive)(raw.cast(), own, output.write_ref()) },
        OK
    );
    output
}

fn load(file_system: &ComPtr<SlangFileSystemExt>, path: &CStr, bytes: &[u8]) {
    let load = file_system.query::<SlangFileSystem>().unwrap();
    let (status, blob) = load.load_file(path);
    assert_eq!(status, OK, "path {path:?}");
    assert_eq!(blob.buffer().unwrap(), bytes, "path {path:?}");
}

#[test]
fn all_archives_reopen_with_contents_and_directory_types() {
    for format in FORMATS {
        let fs = create_archive_file_system(format).unwrap();
        create_directory(&fs, c"dir");
        create_directory(&fs, c"dir/empty");
        save(&fs, c"dir/hello", CONTENT);
        save(&fs, c"zero", b"");
        let saved = store(&fs, true);

        let reopened = load_archive_file_system(saved.buffer().unwrap()).unwrap();
        load(&reopened, c"dir/./hello", CONTENT);
        load(&reopened, c"zero", b"");
        let mut kind = PathType::File;
        assert_eq!(reopened.get_path_type(c"dir/empty", &mut kind), OK);
        assert_eq!(kind, PathType::Directory);
        let load_only = reopened.query::<SlangFileSystem>().unwrap();
        assert_eq!(load_only.load_file(c"dir/missing").0, NOT_FOUND);
    }
    assert!(matches!(create_archive_file_system(0), Err(FAIL)));
    assert!(matches!(
        load_archive_file_system(b"unknown archive"),
        Err(FAIL)
    ));
}

#[test]
fn zip_shared_bytes_survive_rewrite_and_tombstones_compact() {
    let fs = create_archive_file_system(ARCHIVE_TYPE_ZIP).unwrap();
    save(&fs, c"implicit/one", CONTENT);
    save(&fs, c"implicit/two", b"two");
    let original = store(&fs, false);
    let original_bytes = original.buffer().unwrap().to_vec();
    assert!(original_bytes.starts_with(b"PK"));

    let ext = fs.query::<SlangFileSystemExt>().unwrap();
    let mut kind = PathType::File;
    assert_eq!(ext.get_path_type(c"implicit", &mut kind), OK);
    assert_eq!(kind, PathType::Directory);

    // Reading the stored ZIP, then saving again exercises the transition
    // where miniz would otherwise take ownership of the shared allocation.
    save(&fs, c"implicit/three", b"three");
    remove(&fs, c"implicit/one");
    let compacted = store(&fs, false);
    remove(&fs, c"implicit/two");
    save(&fs, c"implicit/four", b"four");
    let final_zip = store(&fs, true);
    drop(ext);
    drop(fs);
    assert_eq!(original.buffer().unwrap(), original_bytes);

    let reopened = load_archive_file_system(final_zip.buffer().unwrap()).unwrap();
    load(&reopened, c"implicit/three", b"three");
    load(&reopened, c"implicit/four", b"four");
    let load_only = reopened.query::<SlangFileSystem>().unwrap();
    assert_eq!(load_only.load_file(c"implicit/one").0, NOT_FOUND);
    assert_eq!(load_only.load_file(c"implicit/two").0, NOT_FOUND);

    let earlier = load_archive_file_system(compacted.buffer().unwrap()).unwrap();
    load(&earlier, c"implicit/two", b"two");
}

#[test]
fn riff_rejects_missing_headers_and_oversized_decoded_entries() {
    let mut builder = Builder::default();
    let root = builder.add_root(FourCC::from_bytes(*b"Scon"));
    let no_header = builder.write_to_blob().unwrap();
    assert!(matches!(
        load_archive_file_system(no_header.buffer().unwrap()),
        Err(FAIL)
    ));

    let Ok(oversized) = u32::try_from(MAX_ARCHIVE_FILE_UNCOMPRESSED_SIZE.saturating_add(1)) else {
        return;
    };
    let compression = builder.add_data_chunk(root, FourCC::from_bytes(*b"Shea"));
    builder.add_data(compression, &2u32.to_ne_bytes());
    let entry = builder.add_data_chunk(root, FourCC::from_bytes(*b"Sfil"));
    for value in [1, oversized, 2, PathType::File as u32] {
        builder.add_data(entry, &value.to_ne_bytes());
    }
    builder.add_data(entry, b"a\0\0");
    let archive = builder.write_to_blob().unwrap();
    let fs = load_archive_file_system(archive.buffer().unwrap()).unwrap();
    let raw = fs.get().cast::<SlangFileSystem>();
    let mut out = ptr::dangling_mut();
    assert_eq!(
        unsafe { ((*(*raw).vtable).load_file)(raw.cast(), c"a".as_ptr(), &mut out) },
        OUT_OF_MEMORY
    );
    assert_eq!(out, ptr::dangling_mut());
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{
        env,
        ffi::{CString, c_void},
        mem,
        os::unix::ffi::OsStrExt,
    };

    use rslang::{
        file_system::FileSystemPathKind, include_system::SlangResult, platform::SharedLibrary,
    };

    use super::*;

    fn load_fixture_data(fs: &ComPtr<SlangFileSystemExt>, format: i32, updated: bool) {
        load(fs, c"work/code", b"R\0\xffS");
        load(fs, c"zero", b"");
        load(
            fs,
            c"work/pattern",
            &b"shader payload to compress repetitively".repeat(200),
        );
        if updated {
            load(fs, c"work/next", b"next\0entry\0");
        }
        let mut kind = PathType::File;
        assert_eq!(fs.get_path_type(c"/work/empty", &mut kind), OK);
        assert_eq!(kind, PathType::Directory);
        let (status, canonical) = fs.get_path(FileSystemPathKind::Canonical, c"/work/./empty");
        assert_eq!(status, OK);
        let expected = if format == ARCHIVE_TYPE_ZIP {
            b"work/empty/".as_slice()
        } else {
            b"work/empty"
        };
        assert_eq!(canonical.buffer().unwrap(), expected);
    }

    fn normalize_zip_time(mut archive: Vec<u8>) -> Vec<u8> {
        let eocd = archive
            .windows(4)
            .rposition(|mark| mark == b"PK\x05\x06")
            .unwrap();
        let u16_at = |bytes: &[u8], offset| {
            u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize
        };
        let u32_at = |bytes: &[u8], offset| {
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
        };
        let count = u16_at(&archive, eocd + 10);
        let mut entry = u32_at(&archive, eocd + 16);
        for _ in 0..count {
            assert_eq!(&archive[entry..entry + 4], b"PK\x01\x02");
            let local = u32_at(&archive, entry + 42);
            assert_eq!(&archive[local..local + 4], b"PK\x03\x04");
            archive[local + 10..local + 14].fill(0);
            archive[entry + 12..entry + 16].fill(0);
            entry += 46
                + u16_at(&archive, entry + 28)
                + u16_at(&archive, entry + 30)
                + u16_at(&archive, entry + 32);
        }
        assert_eq!(entry, eocd);
        archive
    }

    fn comparable(blob: &ComPtr<SlangBlob>, format: i32) -> Vec<u8> {
        let raw = blob.buffer().unwrap().to_vec();
        if format == ARCHIVE_TYPE_ZIP {
            normalize_zip_time(raw)
        } else {
            raw
        }
    }

    #[test]
    #[ignore = "requires the pinned C++ archive caller and Slang archive implementation"]
    fn cxx_and_rust_cross_read_and_modify_archives() {
        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        type Create = unsafe extern "C" fn(i32, *mut *mut SlangMutableFileSystem) -> SlangResult;
        type Load =
            unsafe extern "C" fn(*const c_void, usize, *mut *mut SlangFileSystemExt) -> SlangResult;
        type Write = unsafe extern "C" fn(
            *mut SlangMutableFileSystem,
            bool,
            *mut *mut SlangBlob,
        ) -> SlangResult;
        let create = probe.symbol(c"createNativeArchiveFixture");
        let open = probe.symbol(c"loadNativeArchiveFixture");
        let write = probe.symbol(c"writeArchiveFixture");
        assert!(!create.is_null() && !open.is_null() && !write.is_null());
        let create: Create = unsafe { mem::transmute(create) };
        let open: Load = unsafe { mem::transmute(open) };
        let write: Write = unsafe { mem::transmute(write) };
        let open_cpp = |serialized: &ComPtr<SlangBlob>| {
            let bytes = serialized.buffer().unwrap();
            let mut fs = ComPtr::default();
            assert_eq!(
                unsafe { open(bytes.as_ptr().cast(), bytes.len(), fs.write_ref()) },
                OK
            );
            fs
        };
        let run_writer = |fs: &ComPtr<SlangMutableFileSystem>, update| {
            let mut saved = ComPtr::default();
            assert_eq!(unsafe { write(fs.get(), update, saved.write_ref()) }, OK);
            saved
        };
        for format in FORMATS {
            let mut cpp_fs = ComPtr::default();
            assert_eq!(unsafe { create(format, cpp_fs.write_ref()) }, OK);
            let rust_fs = create_archive_file_system(format).unwrap();
            let cpp_archive = run_writer(&cpp_fs, false);
            let rust_archive = run_writer(&rust_fs, false);
            assert_eq!(
                comparable(&cpp_archive, format),
                comparable(&rust_archive, format),
                "archive type {format}"
            );

            let cpp_read = open_cpp(&rust_archive);
            let rust_read = load_archive_file_system(cpp_archive.buffer().unwrap()).unwrap();
            load_fixture_data(&cpp_read, format, false);
            load_fixture_data(&rust_read, format, false);
            let cpp_updated = run_writer(&cpp_read.query().unwrap(), true);
            let rust_updated = run_writer(&rust_read.query().unwrap(), true);
            assert_eq!(
                comparable(&cpp_updated, format),
                comparable(&rust_updated, format),
                "updated archive type {format}"
            );
            load_fixture_data(&open_cpp(&rust_updated), format, true);
            let reopened = load_archive_file_system(cpp_updated.buffer().unwrap()).unwrap();
            load_fixture_data(&reopened, format, true);
        }
    }
}
