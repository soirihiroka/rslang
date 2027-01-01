// Native markup association at Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    diagnostic_sink::DiagnosticSink,
    doc_extractor::{
        DocMarkupExtractor, MarkupType, MarkupVisibility, SearchItemInput, SearchResults,
        SearchStyle, markup_flag,
    },
    lexer::Lexer,
    source_loc::{PathInfo, SourceLoc, SourceManager},
};
use std::{
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

#[test]
fn prefixes_and_directions() {
    use MarkupType::*;
    for (source, kind, content) in [
        ("/**abc*/", BlockBefore, "abc*/"),
        ("/*!abc*/", BlockBefore, "abc*/"),
        ("/**<abc*/", BlockAfter, "abc*/"),
        ("/*!<abc*/", BlockAfter, "abc*/"),
        ("/*abc*/", OrdinaryBlockBefore, "abc*/"),
        ("//abc", OrdinaryLineBefore, "abc"),
        ("///abc", LineSlashBefore, "abc"),
        ("///<abc", LineSlashAfter, "abc"),
        ("//!abc", LineBangBefore, "abc"),
        ("//!<abc", LineBangAfter, "abc"),
    ] {
        let mut lexer = Lexer::new(source.as_bytes(), SourceLoc::from_raw(1), Option::None);
        let tok = lexer.lex_token();
        assert_eq!(MarkupType::find(&tok), kind);
        assert_eq!(kind.remove_start(tok.content()), content.as_bytes());
        assert_eq!(
            kind.flags() & markup_flag::IS_BLOCK != 0,
            source.starts_with("/*")
        );
        assert_eq!(kind.is_after(), source.contains('<'));
        assert_ne!(kind.is_before(), kind.is_after());
    }
}

fn offset(bytes: &[u8], key: &str) -> usize {
    bytes
        .windows(key.len())
        .position(|s| s == key.as_bytes())
        .unwrap()
}

#[test]
fn line_run_reaches_first_token_and_preserves_extra_indent() {
    let source = b"/// first\n///   second\nint variable; ///< after\n//@ private:\nint hiddenVar;";
    let manager = SourceManager::new(None, None);
    let file = manager.create_source_file_with_string(PathInfo::default(), source);
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let begin = view.read().unwrap().range().begin;
    let inputs = ["hiddenVar", "variable"].map(|word| SearchItemInput {
        source_loc: begin.offset(offset(source, word) as i64),
        search_style: SearchStyle::Variable,
    });
    let mut out = SearchResults::default();
    DocMarkupExtractor::default()
        .extract(
            &inputs,
            &manager,
            &mut DiagnosticSink::new(Some(manager.clone()), None),
            &mut Vec::new(),
            &mut out,
        )
        .unwrap();
    assert_eq!(out[0].input_index, 1);
    assert_eq!(out[0].text, b"first\n  second\n");
    assert_eq!(out[1].visibility, MarkupVisibility::Hidden);
}

fn hex(out: &mut String, data: &[u8]) {
    for b in data {
        write!(out, "{b:02x}").unwrap();
    }
}

#[test]
#[ignore = "requires the pinned comment extraction probe"]
fn source_order_visibility_and_delimiters_match_slang() {
    use SearchStyle::*;
    let a = br#"/// single initial comment
int initial;
/// leading
///   indented
///
///
int leadingName; ///< trailing
//@ internal:
    /**
      block
        more
    */
    [test(foo(0))] int blockName;
int ordinaryTrailing; // suffix
// ordinary
int ordinaryLeading;
/* block ordinary */ int plainBlock;
//@ hidden:
void f(int arg1, ///< argument
       int arg2) //!< second
;
enum E {
    Alpha, /*!< first */
    Beta, ///< second
};
generic<TParam, ///< type
        UParam> ///< other
void run();
//@ public:
/// fun
void func();
/// attribute
attribute_syntax [AttrName] : AttrType;
int endName; ///< line
             ///< two
"#;
    let b=b"int zero;\r\n//@ private:\r\n//! before\r\n//!   body\r\nint otherName;\r\n//@ public:\r\nint lastName; /**< after */\r\n\x01";
    let manager = SourceManager::new(Option::None, Option::None);
    let files = [a.as_slice(), b.as_slice()]
        .map(|bytes| manager.create_source_file_with_string(PathInfo::default(), bytes));
    let views = [0, 1, 0].map(|index| {
        manager.create_source_view(files[index].clone(), Option::None, SourceLoc::default())
    });
    let mut wire = Vec::new();
    for bytes in [a.as_slice(), b.as_slice()] {
        writeln!(wire, "{}", bytes.len()).unwrap();
        wire.extend_from_slice(bytes);
    }
    let mut inputs = Vec::new();
    for (view, word, style) in [
        (1, "lastName", Variable),
        (0, "arg2", Param),
        (2, "TParam", GenericParam),
        (0, "leadingName", Variable),
        (1, "otherName", Variable),
        (0, "arg1", Param),
        (0, "Beta", EnumCase),
        (0, "Alpha", EnumCase),
        (0, "UParam", GenericParam),
        (0, "initial", Variable),
        (0, "blockName", Before),
        (0, "ordinaryTrailing", Variable),
        (0, "ordinaryLeading", Variable),
        (0, "plainBlock", Variable),
        (0, "func", Function),
        (0, "AttrName", Attribute),
        (0, "endName", Variable),
        (0, "run", None),
        (1, "zero", Before),
        (2, "eadingName", Variable),
    ] {
        let index = offset(if view == 1 { b } else { a }, word);
        writeln!(wire, "{view} {index} {}", style as i32).unwrap();
        inputs.push(SearchItemInput {
            source_loc: views[view]
                .read()
                .unwrap()
                .range()
                .begin
                .offset(index as i64),
            search_style: style,
        });
    }
    writeln!(wire, "-1 0 {}", Variable as i32).unwrap();
    inputs.push(SearchItemInput {
        source_loc: SourceLoc::default(),
        search_style: Variable,
    });
    let mut out = String::new();
    for search_in_ordinary_comments in [false, true] {
        let mut sink = DiagnosticSink::new(Some(manager.clone()), Option::None);
        sink.set_flags(0);
        let mut results = SearchResults::default();
        let mut output_views = Vec::new();
        DocMarkupExtractor {
            search_in_ordinary_comments,
        }
        .extract(
            &inputs,
            &manager,
            &mut sink,
            &mut output_views,
            &mut results,
        )
        .unwrap();
        write!(out, "0 {} ", sink.error_count()).unwrap();
        hex(&mut out, sink.output());
        out.push('\n');
        for view in output_views {
            write!(out, "{} ", view.read().unwrap().range().begin.raw()).unwrap();
        }
        out.push('\n');
        for row in results.iter() {
            write!(
                out,
                "{} {} {} ",
                row.view_index.map_or(-1, |i| i as isize),
                row.input_index,
                row.visibility as u8
            )
            .unwrap();
            hex(&mut out, &row.text);
            out.push('\n');
        }
    }
    let mut child = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("doc-extractor")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&wire).unwrap();
    let native = child.wait_with_output().unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(out, String::from_utf8(native.stdout).unwrap());
}

