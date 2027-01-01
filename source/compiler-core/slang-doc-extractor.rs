// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-doc-extractor.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::{DiagnosticSink, Emission},
    lexer::Lexer,
    name::NamePool,
    slang_string::UnownedStringSlice,
    source_loc::{SourceFile, SourceLoc, SourceManager, SourceRange, SourceViewRef},
    string_util::lines,
    token::{AT_START_OF_LINE, Token, TokenType},
};
use std::{ops::Range, sync::Arc};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkupVisibility {
    #[default]
    Public,
    Internal,
    Hidden,
}

pub mod markup_flag {
    pub const BEFORE: u32 = 1;
    pub const AFTER: u32 = 2;
    pub const IS_MULTI_TOKEN: u32 = 4;
    pub const IS_BLOCK: u32 = 8;
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkupType {
    #[default]
    None,
    BlockBefore,
    LineBangBefore,
    LineSlashBefore,
    OrdinaryBlockBefore,
    OrdinaryLineBefore,
    BlockAfter,
    LineBangAfter,
    LineSlashAfter,
    OrdinaryLineAfter,
}

impl MarkupType {
    pub fn is_before(self) -> bool {
        (Self::BlockBefore..=Self::OrdinaryLineBefore).contains(&self)
    }
    pub fn is_after(self) -> bool {
        self >= Self::BlockAfter
    }
    pub fn flags(self) -> u32 {
        use markup_flag::*;
        let placement = if self.is_before() {
            BEFORE
        } else if self.is_after() {
            AFTER
        } else {
            return 0;
        };
        placement
            | match self {
                Self::BlockBefore | Self::BlockAfter | Self::OrdinaryBlockBefore => IS_BLOCK,
                _ => IS_MULTI_TOKEN,
            }
    }

    pub fn remove_start(self, comment: &[u8]) -> &[u8] {
        let prefix: &[u8] = match self {
            Self::BlockBefore if comment.starts_with(b"/*!") => b"/*!",
            Self::BlockBefore => b"/**",
            Self::BlockAfter if comment.starts_with(b"/*!<") => b"/*!<",
            Self::BlockAfter => b"/**<",
            Self::OrdinaryBlockBefore => b"/*",
            Self::LineBangBefore => b"//!",
            Self::LineSlashBefore => b"///",
            Self::OrdinaryLineBefore | Self::OrdinaryLineAfter => b"//",
            Self::LineBangAfter => b"//!<",
            Self::LineSlashAfter => b"///<",
            Self::None => return comment,
        };
        comment.strip_prefix(prefix).unwrap_or(comment)
    }

