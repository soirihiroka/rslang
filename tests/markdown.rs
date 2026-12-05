use std::{
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::Write as _,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

use rslang::markdown::{
    extract_slang_code_blocks, has_literate_file_extension, maybe_strip_literate_file_extension,
};

fn hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn extracted(source: &[u8]) -> String {
    let mut output = String::new();
    for block in extract_slang_code_blocks(source) {
        write!(output, "{}:{}:", block.start_line, block.start_column).unwrap();
        hex(&mut output, &block.content);
        output.push(',');
    }
    output.push('\n');
    output
}

fn assert_native_match(expected: &str, result: Output, case: impl std::fmt::Display) {
    assert!(
        result.status.success(),
        "{case}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(expected.as_bytes(), result.stdout, "{case}");
}

fn markdown_probe() -> OsString {
    std::env::var_os("SLANG_MARKDOWN_PROBE").unwrap()
}

#[test]
#[ignore = "requires the pinned Slang Markdown extractor built by GitHub Actions"]
fn matches_pinned_markdown_code_blocks() {
    let probe = markdown_probe();
    let mut paths = String::new();
    for path in [
        b"".as_slice(),
        b".md",
        b"page.md",
        b"fixture.slang.md",
        b"fixture.slang.MD",
        b"dir.md/page",
        b"dir.md/page.md",
        b"dir\\p.slang.md",
        b"file\xff.md",
    ] {
        write!(paths, "{}:", u8::from(has_literate_file_extension(path))).unwrap();
        hex(&mut paths, maybe_strip_literate_file_extension(path));
        paths.push('\n');
    }
    assert_native_match(&paths, Command::new(&probe).output().unwrap(), "extensions");
    let long_fence = [
        b"`".repeat(256),
        b"slang\nfirst\n".to_vec(),
        b"`".repeat(255),
        b"\nsecond\n".to_vec(),
    ]
    .concat();
    for (index, input) in [
        b"".as_slice(),
        b"text\n\n```slang\nmodule M;\n```\n",
        b"~~~\nalpha\n~~~\n",
        b"```Slang\nignored\n```\n```slang lang=foo\nignored\n```\n```slang   \naccepted\n```\n",
        b"  ````slang\n  a\n     b\n    \n\n  ````\n",
        b"[p]: blah\n\n    alpha\n    beta\n\n\ttrail",
        b"- hello\n\n  ```slang\n  ignored\n  ```\n\n> ```\n> ignored\n> ```\n\n```\nvisible\n```",
        b"line\r\n\r\n~~~slang\r\ncode\rline\r\n~~~\r\n~~~\r\n\r\n~~~\r\n",
        b"a\n\n```\nend no newline",
        b"a\n\n```",
        b"```sl&#97;ng\naccepted\n```\n```s\\lang\nignored\n```",
        b"~~~slang\t \rbytes \xff \xf3\xb0\x80\x80 \x80\n~~~",
        b"\n```\na\0b\n```\n",
        b"<pre>\n```\nignored\n```\n</pre>\n\n```\nvisible\n```",
        b"```sl&#00000097;ng\naccepted\n```\n```sl&#000000097;ng\nignored\n```",
        b"```sl&#x00000061;ng\naccepted\n```\n```sl&#x000000061;ng\nignored\n```",
        &long_fence,
    ]
    .into_iter()
    .enumerate()
    {
        let mut native = Command::new(&probe)
            .arg("--stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        native.stdin.take().unwrap().write_all(input).unwrap();
        assert_native_match(
            &extracted(input),
            native.wait_with_output().unwrap(),
            index + 1,
        );
    }
}

#[test]
#[ignore = "requires the Slang checkout and Markdown extractor built by GitHub Actions"]
fn matches_pinned_literate_source_positions_and_bytes() {
    let root = PathBuf::from(std::env::var_os("SLANG_TEST_ROOT").unwrap()).join("literate");
    let mut inputs = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .collect::<Vec<_>>();
    inputs.sort();
    assert!(!inputs.is_empty());
    let mut output = String::new();
    for input in &inputs {
        output.push_str(&extracted(&fs::read(input).unwrap()));
    }
    assert_native_match(
        &output,
        Command::new(markdown_probe())
            .args(&inputs)
            .output()
            .unwrap(),
        "literate fixtures",
    );
}