#[test]
fn fatal_lexer_error_only_begins_the_first_result() {
    use rslang::{
        core_diagnostics::lexer::ILLEGAL_CHARACTER_HEX, diagnostic_sink::Severity,
        doc_extractor::SearchItemOutput,
    };
    let manager = SourceManager::new(None, None);
    let file = manager.create_source_file_with_string(PathInfo::default(), b"\x01 int x; int y;");
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let start = view.read().unwrap().range().begin;
    let inputs = [13, 6].map(|offset| SearchItemInput {
        source_loc: start.offset(offset),
        search_style: SearchStyle::Variable,
    });
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    let info = &ILLEGAL_CHARACTER_HEX;
    sink.override_diagnostic_severity(info.id, Severity::FATAL, Some(info));
    let mut rows = SearchResults::default();
    rows.set_count(2);
    rows.fill(SearchItemOutput {
        view_index: Some(77),
        input_index: 12,
        text: b"old".to_vec(),
        visibility: MarkupVisibility::Hidden,
    });
    assert!(
        DocMarkupExtractor::default()
            .extract(&inputs, &manager, &mut sink, &mut Vec::new(), &mut rows)
            .is_err()
    );
    assert_eq!(rows[0].view_index, None);
    assert_eq!(rows[0].input_index, 1);
    assert_eq!(rows[0].visibility, MarkupVisibility::Public);
    assert_eq!(rows[1].view_index, Some(77));
    assert_eq!(rows[1].input_index, 12);
    assert_eq!(rows[1].visibility, MarkupVisibility::Hidden);
}

#[test]
fn repeated_views_share_the_file_and_retain_both_input_identities() {
    let manager = SourceManager::new(None, None);
    let source = b"int x; /// doc\nint y;";
    let file = manager.create_source_file_with_string(PathInfo::default(), source);
    let inputs = [0, 1].map(|_| {
        let view = manager.create_source_view(file.clone(), None, SourceLoc::default());
        let start = view.read().unwrap().range().begin;
        SearchItemInput {
            source_loc: start.offset(offset(source, "y") as i64),
            search_style: SearchStyle::Before,
        }
    });
    let mut views = Vec::new();
    let mut rows = SearchResults::default();
    DocMarkupExtractor::default()
        .extract(
            &inputs,
            &manager,
            &mut DiagnosticSink::new(Some(manager.clone()), None),
            &mut views,
            &mut rows,
        )
        .unwrap();
    assert_eq!(views.len(), 1);
    rows.sort_by_key(|r| r.input_index);
    assert_eq!(rows.len(), 2);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.input_index, i);
        assert_eq!(row.view_index, Some(0));
        assert_eq!(row.text, b"doc\n");
    }
}

#[test]
fn reusing_result_storage_retains_text_until_reallocation() {
    let mut rows = SearchResults::default();
    rows.set_count(2);
    rows[1].text = b"previous".to_vec();
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    let unused = SearchItemInput {
        source_loc: SourceLoc::default(),
        search_style: SearchStyle::None,
    };
    let mut extract = |inputs: &[SearchItemInput], rows: &mut SearchResults| {
        DocMarkupExtractor::default()
            .extract(inputs, &manager, &mut sink, &mut Vec::new(), rows)
            .unwrap();
    };
    extract(&[], &mut rows);
    assert!(rows.is_empty());
    extract(&[unused; 2], &mut rows);
    assert_eq!(rows[1].text, b"previous");
    extract(&[], &mut rows);
    extract(&[unused; 3], &mut rows);
    assert!(rows[1].text.is_empty());
}
