// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-rich-diagnostics-render.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{collections::BTreeMap, io::Write};

use crate::{
    char_encode::decode_utf8_point,
    char_util,
    diagnostic_sink::{Severity, SourceLocationLexer, trailing_horizontal_trim_end},
    source_loc::{HumaneSourceLoc, PathKind, SourceLoc, SourceLocType, SourceManager, SourceRange},
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticSpan {
    pub range: SourceRange,
    pub message: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticNote {
    pub message: Vec<u8>,
    pub span: DiagnosticSpan,
    pub secondary_spans: Vec<DiagnosticSpan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericDiagnostic {
    pub code: i64,
    pub severity: Severity,
    pub message: Vec<u8>,
    pub primary_span: DiagnosticSpan,
    pub secondary_spans: Vec<DiagnosticSpan>,
    pub notes: Vec<DiagnosticNote>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct DiagnosticFormat(pub u32);

impl DiagnosticFormat {
    pub const DEFAULT: Self = Self(0);
    pub const VISUAL_STUDIO: Self = Self(1);
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DiagnosticRenderOptions {
    pub enable_terminal_colors: bool,
    pub enable_unicode: bool,
    pub format: DiagnosticFormat,
}

type Column = i64;

fn code_point_display_width(point: u32) -> Column {
    match point {
        0x09 => 1,
        0x00..=0x1f
        | 0x7f..=0x9f
        | 0x0300..=0x036f
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x20d0..=0x20ff
        | 0xfe20..=0xfe2f
        | 0x200b
        | 0x200d => 0,
        0x1100..=0x115f
        | 0x2e80..=0x303e
        | 0x3041..=0x33ff
        | 0x3400..=0x4dbf
        | 0x4e00..=0x9fff
        | 0xa000..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe4f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn decode_code_point(text: &mut &[u8]) -> u32 {
    decode_utf8_point(|| match text.split_first() {
        Some((&byte, rest)) => {
            *text = rest;
            byte
        }
        None => 0,
    })
    .unwrap_or(0)
}

fn display_width(mut text: &[u8]) -> Column {
    let mut width = 0;
    while !text.is_empty() {
        width += code_point_display_width(decode_code_point(&mut text));
    }
    width
}

fn byte_offset(text: &[u8], column: Column, width: impl Fn(u32) -> Column) -> usize {
    let mut remaining = text;
    let mut current = 1;
    while !remaining.is_empty() && current < column {
        current += width(decode_code_point(&mut remaining));
    }
    text.len() - remaining.len()
}

fn diagnostic_lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut remaining = Some(text);
    std::iter::from_fn(move || {
        let line = remaining.take()?;
        if let Some(i) = line
            .iter()
            .position(|&byte| char_util::is_vertical_whitespace(byte))
        {
            let offset = i
                + 1
                + usize::from(
                    line.get(i + 1)
                        .is_some_and(|byte| (byte ^ line[i]) == (b'\r' ^ b'\n')),
                );
            remaining = Some(&line[offset..]);
            Some(&line[..i])
        } else {
            Some(line)
        }
    })
}

fn source_line(manager: &SourceManager, loc: SourceLoc) -> Option<Vec<u8>> {
    let view = manager.find_source_view(loc)?;
    let view = view.read().unwrap();
    let file = view.file().read().unwrap();
    let offset = view
        .range()
        .offset_of(loc)
        .expect("location inside source view") as u32;
    let line_index = file.line_index_from_offset(offset);
    let mut line = file.line_at(line_index).unwrap_or_default();
    if let Some((&last, rest)) = line.split_last()
        && char_util::is_vertical_whitespace(last)
    {
        line = rest;
        if let Some((&second, rest)) = line.split_last()
            && (last ^ second) == (b'\r' ^ b'\n')
        {
            line = rest;
        }
    }
    Some(line[..trailing_horizontal_trim_end(line)].to_vec())
}

struct Glyphs {
    primary: &'static [u8],
    primary_join: &'static [u8],
    secondary: &'static [u8],
    secondary_join: &'static [u8],
    vertical: &'static [u8],
    corner: &'static [u8],
    arrow: &'static [u8],
    note_dash: &'static [u8],
    gutter_corner: &'static [u8],
}

const ASCII: Glyphs = Glyphs {
    primary: b"^",
    primary_join: b"^",
    secondary: b"-",
    secondary_join: b"-",
    vertical: b"|",
    corner: b"`",
    arrow: b"-->",
    note_dash: b"---",
    gutter_corner: b"'",
};

const UNICODE: Glyphs = Glyphs {
    primary: "━".as_bytes(),
    primary_join: "┯".as_bytes(),
    secondary: "─".as_bytes(),
    secondary_join: "┬".as_bytes(),
    vertical: "│".as_bytes(),
    corner: "╰ ".as_bytes(),
    arrow: " ╭╼".as_bytes(),
    note_dash: " ╭╼".as_bytes(),
    gutter_corner: "╯".as_bytes(),
};

const RESET: &[u8] = b"\x1b[0m";
const BOLD: &[u8] = b"\x1b[1m";
const RED: &[u8] = b"\x1b[31m";
const YELLOW: &[u8] = b"\x1b[33m";
const CYAN: &[u8] = b"\x1b[36m";
const BOLD_RED: &[u8] = b"\x1b[1;31m";

fn highlight_color(primary: bool) -> &'static [u8] {
    if primary { RED } else { CYAN }
}

fn spaces(out: &mut Vec<u8>, count: Column) {
    out.extend(std::iter::repeat_n(b' ', count.max(0) as usize));
}

#[derive(Clone, Copy)]
struct Highlight<'a> {
    column: Column,
    length: Column,
    label: &'a [u8],
    primary: bool,
}

#[derive(Default)]
struct HighlightedLine<'a> {
    number: i64,
    content: Option<Vec<u8>>,
    highlights: Vec<Highlight<'a>>,
}

#[derive(Default)]
struct LayoutBlock<'a> {
    show_gap: bool,
    lines: Vec<HighlightedLine<'a>>,
}

#[derive(Default)]
struct SectionLayout<'a> {
    gutter_width: Column,
    common_indent: Column,
    blocks: Vec<LayoutBlock<'a>>,
}

impl SectionLayout<'_> {
    fn has_source(&self) -> bool {
        self.blocks
            .iter()
            .flat_map(|block| &block.lines)
            .any(|line| line.content.is_some())
    }
}

