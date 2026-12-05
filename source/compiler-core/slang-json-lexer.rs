// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-lexer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::Arc;

use crate::{
    char_util::hex_char,
    diagnostic_sink::{DiagnosticArg, DiagnosticInfo, DiagnosticSink, Emission},
    json_diagnostics as diagnostics,
    source_loc::{SourceLoc, SourceViewRef},
    string_escape_util::{JsonScanError, scan_json_quoted_tail},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum JsonTokenType {
    #[default]
    Invalid,
    IntegerLiteral,
    FloatLiteral,
    StringLiteral,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    True,
    False,
    Null,
    EndOfFile,
    CountOf,
}

impl JsonTokenType {
    pub const fn description(self) -> &'static [u8] {
        match self {
            Self::Invalid => b"invalid",
            Self::IntegerLiteral => b"integer literal",
            Self::FloatLiteral => b"float literal",
            Self::StringLiteral => b"string literal",
            Self::LBracket => b"[",
            Self::RBracket => b"]",
            Self::LBrace => b"{",
            Self::RBrace => b"}",
            Self::Comma => b",",
            Self::Colon => b":",
            Self::True => b"true",
            Self::False => b"false",
            Self::Null => b"null",
            Self::EndOfFile => b"end of file",
            Self::CountOf => panic!("JSON token type not known"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct JsonToken {
    pub kind: JsonTokenType,
    pub location: SourceLoc,
    pub length: u32,
}

pub struct JsonLexer {
    content: Arc<[u8]>,
    start: SourceLoc,
    cursor: usize,
    next: JsonToken,
}

impl JsonLexer {
    pub fn new(view: &SourceViewRef, sink: &mut DiagnosticSink) -> Emission<Self> {
        let (content, start) = {
            let view = view.read().unwrap();
            (
                view.content().expect("JSON source file content"),
                view.range().begin,
            )
        };
        Self::from_content(content, start, sink)
    }

    fn from_content(
        content: Arc<[u8]>,
        start: SourceLoc,
        sink: &mut DiagnosticSink,
    ) -> Emission<Self> {
        let mut lexer = Self {
            content,
            start,
            cursor: 0,
            next: JsonToken::default(),
        };
        lexer.advance(sink)?;
        Ok(lexer)
    }

    pub fn peek(&self) -> JsonToken {
        self.next
    }

    pub fn peek_type(&self) -> JsonTokenType {
        self.next.kind
    }

    pub fn peek_location(&self) -> SourceLoc {
        self.next.location
    }

    pub fn lexeme(&self, token: JsonToken) -> &[u8] {
        let offset = (token.location.raw() - self.start.raw()) as usize;
        &self.content[offset..offset + token.length as usize]
    }

    pub fn peek_lexeme(&self) -> &[u8] {
        self.lexeme(self.next)
    }

    pub fn expect(
        &mut self,
        kind: JsonTokenType,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<JsonToken>> {
        if self.peek_type() == kind {
            return self.advance_if(kind, sink);
        }
        sink.diagnose(
            &self.next.location,
            &diagnostics::UNEXPECTED_TOKEN_EXPECTED_TOKEN_TYPE,
            &[
                DiagnosticArg::Bytes(self.next.kind.description()),
                DiagnosticArg::Bytes(kind.description()),
            ],
        )?;
        Ok(None)
    }

    pub fn advance_if(
        &mut self,
        kind: JsonTokenType,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<JsonToken>> {
        if self.next.kind != kind {
            return Ok(None);
        }
        let token = self.next;
        self.advance(sink)?;
        Ok(Some(token))
    }

    pub fn advance(&mut self, sink: &mut DiagnosticSink) -> Emission<JsonTokenType> {
        use JsonTokenType::*;
        let mut cursor = self.cursor;
        let (kind, start) = loop {
            let start = cursor;
            let byte = self.byte(cursor);
            cursor += 1;
            let kind = match byte {
                0 => {
                    cursor = start;
                    EndOfFile
                }
                b'"' => {
                    if let Some(end) = self.lex_string(cursor, sink)? {
                        cursor = end;
                        StringLiteral
                    } else {
                        cursor = start;
                        Invalid
                    }
                }
                b'/' => {
                    // Match the initial scanner cursor used by Slang's comment test.
                    match self.byte(self.cursor) {
                        b'/' => {
                            cursor = self.lex_line_comment(cursor);
                            continue;
                        }
                        b'*' => {
                            if let Some(end) = self.lex_block_comment(cursor, sink)? {
                                cursor = end;
                                continue;
                            }
                        }
                        _ => {}
                    }
                    cursor = start;
                    Invalid
                }
                b' ' | b'\t' | b'\n' | b'\r' => {
                    while matches!(self.byte(cursor), b' ' | b'\t' | b'\n' | b'\r') {
                        cursor += 1;
                    }
                    continue;
                }
                b':' => Colon,
                b',' => Comma,
                b'[' => LBracket,
                b']' => RBracket,
                b'{' => LBrace,
                b'}' => RBrace,
                b'-' | b'0'..=b'9' => {
                    if let Some((kind, end)) = self.lex_number(start, sink)? {
                        cursor = end;
                        kind
                    } else {
                        cursor = start;
                        Invalid
                    }
                }
                b't' | b'f' | b'n' => {
                    let (suffix, kind): (&[u8], _) = match byte {
                        b't' => (b"rue", True),
                        b'f' => (b"alse", False),
                        _ => (b"ull", Null),
                    };
                    if self.content[cursor..].starts_with(suffix) {
                        cursor += suffix.len();
                        kind
                    } else {
                        self.diagnose(start, &diagnostics::EXPECTING_VALUE_NAME, sink)?;
                        cursor = start;
                        Invalid
                    }
                }
                _ => {
                    let hex = [b'0', b'x', hex_char(byte >> 4), hex_char(byte & 15)];
                    let single = [byte];
                    let text: &[u8] = if (b'!'..b'~').contains(&byte) {
                        &single
                    } else {
                        &hex
                    };
                    sink.diagnose(
                        &self.location(start),
                        &diagnostics::UNEXPECTED_CHARACTER,
                        &[DiagnosticArg::Bytes(text)],
                    )?;
                    cursor = start;
                    Invalid
                }
            };
            break (kind, start);
        };
        self.next = JsonToken {
            kind,
            location: self.location(start),
            length: (cursor - start) as u32,
        };
        self.cursor = cursor;
        Ok(kind)
    }

    fn byte(&self, cursor: usize) -> u8 {
        self.content.get(cursor).copied().unwrap_or(0)
    }

    fn location(&self, cursor: usize) -> SourceLoc {
        self.start.offset(cursor as i64)
    }

    fn diagnose(
        &self,
        cursor: usize,
        info: &DiagnosticInfo,
        sink: &mut DiagnosticSink,
    ) -> Emission<()> {
        sink.diagnose(&self.location(cursor), info, &[])?;
        Ok(())
    }

    fn lex_line_comment(&self, mut cursor: usize) -> usize {
        loop {
            let byte = self.byte(cursor);
            match byte {
                b'\n' | b'\r' => {
                    return cursor + 1 + usize::from(byte ^ self.byte(cursor + 1) == b'\n' ^ b'\r');
                }
                0 => return cursor,
                _ => cursor += 1,
            }
        }
    }

    fn lex_block_comment(
        &self,
        mut cursor: usize,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<usize>> {
        loop {
            match self.byte(cursor) {
                0 => {
                    self.diagnose(cursor + 1, &diagnostics::END_OF_FILE_IN_COMMENT, sink)?;
                    return Ok(None);
                }
                b'*' if self.byte(cursor + 1) == b'/' => return Ok(Some(cursor + 2)),
                _ => cursor += 1,
            }
        }
    }

    fn lex_string(&self, cursor: usize, sink: &mut DiagnosticSink) -> Emission<Option<usize>> {
        let (position, diagnostic) = match scan_json_quoted_tail(&self.content, cursor) {
            Ok(end) => return Ok(Some(end)),
            Err(JsonScanError::EndOfFile(position)) => {
                (position, &diagnostics::END_OF_FILE_IN_LITERAL)
            }
            Err(JsonScanError::InvalidHexDigit(position)) => {
                (position, &diagnostics::EXPECTING_A_HEX_DIGIT)
            }
        };
        self.diagnose(position, diagnostic, sink)?;
        Ok(None)
    }

    fn lex_number(
        &self,
        start: usize,
        sink: &mut DiagnosticSink,
    ) -> Emission<Option<(JsonTokenType, usize)>> {
        let mut cursor = start + usize::from(self.byte(start) == b'-');
        let mut kind = JsonTokenType::IntegerLiteral;
        if self.byte(cursor) == b'0' {
            cursor += 1;
        } else {
            cursor = self.end_of_digits(cursor);
        }
        if self.byte(cursor) == b'.' {
            kind = JsonTokenType::FloatLiteral;
            cursor += 1;
            if !self.byte(cursor).is_ascii_digit() {
                self.diagnose(cursor, &diagnostics::EXPECTING_A_DIGIT, sink)?;
                return Ok(None);
            }
            cursor = self.end_of_digits(cursor);
        }
        if matches!(self.byte(cursor), b'e' | b'E') {
            kind = JsonTokenType::FloatLiteral;
            cursor += 1;
            cursor += usize::from(matches!(self.byte(cursor), b'+' | b'-'));
            if !self.byte(cursor).is_ascii_digit() {
                self.diagnose(cursor, &diagnostics::EXPECTING_A_DIGIT, sink)?;
                return Ok(None);
            }
            cursor = self.end_of_digits(cursor);
        }
        Ok(Some((kind, cursor)))
    }

    fn end_of_digits(&self, mut cursor: usize) -> usize {
        while self.byte(cursor).is_ascii_digit() {
            cursor += 1;
        }
        cursor
    }

    pub fn calculate_lexeme_location(text: &[u8]) -> &[u8] {
        let mut sink = DiagnosticSink::new(None, None);
        let lexer = Self::from_content(Arc::from(text), SourceLoc::default(), &mut sink)
            .expect("the JSON lexer emits no fatal diagnostic");
        let token = lexer.peek();
        if token.kind == JsonTokenType::Invalid {
            return &text[..0];
        }
        let offset = token.location.raw() as usize;
        &text[offset..offset + token.length as usize]
    }
}
