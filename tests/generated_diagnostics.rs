use std::{env, fmt::Write, process::Command};

use rslang::{
    diagnostic_sink::{DiagnosticInfo, DiagnosticSink, Severity},
    diagnostics::{
        diagnostics_lookup, find_diagnostic_by_name, override_diagnostic, override_diagnostics,
    },
    name::NamePool,
    rich_diagnostics::{DiagnosticRepetitions, DiagnosticSubject, DiagnosticValue, definition},
    rich_diagnostics_render::{DiagnosticSpan, GenericDiagnostic},
    source_loc::SourceLoc,
};

fn bytes(out: &mut String, input: &[u8]) {
    for byte in input {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn write_name(out: &mut String, info: Option<&DiagnosticInfo>) {
    writeln!(
        out,
        "{}",
        info.map_or("-", |info| std::str::from_utf8(info.name).unwrap())
    )
    .unwrap();
}

fn write_catalog(out: &mut String) {
    let lookup = diagnostics_lookup();
    for info in lookup.diagnostics() {
        write!(out, "{}\t{}\t{}\t", info.id, info.severity.0, info.level.0).unwrap();
        bytes(out, info.name);
        out.push('\t');
        bytes(out, info.message_format);
        out.push('\n');
    }
    for query in [
        "OVERLAPPING_BINDINGS",
        "overlapping-bindings",
        "MacroRedefinition",
        "invalid-UTF8-byte_sequence",
        "invalid-utf8-byte-sequence",
        "_octal_literal",
        "includeFailed",
        "none-of-these",
    ] {
        write_name(out, find_diagnostic_by_name(query.as_bytes()));
    }
    for id in [-1, 99999, 10000, 10002, 15300, 39001, 876543] {
        write_name(out, lookup.by_id(id));
    }
}

fn write_overrides(out: &mut String) {
    let mut target = DiagnosticSink::default();
    let mut sink = DiagnosticSink::default();
    let queries = [
        "overlapping-bindings",
        "0x9859",
        "39001",
        "999999",
        "0x100000001",
        "-0x80000000",
        "99999999999999999999",
        "+39001",
        "31111",
        "macro-redefinition",
        "10002,39001,",
        "10002,unknown,15400",
        "0x",
        "-0x",
        "-",
        "",
        ",39001",
        "10002,,15400",
        " 39001",
    ];
    for (i, query) in queries.into_iter().enumerate() {
        let severity = if i == 2 {
            Severity::WARNING
        } else {
            Severity::DISABLE
        };
        let apply = if i >= 10 {
            override_diagnostics
        } else {
            override_diagnostic
        };
        let result = apply(
            &mut target,
            Some(&mut sink),
            query.as_bytes(),
            Severity::WARNING,
            severity,
        )
        .unwrap();
        write!(out, "{result}\t{}\t", sink.error_count()).unwrap();
        bytes(out, sink.output());
        out.push('\n');
        sink.reset();
    }
    let result = override_diagnostic(
        &mut target,
        Some(&mut sink),
        b"31111",
        Severity::DISABLE,
        Severity::FATAL,
    )
    .unwrap();
    writeln!(out, "{result}").unwrap();
    let mut overrides: Vec<_> = target.severity_overrides().iter().collect();
    overrides.sort_unstable_by_key(|&(&id, _)| id);
    for (id, severity) in overrides {
        writeln!(out, "{id}\t{}", severity.0).unwrap();
    }
    let mut shared = DiagnosticSink::default();
    let result = override_diagnostics(
        &mut shared,
        None,
        b"10002,unknown,15400",
        Severity::WARNING,
        Severity::DISABLE,
    )
    .unwrap();
    write!(
        out,
        "{result}\t{}\t{}\t{}\t",
        shared.error_count(),
        u8::from(shared.severity_overrides().contains_key(&10002)),
        u8::from(shared.severity_overrides().contains_key(&15400))
    )
    .unwrap();
    bytes(out, shared.output());
    out.push('\n');
}

fn write_span(out: &mut String, span: &DiagnosticSpan) {
    write!(
        out,
        "{}\t{}\t",
        span.range.begin.raw(),
        span.range.end.raw()
    )
    .unwrap();
    bytes(out, &span.message);
    out.push('\n');
}

fn write_diagnostic(out: &mut String, diagnostic: GenericDiagnostic) {
    write!(out, "{}\t{}\t", diagnostic.code, diagnostic.severity.0).unwrap();
    bytes(out, &diagnostic.message);
    out.push('\n');
    write_span(out, &diagnostic.primary_span);
    writeln!(
        out,
        "{}\t{}",
        diagnostic.secondary_spans.len(),
        diagnostic.notes.len()
    )
    .unwrap();
    for span in &diagnostic.secondary_spans {
        write_span(out, span);
    }
    for note in &diagnostic.notes {
        bytes(out, &note.message);
        out.push('\n');
        write_span(out, &note.span);
        writeln!(out, "{}", note.secondary_spans.len()).unwrap();
        for span in &note.secondary_spans {
            write_span(out, span);
        }
    }
}

fn write_structured_cases(out: &mut String) {
    use DiagnosticValue::{Bytes, Location, Name};
    let location = Location(SourceLoc::from_raw(15));
    let related = Location(SourceLoc::from_raw(43));
    let cases: &[(&[u8], &[_])] = &[
        (
            b"includeFailed",
            &[("path", Bytes(b"path\0file")), ("location", location)],
        ),
        (
            b"userDefinedWarning",
            &[("message", Bytes(b"one\r\ntwo")), ("location", location)],
        ),
        (b"internalCompilerError", &[("location", location)]),
        (
            b"directiveAfterElse",
            &[
                ("directive", Bytes(b"elif")),
                ("elseDirective", Bytes(b"else")),
                ("location", location),
                ("elseLoc", related),
            ],
        ),
        (
            b"directiveAfterElse",
            &[
                ("directive", Bytes(b"elif")),
                ("elseDirective", Bytes(b"else")),
                ("location", location),
            ],
        ),
        (
            b"expectedTokenInPreprocessorExpression",
            &[
                ("expectedToken", Bytes(b"')'")),
                ("openingToken", Bytes(b"'('")),
                ("location", location),
                ("openingLoc", related),
            ],
        ),
        (
            b"expectedTokenInPreprocessorExpression",
            &[
                ("expectedToken", Bytes(b"')'")),
                ("openingToken", Bytes(b"'('")),
                ("location", location),
            ],
        ),
    ];
    for &(name, fields) in cases {
        write_diagnostic(out, definition(name).unwrap().render(fields, &[]));
    }
    let name = NamePool::default().intern(b"FROZEN");
    let redefinition = definition(b"macroRedefinition").unwrap();
    write_diagnostic(
        out,
        redefinition.render(
            &[
                ("name", Name(&name)),
                ("location", location),
                ("originalLocation", related),
            ],
            &[],
        ),
    );
    write_diagnostic(
        out,
        redefinition.render(
            &[("location", location), ("originalLocation", related)],
            &[],
        ),
    );
}

#[test]
#[ignore = "requires the pinned Slang generated-diagnostics probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_GENERATED_DIAGNOSTICS_PROBE")
        .expect("set SLANG_GENERATED_DIAGNOSTICS_PROBE");
    let native = Command::new(probe).output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let native = String::from_utf8(native.stdout).unwrap();
    let mut out = String::new();
    write_catalog(&mut out);
    write_overrides(&mut out);
    write_structured_cases(&mut out);
    for (line, (actual, expected)) in out
        .split_inclusive('\n')
        .zip(native.split_inclusive('\n'))
        .enumerate()
    {
        assert_eq!(actual, expected, "native diagnostic probe row {}", line + 1);
    }
    assert_eq!(out.lines().count(), native.lines().count());
}

struct Subject {
    location: SourceLoc,
    spelling: &'static [u8],
}

impl DiagnosticSubject for Subject {
    fn diagnostic_location(&self) -> SourceLoc {
        self.location
    }
    fn append_diagnostic_text(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(self.spelling);
    }
}

#[test]
fn renders_members_and_repeated_spans() {
    use DiagnosticValue::{Bytes, Decl, Expr, Integer, IrInst, Location};
    let first = SourceLoc::from_raw(17);
    let second = SourceLoc::from_raw(33);
    let ty = Subject {
        location: second,
        spelling: b"float",
    };
    let expr = Subject {
        location: first,
        spelling: b"callee",
    };
    let unexpected = definition(b"expectedFunction").unwrap().render(
        &[(
            "expr",
            Expr {
                subject: &expr,
                ty: Some(&ty),
            },
        )],
        &[],
    );
    assert_eq!(unexpected.primary_span.range.begin, first);
    assert_eq!(
        unexpected.primary_span.message,
        b"expected a function, got 'float'"
    );

    let candidate = Subject {
        location: second,
        spelling: b"routine",
    };
    let absent = [("candidateSignature", Bytes(b"omitted"))];
    let present = [
        ("candidateSignature", Bytes(b"routine(float)")),
        ("candidate", Decl(&candidate)),
    ];
    let ambiguous = definition(b"ambiguousOverloadForNameWithArgs")
        .unwrap()
        .render(
            &[
                ("name", Bytes(b"routine")),
                ("args", Bytes(b"int")),
                (
                    "expr",
                    Expr {
                        subject: &expr,
                        ty: None,
                    },
                ),
            ],
            &[DiagnosticRepetitions {
                name: "candidates",
                entries: &[&absent, &present],
            }],
        );
    assert_eq!(ambiguous.notes.len(), 1);
    assert_eq!(ambiguous.notes[0].span.range.begin, second);
    assert_eq!(ambiguous.notes[0].message, b"candidate: routine(float)");

    let instruction = Subject {
        location: first,
        spelling: b"entry",
    };
    let first_block = [
        ("blockDescription", Bytes(b"first block")),
        ("blockLocation", Location(second)),
    ];
    let second_block = [("blockDescription", Bytes(b"second block"))];
    let diagnostic = definition(b"multiplePushConstantBlocksInEntryPoint")
        .unwrap()
        .render(
            &[("entryPoint", IrInst(&instruction))],
            &[DiagnosticRepetitions {
                name: "blocks",
                entries: &[&first_block, &second_block],
            }],
        );
    assert_eq!(diagnostic.notes.len(), 3);
    assert_eq!(diagnostic.notes[0].span.range.begin, second);
    assert_eq!(
        diagnostic.notes[0].message,
        b"first block is used by this entry point"
    );
    assert_eq!(diagnostic.notes[1].span.range.begin, SourceLoc::default());
    assert_eq!(
        diagnostic.notes[1].message,
        b"second block is used by this entry point"
    );
    assert_eq!(diagnostic.notes[2].span.range.begin, first);

    let single = [
        ("singleSize", Integer(16)),
        ("singleTypeName", Bytes(b"single")),
        ("singleLocation", Location(first)),
    ];
    let multi = [
        ("multiCount", Integer(2)),
        ("multiSize", Integer(4)),
        ("multiTypeName", Bytes(b"multi")),
        ("multiLocation", Location(second)),
    ];
    let diagnostic = definition(b"reportCheckpointIntermediates")
        .unwrap()
        .render(
            &[("size", Integer(24)), ("location", Location(first))],
            &[
                DiagnosticRepetitions {
                    name: "multis",
                    entries: &[&multi],
                },
                DiagnosticRepetitions {
                    name: "singles",
                    entries: &[&single],
                },
            ],
        );
    assert_eq!(diagnostic.code, -1);
    assert_eq!(
        diagnostic.message,
        b"checkpointing context of 24 bytes associated with: '<unknown>'"
    );
    assert_eq!(diagnostic.secondary_spans.len(), 2);
    assert_eq!(diagnostic.secondary_spans[0].message, b"16 bytes (single)");
    assert_eq!(
        diagnostic.secondary_spans[1].message,
        b"2 instances of 4 bytes (multi)"
    );
}
