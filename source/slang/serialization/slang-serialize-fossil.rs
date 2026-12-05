// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize-fossil.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    any::Any,
    cell::RefCell,
    collections::{HashMap, VecDeque},
    mem,
    rc::Rc,
};

use crate::{
    blob_builder::{
        BlobBuilder, ChunkId,
        FieldWidth::{Bits32, Bits64},
    },
    fossil::{Header, Scalar, ValKind, ValRef},
    serialize::{
        ContentsCallback, FieldKey, ObjectCallback, ObjectRef, ObjectSlot, PointerKind, Result,
        ScopeKind, SerializationContext, SerializationError, SerializationMode, Serializer,
        SerializerImpl,
    },
};

type LayoutId = usize;

#[derive(Clone, Copy, Default)]
struct Field {
    layout: Option<LayoutId>,
    offset: usize,
}

struct Layout {
    kind: ValKind,
    size: usize,
    alignment: usize,
    base: Option<LayoutId>,
    fields: Vec<Field>,
    chunk: Option<ChunkId>,
}

impl Layout {
    fn new(kind: ValKind) -> Self {
        let size = match kind {
            ValKind::Bool | ValKind::Int8 | ValKind::UInt8 => 1,
            ValKind::Int16 | ValKind::UInt16 => 2,
            ValKind::Int32 | ValKind::UInt32 | ValKind::Float32 | ValKind::Ptr => 4,
            ValKind::Int64 | ValKind::UInt64 | ValKind::Float64 => 8,
            _ => 0,
        };
        Self {
            kind,
            size,
            alignment: size.max(1),
            base: None,
            fields: Vec::new(),
            chunk: None,
        }
    }
}

#[derive(Eq, Hash, PartialEq)]
enum LayoutKey {
    Simple(u32),
    Container(u32, Option<Box<Self>>),
    Record(u32, Vec<(usize, Option<Self>)>),
}

#[derive(Clone, Copy)]
struct WriteState {
    layout: LayoutId,
    chunk: Option<ChunkId>,
    elements: usize,
}

impl WriteState {
    fn new(layout: LayoutId, chunk: Option<ChunkId>) -> Self {
        Self {
            layout,
            chunk,
            elements: 0,
        }
    }
}

enum Value<'a> {
    Bytes(&'a [u8], usize),
    Pointer(Option<ChunkId>),
    Contents(Option<ChunkId>),
}

#[derive(Clone, Copy)]
enum Destination {
    Field { record: LayoutId, index: usize },
    Base(LayoutId),
}

type DeferredWrite<'a, C> = Box<dyn FnOnce(&mut SerialWriter<'a, C>) -> Result + 'a>;

struct WrittenObject {
    layout: LayoutId,
    chunk: ChunkId,
    _retained_object: Rc<dyn Any>,
}

pub struct SerialWriter<'a, C> {
    builder: &'a mut BlobBuilder,
    layouts: Vec<Layout>,
    simple_layouts: [Option<LayoutId>; 19],
    layouts_by_shape: HashMap<LayoutKey, ChunkId>,
    strings: HashMap<Vec<u8>, ChunkId>,
    objects: HashMap<usize, WrittenObject>,
    deferred: VecDeque<DeferredWrite<'a, C>>,
    variants: Vec<(LayoutId, ChunkId)>,
    stack: Vec<WriteState>,
    state: WriteState,
}

impl<'a, C> SerialWriter<'a, C> {
    pub fn new(builder: &'a mut BlobBuilder) -> Self {
        let header = builder.add_chunk();
        Self::in_chunk(builder, header)
    }

