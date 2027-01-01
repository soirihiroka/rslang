// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-hex-dump-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{ffi::CString, ptr};

use crate::{
    char_util::{hex_char, hex_digit_value},
    file_system::stable_hash_code_64,
    include_system::{FAIL, OK, SlangResult},
    source_loc::c_string_prefix,
    string_util::{lines, split},
    writer::WriterHelper,
};

const START: &[u8] = b"--START--";
const END: &[u8] = b"--END--";

fn hash(data: &[u8]) -> u32 {
    // Both widths in slang-stable-hash.h use the same recurrence modulo 2^N.
    stable_hash_code_64(data) as u32
}

pub fn dump_source_bytes(data: &[u8], width: i32, writer: WriterHelper<'_>) -> SlangResult {
    if data.is_empty() {
        return OK;
    }
    // The native comparison converts the signed limit to size_t. A negative
    // limit therefore allows all input bytes on one line.
    let width = width as usize;
    assert!(width > 0);
    for chunk in data.chunks(width) {
        let count = chunk.len() * 6 + 1;
        // SAFETY: the producer only fills its reserved bytes.
        let status = unsafe {
            writer.append_with(count, count, |line| {
                for (&byte, dst) in chunk.iter().zip(line.chunks_exact_mut(6)) {
                    dst.copy_from_slice(&[
                        b'0',
                        b'x',
                        hex_char(byte >> 4),
                        hex_char(byte & 15),
                        b',',
                        b' ',
                    ]);
                }
                line[count - 1] = b'\n';
            })
        };
        if status < 0 {
            return status;
        }
    }
    OK
}

pub fn dump_value(value: u32, writer: WriterHelper<'_>) {
    writer.write(format!("{value:08x}").as_bytes());
}

pub fn dump(data: &[u8], width: i32, writer: WriterHelper<'_>) -> SlangResult {
    if data.is_empty() {
        return OK;
    }
    assert!(width > 0);
    let width = width as usize;
    let capacity = width * 3 + 2;
    for chunk in data.chunks(width) {
        let count = width * 2 + chunk.len() + 2;
        // SAFETY: the producer only fills its reserved bytes.
        let status = unsafe {
            writer.append_with(capacity, count, |line| {
                let (digits, text) = line.split_at_mut(width * 2 + 1);
                digits.fill(b' ');
                for (i, &byte) in chunk.iter().enumerate() {
                    digits[i * 2] = hex_char(byte >> 4);
                    digits[i * 2 + 1] = hex_char(byte & 15);
                    // Slang leaves DEL (0x7f) intact.
                    text[i] = if (32..128).contains(&byte) {
                        byte
                    } else {
                        b'.'
                    };
                }
                text[chunk.len()] = b'\n';
            })
        };
        if status < 0 {
            return status;
        }
    }
    OK
}

pub fn dump_with_markers(data: &[u8], width: i32, writer: WriterHelper<'_>) -> SlangResult {
    let status = writer.write(START);
    if status < 0 {
        return status;
    }
    // SAFETY: each call supplies a writable slice and one argument matching the format.
    let status = unsafe {
        writer.print(|buf| {
            libc::snprintf(
                buf.as_mut_ptr().cast(),
                buf.len(),
                c" %zu".as_ptr(),
                data.len(),
            )
        })
    };
    if status < 0 {
        return status;
    }
    let signed = hash(data) as i32;
    let status = unsafe {
        writer.print(|buf| {
            libc::snprintf(
                buf.as_mut_ptr().cast(),
                buf.len(),
                c" %d\n".as_ptr(),
                signed,
            )
        })
    };
    if status < 0 {
        return status;
    }
    let status = dump(data, width, writer);
    if status < 0 {
        return status;
    }
    let status = writer.write(END);
    if status < 0 {
        return status;
    }
    let status = writer.put(c"\n");
    if status < 0 {
        return status;
    }
    OK
}

pub fn parse(text: &[u8], out: &mut Vec<u8>) -> SlangResult {
    out.clear();
    for line in lines(text) {
        for pair in line.chunks_exact(2) {
            if matches!(pair[0], b' ' | b'\n' | b'\r' | b'\t') {
                break;
            }
            let (Some(high), Some(low)) = (hex_digit_value(pair[0]), hex_digit_value(pair[1]))
            else {
                return FAIL;
            };
            out.push((high << 4) | low);
        }
    }
    OK
}

pub fn find_start_and_end_lines<'a>(
    text: &'a [u8],
    start: &mut &'a [u8],
    end: &mut &'a [u8],
) -> SlangResult {
    let mut iter = lines(text);
    let Some(first) = iter.find(|line| line.starts_with(START)) else {
        return FAIL;
    };
    *start = first;
    let Some(last) = iter.find(|line| line.starts_with(END)) else {
        return FAIL;
    };
    *end = last;
    OK
}

pub fn parse_with_markers(text: &[u8], out: &mut Vec<u8>) -> SlangResult {
    let (mut start, mut end) = (&[][..], &[][..]);
    let status = find_start_and_end_lines(text, &mut start, &mut end);
    if status < 0 {
        return status;
    }
    let mut fields = split(start, b' ');
    let (Some(_), Some(size), Some(expected), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return FAIL;
    };

    // stringToInt and stringToUInt accept a lowercase 0x prefix, allow
    // trailing text, and narrow to 32 bits before the size_t conversion.
    let number = |bytes: &[u8]| {
        let radix = if bytes.starts_with(b"0x") { 16 } else { 10 };
        (CString::new(c_string_prefix(bytes)).unwrap(), radix)
    };
    let (size, radix) = number(size);
    let size = unsafe { libc::strtoll(size.as_ptr(), ptr::null_mut(), radix) } as i32 as usize;
    let (expected, radix) = number(expected);
    let expected = unsafe { libc::strtoull(expected.as_ptr(), ptr::null_mut(), radix) } as u32;

    let first = start.as_ptr_range().end.addr() - text.as_ptr().addr();
    let last = end.as_ptr().addr() - text.as_ptr().addr();
    let status = parse(&text[first..last], out);
    if status < 0 || out.len() != size || hash(out) != expected {
        FAIL
    } else {
        OK
    }
}
