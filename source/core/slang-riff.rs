// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-riff.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    borrow::Cow,
    ops::{Deref, DerefMut},
};

use crate::{
    blob::{ListBlob, SlangBlob},
    castable::ComPtr,
    include_system::{FAIL, OK, SlangResult},
    stream::{FileAccess, OwnedMemoryStream, Stream},
};

const CHUNK_HEADER: usize = 8;
const LIST_HEADER: usize = 12;
const CHUNK_ALIGNMENT: usize = 8;
const ARENA_BLOCK: usize = 4096;
const ARENA_ALIGN: usize = size_of::<usize>();
// The native builders allocate a linked-list entry, a kind/type pair, a parent
// and arena pointer, a cached size, and the head and tail of their own list.
const ARENA_NODE: usize = 2 * size_of::<u32>() + 6 * ARENA_ALIGN;
// A native shard holds its next link, payload pointer, and payload size.
const ARENA_SHARD: usize = 3 * ARENA_ALIGN;
const ROOT_TAG: FourCC = FourCC::from_bytes(*b"RIFF");
const LIST_TAG: FourCC = FourCC::from_bytes(*b"LIST");

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct FourCC(u32);

impl FourCC {
    pub const fn from_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_ne_bytes(bytes))
    }

    pub const fn from_raw(value: u32) -> Self {
        Self(value)
    }

    pub const fn bytes(self) -> [u8; 4] {
        self.0.to_ne_bytes()
    }

    pub const fn raw(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Data,
    List,
    Root,
}

fn align(size: usize) -> Option<usize> {
    size.checked_add(CHUNK_ALIGNMENT - 1)
        .map(|size| size & !(CHUNK_ALIGNMENT - 1))
}

fn fourcc(bytes: &[u8]) -> FourCC {
    FourCC::from_bytes(bytes.try_into().expect("four-byte tag"))
}

#[derive(Clone, Copy, Debug)]
pub struct Chunk<'a>(&'a [u8]);

impl<'a> Chunk<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, SlangResult> {
        let header = bytes.get(..CHUNK_HEADER).ok_or(FAIL)?;
        let size = u32::from_ne_bytes(header[4..8].try_into().unwrap());
        let end = size.checked_add(CHUNK_HEADER as u32).ok_or(FAIL)?;
        let bytes = bytes.get(..end as usize).ok_or(FAIL)?;
        let chunk = Self(bytes);
        if chunk.kind() != Kind::Data && bytes.len() < LIST_HEADER {
            return Err(FAIL);
        }
        Ok(chunk)
    }

    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    pub fn tag(self) -> FourCC {
        fourcc(&self.0[..4])
    }

    pub fn total_size(self) -> u32 {
        self.0.len() as u32
    }

    pub fn kind(self) -> Kind {
        match self.tag() {
            ROOT_TAG => Kind::Root,
            LIST_TAG => Kind::List,
            _ => Kind::Data,
        }
    }

    pub fn type_code(self) -> FourCC {
        if self.kind() == Kind::Data {
            self.tag()
        } else {
            fourcc(&self.0[CHUNK_HEADER..LIST_HEADER])
        }
    }

    pub fn as_data(self) -> Option<DataChunk<'a>> {
        (self.kind() == Kind::Data).then_some(DataChunk(self))
    }

    pub fn as_list(self) -> Option<ListChunk<'a>> {
        (self.kind() != Kind::Data).then_some(ListChunk(self))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DataChunk<'a>(Chunk<'a>);

