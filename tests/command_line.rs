use std::{
    env,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
};

use rslang::{
    command_line::{CommandLine, ExecutableLocation, ExecutableLocationKind},
    command_line_args::{
        CommandLineArg, CommandLineArgs, CommandLineContext, CommandLineError, CommandLineReader,
        DownstreamArgs,
    },
    core_diagnostics::misc,
    diagnostic_sink::{DiagnosticSink, Severity},
};

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn write_input_bytes(out: &mut String, bytes: &[u8]) {
    if bytes.is_empty() {
        out.push_str(" -");
    } else {
        write!(out, " {}", hex(bytes)).unwrap();
    }
}

fn write_input_args(out: &mut String, args: &[&[u8]]) {
    write!(out, " {}", args.len()).unwrap();
    for arg in args {
        write_input_bytes(out, arg);
    }
}

fn write_arg(out: &mut String, arg: &CommandLineArg) {
    write!(out, "{}:{}", arg.loc.raw(), hex(&arg.value)).unwrap();
}

fn write_args(out: &mut String, args: &CommandLineArgs) {
    write!(out, "{}", args.arg_count()).unwrap();
    for arg in args {
        out.push(' ');
        write_arg(out, arg);
    }
    writeln!(out, "|{}", hex(&args.serialize())).unwrap();
}

fn write_sink(out: &mut String, sink: &DiagnosticSink) {
    writeln!(out, "{} {}", sink.error_count(), hex(sink.output())).unwrap();
}

fn write_command(
    input: &mut String,
    out: &mut String,
    mode: u32,
    first: &[u8],
    second: &[u8],
    args: &[&[u8]],
) {
    write!(input, "L {mode}").unwrap();
    write_input_bytes(input, first);
    write_input_bytes(input, second);
    write_input_args(input, args);
    input.push('\n');

    use ExecutableLocationKind::{Name, Path};
    let mut command = CommandLine::default();
    command.set_executable_location(match mode {
        0 => ExecutableLocation::default(),
        1 => ExecutableLocation::inferred(first),
        2 => ExecutableLocation::in_directory(first, second),
        3 => ExecutableLocation::new(Path, first),
        4 => ExecutableLocation::new(Name, first),
        _ => unreachable!(),
    });
    command.add_args(args.iter().copied());
    command.add_arg_if_not_found(first);
    let first_index = command
        .find_arg_index(first)
        .map_or(-1, |index| index as isize);
    let equal = ExecutableLocation::new(Name, first) == ExecutableLocation::new(Name, second);
    command.add_prefix_path_arg(b"-I", second, Some(b":tail"));
    writeln!(
        out,
        "{} {} {} {} {} {} {}",
        command.executable_location.kind as i32,
        command.arg_count(),
        first_index,
        u8::from(equal),
        hex(&command.executable_location.path_or_name),
        hex(&command.args_to_bytes()),
        hex(&command.to_bytes()),
    )
    .unwrap();
}

fn write_downstream(
    input: &mut String,
    out: &mut String,
    flags: u32,
    fatal: bool,
    original: &[&[u8]],
    extra: &[u8],
) {
    write!(input, "S {flags} {}", u8::from(fatal)).unwrap();
    write_input_args(input, original);
    write_input_bytes(input, extra);
    input.push('\n');

    let context = CommandLineContext::default();
    let manager = context.source_manager();
    let mut args = CommandLineArgs::new(context.clone());
    args.set_args(original);
    args.deserialize(extra);
    {
        let views = manager.source_views();
        let view = views.last().unwrap().read().unwrap();
        let range = view.range();
        let source = view.content().unwrap_or_default();
        writeln!(
            out,
            "{} {} {}",
            range.begin.raw(),
            range.end.raw(),
            hex(&source)
        )
        .unwrap();
    }
    write_args(out, &args);

    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    sink.set_flags(0);
    if fatal {
        sink.override_diagnostic_severity(
            misc::EXPECTED_ARGUMENT_FOR_OPTION.id,
            Severity::FATAL,
            None,
        );
    }
    let mut downstream = DownstreamArgs::new(context);
    let result = downstream.strip_downstream_args(&mut args, flags, Some(&mut sink));
    let status = match result {
        Ok(()) => "1",
        Err(CommandLineError::Invalid) => "0",
        Err(CommandLineError::Abort(_)) => "abort",
    };
    writeln!(out, "{status}").unwrap();
    write_args(out, &args);
    write_sink(out, &sink);
    for entry in &downstream.entries {
        write!(out, "{} ", hex(&entry.name)).unwrap();
        write_args(out, &entry.args);
    }
}

