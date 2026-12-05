use std::{
    env,
    fmt::Write,
    fs,
    io::Write as _,
    path::PathBuf,
    process::{Command, Stdio},
};

use rslang::{
    lexer::{
        Lexer, TokenReader, TokenSpan, char_literal_value, file_name_token_value,
        floating_point_literal_value, integer_literal_value, source_location_lexer,
        string_literal_value,
    },
    name::NamePool,
    source_loc::SourceLoc,
    token::{Token, TokenType},
};

fn hex_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

#[test]
#[ignore = "requires the native Slang lexer probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let root = PathBuf::from(env::var_os("SLANG_TEST_ROOT").expect("set SLANG_TEST_ROOT"));
    let upstream_examples = [
        "front-end/lexer-comments.slang",
        "preprocessor/escaped-newlines.slang",
    ]
    .map(|path| fs::read(root.join(path)).unwrap());
    let all_bytes: Vec<u8> = (0..=255).collect();
    let too_many_errors = vec![b'`'; 130];
    let mixed_errors = [
        b"`\xff 09 ".repeat(60),
        b"\xc3A".repeat(105),
        b" 02 `\xff".to_vec(),
    ]
    .concat();
    let inputs: &[&[u8]] = &[
        b"",
        b"int main() { return 0; }\r\n",
        b" \t // line\r\n/* block\ncomment */\n\r #? name name",
        b"; , . .. ... { } [ ] ( ) = + - * / % ! ~ << >> == != > < >= <= && || & | ^ ++ -- += -= *= /= %= <<= >>= &= |= ^= ? : -> => @ $ $$ # ## :: #?",
        b"foo_0 0.xxxx 123.rrrr 123.xX 0.5 1e2 0E-3 0#INF 1#INF 4#IN 4#XX",
        b"01 09 0b111 0b102 0B2 0x0f 0Xaf.Fp+7f 1.f 1.f16 .5f 2E+_h",
        b"1... 0.. 0.x 2.r a7 r R R7 5\0\t",
        b"foo\\\nbar +\\\r\n= x \\\nY \\\rZ",
        b"fo\\\n\ro\r\r\n\n\na",
        b"#\\\n?\t// continued\\\r\nline\r\n/* close *\\\n/\n",
        b"middle\\\n",
        b"\\\r\n",
        b"\"a\\n\\\"b\" '\\x2a' 'b' '\\'' \"unterminated",
        b"\"before\nafter\" '\"x' \"a\0b\"",
        b"R\"(raw\nstring)\" R\"xyz(a )wrong\" b )xyz\" R\"(empty)\"",
        b"R\"bad\"(unterminated",
        b"R\"key(x\0y)key\"",
        b"R\"a\\\nb(body)a\\\nb\"",
        "naïve α😊 🦀 U\u{200d}X".as_bytes(),
        &[0x80, 0xbf, 0xc3, b'A', 0xff, b'\0', 0xf0, 0x9f],
        &[0xfe, 0x83, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf, b'A'],
        &all_bytes,
        &too_many_errors,
        &mixed_errors,
        &upstream_examples[0],
        &upstream_examples[1],
    ];

    for input in inputs {
        for mode in ["all", "semantic", "markup"] {
            for suppress in [false, true] {
                let mut names = NamePool::default();
                let mut lexer = Lexer::new(input, SourceLoc::from_raw(1), Some(&mut names));
                lexer.suppress_diagnostics(suppress);
                let tokens = match mode {
                    "all" => lexer.lex_all_tokens(),
                    "semantic" => lexer.lex_all_semantic_tokens(),
                    "markup" => lexer.lex_all_markup_tokens(),
                    _ => unreachable!(),
                };
                let mut rust = String::new();
                let mut reader = TokenReader::new(tokens.span());
                let bookmark = reader.cursor();
                reader.advance_token();
                reader.set_cursor(bookmark.clone());
                writeln!(
                    rust,
                    "reader\t{}\t{}\t{}\t{}",
                    u8::from(reader.is_at_cursor(&bookmark)),
                    u8::from(reader.is_at_end()),
                    reader.remaining(),
                    reader.peek_loc().raw(),
                )
                .unwrap();
                if tokens.tokens().len() >= 2 {
                    let mut span = TokenReader::new(TokenSpan::new(tokens.tokens(), 0..=1));
                    let copied = span.clone();
                    span.advance_token();
                    let at_end = span.is_at_end();
                    let sentinel = span.peek_token();
                    writeln!(
                        rust,
                        "span\t{}\t{}\t{}\t{}\t{}\t{}",
                        copied.remaining(),
                        u8::from(at_end),
                        sentinel.kind as u8,
                        sentinel.loc.raw(),
                        sentinel.flags(),
                        hex_bytes(sentinel.content()),
                    )
                    .unwrap();
                }
                for token in tokens.into_vec() {
                    writeln!(
                        rust,
                        "token\t{}\t{}\t{}\t{}",
                        token.kind as u8,
                        token.loc.raw(),
                        token.flags(),
                        hex_bytes(token.content()),
                    )
                    .unwrap();
                }
                for diagnostic in lexer.diagnostics() {
                    let kind = &diagnostic.kind;
                    let severity = if kind.is_error() { "error" } else { "warning" };
                    writeln!(
                        rust,
                        "probe(1, {}): {severity} {}: {}",
                        diagnostic.loc.raw(),
                        kind.id(),
                        kind.message()
                    )
                    .unwrap();
                }
                if mode == "all" && !suppress {
                    for offset in 0..=input.len() + 1 {
                        for count in 0..4 {
                            let mut remaining = count;
                            let loc = lexer.find_next_line_end(
                                SourceLoc::from_raw(offset as u32 + 1),
                                &mut remaining,
                            );
                            writeln!(rust, "line\t{offset}\t{count}\t{}\t{remaining}", loc.raw())
                                .unwrap();
                        }
                    }
                }

                let upstream = Command::new(&probe)
                    .arg(hex_bytes(input))
                    .arg(mode)
                    .arg(suppress.to_string())
                    .output()
                    .expect("run the Slang lexer probe");
                assert!(
                    upstream.status.success(),
                    "Slang probe exited with {}: {}",
                    upstream.status,
                    String::from_utf8_lossy(&upstream.stderr)
                );
                let upstream =
                    String::from_utf8(upstream.stdout).expect("Slang probe returned UTF-8");
                assert_eq!(rust, upstream, "{mode} {suppress} input {input:02x?}");
            }
        }
    }
}

