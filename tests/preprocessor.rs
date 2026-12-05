use std::{
    env,
    fmt::Write,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::Arc,
};

use rslang::{
    diagnostic_sink::{DiagnosticSink, Emission, flag},
    include_system::{
        Blob, IncludeFileSystem, IncludeMode, IncludeSystem, NOT_FOUND, OK, PathType,
        SearchDirectory, SearchDirectoryList, SlangResult,
    },
    lexer::source_location_lexer,
    name::NamePool,
    preprocessor::{
        Preprocessor, PreprocessorContentAssistInfo, PreprocessorDesc, PreprocessorHandler,
        SourceLanguageDirective, preprocess_translation_unit_source,
    },
    source_loc::{PathInfo, SourceFileRef, SourceLocType, SourceManager},
};

fn path_from_bytes(path: &[u8]) -> &Path {
    Path::new(std::str::from_utf8(path).expect("UTF-8 fixture path"))
}

fn string_blob(path: &Path) -> Option<Blob> {
    let mut bytes = path.as_os_str().as_encoded_bytes().to_vec();
    bytes.push(0);
    Some(Arc::from(bytes))
}

struct TestFileSystem;

impl IncludeFileSystem for TestFileSystem {
    fn combined_path(
        &self,
        from_type: PathType,
        from: &[u8],
        path: &[u8],
    ) -> Result<Option<Blob>, SlangResult> {
        let from = path_from_bytes(from);
        let directory = match from_type {
            PathType::Directory => from,
            PathType::File => from.parent().unwrap_or(Path::new("")),
        };
        self.simplified_path(
            directory
                .join(path_from_bytes(path))
                .as_os_str()
                .as_encoded_bytes(),
        )
    }

