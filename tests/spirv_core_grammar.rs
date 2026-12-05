use std::sync::Arc;

use rslang::{
    diagnostic_sink::DiagnosticSink,
    source_loc::{PathInfo, SourceLoc, SourceManager},
    spirv_core_grammar::{OpClass, SpirvCoreGrammarInfo},
};

const PINNED_GRAMMAR: &[u8] =
    include_bytes!("../external/spirv-headers/include/spirv/unified1/spirv.core.grammar.json");

fn parse(input: &[u8]) -> (Option<SpirvCoreGrammarInfo>, DiagnosticSink) {
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"grammar.json".to_vec()), input);
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let mut sink = DiagnosticSink::new(Some(sources), None);
    let grammar = SpirvCoreGrammarInfo::load_from_json(&view, &mut sink).unwrap();
    (grammar, sink)
}

#[test]
fn embedded_grammar_shares_the_pinned_tables_and_releases_its_root_reference() {
    let (dynamic, sink) = parse(PINNED_GRAMMAR);
    assert_eq!(sink.error_count(), 0);
    let dynamic = dynamic.unwrap();
    let embedded = SpirvCoreGrammarInfo::get_embedded_version().unwrap();
    assert!(Arc::ptr_eq(
        &embedded,
        &SpirvCoreGrammarInfo::get_embedded_version().unwrap(),
    ));
    assert_eq!(embedded.opcodes, dynamic.opcodes);
    assert_eq!(embedded.capabilities, dynamic.capabilities);
    assert_eq!(
        embedded.all_enums_with_type_prefix,
        dynamic.all_enums_with_type_prefix
    );
    assert_eq!(embedded.all_enums, dynamic.all_enums);
    assert_eq!(embedded.all_enum_names, dynamic.all_enum_names);
    assert_eq!(embedded.op_infos, dynamic.op_infos);
    assert_eq!(embedded.op_names, dynamic.op_names);
    assert_eq!(embedded.operand_kinds, dynamic.operand_kinds);
    assert_eq!(embedded.operand_kind_names, dynamic.operand_kind_names);
    assert_eq!(
        embedded.operand_kind_underneath_ids,
        dynamic.operand_kind_underneath_ids
    );

    let result_type = dynamic.operand_kinds[b"IdResultType".as_slice()];
    let op_constant = dynamic.opcodes[b"OpConstant".as_slice()];
    let constant = &dynamic.op_infos[&op_constant];
    assert_eq!(constant.class, OpClass::ConstantCreation);
    assert_eq!(constant.result_type_index, 0);
    assert_eq!(constant.result_id_index, 1);
    assert_eq!(constant.operand_types[0], result_type);
    let id_semantics = embedded.operand_kinds[b"IdMemorySemantics".as_slice()];
    let semantics = embedded.operand_kinds[b"MemorySemantics".as_slice()];
    assert_eq!(
        embedded.operand_kind_underneath_ids[&id_semantics],
        semantics
    );

    SpirvCoreGrammarInfo::free_embedded_grammar_info();
    assert!(SpirvCoreGrammarInfo::get_embedded_version().is_none());
    assert_eq!(embedded.opcodes.get(b"OpNop".as_slice()), Some(&0));
}

const ALIAS_GRAMMAR: &[u8] = br#"{
  "instruction_printing_class": [{"tag":"Type-Declaration"}],
  "instructions": [
    {"opname":"OpNew","class":"Type-Declaration","opcode":35,"aliases":["OpNewAlias"],
     "operands":[{"kind":"IdResult"},{"kind":"ImageOperands","quantifier":"?"}]},
    {"opname":"OpRenamed","class":"Debug","opcode":35,"operands":[{"kind":"Mem"}]},
    {"opname":"OpZero","class":"Arithmetic","opcode":0,"operands":null},
    {"opname":"OpTruncated","class":"Arithmetic","opcode":42.75},
    {"opname":"OpBoolean","class":"Arithmetic","opcode":true}
  ],
  "operand_kinds": [
    {"category":"Id","kind":"IdResult"},
    {"category":"ValueEnum","kind":"Capability",
     "enumerants":[{"enumerant":"One","value":"0x20","aliases":["First"]},
                   {"enumerant":"Same","value":32}]},
    {"category":"ValueEnum","kind":"Mem","enumerants":[{"enumerant":"Memory","value":2}]},
    {"category":"Id","kind":"IdMem"},
    {"category":"BitEnum","kind":"ImageOperands"}
  ],
  "unrecognized_metadata": "ignored"
}"#;

