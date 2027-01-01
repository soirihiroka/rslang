use std::{
    env,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
    thread,
};

use rslang::{
    semantic_version::{MatchKind, MatchSemanticVersion, SemanticVersion},
    uint_set::UIntSet,
};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::new();
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    if out.is_empty() {
        out.push('-');
    }
    out
}

fn print_version(out: &mut String, version: SemanticVersion) {
    writeln!(
        out,
        "{}\t{}\t{}\t{version}",
        version.raw_value(),
        version.hash_code(),
        u8::from(version.is_set()),
    )
    .unwrap();
}

fn print_set(out: &mut String, set: &UIntSet) {
    write!(
        out,
        "{}\t{}\t{}\t{}\t{}\tbits",
        set.bit_count(),
        set.hash_code(),
        set.count_elements(),
        set.first_missing(),
        u8::from(set.is_empty()),
    )
    .unwrap();
    for word in set.blocks() {
        write!(out, "\t{word}").unwrap();
    }
    out.push_str("\tvalues");
    for value in set.elements() {
        write!(out, "\t{value}").unwrap();
    }
    out.push_str("\titer");
    for value in set {
        write!(out, "\t{value}").unwrap();
    }
    out.push('\n');
}

fn make_set(words: &[u64]) -> UIntSet {
    let mut set = UIntSet::default();
    for (index, &block) in words.iter().enumerate() {
        set.add_raw_element(block, index);
    }
    set
}

fn print_set_case(out: &mut String, mut first: UIntSet, second: UIntSet) {
    writeln!(
        out,
        "{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(first == second),
        u8::from(first.contains_set(&second)),
        u8::from(second.contains_set(&first)),
        u8::from(first.has_intersection(&second)),
        u8::from(first.contains(31)),
        u8::from(first.contains(190)),
    )
    .unwrap();
    print_set(out, &first);
    print_set(out, &second);
    let mut result = UIntSet::default();
    result.calc_union(&first, &second);
    print_set(out, &result);
    result.calc_intersection(&first, &second);
    print_set(out, &result);
    result.calc_subtract(&first, &second);
    print_set(out, &result);

    result.clone_from(&first);
    result.union_with(&second);
    print_set(out, &result);
    result.clone_from(&first);
    result.intersect_with(&second);
    print_set(out, &result);
    result.clone_from(&first);
    result.subtract_with(&second);
    print_set(out, &result);

    result.swap_with(&mut first);
    first.add(result.bit_count() + 3);
    first.remove(31);
    first.remove(first.bit_count() + 20);
    print_set(out, &first);
    first.resize(63);
    print_set(out, &first);
    first.set_all();
    first.add_range([3, 64, 199]);
    print_set(out, &first);
    first.resize_and_unset_all(130);
    print_set(out, &first);
    first.clear_and_deallocate();
    print_set(out, &first);
    first.add(300);
    first.resize(usize::MAX);
    print_set(out, &first);
}

