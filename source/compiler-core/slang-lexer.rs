// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-lexer.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

//! Slang source tokenization.

use std::{borrow::Cow, fmt::Write, ops::RangeInclusive, sync::Arc};

use crate::char_encode::{
    decode_utf8_point, encode_utf8_point, is_utf8_continuation_byte, is_utf8_leading_byte,
};
use crate::char_util::{hex_digit_value, is_alpha_or_digit, is_vertical_whitespace};
use crate::core_diagnostics::lexer as catalog;
use crate::diagnostic_sink::{
    DiagnosticArg, DiagnosticInfo, DiagnosticSink, Emission, Severity, format_diagnostic_message,
};
use crate::name::NamePool;
use crate::source_loc::{SourceFile, SourceLoc};
use crate::token::{
    AFTER_WHITESPACE, AT_START_OF_LINE, SCRUBBING_NEEDED, Token, TokenFlags, TokenType,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum CodePoint {
    Byte(u8),
    NonAscii,
    End,
}

use CodePoint::{Byte, End, NonAscii};

const MAX_LEX_ERROR_COUNT: i32 = 100;

/// A token sequence with its EOF sentinel stored after the readable tokens.
pub struct TokenList<'source> {
    tokens: Vec<Token<'source>>,
}

impl<'source> TokenList<'source> {
    pub fn new(tokens: Vec<Token<'source>>) -> Self {
        assert!(
            tokens
                .last()
                .is_some_and(|token| token.kind == TokenType::EndOfFile)
        );
        Self { tokens }
    }

    pub fn tokens(&self) -> &[Token<'source>] {
        &self.tokens[..self.tokens.len() - 1]
    }

    pub fn span(&self) -> TokenSpan<'_, 'source> {
        TokenSpan::new(&self.tokens, 0..=self.tokens.len() - 1)
    }

    pub fn into_vec(self) -> Vec<Token<'source>> {
        self.tokens
    }
}

/// A subsequence whose last stored token supplies the EOF sentinel location.
#[derive(Clone, Copy, Default)]
pub struct TokenSpan<'tokens, 'source> {
    tokens: &'tokens [Token<'source>],
}

impl<'tokens, 'source> TokenSpan<'tokens, 'source> {
    pub fn new(tokens: &'tokens [Token<'source>], range: RangeInclusive<usize>) -> Self {
        assert!(!range.is_empty());
        Self {
            tokens: &tokens[range],
        }
    }

    pub fn tokens(self) -> &'tokens [Token<'source>] {
        &self.tokens[..self.tokens.len().saturating_sub(1)]
    }
}

#[derive(Clone)]
pub struct ParsingCursor<'tokens, 'source> {
    position: Option<&'tokens Token<'source>>,
    next: Token<'source>,
}

impl ParsingCursor<'_, '_> {
    pub fn is_valid(&self) -> bool {
        self.position.is_some()
    }
}

impl PartialEq for ParsingCursor<'_, '_> {
    fn eq(&self, other: &Self) -> bool {
        self.position.map(std::ptr::from_ref) == other.position.map(std::ptr::from_ref)
    }
}

impl Eq for ParsingCursor<'_, '_> {}

#[derive(Clone)]
pub struct TokenReader<'tokens, 'source> {
    tokens: &'tokens [Token<'source>],
    index: usize,
    next: Token<'source>,
}

impl<'tokens, 'source> TokenReader<'tokens, 'source> {
    pub fn new(span: TokenSpan<'tokens, 'source>) -> Self {
        let mut reader = Self {
            tokens: span.tokens,
            index: 0,
            next: Self::eof_token(),
        };
        reader.update_lookahead();
        reader
    }

    pub fn eof_token() -> Token<'source> {
        Token::new(TokenType::EndOfFile, &[][..], SourceLoc::default(), 0)
    }

    pub fn cursor(&self) -> ParsingCursor<'tokens, 'source> {
        ParsingCursor {
            position: self.tokens.get(self.index),
            next: self.next.clone(),
        }
    }

    pub fn set_cursor(&mut self, cursor: ParsingCursor<'tokens, 'source>) {
        if let Some(token) = cursor.position {
            let byte_offset = std::ptr::from_ref(token).addr() - self.tokens.as_ptr().addr();
            let index = byte_offset / std::mem::size_of::<Token<'source>>();
            assert!(
                self.tokens
                    .get(index)
                    .is_some_and(|candidate| std::ptr::eq(candidate, token))
            );
            self.index = index;
        } else {
            assert!(self.tokens.is_empty());
            self.index = 0;
        }
        self.next = cursor.next;
    }

    pub fn is_at_cursor(&self, cursor: &ParsingCursor<'tokens, 'source>) -> bool {
        self.tokens.get(self.index).map(std::ptr::from_ref)
            == cursor.position.map(std::ptr::from_ref)
    }

    pub fn is_at_end(&self) -> bool {
        self.remaining() == 0
    }

    pub fn remaining(&self) -> usize {
        self.tokens.len().saturating_sub(1) - self.index
    }

    pub fn peek_token(&mut self) -> &mut Token<'source> {
        &mut self.next
    }

    pub fn peek_type(&self) -> TokenType {
        self.next.kind
    }

    pub fn peek_loc(&self) -> SourceLoc {
        self.next.loc
    }

    pub fn advance_token(&mut self) -> Token<'source> {
        let token = self.next.clone();
        if !self.is_at_end() {
            self.index += 1;
        }
        self.update_lookahead();
        token
    }

    fn update_lookahead(&mut self) {
        self.next = self
            .tokens
            .get(self.index)
            .cloned()
            .unwrap_or_else(Self::eof_token);
        if self.is_at_end() {
            self.next.kind = TokenType::EndOfFile;
        }
    }
}

impl Default for TokenReader<'_, '_> {
    fn default() -> Self {
        Self::new(TokenSpan::default())
    }
}

