use std::{env, fmt::Write, process::Command};

use rslang::{
    include_system::{FAIL, OK, SlangResult},
    riff::{BuildCursor, Builder, Chunk, FourCC, Kind, MemoryReader, RootChunk},
    stream::{FileAccess, OwnedMemoryStream, SeekOrigin, Stream},
};

const ROOT: FourCC = FourCC::from_bytes(*b"RSLT");
const RAW: FourCC = FourCC::from_bytes(*b"RAW ");
const SUB: FourCC = FourCC::from_bytes(*b"SUB1");
const MORE: FourCC = FourCC::from_bytes(*b"MORE");
const EMPTY: FourCC = FourCC::from_bytes(*b"EMPT");
const ZERO: FourCC = FourCC::from_bytes(*b"ZERO");
const OTHER: FourCC = FourCC::from_bytes(*b"OTHR");

fn hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn bit(value: bool) -> u8 {
    u8::from(value)
}

struct TraceWriter {
    inner: OwnedMemoryStream,
    calls: usize,
    fail_at: usize,
}

impl TraceWriter {
    fn new(fail_at: usize) -> Self {
        Self {
            inner: OwnedMemoryStream::new(FileAccess::Write),
            calls: 0,
            fail_at,
        }
    }
}

impl Stream for TraceWriter {
    fn position(&mut self) -> i64 {
        self.inner.position()
    }

    fn seek(&mut self, origin: SeekOrigin, offset: i64) -> SlangResult {
        self.inner.seek(origin, offset)
    }

    fn read(&mut self, bytes: &mut [u8], count: &mut usize) -> SlangResult {
        self.inner.read(bytes, count)
    }

    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        let call = self.calls;
        self.calls += 1;
        if call == self.fail_at {
            FAIL
        } else {
            self.inner.write(bytes)
        }
    }

    fn is_end(&self) -> bool {
        self.inner.is_end()
    }

    fn can_read(&self) -> bool {
        self.inner.can_read()
    }

    fn can_write(&self) -> bool {
        self.inner.can_write()
    }

    fn close(&mut self) {
        self.inner.close()
    }

    fn flush(&mut self) -> SlangResult {
        self.inner.flush()
    }
}

fn print_binary(output: &mut String) {
    let external = *b"DE";
    let mut builder = Builder::default();
    let (first, renamed) = {
        let mut cursor = BuildCursor::new(&mut builder);
        cursor.begin_list(ROOT);
        let root = cursor.current().unwrap();
        let first;
        {
            let mut data = cursor.scoped_data(RAW);
            first = data.current().unwrap();
            data.add_data(b"a");
            data.add_data(b"bc");
            data.add_unowned_data(&external);
            data.add_unowned_data(&external[..0]);
        }

        let list = cursor.add_list_chunk(SUB);
        cursor.set_current(Some(list));
        cursor.write_data_chunk(MORE, b"g");
        {
            let _empty = cursor.scoped_list(EMPTY);
        }
        cursor.set_current(Some(root));
        let renamed = cursor.add_data_chunk(OTHER);
        cursor.write_data_chunk(FourCC::from_bytes(*b"LIST"), b"TYPE");
        cursor.end();
        (first, renamed)
    };
    builder.set_type(renamed, ZERO);

    let shards = builder.shards(first).unwrap();
    for shard in shards {
        write!(output, "{},", shard.len()).unwrap();
    }
    writeln!(output, ":{}", bit(shards[1].as_ptr() == external.as_ptr())).unwrap();
    let blob = builder.write_to_blob().unwrap();
    let bytes = blob.buffer().unwrap();
    write!(output, "{OK}:{}:", bytes.len()).unwrap();
    hex(output, bytes);
    output.push('\n');

    let root = RootChunk::from_blob(&blob).unwrap().list();
    write!(output, "{}:", root.chunk().total_size()).unwrap();
    hex(output, &root.chunk().type_code().bytes());
    output.push(':');
    for child in root.children() {
        let child = child.unwrap();
        let kind = match child.kind() {
            Kind::Data => 0,
            Kind::List => 1,
            Kind::Root => 2,
        };
        write!(output, "{kind}:").unwrap();
        hex(output, &child.type_code().bytes());
        write!(output, ":{},", child.total_size()).unwrap();
    }
    output.push('\n');

    let found = root.find_data(RAW).unwrap().unwrap();
    let mut prefix = [0; 3];
    assert_eq!(found.write_payload_into(&mut prefix), OK);
    hex(output, &prefix);
    let empty = root.find_list_recursive(EMPTY).unwrap().unwrap();
    let more = root
        .find_list(SUB)
        .unwrap()
        .unwrap()
        .find_data(MORE)
        .unwrap()
        .unwrap();
    writeln!(
        output,
        ":{}:{}:{}:{}:{}:{}",
        bit(root.find_list(EMPTY).unwrap().is_none()),
        bit(root
            .find_list_recursive(ROOT)
            .unwrap()
            .unwrap()
            .chunk()
            .bytes()
            .as_ptr()
            == root.chunk().bytes().as_ptr()),
        bit(root.find_list_recursive(OTHER).unwrap().is_none()),
        empty.chunk().total_size(),
        bit(empty.children().next().is_none()),
        more.payload().len(),
    )
    .unwrap();

    let mut trailing = bytes.to_vec();
    trailing.push(b'x');
    let reported = RootChunk::from_bytes(&trailing)
        .unwrap()
        .list()
        .chunk()
        .total_size();
    write!(
        output,
        "{}:{}:{}:",
        bit(reported as usize == bytes.len()),
        bit(RootChunk::from_bytes(&bytes[..bytes.len() - 1]).is_none()),
        bit(RootChunk::from_bytes(&bytes[..7]).is_none())
    )
    .unwrap();
    trailing[0] = b'X';
    writeln!(
        output,
        "{}",
        bit(RootChunk::from_bytes(&trailing).is_none())
    )
    .unwrap();

    for fail_at in [0, 1, 5, 6] {
        let mut writer = TraceWriter::new(fail_at);
        let result = builder.write_to(&mut writer);
        write!(
            output,
            "{result}:{}:{}:",
            writer.calls,
            writer.inner.contents().len()
        )
        .unwrap();
        hex(output, writer.inner.contents());
        output.push('\n');
    }
}

