// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-string-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::ffi::{CStr, CString, c_void};

use crate::{
    blob::{SlangBlob, StringBlob},
    castable::ComPtr,
    char_util::{decimal_digit_value, hex_digit_value, is_vertical_whitespace, is_whitespace},
};

pub fn are_all_equal(
    a: &[&[u8]],
    b: &[&[u8]],
    mut equal: impl FnMut(&[u8], &[u8]) -> bool,
) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
}

pub fn are_all_equal_with_split(
    a: &[u8],
    b: &[u8],
    delimiter: u8,
    equal: impl FnMut(&[u8], &[u8]) -> bool,
) -> bool {
    let a: Vec<_> = split(a, delimiter).collect();
    let b: Vec<_> = split(b, delimiter).collect();
    are_all_equal(&a, &b, equal)
}

/// Splits borrowed bytes, omitting the final empty field after a delimiter.
pub fn split(input: &[u8], delimiter: u8) -> impl Iterator<Item = &[u8]> {
    input
        .split_inclusive(move |&byte| byte == delimiter)
        .map(move |field| field.strip_suffix(&[delimiter]).unwrap_or(field))
}

pub fn split_slice<'a, 'd>(
    input: &'a [u8],
    delimiter: &'d [u8],
) -> impl Iterator<Item = &'a [u8]> + use<'a, 'd> {
    debug_assert!(!delimiter.is_empty());
    let mut remaining = input;
    std::iter::from_fn(move || {
        if remaining.is_empty() || delimiter.is_empty() {
            return None;
        }
        let Some(offset) = remaining
            .windows(delimiter.len())
            .position(|window| window == delimiter)
        else {
            return Some(std::mem::take(&mut remaining));
        };
        let field = &remaining[..offset];
        remaining = &remaining[offset + delimiter.len()..];
        Some(field)
    })
}

pub fn append_split<'a>(input: &'a [u8], delimiter: u8, output: &mut Vec<&'a [u8]>) {
    output.extend(split(input, delimiter));
}

pub fn append_split_slice<'a>(input: &'a [u8], delimiter: &[u8], output: &mut Vec<&'a [u8]>) {
    output.extend(split_slice(input, delimiter));
}

pub fn split_on_whitespace(input: &[u8]) -> impl Iterator<Item = &[u8]> {
    input
        .split(|&byte| is_whitespace(byte))
        .filter(|field| !field.is_empty())
}

pub fn append_split_on_whitespace<'a>(input: &'a [u8], output: &mut Vec<&'a [u8]>) {
    output.extend(split_on_whitespace(input));
}

pub fn split_into<'a>(input: &'a [u8], delimiter: u8, fields: &mut [&'a [u8]]) -> usize {
    let mut count = 0;
    for (field, output) in split(input, delimiter).zip(fields) {
        *output = field;
        count += 1;
    }
    count
}

/// Updates the count only when the input fits. A delimiter after the last
/// writable field counts as unconsumed input, even when it is the final byte.
pub fn split_into_complete<'a>(
    input: &'a [u8],
    delimiter: u8,
    fields: &mut [&'a [u8]],
    count: &mut usize,
) -> bool {
    let written = split_into(input, delimiter, fields);
    if written == fields.len()
        && written != 0
        && fields[written - 1].as_ptr_range().end != input.as_ptr_range().end
    {
        return false;
    }
    *count = written;
    true
}

pub fn join(
    output: &mut Vec<u8>,
    fields: impl IntoIterator<Item = impl AsRef<[u8]>>,
    separator: &[u8],
) {
    let mut fields = fields.into_iter();
    if let Some(first) = fields.next() {
        output.extend_from_slice(first.as_ref());
        for field in fields {
            output.extend_from_slice(separator);
            output.extend_from_slice(field.as_ref());
        }
    }
}

pub fn index_of_in_split(input: &[u8], delimiter: u8, find: &[u8]) -> Option<usize> {
    split(input, delimiter).position(|field| field == find)
}

pub fn get_at_in_split(input: &[u8], delimiter: u8, index: usize) -> Option<&[u8]> {
    split(input, delimiter).nth(index)
}

/// Returns the reported byte length of a C formatter, excluding its terminator.
pub fn calc_formatted_size(mut print: impl FnMut(&mut [u8]) -> libc::c_int) -> usize {
    usize::try_from(print(&mut [])).expect("C string formatting failed")
}

/// Writes formatted bytes to a buffer whose capacity includes the terminator.
pub fn calc_formatted(destination: &mut [u8], mut print: impl FnMut(&mut [u8]) -> libc::c_int) {
    let written = usize::try_from(print(destination)).expect("C string formatting failed");
    assert!(written < destination.len());
}