fn write_deserialize(
    input: &mut String,
    out: &mut String,
    initial: &[&[u8]],
    bytes: &[u8],
    expected: &[&[u8]],
) {
    input.push('D');
    write_input_args(input, initial);
    write_input_bytes(input, bytes);
    write_input_args(input, expected);
    input.push('\n');

    let mut args = CommandLineArgs::new(CommandLineContext::default());
    args.set_args(initial);
    args.deserialize(bytes);
    write_args(out, &args);
    writeln!(out, "{}", u8::from(args.has_args(expected))).unwrap();
}

fn write_reader(input: &mut String, out: &mut String, original: &[&[u8]]) {
    input.push('R');
    write_input_args(input, original);
    input.push('\n');

    let context = CommandLineContext::default();
    let mut sink = DiagnosticSink::new(Some(context.source_manager().clone()), None);
    sink.set_flags(0);
    let mut args = CommandLineArgs::new(context);
    args.set_args(original);
    {
        let mut reader = CommandLineReader::new(&mut args, Some(&mut sink));
        let first = reader.arg_and_advance();
        let second = reader.value_and_advance().to_vec();
        write_arg(out, &first);
        writeln!(
            out,
            " {} {} {}",
            hex(&second),
            reader.index(),
            reader.peek_loc().raw()
        )
        .unwrap();
        reader.remove_arg();
        reader.set_index(1);
        let last = reader.expect_arg().unwrap();
        out.push_str("1 ");
        write_arg(out, &last);
        let missing = reader.expect_value();
        writeln!(
            out,
            " {} {} {}",
            u8::from(missing.is_ok()),
            u8::from(reader.at_end()),
            reader.peek_loc().raw()
        )
        .unwrap();
    }
    write_args(out, &args);
    write_sink(out, &sink);
}

