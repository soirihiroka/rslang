// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-string-escape-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    char_encode::{encode_utf8_point, encode_utf16_point},
    char_util::{hex_char, hex_digit_value, is_hex_digit, is_octal_digit, octal_digit_value},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EscapeError;

pub trait EscapeHandler {
    fn quote_char(&self) -> u8 {
        b'"'
    }

    fn is_quoting_needed(&self, _: &[u8]) -> bool {
        true
    }

    fn is_escaping_needed(&self, bytes: &[u8]) -> bool;

    fn is_unescaping_needed(&self, bytes: &[u8]) -> bool {
        bytes.contains(&b'\\')
    }

    /// Appends escaped bytes. An error preserves output already appended.
    /// JSON reports an error for a truncated UTF-8 sequence.
    fn append_escaped(&self, bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError>;
    fn append_unescaped(&self, bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError>;

    /// Returns the byte offset immediately after the terminating quote.
    ///
    /// C++ and space styles read from an opening quote. JSON scans the
    /// contents starting immediately after the opening quote.
    fn lex_quoted(&self, bytes: &[u8]) -> Result<usize, EscapeError>;
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum EscapeStyle {
    Cpp,
    Space,
    Json,
    #[default]
    Slang,
    CountOf,
}

impl EscapeStyle {
    pub fn handler(self) -> Option<&'static dyn EscapeHandler> {
        match self {
            Self::Cpp | Self::Slang => Some(&CppEscape),
            Self::Space => Some(&SpaceEscape),
            Self::Json => Some(&JsonEscape),
            Self::CountOf => None,
        }
    }
}

struct SpaceEscape;

impl EscapeHandler for SpaceEscape {
    fn is_quoting_needed(&self, bytes: &[u8]) -> bool {
        self.is_escaping_needed(bytes)
    }

    fn is_escaping_needed(&self, bytes: &[u8]) -> bool {
        bytes.contains(&b' ')
    }

    fn is_unescaping_needed(&self, _: &[u8]) -> bool {
        false
    }

    fn append_escaped(&self, bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        if bytes.contains(&self.quote_char()) {
            return Err(EscapeError);
        }
        output.extend_from_slice(bytes);
        Ok(())
    }

    fn append_unescaped(&self, bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        self.append_escaped(bytes, output)
    }

    fn lex_quoted(&self, bytes: &[u8]) -> Result<usize, EscapeError> {
        let quote = self.quote_char();
        let rest = bytes.strip_prefix(&[quote]).ok_or(EscapeError)?;
        for (offset, &byte) in rest.iter().enumerate() {
            match byte {
                b'\0' | b'\n' | b'\r' => break,
                _ if byte == quote => return Ok(offset + 2),
                _ => {}
            }
        }
        Err(EscapeError)
    }
}

fn append_code_point(code_point: u32, output: &mut Vec<u8>) {
    let mut utf8 = [0; 4];
    let count = encode_utf8_point(code_point, &mut utf8);
    output.extend_from_slice(&utf8[..count]);
}

fn parse_hex(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |value, &byte| {
        hex_digit_value(byte).map(|digit| (value << 4) | u32::from(digit))
    })
}

const CPP_ESCAPES: &[(u8, u8)] = &[
    (7, b'a'),
    (8, b'b'),
    (9, b't'),
    (10, b'n'),
    (11, b'v'),
    (12, b'f'),
    (13, b'r'),
    (b'\'', b'\''),
    (b'"', b'"'),
    (b'\\', b'\\'),
];

const JSON_ESCAPES: &[(u8, u8)] = &[
    (8, b'b'),
    (9, b't'),
    (10, b'n'),
    (12, b'f'),
    (13, b'r'),
    (b'/', b'/'),
    (b'"', b'"'),
    (b'\\', b'\\'),
];

fn escaped(byte: u8, table: &[(u8, u8)]) -> Option<u8> {
    table
        .iter()
        .find_map(|&(plain, escape)| (plain == byte).then_some(escape))
}

fn unescaped(byte: u8, table: &[(u8, u8)]) -> Option<u8> {
    table
        .iter()
        .find_map(|&(plain, escape)| (escape == byte).then_some(plain))
}

pub(crate) fn append_cpp_escaped(bytes: &[u8], output: &mut Vec<u8>) {
    for (index, &byte) in bytes.iter().enumerate() {
        if let Some(escape) = escaped(byte, CPP_ESCAPES) {
            output.extend_from_slice(&[b'\\', escape]);
        } else if !(b' '..=b'~').contains(&byte) {
            output.push(b'\\');
            if byte == 0
                && !bytes
                    .get(index + 1)
                    .is_some_and(|&next| is_octal_digit(next))
            {
                output.push(b'0');
            } else {
                output.extend_from_slice(&[
                    b'0' + (byte >> 6),
                    b'0' + ((byte >> 3) & 7),
                    b'0' + (byte & 7),
                ]);
            }
        } else {
            output.push(byte);
        }
    }
}

pub(crate) fn append_cpp_quoted(bytes: &[u8], output: &mut Vec<u8>) {
    append_quoted(&CppEscape, bytes, output).expect("C++ escaping accepts every byte");
}

struct CppEscape;

impl EscapeHandler for CppEscape {
    fn is_escaping_needed(&self, bytes: &[u8]) -> bool {
        bytes
            .iter()
            .any(|&byte| !(b' '..b'~').contains(&byte) || escaped(byte, CPP_ESCAPES).is_some())
    }