    pub fn in_chunk(builder: &'a mut BlobBuilder, header: ChunkId) -> Self {
        let root = builder.add_chunk_after(header);
        let mut chunk = builder.chunk_mut(header);
        chunk.write_data(&Header::MAGIC);
        chunk.write_total_blob_size(Bits64);
        chunk.write_data(&0u32.to_ne_bytes());
        chunk.write_relative_ptr(Some(root), Bits32);

        let mut writer = Self {
            builder,
            layouts: vec![Layout::new(ValKind::Ptr)],
            simple_layouts: [None; 19],
            layouts_by_shape: HashMap::new(),
            strings: HashMap::new(),
            objects: HashMap::new(),
            deferred: VecDeque::new(),
            variants: Vec::new(),
            stack: Vec::new(),
            state: WriteState::new(0, Some(root)),
        };
        // A root variant wraps the application value and records its layout as a prefix.
        let layout = writer.create_layout(ValKind::VariantObj);
        writer.layouts[0].base = Some(layout);
        writer.push(layout);
        writer
    }

    pub fn finish(mut self) -> Result {
        self.pop_variant()?;
        while let Some(work) = self.deferred.pop_front() {
            work(&mut self)?;
        }
        for (layout, value) in mem::take(&mut self.variants) {
            let layout = self.emit_layout(layout)?;
            self.builder
                .chunk_mut(value)
                .add_prefix_relative_ptr(layout, Bits32);
        }
        Ok(())
    }

    fn create_layout(&mut self, kind: ValKind) -> LayoutId {
        let slot = kind as usize;
        if let Some(layout) = self.simple_layouts[slot] {
            return layout;
        }
        let id = self.layouts.len();
        self.layouts.push(Layout::new(kind));
        if slot <= ValKind::StringObj as usize {
            self.simple_layouts[slot] = Some(id);
        }
        id
    }

    fn kind(&self) -> ValKind {
        self.layouts[self.state.layout].kind
    }

    fn push(&mut self, layout: LayoutId) {
        self.stack
            .push(mem::replace(&mut self.state, WriteState::new(layout, None)));
    }

    fn pop(&mut self) -> WriteState {
        mem::replace(
            &mut self.state,
            self.stack.pop().expect("outer fossil scope"),
        )
    }

    fn destination(&mut self) -> Destination {
        let layout = self.state.layout;
        if matches!(self.kind(), ValKind::Struct | ValKind::Tuple) {
            let index = self.state.elements;
            if self.layouts[layout].fields.len() == index {
                self.layouts[layout].fields.push(Field::default());
            }
            Destination::Field {
                record: layout,
                index,
            }
        } else {
            Destination::Base(layout)
        }
    }

    fn layout_slot(&mut self, destination: Destination) -> &mut Option<LayoutId> {
        match destination {
            Destination::Field { record, index } => &mut self.layouts[record].fields[index].layout,
            Destination::Base(layout) => &mut self.layouts[layout].base,
        }
    }

    fn reserve(&mut self, kind: ValKind) -> Result<LayoutId> {
        let destination = self.destination();
        self.ensure_layout(destination, kind)
    }

    fn ensure_layout(&mut self, destination: Destination, kind: ValKind) -> Result<LayoutId> {
        let existing = *self.layout_slot(destination);
        if let Some(layout) = existing {
            if self.layouts[layout].kind != kind {
                return Err(SerializationError::TypeMismatch);
            }
        } else {
            let layout = self.create_layout(kind);
            *self.layout_slot(destination) = Some(layout);
        }
        if kind == ValKind::VariantObj {
            return Ok(self.create_layout(kind));
        }
        Ok(self.layout_slot(destination).unwrap())
    }

    fn merge_layout(&mut self, destination: Destination, source: LayoutId) -> Result {
        if let Some(existing) = *self.layout_slot(destination) {
            if source == existing {
                return Ok(());
            }
            let kind = self.layouts[source].kind;
            if self.layouts[existing].kind != kind {
                return Err(SerializationError::TypeMismatch);
            }
            match kind {
                ValKind::ArrayObj
                | ValKind::DictionaryObj
                | ValKind::OptionalObj
                | ValKind::Ptr => {
                    if let Some(base) = self.layouts[source].base {
                        self.merge_layout(Destination::Base(existing), base)?;
                    }
                }
                ValKind::StringObj | ValKind::VariantObj => {}
                _ => return Err(SerializationError::TypeMismatch),
            }
        } else {
            *self.layout_slot(destination) = Some(source);
        }
        Ok(())
    }