    pub fn find(tok: &Token<'_>) -> Self {
        let text = tok.content();
        let after = text.get(3) == Some(&b'<');
        match tok.kind {
            TokenType::BlockComment => match text.get(2) {
                Some(b'!' | b'*') if after => Self::BlockAfter,
                Some(b'!' | b'*') => Self::BlockBefore,
                _ => Self::OrdinaryBlockBefore,
            },
            TokenType::LineComment => match text.get(2) {
                Some(b'!') if after => Self::LineBangAfter,
                Some(b'!') => Self::LineBangBefore,
                Some(b'/') if after => Self::LineSlashAfter,
                Some(b'/') => Self::LineSlashBefore,
                _ if tok.flags() & AT_START_OF_LINE != 0 => Self::OrdinaryLineBefore,
                _ => Self::OrdinaryLineAfter,
            },
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i32)]
pub enum Location {
    #[default]
    None,
    Before,
    AfterParam,
    AfterSemicolon,
    AfterEnumCase,
    AfterGenericParam,
}
impl Location {
    pub fn is_before(self) -> bool {
        self == Self::Before
    }
    pub fn is_after(self) -> bool {
        self >= Self::AfterParam
    }
    fn direction(self) -> isize {
        if self.is_before() { -1 } else { 1 }
    }
}
#[derive(Clone, Debug, Default)]
pub struct FoundMarkup {
    pub location: Location,
    pub kind: MarkupType,
    pub range: Range<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum SearchStyle {
    #[default]
    None,
    EnumCase,
    Param,
    Variable,
    Before,
    Function,
    GenericParam,
    Attribute,
}
#[derive(Clone, Copy, Debug)]
pub struct SearchItemInput {
    pub source_loc: SourceLoc,
    pub search_style: SearchStyle,
}
#[derive(Clone, Debug, Default)]
pub struct SearchItemOutput {
    pub view_index: Option<usize>,
    pub input_index: usize,
    pub text: Vec<u8>,
    pub visibility: MarkupVisibility,
}

/// As with List::setCount, a shrink keeps constructed rows alive. When an
/// existing row has no matching comment, the extractor retains its old text.
#[derive(Default)]
pub struct SearchResults {
    slots: Vec<SearchItemOutput>,
    count: usize,
}
impl SearchResults {
    pub fn set_count(&mut self, count: usize) {
        if count > self.slots.len() {
            self.slots.truncate(self.count);
            self.slots.resize_with(count, SearchItemOutput::default);
        }
        self.count = count;
    }
}
impl std::ops::Deref for SearchResults {
    type Target = [SearchItemOutput];
    fn deref(&self) -> &Self::Target {
        &self.slots[..self.count]
    }
}
impl std::ops::DerefMut for SearchResults {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slots[..self.count]
    }
}

#[derive(Default)]
pub struct DocMarkupExtractor {
    pub search_in_ordinary_comments: bool,
}

struct FindInfo<'a> {
    file: &'a SourceFile,
    range: SourceRange,
    tokens: &'a [Token<'a>],
    ordinary: bool,
}

fn trim(text: &[u8]) -> &[u8] {
    UnownedStringSlice::from(text).trim().bytes()
}

fn indentation(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|&&b| b == b' ').count()
}

