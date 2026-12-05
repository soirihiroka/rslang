// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-token.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

//! Token kinds, spellings, and flags used by the lexer.

use std::borrow::Cow;

use crate::{name::Name, source_loc::SourceLoc};

macro_rules! define_token_types {
    ($($name:ident => $description:expr),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        #[repr(u8)]
        pub enum TokenType {
            $($name),+
        }

        impl TokenType {
            pub const ALL: &[Self] = &[$(Self::$name),+];

            pub const fn description(self) -> &'static str {
                match self {
                    $(Self::$name => $description),+
                }
            }
        }
    };
}

// Token order and descriptions are from source/compiler-core/slang-token-defs.h.
define_token_types! {
    Unknown => "<unknown>",
    EndOfFile => "end of file",
    Invalid => "invalid character",
    Identifier => "identifier",
    IntegerLiteral => "integer literal",
    FloatingPointLiteral => "floating-point literal",
    StringLiteral => "string literal",
    CharLiteral => "character literal",
    WhiteSpace => "whitespace",
    NewLine => "end of line",
    LineComment => "line comment",
    BlockComment => "block comment",

    Semicolon => "';'",
    Comma => "','",
    Dot => "'.'",
    DotDot => "'..'",
    Ellipsis => "'...'",

    LBrace => "'{'",
    RBrace => "'}'",
    LBracket => "'['",
    RBracket => "']'",
    LParent => "'('",
    RParent => "')'",

    OpAssign => "'='",
    OpAdd => "'+'",
    OpSub => "'-'",
    OpMul => "'*'",
    OpDiv => "'/'",
    OpMod => "'%'",
    OpNot => "'!'",
    OpBitNot => "'~'",
    OpLsh => "'<<'",
    OpRsh => "'>>'",
    OpEql => "'=='",
    OpNeq => "'!='",
    OpGreater => "'>'",
    OpLess => "'<'",
    OpGeq => "'>='",
    OpLeq => "'<='",
    OpAnd => "'&&'",
    OpOr => "'||'",
    OpBitAnd => "'&'",
    OpBitOr => "'|'",
    OpBitXor => "'^'",
    OpInc => "'++'",
    OpDec => "'--'",

    OpAddAssign => "'+='",
    OpSubAssign => "'-='",
    OpMulAssign => "'*='",
    OpDivAssign => "'/='",
    OpModAssign => "'%='",
    OpShlAssign => "'<<='",
    OpShrAssign => "'>>='",
    OpAndAssign => "'&='",
    OpOrAssign => "'|='",
    OpXorAssign => "'^='",

    QuestionMark => "'?'",
    Colon => "':'",
    RightArrow => "'->'",
    DoubleRightArrow => "'=>'",
    At => "'@'",
    Dollar => "'$'",
    DollarDollar => "'$$'",
    Pound => "'#'",
    PoundPound => "'##'",

    Scope => "'::'",

    CompletionRequest => "'#?'",
}

pub type TokenFlags = u8;

pub const AT_START_OF_LINE: TokenFlags = 1 << 0;
pub const AFTER_WHITESPACE: TokenFlags = 1 << 1;
pub const SCRUBBING_NEEDED: TokenFlags = 1 << 2;
pub const NAME: TokenFlags = 1 << 3;

#[derive(Clone, Debug)]
enum Spelling<'source> {
    Text(Cow<'source, [u8]>),
    Name(Name),
}

#[derive(Clone, Debug)]
pub struct Token<'source> {
    pub kind: TokenType,
    pub loc: SourceLoc,
    flags: TokenFlags,
    spelling: Spelling<'source>,
}

impl<'source> Token<'source> {
    pub fn new(
        kind: TokenType,
        text: impl Into<Cow<'source, [u8]>>,
        loc: SourceLoc,
        flags: TokenFlags,
    ) -> Self {
        Self {
            kind,
            loc,
            flags: flags & !NAME,
            spelling: Spelling::Text(text.into()),
        }
    }

    pub fn flags(&self) -> TokenFlags {
        self.flags
    }

    pub fn content(&self) -> &[u8] {
        match &self.spelling {
            Spelling::Text(text) => text,
            Spelling::Name(name) => name.text(),
        }
    }

    pub fn has_content(&self) -> bool {
        !self.content().is_empty()
    }

    pub fn content_length(&self) -> usize {
        self.content().len()
    }

    pub fn name(&self) -> Option<&Name> {
        match &self.spelling {
            Spelling::Text(_) => None,
            Spelling::Name(name) => Some(name),
        }
    }

    pub fn set_content(&mut self, text: impl Into<Cow<'source, [u8]>>) {
        self.flags &= !NAME;
        self.spelling = Spelling::Text(text.into());
    }

    pub fn set_name(&mut self, name: Name) {
        self.flags |= NAME;
        self.spelling = Spelling::Name(name);
    }

    pub(crate) fn add_flags(&mut self, flags: TokenFlags) {
        self.flags |= flags & !NAME;
    }

    pub(crate) fn into_owned(self) -> Token<'static> {
        Token {
            kind: self.kind,
            loc: self.loc,
            flags: self.flags,
            spelling: match self.spelling {
                Spelling::Text(text) => Spelling::Text(Cow::Owned(text.into_owned())),
                Spelling::Name(name) => Spelling::Name(name),
            },
        }
    }
}

impl Default for Token<'_> {
    fn default() -> Self {
        Self::new(TokenType::Unknown, &[][..], SourceLoc::default(), 0)
    }
}
