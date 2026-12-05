use std::{
    env,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
    sync::Arc,
};

use rslang::{
    diagnostic_sink::DiagnosticSink,
    include_system::{FAIL, OK},
    json_lexer::{JsonLexer, JsonTokenType},
    json_native::{
        Conversion, ConversionError, FieldDefault, JsonRecord, JsonToNative, NativeOptional,
        NativeString, NativeToJson, RecordSchema,
    },
    json_parser::{IndentationStyle, JsonWriter, parse_json},
    json_source_map_util as source_map_json,
    json_value::{CONVERT_LEXEMES, JsonBuilder, JsonContainer, JsonType, JsonValue},
    source_loc::{PathInfo, SourceLoc, SourceManager},
    source_map::SourceMap,
    string_slice_pool::Handle,
};

fn hex(bytes: &[u8]) -> String {
    let mut output = String::new();
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

fn status<T>(result: &Conversion<T>) -> i32 {
    match result {
        Ok(_) => OK,
        Err(ConversionError::Status(code)) => *code,
        Err(ConversionError::Abort(error)) => panic!("{error:?}"),
    }
}

fn print_value(output: &mut String, container: &JsonContainer, value: &JsonValue) {
    for style in [IndentationStyle::Allman, IndentationStyle::Knr] {
        let mut writer = JsonWriter::new(style, 7);
        container.traverse_recursively(value, &mut writer);
        writeln!(output, "json\t{}", hex(writer.builder())).unwrap();
    }
}

fn print_mapping(output: &mut String, map: &SourceMap) {
    writeln!(output, "map\t{}\t{}", hex(&map.file), hex(&map.source_root)).unwrap();
    for handles in [&map.sources, &map.sources_content, &map.names] {
        write!(output, "{}", handles.len()).unwrap();
        for &handle in handles {
            if handle == Handle::NULL {
                output.push_str("\t-");
            } else {
                write!(output, "\t{}", hex(map.slice_pool.get(handle).unwrap())).unwrap();
            }
        }
        output.push('\n');
    }
    output.push_str("starts");
    for start in &map.line_starts {
        write!(output, "\t{start}").unwrap();
    }
    output.push('\n');
    for entry in &map.line_entries {
        writeln!(
            output,
            "entry\t{}\t{}\t{}\t{}\t{}",
            entry.generated_column,
            entry.source_file_index,
            entry.source_line,
            entry.source_column,
            entry.name_index,
        )
        .unwrap();
    }
}

struct Base {
    first: i32,
}

impl JsonRecord for Base {
    fn json_schema() -> RecordSchema<Self> {
        RecordSchema::<Self>::new(b"Base").field(b"first", None, |s| &s.first, |s| &mut s.first)
    }
}

struct Child {
    value: i32,
}

impl Default for Child {
    fn default() -> Self {
        Self { value: 7 }
    }
}

impl JsonRecord for Child {
    fn json_schema() -> RecordSchema<Self> {
        RecordSchema::<Self>::new(b"Child").field(
            b"value",
            Some(FieldDefault::Normal),
            |s| &s.value,
            |s| &mut s.value,
        )
    }
}

struct Record {
    base: Base,
    field: NativeString,
    maybe: NativeOptional<i32>,
    one: i32,
    values: Vec<i32>,
    fixed: [i32; 2],
    raw: JsonValue,
    direct: Child,
    children: Vec<Child>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            base: Base { first: -8 },
            field: NativeString::default(),
            maybe: 17.into(),
            one: 1,
            values: vec![42],
            fixed: [-2, -3],
            raw: JsonValue::default(),
            direct: Child::default(),
            children: Vec::new(),
        }
    }
}

impl JsonRecord for Record {
    fn json_schema() -> RecordSchema<Self> {
        RecordSchema::<Self>::new(b"Record")
            .with_base(|s| &s.base, |s| &mut s.base)
            .field(b"field", None, |s| &s.field, |s| &mut s.field)
            .field(
                b"maybe",
                Some(FieldDefault::Normal),
                |s| &s.maybe,
                |s| &mut s.maybe,
            )
            .field(b"one", Some(FieldDefault::One), |s| &s.one, |s| &mut s.one)
            .field(b"values", None, |s| &s.values, |s| &mut s.values)
            .field(b"fixed", None, |s| &s.fixed, |s| &mut s.fixed)
            .field(b"raw", None, |s| &s.raw, |s| &mut s.raw)
            .field(
                b"direct",
                Some(FieldDefault::Normal),
                |s| &s.direct,
                |s| &mut s.direct,
            )
            .field(
                b"children",
                Some(FieldDefault::Normal),
                |s| &s.children,
                |s| &mut s.children,
            )
    }
}