    fn ensure_chunk(&mut self) -> ChunkId {
        *self
            .state
            .chunk
            .get_or_insert_with(|| self.builder.create_unparented_chunk())
    }

    fn write_raw(&mut self, value: Value<'_>) {
        match value {
            Value::Bytes(bytes, alignment) if !bytes.is_empty() => {
                let target = self.ensure_chunk();
                let mut chunk = self.builder.chunk_mut(target);
                chunk.write_padding_to_align_to(alignment);
                chunk.write_data(bytes);
            }
            Value::Pointer(pointer) => {
                let target = self.ensure_chunk();
                self.builder
                    .chunk_mut(target)
                    .write_relative_ptr(pointer, Bits32);
            }
            Value::Contents(Some(value)) => match self.state.chunk {
                Some(target) => self.builder.add_contents_of(target, value),
                None => self.state.chunk = Some(value),
            },
            _ => {}
        }
    }

    fn commit(&mut self, value: Value<'_>) -> Result {
        let index = self.state.elements;
        match self.kind() {
            ValKind::Struct | ValKind::Tuple => {
                let offset = if index == 0 {
                    0
                } else {
                    let alignment = match &value {
                        Value::Bytes(_, alignment) => *alignment,
                        Value::Pointer(_) => 4,
                        Value::Contents(chunk) => {
                            chunk.map_or(1, |chunk| self.builder.chunk(chunk).alignment())
                        }
                    };
                    let target = self.ensure_chunk();
                    self.builder
                        .chunk_mut(target)
                        .write_padding_to_align_to(alignment);
                    self.builder.chunk(target).content_size()
                };
                self.layouts[self.state.layout].fields[index].offset = offset;
            }
            ValKind::OptionalObj | ValKind::Ptr if index > 0 => {
                return Err(SerializationError::TypeMismatch);
            }
            _ => {}
        }
        self.state.elements += 1;
        self.write_raw(value);
        Ok(())
    }

    fn write_scalar(&mut self, kind: ValKind, bytes: &[u8]) -> Result {
        let layout = self.reserve(kind)?;
        debug_assert_eq!(self.layouts[layout].size, bytes.len());
        self.commit(Value::Bytes(bytes, self.layouts[layout].alignment))
    }

    fn inline(&mut self, kind: ValKind) -> Result {
        let layout = self.reserve(kind)?;
        self.push(layout);
        Ok(())
    }

    fn indirect(&mut self, kind: ValKind) -> Result {
        let pointer = self.reserve(ValKind::Ptr)?;
        let layout = self.ensure_layout(Destination::Base(pointer), kind)?;
        self.push(layout);
        Ok(())
    }

    fn uses_indirection(&self) -> bool {
        !matches!(self.kind(), ValKind::OptionalObj | ValKind::Ptr)
    }

    fn push_potentially_indirect(&mut self, kind: ValKind) -> Result {
        if self.uses_indirection() {
            self.indirect(kind)
        } else {
            self.inline(kind)
        }
    }

    fn write_indirect(&mut self, chunk: Option<ChunkId>) -> Result {
        if let Some(chunk) = chunk {
            self.builder.append_chunk(chunk);
        }
        self.commit(Value::Pointer(chunk))
    }

    fn pop_inline(&mut self) -> Result {
        let inner = self.pop();
        if let Some(chunk) = inner.chunk {
            let size = self.builder.chunk(chunk).content_size();
            let layout = &mut self.layouts[inner.layout];
            if layout.size != 0 && layout.size != size {
                return Err(SerializationError::TypeMismatch);
            }
            layout.size = size;
        }
        self.commit(Value::Contents(inner.chunk))
    }

    fn pop_potentially_indirect(&mut self) -> Result<Option<ChunkId>> {
        let inner = self.pop();
        if self.uses_indirection() {
            self.write_indirect(inner.chunk)?;
            Ok(inner.chunk)
        } else {
            self.commit(Value::Contents(inner.chunk))?;
            Ok(self.state.chunk)
        }
    }

