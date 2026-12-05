// Compares source/core/slang-token-reader.cpp and source/slang/emission/slang-ir-spirv-snippet.cpp
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use rslang::{
    diagnostic_sink::DiagnosticSink,
    lookup_glsl_std_450::lookup_glsl_std_450,
    source_loc::{PathInfo, SourceLoc, SourceManager},
    spirv_core_grammar::SpirvCoreGrammarInfo,
    spirv_snippet::{AsmOperandType, AsmType, SpvSnippet},
    token_reader::{TokenReader, TokenType, split},
};

const COMPLEX_SNIPPET: &[u8] = b"*StorageBuffer
%prior = OpNop;
OpExtInst resultType*Uniform resultId glsl450 FAbs _1 %prior;
OpExtInst resultType*StorageBuffer resultId glsl450 fi(FAbs, SAbs) fus(FMin, UMin, SMin);
OpNop _type(uint16_t) _type(half) _type(_p) _type(invalid) _0x10
    const(float2, -0.0, 1.25)
    const(uint2, ScopeWorkgroup|MemorySemanticsAcquireReleaseMask, MemorySemanticsUniformMemoryMask|7)
    const(half, 2) const(double, 3) const(_p, 4.5);
0 17;";

fn parse(input: &[u8]) -> (Option<SpvSnippet>, DiagnosticSink) {
    let sources = SourceManager::default();
    let source = sources
        .create_source_file_with_string(PathInfo::from_string(b"snippet.txt".to_vec()), input);
    let view = sources.create_source_view(source, None, SourceLoc::default());
    let loc = view.read().unwrap().range().begin;
    let mut sink = DiagnosticSink::new(Some(sources), None);
    let grammar = SpirvCoreGrammarInfo::get_embedded_version().unwrap();
    let parsed = SpvSnippet::parse(&grammar, input, loc, &mut sink).unwrap();
    (parsed, sink)
}

#[test]
fn auxiliary_token_reader_consumes_and_rewinds_typed_values() {
    let mut reader = TokenReader::new(b"foo 0xff -7 42u 4000000000 -0.25f 1e3 \"two words\" ,");
    assert!(reader.look_ahead(b"foo"));
    assert_eq!(reader.next_token(1).kind, TokenType::IntLiteral);
    assert_eq!(reader.read_word().unwrap().as_slice(), b"foo");
    assert_eq!(reader.read_int().unwrap(), 255);
    reader.back(1);
    assert_eq!(reader.read_uint().unwrap(), 255);
    assert_eq!(reader.read_int().unwrap(), -7);
    assert_eq!(reader.read_int().unwrap(), 42);
    assert_eq!(reader.read_uint().unwrap(), 4_000_000_000);
    assert_eq!(reader.read_float().unwrap(), -0.25);
    assert_eq!(reader.read_double().unwrap(), 1_000.0);
    assert_eq!(
        reader.read_string_literal().unwrap().as_slice(),
        b"two words"
    );
    assert!(reader.advance_if_type(TokenType::Comma));
    assert!(reader.is_end());
    assert_eq!(reader.next_token(0).kind, TokenType::Unknown);
    assert_eq!(
        reader.read_token().unwrap_err().0.as_slice(),
        b"Unexpected ending."
    );

    let mut reader = TokenReader::new(b"x ( y )");
    assert_eq!(
        reader
            .read_type(TokenType::LParent)
            .unwrap_err()
            .0
            .as_slice(),
        b"Text parsing error: unexpected 'x'."
    );
    assert!(reader.advance_if(b"x"));
    assert!(reader.read_type(TokenType::LParent).unwrap());
    assert_eq!(reader.read_text(b"y").unwrap().as_slice(), b"y");
    assert!(reader.read_matching_token(TokenType::RParent).is_ok());

    let mut reader = TokenReader::new(b"\"(\0tail\" \"foo\0tail\"");
    assert!(reader.advance_if(b"("));
    assert_eq!(
        reader.read_text(b"foo\0ignored").unwrap().as_slice(),
        b"foo\0tail"
    );

    assert_eq!(
        split(b",a,,b,,,", b',').collect::<Vec<_>>(),
        [b"a".as_slice(), b"b".as_slice()]
    );
}

