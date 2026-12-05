// Exercises the pinned Slang fossil image layout with the native reader.

use rslang::{
    blob_builder::{BlobBuilder, ChunkEditor, ChunkId, FieldWidth::Bits32, FieldWidth::Bits64},
    fossil::{Header, ReadError, Scalar, ValKind, get_root_value},
};

fn word(chunk: &mut ChunkEditor<'_>, word: u32) {
    chunk.write_data(&word.to_ne_bytes());
}

fn layout(builder: &mut BlobBuilder, kind: ValKind) -> ChunkId {
    let id = builder.add_chunk();
    word(&mut builder.chunk_mut(id), kind as u32);
    id
}

fn pointer_layout(builder: &mut BlobBuilder, kind: ValKind, target: ChunkId) -> ChunkId {
    let id = layout(builder, kind);
    builder
        .chunk_mut(id)
        .write_relative_ptr(Some(target), Bits32);
    id
}

fn record_layout(builder: &mut BlobBuilder, fields: &[(ChunkId, u32)]) -> ChunkId {
    let record = layout(builder, ValKind::Tuple);
    let mut chunk = builder.chunk_mut(record);
    word(&mut chunk, fields.len() as u32);
    for &(layout, offset) in fields {
        chunk.write_relative_ptr(Some(layout), Bits32);
        word(&mut chunk, offset);
    }
    record
}

fn fixture() -> Vec<u8> {
    let mut builder = BlobBuilder::new();
    let header = builder.add_chunk();
    let root = builder.add_chunk();
    let layout_u64 = layout(&mut builder, ValKind::UInt64);
    let layout_int = layout(&mut builder, ValKind::Int32);
    let layout_uint = layout(&mut builder, ValKind::UInt32);
    let layout_bool = layout(&mut builder, ValKind::Bool);
    let layout_string = layout(&mut builder, ValKind::StringObj);
    let layout_string_ptr = pointer_layout(&mut builder, ValKind::Ptr, layout_string);
    let layout_array = pointer_layout(&mut builder, ValKind::ArrayObj, layout_int);
    word(&mut builder.chunk_mut(layout_array), 4);
    let layout_array_ptr = pointer_layout(&mut builder, ValKind::Ptr, layout_array);
    let layout_optional = pointer_layout(&mut builder, ValKind::OptionalObj, layout_int);
    let layout_optional_ptr = pointer_layout(&mut builder, ValKind::Ptr, layout_optional);
    let layout_variant = layout(&mut builder, ValKind::VariantObj);
    let layout_variant_ptr = pointer_layout(&mut builder, ValKind::Ptr, layout_variant);
    let layout_pair = record_layout(&mut builder, &[(layout_uint, 0), (layout_bool, 4)]);
    let layout_dict = pointer_layout(&mut builder, ValKind::DictionaryObj, layout_pair);
    word(&mut builder.chunk_mut(layout_dict), 8);
    let layout_dict_ptr = pointer_layout(&mut builder, ValKind::Ptr, layout_dict);
    let layout_null = layout(&mut builder, ValKind::Ptr);
    builder
        .chunk_mut(layout_null)
        .write_relative_ptr(None, Bits32);
    let layout_root = record_layout(
        &mut builder,
        &[
            (layout_u64, 0),
            (layout_string_ptr, 8),
            (layout_array_ptr, 12),
            (layout_optional_ptr, 16),
            (layout_optional_ptr, 20),
            (layout_variant_ptr, 24),
            (layout_dict_ptr, 28),
            (layout_array_ptr, 32),
            (layout_null, 36),
        ],
    );

    let string = builder.add_chunk();
    let mut chunk = builder.chunk_mut(string);
    chunk.add_prefix_data(&3u32.to_ne_bytes());
    chunk.write_data(b"a\0b\0");
    let array = builder.add_chunk();
    let mut chunk = builder.chunk_mut(array);
    chunk.add_prefix_data(&3u32.to_ne_bytes());
    for value in [-12i32, 0, 9] {
        chunk.write_data(&value.to_ne_bytes());
    }
    let optional = builder.add_chunk();
    let mut chunk = builder.chunk_mut(optional);
    chunk.set_alignment_to_at_least(4);
    chunk.write_data(&(-120i32).to_ne_bytes());
    let variant = builder.add_chunk();
    let mut chunk = builder.chunk_mut(variant);
    chunk.add_prefix_relative_ptr(layout_bool, Bits32);
    chunk.write_data(&[7]);
    let dict = builder.add_chunk();
    let mut chunk = builder.chunk_mut(dict);
    chunk.add_prefix_data(&1u32.to_ne_bytes());
    word(&mut chunk, 510);
    chunk.write_data(&[1]);

    let mut header = builder.chunk_mut(header);
    header.write_data(&Header::MAGIC);
    header.write_total_blob_size(Bits64);
    word(&mut header, 0);
    header.write_relative_ptr(Some(root), Bits32);
    let mut root = builder.chunk_mut(root);
    root.add_prefix_relative_ptr(layout_root, Bits32);
    root.set_alignment_to_at_least(8);
    root.write_data(&9_876_543_210_123u64.to_ne_bytes());
    for target in [
        Some(string),
        Some(array),
        None,
        Some(optional),
        Some(variant),
        Some(dict),
        None,
        None,
    ] {
        root.write_relative_ptr(target, Bits32);
    }
    builder.write_to_blob().unwrap().buffer().unwrap().to_vec()
}

