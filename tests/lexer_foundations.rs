use std::{env, fmt::Write, process::Command};

use rslang::{char_encode, char_util, token};

#[test]
#[ignore = "requires the native Slang parity probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_FOUNDATIONS").expect("set SLANG_LEXER_FOUNDATIONS");
    let upstream = Command::new(probe).output().expect("run the Slang probe");
    assert!(
        upstream.status.success(),
        "Slang probe exited with {}: {}",
        upstream.status,
        String::from_utf8_lossy(&upstream.stderr)
    );
    let upstream = String::from_utf8(upstream.stdout).expect("Slang probe returned UTF-8");

    let mut rust = String::new();
    for byte in u8::MIN..=u8::MAX {
        let digit_value = |value: Option<u8>| value.map_or(-1, i16::from);
        writeln!(
            rust,
            "byte\t{byte}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            char_util::flags(byte),
            char_util::is_digit(byte),
            char_util::is_lower(byte),
            char_util::is_upper(byte),
            char_util::is_horizontal_whitespace(byte),
            char_util::is_vertical_whitespace(byte),
            char_util::is_whitespace(byte),
            char_util::is_alpha(byte),
            char_util::is_alpha_or_digit(byte),
            char_util::is_hex_digit(byte),
            char_util::is_octal_digit(byte),
            char_util::to_lower(byte),
            char_util::to_upper(byte),
            digit_value(char_util::decimal_digit_value(byte)),
            digit_value(char_util::hex_digit_value(byte)),
            digit_value(char_util::octal_digit_value(byte)),
            char_encode::is_utf8_leading_byte(byte),
            char_encode::is_utf8_continuation_byte(byte),
        )
        .unwrap();
    }
    for value in 0..16 {
        writeln!(rust, "hex\t{value}\t{}", char_util::hex_char(value)).unwrap();
    }
    for &kind in token::TokenType::ALL {
        writeln!(
            rust,
            "token\t{}\t{kind:?}\t{}",
            kind as u8,
            kind.description()
        )
        .unwrap();
    }
    writeln!(
        rust,
        "token flags\t{}\t{}\t{}\t{}",
        token::AT_START_OF_LINE,
        token::AFTER_WHITESPACE,
        token::SCRUBBING_NEEDED,
        token::NAME,
    )
    .unwrap();

    for (line, (rust, upstream)) in rust.lines().zip(upstream.lines()).enumerate() {
        assert_eq!(rust, upstream, "probe row {}", line + 1);
    }
    assert_eq!(rust.lines().count(), upstream.lines().count());
}
