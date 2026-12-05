// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-source-embed-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::io::Write as _;

use crate::{
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_impl::{Artifact, ArtifactKeep},
    blob::StringBlob,
    io::path_extension,
    name_value::NamesDescriptionValue,
    platform::NOT_IMPLEMENTED,
    profile::SourceLanguage,
    string_escape_util::EscapeStyle,
    string_util::lines,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum Style {
    None,
    #[default]
    Default,
    Text,
    BinaryText,
    U8,
    U16,
    U32,
    U64,
    CountOf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Options {
    pub style: Style,
    pub line_length: isize,
    pub language: SourceLanguage,
    pub variable_name: Vec<u8>,
    pub indent: Vec<u8>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            style: Style::Default,
            line_length: 120,
            language: SourceLanguage::C,
            variable_name: Vec::new(),
            indent: b"    ".to_vec(),
        }
    }
}

pub struct SourceEmbedUtil;

impl SourceEmbedUtil {
    pub fn style_infos() -> &'static [NamesDescriptionValue<'static>] {
        const fn info(
            style: Style,
            names: &'static [u8],
            description: &'static [u8],
        ) -> NamesDescriptionValue<'static> {
            NamesDescriptionValue {
                value: style as i32,
                names,
                description: Some(description),
            }
        }
        const VALUES: &[NamesDescriptionValue<'static>] = &[
            info(Style::None, b"none", b"No source level embedding"),
            info(Style::Default, b"default", b"The default embedding for the type to be embedded"),
            info(Style::Text, b"text", b"Embed as text. May change line endings. If output isn't text will use 'default'. Size will *not* contain terminating 0."),
            info(Style::BinaryText, b"binary-text", b"Embed as text assuming contents is binary. "),
            info(Style::U8, b"u8", b"Embed as unsigned bytes."),
            info(Style::U16, b"u16", b"Embed as uint16_t."),
            info(Style::U32, b"u32", b"Embed as uint32_t."),
            info(Style::U64, b"u64", b"Embed as uint64_t."),
        ];
        VALUES
    }

    pub const fn is_supported(language: SourceLanguage) -> bool {
        matches!(language, SourceLanguage::C | SourceLanguage::CPP)
    }

    pub fn path(path: &[u8], options: &Options) -> Vec<u8> {
        if !Self::is_supported(options.language) {
            return Vec::new();
        }
        let extension = path_extension(path);
        if path.is_empty() || matches!(extension, Some(b"h" | b"hpp" | b"hxx" | b"h++" | b"hh")) {
            return path.to_vec();
        }
        [path, b".h"].concat()
    }

    pub fn default_style(desc: ArtifactDesc) -> Style {
        if desc.is_text() {
            Style::Text
        } else if desc.kind.is_derived_from(ArtifactKind::CompileBinary)
            && desc.payload.is_derived_from(ArtifactPayload::SPIRV)
        {
            Style::U32
        } else {
            Style::U8
        }
    }

    pub fn create_embedded(
        artifact: &Artifact,
        options: &Options,
    ) -> Result<Option<Artifact>, i32> {
        if !Self::is_supported(options.language) {
            return Err(NOT_IMPLEMENTED);
        }

        let blob = artifact.load_blob(ArtifactKeep::No)?;
        let desc = artifact.desc();
        let style = match options.style {
            Style::Text if !desc.is_text() => Self::default_style(desc),
            Style::Default => Self::default_style(desc),
            style => style,
        };
        if style == Style::None {
            return Ok(None);
        }

        let name = if options.variable_name.is_empty() {
            b"data"
        } else {
            options.variable_name.as_slice()
        };
        let mut source = append_embedded_bytes(style, blob.buffer(), name, options)?;
        let payload = match options.language {
            SourceLanguage::C => ArtifactPayload::C,
            _ => ArtifactPayload::Cpp,
        };
        let artifact = Artifact::new(ArtifactDesc::new(ArtifactKind::Source, payload));
        artifact.add_blob(StringBlob::move_create(&mut source));
        Ok(Some(artifact))
    }
}

