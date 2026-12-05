// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-char-util.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

//! Slang's ASCII byte classification and conversion.

pub const UPPER: u8 = 0x01;
pub const LOWER: u8 = 0x02;
pub const DIGIT: u8 = 0x04;
pub const HORIZONTAL_WHITESPACE: u8 = 0x08;
pub const HEX_DIGIT: u8 = 0x10;
pub const VERTICAL_WHITESPACE: u8 = 0x20;

pub const fn flags(byte: u8) -> u8 {
    let class = if is_upper(byte) {
        UPPER
    } else if is_lower(byte) {
        LOWER
    } else if is_digit(byte) {
        DIGIT
    } else if is_horizontal_whitespace(byte) {
        HORIZONTAL_WHITESPACE
    } else if is_vertical_whitespace(byte) {
        VERTICAL_WHITESPACE
    } else {
        0
    };
    if is_hex_digit(byte) {
        class | HEX_DIGIT
    } else {
        class
    }
}

pub const fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

pub const fn is_lower(byte: u8) -> bool {
    byte.is_ascii_lowercase()
}

pub const fn is_upper(byte: u8) -> bool {
    byte.is_ascii_uppercase()
}

pub const fn is_horizontal_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

pub const fn is_vertical_whitespace(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

pub const fn is_whitespace(byte: u8) -> bool {
    is_horizontal_whitespace(byte) || is_vertical_whitespace(byte)
}

pub const fn is_alpha(byte: u8) -> bool {
    byte.is_ascii_alphabetic()
}

pub const fn is_alpha_or_digit(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

pub const fn is_hex_digit(byte: u8) -> bool {
    byte.is_ascii_hexdigit()
}

pub const fn is_octal_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'7')
}

pub const fn to_lower(byte: u8) -> u8 {
    byte.to_ascii_lowercase()
}

pub const fn to_upper(byte: u8) -> u8 {
    byte.to_ascii_uppercase()
}

/// Returns the lowercase hexadecimal digit for a value in 0..=15.
///
/// # Panics
///
/// Panics if the value exceeds 15.
pub const fn hex_char(value: u8) -> u8 {
    b"0123456789abcdef"[value as usize]
}

pub const fn decimal_digit_value(byte: u8) -> Option<u8> {
    if is_digit(byte) {
        Some(byte - b'0')
    } else {
        None
    }
}

pub const fn hex_digit_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub const fn octal_digit_value(byte: u8) -> Option<u8> {
    if is_octal_digit(byte) {
        Some(byte - b'0')
    } else {
        None
    }
}