    fn append_escaped(&self, bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        append_cpp_escaped(bytes, output);
        Ok(())
    }

    fn append_unescaped(&self, mut bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        while let Some(index) = bytes.iter().position(|&byte| byte == b'\\') {
            output.extend_from_slice(&bytes[..index]);
            bytes = &bytes[index + 1..];
            let (&escape, rest) = bytes.split_first().ok_or(EscapeError)?;
            bytes = rest;
            if let Some(byte) = unescaped(escape, CPP_ESCAPES) {
                output.push(byte);
                continue;
            }
            match escape {
                b'0'..=b'7' => {
                    let mut value = escape - b'0';
                    for _ in 0..2 {
                        let Some(digit) = bytes.first().copied().and_then(octal_digit_value) else {
                            break;
                        };
                        value = (value << 3) | digit;
                        bytes = &bytes[1..];
                    }
                    output.push(value);
                }
                b'x' => {
                    let count = bytes.iter().take_while(|&&byte| is_hex_digit(byte)).count();
                    append_code_point(parse_hex(&bytes[..count]).unwrap(), output);
                    bytes = &bytes[count..];
                }
                b'u' | b'U' => {
                    let count = if escape == b'u' { 4 } else { 6 };
                    let digits = bytes.get(..count).ok_or(EscapeError)?;
                    append_code_point(parse_hex(digits).ok_or(EscapeError)?, output);
                    bytes = &bytes[count..];
                }
                _ => return Err(EscapeError),
            }
        }
        output.extend_from_slice(bytes);
        Ok(())
    }

