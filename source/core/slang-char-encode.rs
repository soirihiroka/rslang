// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-char-encode.{h,cpp} and the UTF-8 byte predicates
// in source/core/slang-string.h at 3024065830519bee5e45a13599ee5a6051edd90b.

//! Byte-oriented character encoding for Slang source text.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Encoding {
    Utf8,
    Utf16,
    Utf16Reversed,
    Utf32,
}

pub const UTF16_HEADER: u16 = 0xfeff;
pub const UTF16_REVERSED_HEADER: u16 = 0xfffe;

pub const fn is_utf8_leading_byte(byte: u8) -> bool {
    byte & 0xc0 == 0xc0
}

pub const fn is_utf8_continuation_byte(byte: u8) -> bool {
    byte & 0xc0 == 0x80
}

/// Reads a Slang code point. The decoder accepts up to seven bytes and a full
/// 32-bit payload, including values that Rust's `char` cannot represent.
/// The callback can return a sentinel such as 0 or 0xff at the end of input.
/// The decoder interprets that sentinel like any other byte. An invalid
/// continuation is read before the function returns `None`.
pub fn decode_utf8_point(mut read_byte: impl FnMut() -> u8) -> Option<u32> {
    let leading = read_byte();
    match leading {
        0..=0x7f => return Some(u32::from(leading)),
        0x80..=0xbf | 0xff => return None,
        _ => {}
    }

    let byte_count = leading.leading_ones();
    let minimum = if byte_count == 2 {
        0x80
    } else {
        1u64 << (11 + (byte_count - 3) * 5)
    };
    let mut value = u64::from(leading & (0x7f >> byte_count));
    for _ in 1..byte_count {
        let byte = read_byte();
        if !is_utf8_continuation_byte(byte) {
            return None;
        }
        value = (value << 6) | u64::from(byte & 0x3f);
    }
    if value < minimum {
        return None;
    }
    u32::try_from(value).ok()
}

/// Writes the encoding of a single Slang code point and returns its byte count.
/// Values above 0x1f_ffff return zero and leave the buffer intact.
pub fn encode_utf8_point(code_point: u32, buffer: &mut [u8; 4]) -> usize {
    let continuation = |shift: u32| 0x80 | (((code_point >> shift) & 0x3f) as u8);
    let (bytes, len) = match code_point {
        0..=0x7f => ([code_point as u8, 0, 0, 0], 1),
        0x80..=0x7ff => ([0xc0 | (code_point >> 6) as u8, continuation(0), 0, 0], 2),
        0x800..=0xffff => (
            [
                0xe0 | (code_point >> 12) as u8,
                continuation(6),
                continuation(0),
                0,
            ],
            3,
        ),
        0x1_0000..=0x1f_ffff => (
            [
                0xf0 | (code_point >> 18) as u8,
                continuation(12),
                continuation(6),
                continuation(0),
            ],
            4,
        ),
        _ => return 0,
    };
    buffer[..len].copy_from_slice(&bytes[..len]);
    len
}

/// Reads a code point from little-endian or reversed (big-endian) UTF-16 bytes.
pub fn decode_utf16_point(mut read_byte: impl FnMut() -> u8, reversed: bool) -> u32 {
    let mut read_word = || {
        let bytes = [read_byte(), read_byte()];
        u32::from(if reversed {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        })
    };
    let first = read_word();
    if (0xd800..=0xdfff).contains(&first) {
        let second = read_word();
        // Upstream applies the supplementary-plane bias only in the normal decoder.
        let bias = if reversed { 0 } else { 0x1_0000 };
        ((first & 0x3ff) << 10) + (second & 0x3ff) + bias
    } else {
        first
    }
}

/// Reads a code point from four little-endian UTF-32 bytes.
pub fn decode_utf32_point(mut read_byte: impl FnMut() -> u8) -> u32 {
    u32::from_le_bytes([read_byte(), read_byte(), read_byte(), read_byte()])
}

