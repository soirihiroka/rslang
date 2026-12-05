// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-source-map-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::Arc;

use crate::{
    diagnostic_sink::{DiagnosticSink, DiagnosticSinkRef},
    include_system::FAIL,
    json_lexer::JsonLexer,
    json_native::{
        Conversion, ConversionError, FieldDefault, JsonRecord, JsonToNative, NativeString,
        NativeStringSlice, NativeToJson, RecordSchema,
    },
    json_parser::{IndentationStyle, JsonWriter, parse_json},
    json_value::{JsonBuilder, JsonContainer, JsonKind, JsonValue},
    source_loc::{PathInfo, SourceLoc, SourceManager},
    source_map::{Entry, SourceMap},
    string_slice_pool::Handle,
};

struct SourceMapFields {
    version: i32,
    file: NativeString,
    source_root: NativeString,
    sources: Vec<NativeStringSlice>,
    sources_content: Vec<JsonValue>,
    names: Vec<NativeStringSlice>,
    mappings: NativeStringSlice,
}

impl Default for SourceMapFields {
    fn default() -> Self {
        Self {
            version: 3,
            file: NativeString::default(),
            source_root: NativeString::default(),
            sources: Vec::new(),
            sources_content: Vec::new(),
            names: Vec::new(),
            mappings: NativeStringSlice::default(),
        }
    }
}

impl JsonRecord for SourceMapFields {
    fn json_schema() -> RecordSchema<Self> {
        let optional = Some(FieldDefault::Normal);
        RecordSchema::<Self>::new(b"SourceMap")
            .field(b"version", None, |f| &f.version, |f| &mut f.version)
            .field(b"file", None, |f| &f.file, |f| &mut f.file)
            .field(
                b"sourceRoot",
                optional,
                |f| &f.source_root,
                |f| &mut f.source_root,
            )
            .field(b"sources", None, |f| &f.sources, |f| &mut f.sources)
            .field(
                b"sourcesContent",
                optional,
                |f| &f.sources_content,
                |f| &mut f.sources_content,
            )
            .field(b"names", optional, |f| &f.names, |f| &mut f.names)
            .field(b"mappings", None, |f| &f.mappings, |f| &mut f.mappings)
    }
}

const VLQ_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn decode_delta(segment: &mut &[u8]) -> Conversion<isize> {
    let mut magnitude_and_sign = 0u128;
    let mut digits = segment.iter();
    for shift in (0..=isize::BITS).step_by(5) {
        let digit = match digits.next().copied() {
            Some(byte @ b'A'..=b'Z') => byte - b'A',
            Some(byte @ b'a'..=b'z') => byte - b'a' + 26,
            Some(byte @ b'0'..=b'9') => byte - b'0' + 52,
            Some(b'+') => 62,
            Some(b'/') => 63,
            // The pinned decoder also indexes the C string table's terminator.
            Some(0) => 64,
            _ => return Err(ConversionError::Status(FAIL)),
        };
        magnitude_and_sign |= u128::from(digit & 31) << shift;
        if digit & 32 == 0 {
            *segment = digits.as_slice();
            let magnitude = (magnitude_and_sign >> 1) as i128;
            let signed = if magnitude_and_sign & 1 == 0 {
                magnitude
            } else {
                -magnitude
            };
            return signed.try_into().map_err(|_| ConversionError::Status(FAIL));
        }
    }
    Err(ConversionError::Status(FAIL))
}

fn encode_delta(delta: isize, out: &mut Vec<u8>) {
    let mut encoded = (delta.unsigned_abs() as u128) * 2 + u128::from(delta < 0);
    loop {
        let digit = (encoded & 31) as usize;
        encoded >>= 5;
        out.push(VLQ_TABLE[digit + usize::from(encoded != 0) * 32]);
        if encoded == 0 {
            break;
        }
    }
}

fn split_mappings(bytes: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    bytes
        .split_inclusive(move |&byte| byte == separator)
        .map(move |chunk| chunk.strip_suffix(&[separator]).unwrap_or(chunk))
}

fn apply_delta(position: &mut isize, segment: &mut &[u8]) -> Conversion {
    let delta = decode_delta(segment)?;
    *position = position
        .checked_add(delta)
        .filter(|&pos| pos >= 0)
        .ok_or(ConversionError::Status(FAIL))?;
    Ok(())
}

fn decode_mappings(bytes: &[u8], output: &mut SourceMap) -> Conversion {
    let mut entry = Entry::default();
    output
        .line_starts
        .resize(split_mappings(bytes, b';').count() + 1, 0);
    for (line_index, line) in split_mappings(bytes, b';').enumerate() {
        output.line_starts[line_index] = output.line_entries.len();
        entry.generated_column = 0;
        for mut segment in split_mappings(line, b',') {
            apply_delta(&mut entry.generated_column, &mut segment)?;
            if !segment.is_empty() {
                apply_delta(&mut entry.source_file_index, &mut segment)?;
                apply_delta(&mut entry.source_line, &mut segment)?;
                apply_delta(&mut entry.source_column, &mut segment)?;
                if !segment.is_empty() {
                    apply_delta(&mut entry.name_index, &mut segment)?;
                }
            }
            output.line_entries.push(entry);
        }
    }
    *output
        .line_starts
        .last_mut()
        .expect("terminal generated line") = output.line_entries.len();
    Ok(())
}