impl<'a> DataChunk<'a> {
    pub fn chunk(self) -> Chunk<'a> {
        self.0
    }

    pub fn payload(self) -> &'a [u8] {
        &self.0.bytes()[CHUNK_HEADER..]
    }

    pub fn write_payload_into(self, output: &mut [u8]) -> SlangResult {
        let Some(bytes) = self.payload().get(..output.len()) else {
            return FAIL;
        };
        output.copy_from_slice(bytes);
        OK
    }

    pub fn read_payload<const N: usize>(self) -> Result<[u8; N], SlangResult> {
        self.payload().get(..N).ok_or(FAIL).map(|bytes| {
            bytes
                .try_into()
                .expect("payload was bounded by its requested length")
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ListChunk<'a>(Chunk<'a>);

impl<'a> ListChunk<'a> {
    pub fn chunk(self) -> Chunk<'a> {
        self.0
    }

    pub fn children(self) -> ChunkList<'a> {
        let bytes = self.0.bytes();
        let remaining = if bytes.len() == LIST_HEADER {
            Ok(&[][..])
        } else {
            bytes
                .get(align(LIST_HEADER).unwrap()..)
                .filter(|tail| tail.len() >= CHUNK_HEADER)
                .ok_or(FAIL)
        };
        ChunkList { remaining }
    }

    pub fn find_data(self, code: FourCC) -> Result<Option<DataChunk<'a>>, SlangResult> {
        for child in self.children() {
            if let Some(data) = child?.as_data()
                && data.chunk().type_code() == code
            {
                return Ok(Some(data));
            }
        }
        Ok(None)
    }

    pub fn find_list(self, code: FourCC) -> Result<Option<ListChunk<'a>>, SlangResult> {
        for child in self.children() {
            if let Some(list) = child?.as_list()
                && list.chunk().type_code() == code
            {
                return Ok(Some(list));
            }
        }
        Ok(None)
    }

    pub fn find_list_recursive(self, code: FourCC) -> Result<Option<ListChunk<'a>>, SlangResult> {
        if self.chunk().type_code() == code {
            return Ok(Some(self));
        }

        let mut pending = vec![self.children()];
        while let Some(iter) = pending.last_mut() {
            let Some(child) = iter.next() else {
                pending.pop();
                continue;
            };
            if let Some(list) = child?.as_list() {
                if list.chunk().type_code() == code {
                    return Ok(Some(list));
                }
                pending.push(list.children());
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Debug)]
pub struct ChunkList<'a> {
    remaining: Result<&'a [u8], SlangResult>,
}

impl<'a> Iterator for ChunkList<'a> {
    type Item = Result<Chunk<'a>, SlangResult>;

    fn next(&mut self) -> Option<Self::Item> {
        let available = match self.remaining {
            Ok([]) => return None,
            Ok(bytes) => bytes,
            Err(status) => {
                self.remaining = Ok(&[]);
                return Some(Err(status));
            }
        };
        let parsed = Chunk::parse(available);
        self.remaining = Ok(parsed
            .as_ref()
            .ok()
            .and_then(|chunk| align(chunk.total_size() as usize))
            .and_then(|next| available.get(next..))
            .unwrap_or_default());
        Some(parsed)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RootChunk<'a>(ListChunk<'a>);

impl<'a> RootChunk<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Option<Self> {
        let chunk = Chunk::parse(bytes).ok()?;
        (chunk.kind() == Kind::Root).then_some(Self(ListChunk(chunk)))
    }

    pub fn from_blob(blob: &'a ComPtr<SlangBlob>) -> Option<Self> {
        Self::from_bytes(blob.buffer()?)
    }

    pub fn list(self) -> ListChunk<'a> {
        self.0
    }
}

#[derive(Default)]
pub struct MemoryReader<'a> {
    remaining: &'a [u8],
}

impl<'a> MemoryReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    pub fn remaining(&self) -> &'a [u8] {
        self.remaining
    }

    pub fn read(&mut self, output: &mut [u8]) -> SlangResult {
        let Some((next, remaining)) = self.remaining.split_at_checked(output.len()) else {
            return FAIL;
        };
        output.copy_from_slice(next);
        self.remaining = remaining;
        OK
    }

    pub fn skip(&mut self, size: usize) -> SlangResult {
        let Some(remaining) = self.remaining.get(size..) else {
            return FAIL;
        };
        self.remaining = remaining;
        OK
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChunkId(usize);

enum ChunkContents<'a> {
    Data(Vec<Cow<'a, [u8]>>),
    List(Vec<ChunkId>),
}

struct BuildChunk<'a> {
    code: FourCC,
    parent: Option<ChunkId>,
    contents: ChunkContents<'a>,
}

