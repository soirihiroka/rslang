// Connection traces and upstream JSONRPCReadErrorClassification from
// tools/slang-unit-test/unit-test-process.cpp at 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    http::HttpPacketConnection,
    include_system::OK,
    json_native::{Conversion, ConversionError, NativeString},
    json_rpc::{Call, ErrorCode, ErrorResponse, MessageType},
    json_rpc_connection::{CallStyle, JsonRpcConnection, ReadError},
    json_value::JsonValue,
    stream::{BufferedReadStream, FileAccess, MemoryStream, OwnedMemoryStream},
    test_server_protocol::ExecuteToolTestArgs,
};
use std::{
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

fn connection<'a>(bytes: &'a [u8], output: &'a mut OwnedMemoryStream) -> JsonRpcConnection<'a> {
    let reader = BufferedReadStream::new(Some(Box::new(MemoryStream::borrowed(
        bytes,
        FileAccess::Read,
    ))));
    JsonRpcConnection::new(
        HttpPacketConnection::new(reader, output),
        CallStyle::Default,
        None,
    )
}
fn packets(values: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for v in values {
        write!(bytes, "Content-Length: {}\r\n\r\n{v}", v.len()).unwrap();
    }
    bytes
}

#[test]
fn read_error_classification() {
    for (input, success, reason) in [
        (
            b"Content-Length: nope\r\n\r\n".as_slice(),
            false,
            ReadError::Protocol,
        ),
        (b"Content-Length: 1\r\n\r\n{", true, ReadError::Protocol),
        (
            b"Content-Length: 4\r\n\r\nabc",
            false,
            ReadError::ConnectionClosed,
        ),
    ] {
        let mut output = OwnedMemoryStream::new(FileAccess::Write);
        let mut rpc = connection(input, &mut output);
        assert_eq!(rpc.wait_for_result(10).is_ok(), success);
        assert!(!rpc.has_message());
        assert_eq!(rpc.read_error(), reason);
    }
}

#[test]
fn persistent_id_survives_buffer_reset_and_eof_clears_the_root() {
    let bytes = packets(&[
        r#"{"jsonrpc":"2.0","result":1,"id":"first"}"#,
        r#"{"jsonrpc":"2.0","result":2,"id":2}"#,
    ]);
    let mut output = OwnedMemoryStream::new(FileAccess::Write);
    let mut rpc = connection(&bytes, &mut output);
    rpc.wait_for_result(100).unwrap();
    let id = rpc.persistent_value(&rpc.current_message_id());
    rpc.try_read_message().unwrap();
    let mut value = 0i32;
    rpc.get_message(&mut value).unwrap();
    assert_eq!(value, 2);
    assert_eq!(id.string(), b"first");
    assert!(rpc.wait_for_result(100).is_err());
    assert_eq!(rpc.read_error(), ReadError::ConnectionClosed);
    assert!(rpc.get_message_or_send_error(&mut value).is_err());
    assert!(!rpc.has_message());
    rpc.disconnect();
    assert!(!rpc.is_active());
    assert!(rpc.underlying_connection().is_none());
}

fn hex(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
}
fn log(out: &mut String, result: Conversion) {
    let status = match result {
        Ok(()) => OK,
        Err(ConversionError::Status(code)) => code,
        Err(ConversionError::Abort(e)) => panic!("{e:?}"),
    };
    write!(out, "{status} ").unwrap();
}
fn trace(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut output = OwnedMemoryStream::new(FileAccess::Write);
    let mut rpc = connection(bytes, &mut output);
    let tool = ExecuteToolTestArgs {
        tool_name: NativeString(b"probe".to_vec()),
        args: vec![NativeString(b"-O2".to_vec())],
    };
    let id = JsonValue::integer(12, Default::default());
    log(&mut out, rpc.send_call(b"notify", &JsonValue::default()));
    log(
        &mut out,
        rpc.send_call_with_args(CallStyle::Default, b"tool", &tool, &id),
    );
    log(
        &mut out,
        rpc.send_call_with_args(CallStyle::Object, b"tool", &tool, &id),
    );
    log(&mut out, rpc.send_result(&tool, &id));
    log(&mut out, rpc.send_null_result(&id));
    log(
        &mut out,
        rpc.send_error_message(ErrorCode::InvalidParams, b"invalid", &id),
    );
    out.push('\n');
    for i in 0..4 {
        log(
            &mut out,
            if i == 1 {
                rpc.try_read_message()
            } else {
                rpc.wait_for_result(100)
            },
        );
        let ty = rpc.message_type();
        write!(
            out,
            "{} {} {} {} ",
            rpc.read_error() as i32,
            u8::from(rpc.has_message()),
            ty as i32,
            u8::from(rpc.is_active())
        )
        .unwrap();
        if rpc.has_message() {
            let key = rpc.current_message_id();
            write!(out, "{} ", key.kind() as i32).unwrap();
            match ty {
                MessageType::Call => {
                    let mut call = Call::default();
                    log(&mut out, rpc.get_rpc_or_send_error(&mut call));
                    let mut args = ExecuteToolTestArgs::default();
                    match call.method.0.as_slice() {
                        b"wrap" => {
                            log(
                                &mut out,
                                rpc.check_array_object_wrap(&call.params, &mut args, &key),
                            );
                            log(&mut out, rpc.send_result(&args, &key));
                        }
                        b"tool" => {
                            log(
                                &mut out,
                                rpc.to_native_args_or_send_error(&call.params, &mut args, &key),
                            );
                            log(&mut out, rpc.send_result(&args, &key));
                        }
                        b"validate" => log(
                            &mut out,
                            rpc.to_valid_native_or_send_error(
                                &call.params,
                                &mut Call::default(),
                                &key,
                                Call::is_valid,
                            ),
                        ),
                        _ => {}
                    }
                }
                MessageType::Result => {
                    let mut value = -1i32;
                    log(&mut out, rpc.get_message_or_send_error(&mut value));
                    write!(out, "{value} ").unwrap();
                }
                _ => log(
                    &mut out,
                    rpc.get_rpc_or_send_error(&mut ErrorResponse::default()),
                ),
            }
        }
        write!(out, "{} ", rpc.sink().error_count()).unwrap();
        hex(&mut out, rpc.sink().output());
        out.push('\n');
    }
    drop(rpc);
    hex(&mut out, output.contents());
    out.push('\n');
    out
}

#[test]
#[ignore = "requires pinned native connection probe"]
fn packets_status_and_error_responses_match_slang() {
    for bytes in [
        packets(&[
            r#"{"jsonrpc":"2.0","method":"tool","params":["run",["x"]],"id":"a"}"#,
            r#"{"jsonrpc":"2.0","method":"tool","params":{"toolName":"run","args":[]},"id":2}"#,
            r#"{"jsonrpc":"2.0","result":42,"id":3}"#,
        ]),
        packets(&[
            "{",
            r#"{"jsonrpc":"2.0","method":"wrap","params":[{"toolName":"run","args":["a"]}],"id":5}"#,
            r#"{"jsonrpc":"2.0","method":"wrap","params":[],"id":5}"#,
            r#"{"jsonrpc":"2.0","method":"validate","params":{"jsonrpc":"2.0","method":""},"id":6}"#,
        ]),
        packets(&[
            r#"{"jsonrpc":"2.0","method":"tool","params":["only"],"id":7}"#,
            r#"{"jsonrpc":"2.0","method":"tool","params":{"toolName":"run"},"id":8}"#,
            r#"{"result":0,"id":9}"#,
            r#"{"id":10}"#,
        ]),
        b"Content-Length: nope\r\n\r\n".to_vec(),
        b"Content-Length: 4\r\n\r\nabc".to_vec(),
    ] {
        let mut child = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
            .arg("rpc-connection")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        let native = child.wait_with_output().unwrap();
        assert!(native.status.success(), "{native:?}");
        let native = String::from_utf8(native.stdout).unwrap();
        assert_eq!(
            trace(&bytes),
            native,
            "{:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
}

#[test]
fn failed_stream_and_failed_error_reply_preserve_distinct_read_errors() {
    let reader = BufferedReadStream::new(Some(Box::new(MemoryStream::borrowed(
        &[],
        FileAccess::Write,
    ))));
    let mut sink = OwnedMemoryStream::new(FileAccess::Read);
    {
        let mut rpc = JsonRpcConnection::new(
            HttpPacketConnection::new(reader, &mut sink),
            CallStyle::Object,
            None,
        );
        assert!(rpc.try_read_message().is_err());
        assert_eq!(rpc.read_error(), ReadError::Transport);
    }
    let mut rpc = connection(b"Content-Length: 1\r\n\r\n{", &mut sink);
    assert!(rpc.wait_for_result(100).is_err());
    assert_eq!(rpc.read_error(), ReadError::Protocol);
}

#[test]
fn fatal_parse_diagnostic_leaves_the_packet_available_for_retry() {
    use rslang::{diagnostic_sink::Severity, json_diagnostics::UNEXPECTED_CHARACTER};
    let mut output = OwnedMemoryStream::new(FileAccess::Write);
    let mut rpc = connection(b"Content-Length: 1\r\n\r\n@", &mut output);
    let info = &UNEXPECTED_CHARACTER;
    rpc.sink()
        .override_diagnostic_severity(info.id, Severity::FATAL, Some(info));
    assert!(matches!(
        rpc.wait_for_result(100),
        Err(ConversionError::Abort(_))
    ));
    assert!(rpc.underlying_connection().unwrap().has_content());
    rpc.sink()
        .override_diagnostic_severity(info.id, info.severity, Some(info));
    rpc.try_read_message().unwrap();
    assert_eq!(rpc.read_error(), ReadError::Protocol);
    assert!(!rpc.underlying_connection().unwrap().has_content());
}
