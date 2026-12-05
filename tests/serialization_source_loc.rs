// Parity fixture for slang-serialize-source-loc.cpp at 3024065830519bee5e45a13599ee5a6051edd90b.

use rslang::{
    include_system::{FAIL, OK},
    riff::{BuildCursor, Builder, RootChunk},
    serialize_source_loc::{
        SerialSourceLocData, SerialSourceLocReader, SerialSourceLocWriter, SerialSourceRange,
        SourceLocSerialContext, deserialize_source_loc, serialize_source_loc,
    },
    serialize_types::SerialBinary,
    source_loc::{PathInfo, SourceLoc, SourceLocType, SourceManager, SourceViewRef},
};

fn at(view: &SourceViewRef, offset: u32) -> SourceLoc {
    view.read().unwrap().range().loc_at(offset).unwrap()
}

fn fixture() -> ([u32; 8], SerialSourceLocData) {
    let manager = SourceManager::default();
    let primary = manager.create_source_file_with_string(
        PathInfo::from_string(b"first.slang".to_vec()),
        b"aa\nbb\ncc\ndd\nee\n",
    );
    let secondary = manager.create_source_file_with_string(
        PathInfo::from_string(b"second.slang".to_vec()),
        b"one\r\ntwo\nthree",
    );
    let first = manager.create_source_view(primary.clone(), None, SourceLoc::default());
    let second = manager.create_source_view(secondary, None, SourceLoc::default());
    let duplicate = manager.create_source_view(primary, None, SourceLoc::default());
    let first_directive = at(&first, 6);
    let default_directive = at(&first, 12);
    let alternate_directive = at(&duplicate, 6);
    first
        .write()
        .unwrap()
        .add_line_directive(first_directive, b"mapped.slang", 120);
    first
        .write()
        .unwrap()
        .add_default_line_directive(default_directive);
    duplicate
        .write()
        .unwrap()
        .add_line_directive(alternate_directive, b"alternate.slang", 500);

    let mut writer = SerialSourceLocWriter::new(manager);
    let samples = [
        SourceLoc::default(),
        at(&second, 6),
        at(&first, 0),
        at(&first, 7),
        at(&duplicate, 8),
        at(&first, 10),
        at(&first, 15),
        at(&second, 14),
    ]
    .map(|loc| writer.add_source_loc(loc).unwrap());
    let mut saved = SerialSourceLocData::default();
    writer.write(&mut saved).unwrap();
    (samples, saved)
}

fn riff_bytes(saved: &SerialSourceLocData) -> Vec<u8> {
    let mut builder = Builder::default();
    let mut cursor = BuildCursor::new(&mut builder);
    cursor.begin_list(SerialBinary::CONTAINER);
    assert_eq!(saved.write_to(&mut cursor), OK);
    cursor.end();
    builder.write_to_blob().unwrap().buffer().unwrap().to_vec()
}

fn restore(bytes: &[u8]) -> SerialSourceLocData {
    let list = RootChunk::from_bytes(bytes).unwrap().list();
    let debug = list.find_list(SerialSourceLocData::DEBUG).unwrap().unwrap();
    let mut restored = SerialSourceLocData::default();
    restored.read_from(debug).unwrap();
    restored
}

fn destination() -> SourceManager {
    let manager = SourceManager::default();
    let existing =
        manager.create_source_file_with_string(PathInfo::from_string(b"seed".to_vec()), b"049");
    manager.create_source_view(existing, None, SourceLoc::default());
    manager
}

#[test]
fn debug_riff_round_trip_rebases_locations_and_reconstructs_paths() {
    let (samples, saved) = fixture();
    assert_eq!(samples, [0, 7, 16, 23, 24, 26, 31, 15]);
    let restored = restore(&riff_bytes(&saved));
    assert_eq!(restored, saved);
    assert_eq!(restored.source_infos.len(), 2);
    assert_eq!(restored.line_infos.len(), 3);
    assert_eq!(restored.adjusted_line_infos.len(), 3);

    let destination = destination();
    let mut reader = SerialSourceLocReader::default();
    reader.read(&restored, Some(&destination)).unwrap();
    let loc = reader.get_source_loc(samples[4]);
    let nominal = destination.humane_loc(loc, SourceLocType::Nominal);
    let actual = destination.humane_loc(loc, SourceLocType::Actual);
    assert_eq!(nominal.path.found_path, b"mapped.slang");
    assert_eq!(actual.path.found_path, b"first.slang");
    assert_eq!((nominal.line, nominal.column), (119, 3));
    assert_eq!((actual.line, actual.column), (3, 3));

    let mut range = SerialSourceRange::INVALID;
    let fix = reader.calc_fix_source_loc(samples[4], &mut range);
    assert_eq!(fix, 4);
    assert_eq!(
        SerialSourceLocReader::calc_fixed_loc(samples[4], fix, range),
        loc
    );
    assert_eq!(reader.calc_fix_source_loc(1000, &mut range), 0);
    assert_eq!(range, SerialSourceRange::INVALID);
    reader.get_source_loc(samples[4]);
    reader.read(&restored, None).unwrap();
    assert!(!reader.get_source_loc(samples[4]).is_valid());
}

