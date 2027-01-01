// Slang language-server protocol at 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    diagnostic_sink::DiagnosticSink,
    include_system::{FAIL, OK},
    json_native::{ConversionError, NativeJson, NativeString},
    json_rpc::{convert_to_native, encode_in, parse_json},
    json_value::JsonContainer,
    language_server_protocol::*,
    source_loc::SourceManager,
};
use std::{
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

#[test]
fn null_results_and_diagnostic_identity() {
    let empty = LanguageServerResult::<Position>::default();
    assert!(empty.is_null && empty.return_code == OK);
    assert_eq!(empty.result.line, -1);
    let error = LanguageServerResult::<Position>::from_code(FAIL);
    assert!(error.is_null && error.return_code == FAIL);
    let success = LanguageServerResult::from(Position::default());
    assert!(!success.is_null && success.return_code == OK);
    let mut first = Diagnostic::default();
    first.code = 42;
    let mut second = first.clone();
    second.range.end.character = 9;
    assert_eq!(first, second);
    second.range.start.line += 1;
    assert_ne!(first, second);
    assert_ne!(first.hash_code(), second.hash_code());
    second.range.start.line -= 1;
    second.message.0.push(b'x');
    assert_ne!(first, second);
}
fn hex(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
}
fn record<T: Default + NativeJson>(out: &mut String, method: &[u8], input: Option<&str>) {
    let manager = SourceManager::new(None, None);
    let mut container = JsonContainer::new(Some(manager.clone()));
    let mut sink = DiagnosticSink::new(Some(manager), None);
    sink.set_flags(0);
    let mut value = T::default();
    write!(
        out,
        "{} ",
        std::str::from_utf8(value.record_name().unwrap()).unwrap()
    )
    .unwrap();
    hex(out, method);
    out.push(' ');
    let result = (|| {
        if let Some(bytes) = input {
            let root = parse_json(bytes.as_bytes(), &mut container, &mut sink)?;
            convert_to_native(&mut container, &root, &mut sink, &mut value)?;
        }
        encode_in(&mut container, &value, &mut sink)
    })();
    let status = match result {
        Ok(bytes) => {
            hex(out, &bytes);
            OK
        }
        Err(ConversionError::Status(code)) => code,
        Err(ConversionError::Abort(err)) => panic!("{err:?}"),
    };
    write!(out, " {status} ").unwrap();
    hex(out, sink.output());
    out.push('\n');
}

#[test]
#[ignore = "requires pinned native language-server probe"]
fn all_protocol_defaults_and_nested_messages_match_slang() {
    let mut out = String::new();
    let mut d = Diagnostic::default();
    d.code = -120;
    d.range.start.line = -7;
    d.message = NativeString(b"syntax".to_vec());
    let mut other = d.clone();
    other.range.start.character = 20;
    other.severity = 4;
    write!(out, "{} {} ", u8::from(d == other), d.hash_code()).unwrap();
    d.message.0.extend_from_slice(b"\0a");
    other.message.0.extend_from_slice(b"\0b");
    write!(
        out,
        "{} {} {} ",
        u8::from(d == other),
        d.hash_code(),
        other.hash_code()
    )
    .unwrap();
    assert_eq!(std::collections::HashSet::from([d, other]).len(), 1);
    hex(&mut out, ShutdownParams::METHOD_NAME);
    out.push(' ');
    hex(&mut out, ExitParams::METHOD_NAME);
    out.push('\n');
    record::<TextDocumentSyncOptions>(&mut out, b"", None);
    record::<WorkDoneProgressParams>(&mut out, b"", None);
    record::<InlayHintOptions>(&mut out, b"", None);
    record::<DocumentOnTypeFormattingOptions>(&mut out, b"", None);
    record::<CompletionOptions>(&mut out, b"", None);
    record::<SemanticTokensLegend>(&mut out, b"", None);
    record::<SemanticTokensOptions>(&mut out, b"", None);
    record::<SignatureHelpOptions>(&mut out, b"", None);
    record::<TextDocumentItem>(&mut out, b"", None);
    record::<TextDocumentIdentifier>(&mut out, b"", None);
    record::<VersionedTextDocumentIdentifier>(&mut out, b"", None);
    record::<Position>(&mut out, b"", None);
    record::<Range>(&mut out, b"", None);
    record::<TextEdit>(&mut out, b"", None);
    record::<DidOpenTextDocumentParams>(&mut out, DidOpenTextDocumentParams::METHOD_NAME, None);
    record::<TextDocumentContentChangeEvent>(&mut out, b"", None);
    record::<DidChangeTextDocumentParams>(&mut out, DidChangeTextDocumentParams::METHOD_NAME, None);
    record::<DidCloseTextDocumentParams>(&mut out, DidCloseTextDocumentParams::METHOD_NAME, None);
    record::<WorkspaceFoldersServerCapabilities>(&mut out, b"", None);
    record::<WorkspaceCapabilities>(&mut out, b"", None);
    record::<ServerCapabilities>(&mut out, b"", None);
    record::<VSServerCapabilities>(&mut out, b"", None);
    record::<ServerInfo>(&mut out, b"", None);
    record::<InitializeResult>(&mut out, b"", None);
    record::<VSInitializeResult>(&mut out, b"", None);
    record::<WorkspaceFolder>(&mut out, b"", None);
    record::<InitializeParams>(&mut out, InitializeParams::METHOD_NAME, None);
    record::<Location>(&mut out, b"", None);
    record::<DiagnosticRelatedInformation>(&mut out, b"", None);
    record::<Diagnostic>(&mut out, b"", None);
    record::<PublishDiagnosticsParams>(&mut out, b"", None);
    record::<TextDocumentPositionParams>(&mut out, b"", None);
    record::<HoverParams>(&mut out, HoverParams::METHOD_NAME, None);
    record::<MarkupContent>(&mut out, b"", None);
    record::<Hover>(&mut out, b"", None);
    record::<CompletionContext>(&mut out, b"", None);
    record::<DefinitionParams>(&mut out, DefinitionParams::METHOD_NAME, None);
    record::<CompletionParams>(&mut out, CompletionParams::METHOD_NAME, None);
    record::<CompletionItem>(&mut out, b"", None);
    record::<TextEditCompletionItem>(&mut out, b"", None);
    record::<SemanticTokensParams>(&mut out, SemanticTokensParams::METHOD_NAME, None);
    record::<SemanticTokens>(&mut out, b"", None);
    record::<SignatureHelpParams>(&mut out, SignatureHelpParams::METHOD_NAME, None);
    record::<ParameterInformation>(&mut out, b"", None);
    record::<SignatureInformation>(&mut out, b"", None);
    record::<SignatureHelp>(&mut out, b"", None);
    record::<DidChangeConfigurationParams>(
        &mut out,
        DidChangeConfigurationParams::METHOD_NAME,
        None,
    );
    record::<ConfigurationItem>(&mut out, b"", None);
    record::<ConfigurationParams>(&mut out, ConfigurationParams::METHOD_NAME, None);
    record::<Registration>(&mut out, b"", None);
    record::<RegistrationParams>(&mut out, b"", None);
    record::<CancelParams>(&mut out, b"", None);
    record::<LogMessageParams>(&mut out, LogMessageParams::METHOD_NAME, None);
    record::<DocumentSymbolParams>(&mut out, DocumentSymbolParams::METHOD_NAME, None);
    record::<DocumentSymbol>(&mut out, b"", None);
    record::<InlayHintParams>(&mut out, InlayHintParams::METHOD_NAME, None);
    record::<InlayHint>(&mut out, b"", None);
    record::<DocumentFormattingParams>(&mut out, DocumentFormattingParams::METHOD_NAME, None);
    record::<DocumentRangeFormattingParams>(
        &mut out,
        DocumentRangeFormattingParams::METHOD_NAME,
        None,
    );
    record::<DocumentOnTypeFormattingParams>(
        &mut out,
        DocumentOnTypeFormattingParams::METHOD_NAME,
        None,
    );
    let inputs = [
        r#"C{"workDoneToken":"done","textDocument":{"uri":"u"},"position":{"line":3,"character":7},"context":{"triggerKind":2,"triggerCharacter":"."},"extra":0}"#,
        r#"C{"position":{"line":1,"character":2}}"#,
        r#"I{"rootUri":null,"rootPath":"a","workspaceFolders":[{"uri":"u","name":"project"}],"unknown":1}"#,
        r#"D{"name":"x","detail":"","kind":5,"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":3}},"selectionRange":{"start":{"line":0,"character":1},"end":{"line":0,"character":2}},"children":[{"name":"y","detail":"","kind":3,"range":{"start":{"line":1,"character":0},"end":{"line":1,"character":2}},"selectionRange":{"start":{"line":1,"character":0},"end":{"line":1,"character":2}},"children":[]}]}"#,
        r#"P{"label":[1,5],"documentation":{"kind":"markdown","value":"doc"}}"#,
        r#"P{"label":[1,2,3]}"#,
        r#"S{"settings":{"extra":[-1,null,"abc"]}}"#,
        r#"T{"textDocument":{"uri":"foo","version":2},"contentChanges":[{"text":"all"}]}"#,
    ];
    for line in inputs {
        let input = Some(&line[1..]);
        match line.as_bytes()[0] {
            b'C' => record::<CompletionParams>(&mut out, CompletionParams::METHOD_NAME, input),
            b'D' => record::<DocumentSymbol>(&mut out, b"", input),
            b'I' => record::<InitializeParams>(&mut out, InitializeParams::METHOD_NAME, input),
            b'P' => record::<ParameterInformation>(&mut out, b"", input),
            b'S' => record::<DidChangeConfigurationParams>(
                &mut out,
                DidChangeConfigurationParams::METHOD_NAME,
                input,
            ),
            b'T' => record::<DidChangeTextDocumentParams>(
                &mut out,
                DidChangeTextDocumentParams::METHOD_NAME,
                input,
            ),
            _ => unreachable!(),
        }
    }
    let mut child = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(inputs.join("\n").as_bytes())
        .unwrap();
    let native = child.wait_with_output().unwrap();
    assert!(native.status.success(), "{native:?}");
    let expected = String::from_utf8(native.stdout).unwrap();
    assert_eq!(out.lines().count(), expected.lines().count());
    for (rust, cpp) in out.lines().zip(expected.lines()) {
        assert_eq!(rust, cpp);
    }
}