    fn pop_variant(&mut self) -> Result {
        let layout = self.layouts[self.state.layout]
            .base
            .ok_or(SerializationError::TypeMismatch)?;
        let chunk = self
            .pop_potentially_indirect()?
            .ok_or(SerializationError::TypeMismatch)?;
        self.variants.push((layout, chunk));
        Ok(())
    }

    fn layout_key(&self, id: LayoutId, visiting: &mut Vec<LayoutId>) -> Result<LayoutKey> {
        if visiting.contains(&id) {
            return Err(SerializationError::Circularity);
        }
        visiting.push(id);
        let layout = &self.layouts[id];
        let kind = layout.kind as u32;
        let key = match layout.kind {
            ValKind::Ptr | ValKind::OptionalObj | ValKind::ArrayObj | ValKind::DictionaryObj => {
                let base = layout
                    .base
                    .map(|id| self.layout_key(id, visiting).map(Box::new))
                    .transpose()?;
                LayoutKey::Container(kind, base)
            }
            ValKind::Tuple | ValKind::Struct => {
                let fields = layout
                    .fields
                    .iter()
                    .map(|field| {
                        let key = field
                            .layout
                            .map(|id| self.layout_key(id, visiting))
                            .transpose()?;
                        Ok((field.offset, key))
                    })
                    .collect::<Result<Vec<_>>>()?;
                LayoutKey::Record(kind, fields)
            }
            _ => LayoutKey::Simple(kind),
        };
        visiting.pop();
        Ok(key)
    }

    fn emit_layout(&mut self, id: LayoutId) -> Result<ChunkId> {
        if let Some(chunk) = self.layouts[id].chunk {
            return Ok(chunk);
        }
        let key = self.layout_key(id, &mut Vec::new())?;
        if let Some(&chunk) = self.layouts_by_shape.get(&key) {
            self.layouts[id].chunk = Some(chunk);
            return Ok(chunk);
        }
        let chunk = self.builder.add_chunk();
        self.layouts[id].chunk = Some(chunk);
        self.layouts_by_shape.insert(key, chunk);
        let kind = self.layouts[id].kind;
        self.builder
            .chunk_mut(chunk)
            .write_data(&(kind as u32).to_ne_bytes());
        match kind {
            ValKind::Ptr | ValKind::OptionalObj | ValKind::ArrayObj | ValKind::DictionaryObj => {
                let base = self.layouts[id].base;
                let target = base.map(|id| self.emit_layout(id)).transpose()?;
                self.builder
                    .chunk_mut(chunk)
                    .write_relative_ptr(target, Bits32);
                if matches!(kind, ValKind::ArrayObj | ValKind::DictionaryObj) {
                    let stride = if let Some(base) = base {
                        let layout = &self.layouts[base];
                        let stride = layout
                            .size
                            .checked_next_multiple_of(layout.alignment)
                            .ok_or(SerializationError::SizeOverflow)?;
                        if stride == 0 {
                            return Err(SerializationError::TypeMismatch);
                        }
                        stride
                    } else {
                        0
                    };
                    self.builder
                        .chunk_mut(chunk)
                        .write_data(&narrow(stride)?.to_ne_bytes());
                }
            }
            ValKind::Struct | ValKind::Tuple => {
                let count = self.layouts[id].fields.len();
                self.builder
                    .chunk_mut(chunk)
                    .write_data(&narrow(count)?.to_ne_bytes());
                for index in 0..count {
                    let field = self.layouts[id].fields[index];
                    let target = field.layout.map(|id| self.emit_layout(id)).transpose()?;
                    let mut output = self.builder.chunk_mut(chunk);
                    output.write_relative_ptr(target, Bits32);
                    output.write_data(&narrow(field.offset)?.to_ne_bytes());
                }
            }
            _ => {}
        }
        Ok(chunk)
    }
}