const DUPLICATE_GRAMMAR: &[u8] = br#"{
  "instruction_printing_class": [],
  "instructions": [
    {"opname":"OpDuplicate","class":"Other","opcode":3},
    {"opname":"OpDuplicate","class":"Other","opcode":4}
  ],
  "operand_kinds": []
}"#;

const MALFORMED_GRAMMAR: &[u8] = br#"{
  "instruction_printing_class": [],
  "instructions": [
    {"opname":"OpBad","class":"Arithmetic","opcode":35,
     "operands":[{"kind":"Mem","quantifier":"*"},{"kind":"Mem"},
                 {"kind":"Unknown"},{"kind":"Mem","quantifier":"!"}]}
  ],
  "operand_kinds": [
    {"category":"BitEnum","kind":"Mem","enumerants":[
      {"enumerant":"Bad","value":"confused"},{"enumerant":"Wrong","value":null}
    ]}
  ]
}"#;

#[test]
fn grammar_retains_the_first_spelling_and_reports_invalid_metadata() {
    let (grammar, sink) = parse(ALIAS_GRAMMAR);
    assert_eq!(sink.error_count(), 0);
    let grammar = grammar.unwrap();
    assert_eq!(grammar.opcodes.get(b"OpNewAlias".as_slice()), Some(&35));
    assert_eq!(grammar.opcodes.get(b"OpRenamed".as_slice()), Some(&35));
    assert_eq!(grammar.opcodes.get(b"OpTruncated".as_slice()), Some(&42));
    assert_eq!(grammar.opcodes.get(b"OpBoolean".as_slice()), Some(&1));
    assert_eq!(grammar.op_names[&35].as_slice(), b"OpNew");
    let info = &grammar.op_infos[&35];
    assert_eq!(info.class, OpClass::TypeDeclaration);
    assert_eq!(info.result_type_index, -1);
    assert_eq!(info.result_id_index, 0);
    assert_eq!(info.min_operand_count, 1);
    assert_eq!(info.max_operand_count, u16::MAX);

    let capability = grammar.operand_kinds[b"Capability".as_slice()];
    assert_eq!(grammar.capabilities.get(b"First".as_slice()), Some(&32));
    assert_eq!(grammar.all_enum_names[&(capability, 32)].as_slice(), b"One");
    let (_, sink) = parse(MALFORMED_GRAMMAR);
    assert_eq!(sink.error_count(), 6);
    assert!(String::from_utf8_lossy(sink.output()).contains("error 29104"));
}

#[test]
fn duplicate_grammar_keys_follow_assertion_settings() {
    let result = std::panic::catch_unwind(|| parse(DUPLICATE_GRAMMAR));
    let ignore = std::env::var("SLANG_ASSERT").is_ok_and(|mode| {
        mode.eq_ignore_ascii_case("release-asserts-only")
            || mode.eq_ignore_ascii_case("release-assert-only")
    });
    if ignore {
        let (grammar, sink) = result.unwrap();
        assert_eq!(sink.error_count(), 0);
        assert_eq!(grammar.unwrap().opcodes[b"OpDuplicate".as_slice()], 3);
    } else {
        assert!(result.is_err());
    }
}

