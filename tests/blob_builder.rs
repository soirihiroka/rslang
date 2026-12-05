// Parity fixture for core blob construction at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::ptr;

use rslang::{
    blob_builder::{BlobBuilder, ChunkId, FieldWidth},
    include_system::{FAIL, OK, SlangResult},
    relative_ptr::{RelativePtr32, RelativePtr64},
    stream::{FileAccess, OwnedMemoryStream, SeekOrigin, Stream},
};

#[repr(C)]
struct RelativeFields {
    forward: RelativePtr32<u32>,
    value: u32,
    backward: RelativePtr64<u32>,
    copy: RelativePtr32<u32>,
}

fn relative_fields() -> Box<RelativeFields> {
    let mut fields = Box::new(RelativeFields {
        forward: RelativePtr32::default(),
        value: 13,
        backward: RelativePtr64::default(),
        copy: RelativePtr32::default(),
    });
    assert!(fields.copy.get().is_null());
    let value = ptr::addr_of_mut!(fields.value);
    assert!(fields.forward.set(value));
    assert!(fields.backward.set(value));
    assert!(fields.copy.copy_target_from(&fields.forward));
    fields
}

fn fixture() -> (BlobBuilder, [ChunkId; 6]) {
    use FieldWidth::{Bits32, Bits64};

    let mut builder = BlobBuilder::new();
    let head = builder.add_chunk();
    let late = builder.add_chunk();
    let gap = builder.add_chunk_after(head);
    let body = builder.create_unparented_chunk();
    let mut header = builder.chunk_mut(head);
    header.write_data(b"H");
    header.write_total_blob_size(Bits32);
    header.write_relative_ptr(Some(body), Bits32);

    let prefixed = builder.create_unparented_chunk();
    let mut prefix = builder.chunk_mut(prefixed);
    prefix.add_prefix_data(&0xa1b2c3d4u32.to_ne_bytes());
    prefix.set_alignment_to_at_least(16);
    prefix.write_data(b"mid");
    builder.add_contents_of(gap, prefixed);

    let inner = builder.create_unparented_chunk();
    let mut scratch = builder.chunk_mut(inner);
    scratch.write_relative_ptr(None, Bits64);
    scratch.write_data(b"x");
    builder.add_contents_of(gap, inner);

    let mut trailer = builder.chunk_mut(late);
    trailer.write_data(b"tail");
    trailer.write_total_blob_size(Bits64);
    let mut chunk = builder.chunk_mut(body);
    chunk.add_prefix_relative_ptr(head, Bits32);
    chunk.set_alignment_to_at_least(16);
    chunk.write_relative_ptr(Some(gap), Bits64);
    chunk.write_data(b"$");
    builder.append_chunk(body);
    (builder, [head, gap, late, body, prefixed, inner])
}

#[test]
fn relative_pointers_rebase_assignment_and_keep_signed_word_values() {
    let mut fields = relative_fields();
    assert_eq!(fields.forward.offset(), 4);
    assert_eq!(fields.backward.offset(), -4);
    assert_eq!(fields.copy.offset(), -12);
    assert_eq!(size_of::<RelativePtr32<u32>>(), 4);
    assert_eq!(size_of::<RelativePtr64<u32>>(), 8);
    assert_eq!(fields.forward.get(), ptr::addr_of_mut!(fields.value));
    assert_eq!(fields.backward.get(), fields.forward.get());
    assert_eq!(fields.copy.get(), fields.forward.get());
    assert_eq!(RelativePtr32::<u8>::from_offset(-9).target_index(3), None);
    #[repr(align(8))]
    struct AlignedImage([u8; 16]);
    let image = AlignedImage([0; 16]);
    let at_8 = image.0[8..].as_ptr().cast::<u64>();
    assert_eq!(
        RelativePtr32::from_offset(4).target_in(&image.0, 4),
        Some(at_8)
    );
    assert_eq!(
        RelativePtr32::<u64>::from_offset(5).target_in(&image.0, 4),
        None
    );
    assert_eq!(
        RelativePtr32::<u64>::from_offset(16).target_in(&image.0, 0),
        None
    );
    assert!(fields.forward.set(ptr::null_mut()));
    assert!(fields.copy.copy_target_from(&fields.forward));
    assert!(fields.copy.get().is_null());
}

#[test]
fn blob_recalculates_prefix_alignment_links_and_total_sizes_after_edits() {
    let (mut builder, [_, gap, late, _, prefixed, inner]) = fixture();
    for empty in [prefixed, inner] {
        let chunk = builder.chunk(empty);
        assert_eq!(
            (chunk.prefix_size(), chunk.content_size(), chunk.alignment()),
            (0, 0, 1)
        );
    }
    assert_eq!(builder.chunk(gap).content_size(), 17);
    let blob = builder.write_to_blob().unwrap();
    let blob = blob.buffer().unwrap();
    assert_eq!(blob.len(), 73);
    assert_eq!(u32::from_ne_bytes(blob[1..5].try_into().unwrap()), 73);
    assert_eq!(u64::from_ne_bytes(blob[37..45].try_into().unwrap()), 73);
    assert_eq!(&blob[12..16], &0xa1b2c3d4u32.to_ne_bytes());
    assert_eq!(&blob[16..33], b"mid\0\0\0\0\0\0\0\0\0\0\0\0\0x");
    let relative32 = |at| {
        RelativePtr32::<u8>::from_offset(i32::from_ne_bytes(blob[at..at + 4].try_into().unwrap()))
            .target_index(at)
    };
    assert_eq!(relative32(8), Some(64));
    assert_eq!(relative32(60), Some(0));
    let back =
        RelativePtr64::<u8>::from_offset(i64::from_ne_bytes(blob[64..72].try_into().unwrap()));
    assert_eq!(back.target_index(64), Some(16));

    builder.chunk_mut(late).write_data(b"01234567890123456789");
    let updated = builder.write_to_blob().unwrap();
    let updated = updated.buffer().unwrap();
    assert_eq!(updated.len(), 89);
    assert_eq!(i32::from_ne_bytes(updated[8..12].try_into().unwrap()), 72);
    assert_eq!(i32::from_ne_bytes(updated[76..80].try_into().unwrap()), -76);
}

