// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize-ir.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashMap;

use crate::{
    blob_builder::BlobBuilder,
    fossil::{ReadError, Scalar, ValRef, get_root_value},
    include_system::SlangResult,
    ir::{InsertLocation, InstPayload as ModulePayload, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_insts_stable_names::{get_opcode_stable_name, get_stable_name_opcode},
    name::{Name, NamePool},
    riff::{BuildCursor, Chunk},
    serialize::{
        ObjectRef, ObjectSlot, PointerKind, Result, ScopeKind, Serializable, SerializationContext,
        SerializationError, SerializationMode, Serializer, SerializerImpl, StringBytes,
    },
    serialize_fossil::{InitialState, ReadContext, SerialReader, SerialWriter},
    serialize_source_loc::{
        SerialSourceLocReader, SerialSourceLocWriter, SourceLocSerialContext,
        deserialize_source_loc, serialize_source_loc,
    },
    serialize_types::IrModulePropertyKeys,
    source_loc::SourceLoc,
};

#[cfg(test)]
#[path = "../../../tests/parity/ir/ir-module-tests.rs"]
mod tests;

const SERIALIZATION_VERSION: u64 = 2;
const MAX_IR_SERIALIZATION_DEPTH: usize = 512;
const PINNED_COMPILER_VERSION: &[u8] = b"2026.23.1-22-g302406583";

#[derive(Default)]
struct ModuleInfo {
    serialization_version: u64,
    full_version: StringBytes,
    module: Option<ObjectRef<ModuleRecord>>,
}

impl<C: IrSerialContext> Serializable<C> for ModuleInfo {
    fn serialize<B: SerializerImpl<C>>(&mut self, codec: &mut Serializer<'_, B, C>) -> Result {
        codec.scope(ScopeKind::Struct, |codec| {
            self.serialization_version.serialize(codec)?;
            self.full_version.serialize(codec)?;
            codec.object(PointerKind::Shared, &mut self.module, module_record::<B, C>)
        })
    }
}

trait IrSerialContext: SourceLocSerialContext {
    fn mark_unrecognized_opcode(&mut self);
    fn intern_name(&mut self, text: &[u8]) -> Result<Name>;
}

#[derive(Default)]
struct ModuleRecord {
    name: Option<ObjectRef<ModuleName>>,
    version: u64,
    instructions: FlatInstTable,
}

#[derive(Default)]
struct ModuleName(Option<Name>);

fn module_record<B: SerializerImpl<C>, C: IrSerialContext>(
    codec: &mut Serializer<'_, B, C>,
    slot: &ObjectSlot<ModuleRecord>,
) -> Result {
    codec.scope(ScopeKind::Struct, |codec| {
        let object = if codec.mode() == SerializationMode::Read {
            let object = ObjectRef::new(ModuleRecord::default());
            slot.set(Some(object.clone()));
            object
        } else {
            slot.current().ok_or(SerializationError::TypeMismatch)?
        };
        let mut module = object.borrow_mut()?;
        codec.object(PointerKind::Shared, &mut module.name, module_name::<B, C>)?;
        module.version.serialize(codec)?;
        module.instructions.serialize(codec)
    })
}

fn module_name<B: SerializerImpl<C>, C: IrSerialContext>(
    codec: &mut Serializer<'_, B, C>,
    slot: &ObjectSlot<ModuleName>,
) -> Result {
    if codec.mode() == SerializationMode::Read {
        let mut text = StringBytes::default();
        text.serialize(codec)?;
        let name = codec.context().borrow_mut()?.intern_name(&text.0)?;
        slot.set(Some(ObjectRef::new(ModuleName(Some(name)))));
    } else {
        let object = slot.current().ok_or(SerializationError::TypeMismatch)?;
        let name = object.borrow()?;
        let name = name.0.as_ref().ok_or(SerializationError::TypeMismatch)?;
        StringBytes(name.text().to_vec()).serialize(codec)?;
    }
    Ok(())
}

#[derive(Default)]
struct ModuleContext<'a> {
    writer: Option<&'a mut SerialSourceLocWriter>,
    reader: Option<&'a mut SerialSourceLocReader>,
    names: Option<&'a mut NamePool>,
    unrecognized: bool,
}

impl SourceLocSerialContext for ModuleContext<'_> {
    fn source_loc_writer(&mut self) -> Option<&mut SerialSourceLocWriter> {
        self.writer.as_deref_mut()
    }
    fn source_loc_reader(&mut self) -> Option<&mut SerialSourceLocReader> {
        self.reader.as_deref_mut()
    }
}

