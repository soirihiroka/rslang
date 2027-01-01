// Child process parity with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
// Count, reflect and HTTP cases follow tools/slang-unit-test/unit-test-process.cpp.
use rslang::{
    command_line::CommandLine,
    include_system::{FAIL, OK},
    process_util::{ExecuteResult, Process, execute, read_until_termination_bytes},
    stream::StdStreamType::{ErrorOut, In, Out},
};
use std::{env, fmt::Write, path::Path};

fn command(path: &Path, args: &[&str]) -> CommandLine {
    let mut command = CommandLine::default();
    command
        .executable_location
        .set_path(path.to_str().unwrap().as_bytes());
    for arg in args {
        command.add_arg(arg.as_bytes());
    }
    command
}

#[test]
fn clocks_streams_and_missing_executable() {
    let before = Process::clock_tick();
    Process::sleep_current_thread(2);
    assert!(Process::clock_frequency() > 0 && Process::clock_tick() > before);
    assert_eq!(Process::id(), std::process::id());
    assert!(Process::std_stream(Out).unwrap().can_write());
    assert!(Process::std_stream(ErrorOut).unwrap().can_write());
    assert!(matches!(
        Process::create(
            &command(Path::new("missing-directory/rslang-no-exe"), &[]),
            0
        ),
        Err(FAIL)
    ));
}

fn hex(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
}

#[test]
#[ignore = "requires the process-child fixture"]
fn process_contract() {
    let helper = env::var_os("RSLANG_PROCESS_CHILD").unwrap();
    let path = Path::new(&helper);
    let mut first = Process::create(&command(path, &["eof"]), 0).unwrap();
    let mut sibling = Process::create(&command(path, &["wait"]), 0).unwrap();
    first.stream(In).unwrap().close();
    let received_eof = first.wait_for_termination(5000);
    sibling.kill(0);
    assert!(received_eof);
    assert_eq!(first.return_value(), 0);
    #[cfg(unix)]
    {
        let mut result = ExecuteResult::default();
        assert_eq!(execute(&command(path, &["closed-parent"]), &mut result), OK);
        assert_eq!(
            result.result_code,
            0,
            "{:?}",
            String::from_utf8_lossy(result.standard_error.bytes())
        );
    }
    let mut trace = String::new();
    let mut result = ExecuteResult::default();
    let status = execute(&command(path, &["emit"]), &mut result);
    assert_eq!(status, OK);
    assert_eq!(result.result_code, if cfg!(windows) { 255 } else { -1 });
    assert_eq!(result.standard_output.bytes(), b"a\nb\nc\nd\0x");
    assert_eq!(result.standard_error.bytes(), b"error\n");
    write!(trace, "{status} {} ", result.result_code).unwrap();
    hex(&mut trace, result.standard_output.bytes());
    trace.push(' ');
    hex(&mut trace, result.standard_error.bytes());
    trace.push('\n');
    for mode in ["echo", "unreadable", "locale", "emit"] {
        if cfg!(windows) && mode == "locale" {
            continue;
        }
        let flags = if mode == "unreadable" {
            Process::UNREADABLE_STDIN | Process::DISABLE_STD_ERR_REDIRECTION
        } else {
            Process::ATTACH_DEBUGGER
        };
        let mut p = Process::create(&command(path, &[mode, "a b"]), flags).unwrap();
        let input = p.stream(In).is_some();
        let error = p.stream(ErrorOut).is_some();
        assert_eq!((input, error), (mode != "unreadable", mode != "unreadable"));
        write!(trace, "{}{} ", u8::from(input), u8::from(error)).unwrap();
        if mode == "echo" {
            let status = p.stream(In).unwrap().write(b"a\0bc");
            assert_eq!(status, OK);
            write!(trace, "{status} ").unwrap();
        }
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = read_until_termination_bytes(&mut p, Some(&mut out), Some(&mut err));
        assert_eq!(status, OK);
        assert!(p.is_terminated());
        assert_eq!(p.termination_signal(), 0);
        match mode {
            "echo" => assert_eq!(out, b"a\0bca b"),
            "unreadable" => assert_eq!(out, b"unreadable"),
            "locale" => assert_eq!(out, b"C"),
            "emit" => {
                assert_eq!(out, b"a\r\nb\n\rc\rd\0x");
                assert_eq!(err, b"error\r\n");
            }
            _ => unreachable!(),
        }
        write!(
            trace,
            "{status} {} {} ",
            p.return_value(),
            p.termination_signal()
        )
        .unwrap();
        hex(&mut trace, &out);
        trace.push(' ');
        hex(&mut trace, &err);
        trace.push('\n');
    }
    for force in [false, true] {
        let mut p = Process::create(&command(path, &["wait"]), 0).unwrap();
        let immediate = p.wait_for_termination(0);
        assert!(!immediate);
        if force {
            p.kill(73);
        } else {
            p.terminate(73);
        }
        let exited = p.wait_for_termination(5000);
        assert!(exited);
        if force || cfg!(windows) {
            assert_eq!(p.return_value(), 73);
            assert_eq!(p.termination_signal(), 0);
        }
        #[cfg(unix)]
        if !force {
            assert_eq!(p.termination_signal(), libc::SIGTERM);
            assert_eq!(p.return_value(), -1);
        }
        writeln!(
            trace,
            "{} {} {} {}",
            u8::from(immediate),
            u8::from(exited),
            p.return_value(),
            p.termination_signal()
        )
        .unwrap();
    }
    #[cfg(target_os = "linux")]
    {
        let native = std::process::Command::new(env::var_os("SLANG_LEXER_PROBE").unwrap())
            .arg("process")
            .arg(path)
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(trace, String::from_utf8(native.stdout).unwrap());
    }
}

