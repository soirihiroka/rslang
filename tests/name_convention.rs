use std::{env, fmt::Write, process::Command};

use rslang::name_convention_util::{
    self as naming, NameConvention as Convention, NameStyle as Style,
};

fn hex(out: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn print_words(out: &mut String, words: &[&[u8]]) {
    write!(out, "{}", words.len()).unwrap();
    for word in words {
        out.push('\t');
        hex(out, word);
    }
    out.push('\n');
}

#[test]
#[ignore = "requires the pinned Slang native name-convention probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let upstream = Command::new(probe).arg("name-convention").output().unwrap();
    assert!(
        upstream.status.success(),
        "{}",
        String::from_utf8_lossy(&upstream.stderr)
    );
    let styles = [
        Style::UNKNOWN,
        Style::KABAB,
        Style::SNAKE,
        Style::CAMEL,
        Style::from_raw(5),
        Style::from_raw(0xff),
    ];
    let conventions = [
        Convention::INVALID,
        Convention::make_upper(Style::UNKNOWN),
        Convention::LOWER_KABAB,
        Convention::LOWER_SNAKE,
        Convention::LOWER_CAMEL,
        Convention::UPPER_KABAB,
        Convention::UPPER_SNAKE,
        Convention::UPPER_CAMEL,
        Convention::from_raw(0x85),
        Convention::from_raw(0x09),
        Convention::from_raw(0xff),
    ];
    let mut out = String::new();
    for style in styles {
        writeln!(
            out,
            "{}\t{}\t{}",
            style.to_raw(),
            Convention::make_upper(style).to_raw(),
            Convention::make_lower(style).to_raw()
        )
        .unwrap();
    }
    for convention in conventions {
        writeln!(
            out,
            "{}\t{}\t{}\t{}",
            convention.to_raw(),
            convention.style().to_raw(),
            u8::from(convention.is_upper()),
            u8::from(convention.is_lower())
        )
        .unwrap();
    }

    let spellings: &[&[u8]] = &[
        b"",
        b"foo-bar-baz",
        b"foo_bar_baz",
        b"fooBarBaz",
        b"FooBarBaz",
        b"singleword",
        b"UPPER",
        b"FOO-BAR",
        b"FOO_BAR",
        b"IAABBSystem",
        b"parseHLSL",
        b"lower2Upper",
        b"ABC1DEF",
        b"a-_-b",
        b"a_-_b",
        b"_a",
        b"9A",
        b"dash--tail-",
        b"-dash-",
        b"snake__tail_",
        b"_snake_",
        b"Bad-Case",
        b"Bad_Case",
        b"A---",
        b"a1-a2",
        b"a?b",
        b"foo space",
        b"caf\xc3\xa9",
        b"a\0Z-b",
    ];
    for spelling in spellings {
        hex(&mut out, spelling);
        writeln!(
            out,
            "\t{}\t{}",
            naming::infer_style(spelling).to_raw(),
            naming::infer_convention(spelling).to_raw()
        )
        .unwrap();
        for style in styles {
            let mut words = vec![&b"prior"[..]];
            naming::split_as(style, spelling, &mut words);
            print_words(&mut out, &words);
            for convention in conventions {
                let mut output = b"prior".to_vec();
                naming::convert_from(style, spelling, convention, &mut output);
                hex(&mut out, &output);
                out.push('\n');
            }
        }
        let mut inferred = vec![&b"prior"[..]];
        naming::split(spelling, &mut inferred);
        print_words(&mut out, &inferred);
        for convention in conventions {
            let mut output = b"prior".to_vec();
            naming::convert(spelling, convention, &mut output);
            hex(&mut out, &output);
            out.push('\n');
        }
    }

    let words: &[&[u8]] = &[b"", b"Foo", b"", b"BAR", b"\xc3\xa9", b"baz\0W", b""];
    for convention in conventions {
        for count in [0, 1, words.len()] {
            let mut output = b"prior".to_vec();
            naming::join(&words[..count], convention, &mut output);
            hex(&mut out, &output);
            out.push('\n');
            for separator in [b':', 0] {
                output.clear();
                output.extend_from_slice(b"prior");
                naming::join_with_separator(&words[..count], convention, separator, &mut output);
                hex(&mut out, &output);
                out.push('\n');
            }
        }
    }

    let upstream = String::from_utf8(upstream.stdout).unwrap();
    let actual = out.split_inclusive('\n');
    let expected = upstream.split_inclusive('\n');
    for (row, (actual, expected)) in actual.zip(expected).enumerate() {
        assert_eq!(actual, expected, "native probe row {}", row + 1);
    }
    assert_eq!(out.lines().count(), upstream.lines().count());
}