impl IrSerialContext for ModuleContext<'_> {
    fn mark_unrecognized_opcode(&mut self) {
        self.unrecognized = true;
    }
    fn intern_name(&mut self, text: &[u8]) -> Result<Name> {
        Ok(self
            .names
            .as_mut()
            .ok_or(SerializationError::TypeMismatch)?
            .intern(text))
    }
}

#[derive(Clone)]
struct InstAllocInfo {
    op: IrOp,
    operand_count: u32,
}

impl Default for InstAllocInfo {
    fn default() -> Self {
        Self {
            op: IrOp::INVALID,
            operand_count: 0,
        }
    }
}

impl<C: IrSerialContext> Serializable<C> for InstAllocInfo {
    fn serialize<B: SerializerImpl<C>>(&mut self, codec: &mut Serializer<'_, B, C>) -> Result {
        codec.scope(ScopeKind::Struct, |codec| {
            let mut stable = get_opcode_stable_name(self.op) as i32;
            stable.serialize(codec)?;
            if codec.mode() == SerializationMode::Read {
                let opcode = get_stable_name_opcode(stable as u32 as usize);
                self.op = if opcode == IrOp::INVALID {
                    codec.context().borrow_mut()?.mark_unrecognized_opcode();
                    IrOp::Unrecognized
                } else {
                    opcode
                };
            }
            self.operand_count.serialize(codec)
        })
    }
}

#[derive(Default)]
struct FlatInstTable {
    inst_alloc_info: Vec<InstAllocInfo>,
    child_counts: Vec<i64>,
    source_locs: Vec<Location>,
    operand_indices: Vec<i64>,
    string_lengths: Vec<i64>,
    string_chars: Vec<u8>,
    literals: Vec<u64>,
}

#[derive(Clone, Copy)]
enum InstPayload<'a> {
    None,
    Integer(u64),
    Float(u64),
    Pointer(usize),
    Bytes(&'a [u8]),
}

struct InstShape<'a> {
    op: IrOp,
    source_loc: SourceLoc,
    parent: Option<usize>,
    // The result type is always the first reference in a row.
    references: &'a [i64],
    payload: InstPayload<'a>,
}

fn invalid_table() -> SerializationError {
    SerializationError::InvalidImage(ReadError::InvalidData)
}

impl FlatInstTable {
    fn from_module(module: &IrModule) -> Result<Self> {
        let mut table = Self::default();
        let mut order = Vec::new();
        let mut index_of = HashMap::new();
        let mut stack = vec![(module.root(), 0)];
        while let Some((id, depth)) = stack.pop() {
            if depth >= MAX_IR_SERIALIZATION_DEPTH || index_of.contains_key(&id) {
                return Err(invalid_table());
            }
            let instruction = module.inst(id).ok_or_else(invalid_table)?;
            if depth == 0 && instruction.op() != IrOp::ModuleInst {
                return Err(invalid_table());
            }
            let index = i64::try_from(order.len()).map_err(|_| SerializationError::SizeOverflow)?;
            index_of.insert(id, index);
            table.inst_alloc_info.push(InstAllocInfo {
                op: instruction.op(),
                operand_count: instruction.operand_count(),
            });
            table.source_locs.push(Location(instruction.source_loc));
            order.push(id);

            let child_depth = depth + 1;
            let children: Vec<_> = module
                .decorations_and_children(id)
                .map_err(|_| invalid_table())?
                .collect();
            table
                .child_counts
                .push(i64::try_from(children.len()).map_err(|_| SerializationError::SizeOverflow)?);
            if instruction.op() == IrOp::ModuleInst {
                let mut groups = [Vec::new(), Vec::new(), Vec::new()];
                for child in children {
                    let child_op = module.inst(child).ok_or_else(invalid_table)?.op();
                    let group = match child_op {
                        IrOp::BoolLit
                        | IrOp::IntLit
                        | IrOp::FloatLit
                        | IrOp::PtrLit
                        | IrOp::VoidLit => 1,
                        IrOp::StringLit | IrOp::BlobLit => 2,
                        _ => 0,
                    };
                    groups[group].push((child, child_depth));
                }
                stack.extend(
                    groups
                        .into_iter()
                        .rev()
                        .flat_map(|children| children.into_iter().rev()),
                );
            } else {
                stack.extend(children.into_iter().rev().map(|child| (child, child_depth)));
            }
        }

        for id in order {
            let instruction = module.inst(id).ok_or_else(invalid_table)?;
            for target in std::iter::once(instruction.full_type()).chain(instruction.operands()) {
                let index = match target {
                    Some(target) => *index_of.get(&target).ok_or_else(invalid_table)?,
                    None => -1,
                };
                table.operand_indices.push(index);
            }
            match (instruction.op(), instruction.payload()) {
                (IrOp::BoolLit | IrOp::IntLit, ModulePayload::Integer(bits))
                | (IrOp::FloatLit, ModulePayload::Float(bits)) => table.literals.push(*bits),
                (IrOp::PtrLit, ModulePayload::Pointer(bits)) => table.literals.push(*bits as u64),
                (IrOp::StringLit | IrOp::BlobLit, ModulePayload::Bytes(bytes)) => {
                    let count =
                        u32::try_from(bytes.len()).map_err(|_| SerializationError::SizeOverflow)?;
                    table.string_lengths.push(i64::from(count));
                    table.string_chars.extend_from_slice(bytes);
                }
                (
                    IrOp::BoolLit
                    | IrOp::IntLit
                    | IrOp::FloatLit
                    | IrOp::PtrLit
                    | IrOp::StringLit
                    | IrOp::BlobLit,
                    _,
                ) => return Err(invalid_table()),
                (_, ModulePayload::None) => {}
                _ => return Err(invalid_table()),
            }
        }
        Ok(table)
    }