fn narrow(value: usize) -> Result<u32> {
    u32::try_from(value).map_err(|_| SerializationError::SizeOverflow)
}

impl<'a, C: 'a> SerializerImpl<C> for SerialWriter<'a, C> {
    type Scope = (ScopeKind, usize);

    fn mode(&self) -> SerializationMode {
        SerializationMode::Write
    }

    fn scalar(&mut self, scalar: &mut Scalar) -> Result {
        match *scalar {
            Scalar::Bool(value) => self.write_scalar(ValKind::Bool, &[u8::from(value)]),
            Scalar::Int8(value) => self.write_scalar(ValKind::Int8, &value.to_ne_bytes()),
            Scalar::Int16(value) => self.write_scalar(ValKind::Int16, &value.to_ne_bytes()),
            Scalar::Int32(value) => self.write_scalar(ValKind::Int32, &value.to_ne_bytes()),
            Scalar::Int64(value) => self.write_scalar(ValKind::Int64, &value.to_ne_bytes()),
            Scalar::UInt8(value) => self.write_scalar(ValKind::UInt8, &value.to_ne_bytes()),
            Scalar::UInt16(value) => self.write_scalar(ValKind::UInt16, &value.to_ne_bytes()),
            Scalar::UInt32(value) => self.write_scalar(ValKind::UInt32, &value.to_ne_bytes()),
            Scalar::UInt64(value) => self.write_scalar(ValKind::UInt64, &value.to_ne_bytes()),
            Scalar::Float32(value) => self.write_scalar(ValKind::Float32, &value.to_ne_bytes()),
            Scalar::Float64(value) => self.write_scalar(ValKind::Float64, &value.to_ne_bytes()),
        }
    }

    fn string(&mut self, value: &mut Vec<u8>) -> Result {
        if self.uses_indirection() {
            let previous = self.strings.get(value).copied();
            if previous.is_some() || value.is_empty() {
                let pointer = self.reserve(ValKind::Ptr)?;
                self.ensure_layout(Destination::Base(pointer), ValKind::StringObj)?;
                return self.commit(Value::Pointer(previous));
            }
        }
        let size = narrow(value.len())?;
        self.push_potentially_indirect(ValKind::StringObj)?;
        let mut terminated = value.clone();
        terminated.push(0);
        self.write_raw(Value::Bytes(&terminated, 1));
        let chunk = self
            .pop_potentially_indirect()?
            .ok_or(SerializationError::TypeMismatch)?;
        self.builder
            .chunk_mut(chunk)
            .add_prefix_data(&size.to_ne_bytes());
        self.strings.entry(value.clone()).or_insert(chunk);
        Ok(())
    }

    fn begin_scope(&mut self, kind: ScopeKind) -> Result<Self::Scope> {
        let depth = self.stack.len();
        match kind {
            ScopeKind::Array => self.push_potentially_indirect(ValKind::ArrayObj)?,
            ScopeKind::Dictionary => self.push_potentially_indirect(ValKind::DictionaryObj)?,
            ScopeKind::Optional => self.indirect(ValKind::OptionalObj)?,
            ScopeKind::Struct => self.inline(ValKind::Struct)?,
            ScopeKind::Tuple => self.inline(ValKind::Tuple)?,
            ScopeKind::Variant => {
                self.push_potentially_indirect(ValKind::VariantObj)?;
                self.inline(ValKind::Struct)?;
            }
        }
        Ok((kind, depth))
    }

    fn end_scope(&mut self, (kind, depth): Self::Scope, completed: bool) -> Result {
        if !completed {
            while self.stack.len() > depth {
                self.pop();
            }
            return Ok(());
        }
        match kind {
            ScopeKind::Array | ScopeKind::Dictionary => {
                let count = narrow(self.state.elements)?;
                if let Some(chunk) = self.pop_potentially_indirect()? {
                    self.builder
                        .chunk_mut(chunk)
                        .add_prefix_data(&count.to_ne_bytes());
                }
                Ok(())
            }
            ScopeKind::Optional => {
                let scope = self.pop();
                self.write_indirect(scope.chunk)
            }
            ScopeKind::Tuple | ScopeKind::Struct => self.pop_inline(),
            ScopeKind::Variant => {
                self.pop_inline()?;
                self.pop_variant()
            }
        }
    }

    fn has_elements(&self) -> bool {
        false
    }

    fn field_key(&mut self, _key: FieldKey<'_>) -> Result {
        Ok(())
    }

    fn object<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        _kind: PointerKind,
        object: &mut Option<ObjectRef<T>>,
        callback: ObjectCallback<Self, C, T>,
    ) -> Result {
        let Some(object) = object.clone() else {
            return self.write_scalar(ValKind::Ptr, &0i32.to_ne_bytes());
        };
        let key = object.identity();
        if let Some(&WrittenObject { layout, chunk, .. }) = self.objects.get(&key) {
            let destination = self.destination();
            self.merge_layout(destination, layout)?;
            return self.commit(Value::Pointer(Some(chunk)));
        }
        let layout = self.reserve(ValKind::Ptr)?;
        let chunk = self.builder.add_chunk();
        let retained = object.erase();
        let object = ObjectSlot::new(Some(object));
        self.objects.insert(
            key,
            WrittenObject {
                layout,
                chunk,
                _retained_object: retained,
            },
        );
        let context = context.clone();
        self.deferred.push_back(Box::new(move |writer| {
            writer.state = WriteState::new(layout, Some(chunk));
            callback(&mut Serializer::new(writer, &context), &object)
        }));
        self.commit(Value::Pointer(Some(chunk)))
    }

    fn defer_object_contents<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        object: ObjectRef<T>,
        callback: ContentsCallback<Self, C, T>,
    ) -> Result {
        callback(&mut Serializer::new(self, context), &object)
    }
}