fn rust_result(mode: char, bytes: &[u8]) -> String {
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    sink.set_flags(0);
    let mut container = JsonContainer::new(Some(manager.clone()));
    let file = manager.create_source_file_with_string(PathInfo::default(), bytes);
    let view = manager.create_source_view(file, None, SourceLoc::default());
    let mut lexer = JsonLexer::new(&view, &mut sink).unwrap();
    let mut output = String::new();
    if mode == 'l' {
        loop {
            let token = lexer.peek();
            writeln!(
                output,
                "{}\t{}\t{}\t{}",
                token.kind as i32,
                token.location.raw(),
                token.length,
                hex(lexer.peek_lexeme()),
            )
            .unwrap();
            if matches!(
                token.kind,
                JsonTokenType::Invalid | JsonTokenType::EndOfFile
            ) {
                break;
            }
            lexer.advance(&mut sink).unwrap();
        }
    } else {
        let (parsed, root) = {
            let flags = if mode == 'v' { CONVERT_LEXEMES } else { 0 };
            let mut builder = JsonBuilder::new(&mut container, flags);
            let parsed = parse_json(&mut lexer, &mut builder, &mut sink).unwrap();
            (parsed, builder.root().clone())
        };
        writeln!(output, "parse\t{}", if parsed { OK } else { FAIL }).unwrap();
        if parsed {
            match mode {
                'm' => {
                    let mut map = SourceMap::default();
                    let decoded =
                        source_map_json::decode(&mut container, &root, &mut sink, &mut map);
                    writeln!(output, "decode\t{}", status(&decoded)).unwrap();
                    if decoded.is_ok() {
                        print_mapping(&mut output, &map);
                        let encoded = source_map_json::encode(&map, &mut container, &mut sink);
                        writeln!(output, "encode\t{}", status(&encoded)).unwrap();
                        if let Ok(value) = encoded {
                            print_value(&mut output, &container, &value);
                        }
                    }
                }
                'n' | 'a' => {
                    let mut reader = JsonToNative {
                        container: &mut container,
                        sink: &mut sink,
                    };
                    let mut record = Record::default();
                    let result = if mode == 'n' {
                        reader.convert(&root, &mut record)
                    } else {
                        reader.convert_array_to_struct(&root, &mut record)
                    };
                    writeln!(output, "convert\t{}", status(&result)).unwrap();
                    if result.is_ok() {
                        let mut writer = NativeToJson {
                            container: &mut container,
                            sink: &mut sink,
                        };
                        let object = writer.convert(&record);
                        let array = writer.convert_struct_to_array(&record);
                        writeln!(
                            output,
                            "convert-back\t{}\t{}",
                            status(&object),
                            status(&array)
                        )
                        .unwrap();
                        if let Ok(value) = object {
                            print_value(&mut output, &container, &value);
                        }
                        if let Ok(value) = array {
                            print_value(&mut output, &container, &value);
                        }
                    }
                }
                _ => print_value(&mut output, &container, &root),
            }
        }
    }
    writeln!(
        output,
        "diagnostics\t{}\t{}",
        sink.error_count(),
        hex(sink.output())
    )
    .unwrap();
    output
}

const ORIGINAL_MAP: &[u8] = br#"{
    "version": 3, "file": "out.js", "sourceRoot": "", "sources": ["foo.js", "bar.js"],
    "sourcesContent": [null, null], "names": ["src", "maps", "are", "fun"],
    "mappings": "A,AAAB;;ABCEG;"
}"#;

