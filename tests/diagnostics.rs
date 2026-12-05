use std::{
    cell::{Cell, RefCell},
    env,
    fmt::Write,
    process::Command,
    rc::Rc,
    sync::Arc,
};

use rslang::{
    core_diagnostics::core_diagnostics_lookup,
    diagnostic_sink::{
        DiagnosticArg, DiagnosticInfo, DiagnosticSink, DiagnosticSinkWriter, DiagnosticsLookup,
        ExceptionDiagnostic, Severity, SourceWarningStateTracker, WarningLevel, flag,
        output_exception_diagnostic,
    },
    lexer::{Lexer, source_location_lexer},
    rich_diagnostics_render::{
        DiagnosticFormat, DiagnosticNote, DiagnosticRenderOptions, DiagnosticSpan,
        GenericDiagnostic, render_diagnostic, render_diagnostic_machine_readable,
    },
    source_loc::{PathInfo, SourceLoc, SourceManager, SourceRange},
};

fn row(out: &mut String, label: &str, bytes: &[u8]) {
    write!(out, "{label}\t").unwrap();
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out.push('\n');
}

fn sink_row(out: &mut String, label: &str, sink: &DiagnosticSink) {
    write!(out, "{}\t", sink.error_count()).unwrap();
    row(out, label, sink.output());
}

fn name_row(out: &mut String, diagnostic: Option<&DiagnosticInfo>) {
    let name = diagnostic.map_or("-", |info| std::str::from_utf8(info.name).unwrap());
    writeln!(out, "{name}").unwrap();
}

fn catalog_cases(out: &mut String) {
    let lookup = core_diagnostics_lookup();
    for &info in lookup.diagnostics() {
        let name = std::str::from_utf8(info.name).unwrap();
        write!(
            out,
            "{}\t{}\t{}\t{name}\t",
            info.id, info.severity.0, info.level.0
        )
        .unwrap();
        row(out, "catalog", info.message_format);
    }
    for query in [
        "illegalCharacterPrint",
        "IllegalCharacterHex",
        "INVALID_UTF8_BYTE_SEQUENCE",
        "invalid-string-escape",
        "oUt_of_range_code_unit",
        "notKnown",
        "_ignored",
    ] {
        name_row(out, lookup.by_name(query.as_bytes()));
    }
    name_row(out, lookup.by_id(10000));
    name_row(out, lookup.by_id(-1));

    let mut aliases = DiagnosticsLookup::new(&[lookup.by_id(10000).unwrap()]);
    aliases.add_alias(b"badChar", b"illegalCharacterPrint");
    name_row(out, aliases.by_name(b"BAD_CHAR"));
    name_row(out, aliases.by_exact_name(b"BAD_CHAR"));
}

fn span(begin: SourceLoc, length: i64, message: &[u8]) -> DiagnosticSpan {
    DiagnosticSpan {
        range: SourceRange {
            begin,
            end: begin.offset(length),
        },
        message: message.to_vec(),
    }
}

#[derive(Default)]
struct Tracker(Cell<u32>);

impl SourceWarningStateTracker for Tracker {
    fn consume_warning_severity(&self, _: SourceLoc, id: i32, severity: Severity) -> Severity {
        self.0.set(self.0.get() + 1);
        if id == 42 {
            Severity::DISABLE
        } else {
            severity
        }
    }
}