#[derive(Clone, Copy)]
enum ReadCursor<'a> {
    Object(Option<ValRef<'a>>),
    PseudoPtr(Option<ValRef<'a>>),
    Record {
        value: ValRef<'a>,
        next: usize,
        count: usize,
    },
    Container {
        value: ValRef<'a>,
        next: usize,
        count: usize,
    },
}

impl<'a> ReadCursor<'a> {
    fn has_elements(self) -> bool {
        match self {
            Self::Object(value) | Self::PseudoPtr(value) => value.is_some(),
            Self::Record { next, count, .. } | Self::Container { next, count, .. } => next < count,
        }
    }

    fn read(&mut self) -> Result<ValRef<'a>> {
        if !self.has_elements() {
            return Err(SerializationError::UnexpectedEnd);
        }
        match self {
            Self::Object(value) | Self::PseudoPtr(value) => Ok(value.take().unwrap()),
            Self::Record { value, next, .. } => {
                let field = value.field(*next)?;
                *next += 1;
                Ok(field)
            }
            Self::Container { value, next, .. } => {
                let element = value.element(*next)?;
                *next += 1;
                Ok(element)
            }
        }
    }
}

struct ResurrectedObject {
    slot: Rc<dyn Any>,
    in_progress: bool,
}

type DeferredRead<'a, C> = Box<dyn FnOnce(&mut SerialReader<'a, C>) -> Result + 'a>;

struct ReaderState<'a, C> {
    objects: HashMap<usize, ResurrectedObject>,
    deferred: Vec<(ReadCursor<'a>, DeferredRead<'a, C>)>,
    active: usize,
    failure: Option<SerializationError>,
}

pub struct ReadContext<'a, C>(Rc<RefCell<ReaderState<'a, C>>>);

impl<C> Default for ReadContext<'_, C> {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(ReaderState {
            objects: HashMap::new(),
            deferred: Vec::new(),
            active: 0,
            failure: None,
        })))
    }
}

impl<C> Clone for ReadContext<'_, C> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InitialState {
    #[default]
    Root,
    PseudoPtr,
}