pub fn append_format(output: &mut Vec<u8>, mut print: impl FnMut(&mut [u8]) -> libc::c_int) {
    let size = calc_formatted_size(&mut print);
    let start = output.len();
    output.resize(start + size + 1, 0);
    calc_formatted(&mut output[start..], print);
    output.truncate(start + size);
}

pub fn make_string_with_format(print: impl FnMut(&mut [u8]) -> libc::c_int) -> Vec<u8> {
    let mut output = Vec::new();
    append_format(&mut output, print);
    output
}

unsafe fn read_argument<T: Copy + Default>(args: &mut std::slice::Iter<'_, *const c_void>) -> T {
    // The caller supplies storage for each value selected by the format string.
    args.next().map_or_else(T::default, |&arg| unsafe {
        arg.cast::<T>().read_unaligned()
    })
}

/// Formats the operand buffers passed to the VM's print instruction.
///
/// A missing value is read as zero. A bare `%s` reads a C string pointer and
/// ignores null pointers. The VM parser requires a following byte before
/// processing every other conversion, even when the conversion is complete.
///
/// # Safety
///
/// Each consumed argument must point to readable storage for its selected
/// type. Non-null string arguments must point to valid NUL-terminated strings.
pub unsafe fn make_string_with_format_from_arg_array(
    format: Option<&CStr>,
    args: &[*const c_void],
) -> Vec<u8> {
    let Some(format) = format else {
        return Vec::new();
    };
    let format = format.to_bytes();
    let mut output = Vec::new();
    let mut args = args.iter();
    let mut position = 0;
    while let Some(offset) = format[position..].iter().position(|&byte| byte == b'%') {
        let start = position + offset;
        output.extend_from_slice(&format[position..start]);
        position = start + 1;
        if format.get(position) == Some(&b's') {
            let value: *const libc::c_char = unsafe { read_argument(&mut args) };
            if !value.is_null() {
                output.extend_from_slice(unsafe { CStr::from_ptr(value) }.to_bytes());
            }
            position += 1;
            continue;
        }
        position += usize::from(format.get(position) == Some(&b'-'));
        let width_start = position;
        while format.get(position).is_some_and(u8::is_ascii_digit) {
            position += 1;
        }
        let width_end = position;
        if format.get(position) == Some(&b'.') {
            position += 1;
            while format.get(position).is_some_and(u8::is_ascii_digit) {
                position += 1;
            }
        }

        let modifier_start = position;
        while position < modifier_start + 2 && matches!(format.get(position), Some(b'l' | b'L')) {
            position += 1;
        }
        let modifier_count = position - modifier_start;

        let Some(&conversion) = format.get(position) else {
            return output;
        };
        position += 1;
        if position == format.len() {
            return output;
        }

        // Use a single validated C conversion per call. The modifier selects
        // the input storage size before conversion to the C argument type.
        let mut directive = format[start..modifier_start].to_vec();
        let kind = conversion.to_ascii_lowercase();
        let wide_character = kind == b'c' && (modifier_count != 0 || conversion == b'C');
        match conversion {
            b'%' => {
                output.push(b'%');
                continue;
            }
            b'd' | b'i' | b'x' | b'X' | b'u' | b'o' => {
                if modifier_count == 2 {
                    directive.extend_from_slice(b"ll");
                } else if modifier_count == 1 {
                    directive.push(b'l');
                }
            }
            b'D' | b'I' | b'U' | b'O' => {
                // These spellings consume an integer operand in the VM parser,
                // but are not C printf conversions.
                args.next();
                continue;
            }
            b'c' | b'C' => {
                // Precision and zero padding do not apply to C characters.
                directive.truncate(width_start - start);
                directive.extend(
                    format[width_start..width_end]
                        .iter()
                        .skip_while(|&&byte| byte == b'0'),
                );
                if wide_character {
                    directive.push(b'l');
                }
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' => {}
            _ => continue,
        }
        directive.push(if wide_character { b'c' } else { conversion });
        let directive = CString::new(directive).expect("C string format contains no interior NUL");
        macro_rules! print_value {
            ($value:expr) => {
                append_format(&mut output, |buffer| unsafe {
                    // The single conversion above determines this argument's C type.
                    libc::snprintf(
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                        directive.as_ptr(),
                        $value,
                    )
                })
            };
        }
        match kind {
            b'd' | b'i' => {
                if modifier_count == 2 {
                    let value: libc::c_longlong = unsafe { read_argument(&mut args) };
                    print_value!(value);
                } else {
                    let value: libc::c_int = unsafe { read_argument(&mut args) };
                    if modifier_count == 1 {
                        print_value!(value as libc::c_uint as libc::c_long);
                    } else {
                        print_value!(value);
                    }
                }
            }
            b'x' | b'u' | b'o' => {
                if modifier_count == 2 {
                    let value: libc::c_ulonglong = unsafe { read_argument(&mut args) };
                    print_value!(value);
                } else {
                    let value: libc::c_uint = unsafe { read_argument(&mut args) };
                    if modifier_count == 1 {
                        print_value!(libc::c_ulong::from(value));
                    } else {
                        print_value!(value);
                    }
                }
            }
            b'c' => {
                let value = if modifier_count == 2 {
                    let value: libc::c_longlong = unsafe { read_argument(&mut args) };
                    value as libc::c_int
                } else {
                    unsafe { read_argument::<libc::c_int>(&mut args) }
                };
                if wide_character {
                    // Windows wchar_t promotes to int; Unix wint_t uses a
                    // full integer variadic argument.
                    #[cfg(windows)]
                    print_value!(libc::c_int::from(value as u16));
                    #[cfg(not(windows))]
                    print_value!(value as libc::c_uint);
                } else {
                    print_value!(value);
                }
            }
            b'e' | b'f' | b'g' => {
                let value = if modifier_count == 0 {
                    f64::from(unsafe { read_argument::<f32>(&mut args) })
                } else {
                    unsafe { read_argument::<f64>(&mut args) }
                };
                print_value!(value);
            }
            _ => unreachable!(),
        }
    }
    output.extend_from_slice(&format[position..]);
    output
}

pub fn get_slice(blob: Option<&[u8]>) -> Option<&[u8]> {
    blob.filter(|bytes| !bytes.is_empty())
        .map(|bytes| bytes.strip_suffix(&[0]).unwrap_or(bytes))
}

pub fn get_string(blob: Option<&[u8]>) -> Vec<u8> {
    get_slice(blob).unwrap_or_default().to_vec()
}

pub fn create_string_blob(string: &[u8]) -> ComPtr<SlangBlob> {
    StringBlob::create(string)
}

pub fn char_replaced(input: &[u8], from: u8, to: u8) -> Vec<u8> {
    input
        .iter()
        .map(|&byte| if byte == from { to } else { byte })
        .collect()
}

pub fn replace_all(input: &[u8], search: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert!(input.is_empty() || !search.is_empty());
    let mut output = Vec::new();
    let mut input = input;
    while let Some((&first, rest)) = input.split_first() {
        if let Some(tail) = input.strip_prefix(search) {
            output.extend_from_slice(replacement);
            input = tail;
        } else {
            output.push(first);
            input = rest;
        }
    }
    output
}

pub fn append_standard_lines(input: &[u8], output: &mut Vec<u8>) {
    standard_line_chunks(input, |chunk| output.extend_from_slice(chunk));
}

pub(crate) fn standard_line_chunks(input: &[u8], mut append: impl FnMut(&[u8])) {
    let mut start = 0;
    let mut cursor = 0;
    while cursor < input.len() {
        let ch = input[cursor];
        cursor += 1;
        if ch == b'\r' {
            append(&input[start..cursor - 1]);
            append(b"\n");
            cursor += usize::from(input.get(cursor) == Some(&b'\n'));
            start = cursor;
        } else if ch == b'\n' && input.get(cursor) == Some(&b'\r') {
            append(&input[start..cursor]);
            cursor += 1;
            start = cursor;
        }
    }
    if start < input.len() {
        append(&input[start..]);
    }
}

fn paired_endings(first: u8, next: u8) -> bool {
    first ^ next == b'\r' ^ b'\n'
}

/// Returns an empty final line after a terminator. A missing input denotes an
/// exhausted iterator, while a present empty slice still contains one line.
pub fn extract_line<'a>(remaining: &mut Option<&'a [u8]>) -> Option<&'a [u8]> {
    let text = remaining.take()?;
    if let Some(end) = text.iter().position(|&byte| is_vertical_whitespace(byte)) {
        let mut next = end + 1;
        if text
            .get(next)
            .is_some_and(|&byte| paired_endings(text[end], byte))
        {
            next += 1;
        }
        *remaining = Some(&text[next..]);
        Some(&text[..end])
    } else {
        Some(text)
    }
}