#[test]
#[ignore = "requires the pinned Slang native diagnostics probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let upstream = Command::new(probe).arg("diagnostics").output().unwrap();
    assert!(
        upstream.status.success(),
        "{}",
        String::from_utf8_lossy(&upstream.stderr)
    );
    let mut out = String::new();
    catalog_cases(&mut out);

    let content = b"#line\r\n\tint \xe7\x95\x8ce\xcc\x81 tokenName tail;   \r\n\t\t\n  other;\n";
    let manager = SourceManager::default();
    let file = manager
        .create_source_file_with_string(PathInfo::from_string(b"original.slang".to_vec()), content);
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let start = view.read().unwrap().range().begin;
    view.write()
        .unwrap()
        .add_line_directive(start, b"mapped.slang", 40);
    let locate = |bytes: &[u8]| {
        start.offset(
            content
                .windows(bytes.len())
                .position(|slice| slice == bytes)
                .unwrap() as i64,
        )
    };
    let token = locate(b"tokenName");
    let wide = locate(b"\xe7\x95\x8c");
    let tail = locate(b"tail");
    let other = locate(b"other");
    let blank = locate(b"\t\t");
    let old = DiagnosticInfo {
        level: WarningLevel::ALL,
        ..DiagnosticInfo::new(42, Severity::WARNING, b"exampleWarning", b"amount $$ $1 $0")
    };
    let plain = DiagnosticInfo::new(43, Severity::NOTE, b"exampleNote", b"$0");
    let args = [DiagnosticArg::CStr(b"bytes"), DiagnosticArg::Signed(5)];
    let lexer = Some(source_location_lexer as fn(&[u8]) -> &[u8]);

    let mut legacy = DiagnosticSink::new(Some(manager.clone()), lexer);
    legacy.set_flag(flag::LANGUAGE_SERVER);
    legacy.set_flag(flag::VERBOSE_PATH);
    legacy.set_source_line_max_length(17);
    writeln!(
        out,
        "{}",
        u8::from(legacy.diagnose(&token, &old, &args).unwrap())
    )
    .unwrap();
    legacy.override_diagnostic_severity(42, Severity::WARNING, Some(&old));
    writeln!(
        out,
        "{}",
        u8::from(legacy.diagnose(&token, &old, &args).unwrap())
    )
    .unwrap();
    legacy
        .diagnose_without_source_view(
            &token,
            &plain,
            &[DiagnosticArg::CStr(b"note without caret")],
        )
        .unwrap();
    sink_row(&mut out, "legacy", &legacy);

    let tracker = Rc::new(Tracker::default());
    legacy.set_warning_state_tracker(Some(tracker.clone()));
    legacy.set_severity_overrides(&Default::default());
    writeln!(
        out,
        "{}\t{}",
        u8::from(legacy.diagnose(&token, &old, &args).unwrap()),
        tracker.0.get()
    )
    .unwrap();
    legacy.override_diagnostic_severity(42, Severity::WARNING, Some(&old));
    legacy.set_flag(flag::TREAT_WARNINGS_AS_ERRORS);
    writeln!(
        out,
        "{}\t{}",
        u8::from(legacy.diagnose(&token, &old, &args).unwrap()),
        tracker.0.get()
    )
    .unwrap();
    sink_row(&mut out, "warning", &legacy);

    let diagnostic = GenericDiagnostic {
        code: 42,
        severity: Severity::WARNING,
        message: b"first line\r\nsecond line\n".to_vec(),
        primary_span: span(token, 0, b"primary label\ncontinued"),
        secondary_spans: vec![
            span(wide, 6, b"wide and combining"),
            span(tail, 4, b"tail"),
            span(blank, 0, b"whitespace"),
        ],
        notes: vec![
            DiagnosticNote {
                message: b"a note".to_vec(),
                span: span(other, 5, b"note label"),
                secondary_spans: vec![span(wide, 3, b"nonadjacent")],
            },
            DiagnosticNote {
                message: b"orphan".to_vec(),
                span: span(SourceLoc::default(), 0, b"no location"),
                secondary_spans: Vec::new(),
            },
        ],
    };

    for options in [
        DiagnosticRenderOptions::default(),
        DiagnosticRenderOptions {
            enable_terminal_colors: true,
            enable_unicode: true,
            format: DiagnosticFormat::DEFAULT,
        },
        DiagnosticRenderOptions {
            enable_terminal_colors: true,
            enable_unicode: true,
            format: DiagnosticFormat::VISUAL_STUDIO,
        },
    ] {
        row(
            &mut out,
            "rich",
            &render_diagnostic(lexer, Some(&manager), options, &diagnostic),
        );
    }
    row(
        &mut out,
        "tsv",
        &render_diagnostic_machine_readable(lexer, &manager, &diagnostic),
    );
    row(
        &mut out,
        "unlocated",
        &render_diagnostic(
            None,
            None,
            DiagnosticRenderOptions {
                enable_terminal_colors: true,
                enable_unicode: true,
                format: DiagnosticFormat::VISUAL_STUDIO,
            },
            &GenericDiagnostic {
                code: -1,
                severity: Severity::NOTE,
                message: Vec::new(),
                primary_span: span(SourceLoc::default(), 0, b"label without source"),
                secondary_spans: Vec::new(),
                notes: Vec::new(),
            },
        ),
    );

    let file = manager.create_source_file_with_string(PathInfo::token_paste(), b"pastedName");
    let paste_view = manager.create_source_view(file, None, token);
    let mut paste = DiagnosticSink::new(Some(manager.clone()), lexer);
    paste
        .diagnose(
            &paste_view.read().unwrap().range().begin,
            &plain,
            &[DiagnosticArg::CStr(b"paste")],
        )
        .unwrap();
    sink_row(&mut out, "paste", &paste);

    let mut parent = DiagnosticSink::new(Some(SourceManager::default()), lexer);
    parent.set_diagnostic_format(DiagnosticFormat::VISUAL_STUDIO);
    parent.override_diagnostic_severity(42, Severity::ERROR, Some(&old));
    let parent = Rc::new(RefCell::new(parent));
    let mut child = DiagnosticSink::new(Some(manager), lexer);
    child.set_flag(flag::MACHINE_READABLE_DIAGNOSTICS);
    child.set_parent_sink(Some(parent.clone()));
    child.override_diagnostic_severity(42, Severity::WARNING, Some(&old));
    child.diagnose_rich(&diagnostic, Some(&old)).unwrap();
    sink_row(&mut out, "child", &child);
    sink_row(&mut out, "parent", &parent.borrow());
    child.reset();

    let mut blob = Some(Arc::<[u8]>::from(&b"prior"[..]));
    child.blob_if_needed(Some(&mut blob));
    row(&mut out, "preserved", blob.as_deref().unwrap());
    child.blob_if_needed(None);
    child.set_writer(Some(Rc::new(DiagnosticSinkWriter(parent.clone()))));
    child.set_parent_sink(None);
    child.diagnose_raw(Severity::ERROR, b"raw\0error").unwrap();
    child.set_writer(None);
    blob = None;
    child.blob_if_needed(Some(&mut blob));
    row(&mut out, "empty error blob", blob.as_deref().unwrap());
    sink_row(&mut out, "forwarded writer", &parent.borrow());

    let mut numbers = DiagnosticSink::default();
    for value in [
        0.0,
        -0.0,
        1.234565,
        1.234575,
        0.00009999995,
        999999.5,
        -1.23456789e-179,
        f64::from_bits(1),
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ] {
        numbers
            .diagnose(
                &SourceLoc::default(),
                &plain,
                &[DiagnosticArg::Float(value)],
            )
            .unwrap();
    }
    sink_row(&mut out, "numeric", &numbers);

    let octals = b"012 ".repeat(110);
    let mut scanner = Lexer::new(&octals, SourceLoc::from_raw(1), None);
    scanner.lex_all_tokens();
    let mut capped = DiagnosticSink::default();
    capped.set_flag(flag::TREAT_WARNINGS_AS_ERRORS);
    for diagnostic in scanner.diagnostics() {
        diagnostic.emit(&mut capped).unwrap();
    }
    sink_row(&mut out, "lexical cap", &capped);

    let mut fatal_sink = DiagnosticSink::default();
    let fatal = DiagnosticInfo::new(58, Severity::FATAL, b"fatalExample", b"bad $0");
    let legacy_abort = fatal_sink
        .diagnose(
            &SourceLoc::default(),
            &fatal,
            &[DiagnosticArg::Bytes(b"formatted\0tail")],
        )
        .unwrap_err();
    row(&mut out, "abort", &legacy_abort.message);
    output_exception_diagnostic(
        ExceptionDiagnostic::Abort(&legacy_abort),
        &mut fatal_sink,
        None,
    );
    let raw_abort = fatal_sink
        .diagnose_raw(Severity::INTERNAL, b"raw cause")
        .unwrap_err();
    row(&mut out, "abort", &raw_abort.message);
    output_exception_diagnostic(
        ExceptionDiagnostic::Abort(&raw_abort),
        &mut fatal_sink,
        None,
    );
    fatal_sink.set_diagnostic_format(DiagnosticFormat::VISUAL_STUDIO);
    let rich_abort = fatal_sink
        .diagnose(
            &SourceLoc::default(),
            &fatal,
            &[DiagnosticArg::CStr(b"visual studio")],
        )
        .unwrap_err();
    row(&mut out, "abort", &rich_abort.message);
    output_exception_diagnostic(
        ExceptionDiagnostic::Abort(&rich_abort),
        &mut fatal_sink,
        None,
    );
    sink_row(&mut out, "all aborts", &fatal_sink);

    let expected = String::from_utf8(upstream.stdout).unwrap();
    for (line, (actual, expected)) in out
        .split_inclusive('\n')
        .zip(expected.split_inclusive('\n'))
        .enumerate()
    {
        assert_eq!(actual, expected, "native probe row {}", line + 1);
    }
    assert_eq!(out.lines().count(), expected.lines().count());
}