#[test]
#[ignore = "requires the pinned native probe built by GitHub Actions"]
fn matches_pinned_version_and_set_operations() {
    use MatchKind::*;
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("native probe");
    let mut input = String::new();
    let mut expected = String::new();
    let mut contexts = Vec::new();

    let versions: &[&[u8]] = &[
        b"",
        b"0",
        b"-0",
        b"+0",
        b"--0",
        b"0x-0",
        b"0X+0",
        b"+0x9",
        b"-0x0",
        b"1",
        b"1.2",
        b"1.2.3",
        b"1.",
        b"1.2.",
        b"1.2.3.",
        b"1..",
        b".1",
        b"1.2.3.4",
        b"1-2-3",
        b"1:2:3",
        b"1\0",
        b"1\0x",
        b"0x0.012.0Xf",
        b"00.00.000",
        b" 1",
        b"2 ",
        b"+1.2.3",
        b"65535.65535.2147483647",
        b"65536.1",
        b"0.65536.0",
        b"1.0.2147483648",
        b"-1",
        b"1.-2.3",
        b"1.2.-3",
        b"1.x.3",
        b"\xff",
        b"0x10000.1",
        b"1.1.0x80000000",
        b"1640193483094021187102938",
    ];
    for separator in [b'.', b'-', b':', 0] {
        for bytes in versions {
            let context = format!("parse {bytes:?} with separator {separator}");
            writeln!(input, "p {separator} {}", hex(bytes)).unwrap();
            let mut version = SemanticVersion::new(4, 3, 2);
            let parsed = SemanticVersion::parse_with_separator(bytes, separator, &mut version);
            write!(expected, "{}\t", u8::from(parsed.is_ok())).unwrap();
            print_version(&mut expected, version);
            contexts.push(context);
        }
    }

    let candidates = [
        SemanticVersion::new(3, 1, 0),
        SemanticVersion::new(1, 2, 9),
        SemanticVersion::new(2, 3, 8),
        SemanticVersion::new(2, 3, 1),
        SemanticVersion::new(0, 3, 1),
        SemanticVersion::new(2, 0, 4),
        SemanticVersion::new(2, 5, 7),
        SemanticVersion::new(2, 3, 1),
    ];
    for kind in [Unknown, Past, Future, Major, MajorMinor, MajorMinorPatch] {
        for (major, minor, patch) in [
            (0, 0, 0),
            (0, 3, 1),
            (1, 0, 0),
            (1, 2, 9),
            (2, 3, 1),
            (2, 3, 2),
            (2, 3, 9),
            (3, 1, 1),
            (4, 0, 0),
            (4, 65535, 0),
            (65535, 65535, 2147483647),
        ] {
            let version = SemanticVersion::new(major, minor, patch);
            for alternatives in [&candidates[..0], &candidates[..1], &candidates[..]] {
                write!(
                    input,
                    "m {} {} {}",
                    kind as i32,
                    version.raw_value(),
                    alternatives.len()
                )
                .unwrap();
                for choice in alternatives {
                    write!(input, " {}", choice.raw_value()).unwrap();
                }
                input.push('\n');
                let query = MatchSemanticVersion::new(kind, version);
                writeln!(
                    expected,
                    "{query}\t{}\t{}",
                    u8::from(query.has_version()),
                    u8::from(query.has_complete_version()),
                )
                .unwrap();
                print_version(&mut expected, SemanticVersion::earliest(alternatives));
                print_version(&mut expected, SemanticVersion::latest(alternatives));
                print_version(&mut expected, query.find_any_best(alternatives));
                expected.push_str("compat");
                for &candidate in alternatives {
                    write!(
                        expected,
                        "\t{}\t{}",
                        u8::from(version.is_backwards_compatible_with(candidate)),
                        u8::from(candidate.is_backwards_compatible_with(version))
                    )
                    .unwrap();
                }
                expected.push('\n');
                let context = format!("match {kind:?} {version} against {alternatives:?}");
                contexts.extend(std::iter::repeat_n(context, 5));
            }
        }
    }

    let sets: &[&[u64]] = &[
        &[],
        &[0],
        &[0, 0, 0],
        &[1],
        &[1, 0],
        &[1, 0, 1 << 62],
        &[1 << 31],
        &[1 << 63, 0],
        &[u64::MAX],
        &[u64::MAX, u64::MAX],
        &[u64::MAX, u64::MAX ^ (1 << 35)],
        &[0, 7, 0],
        &[0, 0, 0xaaaaaaaaaaaaaaaa],
        &[0xffff_ffff_0000_0010, 0, 0x8421],
    ];
    for first in sets {
        for second in sets {
            input.push('s');
            for words in [first, second] {
                write!(input, " {}", words.len()).unwrap();
                for word in *words {
                    write!(input, " {word}").unwrap();
                }
            }
            input.push('\n');
            print_set_case(&mut expected, make_set(first), make_set(second));
            let context = format!("set operations on {first:x?} and {second:x?}");
            contexts.extend(std::iter::repeat_n(context, 15));
        }
    }

    let mut upstream = Command::new(probe)
        .arg("core-values")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = upstream.stdin.take().unwrap();
    let feed = thread::spawn(move || stdin.write_all(input.as_bytes()));
    let result = upstream.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "native probe {}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    feed.join().unwrap().unwrap();
    let native = String::from_utf8(result.stdout).unwrap();
    assert_eq!(native.lines().count(), expected.lines().count());
    assert_eq!(expected.lines().count(), contexts.len());
    for ((rust, native), context) in expected.lines().zip(native.lines()).zip(contexts) {
        assert_eq!(rust, native, "{context}");
    }
}

#[test]
fn matching_picks_the_highest_in_range_or_the_next_newer_version() {
    let versions = [
        SemanticVersion::new(1, 10, 0),
        SemanticVersion::new(1, 2, 3),
        SemanticVersion::new(1, 2, 8),
        SemanticVersion::new(2, 1, 0),
    ];
    let mut query = MatchSemanticVersion::default();
    query.set_major_minor(1, 2);
    assert_eq!(query.find_any_best(&versions), versions[2]);
    query.set_complete(1, 2, 10);
    assert_eq!(query.find_any_best(&versions), versions[0]);
    query.set_major(3);
    assert_eq!(query.find_any_best(&versions), versions[3]);
}