#[test]
#[ignore = "requires the native Slang lexer probe built by GitHub Actions"]
fn long_decimal_exponent_matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    for (prefix, zeroes, suffix, expected) in [
        (&b"1"[..], 700_000, &b"e-700000L"[..], 1.0),
        (&b"-1"[..], 700_000, &b"e-700000L"[..], -1.0),
        (&b"0."[..], 699_999, &b"1e700000f"[..], 1.0),
    ] {
        let mut input = prefix.to_vec();
        input.resize(input.len() + zeroes, b'0');
        input.extend_from_slice(suffix);
        let mut upstream = Command::new(&probe)
            .args(["-", "float", "false"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run the Slang lexer probe");
        upstream.stdin.take().unwrap().write_all(&input).unwrap();
        let upstream = upstream.wait_with_output().unwrap();
        assert!(
            upstream.status.success(),
            "{}",
            String::from_utf8_lossy(&upstream.stderr)
        );
        let token = Token::new(
            TokenType::FloatingPointLiteral,
            input.as_slice(),
            SourceLoc::default(),
            0,
        );
        let result = floating_point_literal_value(&token);
        let actual = format!(
            "{}\t{}\t{}\t{}\t{}\n",
            result.value.to_bits(),
            result.kind as u8,
            u8::from(result.out_of_range),
            u8::from(result.precision_lost),
            hex_bytes(result.error_content)
        );
        assert_eq!(result.value, expected);
        assert_eq!(actual.as_bytes(), upstream.stdout);
    }
}

#[test]
#[ignore = "requires the native Slang lexer probe built by GitHub Actions"]
fn literal_values_match_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let integer: &[&[u8]] = &[
        b"",
        b"0",
        b"0x",
        b"0xDEADBEEFup",
        b"0B11_01u",
        b"0b12",
        b"012l",
        b"09",
        b"_7__09_f",
        b"18446744073709551615u",
        b"18446744073709551616u",
        b"0x100000000000000001234567890ff",
        b"000000000000000000000000001",
    ];
    let float: &[&[u8]] = &[
        b".",
        b"1.",
        b"-0.0",
        b"0e-9999",
        b"+1.0",
        b"1e+h",
        b"1.0hf",
        b"1.0hF",
        b"1.00048828125h",
        b"1.00146484375h",
        b"65520h",
        b"65519h",
        b"1e-20h",
        b"1e39f",
        b"1e-47f",
        b"1e-46f",
        b"0.1f",
        b"0.1l",
        b"1e100000l",
        b"1e-100000l",
        b"4.9406564584124654e-324l",
        b"0#INF",
        b"0xF#INFh",
        b"0x.",
        b"0x1.2p10f",
        b"0x1.2p10h",
        b"0x1p-1L",
        b"0x1p",
        b"0x1p+",
        b"0x1g",
        b"0x0p90L",
        b"0xA.01234567890123456789p-500L",
        b"0x1.0p-1074L",
        b"0x1.0p-1075L",
        b"0x1.0p-10000000000000000000000000000000000L",
        b"0x1.0p+1024L",
        b"0x1.002p0h",
        b"0x1.0001p126f",
        b"0x1.0p128f",
    ];
    let chars: &[&[u8]] = &[
        b"''",
        b"'a'",
        b"'ab'",
        b"'\\n'",
        b"'\\0'",
        b"'\\123'",
        b"'\\777'",
        b"'\\8'",
        b"'\\x{0}'",
        b"'\\x{100000000}'",
        b"'\\x'",
        b"'\\x{1'",
        b"'\\u0345'",
        b"'\\u23'",
        b"'\\u{110000}'",
        b"'\\UFFFFFFFF'",
        b"'\\U0'",
        b"'\x80'",
        b"'\xf0\x9f'",
        b"'\xfe\x83\xbf\xbf\xbf\xbf\xbf'",
        "'💡'".as_bytes(),
    ];
    let strings: &[&[u8]] = &[
        b"",
        b"\"a\"",
        b"\"a\\?b\\n\\0c\"",
        b"\"\\9\"",
        b"\"\\\x80\"",
        b"\"\\777\"",
        b"\"\\x1ff\"",
        b"\"\\x{}a\"",
        b"\"\\u0060\"",
        b"\"\\u23a\"",
        b"\"\\u{1f4a1}\"",
        b"\"\\UFFFFFFFF\"",
        b"\"\\U110000\"",
        b"\"unfinished\\",
        b"R\"tag(raw \\ stuff)tag\"",
        b"R\"()\"",
        b"R\"delimiter(b)not_same\"",
        b"R\"no paren\"",
    ];
    let names: &[&[u8]] = &[b"", b"x", b"\"\"", b"\"C:\\dir\\file\"", b"<src/file>"];
    let highlights: &[&[u8]] = &[
        b"",
        b"* abc",
        b" abc",
        b"// hi\n",
        b"`hi",
        b"\xef\xbb\xbffoobar",
    ];
    for (mode, inputs) in [
        ("integer", integer),
        ("float", float),
        ("char", chars),
        ("string", strings),
        ("filename", names),
        ("highlight", highlights),
    ] {
        for input in inputs {
            let mut result = String::new();
            let kind = match mode {
                "integer" => TokenType::IntegerLiteral,
                "float" => TokenType::FloatingPointLiteral,
                "char" => TokenType::CharLiteral,
                _ => TokenType::StringLiteral,
            };
            let token = Token::new(kind, *input, SourceLoc::from_raw(1), 0);
            let mut diagnostics = Vec::new();
            match mode {
                "integer" => {
                    let parsed = integer_literal_value(&token, &mut diagnostics);
                    writeln!(
                        result,
                        "{}\t{}\t{}\t{}",
                        parsed.value,
                        u8::from(parsed.decimal),
                        u8::from(parsed.overflow),
                        hex_bytes(parsed.suffix)
                    )
                    .unwrap();
                }
                "float" => {
                    let parsed = floating_point_literal_value(&token);
                    writeln!(
                        result,
                        "{}\t{}\t{}\t{}\t{}",
                        parsed.value.to_bits(),
                        parsed.kind as u8,
                        u8::from(parsed.out_of_range),
                        u8::from(parsed.precision_lost),
                        hex_bytes(parsed.error_content)
                    )
                    .unwrap();
                }
                "char" => writeln!(
                    result,
                    "{}",
                    char_literal_value(&token, &mut diagnostics).map_or(-1, i64::from)
                )
                .unwrap(),
                "string" => writeln!(
                    result,
                    "{}",
                    hex_bytes(&string_literal_value(&token, &mut diagnostics))
                )
                .unwrap(),
                "filename" => {
                    writeln!(result, "{}", hex_bytes(file_name_token_value(&token))).unwrap()
                }
                "highlight" => {
                    writeln!(result, "{}", hex_bytes(source_location_lexer(input))).unwrap()
                }
                _ => unreachable!(),
            }
            let mut result = result.into_bytes();
            for diagnostic in diagnostics {
                let kind = &diagnostic.kind;
                let severity = if kind.is_error() { "error" } else { "warning" };
                result.extend_from_slice(format!("{severity} {}: ", kind.id()).as_bytes());
                result.extend_from_slice(&kind.message_bytes());
                result.push(b'\n');
            }
            let upstream = Command::new(&probe)
                .arg(hex_bytes(input))
                .arg(mode)
                .arg("false")
                .output()
                .expect("run the Slang lexer probe");
            assert!(
                upstream.status.success(),
                "{mode} {input:02x?}: {}",
                String::from_utf8_lossy(&upstream.stderr)
            );
            assert_eq!(
                result,
                upstream.stdout,
                "{mode} input {input:02x?}\n{}",
                String::from_utf8_lossy(&upstream.stdout)
            );
        }
    }
}