#[test]
fn replacing_source_manager_preserves_diagnostic_state() {
    let first = SourceManager::default();
    let second = SourceManager::default();
    let file = second.create_source_file_with_string(
        PathInfo::from_string(b"replacement.slang".to_vec()),
        b"value",
    );
    let view = second.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().begin;
    let mut sink = DiagnosticSink::new(Some(first), None);
    sink.set_flag(flag::LANGUAGE_SERVER);
    sink.set_source_line_max_length(25);
    sink.diagnose_raw(Severity::ERROR, b"prior diagnostics\n")
        .unwrap();
    sink.set_source_manager(Some(second));
    let info = DiagnosticInfo::new(9, Severity::ERROR, b"example", b"message");
    sink.diagnose(&loc, &info, &[]).unwrap();

    assert_eq!(sink.error_count(), 2);
    assert_eq!(sink.source_line_max_length(), 25);
    assert_eq!(
        sink.output(),
        b"prior diagnostics\nreplacement.slang(1, 1): error 9: message\n"
    );
}

#[test]
fn diagnostic_arguments_render_only_when_referenced() {
    let called = Cell::new(0);
    let formatter = |out: &mut Vec<u8>| {
        called.set(called.get() + 1);
        out.extend_from_slice(b"delayed");
    };
    let args = [
        DiagnosticArg::Custom(&formatter),
        DiagnosticArg::Custom(&formatter),
    ];
    let loc = SourceLoc::default();
    let mut sink = DiagnosticSink::default();
    let mut info = DiagnosticInfo {
        level: WarningLevel::ALL,
        ..DiagnosticInfo::new(42, Severity::WARNING, b"exampleWarning", b"$1 $1")
    };
    assert!(!sink.diagnose(&loc, &info, &args).unwrap());
    assert_eq!(called.get(), 0);
    info.level = WarningLevel::EXTRA;
    assert!(sink.diagnose(&loc, &info, &args[..]).unwrap());
    assert_eq!(called.get(), 2);
    assert_eq!(sink.output(), b"warning 42: delayed delayed\n");
}

#[test]
fn verbose_path_callback_runs_without_source_guards() {
    let manager = SourceManager::default();
    let file = manager.create_source_file_with_string(
        PathInfo::from_string(b"original.slang".to_vec()),
        b"value",
    );
    let view = manager.create_source_view(file.clone(), None, SourceLoc::default());
    let start = view.read().unwrap().range().begin;
    manager.set_display_path_resolver(Some(Arc::new(move |path| {
        assert_eq!(path, b"original.slang");
        let _view = view
            .try_write()
            .expect("resolver can write the source view");
        let _file = file
            .try_write()
            .expect("resolver can write the source file");
        Some(Arc::from(&b"/resolved/original.slang"[..]))
    })));
    let mut sink = DiagnosticSink::new(Some(manager), None);
    sink.set_flag(flag::VERBOSE_PATH);
    let info = DiagnosticInfo::new(19, Severity::WARNING, b"example", b"message");
    sink.diagnose(&start, &info, &[]).unwrap();
    assert_eq!(
        sink.output(),
        b"original.slang(1): warning 19: message\n/resolved/original.slang(1): warning 19: message\n"
    );
}