pub fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut remaining = Some(text);
    std::iter::from_fn(move || extract_line(&mut remaining))
}

pub fn trim_end_of_line(text: &[u8]) -> &[u8] {
    let Some((&last, head)) = text.split_last() else {
        return text;
    };
    if !is_vertical_whitespace(last) {
        return text;
    }
    if head.last().is_some_and(|&byte| paired_endings(last, byte)) {
        return &head[..head.len() - 1];
    }
    head
}

pub fn are_lines_equal(a: Option<&[u8]>, b: Option<&[u8]>) -> bool {
    a.into_iter()
        .flat_map(lines)
        .eq(b.into_iter().flat_map(lines))
}

pub fn parse_double(text: &[u8]) -> f64 {
    let mut terminated = text.to_vec();
    terminated.push(0);
    // The slice has a C terminator and lives through the conversion.
    unsafe { libc::strtod(terminated.as_ptr().cast(), std::ptr::null_mut()) }
}

fn parse_integer(
    text: &[u8],
    position: &mut usize,
    allow_hex_and_plus: bool,
    require_full_input: bool,
    positive_limit: u64,
) -> Option<i64> {
    let mut input = text.get(*position..).unwrap_or_default();
    let negative = input.starts_with(b"-");
    if negative || (allow_hex_and_plus && input.starts_with(b"+")) {
        *position += 1;
        input = &input[1..];
    }

    let mut base = 10;
    let mut digit = decimal_digit_value as fn(u8) -> Option<u8>;
    if allow_hex_and_plus && (input.starts_with(b"0x") || input.starts_with(b"0X")) {
        *position += 2;
        input = &input[2..];
        base = 16;
        digit = hex_digit_value;
    }

    let mut magnitude = Some(0u64);
    let mut end = 0;
    for value in input.iter().map_while(|&byte| digit(byte)) {
        magnitude = magnitude
            .and_then(|magnitude| magnitude.checked_mul(base))
            .and_then(|magnitude| magnitude.checked_add(u64::from(value)));
        end += 1;
    }
    *position += end;
    if end == 0 || (require_full_input && end != input.len()) {
        return None;
    }
    let magnitude = magnitude.filter(|&value| value <= positive_limit + u64::from(negative))?;
    Some(if negative {
        (magnitude as i64).wrapping_neg()
    } else {
        magnitude as i64
    })
}

