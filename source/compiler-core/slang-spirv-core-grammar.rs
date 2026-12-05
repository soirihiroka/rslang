// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-spirv-core-grammar.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{env, hash::Hash, sync::Arc};

use indexmap::{IndexMap, map::Entry};

use crate::{
    core_diagnostics::misc::SPIRV_CORE_GRAMMAR_JSON_PARSE_FAILURE,
    diagnostic_sink::{DiagnosticArg, DiagnosticSink, Emission},
    json_lexer::JsonLexer,
    json_native::{
        ConversionError, FieldDefault, JsonRecord, JsonToNative, NativeStringSlice, RecordSchema,
    },
    json_parser::parse_json,
    json_value::{JsonBuilder, JsonContainer, JsonKind, JsonValue},
    source_loc::{SourceLoc, SourceViewRef},
    string_util::parse_int,
};

pub type SpvWord = u32;
pub type SpvOp = SpvWord;
pub type SpvCapability = SpvWord;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct OperandKind(pub u8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum OpClass {
    Other,
    Miscellaneous,
    Debug,
    Annotation,
    Extension,
    ModeSetting,
    TypeDeclaration,
    ConstantCreation,
    Memory,
    Function,
    Image,
    Conversion,
    Composite,
    Arithmetic,
    Bit,
    RelationalAndLogical,
    Derivative,
    ControlFlow,
    Atomic,
    Primitive,
    Barrier,
    Group,
    DeviceSideEnqueue,
    Pipe,
    NonUniform,
    Reserved,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpInfo {
    pub class: OpClass,
    pub result_type_index: i8,
    pub result_id_index: i8,
    pub min_operand_count: u16,
    pub max_operand_count: u16,
    pub operand_types: Vec<OperandKind>,
}

impl OpInfo {
    pub const NO_RESULT_TYPE_ID: i8 = -1;
    pub const NO_RESULT_ID: i8 = -1;
}

/// Names, aliases, enum values, and operand layouts used by SPIR-V parsing and emission.
#[derive(Default)]
pub struct SpirvCoreGrammarInfo {
    pub opcodes: IndexMap<Vec<u8>, SpvOp>,
    pub capabilities: IndexMap<Vec<u8>, SpvCapability>,
    pub all_enums_with_type_prefix: IndexMap<Vec<u8>, SpvWord>,
    pub all_enums: IndexMap<OperandKind, IndexMap<Vec<u8>, SpvWord>>,
    pub all_enum_names: IndexMap<(OperandKind, SpvWord), Vec<u8>>,
    pub op_infos: IndexMap<SpvOp, OpInfo>,
    pub op_names: IndexMap<SpvOp, Vec<u8>>,
    pub operand_kinds: IndexMap<Vec<u8>, OperandKind>,
    pub operand_kind_names: IndexMap<OperandKind, Vec<u8>>,
    pub operand_kind_underneath_ids: IndexMap<OperandKind, OperandKind>,
}

macro_rules! required {
    ($schema:expr, $field:ident, $wire:literal) => {
        $schema.field(
            $wire,
            None,
            |value| &value.$field,
            |value| &mut value.$field,
        )
    };
}

macro_rules! optional {
    ($schema:expr, $field:ident, $wire:literal) => {
        $schema.field(
            $wire,
            Some(FieldDefault::Normal),
            |value| &value.$field,
            |value| &mut value.$field,
        )
    };
}

#[derive(Default)]
struct InstructionPrintingClass {
    tag: NativeStringSlice,
    heading: NativeStringSlice,
}

impl JsonRecord for InstructionPrintingClass {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"InstructionPrintingClass").ignore_unknown_fields();
        optional!(required!(schema, tag, b"tag"), heading, b"heading")
    }
}

#[derive(Default)]
struct Operand {
    kind: NativeStringSlice,
    quantifier: NativeStringSlice,
}

impl JsonRecord for Operand {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"Operand").ignore_unknown_fields();
        optional!(required!(schema, kind, b"kind"), quantifier, b"quantifier")
    }
}

#[derive(Default)]
struct Instruction {
    opname: NativeStringSlice,
    class: NativeStringSlice,
    opcode: SpvOp,
    capabilities: Vec<NativeStringSlice>,
    aliases: Vec<NativeStringSlice>,
    operands: Vec<Operand>,
}

impl JsonRecord for Instruction {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"Instruction").ignore_unknown_fields();
        let schema = required!(schema, opname, b"opname");
        let schema = required!(schema, class, b"class");
        let schema = required!(schema, opcode, b"opcode");
        let schema = optional!(schema, capabilities, b"capabilities");
        let schema = optional!(schema, aliases, b"aliases");
        optional!(schema, operands, b"operands")
    }
}

#[derive(Default)]
struct Enumerant {
    enumerant: NativeStringSlice,
    value: JsonValue,
    capabilities: Vec<NativeStringSlice>,
    aliases: Vec<NativeStringSlice>,
}