    fn instruction_shapes(&self, unknown_opcodes: bool) -> Result<Vec<InstShape<'_>>> {
        let count = self.inst_alloc_info.len();
        if count == 0
            || self.child_counts.len() != count
            || self.source_locs.len() != count
            || self.inst_alloc_info[0].op != IrOp::ModuleInst
        {
            return Err(invalid_table());
        }

        let mut shapes = Vec::with_capacity(count);
        let mut ancestors: Vec<(usize, usize)> = Vec::new();
        let mut references = self.operand_indices.as_slice();
        let mut bytes = self.string_chars.as_slice();
        let mut byte_lengths = self.string_lengths.iter();
        let mut literals = self.literals.iter();
        for (index, allocation) in self.inst_alloc_info.iter().enumerate() {
            while ancestors
                .last()
                .is_some_and(|&(_, remaining)| remaining == 0)
            {
                ancestors.pop();
            }
            if ancestors.len() >= MAX_IR_SERIALIZATION_DEPTH || (index != 0 && ancestors.is_empty())
            {
                return Err(invalid_table());
            }
            let parent = ancestors.last_mut().map(|(id, remaining)| {
                *remaining -= 1;
                *id
            });
            let children =
                usize::try_from(self.child_counts[index]).map_err(|_| invalid_table())?;
            if children > count - index - 1 {
                return Err(invalid_table());
            }
            if children != 0 {
                ancestors.push((index, children));
            }

            let operand_count = (allocation.operand_count as usize)
                .checked_add(1)
                .ok_or_else(invalid_table)?;
            let (used, rest) = references
                .split_at_checked(operand_count)
                .ok_or_else(invalid_table)?;
            if used
                .iter()
                .any(|&index| index < -1 || index >= count as i64)
            {
                return Err(invalid_table());
            }
            references = rest;

            let payload = match allocation.op {
                IrOp::BoolLit | IrOp::IntLit => {
                    InstPayload::Integer(*literals.next().ok_or_else(invalid_table)?)
                }
                IrOp::FloatLit => InstPayload::Float(*literals.next().ok_or_else(invalid_table)?),
                IrOp::PtrLit => {
                    InstPayload::Pointer(*literals.next().ok_or_else(invalid_table)? as usize)
                }
                IrOp::StringLit | IrOp::BlobLit => {
                    let next = *byte_lengths.next().ok_or_else(invalid_table)?;
                    let length = u32::try_from(next).map_err(|_| invalid_table())?;
                    let (used, rest) = bytes
                        .split_at_checked(length as usize)
                        .ok_or_else(invalid_table)?;
                    bytes = rest;
                    InstPayload::Bytes(used)
                }
                _ => InstPayload::None,
            };
            shapes.push(InstShape {
                op: allocation.op,
                source_loc: self.source_locs[index].0,
                parent,
                references: used,
                payload,
            });
        }
        let has_missing_children = ancestors.iter().any(|&(_, remaining)| remaining != 0);
        let has_extra_payload = !bytes.is_empty()
            || !byte_lengths.as_slice().is_empty()
            || !literals.as_slice().is_empty();
        if has_missing_children || !references.is_empty() || (!unknown_opcodes && has_extra_payload)
        {
            return Err(invalid_table());
        }
        Ok(shapes)
    }

    fn reconstruct(
        &self,
        version: u64,
        unknown_opcodes: bool,
    ) -> std::result::Result<IrModule, ModuleError> {
        let shapes = self.instruction_shapes(unknown_opcodes)?;
        let mut module = IrModule::empty();
        let mut ids = Vec::with_capacity(shapes.len());
        for shape in &shapes {
            let operand_count = u32::try_from(shape.references.len() - 1)
                .map_err(|_| SerializationError::SizeOverflow)?;
            let id = module.allocate_inst(shape.op, operand_count)?;
            ids.push(id);
        }
        let get_reference = |index: i64| (index >= 0).then(|| ids[index as usize]);
        for (row, shape) in shapes.iter().enumerate() {
            let id = ids[row];
            module.set_source_loc(id, shape.source_loc)?;
            module.set_full_type(id, get_reference(shape.references[0]))?;
            for (index, &operand) in shape.references[1..].iter().enumerate() {
                let edge = UseId {
                    user: id,
                    slot: UseSlot::Operand(index as u32),
                };
                module.init_use(edge, get_reference(operand))?;
            }
            let payload = match shape.payload {
                InstPayload::Integer(bits) => ModulePayload::Integer(bits),
                InstPayload::Float(bits) => ModulePayload::Float(bits),
                InstPayload::Pointer(bits) => ModulePayload::Pointer(bits),
                InstPayload::Bytes(bytes) => ModulePayload::Bytes(bytes.to_vec()),
                InstPayload::None => ModulePayload::None,
            };
            module.set_payload(id, payload)?;
            if let Some(parent) = shape.parent {
                module.insert(id, InsertLocation::AtEnd(ids[parent]))?;
            }
        }
        module.set_loaded_root(ids[0], version)?;
        Ok(module)
    }
}

