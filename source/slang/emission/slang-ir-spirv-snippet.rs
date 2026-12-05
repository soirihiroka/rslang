// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/emission/slang-ir-spirv-snippet.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashMap;

use indexmap::IndexSet;

use crate::{
    diagnostic_sink::{DiagnosticSink, Emission},
    lookup_glsl_std_450::lookup_glsl_std_450,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::SourceLoc,
    spirv_core_grammar::{SpirvCoreGrammarInfo, SpvWord},
    token_reader::{TextFormatError, TokenReader, TokenType, parse_int_literal},
};

const OP_EXT_INST: SpvWord = 12;
const STORAGE_CLASS_MAX: SpvWord = 0x7fff_ffff;
const INVALID_STORAGE_CLASS: SpvWord = SpvWord::MAX;
pub const MAX_ASM_CONSTANT_VALUES: usize = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum AsmOperandType {
    #[default]
    SpvWord,
    ResultTypeId,
    ResultId,
    ObjectReference,
    InstReference,
    Glsl450ExtInstSet,
    FloatIntegerSelection,
    FloatUnsignedSignedSelection,
    TypeReference,
    ConstantReference,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AsmOperand {
    pub kind: AsmOperandType,
    pub content: SpvWord,
    pub content2: SpvWord,
    pub content3: SpvWord,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum AsmType {
    #[default]
    None,
    Int,
    UInt,
    UInt16,
    Half,
    Float,
    Double,
    FloatOrDouble,
    Float2,
    UInt2,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AsmConstant {
    pub kind: AsmType,
    pub int_values: [SpvWord; MAX_ASM_CONSTANT_VALUES],
    pub float_values: [f32; MAX_ASM_CONSTANT_VALUES],
}

impl PartialEq for AsmConstant {
    fn eq(&self, other: &Self) -> bool {
        if self.kind != other.kind {
            return false;
        }
        match self.kind {
            AsmType::Half | AsmType::Float | AsmType::Double | AsmType::FloatOrDouble => {
                self.float_values[0] == other.float_values[0]
            }
            AsmType::Float2 => self.float_values[..2] == other.float_values[..2],
            AsmType::Int | AsmType::UInt | AsmType::UInt16 => {
                self.int_values[0] == other.int_values[0]
            }
            AsmType::UInt2 => self.int_values[..2] == other.int_values[..2],
            AsmType::None => false,
        }
    }
}

impl AsmConstant {
    pub fn hash_code(&self) -> u64 {
        let words = match self.kind {
            AsmType::Half
            | AsmType::Float
            | AsmType::Double
            | AsmType::Float2
            | AsmType::FloatOrDouble => self.float_values.map(f32::to_bits),
            _ => self.int_values,
        };
        words.into_iter().fold(self.kind as u64, |hash, word| {
            // Slang's pinned integer and float-bit hash mixes these two 64-bit words.
            let product = u128::from(word) * 0x9e37_79b9_7f4a_7c15u128;
            hash.wrapping_mul(16_777_619) ^ ((product as u64) ^ ((product >> 64) as u64))
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AsmInst {
    pub opcode: SpvWord,
    pub operands: Vec<AsmOperand>,
}

#[derive(Clone, Debug)]
pub struct SpvSnippet {
    pub instructions: Vec<AsmInst>,
    pub used_ptr_result_type_storage_classes: IndexSet<SpvWord>,
    pub constants: Vec<AsmConstant>,
    pub result_storage_class: SpvWord,
}

impl Default for SpvSnippet {
    fn default() -> Self {
        Self {
            instructions: Vec::new(),
            used_ptr_result_type_storage_classes: IndexSet::new(),
            constants: Vec::new(),
            result_storage_class: STORAGE_CLASS_MAX,
        }
    }
}

enum ParseError {
    Format,
    UndefinedId(Vec<u8>),
    UnknownOperand(Vec<u8>),
}

impl From<TextFormatError> for ParseError {
    fn from(_: TextFormatError) -> Self {
        Self::Format
    }
}

impl SpvSnippet {
    pub fn parse(
        grammar: &SpirvCoreGrammarInfo,
        definition: &[u8],
        location: SourceLoc,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<Self>> {
        let parser = Parser {
            grammar,
            reader: TokenReader::new(definition),
            snippet: Self::default(),
            inst_names: HashMap::new(),
        };
        let result = parser.parse();
        let fields = [
            ("snippet", DiagnosticValue::Bytes(definition)),
            ("location", DiagnosticValue::Location(location)),
        ];
        match result {
            Ok(snippet) => return Ok(Some(snippet)),
            Err(ParseError::Format) => {
                emit_generated(sink, b"snippetParsingFailed", &fields)?;
            }
            Err(ParseError::UndefinedId(id)) => {
                let fields = [fields[0], fields[1], ("id", DiagnosticValue::Bytes(&id))];
                emit_generated(sink, b"spirvSnippetUndefinedId", &fields)?;
            }
            Err(ParseError::UnknownOperand(operand)) => {
                let fields = [
                    fields[0],
                    fields[1],
                    ("operand", DiagnosticValue::Bytes(&operand)),
                ];
                emit_generated(sink, b"spirvSnippetUnknownOperand", &fields)?;
            }
        }
        Ok(None)
    }
}

struct Parser<'a> {
    grammar: &'a SpirvCoreGrammarInfo,
    reader: TokenReader,
    snippet: SpvSnippet,
    inst_names: HashMap<Vec<u8>, SpvWord>,
}

impl Parser<'_> {
    fn parse(mut self) -> Result<SpvSnippet, ParseError> {
        if self.reader.advance_if(b"*") {
            self.snippet.result_storage_class = storage_class(&self.reader.read_word()?);
        }
        while !self.reader.is_end() {
            let inst = self.parse_inst()?;
            self.snippet.instructions.push(inst);
        }
        Ok(self.snippet)
    }

    fn parse_inst(&mut self) -> Result<AsmInst, ParseError> {
        if self.reader.advance_if(b"%") {
            let name = self.reader.read_token()?.content;
            self.inst_names
                .insert(name, self.snippet.instructions.len() as SpvWord);
            self.reader.read_type(TokenType::OpAssign)?;
        }

        let opcode = match self.reader.next_token(0).kind {
            TokenType::IntLiteral => self.reader.read_int()? as SpvWord,
            TokenType::Identifier => {
                let name = self.reader.read_word()?;
                *self
                    .grammar
                    .opcodes
                    .get(name.as_slice())
                    .ok_or(ParseError::Format)?
            }
            _ => return Err(ParseError::Format),
        };
        let mut inst = AsmInst {
            opcode,
            operands: Vec::new(),
        };
        let mut glsl_opcode_allowed = false;

        while let Some(operand) = self.parse_operand(opcode, &mut glsl_opcode_allowed)? {
            inst.operands.push(operand);
        }
        Ok(inst)
    }

    fn parse_operand(
        &mut self,
        opcode: SpvWord,
        glsl_opcode_allowed: &mut bool,
    ) -> Result<Option<AsmOperand>, ParseError> {
        let mut operand = AsmOperand::default();
        match self.reader.next_token(0).kind {
            TokenType::Semicolon => {
                self.reader.read_token()?;
                return Ok(None);
            }
            TokenType::IntLiteral => operand.content = self.reader.read_int()? as SpvWord,
            TokenType::OpMod => {
                self.reader.read_token()?;
                let name = self.reader.read_token()?.content;
                let Some(&index) = self.inst_names.get(name.as_slice()) else {
                    return Err(ParseError::UndefinedId(name));
                };
                operand.kind = AsmOperandType::InstReference;
                operand.content = index;
            }
            TokenType::Identifier => {
                let name = self.reader.read_token()?.content;
                operand = self.parse_identifier_operand(name, opcode, glsl_opcode_allowed)?;
            }
            _ => return Ok(None),
        }
        Ok(Some(operand))
    }

    fn parse_identifier_operand(
        &mut self,
        name: Vec<u8>,
        opcode: SpvWord,
        glsl_opcode_allowed: &mut bool,
    ) -> Result<AsmOperand, ParseError> {
        let mut operand = AsmOperand::default();
        operand.kind = match name.as_slice() {
            b"resultType" => {
                operand.content = INVALID_STORAGE_CLASS;
                if self.reader.advance_if(b"*") {
                    operand.content = storage_class(&self.reader.read_word()?);
                    self.snippet
                        .used_ptr_result_type_storage_classes
                        .insert(operand.content);
                }
                AsmOperandType::ResultTypeId
            }
            b"resultId" => AsmOperandType::ResultId,
            b"glsl450" => {
                *glsl_opcode_allowed = opcode == OP_EXT_INST;
                AsmOperandType::Glsl450ExtInstSet
            }
            b"fi" | b"fus" => {
                self.reader.read_text(b"(")?;
                operand.content = self.read_ext_inst_opcode(*glsl_opcode_allowed)?;
                self.reader.read_text(b",")?;
                operand.content2 = self.read_ext_inst_opcode(*glsl_opcode_allowed)?;
                let kind = if name == b"fus" {
                    self.reader.read_text(b",")?;
                    operand.content3 = self.read_ext_inst_opcode(*glsl_opcode_allowed)?;
                    AsmOperandType::FloatUnsignedSignedSelection
                } else {
                    AsmOperandType::FloatIntegerSelection
                };
                self.reader.read_text(b")")?;
                kind
            }
            b"_type" => {
                self.reader.read_text(b"(")?;
                operand.content = parse_type(&mut self.reader)? as SpvWord;
                self.reader.read_text(b")")?;
                AsmOperandType::TypeReference
            }
            [b'_', argument @ ..] => {
                operand.content = parse_int_literal(argument) as SpvWord;
                AsmOperandType::ObjectReference
            }
            b"const" => {
                let constant = self.read_constant()?;
                operand.content = self.snippet.constants.len() as SpvWord;
                self.snippet.constants.push(constant);
                AsmOperandType::ConstantReference
            }
            identifier if *glsl_opcode_allowed => {
                operand.content = lookup_glsl_std_450(identifier).ok_or(ParseError::Format)?;
                AsmOperandType::SpvWord
            }
            _ => return Err(ParseError::UnknownOperand(name)),
        };
        Ok(operand)
    }

    fn read_ext_inst_opcode(&mut self, glsl_opcode_allowed: bool) -> Result<SpvWord, ParseError> {
        match self.reader.next_token(0).kind {
            TokenType::IntLiteral => Ok(self.reader.read_int()? as SpvWord),
            TokenType::Identifier if glsl_opcode_allowed => {
                lookup_glsl_std_450(&self.reader.read_word()?).ok_or(ParseError::Format)
            }
            _ => Err(ParseError::Format),
        }
    }

    fn read_constant(&mut self) -> Result<AsmConstant, ParseError> {
        self.reader.read_text(b"(")?;
        let mut constant = AsmConstant {
            kind: parse_type(&mut self.reader)?,
            ..AsmConstant::default()
        };
        for index in 0..MAX_ASM_CONSTANT_VALUES {
            if !self.reader.advance_if(b",") {
                break;
            }
            if matches!(
                constant.kind,
                AsmType::Float | AsmType::Float2 | AsmType::FloatOrDouble
            ) {
                constant.float_values[index] = self.reader.read_float()?;
            } else {
                constant.int_values[index] = read_word_or_word_literal(&mut self.reader)?;
            }
        }
        self.reader.read_text(b")")?;
        Ok(constant)
    }
}

fn storage_class(name: &[u8]) -> SpvWord {
    match name {
        b"Uniform" => 2,
        b"StorageBuffer" => 12,
        _ => INVALID_STORAGE_CLASS,
    }
}

fn parse_type(reader: &mut TokenReader) -> Result<AsmType, TextFormatError> {
    Ok(match reader.read_word()?.as_slice() {
        b"float" => AsmType::Float,
        b"double" => AsmType::Double,
        b"uint2" => AsmType::UInt2,
        b"uint16_t" => AsmType::UInt16,
        b"float2" => AsmType::Float2,
        b"int" => AsmType::Int,
        b"uint" => AsmType::UInt,
        b"_p" => AsmType::FloatOrDouble,
        b"half" => AsmType::Half,
        _ => AsmType::None,
    })
}

fn read_word_or_word_literal(reader: &mut TokenReader) -> Result<SpvWord, ParseError> {
    let mut value = 0;
    loop {
        match reader.next_token(0).kind {
            // Native enumeration tokens OR into the word, and an integer starts a new value.
            TokenType::IntLiteral => value = reader.read_uint()?,
            TokenType::Identifier => {
                value |= match reader.read_word()?.as_slice() {
                    b"ScopeWorkgroup" => 2,
                    b"ScopeDevice" => 1,
                    b"MemorySemanticsMaskNone" => 0,
                    b"MemorySemanticsAcquireReleaseMask" => 0x0008,
                    b"MemorySemanticsUniformMemoryMask" => 0x0040,
                    b"MemorySemanticsWorkgroupMemoryMask" => 0x0100,
                    b"MemorySemanticsAtomicCounterMemoryMask" => 0x0400,
                    b"MemorySemanticsImageMemoryMask" => 0x0800,
                    _ => {
                        reader.back(1);
                        return Err(ParseError::Format);
                    }
                };
            }
            _ => return Err(ParseError::Format),
        }
        if !reader.advance_if_type(TokenType::OpBitOr) {
            return Ok(value);
        }
    }
}