/// Returns the first token's byte span for diagnostic highlighting.
pub fn source_location_lexer(input: &[u8]) -> &[u8] {
    let decoded = SourceFile::decode_content_blob(Arc::from(input));
    let mut names = NamePool::default();
    let token = Lexer::new(&decoded, SourceLoc::from_raw(1), Some(&mut names)).lex_token();
    if token.kind == TokenType::Invalid {
        return &[];
    }
    input.get(..token.content().len()).unwrap_or_default()
}

/// Scans a source view starting at the given combined source location.
pub struct Lexer<'source, 'names> {
    input: &'source [u8],
    start: SourceLoc,
    cursor: usize,
    flags: TokenFlags,
    names: Option<&'names mut NamePool>,
    diagnostics: Vec<Diagnostic>,
    error_count: usize,
    suppress_diagnostics: bool,
}

/// A position between tokens, independent of the borrowed source bytes and name pool.
#[derive(Clone, Copy)]
pub(crate) struct LexerCheckpoint {
    cursor: usize,
    flags: TokenFlags,
}

impl Default for LexerCheckpoint {
    fn default() -> Self {
        Self {
            cursor: 0,
            flags: AT_START_OF_LINE | AFTER_WHITESPACE,
        }
    }
}

impl<'source, 'names> Lexer<'source, 'names> {
    pub fn new(
        input: &'source [u8],
        start: SourceLoc,
        names: Option<&'names mut NamePool>,
    ) -> Self {
        Self {
            input,
            start,
            cursor: 0,
            flags: AT_START_OF_LINE | AFTER_WHITESPACE,
            names,
            diagnostics: Vec::new(),
            error_count: 0,
            suppress_diagnostics: false,
        }
    }

    pub fn suppress_diagnostics(&mut self, suppress: bool) {
        self.suppress_diagnostics = suppress;
    }

    pub(crate) fn resume(&mut self, checkpoint: LexerCheckpoint) {
        assert!(checkpoint.cursor <= self.input.len());
        self.cursor = checkpoint.cursor;
        self.flags = checkpoint.flags;
    }