#[test]
fn snippet_parses_extended_opcodes_typed_constants_and_storage_classes() {
    assert_eq!(lookup_glsl_std_450(b"Round"), Some(1));
    assert_eq!(lookup_glsl_std_450(b"NClamp"), Some(81));
    assert_eq!(lookup_glsl_std_450(b"GLSLstd450Round"), None);
    assert_eq!(lookup_glsl_std_450(b"round"), None);

    let (parsed, sink) = parse(COMPLEX_SNIPPET);
    assert_eq!(sink.error_count(), 0);
    let parsed = parsed.unwrap();
    assert_eq!(parsed.result_storage_class, 12);
    assert_eq!(parsed.used_ptr_result_type_storage_classes.len(), 2);
    assert!(parsed.used_ptr_result_type_storage_classes.contains(&2));
    assert!(parsed.used_ptr_result_type_storage_classes.contains(&12));
    assert_eq!(parsed.instructions.len(), 5);
    assert_eq!(parsed.instructions[1].operands[3].content, 4);
    assert_eq!(
        parsed.instructions[1].operands[5].kind,
        AsmOperandType::InstReference
    );
    assert_eq!(parsed.instructions[1].operands[5].content, 0);
    assert_eq!(
        parsed.instructions[2].operands[3].kind,
        AsmOperandType::FloatIntegerSelection
    );
    assert_eq!(
        parsed.instructions[2].operands[4].kind,
        AsmOperandType::FloatUnsignedSignedSelection
    );
    assert_eq!(parsed.instructions[3].operands[4].content, 16);
    assert_eq!(parsed.constants[0].kind, AsmType::Float2);
    assert_eq!(parsed.constants[0].float_values[0].to_bits(), 0x8000_0000);
    assert_eq!(parsed.constants[0].float_values[1], 1.25);
    assert_eq!(parsed.constants[1].int_values, [10, 7, 0, 0]);
}