impl JsonRecord for Enumerant {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"Enumerant").ignore_unknown_fields();
        let schema = required!(schema, enumerant, b"enumerant");
        let schema = required!(schema, value, b"value");
        let schema = optional!(schema, capabilities, b"capabilities");
        optional!(schema, aliases, b"aliases")
    }
}

#[derive(Default)]
struct OperandKindSpec {
    category: NativeStringSlice,
    kind: NativeStringSlice,
    enumerants: Vec<Enumerant>,
}

impl JsonRecord for OperandKindSpec {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"OperandKind").ignore_unknown_fields();
        let schema = required!(schema, category, b"category");
        let schema = required!(schema, kind, b"kind");
        optional!(schema, enumerants, b"enumerants")
    }
}

#[derive(Default)]
struct SpirvSpec {
    instruction_printing_class: Vec<InstructionPrintingClass>,
    instructions: Vec<Instruction>,
    operand_kinds: Vec<OperandKindSpec>,
}

impl JsonRecord for SpirvSpec {
    fn json_schema() -> RecordSchema<Self> {
        let schema = RecordSchema::<Self>::new(b"SPIRVSpec").ignore_unknown_fields();
        let schema = required!(
            schema,
            instruction_printing_class,
            b"instruction_printing_class"
        );
        let schema = required!(schema, instructions, b"instructions");
        required!(schema, operand_kinds, b"operand_kinds")
    }
}

fn emit_grammar_diagnostic(
    sink: &mut DiagnosticSink,
    location: Option<SourceLoc>,
    message: &[u8],
) -> Emission {
    let info = &SPIRV_CORE_GRAMMAR_JSON_PARSE_FAILURE;
    let args = &[DiagnosticArg::Bytes(message)];
    if let Some(location) = location {
        sink.diagnose(&location, info, args)
    } else {
        sink.diagnose_without_source_view(&SourceLoc::default(), info, args)
    }
}

fn operand_kind_values(
    container: &mut JsonContainer,
    sink: &mut DiagnosticSink,
    kind: OperandKindSpec,
) -> Emission<IndexMap<Vec<u8>, SpvWord>> {
    let mut values = IndexMap::with_capacity(kind.enumerants.len());
    for enumerant in kind.enumerants {
        let location = Some(enumerant.value.location);
        let value = match enumerant.value.kind() {
            JsonKind::Integer => container.as_integer(&enumerant.value) as SpvWord,
            JsonKind::String => {
                let text = container.get_string(&enumerant.value);
                if let Some(parsed) = parse_int(text) {
                    parsed as SpvWord
                } else {
                    emit_grammar_diagnostic(sink, location, b"Expected an integer value")?;
                    0
                }
            }
            _ => {
                emit_grammar_diagnostic(
                    sink,
                    location,
                    b"Expected an integer value (or a string with an integer inside)",
                )?;
                0
            }
        };
        add_unique(&mut values, enumerant.enumerant.0, value);
        for alias in enumerant.aliases {
            add_unique(&mut values, alias.0, value);
        }
    }
    Ok(values)
}

impl SpirvCoreGrammarInfo {
    pub fn get_embedded_version() -> Option<Arc<Self>> {
        crate::spirv_core_grammar_embed::get_embedded_version()
    }

    pub fn free_embedded_grammar_info() {
        crate::spirv_core_grammar_embed::free_embedded_grammar_info();
    }

