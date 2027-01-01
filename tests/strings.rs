// Slang 3024065830519bee5e45a13599ee5a6051edd90b string contracts.
use rslang::{slang_string::*, slice_allocator::SliceUtil};

#[test]
fn shared_storage_and_append_lifetimes() {
    let mut s = SlangString::new(b"ab\0c");
    let kept = s.substring(1, 20);
    assert_eq!(kept.bytes(), b"b\0c");
    assert_eq!(s, SlangString::new(b"ab"));
    assert!(s.equals(&SlangString::new(b"AB"), false));
    assert_eq!(
        SliceUtil::as_terminated_char_slice(&s).terminated(),
        b"ab\0c\0"
    );
    assert_eq!(SliceUtil::as_char_slice(&s), s.bytes());
    let mut p = s.prepare_for_append(6);
    p.fill(b'x');
    p.commit(2);
    assert_eq!(s.terminated(), b"ab\0cxx\0");
    s.prepare_for_append(4).fill(b'y');
    assert_eq!(s.terminated(), b"ab\0cxx\0");
    assert_eq!(kept.bytes(), b"b\0c");
    let mut other = s.clone();
    other.reduce_length(0);
    assert!(other.representation().is_none());
    s.reduce_length(0);
    assert!(s.starts_with(b""));
    assert_eq!(s.terminated(), b"\0");
    assert_eq!(SliceUtil::as_terminated_char_slice(&s).terminated(), b"\0");
}

