use std::{env, fmt::Write, process::Command, sync::Barrier, thread};

use rslang::{
    include_system::{CANNOT_OPEN, FAIL, OK, SlangResult},
    io,
    stream::{
        BufferedReadStream, FileAccess, FileMode, FileShare, FileStream, MemoryStreamBase,
        OwnedMemoryStream, SeekOrigin, StdStreamType, Stream, StreamBufferStyle, StreamUtil,
    },
};

fn hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn bit(value: bool) -> u8 {
    u8::from(value)
}

fn row(output: &mut String, stream: &mut dyn Stream, length: usize) {
    let mut bytes = vec![0; length];
    let mut count = 0;
    let result = stream.read(&mut bytes, &mut count);
    write!(
        output,
        "{result}:{count}:{}:{}:",
        stream.position(),
        bit(stream.is_end()),
    )
    .unwrap();
    hex(output, &bytes[..count.min(12)]);
    if count > 12 {
        hex(output, &bytes[count - 4..count]);
    }
    output.push('\n');
}

fn memory(output: &mut String) {
    use SeekOrigin::{Current, End, Start};
    let mut stream = MemoryStreamBase::borrowed(b"a\0bcd", FileAccess::Read);
    writeln!(
        output,
        "{}:{}:{}:{}",
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.flush(),
        stream.write(b"a")
    )
    .unwrap();
    for length in [2, 6, 0, 1] {
        row(output, &mut stream, length);
    }
    for (origin, offset, length) in [(End, -2, 1), (Current, -100, 3), (Start, 100, 1)] {
        stream.seek(origin, offset);
        row(output, &mut stream, length);
    }

    let mut owned = OwnedMemoryStream::new(FileAccess::ReadWrite);
    owned.set_content(b"ad");
    owned.seek(Start, 1);
    let status = owned.write(b"bc");
    write!(output, "{status}:{}:{}:", owned.position(), owned.flush()).unwrap();
    hex(output, owned.contents());
    output.push('\n');
    let mut replacement = b"q".to_vec();
    owned.swap_contents(&mut replacement);
    hex(output, &replacement);
    let position = owned.position();
    let short = owned.read_exactly(&mut [0; 2]);
    writeln!(
        output,
        ":{position}:{short}:{}:{}",
        owned.position(),
        bit(owned.is_end())
    )
    .unwrap();
    row(output, &mut owned, 1);
    owned.close();
    writeln!(
        output,
        "{}:{}:{}",
        bit(owned.can_read()),
        bit(owned.can_write()),
        owned.flush()
    )
    .unwrap();
}

fn buffered(output: &mut String) {
    use SeekOrigin::{Current, Start};
    let data: Vec<u8> = (0..2800).map(|index| (index * 17) as u8).collect();
    let memory = MemoryStreamBase::borrowed(&data, FileAccess::Read);
    let mut stream = BufferedReadStream::new(Some(Box::new(memory)));
    let first = stream.read_until_contains(4);
    writeln!(
        output,
        "{first}:{}:{}:{}",
        stream.buffered().len(),
        stream.position(),
        bit(stream.is_source_end())
    )
    .unwrap();
    stream.buffered_mut()[2] = b'Z';
    stream.consume(1);
    let skipped = stream.seek(Current, 1);
    writeln!(
        output,
        "{skipped}:{}:{}",
        stream.buffered().len(),
        stream.position()
    )
    .unwrap();
    row(output, &mut stream, 14);
    stream.seek(Start, 6);
    row(output, &mut stream, 1100);
    row(output, &mut stream, 0);
    stream.close();
    writeln!(
        output,
        "{}:{}:{}:{}:{}:{}:{}",
        bit(stream.is_source_end()),
        bit(stream.is_end()),
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.buffered().len(),
        stream.flush(),
        stream.write(b"A"),
    )
    .unwrap();
    row(output, &mut stream, 1300);
    row(output, &mut stream, 3);
}

