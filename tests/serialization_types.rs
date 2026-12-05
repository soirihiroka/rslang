// Ported fixture inputs for source/slang/serialization/slang-serialize-{types,ir-types}.cpp
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use rslang::{
    include_system::{FAIL, OK, SlangResult},
    riff::{BuildCursor, Builder, FourCC, RootChunk},
    serialize_ir_types::{InstIndex, IrSerialData, IrSerialInst, PayloadType},
    serialize_types::{SerialBinary, SerialRiffUtil, SerialStringTableUtil},
    string_slice_pool::{Handle, StringSlicePool, Style},
};

const ARRAY_TAG: FourCC = FourCC::from_bytes(*b"Arr ");
const EMPTY_TAG: FourCC = FourCC::from_bytes(*b"Empt");
const BAD_TAG: FourCC = FourCC::from_bytes(*b"Bad ");
const TRAILING_TAG: FourCC = FourCC::from_bytes(*b"Tail");
const SHORT_TAG: FourCC = FourCC::from_bytes(*b"Shrt");
const ZERO_TAG: FourCC = FourCC::from_bytes(*b"Zero");
const ARRAY_VALUES: [u32; 3] = [0xab01_ff00, 0, 0x1122_3344];
const NONCANONICAL_STRINGS: &[u8] = b"\x80\xc0\x80\xc2x\x01A";

fn extended_string_table() -> Vec<u8> {
    let mut table = vec![b'w'; 5 + 0x20_0000];
    table[..5].copy_from_slice(b"\xf8\x88\x80\x80\x80");
    table
}

fn array_blob() -> (Vec<u8>, [SlangResult; 2]) {
    let mut builder = Builder::default();
    let mut cursor = BuildCursor::new(&mut builder);
    cursor.begin_list(SerialBinary::CONTAINER);
    let written = SerialRiffUtil::write_array_chunk(ARRAY_TAG, &ARRAY_VALUES, &mut cursor);
    let empty_status = SerialRiffUtil::write_array_chunk(EMPTY_TAG, &[] as &[u32], &mut cursor);

    let first = ARRAY_VALUES[0].to_ne_bytes();
    {
        let mut chunk = cursor.scoped_data(BAD_TAG);
        chunk.add_data(&2u32.to_ne_bytes());
        chunk.add_data(&first);
    }
    {
        let mut chunk = cursor.scoped_data(TRAILING_TAG);
        chunk.add_data(&1u32.to_ne_bytes());
        chunk.add_data(&first);
        chunk.add_data(&[0]);
    }
    cursor.write_data_chunk(SHORT_TAG, &1u32.to_ne_bytes()[..3]);
    cursor.write_data_chunk(ZERO_TAG, &0u32.to_ne_bytes());
    cursor.end();

    let blob = builder.write_to_blob().unwrap();
    (blob.buffer().unwrap().to_vec(), [written, empty_status])
}

#[test]
fn string_table_preserves_slice_indices_and_rejects_truncated_entries() {
    let binary = &b"x\0\xff"[..];
    let large = vec![b'q'; 65536];
    let table = SerialStringTableUtil::encode_string_table([binary, &large, binary, b""]).unwrap();
    assert_eq!(&table[..8], b"\x03x\x00\xff\xf0\x90\x80\x80");
    let decoded = SerialStringTableUtil::decode_string_table(&table).unwrap();
    assert_eq!(
        decoded,
        [
            None,
            Some(b"".as_slice()),
            Some(binary),
            Some(large.as_slice()),
            Some(binary),
            Some(b"".as_slice())
        ]
    );

    let mut pool = StringSlicePool::new(Style::Default);
    let seed = pool.add(b"seed");
    let remap = SerialStringTableUtil::calc_string_slice_pool_map(&decoded, &mut pool);
    assert_eq!(
        remap,
        [
            Handle::NULL,
            Handle::EMPTY,
            Handle::from_raw(3),
            Handle::from_raw(4),
            Handle::from_raw(3),
            Handle::EMPTY
        ]
    );
    assert_eq!(pool.get(seed), Some(b"seed".as_slice()));
    assert_eq!(
        SerialStringTableUtil::calc_string_slice_pool_map(&[None, None], &mut pool),
        [Handle::NULL, Handle::EMPTY]
    );

    let mut appended = vec![Some(binary)];
    for invalid in [
        b"\xc2".as_slice(),
        b"\x02x",
        b"\xfe\x82\x80\x80\x80\x80\x80",
    ] {
        assert_eq!(
            SerialStringTableUtil::append_decoded_string_table(invalid, &mut appended),
            FAIL
        );
        assert_eq!(appended, [Some(binary)]);
        assert_eq!(
            SerialStringTableUtil::decode_into_pool(invalid, &mut pool),
            FAIL
        );
        assert_eq!(pool.get(seed), Some(b"seed".as_slice()));
    }
    assert_eq!(
        SerialStringTableUtil::decode_string_table(NONCANONICAL_STRINGS).unwrap(),
        [
            None,
            Some(b"".as_slice()),
            Some(b"".as_slice()),
            Some(b"".as_slice()),
            Some(b"".as_slice()),
            Some(b"A".as_slice())
        ]
    );
    let extended = extended_string_table();
    let extended_decoded = SerialStringTableUtil::decode_string_table(&extended).unwrap();
    assert_eq!(extended_decoded[2], Some(&extended[5..]));
    assert_eq!(
        SerialStringTableUtil::encode_string_table([&extended[5..]]).unwrap(),
        extended[5..]
    );
}

