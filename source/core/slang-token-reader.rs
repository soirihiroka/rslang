// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-token-reader.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{cmp::Ordering, fmt};

use crate::{source_loc::c_string_prefix, string_util::parse_double};

/// Token kinds for the small auxiliary reader used by SPIR-V assembly snippets.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum TokenType {
    EndOfFile = -1,
    #[default]
    Unknown,
    Identifier,
    IntLiteral,
    DoubleLiteral,
    HalfLiteral,
    StringLiteral,
    CharLiteral,
    Semicolon,
    Comma,
    Dot,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParent,
    RParent,
    OpAssign,
    OpAdd,
    OpSub,
    OpMul,
    OpDiv,
    OpMod,
    OpNot,
    OpBitNot,
    OpLsh,
    OpRsh,
    OpEql,
    OpNeq,
    OpGreater,
    OpLess,
    OpGeq,
    OpLeq,
    OpAnd,
    OpOr,
    OpBitXor,
    OpBitAnd,
    OpBitOr,
    OpInc,
    OpDec,
    OpAddAssign,
    OpSubAssign,
    OpMulAssign,
    OpDivAssign,
    OpModAssign,
    OpShlAssign,
    OpShrAssign,
    OpOrAssign,
    OpAndAssign,
    OpXorAssign,
    QuestionMark,
    Colon,
    RightArrow,
    At,
    Pound,
    PoundPound,
    Scope,
}

pub const AT_START_OF_LINE: u32 = 1;
pub const AFTER_WHITESPACE: u32 = 2;

#[derive(Clone, Debug)]
pub struct CodePosition {
    pub line: i32,
    pub column: i32,
    pub offset: i32,
    pub file_name: Vec<u8>,
}

impl Default for CodePosition {
    fn default() -> Self {
        Self {
            line: -1,
            column: -1,
            offset: -1,
            file_name: Vec::new(),
        }
    }
}

impl CodePosition {
    fn key(&self) -> (&[u8], i32, i32) {
        (c_string_prefix(&self.file_name), self.line, self.column)
    }

    pub fn format(&self) -> Vec<u8> {
        let mut output = self.file_name.clone();
        if self.line != -1 {
            output.push(b'(');
            output.extend(self.line.to_string().bytes());
            output.push(b')');
        }
        output
    }
}

impl PartialEq for CodePosition {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for CodePosition {}

impl PartialOrd for CodePosition {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CodePosition {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Token {
    pub kind: TokenType,
    pub content: Vec<u8>,
    pub position: CodePosition,
    pub flags: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextFormatError(pub Vec<u8>);

impl fmt::Display for TextFormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&String::from_utf8_lossy(&self.0))
    }
}

impl std::error::Error for TextFormatError {}

#[derive(Clone, Copy)]
enum Number {
    Integer,
    Hex,
    Fixed,
    Exponent,
}

#[derive(Clone, Copy)]
enum State {
    Start,
    Identifier,
    Operator,
    Number(Number),
    Quoted(u8),
    BlockComment,
    LineComment,
}

const OPERATORS: &[(&[u8], TokenType)] = &[
    (b">>=", TokenType::OpShrAssign),
    (b"<<=", TokenType::OpShlAssign),
    (b"++", TokenType::OpInc),
    (b"+=", TokenType::OpAddAssign),
    (b"--", TokenType::OpDec),
    (b"-=", TokenType::OpSubAssign),
    (b"->", TokenType::RightArrow),
    (b"*=", TokenType::OpMulAssign),
    (b"/=", TokenType::OpDivAssign),
    (b"%=", TokenType::OpModAssign),
    (b"||", TokenType::OpOr),
    (b"|=", TokenType::OpOrAssign),
    (b"&&", TokenType::OpAnd),
    (b"&=", TokenType::OpAndAssign),
    (b"^=", TokenType::OpXorAssign),
    (b">>", TokenType::OpRsh),
    (b">=", TokenType::OpGeq),
    (b"<<", TokenType::OpLsh),
    (b"<=", TokenType::OpLeq),
    (b"==", TokenType::OpEql),
    (b"!=", TokenType::OpNeq),
    (b"##", TokenType::PoundPound),
    (b"+", TokenType::OpAdd),
    (b"-", TokenType::OpSub),
    (b"*", TokenType::OpMul),
    (b"/", TokenType::OpDiv),
    (b"%", TokenType::OpMod),
    (b"|", TokenType::OpBitOr),
    (b"&", TokenType::OpBitAnd),
    (b"^", TokenType::OpBitXor),
    (b">", TokenType::OpGreater),
    (b"<", TokenType::OpLess),
    (b"=", TokenType::OpAssign),
    (b"!", TokenType::OpNot),
    (b"?", TokenType::QuestionMark),
    (b"@", TokenType::At),
    (b"#", TokenType::Pound),
    (b":", TokenType::Colon),
    (b"~", TokenType::OpBitNot),
    (b";", TokenType::Semicolon),
    (b",", TokenType::Comma),
    (b".", TokenType::Dot),
    (b"{", TokenType::LBrace),
    (b"}", TokenType::RBrace),
    (b"[", TokenType::LBracket),
    (b"]", TokenType::RBracket),
    (b"(", TokenType::LParent),
    (b")", TokenType::RParent),
];

fn punctuation(byte: u8) -> bool {
    matches!(
        byte,
        b'+' | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'!'
            | b'^'
            | b'&'
            | b'('
            | b')'
            | b'='
            | b'{'
            | b'}'
            | b'['
            | b']'
            | b'|'
            | b';'
            | b','
            | b'.'
            | b'<'
            | b'>'
            | b'~'
            | b'@'
            | b':'
            | b'?'
            | b'#'
    )
}

fn letter(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn transfer_byte(byte: u8) -> Option<u8> {
    match byte {
        b'\\' | b'\'' | b'"' => Some(byte),
        b't' => Some(b'\t'),
        b's' => Some(b' '),
        b'n' => Some(b'\n'),
        b'r' => Some(b'\r'),
        b'b' => Some(8),
        _ => None,
    }
}

struct Tokenizer<'a> {
    file_name: &'a [u8],
    state: State,
    position: usize,
    line: i32,
    column: i32,
    token_line: i32,
    token_column: i32,
    flags: u32,
    content: Vec<u8>,
    tokens: Vec<Token>,
}

impl Tokenizer<'_> {
    fn start_token(&mut self, state: State) {
        self.state = state;
        self.token_line = self.line;
        self.token_column = self.column;
    }