#[test]
fn set_retains_storage_shape_during_intersection_and_equality() {
    let mut allocated = UIntSet::new(130);
    assert_ne!(allocated, UIntSet::default());
    assert_eq!(allocated, UIntSet::new(1));
    allocated.set_all();
    assert_eq!(allocated.first_missing(), 192);
    allocated.intersect_with(&make_set(&[1, 0, 1 << 63]));
    assert_eq!(allocated.elements(), [0, 191]);
    allocated.intersect_with(&make_set(&[1]));
    assert_eq!(allocated.bit_count(), 192);
    assert_eq!(allocated.elements(), [0]);
    allocated.resize(usize::MAX);
    assert_eq!(allocated, UIntSet::default());
    assert_eq!(UIntSet::new(usize::MAX), UIntSet::default());
}

fn text_utility_output() -> Vec<u8> {
    use rslang::{pretty_writer::PrettyWriter, string_slice_index_map::StringSliceIndexMap};

    let mut out = Vec::new();
    let mut map = StringSliceIndexMap::new();
    let mut key = *b"k\0z";
    for value in [
        map.get_value(&key),
        map.add(&key, 42) as isize,
        map.find_or_add(b"", -7) as isize,
        map.find_or_add(&key, 13) as isize,
        map.get_value(&key),
        map.add(&key, 17) as isize,
        map.add(b"k", -1) as isize,
    ] {
        writeln!(out, "{value}").unwrap();
    }
    key[0] = b'x';
    *map.value_at_mut(1) += 8;
    let copy = map.clone();
    map.clear();
    writeln!(out, "{}", map.len()).unwrap();
    writeln!(out, "{}", map.add(b"new", 2)).unwrap();
    for i in 0..copy.len() {
        let (name, value) = copy.get_at(i);
        let terminated = copy.terminated_key_at(i);
        assert_eq!(copy.key_at(i), &terminated[..terminated.len() - 1]);
        out.extend_from_slice(terminated);
        writeln!(out, "{value} {}", copy.get_value(name)).unwrap();
    }

    let mut writer = PrettyWriter::default();
    writer.indent();
    writer.write(b"");
    writer.write(b"\n\nabc\r");
    writer.write(b"\n\rX\n\n");
    writer.write_raw(&key);
    writer.write_raw_char(b':');
    writer.write_raw_char(0x141);
    writer.write_raw_char(-1);
    for i in 0..16 {
        writer.write_hex_char(i);
    }
    writer.write_escaped_string(&key);
    writer.write_escaped_string(b"\"\n\\\t");
    writer.write_raw(b"\n");
    writer.write(b"after raw\n");
    writer.write_integer(-42i32);
    writer.write(b",");
    writer.write_integer(4_000_000_000u32);
    writer.write(b"\n");
    writer.write_integer(i64::MIN);
    writer.write(b",");
    writer.write_integer(u64::MAX);
    writer.write(b"\n");
    writer.write_float(-0.0);
    writer.write(b",");
    writer.write_float(1.0 / 3.0);
    writer.write(b"\n");
    writer.adjust();
    writer.adjust();
    writer.maybe_comma();
    {
        let mut outer = writer.track_commas();
        outer.maybe_comma();
        outer.write(b"[\n");
        outer.indent();
        {
            let mut inner = outer.track_commas();
            inner.maybe_comma();
            inner.write(b"one");
            inner.maybe_comma();
            inner.write(b"two\n");
        }
        outer.dedent();
        outer.write(b"]");
        outer.maybe_comma();
        outer.write(b"end");
    }
    writer.maybe_comma();
    writer.dedent();
    writer.write(&key);
    out.extend_from_slice(&writer.builder);
    writeln!(out, "{} {}", u8::from(writer.start_of_line), writer.indent).unwrap();
    out
}

#[test]
fn nested_lists_restore_their_parent_and_keep_raw_bytes() {
    let output = text_utility_output();
    assert!(output.starts_with(b"-1\n0\n1\n0\n42\n0\n2\n0\n0\nk\0z\x0017 17\n\x001 1\nk\0-1 -1\n"));
    assert!(output.ends_with(b"    [\n        one,\n        two\n    ],\n    end,\nx\0z0 0\n"));
}

#[test]
#[ignore = "requires the pinned native probe built by GitHub Actions"]
fn text_utilities_match_slang() {
    let result = Command::new(env::var_os("SLANG_LEXER_PROBE").expect("native probe"))
        .arg("text-utilities")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(text_utility_output(), result.stdout);
}