impl FindInfo<'_> {
    fn offset(&self, tok: &Token<'_>) -> u32 {
        self.range.offset_of(tok.loc).unwrap() as u32
    }
    fn find_start(&self, mut i: usize, loc: Location) -> Option<usize> {
        use TokenType::*;
        let direction = loc.direction();
        let mut depth = 0isize;
        while let Some(tok) = self.tokens.get(i) {
            match tok.kind {
                LBrace | LBracket | LParent | OpLess => depth += direction,
                OpGreater if depth == 0 && loc == Location::AfterGenericParam => {
                    return Some(i + 1);
                }
                RParent if depth == 0 && loc == Location::AfterParam => return Some(i + 1),
                RBracket | OpGreater | RParent => depth -= direction,
                RBrace if matches!(loc, Location::Before | Location::AfterEnumCase) => return None,
                BlockComment | LineComment if depth == 0 => {
                    let kind = MarkupType::find(tok);
                    // The pin permits ordinary trailing lines even when ordinary
                    // leading comments are disabled.
                    let disabled = !self.ordinary
                        && matches!(
                            kind,
                            MarkupType::OrdinaryBlockBefore | MarkupType::OrdinaryLineBefore
                        );
                    if !disabled
                        && ((loc.is_before() && kind.is_before())
                            || (loc.is_after() && kind.is_after()))
                    {
                        return Some(i);
                    }
                }
                Comma if depth == 0 => match loc {
                    Location::AfterParam
                    | Location::AfterEnumCase
                    | Location::AfterGenericParam => return Some(i + 1),
                    Location::Before => return None,
                    _ => {}
                },
                Semicolon if loc.is_before() => return None,
                Semicolon if depth == 0 && loc == Location::AfterSemicolon => return Some(i + 1),
                _ => {}
            }
            if depth < 0 {
                return None;
            }
            i = i.checked_add_signed(direction)?;
        }
        None
    }

    fn find_at(&self, index: usize, location: Location) -> Option<FoundMarkup> {
        let start = self.find_start(index, location)?;
        // Zero is excluded as an initial candidate, but a run of line
        // comments can extend backwards to include token zero.
        if start == 0 {
            return None;
        }
        let tok = self.tokens.get(start)?;
        let kind = MarkupType::find(tok);
        let flags = kind.flags();
        let required = if location.is_before() {
            markup_flag::BEFORE
        } else {
            markup_flag::AFTER
        };
        if flags & required == 0 {
            return None;
        }
        let mut end = start;
        if flags & markup_flag::IS_MULTI_TOKEN != 0 {
            let mut line = self.file.line_index_from_offset(self.offset(tok));
            let direction = location.direction();
            while let (Some(next), Some(expected)) = (
                end.checked_add_signed(direction),
                line.checked_add_signed(direction),
            ) {
                let Some(candidate) = self.tokens.get(next) else {
                    break;
                };
                if MarkupType::find(candidate) != kind
                    || !self
                        .file
                        .is_offset_on_line(self.offset(candidate), expected)
                {
                    break;
                }
                line = expected;
                end = next;
            }
        }
        Some(FoundMarkup {
            location,
            kind,
            range: start.min(end)..start.max(end) + 1,
        })
    }

    fn find(&self, loc: SourceLoc, style: SearchStyle) -> Option<FoundMarkup> {
        // Upstream binary search excludes token zero and includes the EOF sentinel.
        let index = self
            .tokens
            .get(1..)?
            .binary_search_by_key(&loc.raw(), |tok| tok.loc.raw())
            .ok()?
            + 1;
        let after = match style {
            SearchStyle::None => return None,
            SearchStyle::Before | SearchStyle::Function => {
                return self.find_at(index, Location::Before);
            }
            SearchStyle::Attribute => return self.find_at(index.checked_sub(2)?, Location::Before),
            SearchStyle::Param => Location::AfterParam,
            SearchStyle::GenericParam => Location::AfterGenericParam,
            SearchStyle::Variable => Location::AfterSemicolon,
            SearchStyle::EnumCase => Location::AfterEnumCase,
        };
        self.find_at(index, Location::Before)
            .or_else(|| self.find_at(index, after))
    }

    fn text(&self, found: &FoundMarkup) -> Vec<u8> {
        let tokens = &self.tokens[found.range.clone()];
        let mut output = Vec::new();
        let mut append = |line: &[u8]| {
            output.extend_from_slice(line);
            output.push(b'\n');
        };
        if found.kind.flags() & markup_flag::IS_BLOCK != 0 {
            let [tok] = tokens else { unreachable!() };
            let start_line = self
                .file
                .line_containing_offset(self.offset(tok))
                .unwrap_or_default();
            let mut max_indent = usize::MAX;
            let mut all = lines(tok.content()).enumerate().peekable();
            while let Some((index, mut line)) = all.next() {
                if index == 0
                    && UnownedStringSlice::from(start_line).contains_address(line.as_ptr())
                {
                    max_indent = line.as_ptr().addr() - start_line.as_ptr().addr();
                    line = found.kind.remove_start(line);
                }
                let last = all.peek().is_none();
                if last {
                    // Strip the closing delimiter without underflow on short or unterminated input.
                    line = &line[..line.len().saturating_sub(2)];
                }
                if index > 0 {
                    line = &line[indentation(line).min(max_indent)..];
                }
                if (index == 0 || last) && trim(line).is_empty() {
                    continue;
                }
                append(line);
            }
        } else {
            let lines = tokens.iter().enumerate().filter_map(|(i, tok)| {
                let line = found.kind.remove_start(tok.content());
                if (i == 0 || i + 1 == tokens.len()) && trim(line).is_empty() {
                    None
                } else {
                    Some(line)
                }
            });
            let min_indent = lines.clone().map(indentation).min().unwrap_or(0);
            for line in lines {
                append(&line[min_indent..]);
            }
        }
        output
    }

    fn visibility(&self) -> Vec<MarkupVisibility> {
        let mut result = Vec::with_capacity(self.file.line_break_offsets().len() + 1);
        let mut current = MarkupVisibility::Public;
        for tok in self.tokens {
            if tok.kind != TokenType::LineComment {
                continue;
            }
            let Some(access) = tok.content().strip_prefix(b"//@") else {
                continue;
            };
            let next = match trim(access) {
                b"hidden:" | b"private:" => MarkupVisibility::Hidden,
                b"internal:" => MarkupVisibility::Internal,
                b"public:" => MarkupVisibility::Public,
                _ => continue,
            };
            if current != next {
                result.resize(self.file.line_index_from_offset(self.offset(tok)), current);
                current = next;
            }
        }
        result.resize(self.file.line_break_offsets().len() + 1, current);
        result
    }
}