#[cfg(target_os = "linux")]
fn oversized_operand_list() -> Vec<u8> {
    let mut input = br#"{"instruction_printing_class":[],"instructions":[{"opname":"OpOversized","class":"Other","opcode":7,"operands":["#.to_vec();
    for index in 0..=u16::MAX {
        if index != 0 {
            input.push(b',');
        }
        input.extend_from_slice(br#"{"kind":"IdResult"}"#);
    }
    input.extend_from_slice(br#"]}],"operand_kinds":[{"category":"Id","kind":"IdResult"}]}"#);
    input
}

#[cfg(target_os = "linux")]
mod parity {
    use std::{
        env,
        fmt::Write as _,
        io::Write as _,
        process::{Command, Output, Stdio},
    };

    use super::*;

    fn name(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).unwrap()
    }

    fn native(input: &[u8], embedded: bool, assertions: Option<&str>) -> Output {
        let probe = env::var_os("RSLANG_SPIRV_GRAMMAR_PROBE").unwrap();
        let mut native = Command::new(probe);
        if embedded {
            native.arg("--embedded");
        }
        if let Some(assertions) = assertions {
            native.env("SLANG_ASSERT", assertions);
        } else {
            native.env_remove("SLANG_ASSERT");
        }
        let mut native = native
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        native.stdin.take().unwrap().write_all(input).unwrap();
        native.wait_with_output().unwrap()
    }

    fn snapshot(grammar: Option<&SpirvCoreGrammarInfo>, sink: &DiagnosticSink) -> String {
        let mut snapshot = format!(
            "load\t{}\t{}\n",
            u8::from(grammar.is_some()),
            sink.error_count()
        );
        let Some(grammar) = grammar else {
            return snapshot;
        };
        for (key, value) in &grammar.opcodes {
            writeln!(snapshot, "opcode\t{}\t{value}", name(key)).unwrap();
        }
        for (key, value) in &grammar.capabilities {
            writeln!(snapshot, "cap\t{}\t{value}", name(key)).unwrap();
        }
        for (key, value) in &grammar.all_enums_with_type_prefix {
            writeln!(snapshot, "prefix\t{}\t{value}", name(key)).unwrap();
        }
        for (kind, entries) in &grammar.all_enums {
            for (key, value) in entries {
                writeln!(snapshot, "enum\t{}\t{}\t{value}", kind.0, name(key)).unwrap();
            }
        }
        for (&(kind, key), value) in &grammar.all_enum_names {
            writeln!(snapshot, "enumName\t{}\t{key}\t{}", kind.0, name(value)).unwrap();
        }
        for (key, value) in &grammar.op_infos {
            write!(
                snapshot,
                "info\t{key}\t{}\t{}\t{}\t{}\t{}",
                value.class as i32,
                value.result_type_index,
                value.result_id_index,
                value.min_operand_count,
                value.max_operand_count,
            )
            .unwrap();
            for kind in &value.operand_types {
                write!(snapshot, "\t{}", kind.0).unwrap();
            }
            snapshot.push('\n');
        }
        for (key, value) in &grammar.op_names {
            writeln!(snapshot, "opName\t{key}\t{}", name(value)).unwrap();
        }
        for (key, kind) in &grammar.operand_kinds {
            writeln!(snapshot, "kind\t{}\t{}", name(key), kind.0).unwrap();
        }
        for (kind, value) in &grammar.operand_kind_names {
            writeln!(snapshot, "kindName\t{}\t{}", kind.0, name(value)).unwrap();
        }
        for (kind, value) in &grammar.operand_kind_underneath_ids {
            writeln!(snapshot, "underlying\t{}\t{}", kind.0, value.0).unwrap();
        }
        snapshot
    }

    #[test]
    #[ignore = "requires the pinned C++ SPIR-V grammar probe"]
    fn grammar_tables_and_diagnostics_match_pinned_dynamic_and_embedded_slang() {
        let oversized = oversized_operand_list();
        for (input, embedded) in [
            (PINNED_GRAMMAR, false),
            (PINNED_GRAMMAR, true),
            (ALIAS_GRAMMAR, false),
            (MALFORMED_GRAMMAR, false),
            (oversized.as_slice(), false),
            (
                b"{\"instruction_printing_class\": [], \"instructions\": []}".as_slice(),
                false,
            ),
        ] {
            let output = native(input, embedded, None);
            assert!(
                output.status.success(),
                "{:?} {:?}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );

            let (rust, sink) = parse(input);
            assert_eq!(
                String::from_utf8_lossy(sink.output()),
                String::from_utf8_lossy(&output.stderr)
            );
            let rust = snapshot(rust.as_ref(), &sink);
            let native = std::str::from_utf8(&output.stdout).unwrap();
            let sort_lines = |text: &str| {
                let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
                lines.sort_unstable();
                lines
            };
            let rust = sort_lines(&rust);
            let native = sort_lines(native);
            assert_eq!(rust.len(), native.len());
            if let Some((actual, expected)) = rust.iter().zip(&native).find(|(a, b)| a != b) {
                panic!("first grammar mismatch\nRust: {actual}\nSlang: {expected}");
            }
        }
    }

    #[test]
    #[ignore = "requires the pinned C++ SPIR-V grammar probe"]
    fn duplicate_name_assertion_modes_match_native() {
        let rejected = native(DUPLICATE_GRAMMAR, false, None);
        assert!(!rejected.status.success());
        assert!(
            String::from_utf8_lossy(&rejected.stderr)
                .contains("The key already exists in Dictionary.")
        );

        let assertions = "ReLeAsE-AsSeRtS-OnLy";
        let accepted = native(DUPLICATE_GRAMMAR, false, Some(assertions));
        assert!(accepted.status.success());
        assert!(String::from_utf8_lossy(&accepted.stdout).contains("opcode\tOpDuplicate\t3\n"));
        let rust = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "duplicate_grammar_keys_follow_assertion_settings",
            ])
            .env("SLANG_ASSERT", assertions)
            .output()
            .unwrap();
        assert!(
            rust.status.success(),
            "{}",
            String::from_utf8_lossy(&rust.stdout)
        );
        assert!(String::from_utf8_lossy(&rust.stdout).contains("running 1 test"));
    }
}
