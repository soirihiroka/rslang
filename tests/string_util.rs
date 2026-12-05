use std::{
    ffi::{CString, c_void},
    fmt::Write as _,
    process::Command,
};

use rslang::string_util::*;

fn hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn fields<'a>(output: &mut String, fields: impl IntoIterator<Item = &'a [u8]>) {
    for field in fields {
        hex(output, field);
        output.push(',');
    }
}

fn split_rows(output: &mut String) {
    for input in [
        b"".as_slice(),
        b",",
        b",a,,bc,",
        b"abc",
        b",abc",
        b",,abc",
        b"xy--xyz----",
    ] {
        let mut parts = split(input, b',').collect::<Vec<_>>();
        fields(output, parts.iter().copied());
        output.push(' ');
        let mut joined = b"start:".to_vec();
        join(&mut joined, parts.iter().copied(), b" + ");
        hex(output, &joined);
        output.push(' ');
        append_split_slice(input, b"--", &mut parts);
        fields(output, parts);
        let index = index_of_in_split(input, b',', b"bc").map_or(-1, |index| index as isize);
        let third = get_at_in_split(input, b',', 2);
        write!(output, " {index}:{}:", u8::from(third.is_some())).unwrap();
        hex(output, third.unwrap_or_default());
        output.push('\n');
        let untouched = b"sentinel".as_slice();
        for capacity in [0, 1, 2, 4, 5] {
            let mut parts = [untouched; 5];
            let mut count = 99;
            let ok = split_into_complete(input, b',', &mut parts[..capacity], &mut count);
            write!(output, "{}:{count}:", u8::from(ok)).unwrap();
            for part in parts {
                if std::ptr::eq(part, untouched) {
                    output.push_str("0:,");
                } else {
                    output.push_str("1:");
                    hex(output, part);
                    output.push(',');
                }
            }
            output.push('\n');
        }
    }
    let mut words = split_on_whitespace(b" \r a\x0bbc\x0c x\r\n\n\t end\t").collect();
    append_split_on_whitespace(b"  tail  ", &mut words);
    fields(output, words);
    output.push('\n');
    for input in [
        b"A,B,C".as_slice(),
        b"A,b,c,",
        b"a,B,c,,",
        b"a,,c",
        b"a,B",
        b"a,b,C ",
    ] {
        let equal = are_all_equal_with_split(b"a,b,c", input, b',', <[u8]>::eq_ignore_ascii_case);
        write!(output, "{}", u8::from(equal)).unwrap();
    }
    output.push('\n');
}

fn line_rows(output: &mut String) {
    for input in [
        None,
        Some(b"".as_slice()),
        Some(b"\r\n"),
        Some(b"\n\r\r"),
        Some(b"a\r\nb\rc\n\rd\n"),
        Some(b"a\x0b\x0cb"),
        Some(b"one\r\r\r"),
    ] {
        let mut remaining = input;
        fields(output, std::iter::from_fn(|| extract_line(&mut remaining)));
        output.push(' ');
        fields(output, input.into_iter().flat_map(lines));
        output.push(' ');
        let mut standardized = b"$".to_vec();
        append_standard_lines(input.unwrap_or_default(), &mut standardized);
        hex(output, &standardized);
        output.push(' ');
        hex(output, trim_end_of_line(input.unwrap_or_default()));
        output.push('\n');
    }
    let checks = [
        are_lines_equal(Some(b"a\r\nb\n\r"), Some(b"a\rb\n")),
        are_lines_equal(Some(b"a\n"), Some(b"a")),
        are_lines_equal(None, Some(b"")),
        are_lines_equal(None, None),
    ];
    for check in checks {
        write!(output, "{}", u8::from(check)).unwrap();
    }
    output.push('\n');
}

fn value_rows(output: &mut String) {
    for value in [
        "",
        "+",
        "--0",
        " 17x",
        "-0x100",
        "+0X55",
        "0x",
        "0x12g",
        "-2147483648;",
        " 2147483648end",
        "  -x",
        "9223372036854775807",
        "-9223372036854775808",
        "+9223372036854775808",
        "-0x8000000000000000",
        "1230000000000000000000000000000000x",
        "007",
    ] {
        let text = value.as_bytes();
        let native = parse_int(text);
        let wide = parse_int64(text);
        write!(
            output,
            "{}:{} {}:{} ",
            u8::from(native.is_some()),
            native.unwrap_or(999),
            u8::from(wide.is_some()),
            wide.unwrap_or(999),
        )
        .unwrap();
        for mut position in [0, 1, 2] {
            let value = parse_int_and_advance(text, &mut position);
            write!(output, "{value}:{position},").unwrap();
        }
        output.push('\n');
    }
    for text in [
        "",
        "word",
        "-0",
        "1.5\0x",
        "4.5tail",
        "  0x1.2p-4",
        "1.2345678912345678912345678912345678912349999",
        "-inf",
        "  \x0b   1e2",
        "1e900",
        "1e-900",
    ] {
        writeln!(output, "1:{}", parse_double(text.as_bytes()).to_bits()).unwrap();
    }
    for bits in [
        0,
        1,
        2,
        0xfffffffffffff,
        0x10000000000000,
        0x3fe8000000000000,
        0x3fffffffffffffff,
        0x8000000000000000,
        0xfff0000000000000,
        0x7ff0000000000000,
        0x7ff8140000000000,
        0xfff8140000000000,
        0x7fefffffffffffff,
        0xc337ffffffffffff,
    ] {
        hex(output, minimal_hex_float(f64::from_bits(bits)).as_bytes());
        output.push('\n');
    }
}

