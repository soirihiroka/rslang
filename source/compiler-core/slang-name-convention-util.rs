// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-name-convention-util.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::char_util::{self, LOWER, UPPER};
use crate::name_value::split_delimited;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct NameStyle(u8);

impl NameStyle {
    pub const UNKNOWN: Self = Self(0);
    pub const KABAB: Self = Self(1);
    pub const SNAKE: Self = Self(2);
    pub const CAMEL: Self = Self(3);

    pub const fn from_raw(value: u8) -> Self {
        Self(value)
    }

    pub const fn to_raw(self) -> u8 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct NameConvention(u8);

impl NameConvention {
    const UPPER_CASE: u8 = 0x80;
    const STYLE_MASK: u8 = 0x7;

    pub const INVALID: Self = Self::make_lower(NameStyle::UNKNOWN);
    pub const LOWER_KABAB: Self = Self::make_lower(NameStyle::KABAB);
    pub const LOWER_SNAKE: Self = Self::make_lower(NameStyle::SNAKE);
    pub const LOWER_CAMEL: Self = Self::make_lower(NameStyle::CAMEL);
    pub const UPPER_KABAB: Self = Self::make_upper(NameStyle::KABAB);
    pub const UPPER_SNAKE: Self = Self::make_upper(NameStyle::SNAKE);
    pub const UPPER_CAMEL: Self = Self::make_upper(NameStyle::CAMEL);

    pub const fn make_upper(style: NameStyle) -> Self {
        Self(style.to_raw() | Self::UPPER_CASE)
    }

    pub const fn make_lower(style: NameStyle) -> Self {
        Self(style.to_raw())
    }

    pub const fn from_raw(value: u8) -> Self {
        Self(value)
    }

    pub const fn to_raw(self) -> u8 {
        self.0
    }

    pub const fn is_upper(self) -> bool {
        self.0 & Self::UPPER_CASE != 0
    }

    pub const fn is_lower(self) -> bool {
        !self.is_upper()
    }

    pub const fn style(self) -> NameStyle {
        NameStyle::from_raw(self.0 & Self::STYLE_MASK)
    }
}

/// Validates the spelling and determines its case and word-separation convention.
/// A valid spelling starts with an ASCII letter.
pub fn infer_convention(text: &[u8]) -> NameConvention {
    let Some(&first) = text.first().filter(|&&byte| char_util::is_alpha(byte)) else {
        return NameConvention::INVALID;
    };

    const DASH: u8 = 1;
    const UNDERSCORE: u8 = 2;
    let mut separators = 0;
    let mut letter_cases = 0;
    for &byte in text {
        match byte {
            b'-' => separators |= DASH,
            b'_' => separators |= UNDERSCORE,
            _ => {
                let flags = char_util::flags(byte);
                if flags & (UPPER | LOWER | char_util::DIGIT) == 0 {
                    return NameConvention::INVALID;
                }
                letter_cases |= flags & (UPPER | LOWER);
            }
        }
    }

    match (separators, letter_cases) {
        (0, LOWER) => NameConvention::LOWER_CAMEL,
        (0, UPPER) => NameConvention::UPPER_SNAKE,
        (0, _) if char_util::is_upper(first) => NameConvention::UPPER_CAMEL,
        (0, _) => NameConvention::LOWER_CAMEL,
        (DASH, LOWER) => NameConvention::LOWER_KABAB,
        (DASH, UPPER) => NameConvention::UPPER_KABAB,
        (UNDERSCORE, LOWER) => NameConvention::LOWER_SNAKE,
        (UNDERSCORE, UPPER) => NameConvention::UPPER_SNAKE,
        _ => NameConvention::INVALID,
    }
}

/// Infers the style from the first separator, or assumes camel case.
pub fn infer_style(text: &[u8]) -> NameStyle {
    text.iter()
        .find_map(|&byte| match byte {
            b'-' => Some(NameStyle::KABAB),
            b'_' => Some(NameStyle::SNAKE),
            _ => None,
        })
        .unwrap_or(NameStyle::CAMEL)
}

/// `KABAB` and `SNAKE` replace the existing words. `CAMEL` and `UNKNOWN` append.
pub fn split_as<'a>(style: NameStyle, text: &'a [u8], out: &mut Vec<&'a [u8]>) {
    match style {
        NameStyle::KABAB => split_at_separator(b'-', text, out),
        NameStyle::SNAKE => split_at_separator(b'_', text, out),
        NameStyle::CAMEL => {
            let mut start = 0;
            let mut previous = 0;
            for (current, &byte) in text.iter().enumerate() {
                let flags = char_util::flags(byte);
                if flags & UPPER != 0 {
                    // Split a capitalized acronym before the last capital in the run when
                    // it starts a word, as in IAABBSystem.
                    let starts_word = previous & LOWER != 0
                        || (previous & UPPER != 0
                            && text
                                .get(current + 1)
                                .copied()
                                .is_some_and(char_util::is_lower));
                    if starts_word {
                        out.push(&text[start..current]);
                        start = current;
                    }
                }
                previous = flags;
            }
            if start < text.len() {
                out.push(&text[start..]);
            }
        }
        NameStyle::UNKNOWN => out.push(text),
        _ => {}
    }
}

fn split_at_separator<'a>(separator: u8, text: &'a [u8], out: &mut Vec<&'a [u8]>) {
    out.clear();
    out.extend(split_delimited(text, separator));
}

pub fn split<'a>(text: &'a [u8], out: &mut Vec<&'a [u8]>) {
    split_as(infer_style(text), text, out);
}

pub fn join_with_separator(
    words: &[&[u8]],
    convention: NameConvention,
    separator: u8,
    out: &mut Vec<u8>,
) {
    let convert: fn(u8) -> u8 = if convention.is_upper() {
        char_util::to_upper
    } else {
        char_util::to_lower
    };
    out.reserve(words.iter().map(|word| word.len()).sum::<usize>() + words.len().saturating_sub(1));
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            out.push(separator);
        }
        out.extend(word.iter().copied().map(convert));
    }
}

pub fn join(words: &[&[u8]], convention: NameConvention, out: &mut Vec<u8>) {
    match convention.style() {
        NameStyle::KABAB => join_with_separator(words, convention, b'-', out),
        NameStyle::SNAKE => join_with_separator(words, convention, b'_', out),
        NameStyle::CAMEL => {
            out.reserve(words.iter().map(|word| word.len()).sum());
            for (index, word) in words.iter().enumerate() {
                if let Some((&first, rest)) = word.split_first() {
                    let first = if index == 0 && convention.is_lower() {
                        char_util::to_lower(first)
                    } else {
                        char_util::to_upper(first)
                    };
                    out.push(first);
                    out.extend(rest.iter().copied().map(char_util::to_lower));
                }
            }
        }
        _ => {}
    }
}

pub fn convert_from(style: NameStyle, text: &[u8], convention: NameConvention, out: &mut Vec<u8>) {
    let mut words = Vec::new();
    split_as(style, text, &mut words);
    join(&words, convention, out);
}

pub fn convert(text: &[u8], convention: NameConvention, out: &mut Vec<u8>) {
    convert_from(infer_style(text), text, convention, out);
}