fn encode_mappings(source_map: &SourceMap) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut previous = Entry::default();
    for line in 0..source_map.generated_line_count() {
        if line != 0 {
            bytes.push(b';');
        }
        previous.generated_column = 0;
        for (column_index, entry) in source_map.entries_for_line(line).iter().enumerate() {
            if column_index != 0 {
                bytes.push(b',');
            }
            encode_delta(
                entry
                    .generated_column
                    .wrapping_sub(previous.generated_column),
                &mut bytes,
            );
            previous.generated_column = entry.generated_column;

            let source_file = entry
                .source_file_index
                .wrapping_sub(previous.source_file_index);
            let source_line = entry.source_line.wrapping_sub(previous.source_line);
            let source_column = entry.source_column.wrapping_sub(previous.source_column);
            let name = entry.name_index.wrapping_sub(previous.name_index);
            // The pinned encoder includes the source fields whenever the
            // previous name index was nonzero, even when the source did not change.
            if source_file != 0
                || source_line != 0
                || source_column != 0
                || previous.name_index != 0
            {
                encode_delta(source_file, &mut bytes);
                encode_delta(source_line, &mut bytes);
                encode_delta(source_column, &mut bytes);
                previous.source_file_index = entry.source_file_index;
                previous.source_line = entry.source_line;
                previous.source_column = entry.source_column;

                if name != 0 {
                    encode_delta(name, &mut bytes);
                    previous.name_index = entry.name_index;
                }
            }
        }
    }
    bytes
}

/// Decode a Slang source map already parsed into the given JSON container.
pub fn decode(
    container: &mut JsonContainer,
    root: &JsonValue,
    sink: &mut DiagnosticSink,
    output: &mut SourceMap,
) -> Conversion {
    output.clear();
    let mut fields = SourceMapFields::default();
    JsonToNative { container, sink }.convert(root, &mut fields)?;

    output.file = fields.file.0;
    output.source_root = fields.source_root.0;
    output
        .sources
        .extend(fields.sources.iter().map(|s| output.slice_pool.add(&s.0)));
    for source_content in fields.sources_content.iter().take(output.sources.len()) {
        let handle = if source_content.kind() == JsonKind::String {
            output.slice_pool.add(container.get_string(source_content))
        } else {
            Handle::NULL
        };
        output.sources_content.push(handle);
    }
    output
        .names
        .extend(fields.names.iter().map(|s| output.slice_pool.add(&s.0)));
    decode_mappings(&fields.mappings.0, output)
}

/// Encode the source map as a value in the given JSON container.
pub fn encode(
    source_map: &SourceMap,
    container: &mut JsonContainer,
    sink: &mut DiagnosticSink,
) -> Conversion<JsonValue> {
    let slices = |handles: &[Handle]| {
        handles
            .iter()
            .map(|&handle| {
                NativeStringSlice(
                    source_map
                        .slice_pool
                        .get(handle)
                        .unwrap_or_default()
                        .to_vec(),
                )
            })
            .collect()
    };
    let sources_content = source_map
        .sources_content
        .iter()
        .map(|&handle| {
            let location = SourceLoc::default();
            if let Some(bytes) = source_map.slice_pool.get(handle) {
                container.create_string(bytes, location)
            } else {
                JsonValue::null(location)
            }
        })
        .collect();
    let fields = SourceMapFields {
        version: 3,
        file: NativeString(source_map.file.clone()),
        source_root: NativeString(source_map.source_root.clone()),
        sources: slices(&source_map.sources),
        sources_content,
        names: slices(&source_map.names),
        mappings: NativeStringSlice(encode_mappings(source_map)),
    };
    NativeToJson { container, sink }.convert(&fields)
}

pub fn read(blob: Arc<[u8]>, output: &mut SourceMap) -> Conversion {
    read_with_sink(blob, None, output)
}

pub fn read_with_sink(
    blob: Arc<[u8]>,
    parent: Option<DiagnosticSinkRef>,
    output: &mut SourceMap,
) -> Conversion {
    output.clear();
    let source_manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(source_manager.clone()), None);
    sink.set_parent_sink(parent);
    let file = source_manager.create_source_file_with_blob(PathInfo::default(), blob);
    let view = source_manager.create_source_view(file, None, SourceLoc::default());
    let mut container = JsonContainer::new(Some(source_manager));
    let mut lexer = JsonLexer::new(&view, &mut sink)?;
    let root = {
        let mut builder = JsonBuilder::new(&mut container, 0);
        if !parse_json(&mut lexer, &mut builder, &mut sink)? {
            return Err(ConversionError::Status(FAIL));
        }
        builder.root().clone()
    };
    decode(&mut container, &root, &mut sink, output)
}

pub fn write(source_map: &SourceMap) -> Conversion<Arc<[u8]>> {
    let mut sink = DiagnosticSink::new(Some(SourceManager::new(None, None)), None);
    write_with_sink(source_map, &mut sink)
}

pub fn write_with_sink(source_map: &SourceMap, sink: &mut DiagnosticSink) -> Conversion<Arc<[u8]>> {
    let mut container = JsonContainer::new(sink.source_manager().cloned());
    let root = encode(source_map, &mut container, sink)?;
    let mut writer = JsonWriter::new(IndentationStyle::Allman, -1);
    container.traverse_recursively(&root, &mut writer);
    Ok(std::mem::take(writer.builder()).into())
}
