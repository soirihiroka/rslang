// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-blob-builder.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    iter, mem,
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::{
    blob::{ListBlob, SlangBlob},
    castable::ComPtr,
    include_system::{FAIL, OK, SlangResult},
    stream::{FileAccess, OwnedMemoryStream, Stream},
};

const ARENA_BLOCK: usize = 4096;
const ARENA_ALIGNMENT: usize = size_of::<usize>();
const ARENA_CHUNK: usize = 8 * ARENA_ALIGNMENT;
const ARENA_SHARD: usize = 4 * ARENA_ALIGNMENT;

/// Tracks where the native arena would split writes without allocating its records.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
struct ArenaCursor {
    block: usize,
    remaining: usize,
}

impl ArenaCursor {
    fn allocate(&mut self, size: usize, aligned: bool) {
        let available = if aligned {
            self.remaining & !(ARENA_ALIGNMENT - 1)
        } else {
            self.remaining
        };
        if size <= available {
            self.remaining = available - size;
        } else {
            self.block += 1;
            self.remaining = ARENA_BLOCK.saturating_sub(size);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChunkId {
    owner: usize,
    index: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldWidth {
    Bits32,
    Bits64,
}

impl FieldWidth {
    const fn size(self) -> usize {
        match self {
            Self::Bits32 => 4,
            Self::Bits64 => 8,
        }
    }
}

enum Shard {
    Data(Vec<u8>, ArenaCursor),
    RelativePtr(ChunkId, FieldWidth),
    TotalBlobSize(FieldWidth),
}

impl Shard {
    fn size(&self) -> usize {
        match self {
            Self::Data(bytes, _) => bytes.len(),
            Self::RelativePtr(_, width) | Self::TotalBlobSize(width) => width.size(),
        }
    }
}

pub struct ChunkBuilder {
    content_size: usize,
    alignment: usize,
    prefix: Option<Shard>,
    shards: Vec<Shard>,
}

impl Default for ChunkBuilder {
    fn default() -> Self {
        Self {
            content_size: 0,
            alignment: 1,
            prefix: None,
            shards: Vec::new(),
        }
    }
}

impl ChunkBuilder {
    pub fn alignment(&self) -> usize {
        self.alignment
    }

    pub fn content_size(&self) -> usize {
        self.content_size
    }

    pub fn prefix_size(&self) -> usize {
        self.prefix.as_ref().map_or(0, Shard::size)
    }

    fn positioned_shards(&self, content_offset: usize) -> impl Iterator<Item = (usize, &Shard)> {
        let prefix_offset = content_offset - self.prefix_size();
        self.prefix
            .iter()
            .chain(&self.shards)
            .scan(prefix_offset, |offset, shard| {
                let position = *offset;
                *offset += shard.size();
                Some((position, shard))
            })
    }
}

pub struct ChunkEditor<'a> {
    chunk: &'a mut ChunkBuilder,
    arena: &'a mut ArenaCursor,
}

impl ChunkEditor<'_> {
    pub fn set_alignment_to_at_least(&mut self, alignment: usize) {
        assert!(alignment.is_power_of_two());
        self.chunk.alignment = self.chunk.alignment.max(alignment);
    }

    pub fn write_padding_to_align_to(&mut self, alignment: usize) {
        self.set_alignment_to_at_least(alignment);
        let aligned = self
            .chunk
            .content_size
            .checked_next_multiple_of(alignment)
            .expect("chunk size fits");
        while self.chunk.content_size < aligned {
            self.write_data(&[0]);
        }
    }

    pub fn write_data(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let end = self
            .chunk
            .content_size
            .checked_add(bytes.len())
            .expect("chunk size fits");
        if let Some(Shard::Data(previous, end)) = self.chunk.shards.last_mut()
            && *end == *self.arena
            && bytes.len() <= self.arena.remaining
        {
            self.arena.allocate(bytes.len(), false);
            previous.extend_from_slice(bytes);
            *end = *self.arena;
        } else {
            let shard = self.data_shard(bytes);
            self.chunk.shards.push(shard);
        }
        self.chunk.content_size = end;
    }

    pub fn write_relative_ptr(&mut self, target: Option<ChunkId>, width: FieldWidth) {
        self.write_padding_to_align_to(width.size());
        match target {
            Some(target) => self.append_shard(Shard::RelativePtr(target, width)),
            None => self.write_data(&[0; 8][..width.size()]),
        }
    }

    pub fn write_total_blob_size(&mut self, width: FieldWidth) {
        self.append_shard(Shard::TotalBlobSize(width));
    }

    pub fn add_prefix_data(&mut self, bytes: &[u8]) {
        assert!(self.chunk.prefix.is_none());
        self.set_alignment_to_at_least(bytes.len());
        self.chunk.prefix = Some(self.data_shard(bytes));
    }

    pub fn add_prefix_relative_ptr(&mut self, target: ChunkId, width: FieldWidth) {
        assert!(self.chunk.prefix.is_none());
        self.set_alignment_to_at_least(width.size());
        self.arena.allocate(ARENA_SHARD, true);
        self.chunk.prefix = Some(Shard::RelativePtr(target, width));
    }

    fn data_shard(&mut self, bytes: &[u8]) -> Shard {
        self.arena.allocate(ARENA_SHARD, true);
        self.arena.allocate(bytes.len(), false);
        Shard::Data(bytes.to_vec(), *self.arena)
    }

    fn append_shard(&mut self, shard: Shard) {
        self.chunk.content_size = self
            .chunk
            .content_size
            .checked_add(shard.size())
            .expect("chunk size fits");
        self.arena.allocate(ARENA_SHARD, true);
        self.chunk.shards.push(shard);
    }
}

#[derive(Default)]
struct ChunkEntry {
    contents: ChunkBuilder,
    linked: bool,
    next: Option<ChunkId>,
}

pub struct BlobBuilder {
    owner: usize,
    entries: Vec<ChunkEntry>,
    first: Option<ChunkId>,
    last: Option<ChunkId>,
    arena: ArenaCursor,
}

impl Default for BlobBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl BlobBuilder {
    pub fn new() -> Self {
        static NEXT_OWNER: AtomicUsize = AtomicUsize::new(1);
        let owner = NEXT_OWNER
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("blob builder identities exhausted");
        Self {
            owner,
            entries: Vec::new(),
            first: None,
            last: None,
            arena: ArenaCursor::default(),
        }
    }

    pub fn create_unparented_chunk(&mut self) -> ChunkId {
        self.arena.allocate(ARENA_CHUNK, true);
        let id = ChunkId {
            owner: self.owner,
            index: self.entries.len(),
        };
        self.entries.push(ChunkEntry::default());
        id
    }

    pub fn append_chunk(&mut self, id: ChunkId) {
        assert!(!self.entry(id).linked);
        self.entries[id.index].linked = true;
        if let Some(last) = self.last {
            self.entries[last.index].next = Some(id);
        } else {
            self.first = Some(id);
        }
        self.last = Some(id);
    }

    pub fn add_chunk(&mut self) -> ChunkId {
        let id = self.create_unparented_chunk();
        self.append_chunk(id);
        id
    }

    pub fn add_chunk_after(&mut self, existing: ChunkId) -> ChunkId {
        assert!(self.entry(existing).linked);
        let id = self.create_unparented_chunk();
        self.entries[id.index].linked = true;
        self.entries[id.index].next = self.entries[existing.index].next.replace(id);
        if self.last == Some(existing) {
            self.last = Some(id);
        }
        id
    }

    pub fn chunk(&self, id: ChunkId) -> &ChunkBuilder {
        &self.entry(id).contents
    }

    pub fn chunk_mut(&mut self, id: ChunkId) -> ChunkEditor<'_> {
        assert_eq!(id.owner, self.owner);
        ChunkEditor {
            chunk: &mut self.entries[id.index].contents,
            arena: &mut self.arena,
        }
    }

    /// Move the source's prefix and aligned contents into the destination.
    pub fn add_contents_of(&mut self, destination: ChunkId, source: ChunkId) {
        assert_eq!(destination.owner, self.owner);
        assert_eq!(source.owner, self.owner);
        let [destination, source] = self
            .entries
            .get_disjoint_mut([destination.index, source.index])
            .expect("different chunks in this blob");
        let destination = &mut destination.contents;
        let source = &mut source.contents;
        if source.prefix.is_some() {
            assert!(destination.prefix.is_none() && destination.shards.is_empty());
        }
        let aligned = destination
            .content_size
            .checked_next_multiple_of(source.alignment)
            .expect("chunk size fits");
        let total = aligned
            .checked_add(source.content_size)
            .expect("chunk size fits");

        let mut transferred = mem::take(source);
        if let Some(prefix) = transferred.prefix.take() {
            destination.prefix = Some(prefix);
        }
        ChunkEditor {
            chunk: &mut *destination,
            arena: &mut self.arena,
        }
        .write_padding_to_align_to(transferred.alignment);
        destination.shards.append(&mut transferred.shards);
        destination.content_size = total;
    }

    fn entry(&self, id: ChunkId) -> &ChunkEntry {
        assert_eq!(id.owner, self.owner);
        &self.entries[id.index]
    }

    fn linked_chunks(&self) -> impl Iterator<Item = (ChunkId, &ChunkBuilder)> {
        iter::successors(self.first, |&id| self.entry(id).next).map(|id| (id, self.chunk(id)))
    }

    fn layout(&self) -> Option<(usize, Vec<Option<usize>>)> {
        let mut offsets = vec![None; self.entries.len()];
        let mut end = 0usize;
        for (id, chunk) in self.linked_chunks() {
            // The prefix can use the space that would otherwise be alignment padding.
            let offset = end
                .checked_add(chunk.prefix_size())?
                .checked_next_multiple_of(chunk.alignment)?;
            offsets[id.index] = Some(offset);
            end = offset.checked_add(chunk.content_size)?;
        }
        for (_, chunk) in self.linked_chunks() {
            for shard in chunk.prefix.iter().chain(&chunk.shards) {
                match shard {
                    Shard::RelativePtr(target, _) => {
                        if target.owner != self.owner
                            || offsets.get(target.index).copied().flatten().is_none()
                        {
                            return None;
                        }
                    }
                    Shard::TotalBlobSize(FieldWidth::Bits32) if u32::try_from(end).is_err() => {
                        return None;
                    }
                    _ => {}
                }
            }
        }
        Some((end, offsets))
    }

    pub fn write_to(&self, stream: &mut dyn Stream) -> SlangResult {
        let Some((total, offsets)) = self.layout() else {
            return FAIL;
        };
        self.emit(stream, total, &offsets);
        OK
    }

    fn emit(&self, stream: &mut dyn Stream, total: usize, offsets: &[Option<usize>]) {
        // The native builder ignores Stream::write results and continues emitting.
        let mut output_end = 0;
        for (id, chunk) in self.linked_chunks() {
            let start = offsets[id.index].unwrap();
            for _ in output_end..start - chunk.prefix_size() {
                let _ = stream.write(&[0]);
            }
            for (at, shard) in chunk.positioned_shards(start) {
                match shard {
                    Shard::Data(bytes, _) => {
                        let _ = stream.write(bytes);
                    }
                    Shard::RelativePtr(target, width) => {
                        let displacement =
                            offsets[target.index].unwrap().wrapping_sub(at) as isize as i64;
                        match width {
                            FieldWidth::Bits32 => {
                                let _ = stream.write(&(displacement as i32).to_ne_bytes());
                            }
                            FieldWidth::Bits64 => {
                                let _ = stream.write(&displacement.to_ne_bytes());
                            }
                        }
                    }
                    Shard::TotalBlobSize(width) => match width {
                        FieldWidth::Bits32 => {
                            let _ = stream.write(&(total as u32).to_ne_bytes());
                        }
                        FieldWidth::Bits64 => {
                            let _ = stream.write(&(total as u64).to_ne_bytes());
                        }
                    },
                }
            }
            output_end = start + chunk.content_size;
        }
        debug_assert_eq!(output_end, total);
    }

    pub fn write_to_blob(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let (total, offsets) = self.layout().ok_or(FAIL)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(total).map_err(|_| FAIL)?;
        let mut stream = OwnedMemoryStream::new(FileAccess::Write);
        stream.swap_contents(&mut bytes);
        self.emit(&mut stream, total, &offsets);
        debug_assert_eq!(stream.contents().len(), total);
        stream.swap_contents(&mut bytes);
        Ok(ListBlob::move_create(&mut bytes))
    }
}
