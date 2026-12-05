use std::{env, fmt::Write, process::Command};

use rslang::{
    source_map::{Entry, SourceMap},
    string_slice_pool::Handle,
};

#[test]
fn nonreserved_remap_is_not_read() {
    let mut left = SourceMap::default();
    left.source_file_index(b"left.slang");
    let mut right = SourceMap::default();
    right.source_file_index(b"right.slang");
    assert!(!left.equals(&right));
}

#[test]
#[ignore = "requires the native Slang parity probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_FOUNDATIONS").expect("set SLANG_LEXER_FOUNDATIONS");
    let native = Command::new(probe)
        .arg("source-map")
        .output()
        .expect("run the Slang probe");
    assert!(
        native.status.success(),
        "Slang probe exited with {}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );

    let mut output = String::new();
    let mut map = SourceMap::default();
    let alpha = b"alpha.slang";
    let beta = b"beta.slang";
    let alpha_index = map.source_file_index(alpha) as isize;
    let beta_name_index = map.name_index(beta) as isize;
    let beta_source_index = map.source_file_index(beta) as isize;
    let alpha_name_index = map.name_index(alpha) as isize;
    writeln!(
        output,
        "indices\t{alpha_index}\t{beta_name_index}\t{beta_source_index}\t{alpha_name_index}\t{}\t{}",
        map.source_file_index(alpha),
        map.name_index(beta)
    )
    .unwrap();
    write!(output, "file\t").unwrap();
    for byte in map.source_file_name(beta_source_index as usize).unwrap() {
        write!(output, "{byte:02x}").unwrap();
    }
    writeln!(output).unwrap();

    for (index, (column, file, line, source_column, name)) in [
        (8, alpha_index, 1, 2, beta_name_index),
        (2, beta_source_index, 3, 4, alpha_name_index),
        (8, beta_source_index, 5, 6, alpha_name_index),
        (8, alpha_index, 7, 8, beta_name_index),
    ]
    .into_iter()
    .enumerate()
    {
        if index == 3 {
            map.advance_to_line(2);
            map.advance_to_line(2);
        }
        map.add_entry(Entry {
            generated_column: column,
            source_file_index: file,
            source_line: line,
            source_column,
            name_index: name,
        });
    }
    writeln!(
        output,
        "lines\t{}\t{}\t{}\t{}",
        map.generated_line_count(),
        map.entries_for_line(0).len(),
        map.entries_for_line(1).len(),
        map.entries_for_line(2).len()
    )
    .unwrap();
    let lookup = |map: &SourceMap, line, column| {
        map.find_entry(line, column)
            .map_or(-1, |index| index as isize)
    };
    for line in 0..map.generated_line_count() {
        for column in [8 - i32::MAX as isize, -1, 2, 5, 8, isize::MAX] {
            writeln!(
                output,
                "lookup\t{line}\t{column}\t{}",
                lookup(&map, line, column)
            )
            .unwrap();
        }
    }
    let entry = map.entry(1);
    writeln!(
        output,
        "entry\t{}\t{}\t{}\t{}\t{}",
        entry.generated_column,
        entry.source_file_index,
        entry.source_line,
        entry.source_column,
        entry.name_index
    )
    .unwrap();

    let mut changed = map.clone();
    writeln!(output, "clone\t{}", map.equals(&changed)).unwrap();
    changed.line_entries.swap(0, 1);
    writeln!(output, "entry order\t{}", map.equals(&changed)).unwrap();
    changed.clone_from(&map);
    changed.file = b"out".to_vec();
    map.file = b"out\0x".to_vec();
    writeln!(output, "file metadata\t{}", map.equals(&changed)).unwrap();
    changed.source_root = b"root".to_vec();
    writeln!(output, "root metadata\t{}", map.equals(&changed)).unwrap();
    map.swap_with(&mut changed);
    changed.clear();
    writeln!(
        output,
        "swapped and cleared\t{}\t{}\t{}",
        map.generated_line_count(),
        changed.generated_line_count(),
        lookup(&changed, 0, 0)
    )
    .unwrap();

    let mut empty_name = SourceMap::default();
    empty_name.source_file_index(b"");
    let mut other_name = SourceMap::default();
    other_name.source_file_index(alpha);
    for candidate in [&mut empty_name, &mut other_name] {
        candidate.sources.push(Handle::NULL);
        candidate.names.extend([Handle::EMPTY, Handle::NULL]);
    }
    writeln!(
        output,
        "different pools\t{}",
        empty_name.equals(&other_name)
    )
    .unwrap();
    let entry = Entry {
        generated_column: 5,
        source_file_index: 1,
        source_line: 2,
        source_column: 3,
        name_index: 1,
    };
    empty_name.add_entry(entry);
    other_name.add_entry(entry);
    writeln!(
        output,
        "different pools with entries\t{}",
        empty_name.equals(&other_name)
    )
    .unwrap();
    other_name.line_entries[0].name_index = 0;
    writeln!(
        output,
        "different mapped entry\t{}",
        empty_name.equals(&other_name)
    )
    .unwrap();

    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}