enum FirstRead {
    Pause,
    Fail,
    PartialFail(u8),
}

struct ScriptedRead {
    memory: MemoryStreamBase<'static>,
    first: Option<FirstRead>,
}

impl ScriptedRead {
    fn new(first: FirstRead) -> Self {
        let contents: &[u8] = if matches!(first, FirstRead::PartialFail(_)) {
            b"abcdef"
        } else {
            b"yes"
        };
        Self {
            memory: MemoryStreamBase::borrowed(contents, FileAccess::Read),
            first: Some(first),
        }
    }
}

impl Stream for ScriptedRead {
    fn position(&mut self) -> i64 {
        self.memory.position()
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        self.memory.seek(origin, offset)
    }

    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        match self.first.take() {
            Some(FirstRead::Pause) => {
                *count = 0;
                OK
            }
            Some(FirstRead::Fail) => {
                bytes.fill(b'!');
                *count = bytes.len();
                FAIL
            }
            Some(FirstRead::PartialFail(fail_at)) => {
                let length = bytes.len().min(3);
                let result = self.memory.read(&mut bytes[..length], count);
                if fail_at == 0 {
                    FAIL
                } else {
                    self.first = Some(FirstRead::PartialFail(fail_at - 1));
                    result
                }
            }
            None => self.memory.read(bytes, count),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        self.memory.write(bytes)
    }

    fn is_end(&self) -> bool {
        self.memory.is_end()
    }

    fn can_read(&self) -> bool {
        self.memory.can_read()
    }

    fn can_write(&self) -> bool {
        self.memory.can_write()
    }

    fn close(&mut self) {
        self.memory.close();
    }

    fn flush(&mut self) -> SlangResult {
        self.memory.flush()
    }
}

fn utilities(output: &mut String) {
    for fail_at in [0, 1] {
        let raw = ScriptedRead::new(FirstRead::PartialFail(fail_at));
        let mut stream = BufferedReadStream::new(Some(Box::new(raw)));
        row(output, &mut stream, 8);
        writeln!(output, "{}", stream.buffered().len()).unwrap();
    }

    let mut paused = ScriptedRead::new(FirstRead::Pause);
    let mut bytes = b"[".to_vec();
    let first = StreamUtil::read_or_discard(&mut paused, 2, Some(&mut bytes));
    writeln!(output, "{first}:{}:{}", bytes.len(), bit(paused.is_end())).unwrap();
    let resumed = StreamUtil::read_or_discard_all(&mut paused, 2, Some(&mut bytes));
    write!(output, "{resumed}:{}:", bit(paused.is_end())).unwrap();
    hex(output, &bytes);
    output.push('\n');

    let mut failure = ScriptedRead::new(FirstRead::Fail);
    let failed = StreamUtil::read(&mut failure, 2, &mut bytes);
    write!(output, "{failed}:{}:", bytes.len()).unwrap();
    hex(output, &bytes);
    output.push('\n');

    let mut discard = ScriptedRead::new(FirstRead::Pause);
    let discarded = StreamUtil::read_or_discard(&mut discard, 1, None);
    write!(output, "{discarded}:{}:", bit(discard.is_end())).unwrap();
    let discarded_all = StreamUtil::read_or_discard_all(&mut discard, 1, None);
    writeln!(output, "{discarded_all}:{}", bit(discard.is_end())).unwrap();

    let mut writer = OwnedMemoryStream::new(FileAccess::ReadWrite);
    let mut reader = ScriptedRead::new(FirstRead::Pause);
    let mut errors = MemoryStreamBase::borrowed(b"err", FileAccess::Read);
    let mut read = Vec::new();
    let mut err = Vec::new();
    let result = StreamUtil::read_and_write(
        &mut writer,
        b"in",
        &mut reader,
        &mut read,
        &mut errors,
        &mut err,
    );
    write!(output, "{result}:{}:", bit(writer.can_write())).unwrap();
    hex(output, writer.contents());
    output.push(':');
    hex(output, &read);
    output.push(':');
    hex(output, &err);
    output.push('\n');

    for first_read in [FirstRead::Pause, FirstRead::Fail] {
        let mut ignored_writer = MemoryStreamBase::borrowed(b"A", FileAccess::Read);
        let mut primary = ScriptedRead::new(first_read);
        let mut failed_errors = ScriptedRead::new(FirstRead::Fail);
        read.clear();
        err.clear();
        let primary = StreamUtil::read_and_write(
            &mut ignored_writer,
            b"in",
            &mut primary,
            &mut read,
            &mut failed_errors,
            &mut err,
        );
        writeln!(
            output,
            "{primary}:{}:{}:{}",
            bit(ignored_writer.can_read()),
            read.len(),
            err.len()
        )
        .unwrap();
    }
}