#[test]
fn snippet_reports_each_failure_with_the_original_diagnostic_code() {
    for (input, code) in [
        (b"OpNop %missing".as_slice(), "29001"),
        (b"OpNop bogusOperand".as_slice(), "29002"),
        (b"UnknownInstruction".as_slice(), "29000"),
        (
            b"OpExtInst resultType resultId glsl450 UnknownExt".as_slice(),
            "29000",
        ),
        (b"OpNop const(uint, 1, 2, 3, 4, 5)".as_slice(), "29000"),
    ] {
        let (parsed, sink) = parse(input);
        assert!(parsed.is_none());
        assert_eq!(sink.error_count(), 1);
        let diagnostics = String::from_utf8_lossy(sink.output());
        assert!(diagnostics.contains(code), "{diagnostics}");
        assert!(diagnostics.contains("snippet.txt"), "{diagnostics}");
    }
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{
        env,
        fmt::Write as _,
        fs,
        io::Write as _,
        path::PathBuf,
        process::{Command, Output, Stdio},
    };

    use super::*;
    use rslang::token_reader::tokenize_text;

    fn native(mode: &str, input: &[u8]) -> Output {
        let mut child = Command::new(env::var_os("SLANG_GENERATED_DIAGNOSTICS_PROBE").unwrap())
            .args(["spirv", mode])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    fn hex(bytes: &[u8]) -> String {
        let mut hex = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            write!(hex, "{byte:02x}").unwrap();
        }
        hex
    }

    #[test]
    #[ignore = "requires the pinned C++ tokenizer probe"]
    fn tokens_and_positions_match_pinned_slang() {
        let cases: &[&[u8]] = &[
            b"",
            b"ident_a _ ext3 0xFF 0Xf 6u 1. .0005 1.55f 1.0h 4e-2 1.e+3h 2e+0f 9e--2 5.2x 12xFF",
            b".3 .4\n  .5\nidentifier \n.6 +.7",
            b"A(+=->--++-:?>=!=\\) // skip\r\n   2%/* nested /* marker */\t0",
            b"<> <= >= <=> >>= <<= << >> + ++ += - -- -= -> * *= / /= % %= ! != = == & && &= | || |= ^ ^= ~ () [] {} : :: ? # ## ; , . @",
            b"#;id ##=id #;;id ##=;id ###+id",
            b"\"quoted\\n\\r\\s\\b\\t\\q\\\\\\\"\" '\\n' 'M' \"a\nb\"",
            b"\nA\rB\r\nC\xc2\xa0D\x0bE\0F\xffG /* missing end",
            b"\"unterminated",
            b"'unterminated",
            b"A 'end with escape\\",
        ];
        for input in cases {
            let output = native("token", input);
            let mut actual = String::new();
            for token in tokenize_text(b"snippet.txt", input) {
                writeln!(
                    actual,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    token.kind as i32,
                    token.flags,
                    token.position.line,
                    token.position.column,
                    token.position.offset,
                    hex(&token.position.file_name),
                    hex(&token.content),
                )
                .unwrap();
            }
            assert_eq!(
                actual,
                String::from_utf8(output.stdout).unwrap(),
                "{input:?}"
            );
        }
    }

    #[test]
    #[ignore = "requires the generated lookup from pinned Slang"]
    fn glsl_names_match_the_native_generated_table() {
        let header =
            include_str!("../external/spirv-headers/include/spirv/unified1/GLSL.std.450.h");
        let mut names: Vec<_> = header
            .lines()
            .filter_map(|line| line.trim().strip_prefix("GLSLstd450"))
            .map(|line| line.split(['=', ',']).next().unwrap().trim())
            .filter(|name| !name.is_empty())
            .collect();
        names.extend([
            "",
            "NClamp",
            "nClamp",
            "GLSLstd450Round",
            "unknown",
            "Round\0",
        ]);
        let mut input = names.join("\n").into_bytes();
        input.push(b'\n');
        let output = native("glsl", &input);
        let mut actual = String::new();
        for name in names {
            write!(actual, "{}", hex(name.as_bytes())).unwrap();
            if let Some(opcode) = lookup_glsl_std_450(name.as_bytes()) {
                write!(actual, "\t{opcode}").unwrap();
            }
            actual.push('\n');
        }
        assert_eq!(actual, String::from_utf8(output.stdout).unwrap());
    }

    fn snapshot(parsed: Option<&SpvSnippet>, errors: i32) -> String {
        let mut text = format!("parse\t{}\t{errors}\n", u8::from(parsed.is_some()));
        if let Some(parsed) = parsed {
            writeln!(text, "storage\t{}", parsed.result_storage_class).unwrap();
            for class in &parsed.used_ptr_result_type_storage_classes {
                writeln!(text, "pointer\t{class}").unwrap();
            }
            for instruction in &parsed.instructions {
                writeln!(text, "op\t{}", instruction.opcode).unwrap();
                for operand in &instruction.operands {
                    writeln!(
                        text,
                        "arg\t{}\t{}\t{}\t{}",
                        operand.kind as i32, operand.content, operand.content2, operand.content3
                    )
                    .unwrap();
                }
            }
            for constant in &parsed.constants {
                write!(text, "constant\t{}", constant.kind as u32).unwrap();
                for value in constant.int_values {
                    write!(text, "\t{value}").unwrap();
                }
                for value in constant.float_values {
                    write!(text, "\t{}", value.to_bits()).unwrap();
                }
                writeln!(text, "\t{}", constant.hash_code()).unwrap();
            }
        }
        text
    }

    fn upstream_snippet(name: &str) -> Vec<u8> {
        let root = PathBuf::from(env::var_os("SLANG_TEST_ROOT").unwrap());
        let fixture = fs::read_to_string(root.join("spirv").join(name)).unwrap();
        fixture
            .split_once("__target_intrinsic(spirv, \"")
            .unwrap()
            .1
            .split_once('\x22')
            .unwrap()
            .0
            .as_bytes()
            .to_vec()
    }

    #[test]
    #[ignore = "requires pinned Slang snippet parser and diagnostic fixtures"]
    fn snippets_and_diagnostics_match_native() {
        let bad_operand = upstream_snippet("snippet-parse-error-bad-operand.slang");
        let undefined_id = upstream_snippet("snippet-parse-error-undefined-ref.slang");
        let const_overflow = upstream_snippet("snippet-parse-error-const-overflow.slang");
        let inputs: &[&[u8]] = &[
            b"",
            COMPLEX_SNIPPET,
            b"*Unknown OpNop resultType*Unknown resultType resultId; OpNop",
            b"OpNop resultType*StorageBuffer resultType*Uniform resultType*StorageBuffer",
            b"%self = OpNop %self; %self = OpNop %self",
            b"OpNop const(uint, 0xffffffff, 2147483648, ScopeDevice|MemorySemanticsWorkgroupMemoryMask)",
            b"OpExtInst glsl450 fi(Floor, InvalidNestedName);",
            b"OpNop fi(1, 2) fus(3, 4, 5)",
            b"OpNop _type \"(\0tail\" uint \")\"",
            b"OpNop 31; UnknownInstruction",
            &const_overflow,
            b"OpNop const(uint, UnknownEnum)",
            b"OpNop const(float, -1.5h)",
            b"OpNop resultType*;",
            &bad_operand,
            &undefined_id,
        ];
        for input in inputs {
            let output = native("snippet", input);
            let (parsed, sink) = parse(input);
            let actual = snapshot(parsed.as_ref(), sink.error_count());
            assert_eq!(
                actual,
                String::from_utf8(output.stdout).unwrap(),
                "{input:?}"
            );
            assert_eq!(sink.output(), output.stderr, "{input:?}");
        }
    }
}