impl DocMarkupExtractor {
    /// Append one view per source file and order results first by view and
    /// then by file offset. Each result retains its original input index.
    /// Both sorts preserve ties in their incoming order. The native sort
    /// leaves the relative order of equivalent keys unspecified.
    pub fn extract(
        &self,
        inputs: &[SearchItemInput],
        manager: &SourceManager,
        sink: &mut DiagnosticSink,
        views: &mut Vec<SourceViewRef>,
        output: &mut SearchResults,
    ) -> Emission<()> {
        struct Entry {
            view: Option<usize>,
            offset: u32,
            style: SearchStyle,
            input: usize,
        }
        let mut entries: Vec<_> = inputs
            .iter()
            .enumerate()
            .map(|(input, item)| Entry {
                view: None,
                offset: item.source_loc.raw(),
                style: item.search_style,
                input,
            })
            .collect();
        entries.sort_by_key(|e| e.offset);
        let mut current: Option<(SourceRange, usize)> = None;
        for e in &mut entries {
            if e.style == SearchStyle::None {
                continue;
            }
            let loc = SourceLoc::from_raw(e.offset);
            if current.is_none_or(|(range, _)| !range.contains(loc)) {
                let Some(view) = manager.find_source_view(loc) else {
                    continue;
                };
                let (range, file) = {
                    let guard = view.read().unwrap();
                    (guard.range(), guard.file().clone())
                };
                let index = views
                    .iter()
                    .position(|v| Arc::ptr_eq(v.read().unwrap().file(), &file))
                    .unwrap_or_else(|| {
                        views.push(view);
                        views.len() - 1
                    });
                current = Some((range, index));
            }
            let (range, index) = current.unwrap();
            e.view = Some(index);
            e.offset = range.offset_of(loc).unwrap() as u32;
        }
        entries.sort_by_key(|e| (e.view, e.offset));
        output.set_count(entries.len());
        let mut names = NamePool::default();
        let mut first = 0;
        for group in entries.chunk_by(|a, b| a.view == b.view) {
            let dest = &mut output[first..first + group.len()];
            first += group.len();
            let begin_row = |entry: &Entry, dst: &mut SearchItemOutput| {
                dst.view_index = None;
                dst.input_index = entry.input;
                dst.visibility = MarkupVisibility::Public;
            };
            let Some(index) = group[0].view else {
                for (entry, dst) in group.iter().zip(dest) {
                    begin_row(entry, dst);
                }
                continue;
            };
            // A fatal lexer diagnostic leaves the first row unassigned
            // and subsequent rows untouched.
            begin_row(&group[0], &mut dest[0]);
            let (range, file, content) = {
                let view = views[index].read().unwrap();
                (
                    view.range(),
                    view.file().clone(),
                    view.content().unwrap_or_default(),
                )
            };
            let mut lexer = Lexer::new(&content, range.begin, Some(&mut names));
            let tokens = lexer.lex_all_markup_tokens().into_vec();
            for diagnostic in lexer.diagnostics() {
                diagnostic.emit(sink)?;
            }
            let file = file.read().unwrap();
            let info = FindInfo {
                file: &file,
                range,
                tokens: &tokens,
                ordinary: self.search_in_ordinary_comments,
            };
            let visibility = info.visibility();
            for (entry, dst) in group.iter().zip(dest) {
                dst.view_index = entry.view;
                dst.input_index = entry.input;
                let line = file.line_index_from_offset(entry.offset);
                dst.visibility = visibility[line];
                let loc = range.begin.offset(i64::from(entry.offset));
                if let Some(found) = info.find(loc, entry.style) {
                    dst.text = info.text(&found);
                }
            }
        }
        Ok(())
    }
}