pub fn parse_int(text: &[u8]) -> Option<isize> {
    parse_integer(text, &mut 0, true, true, isize::MAX as u64).map(|value| value as isize)
}

pub fn parse_int64(text: &[u8]) -> Option<i64> {
    parse_integer(text, &mut 0, true, true, i64::MAX as u64)
}

pub fn parse_int_and_advance(text: &[u8], position: &mut usize) -> i32 {
    while text.get(*position) == Some(&b' ') {
        *position += 1;
    }
    parse_integer(text, position, false, false, i32::MAX as u64).unwrap_or(0) as i32
}

pub fn minimal_hex_float(value: f64) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_nan() {
        return format!("{sign}nan");
    }
    if value.is_infinite() {
        return format!("{sign}inf");
    }
    let bits = value.to_bits();
    let biased_exponent = ((bits >> 52) & 0x7ff) as i32;
    let mut fraction = bits & ((1u64 << 52) - 1);
    if biased_exponent == 0 && fraction == 0 {
        return format!("{sign}0x0p+0");
    }
    let exponent = if biased_exponent == 0 {
        let shift = fraction.leading_zeros() - 11;
        fraction = (fraction << shift) & ((1u64 << 52) - 1);
        -1022 - shift as i32
    } else {
        biased_exponent - 1023
    };
    if fraction == 0 {
        format!("{sign}0x1p{exponent:+}")
    } else {
        let digits = format!("{fraction:013x}");
        let digits = digits.trim_end_matches('0');
        format!("{sign}0x1.{digits}p{exponent:+}")
    }
}

pub fn levenshtein_distance(a: &[u8], b: &[u8]) -> usize {
    levenshtein(a, b, |a, b| a == b)
}

pub fn levenshtein_distance_case_insensitive(a: &[u8], b: &[u8]) -> usize {
    levenshtein(a, b, |a, b| a.eq_ignore_ascii_case(&b))
}

fn levenshtein(a: &[u8], b: &[u8], equal: impl Fn(u8, u8) -> bool) -> usize {
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len());
    }
    let mut previous: Vec<_> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, &a) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, &b) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(!equal(a, b));
            let deletion = previous[j + 1] + 1;
            let insertion = current[j] + 1;
            current[j + 1] = substitution.min(deletion).min(insertion);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}
