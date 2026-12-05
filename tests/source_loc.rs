// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// The two source-file regression tests are ported from tools/slang-unit-test/
// unit-test-source-file-{bom,set-contents}.cpp at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{env, fmt::Write, process::Command, sync::Arc};

use rslang::source_loc::{
    PathInfo, SourceFileRef, SourceLoc, SourceLocType, SourceManager, SourceMapKind,
};
use rslang::source_map::{Entry, SourceMap};
use sha1::{Digest, Sha1};

#[test]
fn source_file_bom_content_size() {
    let manager = SourceManager::default();
    for (raw, bom) in [
        (&b"\xEF\xBB\xBFint x = 42;\nfloat y = 1.0;\n"[..], 3),
        (&b"\xFF\xFEi\0n\0t\0 \0a\0;\0\n\0"[..], 2),
    ] {
        let file = manager.create_source_file_with_blob(PathInfo::default(), Arc::from(raw));
        let file = file.read().unwrap();
        assert_eq!(file.content_size(), file.content().len());
        assert!(file.content_size() < raw.len());
        assert!(raw.len() - file.content_size() >= bom);
        let last_char_offset = (file.content().len() - 2) as u32;
        let line = file.line_index_from_offset(last_char_offset);
        assert!(file.column_index(line, last_char_offset, -1) >= 0);
    }
}

#[test]
fn source_file_set_contents_resets_caches() {
    let manager = SourceManager::default();
    let content = b"abc\ndef";
    let digest: [u8; 20] = Sha1::digest(content).into();
    let file = manager.create_source_file_with_size(PathInfo::default(), content.len());
    let mut file = file.write().unwrap();
    assert_ne!(file.digest(), digest);
    file.set_contents(Arc::from(&content[..]));
    assert_eq!(file.digest(), digest);

    let first = b"ab\ncd\ne";
    let second = b"abcde\nf";
    let file = manager.create_source_file_with_string(PathInfo::default(), first);
    let mut file = file.write().unwrap();
    assert_eq!(file.digest().as_slice(), Sha1::digest(first).as_slice());
    assert_eq!(file.line_break_offsets().len(), 3);
    assert_eq!(file.line_index_from_offset(4), 1);
    file.set_contents(Arc::from(&second[..]));
    assert_eq!(file.digest().as_slice(), Sha1::digest(second).as_slice());
    assert_eq!(file.line_break_offsets(), &[0, 6]);
    assert_eq!(file.line_index_from_offset(4), 0);
    assert_eq!(file.line_index_from_offset(6), 1);
}

fn add_hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn attach_map(
    file: &SourceFileRef,
    target: &[u8],
    line: isize,
    column: isize,
    kind: SourceMapKind,
) {
    let mut map = SourceMap::default();
    let index = map.source_file_index(target);
    map.add_entry(Entry {
        source_file_index: index as isize,
        source_line: line,
        source_column: column,
        ..Entry::default()
    });
    file.write()
        .unwrap()
        .set_source_map(Some(Arc::new(map)), kind);
}

