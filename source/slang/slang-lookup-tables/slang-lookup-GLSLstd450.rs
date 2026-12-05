// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from the slang-lookup-GLSLstd450.cpp translation unit generated at
// 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{collections::HashMap, sync::OnceLock};

use crate::{
    diagnostic_sink::DiagnosticSink,
    json_lexer::JsonLexer,
    json_native::{FieldDefault, JsonRecord, JsonToNative, NativeStringSlice, RecordSchema},
    json_parser::parse_json,
    json_value::{JsonBuilder, JsonContainer},
    source_loc::{PathInfo, SourceLoc, SourceManager},
    spirv_core_grammar::SpvWord,
};

const GRAMMAR: &[u8] = include_bytes!(
    "../../../external/spirv-headers/include/spirv/unified1/extinst.glsl.std.450.grammar.json"
);

#[derive(Default)]
struct Instruction {
    name: NativeStringSlice,
    opcode: SpvWord,
    aliases: Vec<NativeStringSlice>,
}

impl JsonRecord for Instruction {
    fn json_schema() -> RecordSchema<Self> {
        RecordSchema::<Self>::new(b"Instruction")
            .ignore_unknown_fields()
            .field(
                b"opname",
                None,
                |value| &value.name,
                |value| &mut value.name,
            )
            .field(
                b"opcode",
                None,
                |value| &value.opcode,
                |value| &mut value.opcode,
            )
            .field(
                b"aliases",
                Some(FieldDefault::Normal),
                |value| &value.aliases,
                |value| &mut value.aliases,
            )
    }
}

#[derive(Default)]
struct Instructions {
    instructions: Vec<Instruction>,
}

impl JsonRecord for Instructions {
    fn json_schema() -> RecordSchema<Self> {
        RecordSchema::<Self>::new(b"GlslInstructionSet")
            .ignore_unknown_fields()
            .field(
                b"instructions",
                None,
                |value| &value.instructions,
                |value| &mut value.instructions,
            )
    }
}

/// Looks up a named GLSL.std.450 extended instruction by its grammar spelling.
pub fn lookup_glsl_std_450(name: &[u8]) -> Option<SpvWord> {
    static OPCODES: OnceLock<HashMap<Vec<u8>, SpvWord>> = OnceLock::new();
    OPCODES.get_or_init(load_opcodes).get(name).copied()
}

fn load_opcodes() -> HashMap<Vec<u8>, SpvWord> {
    let manager = SourceManager::default();
    let file = manager.create_source_file_with_string(
        PathInfo::from_string(b"extinst.glsl.std.450.grammar.json".to_vec()),
        GRAMMAR,
    );
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    let mut container = JsonContainer::new(Some(manager));
    let mut lexer = JsonLexer::new(&view, &mut sink).expect("embedded GLSL grammar must lex");
    let root = {
        let mut builder = JsonBuilder::new(&mut container, 0);
        assert!(
            parse_json(&mut lexer, &mut builder, &mut sink)
                .expect("embedded GLSL grammar must parse")
        );
        builder.root().clone()
    };
    let mut spec = Instructions::default();
    JsonToNative {
        container: &mut container,
        sink: &mut sink,
    }
    .convert(&root, &mut spec)
    .expect("embedded GLSL grammar must describe extended instructions");

    let mut result = HashMap::with_capacity(spec.instructions.len());
    for instruction in spec.instructions {
        let names = std::iter::once(instruction.name).chain(instruction.aliases);
        for name in names {
            assert!(result.insert(name.0, instruction.opcode).is_none());
        }
    }
    result
}