#[test]
fn unresolved_relative_link_fails_before_output_and_can_be_retried() {
    let mut builder = BlobBuilder::new();
    let head = builder.add_chunk();
    let target = builder.create_unparented_chunk();
    builder
        .chunk_mut(head)
        .write_relative_ptr(Some(target), FieldWidth::Bits32);
    let mut stream = OwnedMemoryStream::new(FileAccess::Write);
    assert_eq!(stream.write(b"preamble"), OK);
    assert_eq!(builder.write_to(&mut stream), FAIL);
    assert_eq!(stream.contents(), b"preamble");
    builder.chunk_mut(target).write_data(b"marker");
    builder.append_chunk(target);
    assert_eq!(builder.write_to(&mut stream), OK);
    assert_eq!(&stream.contents()[8..12], &4i32.to_ne_bytes());
    assert_eq!(&stream.contents()[12..], b"marker");
}

#[derive(Default)]
struct RecordingStream {
    lengths: Vec<usize>,
    bytes: Vec<u8>,
}

impl Stream for RecordingStream {
    fn position(&mut self) -> i64 {
        self.bytes.len() as i64
    }
    fn seek(&mut self, _: SeekOrigin, _: i64) -> SlangResult {
        FAIL
    }
    fn read(&mut self, _: &mut [u8], count: &mut usize) -> SlangResult {
        *count = 0;
        FAIL
    }
    fn write(&mut self, bytes: &[u8]) -> SlangResult {
        self.lengths.push(bytes.len());
        if bytes.len() > 4 {
            return FAIL;
        }
        self.bytes.extend_from_slice(bytes);
        OK
    }
    fn is_end(&self) -> bool {
        false
    }
    fn can_read(&self) -> bool {
        false
    }
    fn can_write(&self) -> bool {
        true
    }
    fn close(&mut self) {}
    fn flush(&mut self) -> SlangResult {
        OK
    }
}

fn stream_writes() -> RecordingStream {
    let mut builder = BlobBuilder::new();
    let head = builder.add_chunk();
    builder.chunk_mut(head).write_data(b"ab");
    builder.chunk_mut(head).write_data(b"c");
    builder.create_unparented_chunk();
    builder.chunk_mut(head).write_data(b"de");
    builder.chunk_mut(head).write_padding_to_align_to(8);

    let body = builder.add_chunk();
    let mut body = builder.chunk_mut(body);
    body.set_alignment_to_at_least(16);
    body.write_data(&[b'n'; 4096]);
    body.write_data(b"!");
    body.write_data(&[b'o'; 5000]);
    body.write_data(b"?");

    let receiver = builder.add_chunk();
    let source = builder.create_unparented_chunk();
    builder.chunk_mut(source).write_data(b"qr");
    builder.add_contents_of(receiver, source);
    builder.chunk_mut(receiver).write_data(b"s");

    let mut stream = RecordingStream::default();
    assert_eq!(builder.write_to(&mut stream), OK);
    stream
}

#[test]
fn external_stream_observes_native_shard_boundaries_and_ignored_failures() {
    let stream = stream_writes();
    assert_eq!(
        stream.lengths,
        [3, 5, 1, 1, 1, 1, 1, 1, 1, 1, 4096, 1, 5000, 1, 3]
    );
    assert_eq!(stream.bytes, b"abc\0\0\0\0\0\0\0\0!?qrs");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned native blob builder probe"]
fn native_blob_bytes_match_before_and_after_a_layout_change() {
    use std::{env, fmt::Write, process::Command};

    let mut fields = relative_fields();
    let mut snapshot = format!(
        "4\t8\t1\t{}\t{}\t{}\t{}",
        fields.forward.offset(),
        fields.backward.offset(),
        fields.copy.offset(),
        fields.value
    );
    assert!(fields.forward.set(ptr::null_mut()));
    assert!(fields.copy.copy_target_from(&fields.forward));
    writeln!(snapshot, "\t{}", u8::from(fields.copy.get().is_null())).unwrap();

    let (mut builder, chunks) = fixture();
    for id in chunks {
        let chunk = builder.chunk(id);
        write!(
            snapshot,
            "{}:{}:{}\t",
            chunk.content_size(),
            chunk.prefix_size(),
            chunk.alignment()
        )
        .unwrap();
    }
    snapshot.push('\n');
    let mut print_blob = |builder: &BlobBuilder| {
        let blob = builder.write_to_blob().unwrap();
        for byte in blob.buffer().unwrap() {
            write!(snapshot, "{byte:02x}").unwrap();
        }
        snapshot.push('\n');
    };
    print_blob(&builder);
    builder
        .chunk_mut(chunks[2])
        .write_data(b"01234567890123456789");
    print_blob(&builder);

    let stream = stream_writes();
    for length in stream.lengths {
        write!(snapshot, "{length}\t").unwrap();
    }
    for byte in stream.bytes {
        write!(snapshot, "{byte:02x}").unwrap();
    }
    snapshot.push('\n');

    let probe = env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap();
    let output = Command::new(probe).arg("blob-builder").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(snapshot, String::from_utf8(output.stdout).unwrap());
}