    fn push(&mut self, kind: TokenType, content: Vec<u8>, column: i32, position: usize) {
        self.tokens.push(Token {
            kind,
            content,
            position: CodePosition {
                line: self.token_line,
                column,
                offset: position as i32,
                file_name: self.file_name.to_vec(),
            },
            flags: std::mem::take(&mut self.flags),
        });
    }

    fn finish_token(&mut self, kind: TokenType) {
        let content = std::mem::take(&mut self.content);
        self.push(kind, content, self.token_column, self.position);
        self.state = State::Start;
    }

    fn add_byte(&mut self, byte: u8) {
        self.content.push(byte);
        self.position += 1;
    }

    fn finish_operators(&mut self) {
        let run = std::mem::take(&mut self.content);
        let start = self.position - run.len();
        let mut offset = 0;
        while offset < run.len() {
            let &(operator, kind) = OPERATORS
                .iter()
                .find(|(operator, _)| run[offset..].starts_with(operator))
                .expect("every punctuation byte starts an operator");
            self.push(
                kind,
                operator.to_vec(),
                self.token_column + offset as i32,
                start + offset,
            );
            // The native scanner consumes one more byte in this run after a pound token.
            offset += operator.len()
                + usize::from(matches!(kind, TokenType::Pound | TokenType::PoundPound));
        }
        self.state = State::Start;
    }

    fn read_number(&mut self, kind: Number, current: u8, next: u8) {
        if current.is_ascii_digit() || (matches!(kind, Number::Hex) && current.is_ascii_hexdigit())
        {
            self.add_byte(current);
            return;
        }

        match (kind, current) {
            (Number::Integer, b'.') => {
                self.add_byte(current);
                self.state = State::Number(Number::Fixed);
            }
            (Number::Integer, b'x') => {
                self.add_byte(current);
                self.state = State::Number(Number::Hex);
            }
            (Number::Integer | Number::Fixed, b'e' | b'E') => {
                self.add_byte(current);
                if matches!(next, b'+' | b'-') {
                    self.add_byte(next);
                }
                self.state = State::Number(Number::Exponent);
            }
            (Number::Integer, b'u') => {
                self.add_byte(current);
                self.finish_token(TokenType::IntLiteral);
            }
            (Number::Integer | Number::Hex, _) => self.finish_token(TokenType::IntLiteral),
            (_, b'h') => {
                self.position += 1;
                self.finish_token(TokenType::HalfLiteral);
            }
            (_, current) => {
                self.position += usize::from(current == b'f');
                self.finish_token(TokenType::DoubleLiteral);
            }
        }
    }

