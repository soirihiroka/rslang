// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// The utf8_decode test ports tools/slang-unit-test/unit-test-utf8-decode.cpp
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{env, fmt::Write, process::Command};

use rslang::char_encode::{self, Encoding};

#[test]
fn utf8_decode() {
    let cases = [
        (&[0x41][..], Some(0x41)),
        (&[0xc3, 0xa4][..], Some(0xe4)),
        (&[0xe2, 0x82, 0xac][..], Some(0x20ac)),
        (&[0xf0, 0x9f, 0x98, 0x8a][..], Some(0x1f60a)),
        (&[0x80][..], None),
        (&[0xe0, 0x41][..], None),
        (&[0xf0, 0x9f][..], None),
        (&[0xc0, 0x80][..], None),
        (&[0xe0, 0x80, 0x80][..], None),
        (&[0xf0, 0x82, 0x82, 0xac][..], None),
    ];
    for (input, expected) in cases {
        let mut bytes = input.iter().copied();
        let result = char_encode::decode_utf8_point(|| bytes.next().unwrap_or(0xff));
        assert_eq!(result, expected, "input {input:02x?}");
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn bytes_from_hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn decode_row(input: &str) -> String {
    let bytes = bytes_from_hex(input);
    let mut remaining = bytes.iter().copied();
    let mut reads = 0;
    let point = char_encode::decode_utf8_point(|| {
        reads += 1;
        remaining.next().unwrap_or(0)
    });
    let point = point.map_or(-1, i64::from);
    let mut remaining = bytes.iter().copied();
    let utf32_point = char_encode::decode_utf32_point(|| remaining.next().unwrap_or(0));
    let (detected, mark_length) = Encoding::determine(&bytes);
    let mut row = format!(
        "decode\t{input}\t{point}\t{reads}\t{utf32_point}\t{}\t{mark_length}\t{}\t{}",
        detected as u8,
        char_encode::code_point_count(&bytes),
        char_encode::utf16_char_count(&bytes),
    );
    for encoding in [
        Encoding::Utf8,
        Encoding::Utf16,
        Encoding::Utf16Reversed,
        Encoding::Utf32,
    ] {
        let mut encoded = vec![b'm'];
        let mut decoded = vec![b'm'];
        encoding.encode(&bytes, &mut encoded);
        encoding.decode(&bytes, &mut decoded);
        write!(row, "\t{}\t{}", hex_bytes(&encoded), hex_bytes(&decoded)).unwrap();
    }
    row
}

#[test]
#[ignore = "requires the native Slang parity probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_FOUNDATIONS").expect("set SLANG_LEXER_FOUNDATIONS");
    let upstream = Command::new(probe)
        .arg("char-encode")
        .output()
        .expect("run the Slang probe");
    assert!(
        upstream.status.success(),
        "Slang probe exited with {}: {}",
        upstream.status,
        String::from_utf8_lossy(&upstream.stderr)
    );
    let upstream = String::from_utf8(upstream.stdout).expect("Slang probe returned UTF-8");

    let mut decode_cases = 0;
    let mut encode_cases = 0;
    for row in upstream.lines() {
        let mut columns = row.split('\t');
        let rust = match columns.next() {
            Some("decode") => {
                decode_cases += 1;
                decode_row(columns.next().unwrap())
            }
            Some("encode") => {
                encode_cases += 1;
                let point: u32 = columns.next().unwrap().parse().unwrap();
                let mut buffer = [b'm'; 4];
                let len = char_encode::encode_utf8_point(point, &mut buffer);
                let mut row = format!("encode\t{point}\t{len}\t{}", hex_bytes(&buffer));
                for reversed in [false, true] {
                    let mut words = [0x6d6d; 2];
                    let len = char_encode::encode_utf16_point(point, &mut words, reversed);
                    write!(row, "\t{len}\t{}\t{}", words[0], words[1]).unwrap();
                }
                row
            }
            _ => panic!("unexpected probe output {row:?}"),
        };
        assert_eq!(rust, row);
    }
    assert!(decode_cases >= 256 && encode_cases > 0);
}