impl<C: IrSerialContext> Serializable<C> for FlatInstTable {
    fn serialize<B: SerializerImpl<C>>(&mut self, codec: &mut Serializer<'_, B, C>) -> Result {
        codec.scope(ScopeKind::Struct, |codec| {
            self.inst_alloc_info.serialize(codec)?;
            self.child_counts.serialize(codec)?;
            self.source_locs.serialize(codec)?;
            self.operand_indices.serialize(codec)?;
            self.string_lengths.serialize(codec)?;
            self.string_chars.serialize(codec)?;
            self.literals.serialize(codec)
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Location(SourceLoc);

impl<C: IrSerialContext> Serializable<C> for Location {
    fn serialize<B: SerializerImpl<C>>(&mut self, codec: &mut Serializer<'_, B, C>) -> Result {
        let mode = codec.mode();
        let mut raw = if mode == SerializationMode::Write {
            let mut context = codec.context().borrow_mut()?;
            serialize_source_loc(&mut *context, self.0)
                .map_err(|_: SlangResult| SerializationError::TypeMismatch)?
        } else {
            None
        };
        raw.serialize(codec)?;
        if mode == SerializationMode::Read {
            let mut context = codec.context().borrow_mut()?;
            deserialize_source_loc(&mut *context, raw, &mut self.0);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataError {
    Format(ReadError),
    UnsupportedVersion,
    MissingModule,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModuleError {
    Metadata(MetadataError),
    Codec(SerializationError),
    Graph(IrError),
    Blob(SlangResult),
    UnrecognizedInstructions,
}

impl From<MetadataError> for ModuleError {
    fn from(error: MetadataError) -> Self {
        Self::Metadata(error)
    }
}

impl From<SerializationError> for ModuleError {
    fn from(error: SerializationError) -> Self {
        Self::Codec(error)
    }
}

impl From<IrError> for ModuleError {
    fn from(error: IrError) -> Self {
        Self::Graph(error)
    }
}

fn checked_module_root(chunk: Chunk<'_>) -> std::result::Result<ValRef<'_>, MetadataError> {
    let data = chunk.as_data().ok_or(ReadError::BadHeader)?;
    let root = get_root_value(data.payload())?;
    if uint64(root.field(0)?)? != SERIALIZATION_VERSION {
        return Err(MetadataError::UnsupportedVersion);
    }
    let module = root
        .field(2)?
        .ptr_target()?
        .ok_or(MetadataError::MissingModule)?;
    if !IrModule::supports_version(uint64(module.field(1)?)?) {
        return Err(MetadataError::UnsupportedVersion);
    }
    Ok(root)
}

impl From<ReadError> for MetadataError {
    fn from(error: ReadError) -> Self {
        Self::Format(error)
    }
}

fn uint64(field: ValRef<'_>) -> std::result::Result<u64, ReadError> {
    let Scalar::UInt64(value) = field.scalar()? else {
        return Err(ReadError::WrongKind);
    };
    Ok(value)
}

fn string_field(field: ValRef<'_>) -> std::result::Result<&[u8], ReadError> {
    field.ptr_target_ref()?.map_or(Ok(&[]), ValRef::string)
}

pub fn read_serialized_module_info(
    chunk: Chunk<'_>,
    compiler_version: Option<&mut Vec<u8>>,
    module_version: &mut u64,
    name: Option<&mut Vec<u8>>,
    serialization_version: Option<&mut u64>,
) -> std::result::Result<(), MetadataError> {
    let data = chunk.as_data().ok_or(ReadError::BadHeader)?;
    let root = get_root_value(data.payload())?;
    let wire_version = uint64(root.field(0)?)?;
    if let Some(output) = serialization_version {
        *output = wire_version;
    }
    if wire_version != SERIALIZATION_VERSION {
        return Err(MetadataError::UnsupportedVersion);
    }
    let module = root
        .field(2)?
        .ptr_target()?
        .ok_or(MetadataError::MissingModule)?;
    let version = uint64(module.field(1)?)?;
    let compiler = compiler_version
        .as_ref()
        .map(|_| string_field(root.field(1)?))
        .transpose()?;
    let module_name = name
        .as_ref()
        .map(|_| string_field(module.field(0)?))
        .transpose()?;
    *module_version = version;
    if let Some((output, text)) = compiler_version.zip(compiler) {
        output.clear();
        output.extend_from_slice(text);
    }
    if let Some((output, text)) = name.zip(module_name) {
        output.clear();
        output.extend_from_slice(text);
    }
    Ok(())
}

pub fn write_serialized_module_ir(
    cursor: &mut BuildCursor<'_, '_>,
    module: &IrModule,
    source_locs: Option<&mut SerialSourceLocWriter>,
) -> std::result::Result<(), ModuleError> {
    let record = ModuleRecord {
        name: module
            .name()
            .map(|name| ObjectRef::new(ModuleName(Some(name.clone())))),
        version: module.version(),
        instructions: FlatInstTable::from_module(module)?,
    };
    let mut info = ModuleInfo {
        serialization_version: SERIALIZATION_VERSION,
        full_version: StringBytes(PINNED_COMPILER_VERSION.to_vec()),
        module: Some(ObjectRef::new(record)),
    };
    let context = SerializationContext::new(ModuleContext {
        writer: source_locs,
        ..ModuleContext::default()
    });
    let mut builder = BlobBuilder::new();
    let mut writer = SerialWriter::new(&mut builder);
    info.serialize(&mut Serializer::new(&mut writer, &context))?;
    writer.finish()?;
    let blob = builder.write_to_blob().map_err(ModuleError::Blob)?;
    let bytes = blob.buffer().ok_or_else(invalid_table)?;
    cursor.write_data_chunk(IrModulePropertyKeys::IR_MODULE, bytes);
    Ok(())
}

pub fn read_serialized_module_ir(
    chunk: Chunk<'_>,
    names: &mut NamePool,
    source_locs: Option<&mut SerialSourceLocReader>,
    output: &mut Option<IrModule>,
) -> std::result::Result<(), ModuleError> {
    let root = checked_module_root(chunk)?;
    let context = SerializationContext::new(ModuleContext {
        reader: source_locs,
        names: Some(names),
        ..ModuleContext::default()
    });
    let read_context = ReadContext::default();
    let mut reader = SerialReader::new(&read_context, root, InitialState::Root);
    let mut info = ModuleInfo::default();
    info.serialize(&mut Serializer::new(&mut reader, &context))?;
    reader.finish()?;

    let module = info.module.ok_or(MetadataError::MissingModule)?;
    let record = module.borrow()?;
    let unknown = context.borrow()?.unrecognized;
    let mut module = record.instructions.reconstruct(record.version, unknown)?;
    if let Some(name) = &record.name {
        module.set_name(name.borrow()?.0.clone());
    }
    if unknown {
        *output = Some(module);
        return Err(ModuleError::UnrecognizedInstructions);
    }
    module.build_mangled_name_map()?;
    *output = Some(module);
    Ok(())
}