pub struct ReadScope<'a>(ReadCursor<'a>);

pub struct SerialReader<'a, C> {
    context: ReadContext<'a, C>,
    cursor: ReadCursor<'a>,
    active: bool,
}

impl<'a, C> SerialReader<'a, C> {
    pub fn new(context: &ReadContext<'a, C>, value: ValRef<'a>, state: InitialState) -> Self {
        context.0.borrow_mut().active += 1;
        let cursor = match state {
            InitialState::Root => ReadCursor::Object(Some(value)),
            InitialState::PseudoPtr => ReadCursor::PseudoPtr(Some(value)),
        };
        Self {
            context: context.clone(),
            cursor,
            active: true,
        }
    }

    pub fn read_value(&mut self) -> Result<ValRef<'a>> {
        self.check_session()?;
        self.cursor.read()
    }

    fn check_session(&self) -> Result {
        self.context.0.borrow().failure.map_or(Ok(()), Err)
    }

    fn fail(&self, error: SerializationError) -> SerializationError {
        let (failure, abandoned) = {
            let mut context = self.context.0.borrow_mut();
            let failure = *context.failure.get_or_insert(error);
            (failure, mem::take(&mut context.deferred))
        };
        drop(abandoned);
        failure
    }

    pub fn flush(&mut self) -> Result {
        self.check_session()?;
        loop {
            let work = self.context.0.borrow_mut().deferred.pop();
            let Some((cursor, work)) = work else {
                return Ok(());
            };
            self.cursor = cursor;
            work(self).map_err(|error| self.fail(error))?;
        }
    }

    /// The outermost reader drains deferred object members before releasing its session.
    pub fn finish(mut self) -> Result {
        self.check_session()?;
        let is_outermost = self.context.0.borrow().active == 1;
        if is_outermost {
            self.flush()?;
        }
        self.context.0.borrow_mut().active -= 1;
        self.active = false;
        Ok(())
    }

    fn potentially_indirect(&mut self) -> Result<Option<ValRef<'a>>> {
        let in_object = matches!(self.cursor, ReadCursor::Object(_));
        let value = self.read_value()?;
        if in_object {
            Ok(Some(value))
        } else {
            Ok(value.ptr_target_ref()?)
        }
    }

    fn record(value: ValRef<'a>) -> Result<ReadCursor<'a>> {
        let count = value.layout().field_count()?;
        Ok(ReadCursor::Record {
            value,
            next: 0,
            count,
        })
    }

    fn container(&mut self, kind: ValKind) -> Result<ReadCursor<'a>> {
        let value = self
            .potentially_indirect()?
            .ok_or(SerializationError::TypeMismatch)?;
        if value.kind()? != kind {
            return Err(SerializationError::TypeMismatch);
        }
        let count = value.element_count()?;
        Ok(ReadCursor::Container {
            value,
            next: 0,
            count,
        })
    }
}

impl<C> Drop for SerialReader<'_, C> {
    fn drop(&mut self) {
        if self.active {
            // A reader dropped without finishing abandons the graph when it is the last reader.
            // Errors from deferred callbacks must be reported through `finish`.
            let (abandoned, objects) = {
                let mut context = self.context.0.borrow_mut();
                context.active -= 1;
                let abandoned = mem::take(&mut context.deferred);
                let objects = if context.active == 0 {
                    context.failure = None;
                    Some(mem::take(&mut context.objects))
                } else {
                    context
                        .failure
                        .get_or_insert(SerializationError::AbandonedRead);
                    None
                };
                (abandoned, objects)
            };
            drop((abandoned, objects));
        }
    }
}