#[test]
fn representation_growth_preserves_initialized_bytes() {
    let mut rep = StringRepresentation::create(b"abc").unwrap();
    let copy = rep.clone_with_capacity(10);
    assert_eq!(copy.terminated(), b"abc\0");
    rep.ensure_capacity(11);
    assert_eq!(rep.capacity(), 12);
    assert_eq!(rep.terminated(), copy.terminated());
    rep.set_contents_from_range(1..3);
    assert_eq!(rep.terminated(), b"bc\0");
    let mut builder = StringBuilder::with_capacity(1);
    builder.append_i64(i64::MIN, 16);
    assert_eq!(builder.bytes(), b"-8000000000000000");
    builder.clear();
    builder.append_float(1.25f32);
    assert_eq!(builder.bytes(), b"1.25");
    let wide = SlangString::from_unicode_point(0x1F642).to_wide(None);
    assert_eq!(wide.units().len(), if cfg!(windows) { 2 } else { 1 });
    assert_eq!(wide.terminated().last(), Some(&0));
    let terminated = UnownedTerminatedStringSlice::new(b"\0b\0");
    assert_eq!(terminated.as_slice().bytes(), b"\0b");
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use std::{env, fmt::Write, process::Command};

    fn dump(out: &mut String, s: &SlangString) {
        write!(
            out,
            "{} {} {} {}{} ",
            s.capacity(),
            s.len(),
            s.terminated()[s.len()],
            u8::from(s.starts_with(b"")),
            u8::from(s.ends_with(b""))
        )
        .unwrap();
        for byte in s.bytes() {
            write!(out, "{byte:02x}").unwrap();
        }
        out.push('\n');
    }

    fn storage(out: &mut String) {
        let mut a = SlangString::default();
        dump(out, &a);
        a.append_repeated_char(b'Z', 0);
        a.append(b"hello");
        let mut b = SlangString::default();
        b.append_string(&a);
        writeln!(
            out,
            "{}",
            u8::from(a.bytes().as_ptr() == b.bytes().as_ptr())
        )
        .unwrap();
        let part = StringSlice::new(&a, 1..4);
        a.reduce_length(2);
        dump(out, &a);
        b.append(&part);
        dump(out, &b);
        let mut p = b.prepare_for_append(41);
        p[..5].copy_from_slice(b"a\0bcd");
        p.commit(3);
        dump(out, &b);
        b.reduce_length(0);
        dump(out, &b);
        a = SlangString::new(&part);
        a.append_repeated_char(b'!', 18);
        dump(out, &a);
        let mut rep = a.detach().unwrap();
        dump(out, &a);
        std::sync::Arc::get_mut(&mut rep)
            .unwrap()
            .set_contents_from_range(1..4);
        dump(out, &SlangString::from_representation(Some(rep)));
        let mut builder = StringBuilder::default();
        dump(out, &builder);
        builder.append(b"hello");
        builder.end_line();
        let old = builder.produce_string();
        builder.ensure_capacity(8);
        builder.append_i32(-2, 10);
        builder.append_char(b' ');
        builder.append_u32(3, 10);
        dump(out, &old);
        dump(out, &builder);
        builder.clear();
        dump(out, &builder);
    }

    fn numbers(out: &mut String) {
        for radix in 2..=36 {
            let mut value = SlangString::default();
            value.append_i32(i32::MIN, radix);
            value.append_u32(u32::MAX, radix);
            value.append_i64(i64::MIN, radix);
            value.append_u64(u64::MAX, radix);
            let mut temp = [0; 64];
            let len = int_to_ascii(&mut temp, -255, radix, 9);
            value.append(&temp[..len]);
            dump(out, &value);
        }
        let mut value = SlangString::default();
        value.append_hash32(0x12abc);
        value.append_hash64(0xfedcba9876543210);
        value.append_float(0.75f32);
        unsafe {
            value.append_float_format(-123456.789, c"%.12e");
            value.append_float_format(0.0, c"%140g");
        }
        dump(out, &value);
        for text in [
            "",
            "0xFa",
            "0XFa",
            "  -037junk",
            "3.141592653589793",
            "9999999999999999999999",
            "-4294967295",
            "1.75e-8",
            "0x1.2p3",
        ] {
            let s = SlangString::new(text.as_bytes());
            for radix in [0, 8, 10, 16, 36] {
                write!(
                    out,
                    "{} {} ",
                    string_to_int(&s, radix),
                    string_to_uint(&s, radix)
                )
                .unwrap();
            }
            writeln!(
                out,
                "{} {}",
                string_to_double(&s).to_bits(),
                string_to_float(&s).to_bits()
            )
            .unwrap();
        }
    }

    fn slices(out: &mut String) {
        let slice = UnownedStringSlice(Some(b" \t\rAB\0xAb!\n "));
        let s = SlangString::new(&slice);
        for t in [s.trim(), s.trim_start(), s.trim_end()] {
            dump(out, &SlangString::new(&t));
        }
        for t in [slice.trim(), slice.trim_start(), slice.trim_char(b' ')] {
            dump(out, &SlangString::new(&t));
        }
        dump(out, &SlangString::new(&s.substring(5, 90)));
        dump(out, &SlangString::new(&slice.substring(2, 50)));
        for t in [s.to_lower(), s.to_upper(), c"+" + &s, &s + c"+", &s + &s] {
            dump(out, &t);
        }
        for (i, idx) in [
            s.index_of(b"x", 0),
            s.index_of(b"x", 6),
            s.index_of(b"", s.len()),
            s.index_of_char(b'x', 0),
            s.last_index_of(b'A'),
            slice.index_of(b"\0x"),
            slice.index_of(b""),
            slice.last_index_of(b'b'),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                out.push(' ');
            }
            write!(out, "{}", idx.map_or(-1, |v| v as isize)).unwrap();
        }
        out.push('\n');
        let other = SlangString::new(b" \t\rAB");
        for flag in [
            s == other,
            s == other.as_slice(),
            s.equals(&other.to_lower(), false),
            s.contains(b"Ab"),
            s.ends_with(b"Ab!\n "),
            s.starts_with(b" \t"),
            slice.starts_with_case_insensitive(b" \t\rab"),
            slice.ends_with_case_insensitive(b"AB!\n "),
            slice.eq_ignore_ascii_case(s.to_lower().bytes()),
            slice.contains_slice(slice.tail(2)),
            slice.contains_address(slice.as_ptr_range().end),
        ] {
            write!(out, "{}", u8::from(flag)).unwrap();
        }
        writeln!(out, " {}", compare(&slice, &slice.head(2))).unwrap();
        let mut stream = Vec::new();
        s.write_to(&mut stream).unwrap();
        dump(out, &SlangString::new(&stream));
        let bytes = std::array::from_fn::<_, 105, _>(|i| (193 * i) as u8);
        for i in 0..=104 {
            let part = UnownedStringSlice::from(&bytes[..i]);
            let text = SlangString::new(&part);
            let copied = ImmutableHashedString::new(&text);
            let moved = ImmutableHashedString::from_moved(SlangString::new(&part));
            writeln!(
                out,
                "{} {} {} {} {}{}",
                part.hash_code(),
                text.hash_code(),
                copied.hash_code(),
                moved.hash_code(),
                u8::from(copied == moved),
                u8::from(moved == part)
            )
            .unwrap();
        }
    }

    fn wide(out: &mut String) {
        let input = [65, 0xE9, 0, 0x20AC, 0x1F642, 0];
        for s in [
            SlangString::default(),
            SlangString::from_wide_char(0xE9),
            SlangString::from_wide_c_str(&input),
            SlangString::from_wide(&input[..5]),
            SlangString::from_unicode_point(0x1F642),
        ] {
            dump(out, &s);
            let mut count = 999;
            let w = s.to_wide(Some(&mut count));
            let copy = w.clone();
            write!(out, "{count} {}", copy.units().len()).unwrap();
            for unit in copy.terminated() {
                write!(out, " {unit}").unwrap();
            }
            out.push('\n');
        }
    }

    #[test]
    #[ignore = "requires pinned native string probe"]
    fn storage_formatting_slices_and_wide_strings_match_slang() {
        let native = Command::new(env::var_os("SLANG_LEXER_PROBE").unwrap())
            .arg("strings")
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        let mut out = String::new();
        storage(&mut out);
        numbers(&mut out);
        slices(&mut out);
        wide(&mut out);
        let expected = String::from_utf8(native.stdout).unwrap();
        for (i, (rust, cpp)) in out.lines().zip(expected.lines()).enumerate() {
            assert_eq!(rust, cpp, "string probe line {}", i + 1);
        }
        assert_eq!(out, expected);
    }
}

#[cfg(target_env = "msvc")]
#[test]
fn overlong_float_invokes_the_thread_local_crt_handler() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRED: AtomicBool = AtomicBool::new(false);
    type Handler = unsafe extern "C" fn(*const u16, *const u16, *const u16, u32, usize);
    unsafe extern "C" {
        fn _set_thread_local_invalid_parameter_handler(handler: Option<Handler>)
        -> Option<Handler>;
    }
    unsafe extern "C" fn record(
        _expr: *const u16,
        _function: *const u16,
        _file: *const u16,
        _line: u32,
        _reserved: usize,
    ) {
        FIRED.store(true, Ordering::Relaxed);
    }
    let mut s = SlangString::new(b"start");
    unsafe {
        let old = _set_thread_local_invalid_parameter_handler(Some(record));
        s.append_float_format(0.0, c"%140g");
        _set_thread_local_invalid_parameter_handler(old);
    }
    assert!(FIRED.load(Ordering::Relaxed));
    assert_eq!(s.terminated(), b"start\0");
}