fn snapshot(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let root = get_root_value(bytes).unwrap();
    let metadata = root.layout();
    let field = |index| root.field(index).unwrap();
    let target = |index| field(index).ptr_target().unwrap().unwrap();
    let int32 = |value| match value {
        Scalar::Int32(value) => value,
        other => panic!("expected Int32, found {other:?}"),
    };
    let mut result = format!("{}\t{}\n", Header::SIZE, metadata.field_count().unwrap());
    let Scalar::UInt64(value) = field(0).scalar().unwrap() else {
        panic!("expected UInt64");
    };
    writeln!(result, "{value}").unwrap();
    for byte in target(1).string().unwrap() {
        write!(result, "{byte}\t").unwrap();
    }
    result.push('\n');
    let array = target(2);
    for index in 0..array.element_count().unwrap() {
        let value = int32(array.element(index).unwrap().scalar().unwrap());
        write!(result, "{value}\t").unwrap();
    }
    result.push('\n');
    let optional = target(4).optional_content().unwrap().unwrap();
    let value = int32(optional.scalar().unwrap());
    let absent = field(3).ptr_target_ref().unwrap().unwrap();
    writeln!(
        result,
        "{}\t{}\t{value}",
        absent.kind().unwrap() as u32,
        u8::from(absent.optional_content().unwrap().is_some())
    )
    .unwrap();
    let Scalar::Bool(value) = target(5).variant_content().unwrap().scalar().unwrap() else {
        panic!("expected Bool");
    };
    writeln!(result, "{}", u8::from(value)).unwrap();
    let dict = target(6);
    let pair = dict.element(0).unwrap();
    let Scalar::UInt32(key) = pair.field(0).unwrap().scalar().unwrap() else {
        panic!("expected UInt32");
    };
    let Scalar::Bool(value) = pair.field(1).unwrap().scalar().unwrap() else {
        panic!("expected Bool");
    };
    writeln!(
        result,
        "{}\t{key}\t{}",
        dict.element_count().unwrap(),
        u8::from(value)
    )
    .unwrap();
    let empty = field(7).ptr_target_ref().unwrap().unwrap();
    writeln!(
        result,
        "{}\t{}\t{}",
        empty.kind().unwrap() as u32,
        empty.element_count().unwrap(),
        u8::from(field(8).ptr_target_ref().unwrap().is_some())
    )
    .unwrap();
    result
}

#[test]
fn self_describing_image_exposes_all_record_and_container_offsets() {
    let bytes = fixture();
    assert_eq!(
        snapshot(&bytes),
        "32\t9\n9876543210123\n97\t0\t98\t\n-12\t0\t9\t\n13\t0\t-120\n1\n1\t510\t1\n12\t0\t0\n"
    );
    let root = get_root_value(&bytes).unwrap();
    assert_eq!(root.field(9).unwrap_err(), ReadError::IndexOutOfRange);
    assert_eq!(root.field(1).unwrap().scalar(), Err(ReadError::WrongKind));
    assert!(root.field(3).unwrap().ptr_target().unwrap().is_none());
    assert!(root.field(7).unwrap().ptr_target().unwrap().is_none());
}

#[test]
fn header_checks_allow_legacy_size_zero_and_keep_actual_bounds() {
    let mut bytes = fixture();
    assert!(get_root_value(&bytes[..Header::SIZE - 1]).is_err());
    bytes[Header::SIZE_FIELD..Header::FLAGS_FIELD].copy_from_slice(&0u64.to_ne_bytes());
    assert!(get_root_value(&bytes).is_ok());
    bytes[Header::SIZE_FIELD..Header::FLAGS_FIELD].copy_from_slice(&u64::MAX.to_ne_bytes());
    assert_eq!(get_root_value(&bytes).unwrap_err(), ReadError::BadHeader);
    bytes[Header::SIZE_FIELD..Header::FLAGS_FIELD].copy_from_slice(&0u64.to_ne_bytes());
    bytes[Header::ROOT_FIELD..Header::SIZE].copy_from_slice(&i32::MAX.to_ne_bytes());
    assert!(get_root_value(&bytes).is_err());
}

#[test]
fn record_and_container_counts_fit_the_supplied_image() {
    let bytes = fixture();
    let root = get_root_value(&bytes).unwrap();
    let array = root.field(2).unwrap().ptr_target().unwrap().unwrap();
    let record_count = root.layout().offset() + 4;
    let array_count = array.data_offset().unwrap() - 4;
    let array_stride = array.layout().offset() + 8;

    for (offset, word) in [
        (record_count, u32::MAX),
        (array_count, u32::MAX),
        (array_stride, 0),
    ] {
        let mut damaged = bytes.clone();
        damaged[offset..offset + 4].copy_from_slice(&word.to_ne_bytes());
        let root = get_root_value(&damaged).unwrap();
        if offset == record_count {
            assert_eq!(root.layout().field_count(), Err(ReadError::InvalidData));
        } else {
            let array = root.field(2).unwrap().ptr_target().unwrap().unwrap();
            assert_eq!(array.element_count(), Err(ReadError::InvalidData));
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned native fossil probe"]
fn native_fossil_reader_matches_rust_on_the_compiled_image() {
    use std::{
        env,
        io::Write,
        process::{Command, Stdio},
    };

    let mut bytes = fixture();
    let binary = env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap();
    for reported_size in [bytes.len() as u64, 0] {
        bytes[Header::SIZE_FIELD..Header::FLAGS_FIELD]
            .copy_from_slice(&reported_size.to_ne_bytes());
        let mut probe = Command::new(&binary)
            .arg("fossil")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        probe.stdin.take().unwrap().write_all(&bytes).unwrap();
        let native = probe.wait_with_output().unwrap();
        assert!(
            native.status.success(),
            "{}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(snapshot(&bytes), String::from_utf8(native.stdout).unwrap());
    }
}