fn append_embedded_bytes(
    style: Style,
    data: Option<&[u8]>,
    name: &[u8],
    options: &Options,
) -> Result<Vec<u8>, i32> {
    let mut output = Vec::new();
    let mut size_in_bytes = data.map_or(0, |bytes| bytes.len());
    match style {
        Style::Text => {
            declaration(&mut output, b"char", name);
            let cpp = EscapeStyle::Cpp.handler().unwrap();
            size_in_bytes = 0;
            for line in data.into_iter().flat_map(lines) {
                output.extend_from_slice(&options.indent);
                output.push(b'"');
                cpp.append_escaped(line, &mut output).unwrap();
                output.extend_from_slice(b"\\n\"\n");
                size_in_bytes += line.len() + 1;
            }
            output.extend_from_slice(b";\n");
        }
        Style::BinaryText => {
            declaration(&mut output, b"char", name);
            let cpp = EscapeStyle::Cpp.handler().unwrap();
            let mut remaining = data.unwrap_or_default();
            while !remaining.is_empty() {
                let start = output.len();
                output.extend_from_slice(&options.indent);
                output.push(b'"');
                // The last line can reach the end of the blob before reaching the line limit.
                while let Some((byte, shorter)) = remaining.split_first() {
                    cpp.append_escaped(std::slice::from_ref(byte), &mut output)
                        .unwrap();
                    remaining = shorter;
                    if (output.len() - start) as isize >= options.line_length.saturating_sub(1) {
                        break;
                    }
                }
                output.extend_from_slice(b"\"\n");
            }
            output.extend_from_slice(b";\n");
        }
        Style::U8 | Style::U16 | Style::U32 | Style::U64 => {
            let (element_type, width): (&[u8], usize) = match style {
                Style::U8 => (b"unsigned char", 1),
                Style::U16 => (b"uint16_t", 2),
                Style::U32 => (b"uint32_t", 4),
                Style::U64 => (b"uint64_t", 8),
                _ => unreachable!(),
            };
            declaration(&mut output, element_type, name);
            output.extend_from_slice(b"{\n");
            let byte_chars = (width * 2 + 4) as isize;
            let elements_per_line = (options
                .line_length
                .saturating_sub(options.indent.len() as isize)
                / byte_chars)
                .max(1);
            for line in data
                .unwrap_or_default()
                .chunks(elements_per_line as usize * width)
            {
                output.extend_from_slice(&options.indent);
                for element in line.chunks(width) {
                    let mut bytes = [0u8; 8];
                    bytes[..element.len()].copy_from_slice(element);
                    let value = match width {
                        1 => u64::from(bytes[0]),
                        2 => u64::from(u16::from_ne_bytes(bytes[..2].try_into().unwrap())),
                        4 => u64::from(u32::from_ne_bytes(bytes[..4].try_into().unwrap())),
                        8 => u64::from_ne_bytes(bytes),
                        _ => unreachable!(),
                    };
                    write!(&mut output, "0x{value:0digits$x}, ", digits = width * 2).unwrap();
                }
                output.push(b'\n');
            }
            output.extend_from_slice(b"};\n\n");
        }
        _ => return Err(NOT_IMPLEMENTED),
    }
    output.extend_from_slice(b"const size_t ");
    output.extend_from_slice(name);
    write!(&mut output, "_sizeInBytes = {size_in_bytes};\n\n").unwrap();
    Ok(output)
}

fn declaration(output: &mut Vec<u8>, element_type: &[u8], name: &[u8]) {
    output.extend_from_slice(b"const ");
    output.extend_from_slice(element_type);
    output.push(b' ');
    output.extend_from_slice(name);
    output.extend_from_slice(b"[] = \n");
}