#[test]
#[ignore = "requires the pinned Slang JSON and source map probe built by GitHub Actions"]
fn matches_pinned_json_and_source_maps() {
    let cases: &[(char, &[u8])] = &[
        ('l', b" \tfalse\r\nnull true -7 013, 1.77 -0.42E+5 -.4"),
        ('l', br#"// first comment
            [0,-0, 20,"escaped\n\uD800", "unknown\q"]"#),
        ('l', b"/*the rest of this line*/ null\r\n123"),
        ('l', b"  // previous scan starts in whitespace\n true"),
        // The odd byte length prevents Slang's BOM-less UTF-16 heuristic.
        ('l', b"123\0trailing!"),
        ('l', br#""bad\u13x5""#),
        ('l', b"2.e+9"),
        ('l', b"-18e+"),
        ('l', b"tru"),
        ('l', b"\"unterminated"),
        ('l', b""),
        ('j', br#"{"b":[1,2,3,45,678,false],"a":"\uD83D\uDE0A","b":["x", null,{},[1,2]]}"#),
        ('j', br#"[{"value":"\u00e9"},true,4.500e-2,["a","b","c","d"],{"x": {}}]"#),
        ('j', b"\"embedded\nnewline\""),
        ('j', b"[1,]"),
        ('j', br#"{"foo": 1,}"#),
        ('j', b"truefalse"),
        ('v', br#"{"numeric":4.500e-2,"bytes":"\uD83D\uDE0A \uD800","path":"/a/~b","max":9223372036854775807}"#),
        ('m', ORIGINAL_MAP),
        ('m', br#"{"version":3,"file":"a","sources":["src","alt"],"sourcesContent":[42,"", "discarded"],"sourceRoot":"/tmp/","names":["n0","n1"],"mappings":"A,CCCCC,CDDDD;;A,A;"}"#),
        ('m', br#"{"version":7,"file":"","sources":[],"mappings":""}"#),
        ('m', br#"{"version":3,"file":"name","sources":["input"],"names":["n0","n1","n2"],"mappings":"AAAAE,C;;;;"}"#),
        ('m', br#"{"version":3,"file":"","sources":[],"mappings":"A,AA"}"#),
        ('m', br#"{"version":3,"file":"","sources":[],"mappings":"A!"}"#),
        ('m', br#"{"version":3,"file":"","sources":[],"mappings":"\u0000"}"#),
        ('m', br#"{"file":"","sources":[],"mappings":""}"#),
        ('m', br#"{"version":3,"file":"","sources":[],"mappings":"A","extra":0}"#),
        ('n', br#"{"first":7,"field":"Hi","maybe":null,"values":null,"fixed":[-1,20],"raw":{"hello":"world"}}"#),
        ('n', br#"{"first":7,"field":null,"maybe":-12,"one":3,"values":[1,2],"fixed":[7,8],"raw":[null],"extra":0}"#),
        ('n', br#"{"first":7,"field":"","one":2,"values":[],"fixed":[1,2,3],"raw":0}"#),
        ('n', br#"{"first":7,"field":"","fixed":[7,8],"raw":0}"#),
        ('n', br#"{"first":7,"field":"defaults","values":[],"fixed":[0,0],"raw":null,"direct":{},"children":[{},{"value":7}]}"#),
        ('a', br#"[-5,"at\u00e9",123,1,[2,3,4],[8,-9],{"raw":[]},{},[{}]]"#),
        ('a', br#"[-5,"at\u00e9"]"#),
    ];
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("native probe");
    let mut failures = Vec::new();
    for &(mode, bytes) in cases {
        let mut native = Command::new(&probe)
            .arg("json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = if bytes.is_empty() {
            "-".to_owned()
        } else {
            hex(bytes)
        };
        writeln!(native.stdin.take().unwrap(), "{mode} {input}").unwrap();
        let native = native.wait_with_output().unwrap();
        if !native.status.success() {
            failures.push(format!(
                "operation {mode}, input {input}: native probe {}: {}",
                native.status,
                String::from_utf8_lossy(&native.stderr)
            ));
            continue;
        }
        let rust = rust_result(mode, bytes);
        let native = String::from_utf8(native.stdout).unwrap();
        if rust != native {
            failures.push(format!(
                "operation {mode}, input {input}\nRust: {rust:?}\nSlang: {native:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn source_map_blob_round_trip() {
    let mut original = SourceMap::default();
    source_map_json::read(Arc::from(ORIGINAL_MAP), &mut original).unwrap();
    let blob = source_map_json::write(&original).unwrap();
    let mut restored = SourceMap::default();
    source_map_json::read(blob, &mut restored).unwrap();
    assert!(original.equals(&restored));
    assert_eq!(restored.line_starts, [0, 2, 2, 3]);
    assert_eq!(restored.source_file_name(1), Some(b"bar.js".as_slice()));
}

#[test]
fn malformed_input_attaches_a_character_and_short_arrays_fail_cleanly() {
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    let source = manager.create_source_file_with_string(PathInfo::default(), b"@");
    let view = manager.create_source_view(source, None, SourceLoc::default());
    let lexer = JsonLexer::new(&view, &mut sink).unwrap();
    assert_eq!(lexer.peek_type(), JsonTokenType::Invalid);
    assert!(
        sink.output()
            .windows(b"unexpected character '@'".len())
            .any(|part| part == b"unexpected character '@'")
    );

    let mut container = JsonContainer::new(None);
    let input = container.create_array(
        &[JsonValue::integer(5, SourceLoc::default())],
        SourceLoc::default(),
    );
    let mut fixed = [1i32, 2i32];
    assert!(
        JsonToNative {
            container: &mut container,
            sink: &mut sink
        }
        .convert(&input, &mut fixed)
        .is_err()
    );
    assert_eq!(fixed, [1, 2]);
}

#[test]
fn detaching_json_preserves_numeric_lexemes_and_clears_locations() {
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), None);
    let source =
        manager.create_source_file_with_string(PathInfo::default(), br#"{"a":[-7,0.25,"str"]}"#);
    let view = manager.create_source_view(source, None, SourceLoc::default());
    let mut lexer = JsonLexer::new(&view, &mut sink).unwrap();
    let mut container = JsonContainer::new(Some(manager));
    let mut root = {
        let mut builder = JsonBuilder::new(&mut container, 0);
        assert!(parse_json(&mut lexer, &mut builder, &mut sink).unwrap());
        builder.root().clone()
    };
    container.clear_source_manager_dependency(std::slice::from_mut(&mut root));
    assert!(container.source_manager().is_none());
    let pair = &container.get_object(&root)[0];
    let entries = container.get_array(&pair.value);
    assert_eq!(pair.key_location, SourceLoc::default());
    assert_eq!(entries[0].value_type(), JsonType::IntegerValue);
    assert_eq!(entries[0].as_integer(), -7);
    assert_eq!(entries[1].as_float(), 0.25);
    assert!(container.strings_equal(&entries[2], b"str"));
    assert!(entries.iter().all(|entry| !entry.location.is_valid()));
}
