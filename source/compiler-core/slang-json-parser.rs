// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-parser.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::{DiagnosticArg, DiagnosticSink, Emission, append_general_float},
    json_diagnostics as diagnostics,
    json_lexer::{JsonLexer, JsonTokenType},
    source_loc::SourceLoc,
    string_escape_util::{EscapeStyle, append_quoted},
};

pub trait JsonListener {
    fn start_object(&mut self, location: SourceLoc);
    fn end_object(&mut self, location: SourceLoc);
    fn start_array(&mut self, location: SourceLoc);
    fn end_array(&mut self, location: SourceLoc);
    fn add_quoted_key(&mut self, key: &[u8], location: SourceLoc);
    fn add_unquoted_key(&mut self, key: &[u8], location: SourceLoc);
    fn add_lexeme_value(&mut self, kind: JsonTokenType, value: &[u8], location: SourceLoc);
    fn add_integer_value(&mut self, value: i64, location: SourceLoc);
    fn add_float_value(&mut self, value: f64, location: SourceLoc);
    fn add_bool_value(&mut self, value: bool, location: SourceLoc);
    fn add_string_value(&mut self, value: &[u8], location: SourceLoc);
    fn add_null_value(&mut self, location: SourceLoc);
}

pub fn parse_json(
    lexer: &mut JsonLexer,
    listener: &mut dyn JsonListener,
    sink: &mut DiagnosticSink,
) -> Emission<bool> {
    let mut parser = Parser {
        lexer,
        listener,
        sink,
    };
    if !parser.value()? {
        return Ok(false);
    }
    Ok(parser
        .lexer
        .expect(JsonTokenType::EndOfFile, parser.sink)?
        .is_some())
}

struct Parser<'a> {
    lexer: &'a mut JsonLexer,
    listener: &'a mut dyn JsonListener,
    sink: &'a mut DiagnosticSink,
}