fn print_sharding(output: &mut String) {
    let bytes = vec![b'x'; 5000];
    let mut builder = Builder::default();
    let root = builder.add_root(ROOT);
    let first = builder.add_data_chunk(root, RAW);
    for size in [3800, 150, 19, 7] {
        builder.add_data(first, &bytes[..size]);
    }
    let next = builder.add_data_chunk(root, MORE);
    builder.add_data(first, &bytes[..3]);
    builder.add_data(next, &bytes);
    builder.add_data(next, &bytes[..4]);
    builder.add_unowned_data(next, &bytes[..0]);
    builder.add_data(next, &bytes[..5]);
    for shard in builder.shards(first).unwrap() {
        write!(output, "{},", shard.len()).unwrap();
    }
    output.push(':');
    for shard in builder.shards(next).unwrap() {
        write!(output, "{},", shard.len()).unwrap();
    }
    output.push('\n');
}

fn print_reader(output: &mut String) {
    let mut reader = MemoryReader::new(b"abcdef");
    let mut bytes = *b"xyz";
    let first = reader.read(&mut bytes[..2]);
    let skipped = reader.skip(2);
    let refused = reader.read(&mut bytes);
    write!(
        output,
        "{first}:{skipped}:{refused}:{}:",
        reader.remaining().len()
    )
    .unwrap();
    hex(output, &bytes);
    output.push(':');
    hex(output, reader.remaining());
    let refused_skip = reader.skip(3);
    let tail = reader.read(&mut bytes[..2]);
    write!(
        output,
        ":{refused_skip}:{tail}:{}:",
        reader.remaining().len()
    )
    .unwrap();
    hex(output, &bytes);
    output.push('\n');
    let mut stream = OwnedMemoryStream::new(FileAccess::Write);
    let without_root = Builder::default().write_to(&mut stream);
    writeln!(output, "{without_root}:{}", stream.contents().len()).unwrap();
}

#[test]
#[ignore = "requires the RIFF probe built from pinned Slang"]
fn riff_binary_layout_traversal_shards_and_writer_match_pinned_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").unwrap();
    let child = Command::new(probe).arg("riff").output().unwrap();
    assert!(child.status.success(), "{child:?}");
    let native = String::from_utf8(child.stdout).unwrap();
    let mut output = String::new();
    print_binary(&mut output);
    print_sharding(&mut output);
    print_reader(&mut output);
    assert_eq!(
        output.lines().count(),
        native.lines().count(),
        "{output}\n{native}"
    );
    for (index, (actual, expected)) in output.lines().zip(native.lines()).enumerate() {
        assert_eq!(actual, expected, "RIFF row {}", index + 1);
    }
}

#[test]
fn riff_rejects_overflowed_headers_and_short_child_ranges() {
    let mut bytes = riff_root(24);
    bytes[16..20].copy_from_slice(b"DATA");
    bytes[20..24].copy_from_slice(&u32::MAX.to_ne_bytes());
    let root = RootChunk::from_bytes(&bytes).unwrap().list();
    let mut children = root.children();
    assert!(matches!(children.next(), Some(Err(FAIL))));
    assert!(children.next().is_none());

    for length in [13, 14, 15, 16, 23] {
        let bytes = riff_root(length);
        let root = RootChunk::from_bytes(&bytes).unwrap().list();
        assert!(matches!(root.children().next(), Some(Err(FAIL))));
    }

    bytes[4..8].copy_from_slice(&u32::MAX.to_ne_bytes());
    assert!(RootChunk::from_bytes(&bytes).is_none());
    bytes[4..8].copy_from_slice(&3u32.to_ne_bytes());
    assert!(RootChunk::from_bytes(&bytes).is_none());
    assert!(matches!(Chunk::parse(&bytes[..7]), Err(FAIL)));
}

fn riff_root(length: usize) -> Vec<u8> {
    let mut bytes = vec![0; length];
    bytes[..4].copy_from_slice(b"RIFF");
    bytes[4..8].copy_from_slice(&((length - 8) as u32).to_ne_bytes());
    bytes[8..12].copy_from_slice(b"TEST");
    bytes
}

#[test]
fn riff_scoped_cursor_restores_its_parent_after_an_explicit_end() {
    let mut builder = Builder::default();
    let mut cursor = BuildCursor::new(&mut builder);
    cursor.begin_list(ROOT);
    let root = cursor.current();
    {
        let mut child = cursor.scoped_data(RAW);
        child.add_data(b"contents");
        let blob = child.builder().write_to_blob().unwrap();
        let read = RootChunk::from_blob(&blob).unwrap().list();
        assert_eq!(read.find_data(RAW).unwrap().unwrap().payload(), b"contents");
        child.end();
    }
    assert_eq!(cursor.current(), root);
}