fn file(output: &mut String, root: &[u8]) {
    use SeekOrigin::{End, Start};
    let path = io::combine_path(root, b"file.bin");
    let mut stream = FileStream::default();
    let opened = stream.init_with_access(
        &path,
        FileMode::CreateNew,
        FileAccess::ReadWrite,
        FileShare::ReadOnly,
    );
    assert_eq!(opened, OK);
    writeln!(
        output,
        "{opened}:{}:{}:{}:{}",
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.write(b"abc"),
        stream.flush()
    )
    .unwrap();
    stream.seek(Start, 0);
    for size in [5, 0, 1] {
        row(output, &mut stream, size);
    }
    stream.close();
    assert_eq!(stream.init(&path, FileMode::Open), OK);
    row(output, &mut stream, 1);
    stream.seek(End, -1);
    row(output, &mut stream, 2);
    stream.close();
    writeln!(
        output,
        "{}:{}:{}:{}",
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.flush(),
        stream.init(&path, FileMode::CreateNew)
    )
    .unwrap();

    assert_eq!(
        stream.init_with_access(
            &path,
            FileMode::Append,
            FileAccess::ReadWrite,
            FileShare::ReadWrite,
        ),
        OK
    );
    stream.seek(Start, 0);
    writeln!(output, "{}:{}", stream.write(b"def"), stream.flush()).unwrap();
    stream.seek(Start, 0);
    row(output, &mut stream, 8);
    stream.close();
    assert_eq!(stream.init(&path, FileMode::Open), OK);
    writeln!(
        output,
        "{}:{}:{}",
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.flush()
    )
    .unwrap();
    row(output, &mut stream, 1);
    stream.close();
    assert_eq!(
        stream.init_with_access(
            &path,
            FileMode::Open,
            FileAccess::Write,
            FileShare::WriteOnly
        ),
        OK
    );
    writeln!(
        output,
        "{}:{}:{}:{}",
        bit(stream.can_read()),
        bit(stream.can_write()),
        stream.position(),
        stream.write(b"z")
    )
    .unwrap();
    stream.close();
    assert_eq!(stream.init(&path, FileMode::Open), OK);
    row(output, &mut stream, 8);
    stream.close();
    let missing = io::combine_path(root, b"missing.bin");
    writeln!(
        output,
        "{}:{}",
        stream.init(&missing, FileMode::Open),
        stream.init(root, FileMode::Open)
    )
    .unwrap();
    // CountOf cannot access or mutate a live C stream.
    let buffering = unsafe {
        StreamUtil::set_stream_buffer_style(StdStreamType::CountOf, StreamBufferStyle::None)
    };
    writeln!(output, "{buffering}").unwrap();
}

struct TempDirectory(Vec<u8>);

impl TempDirectory {
    fn new() -> Self {
        let path = io::generate_temporary(b"rslang-stream").unwrap();
        assert_eq!(io::remove_file(&path), OK);
        assert!(io::create_directory(&path));
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = io::remove_nonempty(&self.0);
    }
}