#[test]
fn malformed_line_map_cannot_consume_the_destination_location_space() {
    let (_, mut data) = fixture();
    let destination = destination();
    let initial = destination.next_range_start();
    let mut reader = SerialSourceLocReader::default();
    data.source_infos[1].num_adjusted_line_infos += 1;
    assert_eq!(reader.read(&data, Some(&destination)), Err(FAIL));
    data.source_infos[1].num_adjusted_line_infos -= 1;
    data.source_infos[1].num_lines = 0;
    data.source_infos[1].num_line_infos = 0;
    data.source_infos[1].num_adjusted_line_infos = 0;
    assert_eq!(reader.read(&data, Some(&destination)), Err(FAIL));
    assert_eq!(destination.next_range_start(), initial);
    assert!(reader.find_view_index(7).is_none());
}

#[test]
fn manually_supplied_offsets_can_include_several_lines_at_one_byte() {
    let source = SourceManager::default();
    let file = source.create_source_file_with_size(PathInfo::found(b"virtual.slang".to_vec()), 1);
    file.write().unwrap().set_line_break_offsets(&[0, 0, 1]);
    let view = source.create_source_view(file, None, SourceLoc::default());
    let mut writer = SerialSourceLocWriter::new(source);
    let sample = writer.add_source_loc(at(&view, 1)).unwrap();
    let mut data = SerialSourceLocData::default();
    writer.write(&mut data).unwrap();

    let destination = SourceManager::default();
    let mut reader = SerialSourceLocReader::default();
    reader.read(&data, Some(&destination)).unwrap();
    let loc = reader.get_source_loc(sample);
    let view = destination.find_source_view(loc).unwrap();
    assert_eq!(
        view.read()
            .unwrap()
            .file()
            .read()
            .unwrap()
            .line_break_offsets(),
        &[0, 0, 1]
    );
    let humane = destination.humane_loc(loc, SourceLocType::Actual);
    assert_eq!((humane.line, humane.column), (3, 1));
}

#[test]
fn optional_source_locations_survive_stripped_debug_data() {
    struct Stripped;
    impl SourceLocSerialContext for Stripped {}
    let mut context = Stripped;
    let mut loc = SourceLoc::from_raw(17);
    assert_eq!(serialize_source_loc(&mut context, loc), Ok(None));
    deserialize_source_loc(&mut context, Some(6), &mut loc);
    assert_eq!(loc.raw(), 17);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned native serialization-source-loc probe"]
fn debug_source_location_bytes_and_reconstructed_views_match_native() {
    use std::{env, fmt::Write, process::Command};

    let (samples, saved) = fixture();
    let bytes = riff_bytes(&saved);
    let restored = restore(&bytes);
    let mut snapshot = String::from("samples");
    for sample in samples {
        write!(snapshot, "\t{sample}").unwrap();
    }
    write!(
        snapshot,
        "\ndebug\t{}\t0\t{}\t",
        saved.calc_size_in_bytes(),
        u8::from(saved == restored)
    )
    .unwrap();
    for byte in bytes {
        write!(snapshot, "{byte:02x}").unwrap();
    }
    snapshot.push_str("\nread\t0\n");

    let destination = destination();
    let mut reader = SerialSourceLocReader::default();
    reader.read(&restored, Some(&destination)).unwrap();
    for sample in samples {
        let mut range = SerialSourceRange::INVALID;
        let fix = reader.calc_fix_source_loc(sample, &mut range);
        let loc = reader.get_source_loc(sample);
        let index = |index: Option<usize>| index.map_or(-1, |index| index as isize);
        write!(
            snapshot,
            "loc\t{}\t{}\t{}\t{fix}\t{}:{}",
            index(restored.find_source_info_index(sample)),
            index(reader.find_view_index(sample)),
            loc.raw(),
            range.start,
            range.end
        )
        .unwrap();
        if loc.is_valid() {
            let relocated = SerialSourceLocReader::calc_fixed_loc(sample, fix, range);
            write!(snapshot, "\t{}", relocated.raw()).unwrap();
            for kind in [SourceLocType::Nominal, SourceLocType::Actual] {
                let humane = destination.humane_loc(loc, kind);
                let path = String::from_utf8(humane.path.found_path).unwrap();
                write!(snapshot, "\t{path}:{}:{}", humane.line, humane.column).unwrap();
            }
        }
        snapshot.push('\n');
    }

    let probe = env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap();
    let output = Command::new(probe).arg("source-loc").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(snapshot, String::from_utf8(output.stdout).unwrap());
}