impl Parser<'_> {
    fn value(&mut self) -> Emission<bool> {
        use JsonTokenType::*;
        let token = self.lexer.peek();
        match token.kind {
            True | False | Null | IntegerLiteral | FloatLiteral | StringLiteral => {
                self.listener.add_lexeme_value(
                    token.kind,
                    self.lexer.lexeme(token),
                    token.location,
                );
                self.lexer.advance(self.sink)?;
                Ok(true)
            }
            LBrace => self.object(),
            LBracket => self.array(),
            Invalid => Ok(false),
            _ => {
                self.sink.diagnose(
                    &token.location,
                    &diagnostics::UNEXPECTED_TOKEN,
                    &[DiagnosticArg::Bytes(token.kind.description())],
                )?;
                Ok(false)
            }
        }
    }

    fn object(&mut self) -> Emission<bool> {
        use JsonTokenType::*;
        let Some(open) = self.lexer.expect(LBrace, self.sink)? else {
            return Ok(false);
        };
        self.listener.start_object(open.location);
        if let Some(close) = self.lexer.advance_if(RBrace, self.sink)? {
            self.listener.end_object(close.location);
            return Ok(true);
        }
        loop {
            let Some(key) = self.lexer.expect(StringLiteral, self.sink)? else {
                return Ok(false);
            };
            self.listener
                .add_quoted_key(self.lexer.lexeme(key), key.location);
            if self.lexer.expect(Colon, self.sink)?.is_none() || !self.value()? {
                return Ok(false);
            }
            if self.lexer.advance_if(Comma, self.sink)?.is_none() {
                break;
            }
        }
        let Some(close) = self.lexer.expect(RBrace, self.sink)? else {
            return Ok(false);
        };
        self.listener.end_object(close.location);
        Ok(true)
    }

    fn array(&mut self) -> Emission<bool> {
        use JsonTokenType::*;
        let Some(open) = self.lexer.expect(LBracket, self.sink)? else {
            return Ok(false);
        };
        self.listener.start_array(open.location);
        if let Some(close) = self.lexer.advance_if(RBracket, self.sink)? {
            self.listener.end_array(close.location);
            return Ok(true);
        }
        loop {
            if !self.value()? {
                return Ok(false);
            }
            if self.lexer.advance_if(Comma, self.sink)?.is_none() {
                break;
            }
        }
        let Some(close) = self.lexer.expect(RBracket, self.sink)? else {
            return Ok(false);
        };
        self.listener.end_array(close.location);
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndentationStyle {
    Allman,
    Knr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum LocationType {
    Object,
    Array,
    Comma,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Location {
    BeforeOpenObject,
    BeforeCloseObject,
    AfterOpenObject,
    AfterCloseObject,
    BeforeOpenArray,
    BeforeCloseArray,
    AfterOpenArray,
    AfterCloseArray,
    FieldComma,
    Comma,
    CountOf,
}

impl Location {
    pub const fn kind(self) -> LocationType {
        if self.is_object() {
            LocationType::Object
        } else if self.is_comma() {
            LocationType::Comma
        } else {
            LocationType::Array
        }
    }

    pub const fn is_object_like(self) -> bool {
        self as i32 <= Self::AfterCloseArray as i32
    }

    pub const fn is_object(self) -> bool {
        self as i32 <= Self::AfterCloseObject as i32
    }

    pub const fn is_array(self) -> bool {
        self as i32 >= Self::BeforeOpenArray as i32 && self.is_object_like()
    }

    pub const fn is_comma(self) -> bool {
        self as i32 >= Self::FieldComma as i32
    }

    pub const fn is_open(self) -> bool {
        self.is_object_like() && self as i32 & 1 == 0
    }

    pub const fn is_close(self) -> bool {
        self.is_object_like() && self as i32 & 1 != 0
    }

    pub const fn is_before(self) -> bool {
        self.is_object_like() && self as i32 & 2 == 0
    }

    pub const fn is_after(self) -> bool {
        self.is_object_like() && self as i32 & 2 != 0
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Container {
    Root,
    Object,
    Array,
}

pub struct JsonWriter {
    output: Vec<u8>,
    containers: Vec<Container>,
    container: Container,
    has_previous: bool,
    has_key: bool,
    format: IndentationStyle,
    line_length_limit: isize,
    line_start: usize,
    indent: usize,
    emitted_indent: Option<usize>,
}

impl JsonWriter {
    pub fn new(format: IndentationStyle, line_length_limit: isize) -> Self {
        Self {
            output: Vec::new(),
            containers: Vec::new(),
            container: Container::Root,
            has_previous: false,
            has_key: false,
            format,
            line_length_limit,
            line_start: 0,
            indent: 0,
            emitted_indent: None,
        }
    }

    pub fn builder(&mut self) -> &mut Vec<u8> {
        &mut self.output
    }

    fn emit_indent(&mut self) {
        if self.emitted_indent.is_none() {
            self.output
                .extend(std::iter::repeat_n(b' ', self.indent * 4));
            self.emitted_indent = Some(self.indent);
        }
    }

    fn maybe_next_line(&mut self) {
        if self.emitted_indent.take().is_some() {
            self.output.push(b'\n');
            self.line_start = self.output.len();
        }
    }

    fn line_length(&self) -> usize {
        self.emitted_indent
            .map_or(0, |indent| self.output.len() - self.line_start - indent * 4)
    }

    fn format_at(&mut self, location: Location) {
        if location.is_comma() {
            if self.format == IndentationStyle::Allman
                || location == Location::FieldComma
                || (self.line_length_limit > 0
                    && self.line_length() > self.line_length_limit as usize)
            {
                self.maybe_next_line();
            }
        } else if location.is_before() {
            if self.format == IndentationStyle::Allman || location.is_close() {
                self.maybe_next_line();
            }
            if location.is_close() {
                self.indent -= 1;
            }
        } else {
            self.maybe_next_line();
            if location.is_open() {
                self.indent += 1;
            }
        }
    }

    fn maybe_comma(&mut self, location: Location) {
        if self.has_previous {
            self.emit_indent();
            self.output.extend_from_slice(b", ");
            self.format_at(location);
        }
    }

    fn can_write_value(&self) -> bool {
        match self.container {
            Container::Root => !self.has_previous,
            Container::Array => true,
            Container::Object => self.has_key,
        }
    }

    fn start_container(
        &mut self,
        container: Container,
        before: Location,
        after: Location,
        token: u8,
    ) {
        assert!(self.can_write_value());
        self.maybe_comma(Location::Comma);
        self.format_at(before);
        self.emit_indent();
        self.output.push(token);
        self.format_at(after);
        self.containers.push(self.container);
        self.container = container;
        self.has_previous = false;
        self.has_key = false;
    }

    fn finish_container(
        &mut self,
        container: Container,
        before: Location,
        after: Location,
        token: u8,
    ) {
        assert!(self.container == container);
        self.format_at(before);
        self.emit_indent();
        self.output.push(token);
        self.format_at(after);
        self.container = self.containers.pop().expect("parent JSON container");
        self.finish_value();
    }

    fn start_key(&mut self) {
        assert!(self.container == Container::Object && !self.has_key);
        self.maybe_comma(Location::FieldComma);
        self.emit_indent();
    }

    fn finish_key(&mut self) {
        self.output.extend_from_slice(b" : ");
        self.has_key = true;
        self.has_previous = false;
    }

    fn start_value(&mut self) {
        assert!(self.can_write_value());
        self.maybe_comma(Location::Comma);
        self.emit_indent();
    }

    fn finish_value(&mut self) {
        self.has_previous = true;
        self.has_key = false;
    }

    fn write_quoted(&mut self, bytes: &[u8]) {
        let handler = EscapeStyle::Json.handler().expect("JSON escape handler");
        let _ = append_quoted(handler, bytes, &mut self.output);
    }

    fn write_value(&mut self, bytes: &[u8]) {
        self.start_value();
        self.output.extend_from_slice(bytes);
        self.finish_value();
    }
}

impl JsonListener for JsonWriter {
    fn start_object(&mut self, _: SourceLoc) {
        self.start_container(
            Container::Object,
            Location::BeforeOpenObject,
            Location::AfterOpenObject,
            b'{',
        );
    }

    fn end_object(&mut self, _: SourceLoc) {
        self.finish_container(
            Container::Object,
            Location::BeforeCloseObject,
            Location::AfterCloseObject,
            b'}',
        );
    }

    fn start_array(&mut self, _: SourceLoc) {
        self.start_container(
            Container::Array,
            Location::BeforeOpenArray,
            Location::AfterOpenArray,
            b'[',
        );
    }

    fn end_array(&mut self, _: SourceLoc) {
        self.finish_container(
            Container::Array,
            Location::BeforeCloseArray,
            Location::AfterCloseArray,
            b']',
        );
    }

    fn add_unquoted_key(&mut self, key: &[u8], _: SourceLoc) {
        self.start_key();
        self.write_quoted(key);
        self.finish_key();
    }

    fn add_quoted_key(&mut self, key: &[u8], _: SourceLoc) {
        assert!(key.len() >= 2 && key[0] == b'"' && key[key.len() - 1] == b'"');
        self.start_key();
        self.output.extend_from_slice(key);
        self.finish_key();
    }

    fn add_lexeme_value(&mut self, kind: JsonTokenType, value: &[u8], _: SourceLoc) {
        use JsonTokenType::*;
        let bytes = match kind {
            IntegerLiteral | FloatLiteral | StringLiteral => value,
            True => b"true",
            False => b"false",
            Null => b"null",
            _ => panic!("only JSON value tokens can be written"),
        };
        self.write_value(bytes);
    }

    fn add_integer_value(&mut self, value: i64, _: SourceLoc) {
        self.write_value(value.to_string().as_bytes());
    }

    fn add_float_value(&mut self, value: f64, _: SourceLoc) {
        self.start_value();
        append_general_float(&mut self.output, value);
        self.finish_value();
    }

    fn add_bool_value(&mut self, value: bool, _: SourceLoc) {
        self.write_value(if value { b"true" } else { b"false" });
    }

    fn add_null_value(&mut self, _: SourceLoc) {
        self.write_value(b"null");
    }

    fn add_string_value(&mut self, value: &[u8], _: SourceLoc) {
        self.start_value();
        self.write_quoted(value);
        self.finish_value();
    }
}
