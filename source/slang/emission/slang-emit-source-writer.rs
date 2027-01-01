// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/emission/slang-emit-source-writer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    char_encode::code_point_count,
    name::{Name, get_unowned_text},
    source_loc::{HumaneSourceLoc, SourceLoc, SourceLocType, SourceManager, c_string_prefix},
    source_map::{Entry, SourceMap},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LineDirectiveMode {
    #[default]
    Default = 0,
    None = 1,
    Standard = 2,
    Glsl = 3,
    SourceMap = 4,
}

#[derive(Default, Clone, Copy)]
pub struct NameLoc<'a> {
    pub name: Option<&'a Name>,
    pub loc: SourceLoc,
}

#[derive(Default, Clone, Copy)]
pub struct StringSliceLoc<'a> {
    pub name: &'a [u8],
    pub loc: SourceLoc,
}

#[derive(Default)]
pub struct SourceWriter<'a> {
    output: Vec<u8>,
    loc: HumaneSourceLoc,
    next: SourceLoc,
    target: HumaneSourceLoc,
    offset: usize,
    line: usize,
    column: usize,
    pending: bool,
    suppressed: bool,
    in_line: bool,
    indentation: isize,
    manager: Option<&'a SourceManager>,
    ids: HashMap<Vec<u8>, usize>,
    map: Option<&'a mut SourceMap>,
    mode: LineDirectiveMode,
}