#[test]
#[ignore = "requires the native Slang source-location probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let upstream = Command::new(probe)
        .arg("source-loc")
        .output()
        .expect("run the Slang source-location probe");
    assert!(
        upstream.status.success(),
        "{}",
        String::from_utf8_lossy(&upstream.stderr)
    );

    let mut output = String::new();
    let root = SourceManager::default();
    let path = PathInfo::normal(b"input.slang".to_vec(), b"input-id".to_vec());
    let raw = &b"\xef\xbb\xbfa\t\xe2\x82\xac\r\nb\n\rc\r"[..];
    let file = root.create_source_file_with_blob(path.clone(), Arc::from(raw));
    root.add_source_file(path.unique_identity, Arc::clone(&file));
    {
        let file = file.read().unwrap();
        add_hex(&mut output, file.content());
        writeln!(output, "\t{}", file.content_size()).unwrap();
        add_hex(&mut output, &file.digest());
        writeln!(output).unwrap();
        for offset in 0..=file.content_size() as u32 {
            let line = file.line_index_from_offset(offset);
            let range = file.offset_range_at_line(line);
            writeln!(
                output,
                "{offset}\t{line}\t{}\t{}\t{}\t{}\t{}",
                range.start,
                range.end,
                file.column_offset(line, offset),
                file.column_index(line, offset, -1),
                file.column_index(line, offset, 4)
            )
            .unwrap();
        }
    }

    let view_path = PathInfo::found(b"include/input.slang".to_vec());
    let view = root.create_source_view(Arc::clone(&file), Some(&view_path), SourceLoc::default());
    let start = {
        let mut view = view.write().unwrap();
        let start = view.range().begin;
        view.add_line_directive(start.offset(1), b"directive.slang", 91);
        view.add_default_line_directive(start.offset(9));
        view.set_absolute_location_base(10);
        view.add_absolute_segment(start.offset(7), 80);
        start
    };
    for kind in [SourceLocType::Actual, SourceLocType::Nominal] {
        for offset in [0, 1, 7, 8, 9, 12] {
            let loc = start.offset(offset);
            let human = view.read().unwrap().humane_loc(loc, kind);
            write!(output, "{offset}\t{}\t{}\t", human.line, human.column).unwrap();
            add_hex(&mut output, human.path.name());
            writeln!(output, "\t{}", root.absolute_location(loc)).unwrap();
        }
    }

    let child = SourceManager::new(Some(root.clone()), None);
    let child_file =
        child.create_source_file_with_string(PathInfo::found(b"child.slang".to_vec()), b"foo\n");
    let child_view = child.create_source_view(child_file, None, start.offset(1));
    let range = child_view.read().unwrap().range();
    let initiating_loc = child_view.read().unwrap().initiating_loc().raw();
    let points_to_eof = file.read().unwrap().content_address_range().end;
    writeln!(
        output,
        "{}\t{}\t{initiating_loc}\t{}\t{}\t{}\t{}",
        range.begin.raw(),
        range.end.raw(),
        u8::from(child.find_source_view(start).is_none()),
        u8::from(Arc::ptr_eq(
            &child.find_source_view_recursively(start).unwrap(),
            &view
        )),
        u8::from(Arc::ptr_eq(
            &child
                .find_source_file_by_content_recursively(points_to_eof)
                .unwrap(),
            &file
        )),
        u8::from(Arc::ptr_eq(
            &child.find_source_file_recursively(b"input-id").unwrap(),
            &file
        )),
    )
    .unwrap();
    let mid = root.create_source_file_with_string(PathInfo::found(b"mid.slang".to_vec()), b"text");
    let final_file =
        root.create_source_file_with_string(PathInfo::found(b"final.slang".to_vec()), b"text");
    attach_map(&file, b"mid.slang", 0, 2, SourceMapKind::Obfuscated);
    attach_map(&mid, b"final.slang", 12, 8, SourceMapKind::Normal);
    attach_map(&final_file, b"discarded.slang", 0, 0, SourceMapKind::Normal);
    for kind in [
        SourceLocType::Actual,
        SourceLocType::Nominal,
        SourceLocType::Emit,
    ] {
        let location = view.read().unwrap().humane_loc(start.offset(1), kind);
        add_hex(&mut output, location.path.name());
        writeln!(output, "\t{}\t{}", location.line, location.column).unwrap();
    }
    child.reset();
    writeln!(
        output,
        "{}\t{}",
        child.next_range_start().raw(),
        u8::from(child.find_source_file_by_path(b"child.slang").is_none())
    )
    .unwrap();
    let manager = SourceManager::default();
    let ordinary = manager.create_source_file_with_string(PathInfo::default(), b"");
    let bom_only = manager.create_source_file_with_string(PathInfo::default(), b"\xef\xbb\xbf");
    let address = bom_only.read().unwrap().content_address_range().start;
    assert!(address.is_null());
    let empty_blob = manager.find_source_file_by_content(address).unwrap();
    writeln!(
        output,
        "{}\t{}\t{}\t{}",
        ordinary.read().unwrap().line_break_offsets().len(),
        u8::from(bom_only.read().unwrap().has_content()),
        bom_only.read().unwrap().line_break_offsets().len(),
        u8::from(Arc::ptr_eq(&empty_blob, &bom_only))
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(upstream.stdout).unwrap());
}
