// Wire parity with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    diagnostic_sink::DiagnosticSink,
    include_system::OK,
    json_native::{Conversion, ConversionError, NativeJson, NativeStringSlice},
    json_rpc::*,
    json_value::{JsonContainer, JsonKind, JsonValue},
    source_loc::SourceManager,
    test_server_protocol::*,
};
use std::{
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

fn context() -> (JsonContainer, DiagnosticSink) {
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    sink.set_flags(0);
    (JsonContainer::new(Some(manager)), sink)
}

#[test]
fn method_order_and_notification_defaults() {
    let (mut container, mut sink) = context();
    let call = Call {
        method: NativeStringSlice(QuitArgs::METHOD_NAME.to_vec()),
        ..Default::default()
    };
    assert!(call.is_valid());
    let encoded = convert_to_json(&call, &mut sink).unwrap();
    let root = parse_json(&encoded, &mut container, &mut sink).unwrap();
    assert_eq!(get_message_type(&container, &root), MessageType::Call);
    assert_eq!(get_id(&container, &root).kind(), JsonKind::Invalid);
    assert_eq!(container.get_object(&root).len(), 2);
    for (msg, kind) in [
        (
            br#"{"method":"x","error":null}"#.as_slice(),
            MessageType::Call,
        ),
        (br#"{"error":null,"method":"x"}"#, MessageType::Error),
        (
            br#"{"id":null,"result":false,"method":"x"}"#,
            MessageType::Result,
        ),
    ] {
        let root = parse_json(msg, &mut container, &mut sink).unwrap();
        assert_eq!(get_message_type(&container, &root), kind);
        assert_eq!(
            is_id_ok(&get_id(&container, &root)),
            kind != MessageType::Result
        );
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::new();
    for b in bytes {
        write!(output, "{b:02x}").unwrap();
    }
    output
}
fn status<T>(result: &Conversion<T>) -> i32 {
    match result {
        Ok(_) => OK,
        Err(ConversionError::Status(code)) => *code,
        Err(ConversionError::Abort(err)) => panic!("{err:?}"),
    }
}

fn record<T: NativeJson + Default>(
    out: &mut String,
    container: &mut JsonContainer,
    sink: &mut DiagnosticSink,
    root: &JsonValue,
    valid: Option<fn(&T) -> bool>,
) {
    let mut value = T::default();
    let read = convert_to_native(container, root, sink, &mut value);
    write!(out, " {}", status(&read)).unwrap();
    if read.is_err() {
        return;
    }
    let result = if let Some(valid) = valid {
        write!(out, " {}", u8::from(valid(&value))).unwrap();
        encode_in(container, &value, sink)
    } else {
        convert_to_json(&value, sink)
    };
    write!(
        out,
        " {} {}",
        status(&result),
        hex(&result.unwrap_or_default())
    )
    .unwrap();
}

#[test]
#[ignore = "requires pinned JSON-RPC and test-server probe"]
fn rpc_wire_values_and_diagnostics_match_slang() {
    let inputs = [
        r#"r{"jsonrpc":"2.0","me\u0074hod":"escaped","id":"x"}"#,
        r#"r{"jsonrpc":"2.0","result":1,"result":2}"#,
        r#"r{"jsonrpc":"2.0","method":"notify","extra":1}"#,
        r#"r{"jsonrpc":"2.0","method":"x","params":[false,{"k":"v"}],"id":-7}"#,
        r#"r{"jsonrpc":"2.0","method":"a","id":"text","id":1}"#,
        r#"r{"jsonrpc":"2.0","method":"x","error":null,"result":true}"#,
        r#"r{"jsonrpc":"2.0","method":"","id":1.5}"#,
        r#"r{"jsonrpc":"1.0","method":"x","params":1,"id":null}"#,
        r#"r{"method":"missing version"}"#,
        r#"r{"jsonrpc":"2.0","result":null,"id":false}"#,
        r#"r{"jsonrpc":"2.0","result":{"x":[1,2,3]},"id":"abc"}"#,
        r#"r{"jsonrpc":"2.0","result":0,"method":"x"}"#,
        r#"r{"jsonrpc":"2.0","error":{"code":-32601,"message":"bad"},"data":{"why":0},"id":3}"#,
        r#"r{"jsonrpc":"2.0","error":{"code":0,"message":"test"}}"#,
        r#"r{"jsonrpc":"2.0","error":{"code":1,"message":"test","extra":0}}"#,
        r#"r{"jsonrpc":"2.0","error":{"code":-32000},"id":[]}"#,
        r#"r{"id":{},"unused":"ok"}"#,
        "rnull",
        "r[]",
        "r{",
        "r",
        r#"u{"moduleName":"unit","testName":"m","enabledApis":4294967295,"enableDebugLayers":true}"#,
        r#"u{"moduleName":"unit","testName":"m","enabledApis":-1}"#,
        r#"t{"toolName":"render-test","args":["a b","-x","\n","λ"]}"#,
        r#"t{"toolName":"slangc","args":[],"unknown":null}"#,
        r#"x{"stdOut":"ok","stdError":"","debugLayer":"dbg","result":-1,"returnCode":7}"#,
    ];
    let mut out = String::new();
    for key in [
        JSON_RPC,
        VERSION,
        ID,
        ExecuteUnitTestArgs::METHOD_NAME,
        ExecuteToolTestArgs::METHOD_NAME,
        QuitArgs::METHOD_NAME,
    ] {
        writeln!(out, "{}", hex(key)).unwrap();
    }
    for line in inputs {
        let (mut c, mut sink) = context();
        let parsed = parse_json(&line.as_bytes()[1..], &mut c, &mut sink);
        write!(out, "{}", status(&parsed)).unwrap();
        if let Ok(root) = parsed {
            let ty = get_message_type(&c, &root);
            let id = get_id(&c, &root);
            write!(
                out,
                " {} {} {}",
                ty as i32,
                id.kind() as i32,
                u8::from(is_id_ok(&id))
            )
            .unwrap();
            match line.as_bytes()[0] {
                b'u' => record::<ExecuteUnitTestArgs>(&mut out, &mut c, &mut sink, &root, None),
                b't' => record::<ExecuteToolTestArgs>(&mut out, &mut c, &mut sink, &root, None),
                b'x' => record::<ExecutionResult>(&mut out, &mut c, &mut sink, &root, None),
                _ => match ty {
                    MessageType::Call => {
                        record::<Call>(&mut out, &mut c, &mut sink, &root, Some(Call::is_valid))
                    }
                    MessageType::Error => record::<ErrorResponse>(
                        &mut out,
                        &mut c,
                        &mut sink,
                        &root,
                        Some(ErrorResponse::is_valid),
                    ),
                    MessageType::Result => record::<ResultResponse>(
                        &mut out,
                        &mut c,
                        &mut sink,
                        &root,
                        Some(ResultResponse::is_valid),
                    ),
                    _ => {}
                },
            }
        }
        writeln!(out, " {} {}", sink.error_count(), hex(sink.output())).unwrap();
    }
    let mut child = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("json-rpc")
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
    for (i, (rust, cpp)) in out.lines().zip(expected.lines()).enumerate() {
        assert_eq!(rust, cpp, "input {:?}", i.checked_sub(6).map(|j| inputs[j]));
    }
}

#[test]
#[should_panic(expected = "must share a source manager")]
fn rejects_unrelated_lexeme_storage() {
    let (mut container, _) = context();
    let (_, mut sink) = context();
    let _ = parse_json(br#"{"method":"lookup"}"#, &mut container, &mut sink);
}