    /// Loads the grammar from a view registered with the diagnostic sink's source manager.
    pub fn load_from_json(
        source: &SourceViewRef,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<Self>> {
        let manager = source.read().unwrap().source_manager();
        assert!(
            sink.source_manager()
                .is_some_and(|sink_manager| manager.is_same_instance(sink_manager)),
            "SPIR-V grammar and diagnostic sink must share a source manager"
        );
        let mut lexer = JsonLexer::new(source, sink)?;
        let mut container = JsonContainer::new(Some(manager));
        let root = {
            let mut builder = JsonBuilder::new(&mut container, 0);
            if !parse_json(&mut lexer, &mut builder, sink)? {
                return Ok(None);
            }
            builder.root().clone()
        };
        let mut spec = SpirvSpec::default();
        let conversion = JsonToNative {
            container: &mut container,
            sink,
        }
        .convert(&root, &mut spec);
        match conversion {
            Ok(()) => {}
            Err(ConversionError::Abort(error)) => return Err(error),
            Err(ConversionError::Status(_)) => {
                emit_grammar_diagnostic(
                    sink,
                    None,
                    b"Failed to match SPIR-V grammar JSON to the expected schema",
                )?;
                return Ok(None);
            }
        }
        Self::from_spec(spec, &mut container, sink).map(Some)
    }

    fn from_spec(
        spec: SpirvSpec,
        container: &mut JsonContainer,
        sink: &mut DiagnosticSink,
    ) -> Emission<Self> {
        let mut grammar = Self::default();
        grammar.operand_kinds.reserve(spec.operand_kinds.len());
        for (index, kind) in spec.operand_kinds.iter().enumerate() {
            if index > u8::MAX as usize {
                emit_grammar_diagnostic(
                    sink,
                    None,
                    b"Too many enum categories, expected fewer than 256",
                )?;
            }
            add_unique(
                &mut grammar.operand_kinds,
                kind.kind.0.clone(),
                OperandKind(index as u8),
            );
        }

        grammar.opcodes.reserve(spec.instructions.len());
        for instruction in spec.instructions {
            grammar.add_instruction(instruction, sink)?;
        }

        for kind in spec.operand_kinds {
            let name = kind.kind.0.clone();
            let index = grammar.operand_kinds[name.as_slice()];
            let values = operand_kind_values(container, sink, kind)?;
            for (word, &value) in &values {
                let prefix = [name.as_slice(), word.as_slice()].concat();
                add_unique(&mut grammar.all_enums_with_type_prefix, prefix, value);
                grammar
                    .all_enum_names
                    .entry((index, value))
                    .or_insert_with(|| word.clone());
            }
            if name == b"Capability" {
                for (name, &value) in &values {
                    add_unique(&mut grammar.capabilities, name.clone(), value);
                }
            }
            if let Some(underlying) = name
                .strip_prefix(b"Id")
                .and_then(|name| grammar.operand_kinds.get(name))
            {
                add_unique(&mut grammar.operand_kind_underneath_ids, index, *underlying);
            }
            add_unique(&mut grammar.operand_kind_names, index, name);
            for (name, value) in values {
                add_unique(grammar.all_enums.entry(index).or_default(), name, value);
            }
        }
        Ok(grammar)
    }

    fn add_instruction(
        &mut self,
        instruction: Instruction,
        sink: &mut DiagnosticSink,
    ) -> Emission<()> {
        let Instruction {
            opname,
            class,
            opcode,
            aliases,
            operands,
            ..
        } = instruction;
        add_unique(&mut self.opcodes, opname.0.clone(), opcode);
        for alias in aliases {
            add_unique(&mut self.opcodes, alias.0, opcode);
        }
        let class = match class.0.as_slice() {
            b"Type-Declaration" => OpClass::TypeDeclaration,
            b"Constant-Creation" => OpClass::ConstantCreation,
            b"Debug" => OpClass::Debug,
            b"Annotation" => OpClass::Annotation,
            _ => OpClass::Other,
        };
        let result_index = |name: &[u8]| {
            operands
                .iter()
                .position(|operand| operand.kind.0 == name)
                .map_or(-1, |index| index as i8)
        };
        let mut info = OpInfo {
            class,
            result_type_index: result_index(b"IdResultType"),
            result_id_index: result_index(b"IdResult"),
            min_operand_count: 0,
            max_operand_count: 0,
            operand_types: Vec::with_capacity(operands.len()),
        };
        for operand in operands {
            if info.max_operand_count == u16::MAX {
                emit_grammar_diagnostic(
                    sink,
                    None,
                    b"\"*\"-qualified operand wasn't the last operand",
                )?;
            }
            let Some(&kind) = self.operand_kinds.get(operand.kind.0.as_slice()) else {
                emit_grammar_diagnostic(
                    sink,
                    None,
                    b"Operand references a kind which doesn't exist",
                )?;
                continue;
            };
            info.operand_types.push(kind);
            match operand.quantifier.0.as_slice() {
                _ if operand.kind.0 == b"ImageOperands" => info.max_operand_count = u16::MAX,
                b"*" => info.max_operand_count = u16::MAX,
                b"?" => info.max_operand_count = info.max_operand_count.wrapping_add(1),
                b"" => {
                    if info.min_operand_count != info.max_operand_count {
                        emit_grammar_diagnostic(
                            sink,
                            None,
                            b"\"*\" or \"?\" operand appeared before an unqualified operand",
                        )?;
                    }
                    info.min_operand_count = info.min_operand_count.wrapping_add(1);
                    info.max_operand_count = info.max_operand_count.wrapping_add(1);
                }
                _ => {
                    emit_grammar_diagnostic(
                        sink,
                        Some(SourceLoc::default()),
                        b"quantifier wasn't empty, * or ?",
                    )?;
                }
            }
        }
        // The native operand-type count is a narrowing u16 even for oversized grammars.
        info.operand_types
            .truncate(info.operand_types.len() as u16 as usize);
        self.op_infos.entry(opcode).or_insert(info);
        self.op_names.entry(opcode).or_insert(opname.0);
        Ok(())
    }
}

/// Slang's Dictionary::add retains the existing value when non-release assertions are disabled.
fn add_unique<K: Eq + Hash, V>(map: &mut IndexMap<K, V>, key: K, value: V) {
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
        }
        Entry::Occupied(_) => {
            let ignore = env::var("SLANG_ASSERT").is_ok_and(|mode| {
                mode.eq_ignore_ascii_case("release-asserts-only")
                    || mode.eq_ignore_ascii_case("release-assert-only")
            });
            assert!(ignore, "The key already exists in Dictionary.");
        }
    }
}