impl<'a> SourceWriter<'a> {
    pub fn new(
        manager: Option<&'a SourceManager>,
        mode: LineDirectiveMode,
        map: Option<&'a mut SourceMap>,
    ) -> Self {
        Self {
            manager,
            mode,
            map,
            ..Self::default()
        }
    }
    pub fn source_manager(&self) -> Option<&SourceManager> {
        self.manager
    }
    pub fn source_map(&self) -> Option<&SourceMap> {
        self.map.as_deref()
    }
    pub fn line_directive_mode(&self) -> LineDirectiveMode {
        self.mode
    }
    pub fn content(&self) -> &[u8] {
        &self.output
    }
    // Taking the text does not reset indentation, source positions or GLSL IDs.
    pub fn clear_content(&mut self) {
        self.output.clear()
    }
    pub fn content_and_clear(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.output)
    }
    pub fn indent(&mut self) {
        self.indentation += 1;
    }
    pub fn dedent(&mut self) {
        self.indentation -= 1;
    }
    pub fn suppress_line_directive(&mut self) {
        self.suppressed = true;
    }
    pub fn resume_line_directive(&mut self) {
        self.suppressed = false;
    }
    pub fn emit_raw_text_span(&mut self, text: &[u8]) {
        self.output.extend_from_slice(text);
    }
    pub fn emit_raw_text(&mut self, text: &std::ffi::CStr) {
        self.emit_raw_text_span(text.to_bytes());
    }
    pub fn emit(&mut self, text: impl AsRef<[u8]>) {
        for span in text.as_ref().split_inclusive(|&byte| byte == b'\n') {
            self.flush_location();
            if !self.in_line && span[0] != b'\n' {
                self.in_line = true;
                for _ in 0..self.indentation {
                    self.emit_raw_text_span(b"    ");
                    self.loc.column += 4;
                }
            }
            self.emit_raw_text_span(span);
            self.loc.column += span.len() as isize;
            if span.ends_with(b"\n") {
                self.loc.line += 1;
                self.loc.column = 1;
                self.in_line = false;
            }
        }
    }
    pub fn emit_char(&mut self, c: u8) {
        self.emit([c]);
    }
    pub fn emit_name(&mut self, name: Option<&Name>) {
        self.emit(get_unowned_text(name));
    }
    pub fn emit_name_at(&mut self, name: NameLoc<'_>) {
        self.advance_to_source_location_if_valid(name.loc);
        self.emit_name(name.name);
    }
    pub fn emit_slice_at(&mut self, name: StringSliceLoc<'_>) {
        self.advance_to_source_location_if_valid(name.loc);
        self.emit(name.name);
    }
    pub fn emit_int32(&mut self, value: i32) {
        self.emit_int64(value.into());
    }
    pub fn emit_uint32(&mut self, value: u32) {
        self.emit_uint64(value.into());
    }
    pub fn emit_int64(&mut self, value: i64) {
        self.emit(value.to_string());
    }
    pub fn emit_uint64(&mut self, value: u64) {
        self.emit(value.to_string());
    }

    pub fn emit_double(&mut self, value: f64) {
        if !value.is_finite() {
            if value.is_sign_negative() {
                self.emit_char(b'-');
            }
            self.emit(if value.is_nan() { "nan" } else { "inf" });
            return;
        }
        // The scientific stream has 17 fractional digits. The general
        // stream has 17 significant digits, including the leading one.
        let scientific = libm::frexp(value).1.abs() >= 17;
        let precision = if scientific { 17 } else { 16 };
        let number = format!("{:.*e}", precision, value.abs());
        let (mantissa, exp) = number.split_once('e').unwrap();
        let exp = exp.parse::<i32>().unwrap();
        let mut digits = mantissa.replace('.', "");
        let use_exp = scientific || !(-4..17).contains(&exp);
        let point = if use_exp { 1 } else { 1 + exp };
        if point <= 0 {
            digits = format!("0.{}{}", "0".repeat((-point) as usize), digits);
        } else {
            digits.insert(point as usize, '.');
        }
        while digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') {
            digits.push('0');
        }
        if value.is_sign_negative() {
            self.emit_char(b'-');
        }
        self.emit(digits);
        if use_exp {
            self.emit(format!("e{exp:+03}"));
        }
    }
    pub fn advance_to_source_location_if_valid(&mut self, loc: SourceLoc) {
        if loc.is_valid() {
            self.advance_to_source_location(loc);
        }
    }
    pub fn advance_to_source_location(&mut self, loc: SourceLoc) {
        if self.mode == LineDirectiveMode::None && self.map.is_none() {
            return;
        }
        if !loc.is_valid() {
            self.pending |= self.next.is_valid() && self.target.line != self.loc.line;
        } else if self.next == loc {
            self.pending |= self.target.line > 0;
        } else {
            let target = self
                .manager
                .expect("source locations require a source manager")
                .humane_loc(loc, SourceLocType::Emit);
            if target.line > 0 {
                self.pending = true;
                self.target = target;
            }
            self.next = loc;
        }
    }

    fn flush_location(&mut self) {
        if !std::mem::take(&mut self.pending) || self.target.line <= 0 {
            return;
        }
        if !self.suppressed
            && !matches!(
                self.mode,
                LineDirectiveMode::None | LineDirectiveMode::SourceMap
            )
        {
            let new_path = c_string_prefix(&self.target.path.found_path)
                != c_string_prefix(&self.loc.path.found_path);
            let delta = self.target.line - self.loc.line;
            if !new_path && (1..=3).contains(&delta) {
                for _ in 0..delta {
                    self.emit_char(b'\n');
                }
                assert_eq!(self.target.line, self.loc.line);
            } else if new_path || delta != 0 || self.target.column < self.loc.column {
                self.emit_line_directive(new_path);
                self.loc.clone_from(&self.target);
                self.loc.column = 1;
            }
        }
        if self.map.is_some() {
            self.calc_location();
            let map = self.map.as_deref_mut().unwrap();
            map.advance_to_line(self.line);
            let source_file_index = map.source_file_index(self.target.path.name()) as isize;
            map.add_entry(Entry {
                source_file_index,
                source_line: self.target.line - 1,
                source_column: self.target.column - 1,
                generated_column: self.column as isize,
                ..Entry::default()
            });
        }
    }
    fn emit_line_directive(&mut self, new_path: bool) {
        self.emit_raw_text_span(b"\n#line ");
        // The native directive buffer has 15 digits and a terminator.
        let line = self.target.line.to_string();
        self.emit_raw_text_span(&line.as_bytes()[..line.len().min(15)]);
        if new_path {
            self.output.push(b' ');
            let path = &self.target.path.found_path;
            match self.mode {
                LineDirectiveMode::Glsl => {
                    let next = self.ids.len();
                    let id = self.ids.entry(path.clone()).or_insert(next);
                    self.output.extend_from_slice(id.to_string().as_bytes());
                }
                LineDirectiveMode::Standard | LineDirectiveMode::Default => {
                    self.output.push(b'"');
                    self.output.extend(
                        path.iter()
                            .copied()
                            .filter(|&c| c != 0)
                            .map(|c| if c == b'\\' { b'/' } else { c }),
                    );
                    self.output.push(b'"');
                }
                _ => unreachable!(),
            }
        }
        self.output.push(b'\n');
    }
    // Only generated columns count Unicode code points. The logical
    // column used for line directives advances by the emitted byte count.
    fn calc_location(&mut self) {
        if self.offset >= self.output.len() {
            return;
        }
        let mut rest = &self.output[self.offset..];
        while let Some(i) = rest.iter().position(|&c| matches!(c, b'\n' | b'\r')) {
            let c = rest[i];
            rest = &rest[i + 1..];
            if rest.first().is_some_and(|d| c ^ d == b'\r' ^ b'\n') {
                rest = &rest[1..];
            }
            self.line += 1;
            self.column = 0;
        }
        self.offset = self.output.len();
        self.column += code_point_count(rest);
    }
}
