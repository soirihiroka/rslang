use std::{env, fmt::Write as _, process::Command};

use rslang::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_impl::{Artifact, ArtifactKeep},
    blob::StringBlob,
    include_system::OK,
    profile::SourceLanguage,
    source_embed_util::{Options, SourceEmbedUtil, Style},
};

fn hex(out: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn source_embed_cases() -> String {
    let mut rows = String::new();
    for info in SourceEmbedUtil::style_infos() {
        write!(&mut rows, "{}:", info.value).unwrap();
        hex(&mut rows, info.names);
        rows.push(':');
        hex(&mut rows, info.description.unwrap_or_default());
        rows.push('\n');
    }

    let mut options = Options::default();
    for language in [SourceLanguage::C, SourceLanguage::CPP, SourceLanguage::HLSL] {
        options.language = language;
        write!(
            &mut rows,
            "{}:{}:",
            language as i32,
            u8::from(SourceEmbedUtil::is_supported(language)),
        )
        .unwrap();
        for path in [
            "", "a.h", "d/a.H", "d/a.hpp", "x.hxx", "foo.hh", "a.h++", "x.spv", "file", "a.zip/x",
            "a.",
        ] {
            hex(&mut rows, &SourceEmbedUtil::path(path.as_bytes(), &options));
            rows.push(',');
        }
        rows.push('\n');
    }

    let source = ArtifactDesc::new(ArtifactKind::Source, ArtifactPayload::HLSL);
    let spirv = ArtifactDesc::new(ArtifactKind::Executable, ArtifactPayload::SPIRV);
    let unknown = ArtifactDesc::new(ArtifactKind::BinaryFormat, ArtifactPayload::Unknown);
    let numeric = b"\xfe\x01\x02\x03\x04\x80\x06";
    for desc in [source, spirv, unknown] {
        writeln!(&mut rows, "{}", SourceEmbedUtil::default_style(desc) as i32).unwrap();
    }

    let mut verify =
        |desc, input: Option<&[u8]>, language, style, line_length, indent: &[u8], name: &[u8]| {
            let artifact = Artifact::new(desc);
            if let Some(bytes) = input {
                artifact.add_blob(StringBlob::create(bytes));
            }

            let options = Options {
                language,
                style,
                line_length,
                indent: indent.to_vec(),
                variable_name: name.to_vec(),
            };
            match SourceEmbedUtil::create_embedded(&artifact, &options) {
                Ok(Some(embedded)) => {
                    let blob = embedded.load_blob(ArtifactKeep::No).unwrap();
                    write!(&mut rows, "{OK}:1:{}:{OK}:", embedded.desc().packed()).unwrap();
                    hex(&mut rows, blob.buffer().unwrap_or_default());
                    rows.push('\n');
                }
                Ok(None) => writeln!(&mut rows, "{OK}:0").unwrap(),
                Err(status) => writeln!(&mut rows, "{status}:0").unwrap(),
            }
        };

    use SourceLanguage::{C, CPP, HLSL};
    verify(
        source,
        Some(b"alpha\r\nbeta\r\"gamma\t\n"),
        C,
        Style::Default,
        120,
        b"    ",
        b"",
    );
    verify(source, Some(b"x\n\nx"), CPP, Style::Text, 1, b"\t", b"rows");
    verify(source, Some(b""), CPP, Style::Text, 10, b"", b"");
    verify(
        source,
        Some(b"abcd"),
        CPP,
        Style::BinaryText,
        4,
        b"",
        b"text",
    );
    verify(source, Some(b"\x007"), CPP, Style::BinaryText, 5, b"", b"");
    verify(source, Some(numeric), C, Style::BinaryText, 2, b"  ", b"");
    for style in [
        Style::Default,
        Style::Text,
        Style::U8,
        Style::U16,
        Style::U32,
        Style::U64,
    ] {
        verify(spirv, Some(numeric), C, style, 22, b"  ", b"shader");
    }
    verify(unknown, Some(b""), CPP, Style::U16, 0, b"", b"");
    verify(
        unknown,
        Some(numeric),
        C,
        Style::U64,
        1,
        b"        ",
        b"wide",
    );
    verify(source, Some(b"unused"), C, Style::None, 20, b"", b"");
    verify(source, Some(b"unused"), C, Style::CountOf, 20, b"", b"");
    verify(source, Some(b"unused"), HLSL, Style::Default, 20, b"", b"");
    verify(source, None, C, Style::None, 20, b"", b"");

    rows
}

#[test]
#[ignore = "requires the source embed probe built from pinned Slang"]
fn source_embedding_matches_pinned_artifact_output() {
    let probe = env::var_os("SLANG_LEXER_PROBE").unwrap();
    let output = Command::new(probe).arg("source-embed").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let cpp = String::from_utf8(output.stdout).unwrap();
    let rust = source_embed_cases();
    assert_eq!(rust.lines().count(), cpp.lines().count());
    for (index, (actual, expected)) in rust.lines().zip(cpp.lines()).enumerate() {
        assert_eq!(actual, expected, "source embed case {}", index + 1);
    }
}

#[test]
fn binary_text_embedding_finishes_the_last_short_line() {
    let source = Artifact::new(ArtifactDesc::new(
        ArtifactKind::BinaryFormat,
        ArtifactPayload::Unknown,
    ));
    source.add_blob(StringBlob::create(b"abc"));
    let options = Options {
        style: Style::BinaryText,
        ..Options::default()
    };
    let output = SourceEmbedUtil::create_embedded(&source, &options)
        .unwrap()
        .unwrap();
    let blob = output.load_blob(ArtifactKeep::No).unwrap();
    assert_eq!(
        blob.buffer().unwrap(),
        b"const char data[] = \n    \"abc\"\n;\nconst size_t data_sizeInBytes = 3;\n\n"
    );
}