#[cfg(unix)]
#[test]
fn name_lookup_sigpipe_default_and_discard() {
    let mut cmd = CommandLine::default();
    cmd.executable_location.set_name(b"sh");
    cmd.add_arg(b"-c".as_slice());
    cmd.add_arg(b"printf out; printf err >&2; kill -PIPE $$".as_slice());
    let mut child = Process::create(&cmd, 0).unwrap();
    let mut out = b"prefix".to_vec();
    assert_eq!(
        read_until_termination_bytes(&mut child, Some(&mut out), None),
        OK
    );
    assert_eq!(out, b"prefixout");
    assert_eq!(child.termination_signal(), libc::SIGPIPE);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned upstream test-process"]
fn count_crash_and_reflect() {
    use rslang::{process_util::read_until_termination, stream::StreamUtil};
    let helper = env::var_os("SLANG_TEST_PROCESS").unwrap();
    let path = Path::new(&helper);
    for n in [1, 10, 1000, 10000, 100000] {
        for crash in [false, true] {
            let mut cmd = command(path, &["count", &n.to_string()]);
            if crash {
                cmd.add_arg((n / 2).to_string().into_bytes());
            }
            let mut p = Process::create(&cmd, Process::ATTACH_DEBUGGER).unwrap();
            let mut result = ExecuteResult::default();
            assert_eq!(read_until_termination(&mut p, &mut result), OK);
            let mut expected = String::new();
            for i in 0..if crash { n / 2 + 1 } else { n } {
                writeln!(expected, "{i}").unwrap();
            }
            assert_eq!(result.standard_output.bytes(), expected.as_bytes());
            assert_eq!(p.termination_signal() != 0, crash);
        }
    }
    let mut p = Process::create(&command(path, &["reflect"]), Process::ATTACH_DEBUGGER).unwrap();
    let mut data = Vec::new();
    let mut expected = String::new();
    for i in 0..10000 {
        assert_eq!(StreamUtil::read(p.stream(Out).unwrap(), 0, &mut data), OK);
        let line = format!("{i} Hello {i}\n");
        assert_eq!(p.stream(In).unwrap().write(line.as_bytes()), OK);
        expected.push_str(&line);
    }
    assert_eq!(p.stream(In).unwrap().write(b"end\n"), OK);
    assert_eq!(p.stream(In).unwrap().flush(), OK);
    assert_eq!(
        read_until_termination_bytes(&mut p, Some(&mut data), None),
        OK
    );
    assert_eq!(data, expected.as_bytes());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned upstream test-process"]
fn packet_reflect_and_peer_crash() {
    use rslang::{http::HttpPacketConnection, random_generator, stream::BufferedReadStream};
    let helper = env::var_os("SLANG_TEST_PROCESS").unwrap();
    for mode in ["http-reflect", "http-crash"] {
        let mut p = Process::create(
            &command(Path::new(&helper), &[mode]),
            Process::ATTACH_DEBUGGER,
        )
        .unwrap();
        let reader = BufferedReadStream::new(p.take_stream(Out));
        let mut conn = HttpPacketConnection::new(reader, p.stream(In).unwrap());
        if mode == "http-crash" {
            assert_eq!(conn.write(b"ping"), OK);
            assert_eq!(conn.wait_for_result(1000), FAIL);
            assert!(!conn.has_content());
        } else {
            let mut generator = random_generator::create(10000);
            for _ in 0..100 {
                let mut data = vec![0; generator.next_int32_up_to(8192) as usize];
                generator.next_data(&mut data);
                assert_eq!(conn.write(&data), OK);
                assert_eq!(conn.wait_for_result(5000), OK);
                assert_eq!(conn.content(), data);
                conn.consume_content();
            }
            assert_eq!(conn.write(b"end"), OK);
        }
        drop(conn);
        assert!(p.wait_for_termination(5000));
    }
}

#[test]
#[ignore = "requires the process-child fixture"]
fn rpc_connection_uses_std_streams_and_quits_before_termination() {
    use rslang::{
        http::HttpPacketConnection,
        json_rpc_connection::{CallStyle, JsonRpcConnection, ReadError},
        json_value::JsonValue,
        stream::BufferedReadStream,
    };
    let helper = env::var_os("RSLANG_PROCESS_CHILD").unwrap();
    let mut child = Process::create(&command(Path::new(&helper), &["rpc"]), 0).unwrap();
    let reader = BufferedReadStream::new(child.take_stream(Out));
    let writer = child.take_stream(In).unwrap();
    let mut rpc = JsonRpcConnection::new(
        HttpPacketConnection::owned(reader, writer),
        CallStyle::Default,
        Some(child),
    );
    assert!(rpc.is_active());
    assert!(rpc.wait_for_result(0).is_err());
    assert_eq!(rpc.read_error(), ReadError::None);
    rpc.send_call(b"ping", &JsonValue::integer(5, Default::default()))
        .unwrap();
    rpc.wait_for_result(5000).unwrap();
    let mut value = 0i32;
    rpc.get_message(&mut value).unwrap();
    assert_eq!(value, 42);
    let mut child = rpc.disconnect().unwrap();
    assert!(child.is_terminated());
    assert_eq!(child.return_value(), 17);
    assert!(rpc.disconnect().is_none());
}
