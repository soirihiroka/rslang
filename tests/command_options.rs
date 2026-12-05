use std::{env, fmt::Write as _, process::Command};

use rslang::{
    command_options::{
        CAN_PREFIX, CategoryKind, CommandOptions, INVALID_USER_VALUE, Link, LookupKind, NameKey,
    },
    command_options_writer::{CommandOptionsWriter, Options, Style},
    name_value::{NameValue, NamesDescriptionValue, NamesValue},
    string_slice_pool::Handle,
};

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn fill_catalog() -> CommandOptions {
    let mut options = CommandOptions::default();
    let links = [
        Link {
            text: b"Guide [reference]".to_vec(),
            url: b"https://example.invalid/guide".to_vec(),
        },
        Link {
            text: b"Syntax".to_vec(),
            url: b"https://example.invalid/syntax".to_vec(),
        },
    ];
    options.add_category(
        CategoryKind::Option,
        b"general",
        b"Uses <format>, (-target), and -help.\r\n Example & [literal]",
        90,
    );
    options.add_option(b"-help,-h", b"", b"Show help.", 1, b"", &[]);
    options.add_option(
        b"-D?...,--define?...",
        b"<format> [value]",
        b"Set a macro.\nSecond line\n",
        2,
        b"Define <macro>",
        &links,
    );
    options.add_option(b"-Dmode...", b"", b"Set a mode.", 3, b"", &[]);
    options.add_option(b"-DmodeExact", b"", b"", 4, b"", &[]);
    options.add_option(b"-Q", b"", b"", 5, b"", &[]);
    options.add_option(
        b"-format",
        b"<format>",
        b"Use <format> or -t, then -target.",
        6,
        b"",
        &[],
    );
    options.add_option_names(
        &[b"-x", b"--x-alias"],
        b"",
        b"An explicitly flagged prefix.",
        7,
        CAN_PREFIX,
    );

    options.add_category(CategoryKind::Option, b"target", b"Choose an output:", 91);
    options.add_option(
        b"-target,-t",
        b"<format> <level> <format> <<missing> <invalid/format>",
        b"Choose a target. (-format), -Dextra and <general>.",
        8,
        b"",
        &[],
    );
    options.add_option(b"-line", b"", b"A\n\r\nB\rC\n   \n", 9, b"", &[]);

    options.add_category(
        CategoryKind::Value,
        b"format",
        b"Supported [formats] & names.",
        92,
    );
    options.add_values_with_aliases(&[
        NameValue {
            value: 12,
            name: b"spirv",
        },
        NameValue {
            value: 5,
            name: b"hlsl",
        },
        NameValue {
            value: 12,
            name: b"spv",
        },
        NameValue {
            value: 5,
            name: b"directx",
        },
    ]);
    options.add_named_values(&[NamesValue {
        value: 23,
        names: b"wgsl,webgpu",
    }]);

    options.add_category(CategoryKind::Value, b"level", b"", 93);
    options.add_value_pairs(&[
        (b"normal", b"Ordinary"),
        (b"verbose", b"See (-target), <format>."),
    ]);
    options.add_described_values(&[NamesDescriptionValue {
        value: 5,
        names: b"spirv,brief",
        description: Some(b"A short level"),
    }]);

    options.add_category(CategoryKind::Option, b"Repro", b"", 94);
    options.add_option(b"-save-repro", b"", b"Save a repro.", 10, b"", &[]);
    options.add_category(CategoryKind::Option, b"Internal", b"", 95);
    options.add_option(b"-internal", b"", b"Internal option.", 11, b"", &[]);
    options.add_category(CategoryKind::Value, b"target&flags", b"Escaped <text>.", 96);
    options.add_value(b"flags[0]", b"literal with [brackets]", 14);

    options.set_category(b"general");
    assert!(
        options
            .add_option(b"-late", b"", b"Out of category order.", 12, b"", &[])
            .is_none()
    );
    options
}

fn index(value: Option<usize>) -> isize {
    value.map_or(-1, |index| index as isize)
}

fn write_key(out: &mut String, key: NameKey) {
    write!(
        out,
        "{}:{}",
        key.kind.raw(),
        index(key.name_index.map(Handle::index))
    )
    .unwrap();
}

fn write_catalog(out: &mut String, options: &CommandOptions) {
    for (i, category) in options.categories().iter().enumerate() {
        write!(
            out,
            "{i} {} {} {}:{} {} {} ",
            category.kind as i32,
            category.user_value,
            category.options.start,
            category.options.end,
            hex(options.first_name_for_category(i)),
            hex(&category.description)
        )
        .unwrap();
        write_key(out, options.name_key_for_category(i));
        for name in options.category_option_names(i) {
            write!(out, " {}", hex(name)).unwrap();
        }
        out.push('\n');
    }
    for (i, option) in options.options().iter().enumerate() {
        write!(
            out,
            "{i} {} {} {} {}:{} ",
            option.user_value,
            index(option.category_index),
            option.flags,
            option.links.start,
            option.links.end
        )
        .unwrap();
        for value in [
            option.names.as_slice(),
            options.first_name_for_option(i),
            &option.display_name,
            &option.usage,
            &option.description,
        ] {
            write!(out, "{} ", hex(value)).unwrap();
        }
        write_key(out, options.name_key_for_option(i));
        for link in options.links_for_option(option) {
            write!(out, " {}={}", hex(&link.text), hex(&link.url)).unwrap();
        }
        out.push('\n');
    }
}