impl BuildChunk<'_> {
    fn kind(&self) -> Kind {
        match self.contents {
            ChunkContents::Data(_) => Kind::Data,
            ChunkContents::List(_) if self.parent.is_none() => Kind::Root,
            ChunkContents::List(_) => Kind::List,
        }
    }
}

#[derive(Default)]
pub struct Builder<'a> {
    chunks: Vec<BuildChunk<'a>>,
    root: Option<ChunkId>,
    last_owned: Option<ChunkId>,
    arena_remaining: usize,
}

impl<'a> Builder<'a> {
    pub fn root(&self) -> Option<ChunkId> {
        self.root
    }

    pub fn set_type(&mut self, chunk: ChunkId, code: FourCC) {
        self.chunks[chunk.0].code = code;
    }

    pub fn type_code(&self, chunk: ChunkId) -> FourCC {
        self.chunks[chunk.0].code
    }

    pub fn kind(&self, chunk: ChunkId) -> Kind {
        self.chunks[chunk.0].kind()
    }

    pub fn parent(&self, chunk: ChunkId) -> Option<ChunkId> {
        self.chunks[chunk.0].parent
    }

    fn add_chunk(
        &mut self,
        parent: Option<ChunkId>,
        code: FourCC,
        contents: ChunkContents<'a>,
    ) -> ChunkId {
        self.last_owned = None;
        self.consume_arena(ARENA_NODE, true);
        let id = ChunkId(self.chunks.len());
        if let Some(parent) = parent {
            let ChunkContents::List(children) = &mut self.chunks[parent.0].contents else {
                panic!("only list chunks can have children");
            };
            children.push(id);
        } else {
            assert!(self.root.is_none());
            self.root = Some(id);
        }
        self.chunks.push(BuildChunk {
            code,
            parent,
            contents,
        });
        id
    }

    pub fn add_root(&mut self, code: FourCC) -> ChunkId {
        self.add_chunk(None, code, ChunkContents::List(Vec::new()))
    }

    pub fn add_list(&mut self, parent: ChunkId, code: FourCC) -> ChunkId {
        self.add_chunk(Some(parent), code, ChunkContents::List(Vec::new()))
    }

    pub fn add_data_chunk(&mut self, parent: ChunkId, code: FourCC) -> ChunkId {
        self.add_chunk(Some(parent), code, ChunkContents::Data(Vec::new()))
    }

    pub fn children(&self, chunk: ChunkId) -> Option<&[ChunkId]> {
        match &self.chunks[chunk.0].contents {
            ChunkContents::List(children) => Some(children),
            ChunkContents::Data(_) => None,
        }
    }

    pub fn shards(&self, chunk: ChunkId) -> Option<&[Cow<'a, [u8]>]> {
        match &self.chunks[chunk.0].contents {
            ChunkContents::List(_) => None,
            ChunkContents::Data(shards) => Some(shards),
        }
    }

    pub fn add_data(&mut self, chunk: ChunkId, bytes: &[u8]) {
        assert!(
            self.kind(chunk) == Kind::Data,
            "only data chunks can hold bytes"
        );
        if bytes.is_empty() {
            return;
        }
        if self.last_owned == Some(chunk) && bytes.len() <= self.arena_remaining {
            self.arena_remaining -= bytes.len();
            let ChunkContents::Data(shards) = &mut self.chunks[chunk.0].contents else {
                unreachable!();
            };
            let Some(Cow::Owned(last)) = shards.last_mut() else {
                unreachable!();
            };
            last.extend_from_slice(bytes);
        } else {
            self.consume_arena(ARENA_SHARD, true);
            self.consume_arena(bytes.len(), false);
            let ChunkContents::Data(shards) = &mut self.chunks[chunk.0].contents else {
                unreachable!();
            };
            shards.push(Cow::Owned(bytes.to_vec()));
        }
        self.last_owned = Some(chunk);
    }

