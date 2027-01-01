// Writer contracts from Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use std::{
    ffi::{CStr, CString, c_char, c_void},
    fs,
};

use rslang::{
    castable::{SlangInterface, SlangUnknown},
    hex_dump_util as hex,
    include_system::{CANNOT_OPEN, FAIL, OK},
    writer::{
        BaseWriter, CallbackWriter, FileWriter, NullWriter, SlangWriter, StringWriter, WriterFlag,
        WriterHelper, WriterMode,
    },
};

#[test]
fn callback_terminates_exact_capacity_and_suppresses_empty_writes() {
    unsafe extern "C" fn collect(text: *const c_char, data: *mut c_void) {
        let output = unsafe { &mut *data.cast::<Vec<(usize, Vec<u8>)>>() };
        output.push((
            text.addr(),
            unsafe { CStr::from_ptr(text) }.to_bytes().to_vec(),
        ));
    }
    let mut messages = Vec::<(usize, Vec<u8>)>::new();
    let writer = unsafe { CallbackWriter::create(collect, (&raw mut messages).cast(), 0) };
    let helper = WriterHelper::new(&writer);
    assert_eq!(helper.write(b""), OK);
    assert_eq!(helper.write(b"a\0b"), OK);
    let raw = writer.get();
    let table = unsafe { &*(*raw).vtable };
    let area = unsafe { (table.begin_append_buffer)(raw.cast(), 5) };
    let interior = unsafe { area.add(1) };
    unsafe {
        std::ptr::copy_nonoverlapping(b"xabc!".as_ptr(), area.cast(), 5);
    }
    assert_eq!(unsafe { (table.write)(raw.cast(), interior, 3) }, OK);
    assert_eq!(unsafe { *area.add(4) }, 0);
    let start = unsafe { (table.begin_append_buffer)(raw.cast(), 3) };
    unsafe {
        std::ptr::copy_nonoverlapping(b"abc".as_ptr(), start.cast(), 3);
    }
    assert_eq!(
        unsafe { (table.end_append_buffer)(raw.cast(), start, 3) },
        OK
    );
    let mut calls = 0;
    assert_eq!(
        unsafe {
            helper.print(|_| {
                calls += 1;
                0
            })
        },
        OK
    );
    assert_eq!(calls, 1);
    assert_eq!(
        unsafe {
            helper.print(|buf| {
                libc::snprintf(buf.as_mut_ptr().cast(), buf.len(), c"%03d".as_ptr(), 7i32)
            })
        },
        OK
    );
    drop(writer);
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].1, b"a");
    assert_eq!(messages[1], (interior.addr(), b"abc".to_vec()));
    assert_eq!(messages[2], (start.addr(), b"abc".to_vec()));
    assert_eq!(messages[3].1, b"007");
}

#[test]
fn static_writer_survives_release_and_can_be_retained_again() {
    let writer = NullWriter::create(WriterFlag::IS_STATIC | WriterFlag::IS_CONSOLE);
    let raw = writer.get();
    assert!(WriterHelper::new(&writer).is_console());
    assert_eq!(
        writer
            .query::<SlangUnknown>()
            .unwrap()
            .get()
            .cast::<SlangWriter>(),
        raw
    );
    drop(writer);
    unsafe {
        let table = &*(*raw).vtable;
        let mut found = std::ptr::null_mut();
        assert_eq!(
            (table.unknown.query_interface)(raw.cast(), &SlangWriter::UUID, &mut found),
            OK
        );
        assert_eq!(found, raw.cast());
        assert_eq!((table.unknown.release)(found), 0);
        BaseWriter::destroy_static(raw);
    }
}

#[test]
fn file_factory_owns_the_stream_and_autoflush_exposes_bytes() {
    let path = std::env::temp_dir().join(format!("rslang-writer-{}.bin", std::process::id()));
    let name = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    let writer =
        FileWriter::create_binary(&name, WriterFlag::AUTO_FLUSH | WriterFlag::IS_UNOWNED).unwrap();
    let helper = WriterHelper::new(&writer);
    assert!(!helper.is_console());
    assert_eq!(helper.set_mode(WriterMode::Text), FAIL);
    assert_eq!(
        helper.set_mode(WriterMode::Binary),
        if cfg!(windows) { OK } else { FAIL }
    );
    assert_eq!(helper.write(b"a\0b\n"), OK);
    // The factory uses fopen_s on Windows, which denies concurrent opens.
    #[cfg(windows)]
    assert_eq!(fs::File::open(&path).unwrap_err().raw_os_error(), Some(32));
    drop(writer);
    assert_eq!(fs::read(&path).unwrap(), b"a\0b\n");

    // Observe flushing independently of closing. Use a stream shared with
    // readers and keep its ownership outside the writer.
    #[cfg(windows)]
    let file = unsafe {
        unsafe extern "C" {
            fn _fsopen(
                path: *const c_char,
                mode: *const c_char,
                share: libc::c_int,
            ) -> *mut libc::FILE;
        }
        const SH_DENYNO: libc::c_int = 0x40;
        _fsopen(name.as_ptr(), c"wb".as_ptr(), SH_DENYNO)
    };
    #[cfg(not(windows))]
    let file = unsafe { libc::fopen(name.as_ptr(), c"wb".as_ptr()) };
    assert!(!file.is_null());
    let shared =
        unsafe { FileWriter::from_file(file, WriterFlag::AUTO_FLUSH | WriterFlag::IS_UNOWNED) };
    assert_eq!(WriterHelper::new(&shared).write(b"visible"), OK);
    assert_eq!(fs::read(&path).unwrap(), b"visible");
    drop(shared);
    assert_eq!(unsafe { libc::fclose(file) }, 0);
    let text = FileWriter::create_text(&name, 0).unwrap();
    assert_eq!(WriterHelper::new(&text).put(c"text"), OK);
    drop(text);
    assert_eq!(fs::read(&path).unwrap(), b"text");
    fs::remove_file(path).unwrap();
    assert_eq!(FileWriter::create(&name, c"rb", 0).err(), Some(CANNOT_OPEN));
}

#[test]
fn marked_data_round_trips_and_preserves_partial_parse_results() {
    let bytes: Vec<u8> = (0..=255).collect();
    let mut output = Vec::new();
    let writer = unsafe { StringWriter::create(&raw mut output, 0) };
    assert_eq!(
        hex::dump_with_markers(&bytes, 13, WriterHelper::new(&writer)),
        OK
    );
    drop(writer);
    let mut parsed = Vec::new();
    assert_eq!(hex::parse_with_markers(&output, &mut parsed), OK);
    assert_eq!(bytes, parsed);
    assert_eq!(hex::parse(b"0fABz1", &mut parsed), FAIL);
    assert_eq!(parsed, [15, 171]);
    let (mut start, mut end) = (b"".as_slice(), b"none".as_slice());
    assert_eq!(
        hex::find_start_and_end_lines(b"\n--START-- 1 0\n00", &mut start, &mut end),
        FAIL
    );
    assert_eq!(start, b"--START-- 1 0");
    assert_eq!(end, b"none");
}

#[test]
fn panicking_formatter_releases_the_append_lock() {
    let writer = NullWriter::create(0);
    let helper = WriterHelper::new(&writer);
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        helper.print(|buf| {
            assert!(buf.is_empty());
            1
        })
    }));
    assert!(failed.is_err());
    assert_eq!(hex::dump(b"abc", 2, helper), OK);
}