fn write_lookups(out: &mut String, options: &CommandOptions) {
    for name in [
        "-help",
        "-h",
        "-H",
        "-D",
        "-Dlong",
        "--definex",
        "-Dmodefast",
        "-DmodeExact",
        "-Q",
        "-Qtail",
        "-xextra",
        "--x-aliasmore",
        "-late",
        "-unknown",
    ] {
        let mut key = NameKey {
            kind: LookupKind::CATEGORY,
            name_index: Some(Handle::from_raw(987)),
        };
        let found =
            options.find_target_by_name(LookupKind::OPTION, name.as_bytes(), Some(&mut key));
        write!(out, "{name} {} ", index(found)).unwrap();
        write_key(out, key);
        out.push('\n');
    }

    for name in [
        "format",
        "FORMAT",
        "general",
        "target&flags",
        "target",
        "unknown",
    ] {
        write!(
            out,
            "{}:{},",
            index(options.find_category_by_name(name.as_bytes())),
            index(options.find_category_by_case_insensitive_name(name.as_bytes()))
        )
        .unwrap();
    }
    out.push('\n');
    for name in [
        "spirv", "directx", "spv", "brief", "normal", "wgsl", "missing",
    ] {
        write!(
            out,
            "{}:{},",
            index(options.find_option_by_category_user_value(92, name.as_bytes())),
            index(options.find_option_by_category_user_value(93, name.as_bytes()))
        )
        .unwrap();
    }
    out.push('\n');
    for value in [0, 1, 7, 9, 12, 89, 92, 96, 97] {
        write!(
            out,
            "{}:{}:{},",
            index(options.find_option_by_user_value(value)),
            index(options.find_category_by_user_value(value)),
            index(options.find_value_by_user_value(2, value))
        )
        .unwrap();
    }
    out.push('\n');

    let usage = b"<<format> <format> <level> <format> <invalid/format> <general> <FORMAT> <level";
    let mut slices = Vec::new();
    options.split_usage(usage, &mut slices);
    for slice in slices {
        write!(out, "{},", hex(slice)).unwrap();
    }
    out.push('\n');
    let mut categories = vec![99, 3];
    options.find_category_indices_from_usage(usage, &mut categories);
    for category in categories {
        write!(out, "{category},").unwrap();
    }
    out.push('\n');
    for kind in [
        LookupKind::CATEGORY,
        LookupKind::OPTION,
        LookupKind::category(2),
    ] {
        for start in [0, 1, 5, 12, 89, 90, 96] {
            for end in [start, start + 1, start + 5] {
                write!(
                    out,
                    "{}:{},",
                    options.option_count_in_range(kind, start..end),
                    u8::from(options.has_contiguous_user_value_range(kind, start..end))
                )
                .unwrap();
            }
        }
        out.push('\n');
    }
}

fn write_writers(out: &mut String, catalog: &CommandOptions) {
    for style in CommandOptionsWriter::style_infos() {
        write!(
            out,
            "{}:{}:{},",
            style.value,
            hex(style.names),
            hex(style.description.unwrap())
        )
        .unwrap();
    }
    out.push('\n');
    for style in [Style::Text, Style::Markdown, Style::NoLinkMarkdown] {
        for width in [13, 34, 120] {
            let options = Options {
                style,
                line_length: width,
                indent: if width == 34 {
                    b"format".to_vec()
                } else {
                    b"  ".to_vec()
                },
            };
            let mut writer = CommandOptionsWriter::new(options.clone());
            writer.append_description(catalog);
            writeln!(out, "{}", hex(writer.output())).unwrap();
            let mut single = CommandOptionsWriter::new(options);
            single.builder().push(b'\n');
            single.append_description_for_category(catalog, 1);
            single.append_description_for_category(catalog, 2);
            writeln!(out, "{}", hex(single.output())).unwrap();
        }
    }
}

#[test]
#[ignore = "requires the native command option catalog and writer built by GitHub Actions"]
fn matches_pinned_command_option_lookups_and_help() {
    let executable = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let native = Command::new(executable)
        .arg("command-options")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "native probe failed: {}",
        native.status
    );
    let native = String::from_utf8(native.stdout).unwrap();

    let options = fill_catalog();
    let mut expected = String::new();
    write_catalog(&mut expected, &options);
    write_lookups(&mut expected, &options);
    write_writers(&mut expected, &options);
    let mut native = native.lines();
    for (index, row) in expected.lines().enumerate() {
        assert_eq!(
            native.next(),
            Some(row),
            "command options probe row {}",
            index + 1
        );
    }
    assert_eq!(native.next(), None);
}

#[test]
fn help_styles_and_longest_prefix_remain_independent() {
    let catalog = fill_catalog();
    assert_eq!(catalog.find_option_by_name(b"-DmodeExact"), Some(3));
    assert_eq!(catalog.find_option_by_name(b"-DmodeSuffix"), Some(2));
    assert_eq!(catalog.find_option_by_name(b"-Dother"), Some(1));
    assert_eq!(
        catalog.find_category_by_user_value(INVALID_USER_VALUE),
        None
    );
    let mut markdown = CommandOptionsWriter::new(Options {
        style: Style::Markdown,
        ..Options::default()
    });
    let mut no_links = CommandOptionsWriter::new(Options {
        style: Style::NoLinkMarkdown,
        ..Options::default()
    });
    markdown.append_description(&catalog);
    no_links.append_description(&catalog);
    let markdown = std::str::from_utf8(markdown.output()).unwrap();
    let no_links = std::str::from_utf8(no_links.output()).unwrap();
    assert!(markdown.contains("### Quick Links"));
    assert!(markdown.contains("<a id=\"format-1\"></a>"));
    assert!(no_links.contains("### Define &lt;macro&gt;"));
    assert!(!no_links.contains("<a id="));
}
