use std::{
    env,
    fmt::Write as _,
    fs,
    io::{BufWriter, Write as _},
    path::PathBuf,
    process::{Command, Stdio},
    time::SystemTime,
};

use rslang::{
    char_encode::Encoding,
    diagnostic_sink::DiagnosticSink,
    perfect_hash::{
        HashFindResult, HashParams, minimal_perfect_hash, perfect_hash_to_embeddable_cpp,
    },
    perfect_hash_codegen::write_perfect_hash_lookup_cpp_file,
    text_io::{StreamReader, StreamWriter, TextReader, TextWriter},
};

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn input_bytes(input: &mut String, bytes: &[u8]) {
    if bytes.is_empty() {
        input.push_str(" -");
    } else {
        write!(input, " {}", hex(bytes)).unwrap();
    }
}

fn input_list(input: &mut String, values: &[&[u8]]) {
    write!(input, " {}", values.len()).unwrap();
    for value in values {
        input_bytes(input, value);
    }
}

fn case_hash(
    input: &mut String,
    expected: &mut String,
    words: &[&[u8]],
    value_type: &[u8],
    function_name: &[u8],
) {
    input.push('H');
    input_list(input, words);
    input_bytes(input, value_type);
    input_bytes(input, function_name);
    input.push('\n');

    let mut params = HashParams {
        salt_table: vec![7],
        dest_table: vec![b"previous".to_vec()],
    };
    let result = minimal_perfect_hash(words, &mut params);
    write!(expected, "{} ", result as i32).unwrap();
    for salt in &params.salt_table {
        write!(expected, "{salt},").unwrap();
    }
    expected.push('|');
    for word in &params.dest_table {
        write!(expected, "{},", hex(word)).unwrap();
    }
    expected.push('|');
    if result == HashFindResult::Success {
        let values: Vec<_> = params
            .dest_table
            .iter()
            .map(|word| [b"Tag::".as_slice(), word].concat())
            .collect();
        expected.push_str(&hex(&perfect_hash_to_embeddable_cpp(
            &params,
            value_type,
            function_name,
            &values,
        )));
    }
    expected.push('\n');
}

fn case_read(input: &mut String, expected: &mut String, encoding: Option<Encoding>, bytes: &[u8]) {
    write!(input, "R {}", encoding.map_or(-1, |code| code as i32)).unwrap();
    input_bytes(input, bytes);
    input.push('\n');
    let mut reader = StreamReader::new(bytes, encoding).unwrap();
    let started_at_end = reader.is_end();
    let peek = reader.peek();
    let output = reader.read_to_end();
    writeln!(
        expected,
        "{} {peek} {} {}",
        u8::from(started_at_end),
        hex(&output),
        u8::from(reader.is_end())
    )
    .unwrap();
}