    fn simplified_path(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        let portable_path: Vec<_> = path
            .iter()
            .map(|&byte| if byte == b'\\' { b'/' } else { byte })
            .collect();
        let mut result = PathBuf::new();
        for component in path_from_bytes(&portable_path).components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir if result.file_name().is_some_and(|name| name != "..") => {
                    result.pop();
                }
                _ => result.push(component),
            }
        }
        if result.as_os_str().is_empty() {
            result.push(".");
        }
        Ok(string_blob(&result))
    }

    fn path_type(&self, path: &[u8]) -> Result<PathType, SlangResult> {
        fs::metadata(path_from_bytes(path))
            .map_err(|_| NOT_FOUND)
            .map(|metadata| {
                if metadata.is_dir() {
                    PathType::Directory
                } else {
                    PathType::File
                }
            })
    }

    fn unique_identity(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        fs::canonicalize(path_from_bytes(path))
            .map_err(|_| NOT_FOUND)
            .map(|path| string_blob(&path))
    }

    fn load_file(&self, path: &[u8], out_blob: &mut Option<Blob>) -> SlangResult {
        match fs::read(path_from_bytes(path)) {
            Ok(bytes) => {
                *out_blob = Some(Arc::from(bytes));
                OK
            }
            Err(_) => NOT_FOUND,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

#[derive(Default)]
struct Handler(String);

impl PreprocessorHandler for Handler {
    fn handle_file_dependency(&mut self, file: &SourceFileRef) {
        let file = file.read().unwrap();
        writeln!(self.0, "dependency\t{}", hex(&file.path().found_path)).unwrap();
    }

    fn handle_end_of_translation_unit(
        &mut self,
        preprocessor: &mut Preprocessor<'_>,
    ) -> Emission<()> {
        if let Some((value, loc)) = preprocessor.find_macro_value(b"INSPECT")? {
            writeln!(self.0, "macro\t{}\t{}", loc.raw(), hex(&value)).unwrap();
        }
        Ok(())
    }
}

fn rust_output(paths: &[PathBuf]) -> String {
    let manager = SourceManager::new(None, None);
    let mut sink = DiagnosticSink::new(Some(manager.clone()), Some(source_location_lexer));
    sink.set_flag(flag::MACHINE_READABLE_DIAGNOSTICS);
    let mut names = NamePool::default();
    let mut assist = PreprocessorContentAssistInfo::default();
    let mut handler = Handler::default();
    let defines = [(b"FROM_COMMAND_LINE".to_vec(), b"312".to_vec())];
    let paths_to_search = SearchDirectoryList {
        parent: None,
        directories: vec![SearchDirectory {
            path: paths[0]
                .parent()
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec(),
        }],
    };
    let includes = IncludeSystem::new(Some(&paths_to_search), &TestFileSystem, Some(&manager));
    let mut output = String::new();

    for path in paths {
        let mut info = PathInfo::default();
        assert_eq!(
            includes.find_file(
                path.as_os_str().as_encoded_bytes(),
                b"",
                &mut info,
                IncludeMode::Quote
            ),
            OK
        );
        let mut blob = None;
        let mut file = None;
        assert_eq!(includes.load_file(&info, &mut blob, &mut file), OK);
        let desc = PreprocessorDesc {
            sink: &mut sink,
            names: &mut names,
            file_system: &TestFileSystem,
            source_manager: &manager,
            include_system: Some(&includes),
            defines: &defines,
            handler: Some(&mut handler),
            content_assist: Some(&mut assist),
        };
        let mut directive = SourceLanguageDirective::default();
        let mut version = 2018;
        let tokens =
            preprocess_translation_unit_source(file.unwrap(), desc, &mut directive, &mut version)
                .unwrap();

        output.push_str(&std::mem::take(&mut handler.0));
        writeln!(
            output,
            "language\t{}\t{}\t{}\t{version}",
            directive.language,
            directive.location.raw(),
            directive.slang_language_version,
        )
        .unwrap();
        for token in tokens.into_vec() {
            let location = token.loc;
            let human = manager.humane_loc(location, SourceLocType::Nominal);
            writeln!(
                output,
                "token\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                token.kind as u32,
                token.flags(),
                location.raw(),
                manager.absolute_location(location),
                human.line,
                human.column,
                hex(human.path.name()),
                hex(token.content()),
            )
            .unwrap();
        }
    }
    for definition in &assist.macro_definitions {
        write!(
            output,
            "definition\t{}\t{}",
            definition.location.raw(),
            hex(definition.name.text())
        )
        .unwrap();
        for parameter in &definition.parameters {
            write!(
                output,
                "\t{}\t{}",
                u8::from(parameter.variadic),
                hex(parameter.name.text())
            )
            .unwrap();
        }
        output.push('\n');
        for token in &definition.tokens {
            writeln!(
                output,
                "definition-token\t{}\t{}\t{}\t{}",
                token.kind as u32,
                token.flags(),
                token.loc.raw(),
                hex(token.content()),
            )
            .unwrap();
        }
    }
    for invocation in &assist.macro_invocations {
        writeln!(
            output,
            "invocation\t{}\t{}",
            invocation.location.raw(),
            hex(invocation.name.text())
        )
        .unwrap();
    }
    for include in &assist.file_includes {
        writeln!(
            output,
            "include\t{}\t{}\t{}",
            include.location.raw(),
            include.length,
            hex(&include.path)
        )
        .unwrap();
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

fn compare(paths: &[PathBuf]) {
    let native = Command::new(env::var_os("SLANG_PREPROCESSOR_PROBE").expect("native probe"))
        .args(paths)
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{paths:?}: native probe {}\n{}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let native = String::from_utf8(native.stdout).unwrap();
    let rust = rust_output(paths);
    for (index, (a, b)) in native.lines().zip(rust.lines()).enumerate() {
        assert_eq!(
            a,
            b,
            "{paths:?}, row {} (native left, Rust right)",
            index + 1
        );
    }
    assert_eq!(native.lines().count(), rust.lines().count(), "{paths:?}");
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/parity/preprocessor/fixtures")
        .join(name)
}

#[test]
fn active_branches_includes_and_location_mapping() {
    let output = rust_output(&[fixture("primary.slang")]);
    let tokens: Vec<_> = output
        .lines()
        .filter(|line| line.starts_with("token\t"))
        .map(|line| line.split('\t').next_back().unwrap())
        .collect();
    for spelling in [
        b"LIVE".as_slice(),
        b"312",
        b"QUOTED",
        b"SYSTEM",
        b"761",
        b"500",
    ] {
        assert!(
            tokens.contains(&hex(spelling).as_str()),
            "missing token {spelling:?}"
        );
    }
    assert_eq!(
        tokens
            .iter()
            .filter(|&&token| token == hex(b"QUOTED"))
            .count(),
        1
    );
    assert!(!tokens.contains(&hex(b"INACTIVE").as_str()));
    assert!(
        output
            .lines()
            .any(|line| line.starts_with("diagnostics\t0\t"))
    );
    assert!(
        output
            .lines()
            .any(|line| line.starts_with("macro\t") && line.ends_with(&hex(b"old token")))
    );
}

#[test]
#[ignore = "requires the pinned C++ preprocessor probe"]
fn compare_preprocessor_services() {
    compare(&[fixture("primary.slang"), fixture("secondary.slang")]);
    compare(&[fixture("malformed.slang")]);
    compare(&[fixture("resume-after-empty-macro.slang")]);
}

#[test]
#[ignore = "requires the pinned C++ preprocessor probe and Slang test checkout"]
fn compare_upstream_preprocessor_fixtures() {
    let root = PathBuf::from(env::var_os("SLANG_TEST_ROOT").expect("Slang test directory"));
    let paths = [
        "define-function-like.slang",
        "define-redefine.slang",
        "elif-eval.slang",
        "escaped-newlines.slang",
        "expected-token-errors.slang",
        "expected-token-in-directive.slang",
        "function-like-mutual-recursion.slang",
        "if-ignore.slang",
        "if-macro-token-paste.slang",
        "ifdef.slang",
        "include-angle-bracket.slang",
        "include-backslash-path.slang",
        "include-long-dotdot-chain.slang",
        "include-multiple.slang",
        "line-macro.slang",
        "line.slang",
        "paste-non-expansion.slang",
        "pragma-once.slang",
        "preproc-concat-1.slang",
        "preproc-concat-2.slang",
        "preproc-concat-3.slang",
        "preproc-concat-4.slang",
        "preproc-detail-1.slang",
        "preproc-detail-2.slang",
        "preproc-detail-3.slang",
        "preproc-pound-pound-1.slang",
        "preproc-pound-pound-2.slang",
        "preproc-stringify-1.slang",
        "recursive-macro.slang",
        "repeated-macro-expansion.slang",
        "special-macro-complex.slang",
        "special-macro-include.slang",
        "special-macro-multi-line.slang",
        "special-macro-redefine-function.slang",
        "special-macro-redefine-object.slang",
        "utf16_be_bom_crlf.slang",
        "utf16_le_bom_crlf.slang",
        "utf8_bom_crlf.slang",
        "warning.slang",
        "x-macro.slang",
    ];
    for path in paths {
        compare(&[root.join("preprocessor").join(path)]);
    }
}

#[test]
fn resumes_in_the_includer_when_next_token_expands_from_the_header() {
    let output = rust_output(&[fixture("resume-from-include.slang")]);
    assert!(
        output
            .lines()
            .any(|line| line.starts_with("token\t") && line.ends_with(&hex(b"761"))),
        "{output}"
    );
}
