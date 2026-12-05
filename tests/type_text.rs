use std::{env, fmt::Write, process::Command};

use rslang::{
    name_value::{self, NameEntry, NameKind, NameValue, NamesDescriptionValue, NamesValue},
    type_text_util as types,
};

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn append_hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn append_name_value_cases<'a>(out: &mut String, label: &str, options: &[impl NameEntry<'a>]) {
    for query in ["", "alpha", "alt", "comma,inside", "end", "missing"] {
        let value = name_value::find_value(options, query.as_bytes(), -91);
        writeln!(out, "{label}\tvalue\t{query}\t{value}").unwrap();
    }
    for value in [1, 2, 3, 4, 5, -7] {
        write!(out, "{label}\tname\t{value}\t").unwrap();
        append_hex(out, name_value::find_name(options, value, b"default"));
        out.push('\n');
    }
    for kind in [NameKind::First, NameKind::All] {
        let mut appended = vec![&b"prior"[..]];
        name_value::append_names(kind, options, &mut appended);
        for names in [appended, name_value::get_names(kind, options)] {
            write!(out, "{label}\tnames").unwrap();
            for name in names {
                out.push('\t');
                append_hex(out, name);
            }
            out.push('\n');
        }
    }
}

#[test]
#[ignore = "requires the pinned Slang native type-text probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let upstream = Command::new(probe).arg("type-text").output().unwrap();
    assert!(
        upstream.status.success(),
        "{}",
        String::from_utf8_lossy(&upstream.stderr)
    );

    let mut out = String::new();
    for info in types::compile_target_infos() {
        writeln!(
            out,
            "target\t{}\t{}\t{}\t{}",
            info.target,
            text(info.extensions),
            text(info.names),
            info.description.map_or("-", text)
        )
        .unwrap();
        for (label, fields, lookup) in [
            (
                "name",
                info.names,
                types::find_compile_target_from_name as fn(&[u8]) -> i32,
            ),
            (
                "extension",
                info.extensions,
                types::find_compile_target_from_extension,
            ),
        ] {
            for alias in text(fields).split_terminator(',') {
                write!(out, "{label}\t").unwrap();
                append_hex(&mut out, alias.as_bytes());
                writeln!(out, "\t{}", lookup(alias.as_bytes())).unwrap();
            }
        }
    }
    for (label, infos) in [
        ("language", types::language_infos()),
        ("version", types::language_version_infos()),
        ("compiler", types::compiler_infos()),
        ("archive", types::archive_type_infos()),
        ("debug format", types::debug_info_format_infos()),
        ("line directive", types::line_directive_infos()),
        ("fp mode", types::floating_point_mode_infos()),
        ("fp denorm", types::fp_denormal_mode_infos()),
        ("bitfield", types::bitfield_packing_rules_infos()),
        ("opt", types::optimization_level_infos()),
        ("debug", types::debug_level_infos()),
        ("filesystem", types::file_system_type_infos()),
    ] {
        for info in infos {
            writeln!(
                out,
                "{label}\t{}\t{}\t{}",
                info.value,
                text(info.names),
                text(info.description.unwrap())
            )
            .unwrap();
        }
    }
    for id in -1..=99 {
        write!(out, "id\t{id}").unwrap();
        for name in [
            types::compile_target_name(id),
            types::scalar_type_name(id as u32),
            types::debug_info_format_name(id as u32),
            types::pass_through_name(id),
            types::pass_through_as_human_text(id),
        ] {
            out.push('\t');
            append_hex(&mut out, name);
        }
        out.push('\n');
    }
    for query in [
        "",
        "unknown",
        "none",
        "C",
        "C++",
        "slang",
        "cu",
        "SPIRV",
        "legacy",
        "default",
        "2018",
        "2025",
        "202a",
        "02025",
        "2025u",
        "202A",
        "2026",
        "202b",
        "latest",
        "202c",
        "next",
        "2027",
        "default-format",
        "dwarf",
        "vs",
        "cpp",
        "spirv-link",
        "riff-lz4",
        "zip",
        "bool",
        "half",
        "float_e4m3",
        "float_e5m2",
        "bfloat16",
        "float",
        "obj",
        "ll",
    ] {
        let name = query.as_bytes();
        let mut format = 4;
        let mut compiler = 2;
        let format_found = types::find_debug_info_format(name, &mut format).is_ok();
        let compiler_found = types::find_pass_through_checked(name, &mut compiler).is_ok();
        writeln!(
            out,
            "query\t{query}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{format}\t{}\t{compiler}",
            types::find_source_language(name),
            types::find_language_version(name),
            types::find_pass_through(name),
            types::find_archive_type(name),
            types::find_scalar_type(name),
            types::find_compile_target_from_extension(name),
            types::find_compile_target_from_name(name),
            u8::from(format_found),
            u8::from(compiler_found),
        )
        .unwrap();
    }

    let single = [
        NameValue {
            value: 1,
            name: b"alpha",
        },
        NameValue {
            value: 2,
            name: b"comma,inside",
        },
        NameValue {
            value: 3,
            name: b"",
        },
        NameValue {
            value: 4,
            name: b"alt\0ignored",
        },
    ];
    let many = [
        NamesValue {
            value: 1,
            names: b"alpha,alt",
        },
        NamesValue {
            value: 2,
            names: b",alpha,,end,",
        },
        NamesValue {
            value: 3,
            names: b"",
        },
        NamesValue {
            value: 4,
            names: b"end\0,ignored",
        },
    ];
    let described = [
        NamesDescriptionValue {
            value: 1,
            names: b"alpha,alt",
            description: None,
        },
        NamesDescriptionValue {
            value: 1,
            names: b"end",
            description: Some(b"later"),
        },
        NamesDescriptionValue {
            value: 2,
            names: b",alpha,,end,",
            description: Some(b""),
        },
        NamesDescriptionValue {
            value: 3,
            names: b"",
            description: Some(b"empty names"),
        },
        NamesDescriptionValue {
            value: 4,
            names: b"end\0,ignored",
            description: Some(b"visible\0ignored"),
        },
    ];
    append_name_value_cases(&mut out, "single", &single);
    append_name_value_cases(&mut out, "many", &many);
    append_name_value_cases(&mut out, "described", &described);
    append_name_value_cases(
        &mut out,
        "null single",
        &[NameValue {
            value: 5,
            name: b"",
        }],
    );
    append_name_value_cases(
        &mut out,
        "null many",
        &[NamesValue {
            value: 5,
            names: b"",
        }],
    );
    append_name_value_cases(
        &mut out,
        "null described",
        &[NamesDescriptionValue {
            value: 5,
            names: b"",
            description: None,
        }],
    );
    for value in [1, 2, 3, 4, 5] {
        write!(out, "description\t{value}\t").unwrap();
        append_hex(
            &mut out,
            name_value::find_description(&described, value, b"default"),
        );
        out.push('\n');
    }

    let upstream = String::from_utf8(upstream.stdout).unwrap();
    let actual = out.split_inclusive('\n');
    let expected = upstream.split_inclusive('\n');
    for (row, (actual, expected)) in actual.zip(expected).enumerate() {
        assert_eq!(actual, expected, "native probe row {}", row + 1);
    }
    assert_eq!(out.lines().count(), upstream.lines().count());
}