struct Renderer<'a> {
    source_manager: Option<&'a SourceManager>,
    lexer: Option<SourceLocationLexer>,
    glyphs: &'static Glyphs,
    colors: bool,
    highlight_source: bool,
}

impl Renderer<'_> {
    fn humane_location(&self, location: SourceLoc) -> HumaneSourceLoc {
        self.source_manager
            .map_or_else(HumaneSourceLoc::default, |manager| {
                manager.humane_loc(location, SourceLocType::Nominal)
            })
    }

    fn color(&self, out: &mut Vec<u8>, code: &[u8], text: &[u8]) {
        if self.colors {
            out.extend_from_slice(code);
        }
        out.extend_from_slice(text);
        if self.colors {
            out.extend_from_slice(RESET);
        }
    }

    fn build_section<'a>(
        &self,
        primary: &'a DiagnosticSpan,
        is_primary: bool,
        secondary: &'a [DiagnosticSpan],
    ) -> SectionLayout<'a> {
        let mut grouped = BTreeMap::<i64, HighlightedLine<'a>>::new();
        let mut max_line = 1;
        for (span, primary) in
            std::iter::once((primary, is_primary)).chain(secondary.iter().map(|span| (span, false)))
        {
            let humane = self.humane_location(span.range.begin);
            let number = humane.line as i64;
            max_line = max_line.max(number);
            let line = grouped.entry(number).or_default();
            line.number = number;
            if line.content.is_none() {
                line.content = self
                    .source_manager
                    .and_then(|manager| source_line(manager, span.range.begin));
            }
            let mut column = humane.column as Column;
            let mut length = if span.range.begin == span.range.end {
                -1
            } else {
                i64::from(
                    span.range
                        .offset_of(span.range.end)
                        .expect("ordered diagnostic range"),
                )
            };
            if let Some(content) = line
                .content
                .as_deref()
                .filter(|content| !content.is_empty() && column > 0)
            {
                let offset = byte_offset(content, column, |_| 1);
                if let Some(lexer) = self.lexer
                    && length <= 0
                    && offset < content.len()
                {
                    length = lexer(&content[offset..]).len() as i64;
                }
                let end = content
                    .len()
                    .min(offset.saturating_add(length.max(0) as usize));
                column = 1 + display_width(&content[..offset]);
                length = display_width(&content[offset..end]);
            }
            line.highlights.push(Highlight {
                column,
                length,
                label: &span.message,
                primary,
            });
        }

        let mut section = SectionLayout {
            gutter_width: (max_line as f64).log10() as Column + 1,
            ..SectionLayout::default()
        };
        let mut common_indent = None::<usize>;
        let mut block = LayoutBlock::default();
        let mut previous = -1;
        for (number, mut line) in grouped {
            if previous != -1 && number > previous + 1 {
                section.blocks.push(block);
                block = LayoutBlock {
                    show_gap: true,
                    lines: Vec::new(),
                };
            }
            if let Some(content) = line
                .content
                .as_deref()
                .filter(|content| !content.is_empty())
            {
                let indent = content
                    .iter()
                    .take_while(|&&byte| char_util::is_horizontal_whitespace(byte))
                    .count();
                common_indent = Some(common_indent.map_or(indent, |current| current.min(indent)));
            }
            // Preserve producer order for coincident columns, where native std::sort varies by library.
            line.highlights.sort_by_key(|span| span.column);
            block.lines.push(line);
            previous = number;
        }
        section.blocks.push(block);
        section.common_indent = common_indent.unwrap_or_default() as Column;
        section
    }

    fn render_source_line(&self, out: &mut Vec<u8>, line: &HighlightedLine<'_>, indent: Column) {
        let content = line.content.as_deref().unwrap_or_default();
        let content = &content[content.len().min(indent as usize)..];
        if !self.highlight_source || line.highlights.is_empty() {
            out.extend_from_slice(content);
            return;
        }
        let mut cursor = 0;
        for span in &line.highlights {
            let start_column = span.column - indent;
            let start = byte_offset(content, start_column, code_point_display_width);
            let end = byte_offset(
                content,
                start_column + span.length,
                code_point_display_width,
            );
            if start > cursor {
                out.extend_from_slice(&content[cursor..start]);
            }
            let start = start.max(cursor);
            if end > start {
                self.color(out, highlight_color(span.primary), &content[start..end]);
            }
            cursor = cursor.max(end);
        }
        out.extend_from_slice(&content[cursor..]);
    }

    fn annotation_rows(&self, line: &HighlightedLine<'_>, indent: Column) -> Vec<Vec<u8>> {
        if line.highlights.is_empty() {
            return Vec::new();
        }
        let mut labels = Vec::new();
        let mut underline = Vec::new();
        let mut cursor = 1;
        for (i, span) in line.highlights.iter().enumerate() {
            let column = (span.column - indent).max(1);
            let (glyph, join) = if span.primary {
                (self.glyphs.primary, self.glyphs.primary_join)
            } else {
                (self.glyphs.secondary, self.glyphs.secondary_join)
            };
            let first = if i + 1 == line.highlights.len() || span.label.is_empty() {
                glyph
            } else {
                join
            };
            let mut bar = first.to_vec();
            for _ in 1..span.length {
                bar.extend_from_slice(glyph);
            }
            spaces(&mut underline, column - cursor);
            self.color(&mut underline, highlight_color(span.primary), &bar);
            cursor = column + span.length;
            if !span.label.is_empty() {
                labels.push(Highlight { column, ..*span });
            }
        }

        // Equal-column labels follow the same producer-order rule as their highlights.
        labels.sort_by_key(|span| std::cmp::Reverse(span.column));
        if let Some(label) = labels.first() {
            underline.push(b' ');
            underline.extend_from_slice(label.label);
            labels.remove(0);
        }
        let mut rows = vec![underline];
        for (first, target) in labels.iter().enumerate() {
            let mut connector = Vec::new();
            let mut cursor = 1;
            for label in labels[first..].iter().rev() {
                spaces(&mut connector, label.column - cursor);
                self.color(
                    &mut connector,
                    highlight_color(label.primary),
                    self.glyphs.vertical,
                );
                cursor = label.column + 1;
            }
            rows.push(connector);

            let mut annotation = Vec::new();
            let mut cursor = 1;
            for label in labels[first..].iter().rev() {
                spaces(&mut annotation, label.column - cursor);
                let color = highlight_color(label.primary);
                if label.column == target.column {
                    self.color(&mut annotation, color, self.glyphs.corner);
                    annotation.extend_from_slice(label.label);
                    cursor = label.column + label.label.len() as Column;
                } else {
                    self.color(&mut annotation, color, self.glyphs.vertical);
                    cursor = label.column + 1;
                }
            }
            rows.push(annotation);
        }
        rows
    }

    fn footer(&self, out: &mut Vec<u8>, width: Column) {
        let mut footer = Vec::new();
        for _ in 0..width + 1 {
            footer.extend_from_slice(self.glyphs.secondary);
        }
        footer.extend_from_slice(self.glyphs.gutter_corner);
        self.color(out, CYAN, &footer);
        out.push(b'\n');
    }

    fn render_orphaned_labels(&self, out: &mut Vec<u8>, section: &SectionLayout<'_>) {
        let mut gutter = vec![b' '];
        self.color(&mut gutter, CYAN, self.glyphs.vertical);
        for block in &section.blocks {
            for line in &block.lines {
                for span in &line.highlights {
                    if !span.label.is_empty() {
                        out.extend_from_slice(&gutter);
                        out.push(b' ');
                        self.color(out, BOLD_RED, span.label);
                        out.push(b'\n');
                    }
                }
            }
        }
        self.footer(out, 0);
    }

    fn render_section_body(&self, out: &mut Vec<u8>, section: &SectionLayout<'_>) {
        for block in &section.blocks {
            if block.show_gap {
                out.extend_from_slice(b"...\n");
            }
            for line in &block.lines {
                let label = line.number.to_string();
                spaces(out, section.gutter_width - label.len() as Column);
                self.color(out, BOLD, label.as_bytes());
                out.push(b' ');
                self.color(out, CYAN, self.glyphs.vertical);
                out.push(b' ');
                self.render_source_line(out, line, section.common_indent);
                out.push(b'\n');

                for row in self.annotation_rows(line, section.common_indent) {
                    spaces(out, section.gutter_width + 1);
                    self.color(out, CYAN, self.glyphs.vertical);
                    out.push(b' ');
                    out.extend_from_slice(&row);
                    out.push(b'\n');
                }
            }
        }
    }

    fn render_section(
        &self,
        out: &mut Vec<u8>,
        location: &HumaneSourceLoc,
        glyph: &[u8],
        section: &SectionLayout<'_>,
    ) {
        let source_available = section.has_source();
        if source_available {
            spaces(out, section.gutter_width);
        }
        self.color(out, CYAN, glyph);
        out.push(b' ');
        out.extend_from_slice(&location.path.found_path);
        if location.path.kind != PathKind::CommandLine {
            write!(out, ":{}:{}", location.line, location.column).unwrap();
        }
        out.push(b'\n');
        if section.blocks.is_empty() {
            return;
        }
        if source_available {
            spaces(out, section.gutter_width + 1);
            self.color(out, CYAN, self.glyphs.vertical);
            out.push(b'\n');
            self.render_section_body(out, section);
            self.footer(out, section.gutter_width);
        } else {
            self.render_orphaned_labels(out, section);
        }
    }

    fn render_default(&self, diagnostic: &GenericDiagnostic) -> Vec<u8> {
        let mut out = Vec::new();
        let color = if diagnostic.severity >= Severity::ERROR {
            RED
        } else {
            YELLOW
        };
        self.color(&mut out, color, diagnostic.severity.name().as_bytes());
        if diagnostic.code >= 0 {
            write!(out, "[E{:05}]", diagnostic.code).unwrap();
        }
        out.extend_from_slice(b": ");
        self.color(&mut out, BOLD, &diagnostic.message);
        out.push(b'\n');
        let loc = self.humane_location(diagnostic.primary_span.range.begin);
        let section =
            self.build_section(&diagnostic.primary_span, true, &diagnostic.secondary_spans);
        if loc.line > 0 || !loc.path.found_path.is_empty() {
            self.render_section(&mut out, &loc, self.glyphs.arrow, &section);
        }
        for note in &diagnostic.notes {
            out.push(b'\n');
            self.color(&mut out, CYAN, b"note");
            out.extend_from_slice(b": ");
            out.extend_from_slice(&note.message);
            out.push(b'\n');
            let loc = self.humane_location(note.span.range.begin);
            let section = self.build_section(&note.span, false, &note.secondary_spans);
            self.render_section(&mut out, &loc, self.glyphs.note_dash, &section);
        }
        out
    }

    fn render_vs_header(
        out: &mut Vec<u8>,
        loc: &HumaneSourceLoc,
        severity: &[u8],
        code: i64,
        message: &[u8],
    ) {
        if !loc.path.found_path.is_empty() {
            out.extend_from_slice(&loc.path.found_path);
            if loc.line > 0 && loc.path.kind != PathKind::CommandLine {
                write!(out, "({},{})", loc.line, loc.column).unwrap();
            }
            out.extend_from_slice(b": ");
        }
        out.extend_from_slice(severity);
        if code >= 0 {
            write!(out, " E{code:05}").unwrap();
        }
        out.extend_from_slice(b": ");
        for (i, line) in diagnostic_lines(message).enumerate() {
            if i > 0 {
                out.extend_from_slice(b"    ");
            }
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }

    fn render_vs_section(&self, out: &mut Vec<u8>, section: &SectionLayout<'_>) {
        let mut body = Vec::new();
        if section.has_source() {
            self.render_section_body(&mut body, section);
        } else {
            for block in &section.blocks {
                for line in &block.lines {
                    for span in &line.highlights {
                        if !span.label.is_empty() {
                            body.extend_from_slice(span.label);
                            body.push(b'\n');
                        }
                    }
                }
            }
        }
        for line in diagnostic_lines(&body).filter(|line| !line.is_empty()) {
            out.extend_from_slice(b"    ");
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }

    fn render_vs(&self, diagnostic: &GenericDiagnostic) -> Vec<u8> {
        let mut out = Vec::new();
        let loc = self.humane_location(diagnostic.primary_span.range.begin);
        let section =
            self.build_section(&diagnostic.primary_span, true, &diagnostic.secondary_spans);
        Self::render_vs_header(
            &mut out,
            &loc,
            diagnostic.severity.name().as_bytes(),
            diagnostic.code,
            &diagnostic.message,
        );
        self.render_vs_section(&mut out, &section);
        for note in &diagnostic.notes {
            let loc = self.humane_location(note.span.range.begin);
            let section = self.build_section(&note.span, false, &note.secondary_spans);
            Self::render_vs_header(&mut out, &loc, b"note", -1, &note.message);
            self.render_vs_section(&mut out, &section);
        }
        out
    }
}

pub fn render_diagnostic(
    lexer: Option<SourceLocationLexer>,
    manager: Option<&SourceManager>,
    options: DiagnosticRenderOptions,
    diagnostic: &GenericDiagnostic,
) -> Vec<u8> {
    let vs = options.format == DiagnosticFormat::VISUAL_STUDIO;
    let renderer = Renderer {
        source_manager: manager,
        lexer,
        glyphs: if options.enable_unicode && !vs {
            &UNICODE
        } else {
            &ASCII
        },
        colors: options.enable_terminal_colors && !vs,
        highlight_source: options.enable_terminal_colors,
    };
    if vs {
        renderer.render_vs(diagnostic)
    } else {
        renderer.render_default(diagnostic)
    }
}

pub fn render_diagnostic_machine_readable(
    lexer: Option<SourceLocationLexer>,
    manager: &SourceManager,
    diagnostic: &GenericDiagnostic,
) -> Vec<u8> {
    let mut out = Vec::new();
    let code = if diagnostic.code >= 0 {
        format!("E{:05}", diagnostic.code)
    } else {
        "E".into()
    };
    let mut output_span = |span: &DiagnosticSpan, severity: &[u8], message: &[u8]| {
        let begin = manager.humane_loc(span.range.begin, SourceLocType::Nominal);
        let mut end = manager.humane_loc(span.range.end, SourceLocType::Nominal);
        if let Some(lexer) = lexer
            && span.range.begin == span.range.end
            && begin.line > 0
            && begin.column > 0
            && let Some(line) = source_line(manager, span.range.begin)
        {
            // TSV offsets follow the legacy column calculation for token lookahead.
            let offset = (begin.column - 1) as usize;
            if offset < line.len() {
                let token_len = lexer(&line[offset..]).len();
                if token_len > 0 {
                    end.line = begin.line;
                    end.column = begin.column + token_len as isize;
                }
            }
        }
        if begin.line == 0
            && begin.column == 0
            && message.is_empty()
            && matches!(severity, b"span" | b"note-span")
        {
            return;
        }
        out.extend_from_slice(code.as_bytes());
        out.push(b'\t');
        out.extend_from_slice(severity);
        out.push(b'\t');
        out.extend_from_slice(&begin.path.found_path);
        write!(
            out,
            "\t{}\t{}\t{}\t{}\t",
            begin.line, begin.column, end.line, end.column
        )
        .unwrap();
        out.extend_from_slice(message);
        out.push(b'\n');
    };
    output_span(
        &diagnostic.primary_span,
        diagnostic.severity.name().as_bytes(),
        &diagnostic.message,
    );
    output_span(
        &diagnostic.primary_span,
        b"span",
        &diagnostic.primary_span.message,
    );
    for span in &diagnostic.secondary_spans {
        output_span(span, b"span", &span.message);
    }
    for note in &diagnostic.notes {
        output_span(&note.span, b"note", &note.message);
        for span in &note.secondary_spans {
            output_span(span, b"note-span", &span.message);
        }
    }
    out
}