#[test]
#[ignore = "requires the stream probe built from pinned Slang"]
fn streams_match_pinned_output_and_cursor_state() {
    let root = TempDirectory::new();
    let native = io::combine_path(&root.0, b"native");
    let rust = io::combine_path(&root.0, b"rust");
    assert!(io::create_directory(&native));
    assert!(io::create_directory(&rust));
    let probe = env::var_os("SLANG_LEXER_PROBE").unwrap();
    let child = Command::new(probe)
        .args(["stream", std::str::from_utf8(&native).unwrap()])
        .output()
        .unwrap();
    assert!(child.status.success(), "{child:?}");
    let native = String::from_utf8(child.stdout).unwrap();
    let mut output = String::new();
    memory(&mut output);
    buffered(&mut output);
    utilities(&mut output);
    file(&mut output, &rust);
    assert_eq!(
        output.lines().count(),
        native.lines().count(),
        "{output}\n{native}"
    );
    for (index, (actual, expected)) in output.lines().zip(native.lines()).enumerate() {
        assert_eq!(actual, expected, "stream row {}", index + 1);
    }
}

#[test]
fn create_new_has_one_winner_and_preserves_the_winners_bytes() {
    let root = TempDirectory::new();
    let path = io::combine_path(&root.0, b"concurrent.bin");
    let barrier = Barrier::new(2);
    let counts = thread::scope(|scope| {
        let create = || {
            let mut stream = FileStream::default();
            barrier.wait();
            let status = stream.init(&path, FileMode::CreateNew);
            if status == OK {
                assert_eq!(stream.write(b"winner"), OK);
            }
            status
        };
        let one = scope.spawn(create);
        let two = scope.spawn(create);
        [one.join().unwrap(), two.join().unwrap()]
    });
    assert!(matches!(counts, [OK, CANNOT_OPEN] | [CANNOT_OPEN, OK]));
    let mut contents = Vec::new();
    assert_eq!(io::read_all_bytes(&path, &mut contents), OK);
    assert_eq!(contents, b"winner");
}

#[test]
fn buffered_wait_fails_at_confirmed_eof_and_retains_the_available_bytes() {
    let raw = MemoryStreamBase::borrowed(b"short", FileAccess::Read);
    let mut stream = BufferedReadStream::new(Some(Box::new(raw)));
    assert_eq!(stream.read_until_contains(6), FAIL);
    assert_eq!(stream.buffered(), b"short");
    assert!(stream.is_source_end());
    stream.close();
    let mut count = 0;
    let mut large = [0; 1200];
    assert_eq!(stream.read(&mut large, &mut count), OK);
    assert_eq!(&large[..count], b"short");
    assert_eq!(stream.read(&mut large, &mut count), OK);
    assert_eq!(count, 0);
}

#[cfg(windows)]
#[test]
fn windows_file_share_read_allows_readers_and_rejects_writers() {
    let root = TempDirectory::new();
    let path = io::combine_path(&root.0, "共有.bin".as_bytes());
    let mut first = FileStream::default();
    assert_eq!(
        first.init_with_access(
            &path,
            FileMode::Create,
            FileAccess::Write,
            FileShare::ReadOnly
        ),
        OK
    );
    assert_eq!(first.write(b"before"), OK);
    assert_eq!(first.flush(), OK);
    let mut second = FileStream::default();
    assert_eq!(second.init(&path, FileMode::Open), OK);
    let mut actual = [0; 6];
    assert_eq!(second.read_exactly(&mut actual), OK);
    assert_eq!(&actual, b"before");
    assert_eq!(second.init(&path, FileMode::Create), CANNOT_OPEN);

    first.close();
    assert_eq!(
        first.init_with_access(
            &path,
            FileMode::Open,
            FileAccess::Read,
            FileShare::WriteOnly
        ),
        OK
    );
    assert_eq!(second.init(&path, FileMode::Open), CANNOT_OPEN);
    assert_eq!(second.init(&path, FileMode::Append), OK);
}