fn arg<T>(value: &T) -> *const c_void {
    std::ptr::from_ref(value).cast()
}

fn format_rows(output: &mut String) {
    let text = c"shader".as_ptr();
    let missing = std::ptr::null::<libc::c_char>();
    let small = -7i32;
    let alpha = i32::from(b'H');
    let number = 0xabu32;
    let large = -3_000_000_000i64;
    let single = 7.75f32;
    let wide = 0.0003125f64;
    let all = [
        arg(&text),
        arg(&small),
        arg(&alpha),
        arg(&number),
        arg(&large),
        arg(&single),
        arg(&wide),
        arg(&missing),
    ];
    let integers = [arg(&small), arg(&number)];
    for (formats, args) in [
        (
            [
                "[%s] %4d %c %04X %lld %.2f %.4lg |%s| %%!",
                "%s",
                "%-4.2s%S%p%n%d",
                "x%",
                "y%%",
                "%s%%",
            ]
            .as_slice(),
            all.as_slice(),
        ),
        (
            [
                "%ld %lu!",
                "%d %% work",
                "%-4d %x %d!",
                "%d",
                "x%07",
                "%n%d!",
            ]
            .as_slice(),
            integers.as_slice(),
        ),
    ] {
        for format in formats {
            let format = CString::new(*format).unwrap();
            // Each conversion consumes an operand whose storage matches the native fixture.
            let formatted = unsafe { make_string_with_format_from_arg_array(Some(&format), args) };
            hex(output, &formatted);
            output.push('\n');
        }
    }
    let mut formatted = make_string_with_format(|buffer| unsafe {
        libc::snprintf(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c"<%s:%04x:%c>".as_ptr(),
            text,
            number,
            0i32,
        )
    });
    append_format(&mut formatted, |buffer| unsafe {
        libc::snprintf(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c" %.2f".as_ptr(),
            f64::from(single),
        )
    });
    hex(output, &formatted);
    output.push('\n');
}

fn blob_rows(output: &mut String) {
    let raw = b"a\0b\0".as_slice();
    let empty = create_string_blob(b"");
    let string = create_string_blob(b"x\0y\0");
    for blob in [None, Some(raw), empty.buffer(), string.buffer()] {
        let length = blob.map_or(-1, |blob| blob.len() as isize);
        let slice = get_slice(blob);
        write!(output, "{length}:{}:", u8::from(slice.is_some())).unwrap();
        hex(output, slice.unwrap_or_default());
        output.push(':');
        hex(output, &get_string(blob));
        output.push('\n');
    }
    let chars = char_replaced(b"\xffb\0b", b'b', b'!');
    let replaced = replace_all(b"aabaabaab", b"aab", b"xy");
    hex(output, &chars);
    output.push(':');
    hex(output, &replaced);
    output.push('\n');
    for text in [b"".as_slice(), b"Abc", b"axcc", b"abcdef", b"Ab\xff"] {
        write!(
            output,
            "{}:{},",
            levenshtein_distance(text, b"abc"),
            levenshtein_distance_case_insensitive(text, b"abc")
        )
        .unwrap();
    }
    output.push('\n');
}

#[test]
#[ignore = "requires the pinned Slang string utility probe built by GitHub Actions"]
fn matches_pinned_string_utilities() {
    let reference = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("string-util")
        .output()
        .unwrap();
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    let reference = String::from_utf8(reference.stdout).unwrap();
    let mut output = String::new();
    split_rows(&mut output);
    line_rows(&mut output);
    value_rows(&mut output);
    format_rows(&mut output);
    blob_rows(&mut output);
    let expected = reference.lines().collect::<Vec<_>>();
    let actual = output.lines().collect::<Vec<_>>();
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual, expected, "native string utility row {}", index + 1);
    }
}

#[test]
fn checks_length_before_calling_split_comparator() {
    let mut calls = 0;
    assert!(!are_all_equal_with_split(b"a,b", b"a,b,c", b',', |_, _| {
        calls += 1;
        true
    }));
    assert_eq!(calls, 0);
}

#[test]
fn formats_narrow_and_wide_chars_with_valid_c_directives() {
    let letter = i32::from(b'H');
    let args = [arg(&letter); 4];
    // Each conversion reads the same i32 operand.
    let formatted =
        unsafe { make_string_with_format_from_arg_array(Some(c"%.2c!:%04c?|%lc/%C!"), &args) };
    assert_eq!(formatted, b"H!:   H?|H/H!");
}
