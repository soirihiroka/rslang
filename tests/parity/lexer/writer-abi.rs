// Paired with tests/parity/lexer/com-writer.cpp at Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use super::Probe;
use std::{
    ffi::{CStr, c_char, c_void},
    mem, ptr,
    rc::Rc,
};

use rslang::{
    castable::ComPtr,
    hex_dump_util as hex,
    include_system::OK,
    std_writers::{StdWriters, WRITER_CHANNEL_COUNT, WriterChannel},
    writer::{
        CallbackWriter, FileWriter, NullWriter, SlangWriter, StringWriter, WriterFlag, WriterHelper,
    },
};

unsafe extern "C" fn record(text: *const c_char, context: *mut c_void) {
    let bytes = unsafe { &mut *context.cast::<Vec<u8>>() };
    bytes.extend_from_slice(unsafe { CStr::from_ptr(text) }.to_bytes());
    bytes.push(b'|');
}

#[test]
#[ignore = "requires the pinned C++ caller"]
fn writer_vtable_matches_pinned_headers_and_implementations() {
    type Native = unsafe extern "C" fn(i32, *mut u32, *mut u8) -> usize;
    type Inspect = unsafe extern "C" fn(*mut SlangWriter, *mut u32, i32);
    type Callback = unsafe extern "C" fn(*mut SlangWriter, *mut u8) -> usize;
    let probe = Probe::open();
    let native: Native = unsafe { mem::transmute(probe.symbol(c"inspectNativeWriter")) };
    let inspect: Inspect = unsafe { mem::transmute(probe.symbol(c"inspectWriter")) };
    let callback: Callback = unsafe { mem::transmute(probe.symbol(c"inspectCallback")) };
    for kind in 0..3 {
        let mut expected = [0; 19];
        let mut output = [0; 64];
        let count = unsafe { native(kind, expected.as_mut_ptr(), output.as_mut_ptr()) };
        let mut observed = [0; 19];
        let mut bytes = Vec::new();
        let mut file = ptr::null_mut();
        let writer = match kind {
            0 => unsafe { StringWriter::create(&raw mut bytes, WriterFlag::IS_CONSOLE) },
            1 => NullWriter::create(0),
            _ => unsafe {
                file = libc::tmpfile();
                assert!(!file.is_null());
                FileWriter::from_file(file, WriterFlag::IS_UNOWNED | WriterFlag::AUTO_FLUSH)
            },
        };
        unsafe { inspect(writer.get(), observed.as_mut_ptr(), kind) };
        drop(writer);
        if !file.is_null() {
            bytes.resize(64, 0);
            unsafe {
                libc::rewind(file);
                let n = libc::fread(bytes.as_mut_ptr().cast(), 1, bytes.len(), file);
                bytes.truncate(n);
                libc::fclose(file);
            }
        }
        assert_eq!(observed, expected, "writer {kind}");
        assert_eq!(bytes, &output[..count], "writer {kind}");
    }
    let mut output = [0; 64];
    let count = unsafe { callback(ptr::null_mut(), output.as_mut_ptr()) };
    assert_eq!(&output[..count], b"a|final|abc|");
    let mut bytes = Vec::<u8>::new();
    let writer = unsafe { CallbackWriter::create(record, (&raw mut bytes).cast(), 0) };
    unsafe { callback(writer.get(), output.as_mut_ptr()) };
    drop(writer);
    assert_eq!(bytes, &output[..count]);
}

#[test]
#[ignore = "requires the pinned C++ caller"]
fn standard_channels_match_slang() {
    let probe = Probe::open();
    let inspect: unsafe extern "C" fn(*mut u32) =
        unsafe { mem::transmute(probe.symbol(c"inspectStdWriters")) };
    let mut expected = [0; 9];
    unsafe { inspect(expected.as_mut_ptr()) };
    let first = unsafe { StdWriters::init_default_singleton() };
    let second = unsafe { StdWriters::init_default_singleton() };
    let observed = [
        Rc::ptr_eq(&first, &second) as u32,
        WRITER_CHANNEL_COUNT as u32,
        WriterChannel::Diagnostic as u32,
        WriterChannel::StdOutput as u32,
        WriterChannel::StdError as u32,
        first.writer(WriterChannel::Diagnostic).is_null() as u32,
        first.debug_callback().is_null() as u32,
        unsafe { StdWriters::out() }.is_console() as u32,
        unsafe { StdWriters::error() }.is_console() as u32,
    ];
    first.flush_writers();
    StdWriters::set_singleton(None);
    assert_eq!(observed, expected);
}

