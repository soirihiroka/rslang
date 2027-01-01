// Compare signal text, exception classes, assertion modes and per-thread state
// against Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    diagnostic_sink::{DiagnosticSink, Severity},
    signal::{Signal, SignalType, get_last_signal_message, handle_assert, handle_signal},
};
use std::panic::{UnwindSafe, catch_unwind};

fn catch_signal(f: impl FnOnce() + UnwindSafe) -> Option<Signal> {
    catch_unwind(f)
        .err()
        .map(|error| *error.downcast::<Signal>().expect("unexpected panic type"))
}

#[test]
fn last_signal_is_per_thread_and_shared_with_fatal_diagnostics() {
    let error =
        catch_signal(|| handle_signal(SignalType::INVALID_OPERATION, Some(b"bad\0tail"))).unwrap();
    assert_eq!(
        error,
        Signal::InvalidOperation(b"invalid operation: bad".to_vec())
    );
    std::thread::spawn(|| {
        assert!(get_last_signal_message().is_empty());
        let error = catch_signal(|| handle_assert(None, Some(b"/a\\b/c.rs"), -7, true)).unwrap();
        assert_eq!(error.message(), b"assert failure: c.rs(-7): unknown assert");
        assert_eq!(get_last_signal_message(), error.message());
    })
    .join()
    .unwrap();
    assert_eq!(get_last_signal_message(), error.message());
    let abort = DiagnosticSink::new(None, None)
        .diagnose_raw(Severity::FATAL, b"raw cause")
        .unwrap_err();
    assert_eq!(get_last_signal_message(), abort.message);
    assert_eq!(abort.message, b"abort compilation: ");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native signal probe"]
fn signal_modes_match_slang() {
    use std::{env, fmt::Write, process::Command};
    // A fresh process keeps SLANG_ASSERT independent of parallel tests.
    if env::var_os("RSLANG_SIGNAL_CHILD").is_none() {
        let long = "x".repeat(64);
        for mode in [
            None,
            Some(""),
            Some("ReLeAsE-AsSeRt-OnLy"),
            Some("release-asserts-only"),
            Some("other"),
            Some(long.as_str()),
        ] {
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .env("RSLANG_SIGNAL_CHILD", "1")
                .env_remove("SLANG_ASSERT");
            if let Some(mode) = mode {
                command.env("SLANG_ASSERT", mode);
            }
            let child = command
                .args(["--exact", "signal_modes_match_slang", "--ignored"])
                .output()
                .unwrap();
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "{mode:?}: {}{}",
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );
        }
        return;
    }

    let native = Command::new(env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("signals")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut out = String::new();
    let mut emit = |kind: &str, msg: &[u8]| {
        out.push_str(kind);
        for part in [msg, &get_last_signal_message()] {
            out.push('\t');
            for byte in part {
                write!(out, "{byte:02x}").unwrap();
            }
        }
        out.push('\n');
    };
    emit("start", b"");
    let mut print = |result: Option<Signal>| match result {
        Some(Signal::InternalError(msg)) => emit("internal", &msg),
        Some(Signal::InvalidOperation(msg)) => emit("invalid", &msg),
        Some(Signal::AbortCompilation(msg)) => emit("abort", &msg),
        None => emit("return", b""),
    };
    for kind in [
        SignalType::UNEXPECTED,
        SignalType::UNIMPLEMENTED,
        SignalType::ASSERT_FAILURE,
        SignalType::UNREACHABLE,
        SignalType::INVALID_OPERATION,
        SignalType::ABORT_COMPILATION,
        SignalType(1234),
    ] {
        for message in [None, Some(b"".as_slice()), Some(b"text\xff\0tail")] {
            print(catch_signal(|| handle_signal(kind, message)));
        }
    }
    print(catch_signal(|| {
        handle_assert(Some(b"guard"), Some(b"a\\b/c\\source.cpp"), 45, false)
    }));
    print(catch_signal(|| {
        handle_assert(Some(b"guard"), Some(b"a\\b/c\\source.cpp"), -25, true)
    }));
    print(catch_signal(|| handle_assert(None, None, 0, true)));
    print(catch_signal(|| {
        handle_assert(Some(&[b'M'; 1200]), Some(b"source.cpp"), 123, true)
    }));
    print(catch_signal(|| {
        handle_assert(Some(b"guard"), Some(&[b'x'; 1030]), 7, true)
    }));
    let abort = DiagnosticSink::new(None, None)
        .diagnose_raw(Severity::FATAL, b"raw cause")
        .unwrap_err();
    emit("abort", &abort.message);
    assert_eq!(out, String::from_utf8(native.stdout).unwrap());
}