/// Writes up to two UTF-16 code units and returns their count.
/// Reversed encoding swaps the bytes of each output code unit.
pub fn encode_utf16_point(code_point: u32, buffer: &mut [u16; 2], reversed: bool) -> usize {
    let len = if matches!(code_point, 0..=0xd7ff | 0xe000..=0xffff) {
        buffer[0] = code_point as u16;
        1
    } else {
        let payload = code_point.wrapping_sub(0x1_0000);
        buffer[0] = ((payload >> 10) + 0xd800) as u16;
        buffer[1] = ((payload & 0x3ff) + 0xdc00) as u16;
        2
    };
    if reversed {
        for word in &mut buffer[..len] {
            *word = word.swap_bytes();
        }
    }
    len
}

fn utf8_points(input: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let mut bytes = input.iter().copied().peekable();
    std::iter::from_fn(move || {
        bytes.peek()?;
        Some(decode_utf8_point(|| bytes.next().unwrap_or(0)).unwrap_or(0))
    })
}

impl Encoding {
    /// Returns the encoding inferred from the file header and the number of
    /// leading bytes occupied by a byte-order mark.
    pub fn determine(input: &[u8]) -> (Self, usize) {
        if input.starts_with(&[0xef, 0xbb, 0xbf]) {
            return (Self::Utf8, 3);
        }
        if input.len() >= 2 && input.len().is_multiple_of(2) {
            match u16::from_ne_bytes([input[0], input[1]]) {
                UTF16_HEADER => return (Self::Utf16, 2),
                UTF16_REVERSED_HEADER => return (Self::Utf16Reversed, 2),
                _ => {}
            }
            for pair in input.chunks_exact(2) {
                let [low, high] = u16::from_ne_bytes([pair[0], pair[1]]).to_le_bytes();
                if (low == 0) != (high == 0) {
                    return if high == 0 {
                        (Self::Utf16, 0)
                    } else {
                        (Self::Utf16Reversed, 0)
                    };
                }
            }
        }
        (Self::Utf8, 0)
    }

    /// Appends bytes transcoded from Slang UTF-8.
    pub fn encode(self, input: &[u8], output: &mut Vec<u8>) {
        match self {
            Self::Utf8 => output.extend_from_slice(input),
            Self::Utf16 | Self::Utf16Reversed => {
                let mut buffer = [0; 2];
                for point in utf8_points(input) {
                    let len = encode_utf16_point(point, &mut buffer, self == Self::Utf16Reversed);
                    for &word in &buffer[..len] {
                        output.extend_from_slice(&word.to_ne_bytes());
                    }
                }
            }
            Self::Utf32 => {
                for point in utf8_points(input) {
                    output.extend_from_slice(&point.to_ne_bytes());
                }
            }
        }
    }

    /// Appends the input transcoded to Slang UTF-8.
    pub fn decode(self, input: &[u8], output: &mut Vec<u8>) {
        let mut buffer = [0; 4];
        match self {
            Self::Utf8 => output.extend_from_slice(input),
            Self::Utf16 | Self::Utf16Reversed => {
                let mut bytes = input.iter().copied().peekable();
                while bytes.peek().is_some() {
                    let point = decode_utf16_point(
                        || bytes.next().unwrap_or(0),
                        self == Self::Utf16Reversed,
                    );
                    let len = encode_utf8_point(point, &mut buffer);
                    output.extend_from_slice(&buffer[..len]);
                }
            }
            Self::Utf32 => {
                for word in input.chunks_exact(4) {
                    let point = u32::from_ne_bytes([word[0], word[1], word[2], word[3]]);
                    let len = encode_utf8_point(point, &mut buffer);
                    // Upstream appends the sequence once for each of its bytes.
                    for _ in 0..len {
                        output.extend_from_slice(&buffer[..len]);
                    }
                }
            }
        }
    }
}

/// Counts code points by scanning byte boundaries without validating them.
pub fn code_point_count(input: &[u8]) -> usize {
    let mut bytes = input.iter().copied().peekable();
    let mut count = 0;
    while let Some(byte) = bytes.next() {
        count += 1;
        if byte >= 0x80 {
            while bytes
                .next_if(|byte| is_utf8_continuation_byte(*byte))
                .is_some()
            {}
        }
    }
    count
}

/// Counts UTF-16 code units up to the first zero or invalid Slang code point.
pub fn utf16_char_count(input: &[u8]) -> usize {
    let mut buffer = [0; 2];
    utf8_points(input)
        .take_while(|&point| point != 0)
        .map(|point| encode_utf16_point(point, &mut buffer, false))
        .sum()
}
