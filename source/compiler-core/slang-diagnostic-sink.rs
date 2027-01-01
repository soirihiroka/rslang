// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-diagnostic-sink.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    cell::RefCell,
    collections::{HashMap, hash_map::Entry},
    io::Write,
    rc::Rc,
    sync::Arc,
};

use crate::{
    char_util,
    core_diagnostics::misc,
    include_system::{OK, SlangResult},
    name::Name,
    name_convention_util::{self, NameConvention},
    rich_diagnostics_render::{
        DiagnosticFormat, DiagnosticRenderOptions, DiagnosticSpan, GenericDiagnostic,
        render_diagnostic, render_diagnostic_machine_readable,
    },
    signal::{SignalType, record_signal},
    source_loc::{
        HumaneSourceLoc, PathKind, SourceLoc, SourceLocType, SourceManager, SourceRange,
        SourceViewRef, c_string_prefix,
    },
    token::{Token, TokenType},
};

impl Severity {
    pub const DISABLE: Self = Self(0);
    pub const NOTE: Self = Self(1);
    pub const WARNING: Self = Self(2);
    pub const ERROR: Self = Self(3);
    pub const FATAL: Self = Self(4);
    pub const INTERNAL: Self = Self(5);
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct Severity(pub i32);

impl Severity {
    pub const fn name(self) -> &'static str {
        match self {
            Self::DISABLE => "ignored",
            Self::NOTE => "note",
            Self::WARNING => "warning",
            Self::ERROR => "error",
            Self::FATAL => "fatal error",
            Self::INTERNAL => "internal error",
            _ => "unknown error",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct WarningLevel(pub u32);

impl WarningLevel {
    pub const DEFAULT: Self = Self(0);
    pub const ALL: Self = Self(1);
    pub const EXTRA: Self = Self(2);
    pub const PEDANTIC: Self = Self(3);

    fn mask(self) -> u32 {
        1_u32.checked_shl(self.0).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct DiagnosticColor(pub u32);

impl DiagnosticColor {
    pub const AUTO: Self = Self(0);
    pub const ALWAYS: Self = Self(1);
    pub const NEVER: Self = Self(2);
}

pub type Flags = u32;

pub mod flag {
    use super::Flags;

    pub const VERBOSE_PATH: Flags = 0x01;
    pub const SOURCE_LOCATION_LINE: Flags = 0x02;
    pub const HUMANE_LOC: Flags = 0x04;
    pub const TREAT_WARNINGS_AS_ERRORS: Flags = 0x08;
    pub const LANGUAGE_SERVER: Flags = 0x10;
    pub const ALWAYS_GENERATE_RICH_DIAGNOSTICS: Flags = 0x20;
    pub const MACHINE_READABLE_DIAGNOSTICS: Flags = 0x40;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiagnosticInfo {
    pub id: i32,
    pub severity: Severity,
    pub name: &'static [u8],
    pub message_format: &'static [u8],
    pub level: WarningLevel,
}

impl DiagnosticInfo {
    pub const fn new(
        id: i32,
        severity: Severity,
        name: &'static [u8],
        format: &'static [u8],
    ) -> Self {
        Self {
            id,
            severity,
            name,
            message_format: format,
            level: WarningLevel::DEFAULT,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub message: Vec<u8>,
    pub loc: SourceLoc,
    pub id: i32,
    pub severity: Severity,
}

impl Default for Diagnostic {
    fn default() -> Self {
        Self {
            message: Vec::new(),
            loc: SourceLoc::default(),
            id: -1,
            severity: Severity::DISABLE,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AbortCompilation {
    pub message: Vec<u8>,
}

impl AbortCompilation {
    fn from_signal(message: &[u8]) -> Self {
        Self {
            message: record_signal(SignalType::ABORT_COMPILATION, Some(message)),
        }
    }
}

pub type Emission<T = bool> = Result<T, AbortCompilation>;
pub type SourceLocationLexer = fn(&[u8]) -> &[u8];

pub trait SourceWarningStateTracker: std::any::Any {
    fn consume_warning_severity(&self, loc: SourceLoc, id: i32, severity: Severity) -> Severity;
}

pub trait DiagnosticOutput {
    fn write(&self, bytes: &[u8]) -> SlangResult;

    fn is_console(&self) -> bool {
        false
    }
}

pub trait DiagnosticPosition {
    fn diagnostic_pos(&self) -> SourceLoc;
}

impl DiagnosticPosition for SourceLoc {
    fn diagnostic_pos(&self) -> SourceLoc {
        *self
    }
}

impl DiagnosticPosition for Token<'_> {
    fn diagnostic_pos(&self) -> SourceLoc {
        self.loc
    }
}

#[derive(Clone, Copy)]
pub enum DiagnosticArg<'a> {
    CStr(&'a [u8]),
    Bytes(&'a [u8]),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
    Name(Option<&'a Name>),
    TokenType(TokenType),
    Token(&'a Token<'a>),
    Custom(&'a dyn Fn(&mut Vec<u8>)),
}

impl DiagnosticArg<'_> {
    fn append(self, out: &mut Vec<u8>) {
        match self {
            Self::CStr(value) => out.extend_from_slice(c_string_prefix(value)),
            Self::Bytes(value) => out.extend_from_slice(value),
            Self::Signed(value) => write!(out, "{value}").unwrap(),
            Self::Unsigned(value) => write!(out, "{value}").unwrap(),
            Self::Float(value) => append_general_float(out, value),
            Self::Name(value) => out.extend_from_slice(value.map_or(b"", Name::text)),
            Self::TokenType(value) => out.extend_from_slice(value.description().as_bytes()),
            Self::Token(value) => out.extend_from_slice(value.content()),
            Self::Custom(format) => format(out),
        }
    }
}

pub(crate) fn append_general_float(out: &mut Vec<u8>, value: f64) {
    let mut buffer = [0u8; 128];
    // SAFETY: the buffer is writable for its entire length, the format is a
    // terminated literal with one double argument, and no pointers are retained.
    // Using the platform formatter preserves Slang's numeric locale and rounding.
    let length = unsafe {
        libc::snprintf(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c"%g".as_ptr(),
            value,
        )
    };
    let length = usize::try_from(length).expect("diagnostic float formatting failed");
    assert!(length < buffer.len());
    out.extend_from_slice(&buffer[..length]);
}

pub fn format_diagnostic_message(format: &[u8], args: &[DiagnosticArg<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut remaining = c_string_prefix(format);
    while let Some(dollar) = remaining.iter().position(|&byte| byte == b'$') {
        out.extend_from_slice(&remaining[..dollar]);
        match remaining.get(dollar + 1).copied() {
            Some(b'$') => out.push(b'$'),
            Some(digit @ b'0'..=b'9') => args
                .get(usize::from(digit - b'0'))
                .expect("too few arguments for diagnostic message")
                .append(&mut out),
            _ => panic!("invalid diagnostic message format"),
        }
        remaining = &remaining[dollar + 2..];
    }
    out.extend_from_slice(remaining);
    out
}

fn format_legacy_header(
    loc: &HumaneSourceLoc,
    diagnostic: &Diagnostic,
    flags: Flags,
    out: &mut Vec<u8>,
) {
    if flags & flag::HUMANE_LOC != 0 {
        out.extend_from_slice(&loc.path.found_path);
        write!(out, "({}", loc.line as i32).unwrap();
        if flags & flag::LANGUAGE_SERVER != 0 {
            write!(out, ", {}", loc.column).unwrap();
        }
        out.extend_from_slice(b"): ");
    }
    out.extend_from_slice(diagnostic.severity.name().as_bytes());
    if flags & flag::LANGUAGE_SERVER != 0 || diagnostic.id >= 0 {
        write!(out, " {}", diagnostic.id).unwrap();
    }
    out.extend_from_slice(b": ");
    out.extend_from_slice(&diagnostic.message);
    out.push(b'\n');
}

/// Matches the endpoint of Slang's trim, which preserves a line of only indentation.
pub(crate) fn trailing_horizontal_trim_end(text: &[u8]) -> usize {
    text.iter()
        .rposition(|&byte| !char_util::is_horizontal_whitespace(byte))
        .map_or(text.len(), |last| last + 1)
}

fn extract_line(content: &[u8], pos: usize) -> (usize, usize) {
    let start = if pos != 0 && char_util::is_vertical_whitespace(content[pos]) {
        pos
    } else {
        content[..pos]
            .iter()
            .rposition(|&byte| char_util::is_vertical_whitespace(byte))
            .map_or(0, |previous| previous + 1)
    };
    let end = content[pos..]
        .iter()
        .position(|&byte| char_util::is_vertical_whitespace(byte))
        .map_or(content.len(), |offset| pos + offset);
    (
        start,
        start + trailing_horizontal_trim_end(&content[start..end]),
    )
}

fn append_expanded_tabs(text: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    for &byte in text {
        if byte == b'\t' {
            let width = 4 - ((out.len() - start) % 4);
            out.extend(std::iter::repeat_n(b' ', width));
        } else {
            out.push(byte);
        }
    }
}

fn reduce_line(line: &mut Vec<u8>, start: usize, prefix: &[u8]) {
    let mut shortened = prefix.to_vec();
    shortened.extend_from_slice(line.get(start..).unwrap_or_default());
    *line = shortened;
}

fn append_legacy_source(
    out: &mut Vec<u8>,
    view: &SourceViewRef,
    location: SourceLoc,
    lexer: Option<SourceLocationLexer>,
    flags: Flags,
    max_length: isize,
) {
    let (offset, content) = {
        let view = view.read().unwrap();
        let offset = view
            .range()
            .offset_of(location)
            .expect("location inside source view");
        (offset, view.content())
    };
    let Some(content) = content.as_deref() else {
        return;
    };
    let pos = offset as usize;
    if offset < 0 || pos >= content.len() {
        return;
    }
    let (line_start, line_end) = extract_line(content, pos);
    let token_length = || {
        lexer.map_or(0, |lexer| {
            lexer(content.get(pos..line_end).unwrap_or_default()).len()
        })
    };
    if flags & flag::LANGUAGE_SERVER != 0 {
        let length = token_length();
        if length > 1 {
            writeln!(out, "^+{length}").unwrap();
        }
    }
    if flags & flag::SOURCE_LOCATION_LINE == 0 || !location.is_valid() {
        return;
    }

    let mut source = Vec::new();
    append_expanded_tabs(&content[line_start..line_end], &mut source);
    let mut caret = Vec::new();
    append_expanded_tabs(&content[line_start..pos], &mut caret);
    let caret_index = caret.len();
    caret.fill(b' ');
    caret.push(b'^');
    caret.extend(std::iter::repeat_n(b'~', token_length().saturating_sub(1)));
    if max_length > 0 {
        let max_length = max_length as usize;
        let end = if lexer.is_some() {
            caret.len()
        } else {
            caret_index + max_length / 4
        };
        if end > max_length {
            let start = end - max_length + 3;
            reduce_line(&mut source, start, b"...");
            reduce_line(&mut caret, start, b"   ");
        }
        if source.len() > max_length {
            source.truncate(max_length.saturating_sub(3));
            source.extend_from_slice(b"...");
        }
    }
    out.extend_from_slice(&source);
    out.push(b'\n');
    out.extend_from_slice(&caret);
    out.push(b'\n');
}

pub type DiagnosticSinkRef = Rc<RefCell<DiagnosticSink>>;

pub struct DiagnosticSink {
    output: Vec<u8>,
    writer: Option<Rc<dyn DiagnosticOutput>>,
    parent: Option<DiagnosticSinkRef>,
    errors: i32,
    internal_locs_noted: usize,
    source_line_max_length: isize,
    flags: Flags,
    source_manager: Option<SourceManager>,
    source_location_lexer: Option<SourceLocationLexer>,
    severity_overrides: HashMap<i32, Severity>,
    enabled_warning_levels: u32,
    warning_tracker: Option<Rc<dyn SourceWarningStateTracker>>,
    diagnostic_format: DiagnosticFormat,
    diagnostic_color: DiagnosticColor,
    unicode: Option<bool>,
}

impl Default for DiagnosticSink {
    fn default() -> Self {
        Self {
            output: Vec::new(),
            writer: None,
            parent: None,
            errors: 0,
            internal_locs_noted: 0,
            source_line_max_length: 120,
            flags: 0,
            source_manager: None,
            source_location_lexer: None,
            severity_overrides: HashMap::new(),
            enabled_warning_levels: WarningLevel::EXTRA.mask(),
            warning_tracker: None,
            diagnostic_format: DiagnosticFormat::DEFAULT,
            diagnostic_color: DiagnosticColor::AUTO,
            unicode: None,
        }
    }
}

impl DiagnosticSink {
    pub fn new(source_manager: Option<SourceManager>, lexer: Option<SourceLocationLexer>) -> Self {
        let mut sink = Self::default();
        sink.init(source_manager, lexer);
        sink
    }

    pub fn with_parent_settings(
        source_manager: Option<SourceManager>,
        lexer: Option<SourceLocationLexer>,
        parent: Option<&Self>,
    ) -> Self {
        let mut sink = Self::new(source_manager, lexer);
        if let Some(parent) = parent {
            sink.flags = parent.flags;
            sink.diagnostic_format = parent.diagnostic_format;
            sink.diagnostic_color = parent.diagnostic_color;
            sink.unicode = Some(parent.enable_unicode());
            sink.enabled_warning_levels = parent.enabled_warning_levels;
            sink.severity_overrides
                .clone_from(&parent.severity_overrides);
        }
        sink
    }

    pub fn init(
        &mut self,
        source_manager: Option<SourceManager>,
        lexer: Option<SourceLocationLexer>,
    ) {
        self.errors = 0;
        self.internal_locs_noted = 0;
        self.source_manager = source_manager;
        self.source_location_lexer = lexer;
        self.source_line_max_length = 0;
        self.flags = flag::HUMANE_LOC;
        if lexer.is_some() {
            self.set_flag(flag::SOURCE_LOCATION_LINE);
        }
    }

    pub fn reset(&mut self) {
        self.errors = 0;
        self.internal_locs_noted = 0;
        self.output.clear();
    }

    pub fn error_count(&self) -> i32 {
        self.errors
    }
    pub fn clear_output(&mut self) {
        self.output.clear();
    }
    pub fn output(&self) -> &[u8] {
        &self.output
    }
    pub fn writer(&self) -> Option<&Rc<dyn DiagnosticOutput>> {
        self.writer.as_ref()
    }
    pub fn set_writer(&mut self, writer: Option<Rc<dyn DiagnosticOutput>>) {
        self.writer = writer;
    }
    pub fn parent_sink(&self) -> Option<&DiagnosticSinkRef> {
        self.parent.as_ref()
    }
    pub fn set_parent_sink(&mut self, parent: Option<DiagnosticSinkRef>) {
        self.parent = parent;
    }
    pub fn source_manager(&self) -> Option<&SourceManager> {
        self.source_manager.as_ref()
    }
    pub fn set_source_manager(&mut self, manager: Option<SourceManager>) {
        self.source_manager = manager;
    }
    pub fn source_location_lexer(&self) -> Option<SourceLocationLexer> {
        self.source_location_lexer
    }
    pub fn source_line_max_length(&self) -> isize {
        self.source_line_max_length
    }
    pub fn set_source_line_max_length(&mut self, length: isize) {
        self.source_line_max_length = length;
    }
    pub fn flags(&self) -> Flags {
        self.flags
    }
    pub fn set_flags(&mut self, flags: Flags) {
        self.flags = flags;
    }
    pub fn set_flag(&mut self, flag: Flags) {
        self.flags |= flag;
    }
    pub fn reset_flag(&mut self, flag: Flags) {
        self.flags &= !flag;
    }
    pub fn is_flag_set(&self, flag: Flags) -> bool {
        self.flags & flag != 0
    }

    pub fn enable_warning_level(&mut self, level: WarningLevel) {
        self.enabled_warning_levels |= level.mask();
    }

    pub fn is_warning_level_enabled(&self, level: WarningLevel) -> bool {
        level == WarningLevel::DEFAULT || self.enabled_warning_levels & level.mask() != 0
    }

    pub fn enabled_warning_levels(&self) -> u32 {
        self.enabled_warning_levels
    }
    pub fn set_enabled_warning_levels(&mut self, levels: u32) {
        self.enabled_warning_levels = levels;
    }
    pub fn severity_overrides(&self) -> &HashMap<i32, Severity> {
        &self.severity_overrides
    }
    pub fn set_severity_overrides(&mut self, overrides: &HashMap<i32, Severity>) {
        self.severity_overrides.clone_from(overrides);
    }

    pub fn warning_state_tracker(&self) -> Option<&Rc<dyn SourceWarningStateTracker>> {
        self.warning_tracker.as_ref()
    }

    pub fn set_warning_state_tracker(
        &mut self,
        tracker: Option<Rc<dyn SourceWarningStateTracker>>,
    ) {
        self.warning_tracker = tracker;
    }

    pub fn diagnostic_format(&self) -> DiagnosticFormat {
        self.diagnostic_format
    }
    pub fn set_diagnostic_format(&mut self, format: DiagnosticFormat) {
        self.diagnostic_format = format;
    }
    pub fn diagnostic_color(&self) -> DiagnosticColor {
        self.diagnostic_color
    }
    pub fn set_diagnostic_color(&mut self, color: DiagnosticColor) {
        self.diagnostic_color = color;
    }

    pub fn should_enable_terminal_colors(&self) -> bool {
        match self.diagnostic_color {
            DiagnosticColor::ALWAYS => true,
            DiagnosticColor::NEVER => false,
            _ => self
                .writer
                .as_ref()
                .is_some_and(|writer| writer.is_console()),
        }
    }

    pub fn set_enable_unicode(&mut self, enable: bool) {
        self.unicode = Some(enable);
    }
    pub fn enable_unicode(&self) -> bool {
        self.unicode.unwrap_or(false)
    }
    pub fn should_enable_unicode(&self) -> bool {
        self.unicode
            .unwrap_or_else(|| self.should_enable_terminal_colors())
    }

    pub fn override_diagnostic_severity(
        &mut self,
        id: i32,
        severity: Severity,
        info: Option<&DiagnosticInfo>,
    ) {
        if let Some(info) = info {
            assert_eq!(info.id, id);
            if severity == info.severity && info.level == WarningLevel::DEFAULT {
                self.severity_overrides.remove(&id);
                return;
            }
        }
        self.severity_overrides.insert(id, severity);
    }

    pub fn effective_severity(&self, info: &DiagnosticInfo, loc: SourceLoc) -> Severity {
        let mut severity = info.severity;
        if severity <= Severity::WARNING
            && let Some(tracker) = &self.warning_tracker
        {
            severity = tracker.consume_warning_severity(loc, info.id, severity);
        }
        if let Some(&overridden) = self.severity_overrides.get(&info.id) {
            if severity < Severity::ERROR || overridden >= severity {
                severity = overridden;
            }
        } else if severity == Severity::WARNING && !self.is_warning_level_enabled(info.level) {
            severity = Severity::DISABLE;
        }
        if severity == Severity::WARNING && self.is_flag_set(flag::TREAT_WARNINGS_AS_ERRORS) {
            severity = Severity::ERROR;
        }
        severity
    }

    pub fn blob_if_needed(&self, out: Option<&mut Option<Arc<[u8]>>>) -> SlangResult {
        if let Some(out) = out {
            assert!(self.writer.is_none());
            if self.errors != 0 || !self.output.is_empty() {
                *out = Some(Arc::from(self.output.as_slice()));
            }
        }
        OK
    }

    fn write(&mut self, bytes: &[u8]) {
        if let Some(writer) = &self.writer {
            writer.write(bytes);
        } else {
            self.output.extend_from_slice(bytes);
        }
    }

    pub fn note_internal_error_loc(&mut self, loc: SourceLoc) -> Emission<()> {
        if loc.is_valid() {
            if let Some(parent) = &self.parent {
                parent.borrow_mut().note_internal_error_loc(loc)?;
            }
            if self.internal_locs_noted == 0 {
                self.diagnose(&loc, &misc::NOTE_LOCATION_OF_INTERNAL_ERROR, &[])?;
            }
            self.internal_locs_noted += 1;
        }
        Ok(())
    }

    pub fn diagnose_raw_c_str(&mut self, severity: Severity, text: &[u8]) -> Emission<()> {
        self.diagnose_raw(severity, c_string_prefix(text))
    }

    pub fn diagnose_raw(&mut self, severity: Severity, text: &[u8]) -> Emission<()> {
        self.errors += i32::from(severity >= Severity::ERROR);
        self.write(text);
        if let Some(parent) = &self.parent {
            parent.borrow_mut().diagnose_raw(severity, text)?;
        }
        if severity >= Severity::FATAL {
            return Err(AbortCompilation::from_signal(b""));
        }
        Ok(())
    }

    pub fn diagnose(
        &mut self,
        position: &(impl DiagnosticPosition + ?Sized),
        info: &DiagnosticInfo,
        args: &[DiagnosticArg<'_>],
    ) -> Emission {
        let loc = position.diagnostic_pos();
        if self.is_flag_set(flag::ALWAYS_GENERATE_RICH_DIAGNOSTICS)
            || self.diagnostic_format == DiagnosticFormat::VISUAL_STUDIO
        {
            return self.diagnose_rich(
                &GenericDiagnostic {
                    code: i64::from(info.id),
                    severity: info.severity,
                    message: format_diagnostic_message(info.message_format, args),
                    primary_span: DiagnosticSpan {
                        range: SourceRange {
                            begin: loc,
                            end: loc,
                        },
                        message: Vec::new(),
                    },
                    secondary_spans: Vec::new(),
                    notes: Vec::new(),
                },
                Some(info),
            );
        }
        let severity = self.effective_severity(info, loc);
        if severity == Severity::DISABLE {
            return Ok(false);
        }
        let formatted = self.format_legacy(&Diagnostic {
            message: format_diagnostic_message(info.message_format, args),
            loc,
            id: info.id,
            severity,
        });
        self.emit_legacy(severity, &formatted)?;
        Ok(true)
    }

    pub fn diagnose_without_source_view(
        &mut self,
        position: &(impl DiagnosticPosition + ?Sized),
        info: &DiagnosticInfo,
        args: &[DiagnosticArg<'_>],
    ) -> Emission {
        let flags = self.flags;
        self.reset_flag(flag::SOURCE_LOCATION_LINE);
        let emitted = self.diagnose(position, info, args)?;
        self.flags = flags;
        Ok(emitted)
    }

    fn emit_legacy(&mut self, severity: Severity, formatted: &[u8]) -> Emission<()> {
        self.errors += i32::from(severity >= Severity::ERROR);
        self.write(formatted);
        if let Some(parent) = &self.parent {
            parent.borrow_mut().emit_legacy(severity, formatted)?;
        }
        if severity >= Severity::FATAL {
            return Err(AbortCompilation::from_signal(formatted));
        }
        Ok(())
    }

    fn format_legacy(&self, diagnostic: &Diagnostic) -> Vec<u8> {
        let mut out = Vec::new();
        let source_view = self
            .source_manager
            .as_ref()
            .and_then(|manager| manager.find_source_view_recursively(diagnostic.loc));
        let location = source_view
            .as_ref()
            .map_or_else(HumaneSourceLoc::default, |view| {
                view.read()
                    .unwrap()
                    .humane_loc(diagnostic.loc, SourceLocType::Nominal)
            });
        format_legacy_header(&location, diagnostic, self.flags, &mut out);
        if let Some(view) = &source_view {
            let first_initiation = view.read().unwrap().initiating_loc();
            let mut current = Arc::clone(view);
            loop {
                let location = {
                    let current = current.read().unwrap();
                    let location = current.initiating_loc();
                    if !location.is_valid()
                        || current.file().read().unwrap().path().kind != PathKind::TokenPaste
                    {
                        break;
                    }
                    location
                };
                let Some(initiating) = self
                    .source_manager
                    .as_ref()
                    .and_then(|m| m.find_source_view(location))
                else {
                    break;
                };
                let info = &misc::SEE_TOKEN_PASTE_LOCATION;
                let note = Diagnostic {
                    message: format_diagnostic_message(info.message_format, &[]),
                    loc: first_initiation,
                    id: info.id,
                    severity: info.severity,
                };
                let paste = initiating
                    .read()
                    .unwrap()
                    .humane_loc(first_initiation, SourceLocType::Nominal);
                format_legacy_header(&paste, &note, self.flags, &mut out);
                current = initiating;
            }
            if self.flags & (flag::LANGUAGE_SERVER | flag::SOURCE_LOCATION_LINE) != 0 {
                append_legacy_source(
                    &mut out,
                    view,
                    diagnostic.loc,
                    self.source_location_lexer,
                    self.flags,
                    self.source_line_max_length,
                );
            }
            if self.is_flag_set(flag::VERBOSE_PATH) {
                let (mut actual, path, manager) = {
                    let view = view.read().unwrap();
                    let actual = view.humane_loc(diagnostic.loc, SourceLocType::Actual);
                    let file = view.file().read().unwrap();
                    (
                        actual,
                        file.path().found_path.clone(),
                        file.source_manager(),
                    )
                };
                actual.path.found_path = manager.resolve_verbose_path(&path);
                if actual.path.found_path != location.path.found_path
                    || actual.line != location.line
                    || actual.column != location.column
                {
                    format_legacy_header(&actual, diagnostic, self.flags, &mut out);
                }
            }
        }
        out
    }

    pub fn diagnose_rich(
        &mut self,
        diagnostic: &GenericDiagnostic,
        info: Option<&DiagnosticInfo>,
    ) -> Emission {
        let source_manager = self.source_manager.clone();
        self.emit_rich(diagnostic, info, source_manager.as_ref())
    }

    fn emit_rich(
        &mut self,
        diagnostic: &GenericDiagnostic,
        info: Option<&DiagnosticInfo>,
        source_manager: Option<&SourceManager>,
    ) -> Emission {
        let severity = info.map_or(diagnostic.severity, |info| {
            self.effective_severity(info, diagnostic.primary_span.range.begin)
        });
        if severity == Severity::DISABLE {
            return Ok(false);
        }
        let mut diagnostic = diagnostic.clone();
        diagnostic.severity = severity;
        self.errors += i32::from(severity >= Severity::ERROR);
        let message = if self.is_flag_set(flag::MACHINE_READABLE_DIAGNOSTICS) {
            render_diagnostic_machine_readable(
                self.source_location_lexer,
                source_manager.expect("machine-readable diagnostics require a source manager"),
                &diagnostic,
            )
        } else {
            render_diagnostic(
                self.source_location_lexer,
                source_manager,
                DiagnosticRenderOptions {
                    enable_terminal_colors: self.should_enable_terminal_colors(),
                    enable_unicode: self.should_enable_unicode(),
                    format: self.diagnostic_format,
                },
                &diagnostic,
            )
        };
        self.write(&message);
        if let Some(parent) = &self.parent {
            parent
                .borrow_mut()
                .emit_rich(&diagnostic, info, source_manager)?;
        }
        if severity >= Severity::FATAL {
            return Err(AbortCompilation::from_signal(&message));
        }
        Ok(true)
    }
}

pub struct DiagnosticSinkWriter(pub DiagnosticSinkRef);

impl DiagnosticOutput for DiagnosticSinkWriter {
    fn write(&self, bytes: &[u8]) -> SlangResult {
        self.0
            .borrow_mut()
            .diagnose_raw(Severity::NOTE, bytes)
            .expect("notes do not abort compilation");
        OK
    }
}

impl Write for DiagnosticSinkWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        DiagnosticOutput::write(self, bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
pub struct DiagnosticsLookup<'a> {
    diagnostics: Vec<&'a DiagnosticInfo>,
    ids: HashMap<i64, usize>,
    names: HashMap<Vec<u8>, usize>,
}

impl<'a> DiagnosticsLookup<'a> {
    pub fn new(infos: &[&'a DiagnosticInfo]) -> Self {
        let mut lookup = Self::default();
        lookup.add_all(infos);
        lookup
    }

    pub fn add(&mut self, info: &'a DiagnosticInfo) -> usize {
        let index = self.diagnostics.len();
        self.add_name(info.name, index);
        self.ids.entry(i64::from(info.id)).or_insert(index);
        self.diagnostics.push(info);
        index
    }

    pub fn add_all(&mut self, infos: &[&'a DiagnosticInfo]) {
        for info in infos {
            self.add(info);
        }
    }

    fn add_name(&mut self, name: &[u8], index: usize) {
        match self.names.entry(c_string_prefix(name).to_vec()) {
            Entry::Vacant(slot) => {
                slot.insert(index);
            }
            Entry::Occupied(_) => panic!("duplicate diagnostic name"),
        }
    }

    pub fn add_alias(&mut self, alias: &[u8], name: &[u8]) {
        let index = self.names[c_string_prefix(name)];
        self.add_name(alias, index);
    }

    pub fn by_id(&self, id: i64) -> Option<&'a DiagnosticInfo> {
        self.ids.get(&id).map(|&index| self.diagnostics[index])
    }

    pub fn by_exact_name(&self, name: &[u8]) -> Option<&'a DiagnosticInfo> {
        self.names.get(name).map(|&index| self.diagnostics[index])
    }

    pub fn by_name(&self, name: &[u8]) -> Option<&'a DiagnosticInfo> {
        let convention = name_convention_util::infer_convention(name);
        match convention {
            NameConvention::INVALID => None,
            NameConvention::LOWER_CAMEL => self.by_exact_name(name),
            _ => {
                let mut normalized = Vec::new();
                name_convention_util::convert_from(
                    convention.style(),
                    name,
                    NameConvention::LOWER_CAMEL,
                    &mut normalized,
                );
                self.by_exact_name(&normalized)
            }
        }
    }

    pub fn diagnostics(&self) -> &[&'a DiagnosticInfo] {
        &self.diagnostics
    }
}

pub enum ExceptionDiagnostic<'a> {
    Abort(&'a AbortCompilation),
    Exception(&'a [u8]),
    Unknown,
}

pub fn output_exception_diagnostic(
    exception: ExceptionDiagnostic<'_>,
    sink: &mut DiagnosticSink,
    out: Option<&mut Option<Arc<[u8]>>>,
) {
    match exception {
        ExceptionDiagnostic::Abort(error) => {
            let _ = sink.diagnose_raw(Severity::ERROR, &error.message);
        }
        ExceptionDiagnostic::Exception(message) => {
            let _ = sink.diagnose_raw(Severity::INTERNAL, message);
        }
        ExceptionDiagnostic::Unknown => {
            let _ = sink.diagnose_raw(Severity::FATAL, b"An unknown exception occurred");
        }
    }
    sink.blob_if_needed(out);
}