    fn step(&mut self, current: u8, next: u8) {
        match self.state {
            State::Start => match current {
                _ if letter(current) => self.start_token(State::Identifier),
                _ if current.is_ascii_digit() => self.start_token(State::Number(Number::Integer)),
                b'\'' | b'"' => {
                    self.start_token(State::Quoted(current));
                    self.position += 1;
                }
                b'\r' | b'\n' => {
                    self.flags |= AT_START_OF_LINE | AFTER_WHITESPACE;
                    self.position += 1;
                }
                b' ' | b'\t' | 0xc2 | 0xa0 => {
                    self.flags |= AFTER_WHITESPACE;
                    self.position += 1;
                }
                b'/' if next == b'/' => {
                    self.state = State::LineComment;
                    self.position += 2;
                }
                b'/' if next == b'*' => {
                    self.state = State::BlockComment;
                    self.position += 2;
                }
                b'.' if next.is_ascii_digit() => {
                    // Leading-dot numbers inherit the previous token's line and column.
                    self.content.extend_from_slice(b"0.");
                    self.state = State::Number(Number::Fixed);
                    self.position += 1;
                }
                _ if punctuation(current) => self.start_token(State::Operator),
                _ => self.position += 1,
            },
            State::Identifier => {
                if letter(current) || current.is_ascii_digit() {
                    self.add_byte(current);
                } else {
                    self.finish_token(TokenType::Identifier);
                }
            }
            State::Operator => {
                if punctuation(current) && !(current == b'/' && matches!(next, b'/' | b'*')) {
                    self.add_byte(current);
                } else {
                    self.finish_operators();
                }
            }
            State::Number(kind) => self.read_number(kind, current, next),
            State::Quoted(quote) => {
                if current == quote {
                    let kind = if quote == b'"' {
                        TokenType::StringLiteral
                    } else {
                        TokenType::CharLiteral
                    };
                    self.finish_token(kind);
                    self.position += 1;
                } else if current == b'\\' {
                    self.content.extend(transfer_byte(next));
                    self.position += 2;
                } else {
                    self.add_byte(current);
                }
            }
            State::LineComment => {
                if current == b'\n' {
                    self.state = State::Start;
                    self.flags |= AT_START_OF_LINE | AFTER_WHITESPACE;
                }
                self.position += 1;
            }
            State::BlockComment => {
                if current == b'*' && next == b'/' {
                    self.state = State::Start;
                    self.flags |= AFTER_WHITESPACE;
                    self.position += 2;
                } else {
                    self.position += 1;
                }
            }
        }
    }
}

pub fn tokenize_text(file_name: &[u8], text: &[u8]) -> Vec<Token> {
    let mut lexer = Tokenizer {
        file_name,
        state: State::Start,
        position: 0,
        line: 1,
        column: 0,
        token_line: 0,
        token_column: 0,
        flags: AT_START_OF_LINE,
        content: Vec::new(),
        tokens: Vec::new(),
    };
    let mut last_position = 0;
    while lexer.position <= text.len() {
        let current = text.get(lexer.position).copied().unwrap_or(b' ');
        let next = text.get(lexer.position + 1).copied().unwrap_or(0);
        if last_position != lexer.position {
            if current == b'\n' {
                lexer.line += 1;
                lexer.column = 0;
            } else {
                lexer.column += 1;
            }
            last_position = lexer.position;
        }
        lexer.step(current, next);
    }
    lexer.tokens
}

pub struct TokenReader {
    tokens: Vec<Token>,
    cursor: isize,
}

impl TokenReader {
    pub fn new(text: &[u8]) -> Self {
        Self {
            tokens: tokenize_text(b"", text),
            cursor: 0,
        }
    }

    pub fn read_int(&mut self) -> Result<i32, TextFormatError> {
        let (token, negative) = self.read_signed()?;
        if token.kind != TokenType::IntLiteral {
            return Err(int_expected());
        }
        let value = parse_int_literal(&token.content);
        Ok(if negative {
            value.wrapping_neg()
        } else {
            value
        })
    }

    pub fn read_uint(&mut self) -> Result<u32, TextFormatError> {
        let token = self.read_token()?;
        if token.kind != TokenType::IntLiteral {
            return Err(int_expected());
        }
        let (bytes, base) = terminated_literal(&token.content);
        Ok(unsafe { libc::strtoull(bytes.as_ptr().cast(), std::ptr::null_mut(), base) as u32 })
    }

    pub fn read_double(&mut self) -> Result<f64, TextFormatError> {
        let (token, negative) = self.read_signed()?;
        if !matches!(token.kind, TokenType::DoubleLiteral | TokenType::IntLiteral) {
            return Err(TextFormatError(
                b"Text parsing error: floating point value expected.".to_vec(),
            ));
        }
        let value = parse_double(&token.content);
        Ok(if negative { -value } else { value })
    }

