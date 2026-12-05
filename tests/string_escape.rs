use std::{
    env,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
    thread,
};

use rslang::string_escape_util::{
    EscapeStyle, append_maybe_quoted, append_maybe_unquoted, escape_string,
    is_unescape_shell_like_needed, maybe_unquote_command_line_arg, unescape_shell_like,
    unescape_string,
};

fn hex(bytes: &[u8]) -> String {
    let mut output = String::new();
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

fn cases() -> Vec<(EscapeStyle, char, Vec<u8>)> {
    let mut result = Vec::new();
    for style in [
        EscapeStyle::Cpp,
        EscapeStyle::Space,
        EscapeStyle::Json,
        EscapeStyle::Slang,
    ] {
        for bytes in [
            b"".as_slice(),
            b"hello world",
            b"~ !' \t\r\n",
            b"quoted\"entry",
            "ä € ☺ 😊 \u{10fffd}".as_bytes(),
            b"\xed\xa0\x80",
            b"\0\x017",
            b"/home/path",
            br"\n\v\b\t\1\02\003\x5z\x00007f\0",
            br"\u0023\U01F60A",
            br"\x",
            br"\?",
            br"\uD800",
            br"\uD83D\uDE0A",
            br"\uD83D\uDE",
            br"\u12",
            br"\uDC00\uD800",
            br"prefix\q post",
            b"tail\\",
        ] {
            result.push((style, 'b', bytes.to_vec()));
        }
        for bytes in [
            b"".as_slice(),
            b"token",
            b"two words",
            br#""already quoted""#,
            br#""already\nquoted""#,
            b"'single quoted'",
            b"\"only the first",
            b"token with \"quote",
            b"say\0what",
            b"'",
        ] {
            result.push((style, 'q', bytes.to_vec()));
        }
        for bytes in [
            b"".as_slice(),
            br#""hello world"suffix"#,
            br#""quote\"text"suffix"#,
            br#""one\0123"suffix"#,
            br#""hex\xabcd"abc"#,
            br#""\u0042""#,
            b"\"first\nsecond\"",
            b"\"not terminated",
            br#"tail\u12"#,
        ] {
            result.push((style, 'l', bytes.to_vec()));
        }
        if style != EscapeStyle::Json {
            for byte in 0..=255 {
                result.push((style, 'b', vec![byte]));
                result.push((style, 'b', vec![byte, b'7']));
            }
            for bytes in [
                b"".as_slice(),
                b"plain",
                br#"first"second part"third"#,
                br#""one""two""#,
                br#"a"with \"quote"b"#,
                b"prefix \"unterminated",
            ] {
                result.push((style, 's', bytes.to_vec()));
            }
        }
    }
    result
}

fn rust_output(style: EscapeStyle, operation: char, bytes: &[u8]) -> String {
    let handler = style.handler().unwrap();
    let mut output = Vec::new();
    match operation {
        'b' => {
            let quoted = u8::from(handler.is_quoting_needed(bytes));
            let needs_escape = u8::from(handler.is_escaping_needed(bytes));
            let needs_unescape = u8::from(handler.is_unescaping_needed(bytes));
            let escaped = u8::from(handler.append_escaped(bytes, &mut output).is_ok());
            let escaped_bytes = hex(&output);
            output.clear();
            let unescaped = u8::from(handler.append_unescaped(bytes, &mut output).is_ok());
            format!(
                "{quoted}\t{needs_escape}\t{needs_unescape}\t{escaped}\t{escaped_bytes}\t{unescaped}\t{}",
                hex(&output),
            )
        }
        'q' => {
            let quoted = u8::from(append_maybe_quoted(handler, bytes, &mut output).is_ok());
            let quoted_bytes = hex(&output);
            output.clear();
            let unquoted = u8::from(append_maybe_unquoted(handler, bytes, &mut output).is_ok());
            format!(
                "{quoted}\t{quoted_bytes}\t{unquoted}\t{}\t{}",
                hex(&output),
                hex(maybe_unquote_command_line_arg(bytes)),
            )
        }
        'l' => handler
            .lex_quoted(bytes)
            .map_or_else(|_| "-".to_owned(), |end| end.to_string()),
        's' => {
            let needed = u8::from(is_unescape_shell_like_needed(handler, bytes));
            let success = u8::from(unescape_shell_like(handler, bytes, &mut output).is_ok());
            format!("{needed}\t{success}\t{}", hex(&output))
        }
        _ => unreachable!("string escape probe operation"),
    }
}

#[test]
#[ignore = "requires the pinned Slang string escape probe built by GitHub Actions"]
fn matches_pinned_string_escape_handlers() {
    let cases = cases();
    let mut input = String::new();
    for (style, operation, bytes) in &cases {
        let data = if bytes.is_empty() {
            "-".to_owned()
        } else {
            hex(bytes)
        };
        writeln!(input, "{} {operation} {data}", *style as i32).unwrap();
    }
    let mut upstream =
        Command::new(env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE"))
            .arg("string-escape")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
    let mut stdin = upstream.stdin.take().unwrap();
    let feed = thread::spawn(move || stdin.write_all(input.as_bytes()));
    let result = upstream.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "native probe {}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr),
    );
    feed.join().unwrap().unwrap();

    let output = String::from_utf8(result.stdout).unwrap();
    assert_eq!(output.lines().count(), cases.len());
    for ((style, operation, bytes), expected) in cases.iter().zip(output.lines()) {
        assert_eq!(
            rust_output(*style, *operation, bytes),
            expected,
            "{style:?} operation {operation}, input {}",
            hex(bytes),
        );
    }
}

#[test]
fn json_surrogate_pairs_and_lone_surrogates() {
    let text = "ä😊\u{10fffd}".as_bytes();
    let quoted = escape_string(text, EscapeStyle::Json);
    assert_eq!(quoted, br#""\u00e4\ud83d\ude0a\udbff\udffd""#);
    assert_eq!(unescape_string(&quoted, EscapeStyle::Json), text);

    let handler = EscapeStyle::Json.handler().unwrap();
    let mut output = Vec::new();
    assert!(handler.append_unescaped(br"\uD800", &mut output).is_ok());
    assert_eq!(output, [0xed, 0xa0, 0x80]);
    output.clear();
    assert!(
        handler
            .append_unescaped(br"prefix\uD83D\uDE", &mut output)
            .is_err()
    );
    assert_eq!(output, b"prefix\xed\xa0\xbd");
}

#[test]
fn cpp_octets_and_shell_sections() {
    let payload = b"\x007 \x01\n\xff\\";
    let quoted = escape_string(payload, EscapeStyle::Cpp);
    assert_eq!(quoted, br#""\0007 \001\n\377\\""#);
    assert_eq!(unescape_string(&quoted, EscapeStyle::Cpp), payload);
    let mut decoded = Vec::new();
    unescape_shell_like(
        EscapeStyle::Cpp.handler().unwrap(),
        br#"ab"cd ef"g"hi""#,
        &mut decoded,
    )
    .unwrap();
    assert_eq!(decoded, b"abcd efghi");
}

#[test]
fn malformed_json_escape_input_preserves_the_written_prefix() {
    let handler = EscapeStyle::Json.handler().unwrap();
    let mut output = Vec::new();

    assert!(
        handler
            .append_escaped(b"prefix\xf0\x9f", &mut output)
            .is_err()
    );
    assert_eq!(output, b"prefix");

    output.clear();
    assert!(unescape_shell_like(handler, br#"prefix"value""#, &mut output).is_err());
    assert_eq!(output, b"prefix");
}