    pub(crate) fn checkpoint(&self) -> LexerCheckpoint {
        LexerCheckpoint {
            cursor: self.cursor,
            flags: self.flags,
        }
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    fn report(&mut self, cursor: usize, kind: DiagnosticKind) {
        // Upstream reports malformed UTF-8 through the underlying sink even
        // when the lexer has suppressed its other diagnostics.
        if self.suppress_diagnostics && !matches!(kind, DiagnosticKind::InvalidUtf8(_)) {
            return;
        }
        if self.error_count > MAX_LEX_ERROR_COUNT as usize {
            return;
        }
        self.error_count += usize::from(kind.is_error());
        self.diagnostics.push(Diagnostic {
            loc: self.start.offset(cursor as i64),
            kind,
        });
    }

    fn peek(&self) -> CodePoint {
        self.peek_at(0)
    }

    fn peek_at(&self, mut offset: usize) -> CodePoint {
        let mut cursor = self.cursor;
        loop {
            if cursor >= self.input.len() {
                return End;
            }
            cursor = skip_line_splices(self.input, cursor);
            // Upstream lookahead sees the NUL terminator after a final splice.
            if cursor == self.input.len() {
                return if offset == 0 { Byte(0) } else { End };
            }
            let decoded = decode_at(self.input, cursor);
            if offset == 0 {
                return decoded.point;
            }
            cursor = decoded.end + usize::from(decoded.point == Byte(b'\\'));
            offset -= 1;
        }
    }

    fn advance(&mut self) -> CodePoint {
        let start = skip_line_splices(self.input, self.cursor);
        if start != self.cursor {
            self.flags |= SCRUBBING_NEEDED;
        }
        if start == self.input.len() {
            self.cursor = start;
            return End;
        }
        let decoded = decode_at(self.input, start);
        self.cursor = decoded.end;
        if decoded.invalid {
            self.report(
                start,
                DiagnosticKind::InvalidUtf8(self.input[start..self.cursor].to_vec()),
            );
        }
        decoded.point
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Byte(byte) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn advance_newline(&mut self) {
        self.advance();
        self.cursor += line_break_size(self.input, self.cursor - 1) - 1;
    }

    fn line_comment(&mut self) {
        while !matches!(self.peek(), End | Byte(b'\r' | b'\n')) {
            self.advance();
        }
    }

    fn block_comment(&mut self) {
        loop {
            match self.peek() {
                End => return,
                Byte(b'\r' | b'\n') => self.advance_newline(),
                Byte(b'*') => {
                    self.advance();
                    if self.eat(b'/') {
                        return;
                    }
                }
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn identifier(&mut self) {
        loop {
            match self.peek() {
                NonAscii => self.advance(),
                Byte(byte) if is_alpha_or_digit(byte) || byte == b'_' => self.advance(),
                _ => return,
            };
        }
    }

    fn digits(&mut self, base: u8) {
        while let Byte(byte) = self.peek() {
            let Some(digit) = hex_digit_value(byte) else {
                return;
            };
            if base <= 10 && digit >= 10 {
                return;
            }
            if digit >= base {
                self.report(self.cursor, DiagnosticKind::InvalidDigit { byte, base });
            }
            self.advance();
        }
    }

    fn number_suffix(&mut self) {
        while let Byte(byte) = self.peek() {
            if !is_alpha_or_digit(byte) && byte != b'_' {
                return;
            }
            self.advance();
        }
    }

    fn number_exponent(&mut self, base: u8) -> bool {
        let head = self.peek();
        if head == Byte(b'#') {
            return b"#INF".iter().all(|&byte| self.eat(byte));
        }
        if !matches!(
            (base, head),
            (10, Byte(b'e' | b'E')) | (16, Byte(b'p' | b'P'))
        ) {
            return false;
        }
        self.advance();
        if matches!(self.peek(), Byte(b'+' | b'-')) {
            self.advance();
        }
        self.digits(10);
        true
    }

    fn number_after_decimal_point(&mut self, base: u8) -> TokenType {
        self.digits(base);
        self.number_exponent(base);
        self.number_suffix();
        TokenType::FloatingPointLiteral
    }

    fn number(&mut self, base: u8) -> TokenType {
        self.digits(base);
        let decimal_point =
            self.peek() == Byte(b'.') && !matches!(self.peek_at(1), Byte(b'x' | b'r'));
        if decimal_point {
            self.advance();
            self.digits(base);
        }
        let exponent = self.number_exponent(base);
        self.number_suffix();
        if decimal_point || exponent {
            TokenType::FloatingPointLiteral
        } else {
            TokenType::IntegerLiteral
        }
    }

    fn number_starting_with_zero(&mut self) -> TokenType {
        use TokenType::{FloatingPointLiteral, IntegerLiteral};

        let start = self.cursor;
        self.advance();
        match self.peek() {
            Byte(b'.') if !matches!(self.peek_at(1), Byte(b'x' | b'r')) => {
                self.advance();
                self.number_after_decimal_point(10)
            }
            Byte(b'x' | b'X') => {
                self.advance();
                self.number(16)
            }
            Byte(b'b' | b'B') => {
                self.advance();
                self.number(2)
            }
            Byte(b'0'..=b'9') => {
                self.report(start, DiagnosticKind::OctalLiteral);
                self.number(8)
            }
            _ => {
                let exponent = self.number_exponent(10);
                self.number_suffix();
                if exponent {
                    FloatingPointLiteral
                } else {
                    IntegerLiteral
                }
            }
        }
    }

    fn string_body(&mut self, quote: u8) {
        loop {
            match self.peek() {
                Byte(byte) if byte == quote => {
                    self.advance();
                    return;
                }
                End => {
                    self.report(self.cursor, DiagnosticKind::EndOfFileInLiteral);
                    return;
                }
                Byte(b'\n' | b'\r') => {
                    self.report(self.cursor, DiagnosticKind::NewlineInLiteral);
                    return;
                }
                Byte(0) => {
                    self.report(self.cursor, DiagnosticKind::IllegalCharacterHex(0));
                    self.advance();
                }
                Byte(b'\\') => {
                    self.advance();
                    if matches!(self.peek(), Byte(b'\'' | b'"' | b'\\')) {
                        self.advance();
                    }
                }
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn raw_string_body(&mut self) {
        let start = self.cursor;
        let mut delimiter = None;
        loop {
            match self.peek() {
                Byte(b'(') if delimiter.is_none() => delimiter = Some(self.cursor),
                Byte(b'"') => {
                    if let Some(end) = delimiter {
                        let candidate = self.cursor - (end - start);
                        if candidate > end
                            && self.input[candidate - 1] == b')'
                            && self.input[candidate..self.cursor] == self.input[start..end]
                        {
                            self.advance();
                            return;
                        }
                    } else {
                        self.report(self.cursor, DiagnosticKind::QuoteCannotBeDelimiter);
                    }
                }
                End => {
                    self.report(self.cursor, DiagnosticKind::EndOfFileInLiteral);
                    return;
                }
                Byte(0) => self.report(self.cursor, DiagnosticKind::IllegalCharacterHex(0)),
                _ => {}
            }
            self.advance();
        }
    }

    fn token_kind(&mut self) -> TokenType {
        use TokenType::*;

        match self.peek() {
            End => EndOfFile,
            Byte(b'\r' | b'\n') => {
                self.advance_newline();
                NewLine
            }
            Byte(b' ' | b'\t') => {
                while matches!(self.peek(), Byte(b' ' | b'\t')) {
                    self.advance();
                }
                WhiteSpace
            }
            Byte(b'.') => {
                self.advance();
                match self.peek() {
                    Byte(b'0'..=b'9') => self.number_after_decimal_point(10),
                    Byte(b'.') => {
                        self.advance();
                        if self.eat(b'.') { Ellipsis } else { DotDot }
                    }
                    _ => Dot,
                }
            }
            Byte(b'0') => self.number_starting_with_zero(),
            Byte(b'1'..=b'9') => self.number(10),
            Byte(b'R') => {
                self.advance();
                if self.eat(b'"') {
                    self.raw_string_body();
                    StringLiteral
                } else {
                    self.identifier();
                    Identifier
                }
            }
            NonAscii | Byte(b'a'..=b'z' | b'A'..=b'Z' | b'_') => {
                self.identifier();
                Identifier
            }
            Byte(quote @ (b'"' | b'\'')) => {
                self.advance();
                self.string_body(quote);
                if quote == b'"' {
                    StringLiteral
                } else {
                    CharLiteral
                }
            }
            Byte(b'/') => {
                self.advance();
                match self.peek() {
                    Byte(b'=') => {
                        self.advance();
                        OpDivAssign
                    }
                    Byte(b'/') => {
                        self.advance();
                        self.line_comment();
                        LineComment
                    }
                    Byte(b'*') => {
                        self.advance();
                        self.block_comment();
                        BlockComment
                    }
                    _ => OpDiv,
                }
            }
            Byte(byte) => self.punctuation(byte),
        }
    }

    fn punctuation(&mut self, byte: u8) -> TokenType {
        use TokenType::*;

        let start = self.cursor;
        let point = self.advance();
        let (kind, suffixes): (_, &[(u8, TokenType)]) = match byte {
            b'+' => (OpAdd, &[(b'+', OpInc), (b'=', OpAddAssign)]),
            b'-' => (
                OpSub,
                &[(b'-', OpDec), (b'=', OpSubAssign), (b'>', RightArrow)],
            ),
            b'*' => (OpMul, &[(b'=', OpMulAssign)]),
            b'%' => (OpMod, &[(b'=', OpModAssign)]),
            b'|' => (OpBitOr, &[(b'|', OpOr), (b'=', OpOrAssign)]),
            b'&' => (OpBitAnd, &[(b'&', OpAnd), (b'=', OpAndAssign)]),
            b'^' => (OpBitXor, &[(b'=', OpXorAssign)]),
            b'=' => (OpAssign, &[(b'=', OpEql), (b'>', DoubleRightArrow)]),
            b'!' => (OpNot, &[(b'=', OpNeq)]),
            b'#' => (Pound, &[(b'#', PoundPound), (b'?', CompletionRequest)]),
            b':' => (Colon, &[(b':', Scope)]),
            b'$' => (Dollar, &[(b'$', DollarDollar)]),
            b'<' => {
                if self.eat(b'<') {
                    return if self.eat(b'=') { OpShlAssign } else { OpLsh };
                }
                (OpLess, &[(b'=', OpLeq)])
            }
            b'>' => {
                if self.eat(b'>') {
                    return if self.eat(b'=') { OpShrAssign } else { OpRsh };
                }
                (OpGreater, &[(b'=', OpGeq)])
            }
            b';' => return Semicolon,
            b',' => return Comma,
            b'{' => return LBrace,
            b'}' => return RBrace,
            b'[' => return LBracket,
            b']' => return RBracket,
            b'(' => return LParent,
            b')' => return RParent,
            b'?' => return QuestionMark,
            b'@' => return At,
            b'~' => return OpBitNot,
            _ => {
                self.report(
                    start,
                    match point {
                        End => DiagnosticKind::UnexpectedEndOfInput,
                        Byte(b' '..=b'~') => DiagnosticKind::IllegalCharacterPrint(byte),
                        _ => DiagnosticKind::IllegalCharacterHex(byte),
                    },
                );
                return Invalid;
            }
        };
        for &(suffix, token) in suffixes {
            if self.eat(suffix) {
                return token;
            }
        }
        kind
    }

    pub fn lex_token(&mut self) -> Token<'source> {
        let start = self.cursor;
        let kind = self.token_kind();
        let flags = self.flags;
        self.flags = match kind {
            TokenType::NewLine => AT_START_OF_LINE | AFTER_WHITESPACE,
            TokenType::WhiteSpace | TokenType::BlockComment | TokenType::LineComment => {
                flags | AFTER_WHITESPACE
            }
            _ => 0,
        };

        let source = &self.input[start..self.cursor];
        let text = if flags & SCRUBBING_NEEDED != 0 && !source.is_empty() {
            Cow::Owned(scrub(source))
        } else {
            Cow::Borrowed(source)
        };
        let mut token = Token::new(kind, text, self.start.offset(start as i64), flags);
        if matches!(kind, TokenType::Identifier | TokenType::CompletionRequest) {
            if let Some(pool) = &mut self.names {
                token.set_name(pool.intern(token.content()));
            }
        }
        token
    }

    pub fn lex_all_tokens(&mut self) -> TokenList<'source> {
        self.collect_tokens(|_| true)
    }

    pub fn lex_all_markup_tokens(&mut self) -> TokenList<'source> {
        self.collect_tokens(|kind| !matches!(kind, TokenType::NewLine | TokenType::WhiteSpace))
    }

    pub fn lex_all_semantic_tokens(&mut self) -> TokenList<'source> {
        self.collect_tokens(|kind| {
            !matches!(
                kind,
                TokenType::NewLine
                    | TokenType::WhiteSpace
                    | TokenType::BlockComment
                    | TokenType::LineComment
            )
        })
    }

    fn collect_tokens(&mut self, keep: impl Fn(TokenType) -> bool) -> TokenList<'source> {
        let mut tokens = Vec::new();
        loop {
            let token = self.lex_token();
            let eof = token.kind == TokenType::EndOfFile;
            if keep(token.kind) {
                tokens.push(token);
            }
            if eof {
                return TokenList::new(tokens);
            }
        }
    }

    pub fn find_next_line_end(&self, from: SourceLoc, line_count: &mut usize) -> SourceLoc {
        let mut cursor = from.raw().wrapping_sub(self.start.raw()) as usize;
        while let Some(&byte) = self.input.get(cursor) {
            if is_vertical_whitespace(byte) {
                cursor += line_break_size(self.input, cursor) - 1;
                *line_count = line_count.wrapping_sub(1);
                if *line_count == 0 {
                    return self.start.offset(cursor as i64);
                }
            }
            cursor += 1;
        }
        SourceLoc::default()
    }
}

struct DecodedPoint {
    point: CodePoint,
    end: usize,
    invalid: bool,
}

fn decode_at(input: &[u8], start: usize) -> DecodedPoint {
    let byte = input[start];
    let mut end = start + 1;
    let mut invalid = false;
    let point = if is_utf8_leading_byte(byte) {
        end = start;
        let value = decode_utf8_point(|| match input.get(end) {
            Some(&byte) if end == start || is_utf8_continuation_byte(byte) => {
                end += 1;
                byte
            }
            Some(_) => 0xff,
            None => 0,
        });
        match value {
            None => {
                invalid = true;
                Byte(b' ')
            }
            Some(u32::MAX) => End,
            Some(_) => NonAscii,
        }
    } else if byte >= 0x80 {
        NonAscii
    } else {
        Byte(byte)
    };
    DecodedPoint {
        point,
        end,
        invalid,
    }
}

fn line_break_size(input: &[u8], newline: usize) -> usize {
    1 + usize::from(
        input
            .get(newline + 1)
            .is_some_and(|&next| input[newline] ^ next == b'\r' ^ b'\n'),
    )
}

fn skip_line_splices(input: &[u8], mut cursor: usize) -> usize {
    while input.get(cursor) == Some(&b'\\')
        && input
            .get(cursor + 1)
            .is_some_and(|&byte| is_vertical_whitespace(byte))
    {
        cursor += 1 + line_break_size(input, cursor + 1);
    }
    cursor
}

fn scrub(source: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(source.len());
    let mut cursor = 0;
    loop {
        cursor = skip_line_splices(source, cursor);
        let Some(&byte) = source.get(cursor) else {
            return output;
        };
        output.push(byte);
        cursor += 1;
    }
}

pub struct IntegerLiteral<'a> {
    pub value: i64,
    pub suffix: &'a [u8],
    pub decimal: bool,
    pub overflow: bool,
}

pub fn integer_literal_value<'a>(
    token: &'a Token<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> IntegerLiteral<'a> {
    let text = token.content();
    let (base, mut cursor) = match text {
        [b'0', b'x' | b'X', ..] => (16, 2),
        [b'0', b'b' | b'B', ..] => (2, 2),
        [b'0', b'0'..=b'9', ..] => (8, 1),
        [b'0', ..] => (10, 1),
        _ => (10, 0),
    };
    let mut value = 0u64;
    let mut overflow = false;
    while let Some(&byte) = text.get(cursor) {
        if byte == b'_' {
            cursor += 1;
            continue;
        }
        let Some(digit) = hex_digit_value(byte) else {
            break;
        };
        if digit >= 10 && base <= 10 {
            break;
        }
        let digit = u64::from(digit);
        overflow |= value > (u64::MAX - digit) / base;
        value = value.wrapping_mul(base).wrapping_add(digit);
        cursor += 1;
    }
    if overflow {
        report_literal_error(diagnostics, token.loc, DiagnosticKind::IntegerTooLarge);
    }
    IntegerLiteral {
        value: value as i64,
        suffix: &text[cursor..],
        decimal: base == 10,
        overflow,
    }
}

fn report_literal_error(diagnostics: &mut Vec<Diagnostic>, loc: SourceLoc, kind: DiagnosticKind) {
    if diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.kind.is_error())
        .count()
        <= 100
    {
        diagnostics.push(Diagnostic { loc, kind });
    }
}

fn parse_hex_number(text: &[u8], cursor: &mut usize, maximum_digits: usize) -> (u32, usize, bool) {
    let mut value = 0u32;
    let mut digits = 0;
    let mut overflow = false;
    while digits < maximum_digits {
        let Some(digit) = text.get(*cursor).copied().and_then(hex_digit_value) else {
            break;
        };
        overflow |= value & 0xf000_0000 != 0;
        value = (value << 4) | u32::from(digit);
        digits += 1;
        *cursor += 1;
    }
    (value, digits, overflow)
}

fn decode_string_escape(
    text: &[u8],
    cursor: &mut usize,
    loc: SourceLoc,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(u32, bool)> {
    let start = *cursor;
    *cursor += 1;
    let byte = text.get(*cursor).copied();
    *cursor += usize::from(byte.is_some());
    let value = match byte {
        Some(byte @ (b'\'' | b'"' | b'\\' | b'?')) => u32::from(byte),
        Some(b'a') => 7,
        Some(b'b') => 8,
        Some(b'f') => 12,
        Some(b'n') => 10,
        Some(b'r') => 13,
        Some(b't') => 9,
        Some(b'v') => 11,
        Some(first @ b'0'..=b'7') => {
            let mut value = u32::from(first - b'0');
            for _ in 0..2 {
                let Some(&byte @ b'0'..=b'7') = text.get(*cursor) else {
                    break;
                };
                value = (value << 3) | u32::from(byte - b'0');
                *cursor += 1;
            }
            value
        }
        Some(escape @ (b'x' | b'u' | b'U')) => {
            let braced = escape != b'U' && text.get(*cursor) == Some(&b'{');
            *cursor += usize::from(braced);
            let maximum_digits = if braced || escape == b'x' {
                255
            } else if escape == b'u' {
                4
            } else {
                8
            };
            let (value, digits, overflow) = parse_hex_number(text, cursor, maximum_digits);
            let closed = braced && text.get(*cursor) == Some(&b'}');
            *cursor += usize::from(closed);
            if braced && !closed || digits == 0 && (braced || escape == b'x') || overflow {
                report_literal_error(
                    diagnostics,
                    loc,
                    DiagnosticKind::InvalidStringEscape(text[start..*cursor].to_vec()),
                );
                return None;
            }
            if !braced && escape != b'x' && digits != maximum_digits {
                report_literal_error(
                    diagnostics,
                    loc,
                    DiagnosticKind::InvalidUnicodeStringEscape {
                        escape,
                        digits: maximum_digits,
                    },
                );
                return None;
            }
            return Some((value, escape != b'x'));
        }
        _ => {
            report_literal_error(
                diagnostics,
                loc,
                DiagnosticKind::InvalidStringEscape(text[start..*cursor].to_vec()),
            );
            return None;
        }
    };
    Some((value, false))
}

pub fn raw_string_literal_value<'a>(token: &'a Token<'_>) -> &'a [u8] {
    let text = token.content();
    if text.len() <= 5 {
        return &[];
    }
    let Some(delimiter_length) = text[2..].iter().position(|&byte| byte == b'(') else {
        return &[];
    };
    let start = delimiter_length + 3;
    let end = text.len().saturating_sub(delimiter_length + 2);
    text.get(start..end).unwrap_or_default()
}

pub fn string_literal_value(token: &Token<'_>, diagnostics: &mut Vec<Diagnostic>) -> Vec<u8> {
    let text = token.content();
    if text.starts_with(b"R") {
        return raw_string_literal_value(token).to_vec();
    }
    let Some(&quote) = text.first() else {
        return Vec::new();
    };
    let mut value = Vec::new();
    let mut cursor = 1;
    while let Some(&byte) = text.get(cursor) {
        if byte == quote {
            break;
        }
        if byte != b'\\' {
            value.push(byte);
            cursor += 1;
            continue;
        }
        let Some((point, unicode)) =
            decode_string_escape(text, &mut cursor, token.loc, diagnostics)
        else {
            continue;
        };
        if unicode {
            let mut bytes = [0; 4];
            let length = encode_utf8_point(point, &mut bytes);
            if length == 0 {
                report_literal_error(
                    diagnostics,
                    token.loc,
                    DiagnosticKind::OutOfRangeCodePoint(point),
                );
            } else {
                value.extend_from_slice(&bytes[..length]);
            }
        } else if let Ok(byte) = u8::try_from(point) {
            value.push(byte);
        } else {
            report_literal_error(
                diagnostics,
                token.loc,
                DiagnosticKind::OutOfRangeCodeUnit(point),
            );
        }
    }
    value
}

pub fn char_literal_value(token: &Token<'_>, diagnostics: &mut Vec<Diagnostic>) -> Option<u32> {
    let text = token.content();
    if text.len() < 3 {
        report_literal_error(
            diagnostics,
            token.loc,
            DiagnosticKind::IllegalCharacterLiteral,
        );
        return None;
    }
    let text = &text[1..text.len() - 1];
    let mut cursor = 0;
    let point = if text[0] == b'\\' {
        decode_string_escape(text, &mut cursor, token.loc, diagnostics)?.0
    } else {
        let point = decode_utf8_point(|| match text.get(cursor) {
            Some(&byte) => {
                cursor += 1;
                byte
            }
            None => 0xff,
        });
        let Some(point) = point else {
            report_literal_error(
                diagnostics,
                token.loc,
                DiagnosticKind::InvalidUtf8(text[..cursor].to_vec()),
            );
            return None;
        };
        point
    };
    if cursor != text.len() {
        report_literal_error(
            diagnostics,
            token.loc,
            DiagnosticKind::IllegalCharacterLiteral,
        );
        return None;
    }
    Some(point)
}

pub fn file_name_token_value<'a>(token: &'a Token<'_>) -> &'a [u8] {
    let text = token.content();
    if text.len() < 2 {
        &[]
    } else {
        &text[1..text.len() - 1]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatingPointLiteralType {
    BadSignificand,
    BadSuffix,
    Half,
    Float,
    Double,
}

pub struct FloatingPointLiteral<'a> {
    pub value: f64,
    pub kind: FloatingPointLiteralType,
    pub out_of_range: bool,
    pub precision_lost: bool,
    pub error_content: &'a [u8],
}

/// Reduces the range and fraction width of a positive double to the target format.
fn truncate_double(value: f64, min_normal: i32, max_exp: i32, bits: i32, nearest: bool) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let boundary = libm::ldexp(2.0, max_exp);
    let limit = if nearest {
        boundary - libm::ldexp(1.0, max_exp - bits)
    } else {
        boundary
    };
    if value >= limit {
        return f64::INFINITY;
    }
    let (fraction, exponent) = libm::frexp(value);
    let shift = bits - (min_normal - (exponent - 1)).max(0);
    let scaled = libm::ldexp(fraction, shift);
    let rounded = if nearest {
        scaled.round_ties_even()
    } else {
        scaled.trunc()
    };
    libm::ldexp(libm::ldexp(rounded, -shift), exponent)
}

fn parse_hex_float(number: &[u8]) -> (f64, usize, bool, bool) {
    let mut cursor = 0;
    let mut significand = 0u64;
    let mut exponent_bias = 0i64;
    let mut dot_seen = false;
    let mut precision_lost = false;
    while let Some(&byte) = number.get(cursor) {
        if let Some(digit) = hex_digit_value(byte) {
            if significand >> 60 == 0 {
                significand = (significand << 4) | u64::from(digit);
                if dot_seen {
                    exponent_bias -= 4;
                }
            } else {
                if !dot_seen {
                    exponent_bias += 4;
                }
                precision_lost |= digit != 0;
            }
        } else if byte == b'.' && !dot_seen {
            dot_seen = true;
        } else {
            break;
        }
        cursor += 1;
    }
    let mut end = cursor;
    let mut exponent = 0i64;
    if cursor != 0 && matches!(number.get(cursor), Some(b'p' | b'P')) {
        cursor += 1;
        let negative = number.get(cursor) == Some(&b'-');
        cursor += usize::from(matches!(number.get(cursor), Some(b'+' | b'-')));
        while let Some(&byte @ b'0'..=b'9') = number.get(cursor) {
            exponent = (exponent * 10 + i64::from(byte - b'0')).min(i64::MAX / 100);
            cursor += 1;
            end = cursor;
        }
        if negative {
            exponent = -exponent;
        }
    }
    if significand == 0 {
        return (0.0, end, false, precision_lost);
    }

    let leading_zeros = significand.leading_zeros();
    significand <<= leading_zeros;
    exponent += exponent_bias - i64::from(leading_zeros);
    precision_lost |= significand & 0x7ff != 0;
    significand >>= 11;
    exponent += 11;

    const MINIMUM_EXPONENT: i64 = -1022 - 52;
    if exponent < MINIMUM_EXPONENT {
        let difference = MINIMUM_EXPONENT - exponent;
        if difference > 52 {
            significand = 0;
            precision_lost = true;
        } else {
            precision_lost |= significand & ((1u64 << difference) - 1) != 0;
            significand >>= difference;
        }
        exponent = MINIMUM_EXPONENT;
    }

    let value = (significand as f64 * libm::exp2(-52.0)) * libm::exp2((exponent + 52) as f64);
    let out_of_range = value == 0.0 || !value.is_finite();
    (value, end, out_of_range, precision_lost && !out_of_range)
}

fn float_number_length(text: &[u8], hex: bool) -> usize {
    if hex {
        for (cursor, &byte) in text.iter().enumerate() {
            match byte {
                b'#' => return cursor,
                b'p' | b'P' => {
                    let tail = &text[cursor + 1..];
                    return cursor
                        + 1
                        + tail
                            .iter()
                            .take_while(|&&byte| matches!(byte, b'0'..=b'9' | b'+' | b'-'))
                            .count();
                }
                _ => {}
            }
        }
        text.len()
    } else {
        text.iter()
            .take_while(|&&byte| matches!(byte, b'0'..=b'9' | b'e' | b'E' | b'+' | b'-' | b'.'))
            .count()
    }
}

// fast-float2 stops accumulating exponent digits sooner than Slang's pinned
// C++ fast_float. Move the decimal point for that case so the Rust parser sees
// the same value even when a very large mantissa and exponent cancel.
fn normalize_large_decimal_exponent(number: &[u8]) -> Option<(Vec<u8>, usize)> {
    const RUST_EXPONENT_LIMIT: i64 = 0x10000;
    const SLANG_EXPONENT_LIMIT: i64 = 0x10000000;

    let marker = number.iter().position(|byte| matches!(byte, b'e' | b'E'))?;
    let exponent = &number[marker + 1..];
    let sign_length = usize::from(matches!(exponent.first(), Some(b'+' | b'-')));
    let exponent_digits = &exponent[sign_length..];
    if exponent_digits.len() < 6 {
        return None;
    }
    let mut explicit_exponent = 0i64;
    let mut count = 0;
    let mut differs = false;
    for &byte in exponent_digits
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
    {
        differs |= explicit_exponent >= RUST_EXPONENT_LIMIT;
        if explicit_exponent < SLANG_EXPONENT_LIMIT {
            explicit_exponent = explicit_exponent * 10 + i64::from(byte - b'0');
        }
        count += 1;
    }
    if !differs {
        return None;
    }
    if exponent.first() == Some(&b'-') {
        explicit_exponent = -explicit_exponent;
    }
    let mantissa = &number[..marker];
    let negative = mantissa.first() == Some(&b'-');
    let unsigned = &mantissa[usize::from(negative)..];
    let mut parts = unsigned.splitn(2, |&byte| byte == b'.');
    let integer = parts.next().unwrap_or_default();
    let fraction = parts.next().unwrap_or_default();
    let digits = integer.iter().chain(fraction).copied();
    if unsigned.is_empty()
        || !digits.clone().all(|byte| byte.is_ascii_digit())
        || integer.is_empty() && fraction.is_empty()
    {
        return None;
    }
    let mut normalized = Vec::new();
    if negative {
        normalized.push(b'-');
    }
    let leading = digits.clone().take_while(|&byte| byte == b'0').count();
    let trailing = digits
        .clone()
        .rev()
        .take_while(|&byte| byte == b'0')
        .count();
    let digit_count = integer.len() + fraction.len();
    if leading == digit_count {
        normalized.push(b'0');
    } else {
        let mut digits = digits.skip(leading).take(digit_count - leading - trailing);
        normalized.push(digits.next().unwrap());
        normalized.push(b'.');
        normalized.extend(digits);
        normalized.push(b'e');
        // Beyond this range the result is already zero or infinity for both
        // decimal types used by the native literal parser.
        let exponent =
            (explicit_exponent + integer.len() as i64 - leading as i64 - 1).clamp(-1000, 1000);
        normalized.extend_from_slice(exponent.to_string().as_bytes());
    }
    Some((normalized, marker + 1 + sign_length + count))
}

pub fn floating_point_literal_value<'a>(token: &'a Token<'_>) -> FloatingPointLiteral<'a> {
    use FloatingPointLiteralType::{BadSignificand, BadSuffix, Double, Float, Half};

    let text = token.content();
    let hex = matches!(text, [b'0', b'x' | b'X', ..]);
    let prefix_length = if hex { 2 } else { 0 };
    let unprefixed = &text[prefix_length..];
    let number_length = float_number_length(unprefixed, hex);
    let (number, tail) = unprefixed.split_at(number_length);
    let infinity = tail.starts_with(b"#INF");
    let suffix = if infinity { &tail[4..] } else { tail };
    let mut kind = match suffix {
        b"" | b"f" | b"F" => Float,
        b"h" | b"H" | b"hf" | b"HF" | b"fh" | b"FH" => Half,
        b"l" | b"L" | b"lf" | b"LF" | b"fl" | b"FL" => Double,
        _ => BadSuffix,
    };
    let mut error = if kind == BadSuffix { suffix } else { &[] };
    let mut precision_lost = false;
    let mut out_of_range = false;
    let mut value = f64::INFINITY;
    let mut number_consumed = number_length;
    if !infinity && hex {
        (value, number_consumed, out_of_range, precision_lost) = parse_hex_float(number);
        let full_precision = value;
        value = match kind {
            Half => truncate_double(value, -14, 15, 11, false),
            Float => truncate_double(value, -126, 127, 24, false),
            _ => value,
        };
        out_of_range |= full_precision != 0.0 && value == 0.0;
        precision_lost |= value != full_precision;
    } else if !infinity {
        // The Slang C++ parser uses fast_float::from_chars without a leading plus option.
        let normalized = normalize_large_decimal_exponent(number);
        let decimal = normalized
            .as_ref()
            .map_or(number, |(bytes, _)| bytes.as_slice());
        let parsed = if number.first() == Some(&b'+') {
            None
        } else if kind == Float {
            fast_float2::parse_partial::<f32, _>(decimal)
                .ok()
                .map(|(val, n)| (f64::from(val), n))
        } else {
            fast_float2::parse_partial::<f64, _>(decimal).ok()
        };
        if let Some((parsed, consumed)) = parsed {
            let consumed = normalized.map_or(consumed, |(_, original)| original);
            value = parsed;
            number_consumed = consumed;
            let nonzero_mantissa = number[..consumed]
                .iter()
                .take_while(|&&byte| !matches!(byte, b'e' | b'E'))
                .any(|&byte| matches!(byte, b'1'..=b'9'));
            out_of_range = !value.is_finite() || value == 0.0 && nonzero_mantissa;
            if kind == Half && !out_of_range {
                let previous = value;
                value = truncate_double(value, -14, 15, 11, true);
                out_of_range = !value.is_finite() || previous != 0.0 && value == 0.0;
            }
        } else {
            number_consumed = 0;
            value = 0.0;
            kind = BadSignificand;
            error = &text[..prefix_length + number_length];
        }
    }
    if number_consumed != number_length {
        kind = BadSignificand;
        error = &text[..prefix_length + number_length];
    }
    FloatingPointLiteral {
        value,
        kind,
        out_of_range,
        precision_lost: precision_lost && !out_of_range,
        error_content: error,
    }
}

// Lexical diagnostics from source/compiler-core/slang-lexer-diagnostic-defs.h.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub loc: SourceLoc,
    pub kind: DiagnosticKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagnosticKind {
    IllegalCharacterPrint(u8),
    IllegalCharacterHex(u8),
    IllegalCharacterLiteral,
    OctalLiteral,
    InvalidDigit { byte: u8, base: u8 },
    EndOfFileInLiteral,
    NewlineInLiteral,
    InvalidUtf8(Vec<u8>),
    InvalidStringEscape(Vec<u8>),
    InvalidUnicodeStringEscape { escape: u8, digits: usize },
    OutOfRangeCodeUnit(u32),
    QuoteCannotBeDelimiter,
    UnexpectedEndOfInput,
    IntegerTooLarge,
    OutOfRangeCodePoint(u32),
}

impl Diagnostic {
    pub fn emit(&self, sink: &mut DiagnosticSink) -> Emission {
        if sink.error_count() > MAX_LEX_ERROR_COUNT {
            return Ok(false);
        }
        self.kind
            .with_arguments(|args| sink.diagnose(&self.loc, self.kind.info(), args))
    }
}

impl DiagnosticKind {
    pub fn info(&self) -> &'static DiagnosticInfo {
        match self {
            Self::IllegalCharacterPrint(_) => &catalog::ILLEGAL_CHARACTER_PRINT,
            Self::IllegalCharacterHex(_) => &catalog::ILLEGAL_CHARACTER_HEX,
            Self::IllegalCharacterLiteral => &catalog::ILLEGAL_CHARACTER_LITERAL,
            Self::OctalLiteral => &catalog::OCTAL_LITERAL,
            Self::InvalidDigit { .. } => &catalog::INVALID_DIGIT_FOR_BASE,
            Self::EndOfFileInLiteral => &catalog::END_OF_FILE_IN_LITERAL,
            Self::NewlineInLiteral => &catalog::NEWLINE_IN_LITERAL,
            Self::InvalidUtf8(_) => &catalog::INVALID_UTF8_BYTE_SEQUENCE,
            Self::InvalidStringEscape(_) => &catalog::INVALID_STRING_ESCAPE,
            Self::InvalidUnicodeStringEscape { .. } => &catalog::INVALID_UNICODE_STRING_ESCAPE,
            Self::OutOfRangeCodeUnit(_) => &catalog::OUT_OF_RANGE_CODE_UNIT,
            Self::QuoteCannotBeDelimiter => &catalog::QUOTE_CANNOT_BE_DELIMITER,
            Self::UnexpectedEndOfInput => &catalog::UNEXPECTED_END_OF_INPUT,
            Self::IntegerTooLarge => &catalog::INTEGER_LITERAL_TOO_LARGE_FOR_ANY_TYPE,
            Self::OutOfRangeCodePoint(_) => &catalog::OUT_OF_RANGE_CODE_POINT_FOR_UTF8,
        }
    }

    pub fn id(&self) -> u32 {
        self.info().id as u32
    }

    pub fn is_error(&self) -> bool {
        self.info().severity >= Severity::ERROR
    }

    pub fn message_bytes(&self) -> Vec<u8> {
        self.with_arguments(|args| format_diagnostic_message(self.info().message_format, args))
    }

    pub fn message(&self) -> String {
        String::from_utf8_lossy(&self.message_bytes()).into_owned()
    }

    fn with_arguments<T>(&self, format: impl FnOnce(&[DiagnosticArg<'_>]) -> T) -> T {
        use DiagnosticArg::{Bytes, CStr, Unsigned};
        match self {
            Self::IllegalCharacterPrint(byte) => format(&[CStr(&[*byte])]),
            Self::IllegalCharacterHex(byte) => format(&[Bytes(format!("{byte:X}").as_bytes())]),
            Self::InvalidDigit { byte, base } => {
                format(&[CStr(&[*byte]), Unsigned(u64::from(*base))])
            }
            Self::InvalidUtf8(bytes) => {
                let mut sequence = String::new();
                for (index, byte) in bytes.iter().enumerate() {
                    if index > 0 {
                        sequence.push(' ');
                    }
                    write!(sequence, "0x{byte:02X}").unwrap();
                }
                format(&[Bytes(sequence.as_bytes())])
            }
            Self::InvalidStringEscape(bytes) => format(&[Bytes(bytes)]),
            Self::InvalidUnicodeStringEscape { escape, digits } => {
                format(&[CStr(&[*escape]), Unsigned(*digits as u64)])
            }
            Self::OutOfRangeCodeUnit(point) | Self::OutOfRangeCodePoint(point) => format(&[
                Unsigned(u64::from(*point)),
                Bytes(format!("{point:X}").as_bytes()),
            ]),
            _ => format(&[]),
        }
    }
}