    pub fn add_unowned_data(&mut self, chunk: ChunkId, bytes: &'a [u8]) {
        self.consume_arena(ARENA_SHARD, true);
        let ChunkContents::Data(shards) = &mut self.chunks[chunk.0].contents else {
            panic!("only data chunks can hold bytes");
        };
        shards.push(Cow::Borrowed(bytes));
        self.last_owned = None;
    }

    // Match native shard boundaries without storing Rust data at C++ arena addresses.
    fn consume_arena(&mut self, size: usize, aligned: bool) {
        let remaining = if aligned {
            self.arena_remaining & !(ARENA_ALIGN - 1)
        } else {
            self.arena_remaining
        };
        self.arena_remaining = if size <= remaining {
            remaining - size
        } else {
            ARENA_BLOCK.saturating_sub(size)
        };
    }

    fn checked_sizes(&self) -> Option<Vec<usize>> {
        let mut sizes = vec![0; self.chunks.len()];
        for (index, chunk) in self.chunks.iter().enumerate().rev() {
            let total = match &chunk.contents {
                ChunkContents::Data(shards) => shards
                    .iter()
                    .try_fold(CHUNK_HEADER, |size, shard| size.checked_add(shard.len()))?,
                ChunkContents::List(children) => {
                    children.iter().try_fold(LIST_HEADER, |size, child| {
                        align(size)?.checked_add(sizes[child.0])
                    })?
                }
            };
            if total > u32::MAX as usize {
                return None;
            }
            sizes[index] = total;
        }
        Some(sizes)
    }

    fn emit(&self, stream: &mut dyn Stream, root: ChunkId, sizes: &[usize]) -> SlangResult {
        enum WriteAction {
            Chunk(ChunkId),
            Padding(usize),
        }
        let mut pending = vec![WriteAction::Chunk(root)];
        while let Some(action) = pending.pop() {
            let id = match action {
                WriteAction::Padding(count) => {
                    for _ in 0..count {
                        stream.write(&[0]);
                    }
                    continue;
                }
                WriteAction::Chunk(id) => id,
            };
            let chunk = &self.chunks[id.0];
            let kind = chunk.kind();
            let tag = match kind {
                Kind::Root => ROOT_TAG,
                Kind::List => LIST_TAG,
                Kind::Data => chunk.code,
            };
            let mut header = [0; LIST_HEADER];
            header[..4].copy_from_slice(&tag.bytes());
            let size = (sizes[id.0] - CHUNK_HEADER) as u32;
            header[4..8].copy_from_slice(&size.to_ne_bytes());
            let header_len = if kind == Kind::Data {
                CHUNK_HEADER
            } else {
                header[8..12].copy_from_slice(&chunk.code.bytes());
                LIST_HEADER
            };

            let result = stream.write(&header[..header_len]);
            if result < 0 {
                return result;
            }

            match &chunk.contents {
                ChunkContents::Data(shards) => {
                    for shard in shards {
                        let result = stream.write(shard);
                        if result < 0 {
                            return result;
                        }
                    }
                }
                ChunkContents::List(children) => {
                    let start = pending.len();
                    let mut cursor = LIST_HEADER;
                    for child in children {
                        let aligned = align(cursor).unwrap();
                        let padding = aligned - cursor;
                        if padding > 0 {
                            pending.push(WriteAction::Padding(padding));
                        }
                        pending.push(WriteAction::Chunk(*child));
                        cursor = aligned + sizes[child.0];
                    }
                    pending[start..].reverse();
                }
            }
        }
        OK
    }