fn case_write(
    input: &mut String,
    expected: &mut String,
    encoding: Encoding,
    words: &[&[u8]],
    numeric: bool,
) {
    write!(input, "W {} {}", encoding as i32, u8::from(numeric)).unwrap();
    input_list(input, words);
    input.push('\n');
    let mut writer = StreamWriter::new(Vec::new(), encoding).unwrap();
    for word in words {
        writer.write_slice(word).unwrap();
    }
    if numeric {
        writer.write_i32(i32::MIN).unwrap();
        writer.write_newline().unwrap();
        writer.write_f32(0.123456789).unwrap();
        writer.write_c_string(b",\0ignored").unwrap();
        writer.write_f64(1.234567890123).unwrap();
    }
    writeln!(expected, "{}", hex(&writer.release_stream().unwrap())).unwrap();
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "rslang-perfect-hash-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires the native perfect hash and text stream probe built by GitHub Actions"]
fn matches_pinned_text_streams_and_perfect_hash() {
    let executable = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let mut input = String::new();
    let mut expected = String::new();
    let candidates: &[&[&[u8]]] = &[
        &[],
        &[b"only"],
        &[b"a", b"c"],
        &[b"same", b"same"],
        &[b"same\0one", b"same\0two"],
        &[b"", b"a"],
        &[b"\xff", b"a", b"\x89"],
        &[b"Ceil", b"FMix", b"Floor", b"Convert", b"OpTypeMatrix"],
        &[
            b"first",
            b"last",
            b"middle",
            b"a very long word",
            b"\x01",
            b"\x99",
        ],
        &[
            b"0", b"1", b"2", b"3", b"4", b"5", b"6", b"7", b"8", b"9", b"10", b"11", b"12", b"13",
            b"14", b"15", b"16", b"17", b"18", b"19",
        ],
    ];
    for &words in candidates {
        case_hash(
            &mut input,
            &mut expected,
            words,
            b"Op\0Ignored",
            b"lookupOp",
        );
    }

    let utf16: Vec<u8> = [0xfeff_u16, 0x41, 0x0d, 0x0a, 0xd83d, 0xde00, 0x42]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    let utf16_be: Vec<u8> = [0xfffe_u16, 0x4100, 0x0d00, 0x4200]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    let utf32: Vec<u8> = [0x41_u32, 0x0d, 0x0a, 0x1f600, 0x42]
        .into_iter()
        .flat_map(u32::to_ne_bytes)
        .collect();
    let mut cross_buffer = vec![b'z'; 4095];
    cross_buffer.extend_from_slice("🦋\rnext".as_bytes());
    for (encoding, bytes) in [
        (None, b"".as_slice()),
        (None, b"a\r\n\rb\n"),
        (None, b"\xef\xbb\xbfutf8"),
        (None, utf16.as_slice()),
        (None, utf16_be.as_slice()),
        (Some(Encoding::Utf16), utf16.as_slice()),
        (Some(Encoding::Utf8), b"ab\xffc\xc3x\xe2\x82"),
        (Some(Encoding::Utf32), utf32.as_slice()),
        (None, cross_buffer.as_slice()),
    ] {
        case_read(&mut input, &mut expected, encoding, bytes);
    }

    for encoding in [
        Encoding::Utf8,
        Encoding::Utf16,
        Encoding::Utf16Reversed,
        Encoding::Utf32,
    ] {
        case_write(
            &mut input,
            &mut expected,
            encoding,
            &[b"\n", b"\r", b"\nA\rB\r\n", "🌿\n".as_bytes()],
            true,
        );
        case_write(&mut input, &mut expected, encoding, &[], false);
    }

    let temp = TempDir::new();
    let mut outputs = Vec::new();
    for (index, (words, preserve_bom)) in [
        (candidates[0], false),
        (candidates[2], false),
        (candidates[3], false),
        (candidates[7], false),
        (candidates[7], true),
    ]
    .into_iter()
    .enumerate()
    {
        let native_path = temp.0.join(format!("native-{index}.cpp"));
        let rust_path = temp.0.join(format!("rust-{index}.cpp"));
        input.push('C');
        input_bytes(&mut input, native_path.to_str().unwrap().as_bytes());
        input_bytes(&mut input, b"Op");
        input_bytes(&mut input, b"Op::");
        input_bytes(&mut input, b"op.h");
        input_list(&mut input, words);
        input.push('\n');

        let mut sink = DiagnosticSink::default();
        sink.set_flags(0);
        let result = write_perfect_hash_lookup_cpp_file(
            &rust_path, words, b"Op", b"Op::", b"op.h", &mut sink,
        );
        if preserve_bom {
            assert!(result.is_ok());
            let mut original = b"\xef\xbb\xbf".to_vec();
            original.extend(fs::read(&rust_path).unwrap());
            fs::write(&native_path, &original).unwrap();
            fs::write(&rust_path, &original).unwrap();
            write_perfect_hash_lookup_cpp_file(
                &rust_path, words, b"Op", b"Op::", b"op.h", &mut sink,
            )
            .unwrap();
            assert_eq!(fs::read(&rust_path).unwrap(), original);
        }
        writeln!(
            expected,
            "{} {} {}",
            u8::from(result.is_ok()),
            sink.error_count(),
            hex(sink.output())
        )
        .unwrap();
        outputs.push((native_path, rust_path, preserve_bom));
    }

    let mut child = Command::new(executable)
        .arg("perfect-hash")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "native probe failed: {}",
        output.status
    );
    writer.join().unwrap().unwrap();
    let native = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<_> = native.lines().collect();
    let expected: Vec<_> = expected.lines().collect();
    assert_eq!(rows.len(), expected.len());
    for (index, (native, rust)) in rows.into_iter().zip(expected).enumerate() {
        assert_eq!(native, rust, "perfect hash or text I/O row {}", index + 1);
    }
    for (native, rust, preserve_bom) in outputs {
        let native = fs::read(native).ok();
        if preserve_bom {
            assert!(native.as_ref().unwrap().starts_with(b"\xef\xbb\xbf"));
        }
        assert_eq!(native, fs::read(rust).ok());
    }
}

#[test]
fn closing_a_text_writer_flushes_a_borrowed_stream() {
    let mut buffered = BufWriter::new(Vec::new());
    {
        let mut writer = StreamWriter::new(&mut buffered, Encoding::Utf8).unwrap();
        writer.write_slice(b"buffered text").unwrap();
        writer.close();
    }
    assert!(buffered.buffer().is_empty());
    assert_eq!(buffered.get_ref(), b"buffered text");
}