#[test]
fn counted_riff_arrays_validate_the_payload_before_decoding() {
    let (blob, statuses) = array_blob();
    assert_eq!(statuses, [OK, OK]);
    let root = RootChunk::from_bytes(&blob).unwrap().list();
    let array = root.find_data(ARRAY_TAG).unwrap().unwrap();
    assert_eq!(
        SerialRiffUtil::read_array_chunk::<u32>(array).unwrap(),
        ARRAY_VALUES
    );
    assert!(root.find_data(EMPTY_TAG).unwrap().is_none());
    assert_eq!(SerialRiffUtil::read_array_bytes(array, 0), Err(FAIL));
    for tag in [BAD_TAG, TRAILING_TAG, SHORT_TAG, ZERO_TAG] {
        assert_eq!(
            SerialRiffUtil::read_array_chunk::<u32>(root.find_data(tag).unwrap().unwrap()),
            Err(FAIL)
        );
    }
}

#[test]
fn ir_records_preserve_float_bits_and_bound_external_operands() {
    let float = |value: f64| {
        IrSerialInst::with_payload_bits(117, PayloadType::FLOAT64, InstIndex(41), value.to_bits())
    };
    assert!(float(0.0) != float(-0.0));
    assert!(float(f64::NAN) == float(f64::NAN));
    let mut data = IrSerialData::default();
    assert_eq!(data.insts.len(), 1);
    assert_eq!(data.calc_size_in_bytes(), size_of::<IrSerialInst>());
    let external = |index, length| {
        IrSerialInst::with_payload_words(
            117,
            PayloadType::OPERAND_EXTERNAL,
            InstIndex(41),
            [InstIndex(index), InstIndex(length)],
        )
    };
    data.external_operands
        .extend([InstIndex(1), InstIndex(2), InstIndex(3)]);
    assert_eq!(
        data.operands(&external(1, 2)),
        Some(&[InstIndex(2), InstIndex(3)][..])
    );
    assert!(data.operands(&external(2, 2)).is_none());
    assert!(data.operands(&external(u32::MAX, 1)).is_none());
    assert!(
        data.operands(&IrSerialInst::with_payload_bits(
            117,
            PayloadType(255),
            InstIndex(0),
            0
        ))
        .is_none()
    );
    data.clear();
    assert!(data.external_operands.is_empty());
    assert!(data.insts[0] == IrSerialInst::default());
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{env, fmt::Write as _, mem::offset_of, process::Command, ptr, slice};

    use super::*;
    use rslang::{
        serialize_ir_types::{InstRun, IrSerialBinary, PayloadInfo, RawSourceLoc, SourceLocRun},
        serialize_types::{ArrayHeader, IrModulePropertyKeys, ModulePropertyKeys, StringIndex},
    };

    fn hex(output: &mut String, bytes: &[u8]) {
        for byte in bytes {
            write!(output, "{byte:02x}").unwrap();
        }
    }

    fn write_tags(snapshot: &mut String) {
        snapshot.push_str("tags");
        for value in [
            SerialBinary::RIFF,
            SerialBinary::CONTAINER,
            SerialBinary::STRING_TABLE,
            SerialBinary::MODULE_LIST,
            SerialBinary::ENTRY_POINT,
            SerialBinary::ENTRY_POINT_LIST,
            SerialBinary::MODULE,
            SerialBinary::OBJECT,
            SerialBinary::PAIR,
            SerialBinary::ARRAY,
            SerialBinary::DICTIONARY,
            SerialBinary::NULL,
            SerialBinary::STRING,
            SerialBinary::TRUE,
            SerialBinary::FALSE,
            SerialBinary::INT32,
            SerialBinary::UINT32,
            SerialBinary::FLOAT32,
            SerialBinary::INT64,
            SerialBinary::UINT64,
            SerialBinary::FLOAT64,
            SerialBinary::DIRECTORY,
            SerialBinary::FILE,
            SerialBinary::NAME,
            SerialBinary::PATH,
            SerialBinary::DATA,
            SerialBinary::MANGLED_NAME,
            SerialBinary::PROFILE,
            IrSerialBinary::INST,
            IrSerialBinary::CHILD_RUN,
            IrSerialBinary::EXTERNAL_OPERANDS,
            IrSerialBinary::RAW_SOURCE_LOCS,
            IrSerialBinary::DEBUG_SOURCE_LOC_RUN,
            ModulePropertyKeys::DIGEST,
            ModulePropertyKeys::AST_MODULE,
            ModulePropertyKeys::FILE_DEPENDENCIES,
            IrModulePropertyKeys::IR_MODULE,
        ] {
            snapshot.push('\t');
            hex(snapshot, &value.bytes());
        }
        snapshot.push('\n');
    }

    fn write_strings(snapshot: &mut String) {
        let binary = b"x\0\xff";
        let short = vec![b's'; 127];
        let long = vec![b'l'; 128];
        let three_byte = vec![b't'; 2048];
        let four_byte = vec![b'f'; 65536];
        let table = SerialStringTableUtil::encode_string_table([
            binary.as_slice(),
            &short,
            &long,
            &three_byte,
            &four_byte,
            binary,
            b"",
        ])
        .unwrap();
        write!(snapshot, "stringBytes\t{}\t", table.len()).unwrap();
        hex(snapshot, &table);
        snapshot.push('\n');

        let decoded = SerialStringTableUtil::decode_string_table(&table).unwrap();
        let mut appended = vec![Some(b"seed".as_slice())];
        assert_eq!(
            SerialStringTableUtil::append_decoded_string_table(&table, &mut appended),
            OK
        );
        let mut remapped = StringSlicePool::new(Style::Default);
        remapped.add(b"seed");
        let handles = SerialStringTableUtil::calc_string_slice_pool_map(&decoded, &mut remapped);
        write!(
            snapshot,
            "strings\t{}\t{}\t{}",
            decoded.len(),
            appended.len(),
            appended[0].unwrap().len()
        )
        .unwrap();
        for (entry, handle) in decoded.iter().zip(handles) {
            write!(
                snapshot,
                "\t{}:{}:{}",
                u8::from(entry.is_some()),
                entry.unwrap_or_default().len(),
                handle.index()
            )
            .unwrap();
        }
        snapshot.push('\n');

        let mut direct = StringSlicePool::new(Style::Default);
        direct.add(b"discard");
        assert_eq!(
            SerialStringTableUtil::decode_into_pool(&table, &mut direct),
            OK
        );
        let table = SerialStringTableUtil::encode_pool(&direct).unwrap();
        write!(snapshot, "pool\t{}\t{}\t", direct.len(), table.len()).unwrap();
        hex(snapshot, &table);
        snapshot.push('\n');

        snapshot.push_str("noncanonical");
        for entry in SerialStringTableUtil::decode_string_table(NONCANONICAL_STRINGS).unwrap() {
            write!(snapshot, "\t{}", entry.unwrap_or_default().len()).unwrap();
        }
        snapshot.push('\n');

        let extended = extended_string_table();
        let payload = &extended[5..];
        let encoded = SerialStringTableUtil::encode_string_table([payload]).unwrap();
        let decoded = SerialStringTableUtil::decode_string_table(&extended).unwrap();
        let entry = decoded[2].unwrap();
        writeln!(
            snapshot,
            "extended\t{}\t{}\t{}\t{}\t{}",
            encoded.len(),
            u8::from(encoded.as_slice() == payload),
            decoded.len(),
            entry.len(),
            u8::from(entry == payload)
        )
        .unwrap();
    }

    fn write_arrays(snapshot: &mut String) {
        let (blob, statuses) = array_blob();
        let root = RootChunk::from_bytes(&blob).unwrap().list();
        let has_empty = u8::from(root.find_data(EMPTY_TAG).unwrap().is_some());
        write!(
            snapshot,
            "arrayBytes\t{}\t{}\t{OK}\t{has_empty}\t",
            statuses[0], statuses[1]
        )
        .unwrap();
        hex(snapshot, &blob);
        snapshot.push('\n');
        for tag in [ARRAY_TAG, BAD_TAG, TRAILING_TAG, SHORT_TAG] {
            match SerialRiffUtil::read_array_chunk::<u32>(root.find_data(tag).unwrap().unwrap()) {
                Ok(values) => {
                    write!(snapshot, "arrayRead\t{OK}").unwrap();
                    for value in values {
                        write!(snapshot, "\t{value}").unwrap();
                    }
                    snapshot.push('\n');
                }
                Err(status) => writeln!(snapshot, "arrayRead\t{status}\t{}", 0x1234u32).unwrap(),
            }
        }
    }

    fn inst_bytes(entry: &IrSerialInst) -> &[u8] {
        const SIZE: usize = size_of::<IrSerialInst>();
        assert_eq!(SIZE, 16);
        // Every byte belongs to an initialized scalar or one of the eight payload bytes.
        unsafe { slice::from_raw_parts(ptr::from_ref(entry).cast(), SIZE) }
    }

    fn write_ir_records(snapshot: &mut String) {
        snapshot.push_str("layout");
        for value in [
            size_of::<IrSerialInst>(),
            align_of::<IrSerialInst>(),
            offset_of!(IrSerialInst, opcode),
            offset_of!(IrSerialInst, payload_type),
            offset_of!(IrSerialInst, padding),
            offset_of!(IrSerialInst, result_type_index),
            IrSerialInst::PAYLOAD_OFFSET,
            size_of::<InstRun>(),
            align_of::<InstRun>(),
            size_of::<SourceLocRun>(),
            align_of::<SourceLocRun>(),
            size_of::<PayloadInfo>(),
            size_of::<ArrayHeader>(),
            size_of::<StringIndex>(),
        ] {
            write!(snapshot, "\t{value}").unwrap();
        }
        snapshot.push('\n');

        let mut data = IrSerialData::default();
        write!(
            snapshot,
            "new\t{}\t{}\t",
            data.calc_size_in_bytes(),
            data.insts.len()
        )
        .unwrap();
        hex(snapshot, inst_bytes(&data.insts[0]));
        snapshot.push('\n');

        data.external_operands.extend((100..=103).map(InstIndex));
        for index in 0..PayloadType::COUNT as u8 {
            let kind = PayloadType(index);
            let with_words = |result, first, second| {
                IrSerialInst::with_payload_words(
                    117,
                    kind,
                    InstIndex(result),
                    [InstIndex(first), InstIndex(second)],
                )
            };
            let entry = with_words(41, 1, 3);
            let mut padded = entry;
            padded.padding = 255;
            let payload_info = kind.info().unwrap();
            write!(
                snapshot,
                "entry\t{index}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t",
                payload_info.num_operands,
                payload_info.num_strings,
                entry.num_operands().unwrap(),
                u8::from(entry == padded),
                u8::from(entry == with_words(41, 2, 3)),
                u8::from(entry == with_words(41, 1, 4)),
                u8::from(entry == with_words(42, 1, 3)),
            )
            .unwrap();
            hex(snapshot, inst_bytes(&entry));
            for operand in data.operands(&entry).unwrap() {
                write!(snapshot, "\t{}", operand.0).unwrap();
            }
            snapshot.push('\n');
            data.insts.push(entry);
        }

        data.child_runs.push(InstRun {
            parent_index: InstIndex(1),
            start_inst_index: InstIndex(2),
            num_children: 3,
        });
        data.raw_source_locs.push(RawSourceLoc(7));
        data.debug_source_loc_runs.push(SourceLocRun {
            source_loc: 13,
            start_inst_index: InstIndex(1),
            num_insts: 2,
        });
        data.string_table.push(b'x');
        let mut other = data.clone();
        let equal = other == data;
        other.child_runs[0].num_children = 4;
        write!(
            snapshot,
            "data\t{}\t{}\t{}",
            data.calc_size_in_bytes(),
            u8::from(equal),
            u8::from(other == data)
        )
        .unwrap();
        data.clear();
        write!(
            snapshot,
            "\t{}\t{}\t",
            data.calc_size_in_bytes(),
            data.insts.len()
        )
        .unwrap();
        hex(snapshot, inst_bytes(&data.insts[0]));
        snapshot.push('\n');
    }

    #[test]
    #[ignore = "requires pinned C++ serialization type probe"]
    fn serialization_layout_bytes_and_results_match_native() {
        let output = Command::new(env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut actual = String::new();
        write_tags(&mut actual);
        write_strings(&mut actual);
        write_arrays(&mut actual);
        write_ir_records(&mut actual);

        let actual = actual.as_bytes();
        let expected = &output.stdout;
        if let Some(index) = actual.iter().zip(expected).position(|(a, b)| a != b) {
            let summary = |bytes: &[u8]| {
                String::from_utf8_lossy(
                    &bytes[index.saturating_sub(40)..(index + 60).min(bytes.len())],
                )
                .into_owned()
            };
            panic!(
                "serialization mismatch at byte {index}\nRust: {}\nSlang: {}",
                summary(actual),
                summary(expected)
            );
        }
        assert_eq!(actual.len(), expected.len());
    }
}