#[test]
#[ignore = "requires the command-line probe built by GitHub Actions"]
fn matches_pinned_command_line_and_downstream_args() {
    let executable = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let mut input = String::new();
    let mut expected = String::new();
    let commands: &[(u32, &[u8], &[u8], &[&[u8]])] = &[
        (0, b"", b"", &[]),
        (1, b"slangc", b"/tmp/a b", &[b"-h", b"a b", b""]),
        (
            1,
            b"./bin/slang tool",
            b"/tmp",
            &[b"\t", b"\n", b"'x'", b"\"x\""],
        ),
        (1, b"a\\b", b"foo\\bar", &[b"a\\ b", b"a\\\\ b", b"\"x y\""]),
        (2, b"a/b ", b"slangc", &[b"\xff", b"-target"]),
        (2, b"C:\\tools\\bin", b"slangc.exe", &[b"C:\\tools\\tmp"]),
        (2, b"a/b/", b"", &[]),
        (2, b"", b"slangc", &[b"x"]),
        (3, b"raw\0name", b"raw\0second", &[b"raw\0third"]),
        (4, b"c/d", b"c/d", &[b"c/d", b"c/d"]),
    ];
    for &(mode, first, second, args) in commands {
        write_command(&mut input, &mut expected, mode, first, second, args);
    }
    let scopes: &[(u32, bool, &[&[u8]], &[u8])] = &[
        (0, false, &[], b""),
        (0, false, &[b"hello world", b"", b"-target", b"spirv"], b""),
        (0, false, &[b"\"a b\"", b"-target", b"spirv"], b""),
        (
            0,
            false,
            &[b"-Xdxc", b"-Zi", b"input.slang", b"-Xdxc", b"-Od"],
            b"",
        ),
        (
            0,
            false,
            &[
                b"-Xdxc...",
                b"-Xlinker...",
                b"-l",
                b"-X.",
                b"-Od",
                b"-X.",
                b"tail",
            ],
            b"",
        ),
        (
            0,
            false,
            &[b"-Xdownstream...", b"open-ended", b"-Xlinker", b"-l"],
            b"",
        ),
        (0, false, &[b"-Xdxc...", b"-Xglslang...", b"oops"], b""),
        (0, false, &[b"-X."], b""),
        (0, false, &[b"-Xdxc"], b""),
        (0, true, &[b"-Xdxc"], b""),
        (0, false, &[b"-X"], b""),
        (0, false, &[b"-X...", b"-X."], b""),
        (0, false, &[b"-XNOPE", b"arg"], b""),
        (0, false, &[b"-Xdxc", b"-Zi", b"-XNOPE...", b"-X."], b""),
        (
            1,
            false,
            &[b"-Xcustom", b"x", b"-Xcustom...", b"a", b"b"],
            b"",
        ),
        (1, false, &[b"-Xtool..."], b"flag\n-X.\0tail\nkeep"),
        (1, false, &[], b"-X.\0tail"),
        (1, false, &[], b"-Xtool\0one\nx\n-Xtool\0two\ny\n"),
        (0, false, &[b"a\0b"], b"\n-Xdxc\nargument\0suffix\n"),
    ];
    for &(flags, fatal, args, extra) in scopes {
        write_downstream(&mut input, &mut expected, flags, fatal, args, extra);
    }
    let serialized: &[(&[&[u8]], &[u8], &[&[u8]])] = &[
        (&[], b"", &[]),
        (&[b"initial"], b"\n", &[b"initial", b""]),
        (
            &[b"a", b""],
            b"\n\nlast\r\n",
            &[b"a", b"", b"", b"", b"last\r"],
        ),
        (&[], b"tool\0suffix\nlast", &[b"tool", b"last"]),
        (&[], b"tool\0suffix\nlast", &[b"tool", b"different"]),
    ];
    for &(initial, bytes, args) in serialized {
        write_deserialize(&mut input, &mut expected, initial, bytes, args);
    }
    write_reader(&mut input, &mut expected, &[b"-option", b"a b", b"discard"]);
    let mut child = Command::new(executable)
        .arg("command-line")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let native = child.wait_with_output().unwrap();
    assert!(
        native.status.success(),
        "native probe failed: {}",
        native.status
    );
    writer.join().unwrap().unwrap();
    let native = String::from_utf8(native.stdout).unwrap();
    let actual: Vec<_> = native.lines().collect();
    let expected: Vec<_> = expected.lines().collect();
    assert_eq!(
        actual.len(),
        expected.len(),
        "command-line output row count"
    );
    let differences: Vec<_> = actual
        .iter()
        .zip(&expected)
        .enumerate()
        .filter_map(|(index, (native, rust))| (native != rust).then_some((index + 1, native, rust)))
        .take(12)
        .collect();
    assert!(
        differences.is_empty(),
        "command-line differences (line, native, Rust) {differences:#?}"
    );
}

#[test]
fn argument_locations_follow_the_allocated_source_view() {
    let context = CommandLineContext::default();
    let manager = context.source_manager().clone();
    let mut args = CommandLineArgs::new(context);
    args.set_args([b"a b".as_slice(), b"c"].into_iter().inspect(|_| {
        manager.allocate_source_range(0);
    }));
    let view = manager.find_source_view(args[0].loc).unwrap();
    let view = view.read().unwrap();
    assert_eq!(args[0].loc, view.range().begin);
    assert_eq!(args[1].loc, view.range().begin.offset(6));
    assert_eq!(view.content().unwrap().as_ref(), b"\"a b\" c ");
}