impl<'a, C: 'a> SerializerImpl<C> for SerialReader<'a, C> {
    type Scope = ReadScope<'a>;

    fn mode(&self) -> SerializationMode {
        SerializationMode::Read
    }

    fn scalar(&mut self, value: &mut Scalar) -> Result {
        let scalar = self.read_value()?.scalar()?;
        if mem::discriminant(value) != mem::discriminant(&scalar) {
            return Err(SerializationError::TypeMismatch);
        }
        *value = scalar;
        Ok(())
    }

    fn string(&mut self, value: &mut Vec<u8>) -> Result {
        let field = self
            .potentially_indirect()?
            .ok_or(SerializationError::TypeMismatch)?;
        let bytes = field.string()?;
        value.clear();
        value.extend_from_slice(bytes);
        Ok(())
    }

    fn begin_scope(&mut self, kind: ScopeKind) -> Result<Self::Scope> {
        let cursor = match kind {
            ScopeKind::Struct | ScopeKind::Tuple => Self::record(self.read_value()?)?,
            ScopeKind::Variant => {
                let value = self
                    .potentially_indirect()?
                    .ok_or(SerializationError::TypeMismatch)?;
                let value = if value.kind()? == ValKind::VariantObj {
                    value.variant_content()?
                } else {
                    value
                };
                Self::record(value)?
            }
            ScopeKind::Array => self.container(ValKind::ArrayObj)?,
            ScopeKind::Dictionary => self.container(ValKind::DictionaryObj)?,
            ScopeKind::Optional => {
                let value = self
                    .read_value()?
                    .ptr_target_ref()?
                    .ok_or(SerializationError::TypeMismatch)?;
                ReadCursor::Object(value.optional_content()?)
            }
        };
        Ok(ReadScope(mem::replace(&mut self.cursor, cursor)))
    }

    fn end_scope(&mut self, scope: Self::Scope, _completed: bool) -> Result {
        self.cursor = scope.0;
        Ok(())
    }

    fn has_elements(&self) -> bool {
        self.cursor.has_elements()
    }

    fn field_key(&mut self, _key: FieldKey<'_>) -> Result {
        Ok(())
    }

    fn object<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        _kind: PointerKind,
        object: &mut Option<ObjectRef<T>>,
        callback: ObjectCallback<Self, C, T>,
    ) -> Result {
        let pseudo = matches!(self.cursor, ReadCursor::PseudoPtr(_));
        let value = self.read_value()?;
        let target = if pseudo {
            value.data_offset().map(|_| value)
        } else {
            value.ptr_target()?
        };
        let Some(target) = target else {
            *object = None;
            return Ok(());
        };
        let key = target
            .data_identity()
            .ok_or(SerializationError::TypeMismatch)?;
        let cached = self
            .context
            .0
            .borrow()
            .objects
            .get(&key)
            .map(|entry| (Rc::clone(&entry.slot), entry.in_progress));
        if let Some((slot, in_progress)) = cached {
            let slot = ObjectSlot::<T>::downcast(slot)?;
            let value = slot.current();
            if value.is_none() && in_progress {
                return Err(SerializationError::Circularity);
            }
            *object = value;
            return Ok(());
        }
        let slot = ObjectSlot::new(None);
        self.context.0.borrow_mut().objects.insert(
            key,
            ResurrectedObject {
                slot: slot.erase(),
                in_progress: true,
            },
        );
        let saved = mem::replace(&mut self.cursor, ReadCursor::Object(Some(target)));
        let result = callback(&mut Serializer::new(self, context), &slot);
        self.cursor = saved;
        if let Err(error) = result {
            let removed = self.context.0.borrow_mut().objects.remove(&key);
            let error = self.fail(error);
            drop(removed);
            return Err(error);
        }
        self.context
            .0
            .borrow_mut()
            .objects
            .get_mut(&key)
            .unwrap()
            .in_progress = false;
        *object = slot.current();
        Ok(())
    }

    fn defer_object_contents<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        object: ObjectRef<T>,
        callback: ContentsCallback<Self, C, T>,
    ) -> Result {
        self.check_session()?;
        let context = context.clone();
        let work: DeferredRead<'a, C> =
            Box::new(move |reader| callback(&mut Serializer::new(reader, &context), &object));
        self.context
            .0
            .borrow_mut()
            .deferred
            .push((self.cursor, work));
        Ok(())
    }
}