    pub fn write_to(&self, stream: &mut dyn Stream) -> SlangResult {
        let Some(root) = self.root else {
            return FAIL;
        };
        let Some(sizes) = self.checked_sizes() else {
            return FAIL;
        };
        // The native builder stops emission on a chunk write error and returns success.
        let _ = self.emit(stream, root, &sizes);
        OK
    }

    pub fn write_to_blob(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let mut stream = OwnedMemoryStream::new(FileAccess::Write);
        let result = self.write_to(&mut stream);
        if result < 0 {
            return Err(result);
        }
        let mut bytes = Vec::new();
        stream.swap_contents(&mut bytes);
        Ok(ListBlob::move_create(&mut bytes))
    }
}

pub struct BuildCursor<'builder, 'data> {
    builder: &'builder mut Builder<'data>,
    current: Option<ChunkId>,
}

impl<'builder, 'data> BuildCursor<'builder, 'data> {
    pub fn new(builder: &'builder mut Builder<'data>) -> Self {
        Self {
            builder,
            current: None,
        }
    }

    pub fn current(&self) -> Option<ChunkId> {
        self.current
    }

    pub fn builder(&self) -> &Builder<'data> {
        self.builder
    }

    pub fn set_current(&mut self, current: Option<ChunkId>) {
        if let Some(id) = current {
            assert!(id.0 < self.builder.chunks.len());
        }
        self.current = current;
    }

    pub fn add_data_chunk(&mut self, code: FourCC) -> ChunkId {
        self.builder
            .add_data_chunk(self.current.expect("data chunk needs a parent"), code)
    }

    pub fn add_list_chunk(&mut self, code: FourCC) -> ChunkId {
        match self.current {
            Some(parent) => self.builder.add_list(parent, code),
            None => self.builder.add_root(code),
        }
    }

    pub fn write_data_chunk(&mut self, code: FourCC, bytes: &[u8]) {
        let chunk = self.add_data_chunk(code);
        self.builder.add_data(chunk, bytes);
    }

    pub fn begin_data(&mut self, code: FourCC) {
        self.current = Some(self.add_data_chunk(code));
    }

    pub fn begin_list(&mut self, code: FourCC) {
        self.current = Some(self.add_list_chunk(code));
    }

    pub fn end(&mut self) {
        self.current = self.builder.parent(self.current.expect("no chunk to end"));
    }

    pub fn add_data(&mut self, bytes: &[u8]) {
        self.builder
            .add_data(self.current.expect("no current data chunk"), bytes);
    }

    pub fn add_unowned_data(&mut self, bytes: &'data [u8]) {
        self.builder
            .add_unowned_data(self.current.expect("no current data chunk"), bytes);
    }

    pub fn scoped_data(&mut self, code: FourCC) -> ScopedChunk<'_, 'builder, 'data> {
        let previous = self.current;
        self.begin_data(code);
        ScopedChunk {
            cursor: self,
            previous,
        }
    }

    pub fn scoped_list(&mut self, code: FourCC) -> ScopedChunk<'_, 'builder, 'data> {
        let previous = self.current;
        self.begin_list(code);
        ScopedChunk {
            cursor: self,
            previous,
        }
    }
}

pub struct ScopedChunk<'cursor, 'builder, 'data> {
    cursor: &'cursor mut BuildCursor<'builder, 'data>,
    previous: Option<ChunkId>,
}

impl<'builder, 'data> Deref for ScopedChunk<'_, 'builder, 'data> {
    type Target = BuildCursor<'builder, 'data>;

    fn deref(&self) -> &Self::Target {
        self.cursor
    }
}

impl<'builder, 'data> DerefMut for ScopedChunk<'_, 'builder, 'data> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.cursor
    }
}

impl Drop for ScopedChunk<'_, '_, '_> {
    fn drop(&mut self) {
        self.cursor.current = self.previous;
    }
}