    fn lex_quoted(&self, bytes: &[u8]) -> Result<usize, EscapeError> {
        if bytes.first() != Some(&self.quote_char()) {
            return Err(EscapeError);
        }
        let mut cursor = 1;
        while let Some(&byte) = bytes.get(cursor) {
            match byte {
                b'"' => return Ok(cursor + 1),
                b'\0' | b'\n' | b'\r' => break,
                b'\\' => {
                    cursor += 1;
                    match bytes.get(cursor) {
                        Some(b'0'..=b'7') => {
                            cursor += bytes[cursor..]
                                .iter()
                                .take(4)
                                .take_while(|&&byte| is_octal_digit(byte))
                                .count();
                        }
                        Some(b'x') => {
                            cursor += 1;
                            cursor += bytes[cursor..]
                                .iter()
                                .take_while(|&&byte| is_hex_digit(byte))
                                .count();
                        }
                        Some(&escape)
                            if escape == b'?' || unescaped(escape, CPP_ESCAPES).is_some() =>
                        {
                            cursor += 1;
                        }
                        _ => {}
                    }
                }
                _ => cursor += 1,
            }
        }
        Err(EscapeError)
    }
}

fn append_hex16(value: u16, output: &mut Vec<u8>) {
    output.extend_from_slice(&[
        b'\\',
        b'u',
        hex_char((value >> 12) as u8),
        hex_char(((value >> 8) & 15) as u8),
        hex_char(((value >> 4) & 15) as u8),
        hex_char((value & 15) as u8),
    ]);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum JsonScanError {
    EndOfFile(usize),
    InvalidHexDigit(usize),
}

/// Scans through the closing quote starting immediately after an opening quote.
pub(crate) fn scan_json_quoted_tail(
    bytes: &[u8],
    mut cursor: usize,
) -> Result<usize, JsonScanError> {
    loop {
        let byte = bytes.get(cursor).copied().unwrap_or(0);
        cursor += 1;
        match byte {
            0 => return Err(JsonScanError::EndOfFile(cursor - 1)),
            b'"' => return Ok(cursor),
            b'\\' => match bytes.get(cursor) {
                Some(b'u') => {
                    cursor += 1;
                    let digits = bytes.get(cursor..cursor + 4);
                    if !digits.is_some_and(|digits| digits.iter().all(|&byte| is_hex_digit(byte))) {
                        return Err(JsonScanError::InvalidHexDigit(cursor));
                    }
                    cursor += 4;
                }
                Some(&escape) if unescaped(escape, JSON_ESCAPES).is_some() => cursor += 1,
                _ => {}
            },
            _ => {}
        }
    }
}

struct JsonEscape;

impl EscapeHandler for JsonEscape {
    fn is_escaping_needed(&self, bytes: &[u8]) -> bool {
        bytes
            .iter()
            .any(|&byte| !(b' '..b'~').contains(&byte) || escaped(byte, JSON_ESCAPES).is_some())
    }

    fn append_escaped(&self, mut bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        while let Some((&byte, rest)) = bytes.split_first() {
            if let Some(escape) = escaped(byte, JSON_ESCAPES) {
                output.extend_from_slice(&[b'\\', escape]);
            } else if byte >= 0x80 {
                // Slang's encoder accepts UTF-8 encodings of individual surrogate halves.
                let count = byte.leading_ones() as usize;
                let tail = bytes.get(1..count).ok_or(EscapeError)?;
                let mask = 0x80u8 >> count.min(7);
                let lead = if count == 8 { byte } else { byte & (mask - 1) };
                let code_point = tail.iter().fold(u32::from(lead), |value, &part| {
                    (value << 6) | u32::from(part & 0x3f)
                });
                let mut utf16 = [0; 2];
                let length = encode_utf16_point(code_point, &mut utf16, false);
                for &unit in &utf16[..length] {
                    append_hex16(unit, output);
                }
                bytes = &bytes[count..];
                continue;
            } else if !(b' '..b'~').contains(&byte) {
                append_hex16(u16::from(byte), output);
            } else {
                output.push(byte);
            }
            bytes = rest;
        }
        Ok(())
    }

    fn append_unescaped(&self, mut bytes: &[u8], output: &mut Vec<u8>) -> Result<(), EscapeError> {
        while let Some(index) = bytes.iter().position(|&byte| byte == b'\\') {
            output.extend_from_slice(&bytes[..index]);
            let (&escape, rest) = bytes[index + 1..].split_first().ok_or(EscapeError)?;
            bytes = rest;
            if let Some(byte) = unescaped(escape, JSON_ESCAPES) {
                output.push(byte);
                continue;
            }
            if escape != b'u' {
                return Err(EscapeError);
            }
            let digits = bytes.get(..4).ok_or(EscapeError)?;
            let mut code_point = parse_hex(digits).ok_or(EscapeError)?;
            bytes = &bytes[4..];
            if (0xd800..=0xdbff).contains(&code_point)
                && let Some(low) = bytes
                    .strip_prefix(b"\\u")
                    .and_then(|rest| rest.get(..4))
                    .and_then(parse_hex)
                && (0xdc00..=0xdfff).contains(&low)
            {
                code_point = 0x10000 + ((code_point - 0xd800) << 10) + (low - 0xdc00);
                bytes = &bytes[6..];
            }
            append_code_point(code_point, output);
        }
        output.extend_from_slice(bytes);
        Ok(())
    }

    fn lex_quoted(&self, bytes: &[u8]) -> Result<usize, EscapeError> {
        scan_json_quoted_tail(bytes, 0).map_err(|_| EscapeError)
    }
}

pub fn is_quoted(quote: u8, bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == quote && bytes[bytes.len() - 1] == quote
}

pub fn unquote(quote: u8, bytes: &[u8]) -> &[u8] {
    assert!(is_quoted(quote, bytes), "string must be quoted");
    &bytes[1..bytes.len() - 1]
}

pub fn maybe_unquote_command_line_arg(bytes: &[u8]) -> &[u8] {
    match bytes.first() {
        Some(&quote) if matches!(quote, b'\'' | b'"') && is_quoted(quote, bytes) => {
            unquote(quote, bytes)
        }
        _ => bytes,
    }
}

pub fn append_quoted(
    handler: &dyn EscapeHandler,
    bytes: &[u8],
    output: &mut Vec<u8>,
) -> Result<(), EscapeError> {
    let quote = handler.quote_char();
    output.push(quote);
    let result = handler.append_escaped(bytes, output);
    output.push(quote);
    result
}

pub fn append_unquoted(
    handler: &dyn EscapeHandler,
    bytes: &[u8],
    output: &mut Vec<u8>,
) -> Result<(), EscapeError> {
    handler.append_unescaped(unquote(handler.quote_char(), bytes), output)
}

pub fn append_maybe_quoted(
    handler: &dyn EscapeHandler,
    bytes: &[u8],
    output: &mut Vec<u8>,
) -> Result<(), EscapeError> {
    if handler.is_quoting_needed(bytes) {
        return append_quoted(handler, bytes, output);
    }
    output.extend_from_slice(bytes);
    Ok(())
}

pub fn append_maybe_unquoted(
    handler: &dyn EscapeHandler,
    bytes: &[u8],
    output: &mut Vec<u8>,
) -> Result<(), EscapeError> {
    if is_quoted(handler.quote_char(), bytes) {
        return append_unquoted(handler, bytes, output);
    }
    output.extend_from_slice(bytes);
    Ok(())
}

pub fn is_unescape_shell_like_needed(handler: &dyn EscapeHandler, bytes: &[u8]) -> bool {
    bytes.contains(&handler.quote_char())
}

/// Unquotes each quoted section in shell-style text.
///
/// With the JSON handler a quote is already a terminating quote, so a quoted
/// section returns an error and preserves the output appended before it.
pub fn unescape_shell_like(
    handler: &dyn EscapeHandler,
    mut bytes: &[u8],
    output: &mut Vec<u8>,
) -> Result<(), EscapeError> {
    let quote = handler.quote_char();
    while let Some(index) = bytes.iter().position(|&byte| byte == quote) {
        output.extend_from_slice(&bytes[..index]);
        bytes = &bytes[index..];
        let end = handler.lex_quoted(bytes)?;
        let quoted = bytes
            .get(..end)
            .filter(|quoted| is_quoted(quote, quoted))
            .ok_or(EscapeError)?;
        append_unquoted(handler, quoted, output)?;
        bytes = &bytes[end..];
    }
    output.extend_from_slice(bytes);
    Ok(())
}

pub fn escape_string(input: &[u8], style: EscapeStyle) -> Vec<u8> {
    let mut output = Vec::new();
    let handler = style.handler().expect("known escape style");
    let _ = append_quoted(handler, input, &mut output);
    output
}

pub fn unescape_string(input: &[u8], style: EscapeStyle) -> Vec<u8> {
    let mut output = Vec::new();
    let handler = style.handler().expect("known escape style");
    let _ = append_unquoted(handler, input, &mut output);
    output
}