unsafe extern "C" fn dump(writer: *mut SlangWriter) -> i32 {
    let owned = unsafe { ComPtr::from_borrowed(writer) };
    hex::dump_with_markers(&[0, 1, 2], 2, WriterHelper::new(&owned))
}

#[test]
#[ignore = "requires the pinned C++ caller"]
fn hex_dump_stops_at_the_same_failed_write() {
    type Run =
        unsafe extern "C" fn(i32, *mut i32, Option<unsafe extern "C" fn(*mut SlangWriter) -> i32>);
    let probe = Probe::open();
    let run: Run = unsafe { mem::transmute(probe.symbol(c"compareWriterFailure")) };
    for fail_at in 0..=7 {
        let (mut native, mut rust) = ([0; 32], [0; 32]);
        unsafe {
            run(fail_at, native.as_mut_ptr(), None);
            run(fail_at, rust.as_mut_ptr(), Some(dump));
        }
        assert_eq!(native, rust, "failure at write {fail_at}");
    }
}

#[test]
#[ignore = "requires the pinned C++ caller"]
fn hex_bytes_and_parser_results_match_slang() {
    type Dump = unsafe extern "C" fn(i32, *const u8, usize, i32, *mut u8, usize) -> usize;
    type Parse = unsafe extern "C" fn(bool, *const u8, usize, *mut u8, *mut i32) -> usize;
    let probe = Probe::open();
    let dump: Dump = unsafe { mem::transmute(probe.symbol(c"dumpHex")) };
    let parse: Parse = unsafe { mem::transmute(probe.symbol(c"parseHex")) };
    let compare_parse = |markers, text: &[u8]| {
        let mut output = vec![0; text.len() + 1];
        let mut expected = 0;
        let count = unsafe {
            parse(
                markers,
                text.as_ptr(),
                text.len(),
                output.as_mut_ptr(),
                &mut expected,
            )
        };
        let mut bytes = vec![73];
        let status = if markers {
            hex::parse_with_markers(text, &mut bytes)
        } else {
            hex::parse(text, &mut bytes)
        };
        assert_eq!(status, expected, "{text:?}");
        assert_eq!(bytes, &output[..count], "{text:?}");
    };
    let data: Vec<u8> = (0..=255).collect();
    for bytes in [&[][..], &[255], &data[..13], &data[..]] {
        for width in [-1, 1, 3, 16, 64] {
            for kind in 0..4 {
                if width < 0 && kind != 1 {
                    continue;
                }
                let mut output = vec![0; 4096];
                let count = unsafe {
                    dump(
                        kind,
                        bytes.as_ptr(),
                        bytes.len(),
                        width,
                        output.as_mut_ptr(),
                        output.len(),
                    )
                };
                let mut observed = Vec::new();
                let writer = unsafe { StringWriter::create(&raw mut observed, 0) };
                let helper = WriterHelper::new(&writer);
                let status = match kind {
                    0 => hex::dump(bytes, width, helper),
                    1 => hex::dump_source_bytes(bytes, width, helper),
                    2 => hex::dump_with_markers(bytes, width, helper),
                    _ => {
                        hex::dump_value(0xf0e1abcd, helper);
                        OK
                    }
                };
                drop(writer);
                assert_eq!(status, OK);
                assert_eq!(observed, &output[..count]);
                if kind == 0 || kind == 2 {
                    compare_parse(kind == 2, &observed);
                }
            }
        }
    }
    for text in [
        b"".as_slice(),
        b"z",
        b"12xz",
        b"AA\n\rBB\r\tFF\n1",
        b"aa bb\nccz",
        b"AA0 ",
        b"--END--\n--START-- 1 15",
        b"--START--  0 0\n--END--",
        b"--START-- 1 0\n00\n--END--",
        b"pre\n--START-- 0x1 0xff\r\nff\n--END--",
        b"--START-- 1 -1\nff\n--END--tail",
        b"--START-- 1 1\n01ff\n--END--",
        b"--START-- 1 0\n01xz\n--END--",
    ] {
        compare_parse(false, text);
        compare_parse(true, text);
    }
}