    pub fn read_float(&mut self) -> Result<f32, TextFormatError> {
        self.read_double().map(|value| value as f32)
    }

    pub fn read_word(&mut self) -> Result<Vec<u8>, TextFormatError> {
        let token = self.read_token()?;
        if token.kind != TokenType::Identifier {
            return Err(TextFormatError(
                b"Text parsing error: identifier expected.".to_vec(),
            ));
        }
        Ok(token.content)
    }

    pub fn read_text(&mut self, expected: &[u8]) -> Result<Vec<u8>, TextFormatError> {
        let token = self.read_token()?;
        if c_string_prefix(&token.content) != c_string_prefix(expected) {
            return Err(TextFormatError(
                [b"Text parsing error: '", expected, b"' expected."].concat(),
            ));
        }
        Ok(token.content)
    }

    pub fn read_type(&mut self, expected: TokenType) -> Result<bool, TextFormatError> {
        let token = self.next_token(0);
        if token.kind != expected {
            return Err(TextFormatError(
                [
                    b"Text parsing error: unexpected '".as_slice(),
                    token.content.as_slice(),
                    b"'.",
                ]
                .concat(),
            ));
        }
        self.read_token()?;
        Ok(true)
    }

    pub fn read_string_literal(&mut self) -> Result<Vec<u8>, TextFormatError> {
        let token = self.read_token()?;
        if token.kind != TokenType::StringLiteral {
            return Err(TextFormatError(
                b"Text parsing error: string literal expected.".to_vec(),
            ));
        }
        Ok(token.content)
    }

    pub fn back(&mut self, count: isize) {
        self.cursor = self.cursor.saturating_sub(count);
    }

    pub fn read_matching_token(&mut self, expected: TokenType) -> Result<Token, TextFormatError> {
        let token = self.read_token()?;
        if token.kind != expected {
            return Err(TextFormatError(
                b"Text parsing error: unexpected token.".to_vec(),
            ));
        }
        Ok(token)
    }

    pub fn read_token(&mut self) -> Result<Token, TextFormatError> {
        let token = self
            .peek(0)
            .cloned()
            .ok_or_else(|| TextFormatError(b"Unexpected ending.".to_vec()))?;
        self.cursor += 1;
        Ok(token)
    }

    pub fn next_token(&self, offset: isize) -> Token {
        self.peek(offset).cloned().unwrap_or_default()
    }

    pub fn look_ahead(&self, text: &[u8]) -> bool {
        self.peek(0)
            .is_some_and(|token| c_string_prefix(&token.content) == c_string_prefix(text))
    }

    pub fn look_ahead_type(&self, kind: TokenType) -> bool {
        self.peek(0).is_some_and(|token| token.kind == kind)
    }

    pub fn advance_if(&mut self, text: &[u8]) -> bool {
        self.advance_matching(self.look_ahead(text))
    }

    pub fn advance_if_type(&mut self, kind: TokenType) -> bool {
        self.advance_matching(self.look_ahead_type(kind))
    }

    pub fn is_end(&self) -> bool {
        usize::try_from(self.cursor) == Ok(self.tokens.len())
    }

    /// The tokenizer accepts every byte stream and skips bytes without a token kind.
    pub fn is_legal_text(&self) -> bool {
        true
    }

    fn peek(&self, offset: isize) -> Option<&Token> {
        let index = usize::try_from(self.cursor.checked_add(offset)?).ok()?;
        self.tokens.get(index)
    }

    fn advance_matching(&mut self, condition: bool) -> bool {
        self.cursor += isize::from(condition);
        condition
    }

    fn read_signed(&mut self) -> Result<(Token, bool), TextFormatError> {
        let mut token = self.read_token()?;
        let negative = token.content == b"-";
        if negative {
            token = self.read_token()?;
        }
        Ok((token, negative))
    }
}

fn terminated_literal(content: &[u8]) -> (Vec<u8>, i32) {
    let base = if content.starts_with(b"0x") { 16 } else { 10 };
    let mut bytes = content.to_vec();
    bytes.push(0);
    (bytes, base)
}

fn int_expected() -> TextFormatError {
    TextFormatError(b"Text parsing error: int expected.".to_vec())
}

pub fn split(text: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    text.split(move |&byte| byte == separator)
        .filter(|part| !part.is_empty())
}

pub(crate) fn parse_int_literal(content: &[u8]) -> i32 {
    let (bytes, base) = terminated_literal(content);
    // The token bytes have a trailing C terminator and live through the conversion.
    unsafe { libc::strtoll(bytes.as_ptr().cast(), std::ptr::null_mut(), base) as i32 }
}
