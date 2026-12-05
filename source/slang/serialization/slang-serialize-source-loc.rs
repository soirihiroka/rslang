// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize-source-loc.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::Arc;

use indexmap::IndexMap;

use crate::{
    include_system::{FAIL, OK, SlangResult},
    riff::{BuildCursor, FourCC, ListChunk},
    serialize_types::{
        SerialArrayElement, SerialListUtil, SerialRiffUtil, SerialStringTableUtil, StringIndex,
    },
    source_loc::{
        LineDirective, PathInfo, PathKind, SourceFileRef, SourceLoc, SourceManager, SourceViewRef,
    },
    string_slice_pool::{Handle, StringSlicePool, Style},
};

pub type SerialSourceLoc = u32;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct SerialSourceRange {
    pub start: SerialSourceLoc,
    pub end: SerialSourceLoc,
}

impl SerialSourceRange {
    pub const INVALID: Self = Self {
        start: u32::MAX,
        end: u32::MAX,
    };

    pub const fn contains(self, loc: SerialSourceLoc) -> bool {
        self.start <= loc && loc <= self.end
    }

    pub const fn size(self) -> u32 {
        self.end.wrapping_sub(self.start)
    }

    pub fn source_loc(self, loc: SerialSourceLoc, view: &SourceViewRef) -> SourceLoc {
        if loc == 0 || !self.contains(loc) {
            return SourceLoc::default();
        }
        view.read()
            .unwrap()
            .range()
            .begin
            .offset(i64::from(loc - self.start))
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct SerialSourceInfo {
    pub path_index: StringIndex,
    pub range: SerialSourceRange,
    pub num_lines: u32,
    pub line_infos_start: u32,
    pub num_line_infos: u32,
    pub adjusted_line_infos_start: u32,
    pub num_adjusted_line_infos: u32,
}

impl PartialEq for SerialSourceInfo {
    fn eq(&self, other: &Self) -> bool {
        // Slang compares only the identity and regular line-info slice here.
        self.path_index == other.path_index
            && self.range == other.range
            && self.line_infos_start == other.line_infos_start
            && self.num_line_infos == other.num_line_infos
    }
}

impl Eq for SerialSourceInfo {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct LineInfo {
    pub line_start_offset: u32,
    pub line_index: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct AdjustedLineInfo {
    pub line_info: LineInfo,
    pub adjusted_line_index: u32,
    pub path_string_index: StringIndex,
}

fn encode_words<const N: usize>(words: [u32; N], output: &mut Vec<u8>) {
    for word in words {
        output.extend_from_slice(&word.to_ne_bytes());
    }
}

fn decode_words<const N: usize>(bytes: &[u8]) -> Option<[u32; N]> {
    let (words, trailing) = bytes.as_chunks::<4>();
    if words.len() != N || !trailing.is_empty() {
        return None;
    }
    let words: &[[u8; 4]; N] = words.try_into().ok()?;
    Some(words.map(u32::from_ne_bytes))
}

impl SerialArrayElement for LineInfo {
    const ELEMENT_SIZE: usize = 8;

    fn encode_into(&self, output: &mut Vec<u8>) {
        encode_words([self.line_start_offset, self.line_index], output);
    }
    fn decode_from(bytes: &[u8]) -> Option<Self> {
        let [line_start_offset, line_index] = decode_words(bytes)?;
        Some(Self {
            line_start_offset,
            line_index,
        })
    }
}

impl SerialArrayElement for AdjustedLineInfo {
    const ELEMENT_SIZE: usize = 16;

    fn encode_into(&self, output: &mut Vec<u8>) {
        encode_words(
            [
                self.line_info.line_start_offset,
                self.line_info.line_index,
                self.adjusted_line_index,
                self.path_string_index.0,
            ],
            output,
        );
    }
    fn decode_from(bytes: &[u8]) -> Option<Self> {
        let [line_start_offset, line_index, adjusted_line_index, path] = decode_words(bytes)?;
        Some(Self {
            line_info: LineInfo {
                line_start_offset,
                line_index,
            },
            adjusted_line_index,
            path_string_index: StringIndex(path),
        })
    }
}

impl SerialArrayElement for SerialSourceInfo {
    const ELEMENT_SIZE: usize = 32;

    fn encode_into(&self, output: &mut Vec<u8>) {
        encode_words(
            [
                self.path_index.0,
                self.range.start,
                self.range.end,
                self.num_lines,
                self.line_infos_start,
                self.num_line_infos,
                self.adjusted_line_infos_start,
                self.num_adjusted_line_infos,
            ],
            output,
        );
    }

    fn decode_from(bytes: &[u8]) -> Option<Self> {
        let [
            path,
            start,
            end,
            num_lines,
            line_infos_start,
            num_line_infos,
            adjusted_line_infos_start,
            num_adjusted_line_infos,
        ] = decode_words(bytes)?;
        Some(Self {
            path_index: StringIndex(path),
            range: SerialSourceRange { start, end },
            num_lines,
            line_infos_start,
            num_line_infos,
            adjusted_line_infos_start,
            num_adjusted_line_infos,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct SerialSourceLocData {
    pub string_table: Vec<u8>,
    pub line_infos: Vec<LineInfo>,
    pub adjusted_line_infos: Vec<AdjustedLineInfo>,
    pub source_infos: Vec<SerialSourceInfo>,
}

impl SerialSourceLocData {
    pub const DEBUG: FourCC = FourCC::from_bytes(*b"Sdeb");
    pub const DEBUG_STRINGS: FourCC = FourCC::from_bytes(*b"Sdst");
    pub const DEBUG_LINES: FourCC = FourCC::from_bytes(*b"Sdln");
    pub const DEBUG_ADJUSTED_LINES: FourCC = FourCC::from_bytes(*b"Sdal");
    pub const DEBUG_SOURCES: FourCC = FourCC::from_bytes(*b"Sdso");

    pub fn clear(&mut self) {
        self.line_infos.clear();
        self.adjusted_line_infos.clear();
        self.source_infos.clear();
        self.string_table.clear();
    }

    pub fn calc_size_in_bytes(&self) -> usize {
        SerialListUtil::calc_array_size(&self.string_table)
            + SerialListUtil::calc_array_size(&self.line_infos)
            + SerialListUtil::calc_array_size(&self.source_infos)
            + SerialListUtil::calc_array_size(&self.adjusted_line_infos)
    }

    pub fn find_source_info_index(&self, loc: SerialSourceLoc) -> Option<usize> {
        self.source_infos
            .iter()
            .position(|source| source.range.contains(loc))
    }

    pub fn write_to(&self, cursor: &mut BuildCursor<'_, '_>) -> SlangResult {
        let mut debug = cursor.scoped_list(Self::DEBUG);
        macro_rules! write {
            ($id:ident, $field:ident) => {
                let status = SerialRiffUtil::write_array_chunk(Self::$id, &self.$field, &mut debug);
                if status < 0 {
                    return status;
                }
            };
        }
        write!(DEBUG_STRINGS, string_table);
        write!(DEBUG_LINES, line_infos);
        write!(DEBUG_ADJUSTED_LINES, adjusted_line_infos);
        write!(DEBUG_SOURCES, source_infos);
        OK
    }

    pub fn read_from(&mut self, chunk: ListChunk<'_>) -> Result<(), SlangResult> {
        assert_eq!(chunk.chunk().type_code(), Self::DEBUG);
        self.clear();
        for child in chunk.children() {
            let Some(data) = child?.as_data() else {
                continue;
            };
            match data.chunk().type_code() {
                Self::DEBUG_STRINGS => self.string_table = SerialRiffUtil::read_array_chunk(data)?,
                Self::DEBUG_LINES => self.line_infos = SerialRiffUtil::read_array_chunk(data)?,
                Self::DEBUG_ADJUSTED_LINES => {
                    self.adjusted_line_infos = SerialRiffUtil::read_array_chunk(data)?
                }
                Self::DEBUG_SOURCES => self.source_infos = SerialRiffUtil::read_array_chunk(data)?,
                _ => {}
            }
        }
        Ok(())
    }
}

impl PartialEq for SerialSourceLocData {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || (SerialListUtil::is_equal(&self.string_table, &other.string_table)
                && SerialListUtil::is_equal(&self.line_infos, &other.line_infos)
                && SerialListUtil::is_equal(&self.adjusted_line_infos, &other.adjusted_line_infos)
                && SerialListUtil::is_equal(&self.source_infos, &other.source_infos))
    }
}
impl Eq for SerialSourceLocData {}

struct WrittenSource {
    file: SourceFileRef,
    base: SerialSourceLoc,
    used_lines: Vec<bool>,
    line_infos: Vec<LineInfo>,
    adjusted_line_infos: Vec<AdjustedLineInfo>,
}

pub struct SerialSourceLocWriter {
    manager: SourceManager,
    strings: StringSlicePool,
    next: SerialSourceLoc,
    files: IndexMap<usize, WrittenSource>,
}

impl SerialSourceLocWriter {
    pub fn new(manager: SourceManager) -> Self {
        Self {
            manager,
            strings: StringSlicePool::new(Style::Default),
            next: 1,
            files: IndexMap::new(),
        }
    }

    pub fn add_source_loc(&mut self, loc: SourceLoc) -> Result<SerialSourceLoc, SlangResult> {
        if !loc.is_valid() {
            return Ok(0);
        }
        let Some(view) = self.manager.find_source_view(loc) else {
            return Ok(0);
        };
        let view = view.read().unwrap();
        let manager = view.source_manager();
        let file_ref = view.file();
        let file = file_ref.read().unwrap();
        let offset = loc
            .raw()
            .checked_sub(view.range().begin.raw())
            .ok_or(FAIL)?;
        let line = file.line_index_from_offset(offset);
        let line_offset = *file.line_break_offsets().get(line).ok_or(FAIL)?;
        let identity = Arc::as_ptr(file_ref) as usize;

        let source = match self.files.entry(identity) {
            indexmap::map::Entry::Occupied(entry) => entry.into_mut(),
            indexmap::map::Entry::Vacant(entry) => {
                let base = self.next;
                self.next = base
                    .checked_add(view.range().size())
                    .and_then(|end| end.checked_add(1))
                    .ok_or(FAIL)?;
                entry.insert(WrittenSource {
                    file: file_ref.clone(),
                    base,
                    used_lines: vec![false; file.line_break_offsets().len()],
                    line_infos: Vec::new(),
                    adjusted_line_infos: Vec::new(),
                })
            }
        };

        let used = source.used_lines.get_mut(line).ok_or(FAIL)?;
        if !*used {
            let line_info = LineInfo {
                line_start_offset: line_offset,
                line_index: line as u32,
            };
            if let Some(entry) = view
                .find_entry_index(loc)
                .map(|entry| view.directives()[entry])
            {
                let mut path = StringIndex::NULL;
                if entry.path != Handle::NULL && entry.path != Handle::EMPTY {
                    let bytes = manager.get_path_from_handle(entry.path).ok_or(FAIL)?;
                    path = StringIndex(self.strings.add(&bytes).index() as u32);
                }
                source.adjusted_line_infos.push(AdjustedLineInfo {
                    line_info,
                    path_string_index: path,
                    adjusted_line_index: (line as u32).wrapping_add(entry.line_adjustment as u32),
                });
            } else {
                source.line_infos.push(line_info);
            }
            *used = true;
        }
        source.base.checked_add(offset).ok_or(FAIL)
    }

    pub fn write(&mut self, out: &mut SerialSourceLocData) -> Result<(), SlangResult> {
        out.clear();
        for source in self.files.values() {
            let file = source.file.read().unwrap();
            let size = u32::try_from(file.content_size()).map_err(|_| FAIL)?;
            let end = source.base.checked_add(size).ok_or(FAIL)?;
            let path_index = StringIndex(self.strings.add(&file.path().found_path).index() as u32);
            out.source_infos.push(SerialSourceInfo {
                path_index,
                range: SerialSourceRange {
                    start: source.base,
                    end,
                },
                num_lines: file.line_break_offsets().len() as u32,
                line_infos_start: out.line_infos.len() as u32,
                num_line_infos: source.line_infos.len() as u32,
                adjusted_line_infos_start: out.adjusted_line_infos.len() as u32,
                num_adjusted_line_infos: source.adjusted_line_infos.len() as u32,
            });
            out.line_infos.extend_from_slice(&source.line_infos);
            out.adjusted_line_infos
                .extend_from_slice(&source.adjusted_line_infos);
        }
        out.string_table = SerialStringTableUtil::encode_pool(&self.strings)?;
        Ok(())
    }
}

struct ReadView {
    serial_range: SerialSourceRange,
    view: SourceViewRef,
}

#[derive(Default)]
pub struct SerialSourceLocReader {
    views: Vec<ReadView>,
    last_view: Option<usize>,
}

impl SerialSourceLocReader {
    pub fn find_view_index(&self, loc: SerialSourceLoc) -> Option<usize> {
        self.views
            .iter()
            .position(|view| view.serial_range.contains(loc))
    }

    fn view_for(&mut self, loc: SerialSourceLoc) -> Option<&ReadView> {
        if let Some(index) = self.last_view
            && self.views[index].serial_range.contains(loc)
        {
            return self.views.get(index);
        }
        self.last_view = self.find_view_index(loc);
        self.last_view.and_then(|index| self.views.get(index))
    }

    pub fn get_source_loc(&mut self, loc: SerialSourceLoc) -> SourceLoc {
        if loc == 0 {
            return SourceLoc::default();
        }
        self.view_for(loc).map_or_else(SourceLoc::default, |view| {
            view.serial_range.source_loc(loc, &view.view)
        })
    }

    pub fn calc_fix_source_loc(
        &mut self,
        loc: SerialSourceLoc,
        range: &mut SerialSourceRange,
    ) -> i32 {
        let Some(view) = self.view_for(loc) else {
            *range = SerialSourceRange::INVALID;
            return 0;
        };
        *range = view.serial_range;
        let base = view.view.read().unwrap().range().begin.raw();
        base.wrapping_sub(range.start) as i32
    }

    pub fn calc_fixed_loc(loc: SerialSourceLoc, fix: i32, range: SerialSourceRange) -> SourceLoc {
        debug_assert!(range.contains(loc));
        SourceLoc::from_raw(loc.wrapping_add_signed(fix))
    }

    pub fn read(
        &mut self,
        data: &SerialSourceLocData,
        manager: Option<&SourceManager>,
    ) -> Result<(), SlangResult> {
        self.views.clear();
        self.last_view = None;
        let Some(manager) = manager.filter(|_| !data.source_infos.is_empty()) else {
            return Ok(());
        };

        let paths = SerialStringTableUtil::decode_string_table(&data.string_table)?;
        let mut next = manager.next_range_start().raw();
        let mut sources = Vec::new();
        sources
            .try_reserve_exact(data.source_infos.len())
            .map_err(|_| FAIL)?;
        for info in &data.source_infos {
            let size = info.range.end.checked_sub(info.range.start).ok_or(FAIL)?;
            next = next
                .checked_add(size)
                .and_then(|end| end.checked_add(1))
                .ok_or(FAIL)?;
            let path = paths
                .get(info.path_index.0 as usize)
                .ok_or(FAIL)?
                .unwrap_or_default();
            let start = info.line_infos_start as usize;
            let end = start
                .checked_add(info.num_line_infos as usize)
                .ok_or(FAIL)?;
            let lines = data.line_infos.get(start..end).ok_or(FAIL)?;
            let start = info.adjusted_line_infos_start as usize;
            let end = start
                .checked_add(info.num_adjusted_line_infos as usize)
                .ok_or(FAIL)?;
            let mut adjusted = data
                .adjusted_line_infos
                .get(start..end)
                .ok_or(FAIL)?
                .to_vec();
            if adjusted
                .iter()
                .any(|line| line.path_string_index.0 as usize >= paths.len())
            {
                return Err(FAIL);
            }
            let offsets = reconstruct_line_offsets(size, info.num_lines, lines, &adjusted)?;
            adjusted.sort_unstable_by_key(|line| line.line_info.line_start_offset);
            sources.push((info.range, path, offsets, adjusted));
        }

        let mut handles = Vec::with_capacity(paths.len());
        handles.extend([Handle::NULL, Handle::EMPTY]);
        handles.extend(
            paths[2..]
                .iter()
                .map(|path| manager.add_path(path.unwrap_or_default())),
        );
        for (range, path, offsets, adjusted) in sources {
            let file = manager.create_source_file_with_size(
                PathInfo {
                    kind: PathKind::FoundPath,
                    found_path: path.to_vec(),
                    unique_identity: Vec::new(),
                },
                range.size() as usize,
            );
            file.write().unwrap().set_line_break_offsets(&offsets);
            let view = manager.create_source_view(file, None, SourceLoc::default());
            if !adjusted.is_empty() {
                let mut view = view.write().unwrap();
                let base = view.range().begin;
                let entries: Vec<_> = adjusted
                    .iter()
                    .map(|line| LineDirective {
                        start: base.offset(i64::from(line.line_info.line_start_offset)),
                        path: handles[line.path_string_index.0 as usize],
                        line_adjustment: (line.adjusted_line_index as i32)
                            .wrapping_sub(line.line_info.line_index as i32),
                    })
                    .collect();
                view.set_directives(&entries);
            }
            self.views.push(ReadView {
                serial_range: range,
                view,
            });
        }
        Ok(())
    }
}

fn reconstruct_line_offsets(
    size: u32,
    count: u32,
    lines: &[LineInfo],
    adjusted: &[AdjustedLineInfo],
) -> Result<Vec<u32>, SlangResult> {
    if count == 0 || i32::try_from(count).is_err() {
        return Err(FAIL);
    }
    let mut sorted: Vec<_> = adjusted.iter().map(|entry| entry.line_info).collect();
    sorted.extend_from_slice(lines);
    sorted.sort_unstable_by_key(|line| line.line_start_offset);

    let mut offsets = Vec::new();
    offsets
        .try_reserve_exact(count as usize)
        .map_err(|_| FAIL)?;
    for line in sorted {
        let index = line.line_index as usize;
        let offset = line.line_start_offset;
        if line.line_index >= count || index < offsets.len() || offset > size {
            return Err(FAIL);
        }
        if index > offsets.len() {
            // Unrecorded lines end immediately before the next recorded line starts.
            offsets.resize(index, offset.checked_sub(1).ok_or(FAIL)?);
        }
        offsets.push(offset);
    }
    offsets.resize(count as usize, size);
    Ok(offsets)
}

/// The optional location reader and writer maintained by an AST or IR serializer.
pub trait SourceLocSerialContext {
    fn source_loc_reader(&mut self) -> Option<&mut SerialSourceLocReader> {
        None
    }

    fn source_loc_writer(&mut self) -> Option<&mut SerialSourceLocWriter> {
        None
    }
}

pub fn serialize_source_loc(
    context: &mut impl SourceLocSerialContext,
    loc: SourceLoc,
) -> Result<Option<SerialSourceLoc>, SlangResult> {
    context
        .source_loc_writer()
        .map(|writer| writer.add_source_loc(loc))
        .transpose()
}

pub fn deserialize_source_loc(
    context: &mut impl SourceLocSerialContext,
    raw: Option<SerialSourceLoc>,
    loc: &mut SourceLoc,
) {
    if let Some(raw) = raw
        && let Some(reader) = context.source_loc_reader()
    {
        *loc = reader.get_source_loc(raw);
    }
}
