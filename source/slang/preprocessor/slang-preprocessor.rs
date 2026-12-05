// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/preprocessor/slang-preprocessor.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
};

use crate::{
    compiler::{is_valid_glsl_version, is_valid_slang_language_version},
    diagnostic_sink::{DiagnosticSink, Emission, Severity, SourceWarningStateTracker},
    rich_diagnostics::{DiagnosticValue, emit_generated},
    source_loc::{SourceLoc, SourceManager},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum PragmaWarningSpecifier {
    #[default]
    Default,
    Disable,
    Error,
    Once,
    Suppress,
}

enum WarningPayload {
    Location(SourceLoc),
    Unconsumed,
    Consumed,
    Previous(usize),
}

struct WarningEntry {
    specifier: PragmaWarningSpecifier,
    absolute_location: u32,
    payload: WarningPayload,
}

#[derive(Default)]
struct WarningTimeline {
    entries: Vec<WarningEntry>,
}

#[derive(Clone, Copy)]
struct InvalidWarningLocation {
    location: SourceLoc,
    prior_suppression: Option<SourceLoc>,
}

impl WarningTimeline {
    fn entry_at(&self, location: u32) -> Option<usize> {
        self.entries
            .partition_point(|entry| entry.absolute_location <= location)
            .checked_sub(1)
    }

    fn consume(&mut self, location: u32) -> PragmaWarningSpecifier {
        let Some(index) = self.entry_at(location) else {
            return PragmaWarningSpecifier::Default;
        };
        let entry = &self.entries[index];
        if entry.specifier != PragmaWarningSpecifier::Once {
            return entry.specifier;
        }
        let owner = match entry.payload {
            WarningPayload::Previous(index) => index,
            _ => index,
        };
        match self.entries[owner].payload {
            WarningPayload::Unconsumed => {
                self.entries[owner].payload = WarningPayload::Consumed;
                PragmaWarningSpecifier::Default
            }
            WarningPayload::Consumed => PragmaWarningSpecifier::Disable,
            _ => unreachable!("a once entry references its consumption state"),
        }
    }

    fn most_recent(&self) -> (PragmaWarningSpecifier, Option<usize>) {
        self.entries
            .last()
            .map_or((PragmaWarningSpecifier::Default, None), |entry| {
                (entry.specifier, Some(self.entries.len() - 1))
            })
    }

    fn append(
        &mut self,
        absolute_location: u32,
        specifier: PragmaWarningSpecifier,
        restore: Option<usize>,
        location: SourceLoc,
    ) -> Option<InvalidWarningLocation> {
        let last_location = self
            .entries
            .last()
            .map_or(0, |entry| entry.absolute_location);
        if absolute_location <= last_location {
            let prior_suppression = self.entry_at(absolute_location).and_then(|id| {
                let entry = &self.entries[id];
                match (&entry.specifier, &entry.payload) {
                    (PragmaWarningSpecifier::Suppress, WarningPayload::Location(location)) => {
                        Some(*location)
                    }
                    _ => None,
                }
            });
            return Some(InvalidWarningLocation {
                location,
                prior_suppression,
            });
        }

        if specifier != self.most_recent().0 || specifier == PragmaWarningSpecifier::Once {
            let payload = if specifier == PragmaWarningSpecifier::Once {
                match restore {
                    Some(index) => {
                        assert_eq!(self.entries[index].specifier, PragmaWarningSpecifier::Once);
                        let owner = match self.entries[index].payload {
                            WarningPayload::Previous(previous) => previous,
                            _ => index,
                        };
                        WarningPayload::Previous(owner)
                    }
                    None => WarningPayload::Unconsumed,
                }
            } else {
                WarningPayload::Location(location)
            };
            self.entries.push(WarningEntry {
                specifier,
                absolute_location,
                payload,
            });
        }
        None
    }
}

#[derive(Default)]
struct WarningTimelines {
    ids: HashMap<i32, usize>,
    entries: Vec<(i32, WarningTimeline)>,
}

impl WarningTimelines {
    fn index_for(&mut self, id: i32) -> usize {
        *self.ids.entry(id).or_insert_with(|| {
            let index = self.entries.len();
            self.entries.push((id, WarningTimeline::default()));
            index
        })
    }
}

#[derive(Default)]
struct WarningStateTracker {
    source_manager: Option<SourceManager>,
    timelines: RefCell<WarningTimelines>,
    stack: RefCell<Vec<SourceLoc>>,
    persisted_absolute_source_loc_counter: Cell<u32>,
}

impl SourceWarningStateTracker for WarningStateTracker {
    fn consume_warning_severity(
        &self,
        location: SourceLoc,
        id: i32,
        severity: Severity,
    ) -> Severity {
        let mut timelines = self.timelines.borrow_mut();
        let Some(&index) = timelines.ids.get(&id) else {
            return severity;
        };
        match timelines.entries[index]
            .1
            .consume(self.absolute_location(location))
        {
            PragmaWarningSpecifier::Disable | PragmaWarningSpecifier::Suppress => Severity::DISABLE,
            PragmaWarningSpecifier::Error => Severity::ERROR,
            _ => severity,
        }
    }
}

impl WarningStateTracker {
    fn new(source_manager: Option<SourceManager>) -> Self {
        Self {
            source_manager,
            ..Self::default()
        }
    }

    fn absolute_location(&self, loc: SourceLoc) -> u32 {
        self.source_manager
            .as_ref()
            .map_or_else(|| loc.raw(), |manager| manager.absolute_location(loc))
    }

    fn report_invalid_location(
        &self,
        sink: Option<&mut DiagnosticSink>,
        id: i32,
        invalid: Option<InvalidWarningLocation>,
    ) -> Emission<()> {
        let (Some(sink), Some(invalid)) = (sink, invalid) else {
            return Ok(());
        };
        let id = id.to_string();
        emit_generated(
            sink,
            b"pragmaWarningCannotInsertHere",
            &[
                ("id", DiagnosticValue::Bytes(id.as_bytes())),
                ("location", DiagnosticValue::Location(invalid.location)),
            ],
        )?;
        if let Some(prior) = invalid.prior_suppression {
            emit_generated(
                sink,
                b"pragmaWarningPointSuppress",
                &[
                    ("id", DiagnosticValue::Bytes(id.as_bytes())),
                    ("location", DiagnosticValue::Location(prior)),
                ],
            )?;
        }
        Ok(())
    }

    fn add_entry(
        &self,
        location: SourceLoc,
        next_line_end: SourceLoc,
        id: i32,
        specifier: PragmaWarningSpecifier,
        mut sink: Option<&mut DiagnosticSink>,
    ) -> Emission<()> {
        let absolute = self.absolute_location(location);
        let (index, previous, restore, invalid) = {
            let mut timelines = self.timelines.borrow_mut();
            let index = timelines.index_for(id);
            let timeline = &mut timelines.entries[index].1;
            let (previous, restore) = timeline.most_recent();
            let invalid = timeline.append(absolute, specifier, None, location);
            (index, previous, restore, invalid)
        };
        self.report_invalid_location(sink.as_deref_mut(), id, invalid)?;

        if specifier == PragmaWarningSpecifier::Suppress {
            let absolute_end = self.absolute_location(next_line_end);
            let invalid = self.timelines.borrow_mut().entries[index].1.append(
                absolute_end,
                previous,
                restore,
                next_line_end,
            );
            self.report_invalid_location(sink, id, invalid)?;
        }
        Ok(())
    }

    fn push(&self, location: SourceLoc) {
        self.stack.borrow_mut().push(location);
    }

    fn pop(&self, location: SourceLoc, mut sink: Option<&mut DiagnosticSink>) -> Emission<()> {
        let pushed = self.stack.borrow_mut().pop();
        if let Some(pushed) = pushed {
            let absolute = self.absolute_location(location);
            let absolute_pushed = self.absolute_location(pushed);
            let count = self.timelines.borrow().entries.len();
            for index in 0..count {
                let (id, invalid) = {
                    let mut timelines = self.timelines.borrow_mut();
                    let (id, timeline) = &mut timelines.entries[index];
                    let restore = timeline.entry_at(absolute_pushed);
                    let specifier = restore.map_or(PragmaWarningSpecifier::Default, |index| {
                        timeline.entries[index].specifier
                    });
                    (*id, timeline.append(absolute, specifier, restore, location))
                };
                self.report_invalid_location(sink.as_deref_mut(), id, invalid)?;
            }
        } else if let Some(sink) = sink {
            emit_generated(
                sink,
                b"pragmaWarningPopEmpty",
                &[("location", DiagnosticValue::Location(location))],
            )?;
        }
        Ok(())
    }
}

use crate::token::{AT_START_OF_LINE, Token, TokenType};

#[derive(Clone, Copy, Eq, PartialEq)]
enum DirectiveInput {
    Expanded,
    Raw,
}

trait DirectiveTokens {
    fn peek(&mut self, input: DirectiveInput) -> Emission<Token<'static>>;
    fn read(&mut self, input: DirectiveInput) -> Emission<Token<'static>>;
    fn macro_is_defined(&self, spelling: &[u8]) -> bool;
    fn sink(&mut self) -> &mut DiagnosticSink;
}

struct DirectiveContext<'a, S> {
    source: &'a mut S,
    directive: Token<'static>,
    parse_error: bool,
    checked_end: bool,
}

enum DirectiveExpectation<'a> {
    Directive,
    Expression(Option<&'a Token<'static>>),
    DefinedExpression(Option<&'a Token<'static>>),
    MacroParameters,
}

impl<S: DirectiveTokens> DirectiveContext<'_, S> {
    fn location(&mut self) -> Emission<SourceLoc> {
        Ok(self.source.peek(DirectiveInput::Expanded)?.loc)
    }

    fn at_end_of_line(&mut self) -> Emission<bool> {
        let kind = self.source.peek(DirectiveInput::Raw)?.kind;
        Ok(matches!(kind, TokenType::NewLine | TokenType::EndOfFile))
    }

    fn skip_to_end(&mut self) -> Emission<()> {
        while !self.at_end_of_line()? {
            self.source.read(DirectiveInput::Raw)?;
        }
        Ok(())
    }

    fn advance(&mut self, input: DirectiveInput) -> Emission<Token<'static>> {
        if input == DirectiveInput::Expanded && self.at_end_of_line()? {
            self.source.peek(DirectiveInput::Raw)
        } else {
            self.source.read(input)
        }
    }

    fn expect(
        &mut self,
        input: DirectiveInput,
        kind: TokenType,
        expectation: DirectiveExpectation<'_>,
    ) -> Emission<Option<Token<'static>>> {
        if self.source.peek(input)?.kind == kind {
            return self.advance(input).map(Some);
        }
        if self.parse_error {
            return Ok(None);
        }
        let expected = DiagnosticValue::Bytes(kind.description().as_bytes());
        let location = DiagnosticValue::Location(self.location()?);
        match expectation {
            DirectiveExpectation::Directive => {
                emit_generated(
                    self.source.sink(),
                    b"expectedTokenInPreprocessorDirective",
                    &[
                        ("expectedToken", expected),
                        (
                            "directive",
                            DiagnosticValue::Bytes(self.directive.content()),
                        ),
                        ("location", location),
                    ],
                )?;
            }
            DirectiveExpectation::Expression(opening)
            | DirectiveExpectation::DefinedExpression(opening) => {
                let name = if matches!(expectation, DirectiveExpectation::Expression(_)) {
                    b"expectedTokenInPreprocessorExpression".as_slice()
                } else {
                    b"expectedTokenInDefinedExpression".as_slice()
                };
                let opening_token = opening.map_or(&[][..], Token::content);
                let opening_location = opening.map_or_else(SourceLoc::default, |token| token.loc);
                emit_generated(
                    self.source.sink(),
                    name,
                    &[
                        ("expectedToken", expected),
                        ("openingToken", DiagnosticValue::Bytes(opening_token)),
                        ("location", location),
                        ("openingLoc", DiagnosticValue::Location(opening_location)),
                    ],
                )?;
            }
            DirectiveExpectation::MacroParameters => {
                emit_generated(
                    self.source.sink(),
                    b"expectedTokenInMacroParameters",
                    &[("expectedToken", expected), ("location", location)],
                )?;
            }
        }
        self.parse_error = true;
        Ok(None)
    }

    fn parse_expression(&mut self) -> Emission<i32> {
        let left = self.parse_unary()?;
        self.parse_infix(left, 0)
    }

    fn parse_unary(&mut self) -> Emission<i32> {
        use TokenType::*;
        let next = self.source.peek(DirectiveInput::Expanded)?;
        if matches!(next.kind, EndOfFile | NewLine) {
            self.report_bad_expression(next.loc)?;
            return Ok(0);
        }

        let token = self.advance(DirectiveInput::Expanded)?;
        let value = match token.kind {
            OpSub => self.parse_unary()?.wrapping_neg(),
            OpNot => i32::from(self.parse_unary()? == 0),
            OpBitNot => !self.parse_unary()?,
            LParent => {
                let value = self.parse_expression()?;
                self.expect(
                    DirectiveInput::Expanded,
                    RParent,
                    DirectiveExpectation::Expression(Some(&token)),
                )?;
                value
            }
            IntegerLiteral => directive_integer(token.content()),
            Identifier => match token.content() {
                b"defined" => self.parse_query(false)?,
                b"__has_feature" => self.parse_query(true)?,
                spelling => {
                    emit_generated(
                        self.source.sink(),
                        b"undefinedIdentifierInPreprocessorExpression",
                        &[
                            ("identifier", DiagnosticValue::Bytes(spelling)),
                            ("location", DiagnosticValue::Location(token.loc)),
                        ],
                    )?;
                    0
                }
            },
            _ => {
                self.report_bad_expression(token.loc)?;
                0
            }
        };
        Ok(value)
    }

    fn report_bad_expression(&mut self, location: SourceLoc) -> Emission<()> {
        emit_generated(
            self.source.sink(),
            b"syntaxErrorInPreprocessorExpression",
            &[("location", DiagnosticValue::Location(location))],
        )?;
        Ok(())
    }

    fn parse_query(&mut self, feature: bool) -> Emission<i32> {
        use TokenType::*;
        let opening = if self.source.peek(DirectiveInput::Raw)?.kind == LParent {
            Some(self.advance(DirectiveInput::Raw)?)
        } else {
            None
        };
        let Some(name) = self.expect(
            DirectiveInput::Raw,
            Identifier,
            DirectiveExpectation::DefinedExpression(None),
        )?
        else {
            return Ok(0);
        };
        if let Some(opening) = &opening
            && self
                .expect(
                    DirectiveInput::Raw,
                    RParent,
                    DirectiveExpectation::DefinedExpression(Some(opening)),
                )?
                .is_none()
        {
            return Ok(0);
        }
        Ok(i32::from(if feature {
            name.content() == b"hlsl_vk_buffer_pointer"
        } else {
            self.source.macro_is_defined(name.content())
        }))
    }

    fn parse_infix(&mut self, mut left: i32, min_precedence: u8) -> Emission<i32> {
        loop {
            let operator = self.source.peek(DirectiveInput::Expanded)?;
            let Some(precedence) =
                infix_precedence(&operator).filter(|&value| value >= min_precedence)
            else {
                return Ok(left);
            };
            self.advance(DirectiveInput::Expanded)?;
            let mut right = self.parse_unary()?;
            loop {
                let next = self.source.peek(DirectiveInput::Expanded)?;
                let Some(next_precedence) =
                    infix_precedence(&next).filter(|&value| value > precedence)
                else {
                    break;
                };
                right = self.parse_infix(right, next_precedence)?;
            }
            left = self.evaluate_infix(&operator, left, right)?;
        }
    }

    fn evaluate_infix(&mut self, operator: &Token<'_>, left: i32, right: i32) -> Emission<i32> {
        use TokenType::*;
        let value = match operator.kind {
            OpMul => left.wrapping_mul(right),
            OpDiv | OpMod if right == 0 => {
                if !self.parse_error {
                    emit_generated(
                        self.source.sink(),
                        b"divideByZeroInPreprocessorExpression",
                        &[("location", DiagnosticValue::Location(operator.loc))],
                    )?;
                }
                0
            }
            OpDiv => left.wrapping_div(right),
            OpMod => left.wrapping_rem(right),
            OpAdd => left.wrapping_add(right),
            OpSub => left.wrapping_sub(right),
            OpLsh => left.wrapping_shl(right as u32),
            OpRsh => left.wrapping_shr(right as u32),
            OpLess => i32::from(left < right),
            OpGreater => i32::from(left > right),
            OpLeq => i32::from(left <= right),
            OpGeq => i32::from(left >= right),
            OpEql => i32::from(left == right),
            OpNeq => i32::from(left != right),
            OpBitAnd => left & right,
            OpBitOr => left | right,
            OpBitXor => left ^ right,
            OpAnd => i32::from(left != 0 && right != 0),
            OpOr => i32::from(left != 0 || right != 0),
            _ => unreachable!("unsupported preprocessor operator"),
        };
        Ok(value)
    }
}

fn infix_precedence(token: &Token<'_>) -> Option<u8> {
    use TokenType::*;
    if token.flags() & AT_START_OF_LINE != 0 {
        return None;
    }
    Some(match token.kind {
        OpMul | OpDiv | OpMod => 10,
        OpAdd | OpSub => 9,
        OpLsh | OpRsh => 8,
        OpLess | OpGreater | OpLeq | OpGeq => 7,
        OpEql | OpNeq => 6,
        OpBitAnd => 5,
        OpBitOr => 4,
        OpBitXor => 3,
        OpAnd => 2,
        OpOr => 1,
        _ => return None,
    })
}

fn directive_integer(bytes: &[u8]) -> i32 {
    let radix = if bytes.starts_with(b"0x") { 16 } else { 10 };
    let mut terminated = bytes.to_vec();
    terminated.push(0);
    // SAFETY: terminated is nonempty, has a trailing NUL, and is alive for the
    // call. The null end pointer requests no output position.
    unsafe { libc::strtoll(terminated.as_ptr().cast(), std::ptr::null_mut(), radix) as i32 }
}

use std::{
    ops::{Range, RangeInclusive},
    rc::Rc,
    sync::Arc,
};

use crate::{
    include_system::{IncludeFileSystem, IncludeMode, IncludeSystem},
    lexer::{
        Lexer, LexerCheckpoint, TokenList, TokenReader, file_name_token_value, string_literal_value,
    },
    name::{Name, NamePool},
    source_loc::{
        PathInfo, SourceFileRef, SourceLocType, SourceRange, SourceViewRef, c_string_prefix,
    },
    string_escape_util::{append_cpp_escaped, append_cpp_quoted},
    token::AFTER_WHITESPACE,
    type_text_util::{find_language_version, find_source_language},
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum MacroFlavor {
    FunctionLike,
    ObjectLike,
    BuiltinObjectLike,
}

#[derive(Clone)]
enum MacroOp {
    RawSpan(RangeInclusive<usize>),
    Parameter {
        parameter: usize,
        expanded: bool,
    },
    Stringize {
        parameter: usize,
        location: SourceLoc,
    },
    Paste(SourceLoc),
    BuiltinLine,
    BuiltinFile,
}

struct MacroParam {
    name: Name,
    location: SourceLoc,
    variadic: bool,
}

struct MacroDefinition {
    flavor: MacroFlavor,
    name: Name,
    loc: SourceLoc,
    tokens: Vec<Token<'static>>,
    ops: Vec<MacroOp>,
    params: Vec<MacroParam>,
}

impl MacroDefinition {
    fn is_variadic(&self) -> bool {
        self.params
            .last()
            .is_some_and(|parameter| parameter.variadic)
    }

    fn parse_ops(&mut self, sink: &mut DiagnosticSink) -> Emission<()> {
        let mut arguments = HashMap::new();
        for (index, parameter) in self.params.iter().enumerate() {
            arguments.entry(parameter.name.text()).or_insert(index);
        }
        let parameter_index = |token: &Token<'_>| {
            (token.kind == TokenType::Identifier)
                .then(|| arguments.get(token.content()).copied())
                .flatten()
        };
        let mut span_begin = 0;
        let mut cursor = 0;
        loop {
            let index = cursor;
            let token = &self.tokens[index];
            cursor += 1;
            let op = match token.kind {
                TokenType::Identifier => {
                    let Some(parameter) = parameter_index(token) else {
                        continue;
                    };
                    MacroOp::Parameter {
                        parameter,
                        expanded: true,
                    }
                }
                TokenType::Pound => {
                    let Some(parameter) = parameter_index(&self.tokens[cursor]) else {
                        emit_generated(
                            sink,
                            b"expectedMacroParameterAfterStringize",
                            &[("location", DiagnosticValue::Location(token.loc))],
                        )?;
                        continue;
                    };
                    cursor += 1;
                    MacroOp::Stringize {
                        parameter,
                        location: token.loc,
                    }
                }
                TokenType::PoundPound => {
                    let missing = if self.ops.is_empty() && span_begin == index {
                        Some(b"tokenPasteAtStart".as_slice())
                    } else if self.tokens[cursor].kind == TokenType::EndOfFile {
                        Some(b"tokenPasteAtEnd".as_slice())
                    } else {
                        None
                    };
                    if let Some(diagnostic) = missing {
                        emit_generated(
                            sink,
                            diagnostic,
                            &[("location", DiagnosticValue::Location(token.loc))],
                        )?;
                        continue;
                    }
                    MacroOp::Paste(token.loc)
                }
                TokenType::EndOfFile => {
                    if span_begin != index || self.ops.is_empty() {
                        self.ops.push(MacroOp::RawSpan(span_begin..=index));
                    }
                    break;
                }
                _ => continue,
            };
            if span_begin != index {
                self.ops.push(MacroOp::RawSpan(span_begin..=index));
            }
            self.ops.push(op);
            span_begin = cursor;
        }

        for index in 1..self.ops.len().saturating_sub(1) {
            if matches!(self.ops[index], MacroOp::Paste(_)) {
                for neighbor in [index - 1, index + 1] {
                    if let MacroOp::Parameter { expanded, .. } = &mut self.ops[neighbor] {
                        *expanded = false;
                    }
                }
            }
        }
        Ok(())
    }
}

struct MacroActivity {
    definition: Rc<MacroDefinition>,
    previous: Option<Rc<Self>>,
}

fn macro_is_busy(definition: &Rc<MacroDefinition>, busy: Option<&MacroActivity>) -> bool {
    std::iter::successors(busy, |entry| entry.previous.as_deref())
        .any(|entry| Rc::ptr_eq(&entry.definition, definition))
}

#[derive(Default)]
struct MacroArguments {
    tokens: Vec<Token<'static>>,
    ranges: Vec<Range<usize>>,
}

impl MacroArguments {
    fn replay(&self, parameter: usize, definition: &MacroDefinition) -> Replay {
        if definition.params[parameter].variadic {
            if let Some(first) = self.ranges.get(parameter) {
                let last = self.ranges.last().expect("last argument");
                return Replay::new(self.tokens[first.start..=last.end].to_vec());
            }
            let sent = self
                .ranges
                .last()
                .and_then(|last| self.tokens.get(last.end))
                .or_else(|| self.tokens.first());
            return Replay::new(sent.cloned().into_iter().collect());
        }
        let Some(range) = self.ranges.get(parameter) else {
            assert!(self.ranges.is_empty() && definition.params.len() == 1);
            return Replay::new(self.tokens.first().cloned().into_iter().collect());
        };
        Replay::new(self.tokens[range.start..=range.end].to_vec())
    }
}

struct Replay {
    tokens: Vec<Token<'static>>,
    next: usize,
}

impl Replay {
    fn new(tokens: Vec<Token<'static>>) -> Self {
        Self { tokens, next: 0 }
    }

    fn peek(&self) -> Token<'static> {
        let mut token = self
            .tokens
            .get(self.next)
            .cloned()
            .unwrap_or_else(TokenReader::eof_token);
        if self.next == self.tokens.len().saturating_sub(1) {
            token.kind = TokenType::EndOfFile;
        }
        token
    }

    fn read(&mut self) -> Token<'static> {
        let token = self.peek();
        if self.next < self.tokens.len().saturating_sub(1) {
            self.next += 1;
        }
        token
    }

    fn remaining(&self) -> impl Iterator<Item = &Token<'static>> {
        self.tokens[..self.tokens.len().saturating_sub(1)]
            .iter()
            .skip(self.next)
    }
}

struct ExpansionServices<'a> {
    macro_definitions: &'a HashMap<Vec<u8>, Rc<MacroDefinition>>,
    source_manager: &'a SourceManager,
    names: &'a mut NamePool,
    sink: &'a mut DiagnosticSink,
    invocation_events: Option<&'a mut Vec<MacroInvocationContentAssist>>,
}

struct LexerStream {
    bytes: Arc<[u8]>,
    start: SourceLoc,
    lexer: LexerCheckpoint,
    suppress_diagnostics: bool,
    next: Token<'static>,
}

impl LexerStream {
    fn new(view: &SourceViewRef, services: &mut ExpansionServices<'_>) -> Emission<Self> {
        let (bytes, start) = {
            let view = view.read().unwrap();
            (view.content().unwrap_or_default(), view.range().begin)
        };
        let mut stream = Self {
            bytes,
            start,
            lexer: LexerCheckpoint::default(),
            suppress_diagnostics: false,
            next: TokenReader::eof_token(),
        };
        stream.next = stream.scan(services)?;
        Ok(stream)
    }

    fn scan(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        loop {
            let mut lexer = Lexer::new(&self.bytes, self.start, Some(services.names));
            lexer.resume(self.lexer);
            lexer.suppress_diagnostics(self.suppress_diagnostics);
            let token = lexer.lex_token().into_owned();
            self.lexer = lexer.checkpoint();
            for diagnostic in lexer.diagnostics() {
                diagnostic.emit(services.sink)?;
            }
            if !matches!(
                token.kind,
                TokenType::WhiteSpace | TokenType::BlockComment | TokenType::LineComment
            ) {
                return Ok(token);
            }
        }
    }

    fn read(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        let next = self.scan(services)?;
        Ok(std::mem::replace(&mut self.next, next))
    }

    fn find_next_line_end(&self, from: SourceLoc, lines: &mut usize) -> SourceLoc {
        Lexer::new(&self.bytes, self.start, None).find_next_line_end(from, lines)
    }
}

enum Stream {
    Lexer(LexerStream),
    Replay(Replay),
    Invocation(Invocation),
    Expansion(Expansion),
}

impl Stream {
    fn peek(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        match self {
            Self::Lexer(stream) => Ok(stream.next.clone()),
            Self::Replay(stream) => Ok(stream.peek()),
            Self::Invocation(stream) => Ok(stream.next.clone()),
            Self::Expansion(stream) => stream.peek(services),
        }
    }

    fn read(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        match self {
            Self::Lexer(stream) => stream.read(services),
            Self::Replay(stream) => Ok(stream.read()),
            Self::Invocation(stream) => stream.read(services),
            Self::Expansion(stream) => stream.read(services),
        }
    }

    fn busy(&self) -> Option<Rc<MacroActivity>> {
        if let Self::Invocation(invocation) = self {
            Some(Rc::clone(&invocation.activity))
        } else {
            None
        }
    }
}

#[derive(Default)]
struct StreamStack(Vec<Stream>);

impl StreamStack {
    fn push(&mut self, stream: Stream) {
        self.0.push(stream);
    }

    fn peek(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        for (index, stream) in self.0.iter_mut().enumerate().rev() {
            let token = stream.peek(services)?;
            if token.kind != TokenType::EndOfFile || index == 0 {
                return Ok(token);
            }
        }
        unreachable!("peeking an input stream requires a base stream")
    }

    fn read(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        loop {
            let token = self
                .0
                .last_mut()
                .expect("base input stream")
                .read(services)?;
            if token.kind != TokenType::EndOfFile || self.0.len() == 1 {
                return Ok(token);
            }
            self.0.pop();
        }
    }

    fn skip_whitespace(&mut self, services: &mut ExpansionServices<'_>) -> Emission<()> {
        while matches!(
            self.peek(services)?.kind,
            TokenType::NewLine
                | TokenType::WhiteSpace
                | TokenType::BlockComment
                | TokenType::LineComment
        ) {
            self.read(services)?;
        }
        Ok(())
    }

    fn busy(&self) -> Option<Rc<MacroActivity>> {
        self.0.last().and_then(Stream::busy)
    }

    fn find_next_line_end(&self, from: SourceLoc, mut lines: usize) -> SourceLoc {
        let Some(Stream::Lexer(lexer)) = self.0.last() else {
            return SourceLoc::default();
        };
        let result = lexer.find_next_line_end(from, &mut lines);
        if lines == 0 {
            result
        } else {
            SourceLoc::default()
        }
    }
}

struct Expansion {
    streams: StreamStack,
    initiating_location: SourceLoc,
    nested: bool,
    next: Token<'static>,
}

impl Expansion {
    fn new(base: Stream, services: &mut ExpansionServices<'_>) -> Emission<Self> {
        let mut streams = StreamStack(vec![base]);
        let next = streams.read(services)?;
        Ok(Self {
            streams,
            initiating_location: SourceLoc::default(),
            nested: false,
            next,
        })
    }

    fn read_raw(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        let next = self.streams.read(services)?;
        Ok(std::mem::replace(&mut self.next, next))
    }

    fn peek(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        self.maybe_invoke(services)?;
        Ok(self.next.clone())
    }

    fn read(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        self.maybe_invoke(services)?;
        self.read_raw(services)
    }

    fn parse_arg(
        &mut self,
        args: &mut MacroArguments,
        services: &mut ExpansionServices<'_>,
    ) -> Emission<()> {
        let begin = args.tokens.len();
        let mut depth = 0;
        loop {
            self.streams.skip_whitespace(services)?;
            let token = self.streams.peek(services)?;
            let kind = token.kind;
            let end = args.tokens.len();
            args.tokens.push(token);
            match kind {
                TokenType::EndOfFile => break args.ranges.push(begin..end),
                TokenType::RParent | TokenType::Comma if depth == 0 => {
                    break args.ranges.push(begin..end);
                }
                TokenType::RParent => depth -= 1,
                TokenType::LParent => depth += 1,
                _ => {}
            }
            self.streams.read(services)?;
        }
        Ok(())
    }

    fn parse_args(
        &mut self,
        definition: &MacroDefinition,
        services: &mut ExpansionServices<'_>,
    ) -> Emission<MacroArguments> {
        let mut args = MacroArguments::default();
        if (definition.params.len() != 1 || definition.is_variadic())
            && matches!(
                self.streams.peek(services)?.kind,
                TokenType::RParent | TokenType::EndOfFile
            )
        {
            return Ok(args);
        }
        loop {
            self.parse_arg(&mut args, services)?;
            let end = self.streams.peek(services)?;
            match end.kind {
                TokenType::RParent | TokenType::EndOfFile => return Ok(args),
                TokenType::Comma => {
                    self.read_raw(services)?;
                }
                _ => {
                    emit_generated(
                        services.sink,
                        b"errorParsingToMacroInvocationArgument",
                        &[
                            (
                                "argIndex",
                                DiagnosticValue::Integer(definition.params.len() as i64),
                            ),
                            ("macroName", DiagnosticValue::Name(&definition.name)),
                            ("location", DiagnosticValue::Location(end.loc)),
                        ],
                    )?;
                    return Ok(args);
                }
            }
        }
    }

    fn maybe_invoke(&mut self, services: &mut ExpansionServices<'_>) -> Emission<()> {
        while self.next.kind == TokenType::Identifier {
            let Some(definition) = services.macro_definitions.get(self.next.content()).cloned()
            else {
                break;
            };
            let mut busy = self.streams.busy();
            if macro_is_busy(&definition, busy.as_deref()) {
                break;
            }
            let location = self.next.loc;
            let at_line_start = self.next.flags() & AT_START_OF_LINE != 0;
            if !self.nested && self.streams.0.len() == 1 {
                self.initiating_location = location;
            }
            let mut args = MacroArguments::default();
            if definition.flavor == MacroFlavor::FunctionLike {
                self.streams.skip_whitespace(services)?;
                if self.streams.peek(services)?.kind != TokenType::LParent {
                    break;
                }

                let opening = self.streams.read(services)?.loc;
                args = self.parse_args(&definition, services)?;
                let closing = self.streams.peek(services)?;
                if closing.kind == TokenType::RParent {
                    self.streams.read(services)?;
                } else {
                    emit_generated(
                        services.sink,
                        b"expectedTokenInMacroArguments",
                        &[
                            (
                                "expectedToken",
                                DiagnosticValue::Bytes(TokenType::RParent.description().as_bytes()),
                            ),
                            ("location", DiagnosticValue::Location(closing.loc)),
                        ],
                    )?;
                }

                let variadic = definition.is_variadic();
                let expected = definition.params.len() - usize::from(variadic);
                let got = args.ranges.len();
                if got < expected || (!variadic && got != expected) {
                    emit_generated(
                        services.sink,
                        b"wrongNumberOfArgumentsToMacro",
                        &[
                            ("expected", DiagnosticValue::Integer(expected as i64)),
                            ("got", DiagnosticValue::Integer(got as i64)),
                            ("location", DiagnosticValue::Location(opening)),
                        ],
                    )?;
                    break;
                }
                // Function-like invocations inherit the activity of the closing-token stream.
                busy = self.streams.busy();
            }

            let invocation = Invocation::new(
                definition,
                args,
                busy,
                location,
                self.initiating_location,
                at_line_start,
                services,
            )?;
            self.streams.push(Stream::Invocation(invocation));
            self.next = self.streams.read(services)?;
        }
        Ok(())
    }
}

struct Invocation {
    activity: Rc<MacroActivity>,
    arguments: MacroArguments,
    location: SourceLoc,
    initiating_location: SourceLoc,
    at_line_start: bool,
    current: usize,
    streams: StreamStack,
    next: Token<'static>,
}

impl Invocation {
    fn new(
        definition: Rc<MacroDefinition>,
        arguments: MacroArguments,
        previous: Option<Rc<MacroActivity>>,
        location: SourceLoc,
        initiating_location: SourceLoc,
        at_line_start: bool,
        services: &mut ExpansionServices<'_>,
    ) -> Emission<Self> {
        let mut invocation = Self {
            activity: Rc::new(MacroActivity {
                definition,
                previous,
            }),
            arguments,
            location,
            initiating_location,
            at_line_start,
            current: 0,
            streams: StreamStack::default(),
            next: TokenReader::eof_token(),
        };
        invocation.init_op(services)?;
        invocation.next = invocation.read_impl(services)?;
        if let Some(events) = &mut services.invocation_events {
            events.push(MacroInvocationContentAssist {
                name: invocation.activity.definition.name.clone(),
                location,
            });
        }
        Ok(invocation)
    }

    fn read(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        let next = self.read_impl(services)?;
        Ok(std::mem::replace(&mut self.next, next))
    }

    fn mark_first(&mut self, mut token: Token<'static>) -> Token<'static> {
        if self.at_line_start {
            token.add_flags(AT_START_OF_LINE);
            self.at_line_start = false;
        }
        token
    }

    fn read_impl(&mut self, services: &mut ExpansionServices<'_>) -> Emission<Token<'static>> {
        let mut token = self.streams.read(services)?;
        let mut token_op = self.current;
        loop {
            let next_op = self.current + 1;
            if self.streams.peek(services)?.kind != TokenType::EndOfFile
                || next_op == self.activity.definition.ops.len()
            {
                return Ok(self.mark_first(token));
            }

            self.streams.0.clear();
            self.current = next_op;
            if let MacroOp::Paste(location) = self.activity.definition.ops[next_op] {
                let used_left = token_op == next_op - 1;
                let mut pasted = Vec::new();
                if used_left && token.kind != TokenType::EndOfFile {
                    pasted.extend_from_slice(token.content());
                }
                self.current += 1;
                self.init_op(services)?;
                let right = self.streams.read(services)?;
                if right.kind != TokenType::EndOfFile {
                    pasted.extend_from_slice(right.content());
                }
                let file = services
                    .source_manager
                    .create_source_file_with_string(PathInfo::token_paste(), &pasted);
                let view = services
                    .source_manager
                    .create_source_view(file, None, location);
                let lexed = lex_semantic_view(&view, services.names, services.sink)?;
                if lexed.len() > 2 {
                    emit_generated(
                        services.sink,
                        b"invalidTokenPasteResult",
                        &[
                            ("token", DiagnosticValue::Bytes(&pasted)),
                            ("location", DiagnosticValue::Location(location)),
                        ],
                    )?;
                }
                self.streams.push(Stream::Replay(Replay::new(lexed)));
                if used_left || token.kind == TokenType::EndOfFile {
                    token = self.streams.read(services)?;
                    token_op = self.current;
                }
            } else {
                self.init_op(services)?;
                if token.kind == TokenType::EndOfFile {
                    token = self.streams.read(services)?;
                    token_op = self.current;
                }
            }
        }
    }

    fn init_op(&mut self, services: &mut ExpansionServices<'_>) -> Emission<()> {
        let definition = &self.activity.definition;
        let stream = match &definition.ops[self.current] {
            MacroOp::RawSpan(range) => {
                Stream::Replay(Replay::new(definition.tokens[range.clone()].to_vec()))
            }
            MacroOp::Parameter {
                parameter,
                expanded,
            } => {
                let stream = Stream::Replay(self.arguments.replay(*parameter, definition));
                if *expanded {
                    let mut expansion = Expansion::new(stream, services)?;
                    expansion.nested = true;
                    expansion.initiating_location = self.initiating_location;
                    Stream::Expansion(expansion)
                } else {
                    stream
                }
            }
            MacroOp::Stringize {
                parameter,
                location,
            } => {
                let argument = self.arguments.replay(*parameter, definition);
                let mut content = vec![b'"'];
                for (index, token) in argument.remaining().enumerate() {
                    if index > 0 && token.flags() & AFTER_WHITESPACE != 0 {
                        content.push(b' ');
                    }
                    append_cpp_escaped(token.content(), &mut content);
                }
                content.push(b'"');
                Self::single(TokenType::StringLiteral, *location, content)
            }
            op @ (MacroOp::BuiltinLine | MacroOp::BuiltinFile) => {
                let initiating = self.initiating_location;
                if initiating.is_valid() {
                    let source = services
                        .source_manager
                        .humane_loc(initiating, SourceLocType::Nominal);
                    if matches!(op, MacroOp::BuiltinLine) {
                        Self::single(
                            TokenType::IntegerLiteral,
                            self.location,
                            source.line.to_string().into_bytes(),
                        )
                    } else {
                        let mut path = Vec::new();
                        append_cpp_quoted(&source.path.found_path, &mut path);
                        Self::single(TokenType::StringLiteral, self.location, path)
                    }
                } else {
                    Stream::Replay(Replay::new(Vec::new()))
                }
            }
            MacroOp::Paste(_) => unreachable!("a paste joins two macro operations"),
        };
        self.streams.push(stream);
        Ok(())
    }

    fn single(kind: TokenType, location: SourceLoc, text: Vec<u8>) -> Stream {
        Stream::Replay(Replay::new(vec![
            Token::new(kind, text, location, 0),
            Token::new(
                TokenType::EndOfFile,
                &[][..],
                location,
                AFTER_WHITESPACE | AT_START_OF_LINE,
            ),
        ]))
    }
}

fn lex_semantic_view(
    view: &SourceViewRef,
    pool: &mut NamePool,
    sink: &mut DiagnosticSink,
) -> Emission<Vec<Token<'static>>> {
    let (start, content) = {
        let view = view.read().unwrap();
        (view.range().begin, view.content().unwrap_or_default())
    };
    let mut lexer = Lexer::new(&content, start, Some(pool));
    let tokens = lexer.lex_all_semantic_tokens();
    for diagnostic in lexer.diagnostics() {
        diagnostic.emit(sink)?;
    }
    Ok(tokens
        .into_vec()
        .into_iter()
        .map(Token::into_owned)
        .collect())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ConditionalState {
    Before,
    During,
    After,
}

struct Conditional {
    opening: Token<'static>,
    otherwise: Option<Token<'static>>,
    state: ConditionalState,
}

struct InputFile {
    view: SourceViewRef,
    stream: Expansion,
    conditionals: Vec<Conditional>,
}

impl InputFile {
    fn skipping(&self) -> bool {
        self.conditionals
            .last()
            .is_some_and(|conditional| conditional.state != ConditionalState::During)
    }

    fn lexer_mut(&mut self) -> &mut LexerStream {
        let Stream::Lexer(lexer) = &mut self.stream.streams.0[0] else {
            unreachable!("an input file starts with a lexer stream");
        };
        lexer
    }

    fn update_lexer_suppression(&mut self) {
        self.lexer_mut().suppress_diagnostics = self.skipping();
    }
}

pub struct MacroParameterContentAssist {
    pub name: Name,
    pub variadic: bool,
}

pub struct MacroDefinitionContentAssist {
    pub name: Name,
    pub location: SourceLoc,
    pub parameters: Vec<MacroParameterContentAssist>,
    pub tokens: Vec<Token<'static>>,
}

pub struct MacroInvocationContentAssist {
    pub name: Name,
    pub location: SourceLoc,
}

pub struct FileIncludeContentAssist {
    pub location: SourceLoc,
    pub length: i32,
    pub path: Vec<u8>,
}

#[derive(Default)]
pub struct PreprocessorContentAssistInfo {
    pub macro_definitions: Vec<MacroDefinitionContentAssist>,
    pub macro_invocations: Vec<MacroInvocationContentAssist>,
    pub file_includes: Vec<FileIncludeContentAssist>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourceLanguageDirective {
    pub language: i32,
    pub location: SourceLoc,
    pub slang_language_version: i32,
}

pub trait PreprocessorHandler {
    fn handle_end_of_translation_unit(
        &mut self,
        _preprocessor: &mut Preprocessor<'_>,
    ) -> Emission<()> {
        Ok(())
    }

    fn handle_file_dependency(&mut self, _file: &SourceFileRef) {}
}

pub struct PreprocessorDesc<'a> {
    pub sink: &'a mut DiagnosticSink,
    pub names: &'a mut NamePool,
    pub file_system: &'a dyn IncludeFileSystem,
    pub source_manager: &'a SourceManager,
    pub include_system: Option<&'a IncludeSystem<'a>>,
    pub defines: &'a [(Vec<u8>, Vec<u8>)],
    pub handler: Option<&'a mut dyn PreprocessorHandler>,
    pub content_assist: Option<&'a mut PreprocessorContentAssistInfo>,
}

pub struct Preprocessor<'a> {
    sink: &'a mut DiagnosticSink,
    names: &'a mut NamePool,
    file_system: &'a dyn IncludeFileSystem,
    source_manager: &'a SourceManager,
    include_system: Option<&'a IncludeSystem<'a>>,
    handler: Option<&'a mut dyn PreprocessorHandler>,
    content_assist: Option<&'a mut PreprocessorContentAssistInfo>,
    warnings: Option<Rc<WarningStateTracker>>,
    inputs: Vec<InputFile>,
    macros: HashMap<Vec<u8>, Rc<MacroDefinition>>,
    included_files: HashSet<Vec<u8>>,
    pragma_once: HashSet<Vec<u8>>,
    absolute_location: u32,
    eof: Token<'static>,
    language: SourceLanguageDirective,
}

impl<'a> Preprocessor<'a> {
    fn new(desc: PreprocessorDesc<'a>) -> Emission<Self> {
        let warnings = desc
            .sink
            .warning_state_tracker()
            .cloned()
            .and_then(|tracker| {
                let tracker: Rc<dyn Any> = tracker;
                tracker.downcast::<WarningStateTracker>().ok()
            });
        let absolute_location = warnings.as_ref().map_or(0, |tracker| {
            tracker.persisted_absolute_source_loc_counter.get()
        });
        let mut preprocessor = Self {
            sink: desc.sink,
            names: desc.names,
            file_system: desc.file_system,
            source_manager: desc.source_manager,
            include_system: desc.include_system,
            handler: desc.handler,
            content_assist: desc.content_assist,
            warnings,
            inputs: Vec::new(),
            macros: HashMap::new(),
            included_files: HashSet::new(),
            pragma_once: HashSet::new(),
            absolute_location,
            eof: Token::new(
                TokenType::EndOfFile,
                &[][..],
                SourceLoc::default(),
                AT_START_OF_LINE,
            ),
            language: SourceLanguageDirective::default(),
        };
        for (spelling, op) in [
            (b"__FILE__".as_slice(), MacroOp::BuiltinFile),
            (b"__LINE__".as_slice(), MacroOp::BuiltinLine),
        ] {
            preprocessor.macros.insert(
                spelling.to_vec(),
                Rc::new(MacroDefinition {
                    flavor: MacroFlavor::BuiltinObjectLike,
                    name: preprocessor.names.intern(spelling),
                    loc: SourceLoc::default(),
                    tokens: Vec::new(),
                    ops: vec![op],
                    params: Vec::new(),
                }),
            );
        }
        for (key, value) in desc.defines {
            preprocessor.define_command_line(key, value)?;
        }
        Ok(preprocessor)
    }

    fn use_expansion<T>(
        &mut self,
        f: impl FnOnce(Option<&mut InputFile>, &mut ExpansionServices<'_>) -> Emission<T>,
    ) -> Emission<T> {
        let primary = self.inputs.len() <= 1;
        let mut services = ExpansionServices {
            macro_definitions: &self.macros,
            source_manager: self.source_manager,
            names: self.names,
            sink: self.sink,
            invocation_events: self
                .content_assist
                .as_deref_mut()
                .filter(|_| primary)
                .map(|info| &mut info.macro_invocations),
        };
        f(self.inputs.last_mut(), &mut services)
    }

    fn input(&self) -> &InputFile {
        self.inputs.last().expect("an active input file")
    }

    fn input_mut(&mut self) -> &mut InputFile {
        self.inputs.last_mut().expect("an active input file")
    }

    fn push_input(
        &mut self,
        view: SourceViewRef,
        location: SourceLoc,
        identity: Vec<u8>,
    ) -> Emission<()> {
        let stream = self.use_expansion(|_, services| {
            let lexer = LexerStream::new(&view, services)?;
            Expansion::new(Stream::Lexer(lexer), services)
        })?;
        if let Some(input) = self.inputs.last() {
            let begin = input.view.read().unwrap().last_absolute_segment().begin;
            self.add_absolute_range(begin, location);
        }
        view.write()
            .unwrap()
            .set_absolute_location_base(self.absolute_location);
        self.inputs.push(InputFile {
            view,
            stream,
            conditionals: Vec::new(),
        });
        self.included_files.insert(identity);
        Ok(())
    }

    fn add_absolute_range(&mut self, begin: SourceLoc, end: SourceLoc) {
        let size = (SourceRange { begin, end }).size();
        self.absolute_location = self
            .absolute_location
            .checked_add(size)
            .expect("the absolute source location axis cannot wrap");
    }

    fn pop_input(&mut self) -> Emission<()> {
        let input = self.inputs.pop().expect("an active input file");
        let eof = input.stream.next;
        debug_assert_eq!(eof.kind, TokenType::EndOfFile);
        for conditional in input.conditionals.iter().rev() {
            emit_generated(
                self.sink,
                b"endOfFileInPreprocessorConditional",
                &[
                    (
                        "directive",
                        DiagnosticValue::Bytes(conditional.opening.content()),
                    ),
                    ("location", DiagnosticValue::Location(eof.loc)),
                    (
                        "directiveLoc",
                        DiagnosticValue::Location(conditional.opening.loc),
                    ),
                ],
            )?;
        }
        {
            let view = input.view.read().unwrap();
            self.add_absolute_range(view.last_absolute_segment().begin, view.range().end);
            self.included_files
                .remove(view.file().read().unwrap().path().most_unique_identity());
        }
        if self.inputs.is_empty() {
            self.eof = eof;
        } else {
            let raw = self.input().stream.next.loc;
            let expanded = self.peek(DirectiveInput::Expanded)?.loc;
            let mut view = self.input().view.write().unwrap();
            // Empty expansions can move the next token forward in the parent.
            // Macro bodies can instead yield locations outside this parent segment.
            let resume = if view.range().contains(expanded)
                && view.last_absolute_segment().begin < expanded
            {
                expanded
            } else {
                raw
            };
            view.add_absolute_segment(resume, self.absolute_location);
        }
        Ok(())
    }

    fn read_token(&mut self) -> Emission<Token<'static>> {
        while let Some(input) = self.inputs.last() {
            let token = &input.stream.next;
            if token.kind == TokenType::EndOfFile {
                self.pop_input()?;
            } else if token.kind == TokenType::Pound && token.flags() & AT_START_OF_LINE != 0 {
                self.read(DirectiveInput::Raw)?;
                self.handle_directive()?;
            } else if input.skipping() {
                self.read(DirectiveInput::Raw)?;
            } else {
                let token = self.peek(DirectiveInput::Expanded)?;
                if token.kind == TokenType::EndOfFile {
                    self.pop_input()?;
                } else {
                    self.read(DirectiveInput::Expanded)?;
                    return Ok(token);
                }
            }
        }
        Ok(self.eof.clone())
    }

    fn read_all_tokens(&mut self) -> Emission<TokenList<'static>> {
        let mut result = Vec::new();
        loop {
            let token = self.read_token()?;
            match token.kind {
                TokenType::EndOfFile => {
                    result.push(token);
                    return Ok(TokenList::new(result));
                }
                TokenType::WhiteSpace
                | TokenType::NewLine
                | TokenType::LineComment
                | TokenType::BlockComment
                | TokenType::Invalid => {}
                _ => result.push(token),
            }
        }
    }

    fn finish_warnings(&mut self) -> Emission<()> {
        if let Some(tracker) = &self.warnings {
            for &location in tracker.stack.borrow().iter() {
                emit_generated(
                    self.sink,
                    b"pragmaWarningPushNotPopped",
                    &[("location", DiagnosticValue::Location(location))],
                )?;
            }
            *tracker.stack.borrow_mut() = Vec::new();
            assert!(self.absolute_location >= tracker.persisted_absolute_source_loc_counter.get());
            tracker
                .persisted_absolute_source_loc_counter
                .set(self.absolute_location);
        }
        Ok(())
    }

    fn define_command_line(&mut self, key: &[u8], value: &[u8]) -> Emission<()> {
        let manager = self.source_manager;
        let key_file = manager.create_source_file_with_string(PathInfo::command_line(), key);
        let value_file = manager.create_source_file_with_string(PathInfo::command_line(), value);
        let key_view = manager.create_source_view(key_file, None, SourceLoc::default());
        let value_view = manager.create_source_view(value_file, None, SourceLoc::default());
        let loc = key_view.read().unwrap().range().begin;
        let mut definition = MacroDefinition {
            flavor: MacroFlavor::ObjectLike,
            name: self.names.intern(key),
            loc,
            tokens: lex_semantic_view(&value_view, self.names, self.sink)?,
            ops: Vec::new(),
            params: Vec::new(),
        };
        definition.parse_ops(self.sink)?;
        self.insert_macro(definition);
        Ok(())
    }

    fn insert_macro(&mut self, definition: MacroDefinition) {
        if let Some(info) = &mut self.content_assist {
            info.macro_definitions.push(MacroDefinitionContentAssist {
                name: definition.name.clone(),
                location: definition.loc,
                parameters: definition
                    .params
                    .iter()
                    .map(|param| MacroParameterContentAssist {
                        name: param.name.clone(),
                        variadic: param.variadic,
                    })
                    .collect(),
                tokens: definition.tokens.clone(),
            });
        }
        self.macros
            .insert(definition.name.text().to_vec(), Rc::new(definition));
    }

    pub fn find_macro_value(&mut self, spelling: &[u8]) -> Emission<Option<(Vec<u8>, SourceLoc)>> {
        let Some(definition) = self.macros.get(c_string_prefix(spelling)).cloned() else {
            return Ok(None);
        };
        if definition.flavor != MacroFlavor::ObjectLike {
            return Ok(None);
        }
        let location = definition.loc;
        self.use_expansion(|_, services| {
            let mut invocation = Invocation::new(
                definition,
                MacroArguments::default(),
                None,
                SourceLoc::default(),
                SourceLoc::default(),
                false,
                services,
            )?;
            let mut value = Vec::new();
            for index in 0.. {
                let token = invocation.read(services)?;
                if token.kind == TokenType::EndOfFile {
                    break;
                }
                if index != 0 && token.flags() & AFTER_WHITESPACE != 0 {
                    value.push(b' ');
                }
                value.extend_from_slice(token.content());
            }
            Ok(Some((value, location)))
        })
    }
}

impl DirectiveTokens for Preprocessor<'_> {
    fn peek(&mut self, input: DirectiveInput) -> Emission<Token<'static>> {
        match input {
            DirectiveInput::Raw => Ok(self.input().stream.next.clone()),
            DirectiveInput::Expanded => self.use_expansion(|file, services| {
                file.expect("an active input file").stream.peek(services)
            }),
        }
    }

    fn read(&mut self, input: DirectiveInput) -> Emission<Token<'static>> {
        self.use_expansion(|file, services| {
            let stream = &mut file.expect("an active input file").stream;
            match input {
                DirectiveInput::Raw => stream.read_raw(services),
                DirectiveInput::Expanded => stream.read(services),
            }
        })
    }

    fn macro_is_defined(&self, spelling: &[u8]) -> bool {
        self.macros.contains_key(spelling)
    }

    fn sink(&mut self) -> &mut DiagnosticSink {
        self.sink
    }
}

/// Preprocess one source segment with the given compiler services.
pub fn preprocess_source(
    file: SourceFileRef,
    desc: PreprocessorDesc<'_>,
    language_directive: &mut SourceLanguageDirective,
    language_version: &mut i32,
) -> Emission<TokenList<'static>> {
    let mut preprocessor = Preprocessor::new(desc)?;
    let identity = file.read().unwrap().path().most_unique_identity().to_vec();
    let view = preprocessor
        .source_manager
        .create_source_view(file, None, SourceLoc::default());
    let start = view.read().unwrap().range().begin;
    preprocessor.push_input(view, start, identity)?;
    let tokens = preprocessor.read_all_tokens()?;
    if let Some(handler) = preprocessor.handler.take() {
        handler.handle_end_of_translation_unit(&mut preprocessor)?;
    }
    preprocessor.finish_warnings()?;
    *language_directive = preprocessor.language;
    if preprocessor.language.slang_language_version != 0 {
        *language_version = preprocessor.language.slang_language_version;
    }
    Ok(tokens)
}

/// Apply the translation unit's default warning tracker on the first source segment.
pub fn preprocess_translation_unit_source(
    file: SourceFileRef,
    desc: PreprocessorDesc<'_>,
    language_directive: &mut SourceLanguageDirective,
    language_version: &mut i32,
) -> Emission<TokenList<'static>> {
    if desc.sink.warning_state_tracker().is_none() {
        desc.sink
            .set_warning_state_tracker(Some(Rc::new(WarningStateTracker::new(Some(
                desc.source_manager.clone(),
            )))));
    }
    preprocess_source(file, desc, language_directive, language_version)
}

impl Preprocessor<'_> {
    fn handle_directive(&mut self) -> Emission<()> {
        let directive = self.peek(DirectiveInput::Raw)?;
        if matches!(directive.kind, TokenType::EndOfFile | TokenType::NewLine) {
            return Ok(());
        }
        let mut context = DirectiveContext {
            source: self,
            directive,
            parse_error: false,
            checked_end: false,
        };
        if context.directive.kind != TokenType::Identifier {
            context.diagnose_here(b"expectedPreprocessorDirectiveName", &[])?;
            return context.skip_to_end();
        }
        let conditional = matches!(
            context.directive.content(),
            b"if" | b"ifdef" | b"ifndef" | b"else" | b"elif" | b"endif"
        );
        if context.source.input().skipping() && !conditional {
            return context.skip_to_end();
        }
        if !matches!(
            context.directive.content(),
            b"include" | b"warning" | b"error"
        ) {
            context.advance(DirectiveInput::Raw)?;
        }
        match context.directive.content() {
            b"if" => context.handle_if()?,
            b"ifdef" => context.handle_ifdef(false)?,
            b"ifndef" => context.handle_ifdef(true)?,
            b"else" => context.handle_else()?,
            b"elif" => context.handle_elif()?,
            b"endif" => context.handle_endif()?,
            b"include" => context.handle_include()?,
            b"define" => context.handle_define()?,
            b"undef" => context.handle_undef()?,
            b"warning" => context.handle_message(b"userDefinedWarning")?,
            b"error" => context.handle_message(b"userDefinedError")?,
            b"line" => context.handle_line()?,
            b"pragma" => context.handle_pragma()?,
            b"lang" | b"language" => context.handle_language()?,
            b"version" => context.handle_version()?,
            b"extension" => context.skip_to_end()?,
            _ => {
                let directive = context.directive.clone();
                context.diagnose_here(
                    b"unknownPreprocessorDirective",
                    &[("directive", DiagnosticValue::Bytes(directive.content()))],
                )?;
                context.skip_to_end()?;
            }
        }
        context.expect_end()
    }
}

impl DirectiveContext<'_, Preprocessor<'_>> {
    fn diagnose_here(&mut self, name: &[u8], args: &[(&str, DiagnosticValue<'_>)]) -> Emission<()> {
        let mut values = args.to_vec();
        values.push(("location", DiagnosticValue::Location(self.directive.loc)));
        emit_generated(self.source.sink, name, &values)?;
        Ok(())
    }

    fn expect_end(&mut self) -> Emission<()> {
        if self.checked_end {
            return Ok(());
        }
        self.checked_end = true;
        if !self.at_end_of_line()? {
            if !self.parse_error {
                let location = self.location()?;
                emit_generated(
                    self.source.sink,
                    b"unexpectedTokensAfterDirective",
                    &[
                        (
                            "directive",
                            DiagnosticValue::Bytes(self.directive.content()),
                        ),
                        ("location", DiagnosticValue::Location(location)),
                    ],
                )?;
            }
            self.skip_to_end()?;
        }
        self.advance(DirectiveInput::Raw)?;
        Ok(())
    }

    fn begin_conditional(&mut self, enabled: bool) {
        let input = self.source.input_mut();
        let state = if input.skipping() {
            ConditionalState::After
        } else if enabled {
            ConditionalState::During
        } else {
            ConditionalState::Before
        };
        input.conditionals.push(Conditional {
            opening: self.directive.clone(),
            otherwise: None,
            state,
        });
        input.update_lexer_suppression();
    }

    fn handle_if(&mut self) -> Emission<()> {
        let enabled = if self.source.input().skipping() {
            self.skip_to_end()?;
            false
        } else {
            self.parse_expression()? != 0
        };
        self.begin_conditional(enabled);
        Ok(())
    }

    fn handle_ifdef(&mut self, negate: bool) -> Emission<()> {
        if let Some(name) = self.expect(
            DirectiveInput::Raw,
            TokenType::Identifier,
            DirectiveExpectation::Directive,
        )? {
            self.begin_conditional(self.source.macro_is_defined(name.content()) != negate);
        }
        Ok(())
    }

    fn diagnose_unmatched_conditional(&mut self) -> Emission<()> {
        emit_generated(
            self.source.sink,
            b"directiveWithoutIf",
            &[
                (
                    "directive",
                    DiagnosticValue::Bytes(self.directive.content()),
                ),
                ("location", DiagnosticValue::Location(self.directive.loc)),
            ],
        )?;
        Ok(())
    }

    fn branch_state(&mut self) -> Emission<Option<ConditionalState>> {
        let Some(conditional) = self.source.input().conditionals.last() else {
            self.diagnose_unmatched_conditional()?;
            return Ok(None);
        };
        if let Some(otherwise) = &conditional.otherwise {
            let otherwise = otherwise.clone();
            emit_generated(
                self.source.sink,
                b"directiveAfterElse",
                &[
                    (
                        "directive",
                        DiagnosticValue::Bytes(self.directive.content()),
                    ),
                    ("elseDirective", DiagnosticValue::Bytes(otherwise.content())),
                    ("location", DiagnosticValue::Location(self.directive.loc)),
                    ("elseLoc", DiagnosticValue::Location(otherwise.loc)),
                ],
            )?;
            return Ok(None);
        }
        Ok(Some(conditional.state))
    }

    fn handle_else(&mut self) -> Emission<()> {
        let Some(state) = self.branch_state()? else {
            return Ok(());
        };
        let input = self.source.input_mut();
        let conditional = input.conditionals.last_mut().expect("an open conditional");
        conditional.otherwise = Some(self.directive.clone());
        conditional.state = match state {
            ConditionalState::Before => ConditionalState::During,
            ConditionalState::During | ConditionalState::After => ConditionalState::After,
        };
        input.update_lexer_suppression();
        Ok(())
    }

    fn handle_elif(&mut self) -> Emission<()> {
        if self.at_end_of_line()? {
            emit_generated(
                self.source.sink,
                b"directiveExpectsExpression",
                &[
                    (
                        "directive",
                        DiagnosticValue::Bytes(self.directive.content()),
                    ),
                    ("location", DiagnosticValue::Location(self.directive.loc)),
                ],
            )?;
            return self.handle_else();
        }
        let Some(state) = self.branch_state()? else {
            return Ok(());
        };
        let next_state = if state == ConditionalState::Before {
            if self.parse_expression()? != 0 {
                ConditionalState::During
            } else {
                state
            }
        } else {
            self.skip_to_end()?;
            ConditionalState::After
        };
        let input = self.source.input_mut();
        input
            .conditionals
            .last_mut()
            .expect("an open conditional")
            .state = next_state;
        input.update_lexer_suppression();
        Ok(())
    }

    fn handle_endif(&mut self) -> Emission<()> {
        let input = self.source.input_mut();
        if input.conditionals.pop().is_some() {
            input.update_lexer_suppression();
            Ok(())
        } else {
            self.diagnose_unmatched_conditional()
        }
    }

    fn include_failure(&mut self, path: &[u8], location: SourceLoc) -> Emission<()> {
        emit_generated(
            self.source.sink,
            b"includeFailed",
            &[
                ("path", DiagnosticValue::Bytes(path)),
                ("location", DiagnosticValue::Location(location)),
            ],
        )?;
        Ok(())
    }

    fn handle_include(&mut self) -> Emission<()> {
        self.advance(DirectiveInput::Raw)?;
        let (path, path_token, mode) =
            if self.source.peek(DirectiveInput::Raw)?.kind == TokenType::OpLess {
                let path_token = self
                    .expect(
                        DirectiveInput::Expanded,
                        TokenType::OpLess,
                        DirectiveExpectation::Directive,
                    )?
                    .unwrap_or_default();
                let mut path = Vec::new();
                while !matches!(
                    self.source.peek(DirectiveInput::Raw)?.kind,
                    TokenType::OpGreater | TokenType::EndOfFile
                ) {
                    path.extend_from_slice(self.advance(DirectiveInput::Raw)?.content());
                }
                if self
                    .expect(
                        DirectiveInput::Expanded,
                        TokenType::OpGreater,
                        DirectiveExpectation::Directive,
                    )?
                    .is_none()
                {
                    return Ok(());
                }
                (path, path_token, IncludeMode::System)
            } else {
                let token = self
                    .expect(
                        DirectiveInput::Expanded,
                        TokenType::StringLiteral,
                        DirectiveExpectation::Directive,
                    )?
                    .unwrap_or_default();
                (
                    file_name_token_value(&token).to_vec(),
                    token,
                    IncludeMode::Quote,
                )
            };

        let manager = self.source.source_manager;
        let location = self.directive.loc;
        let from = manager.path_info(location, SourceLocType::Actual);
        let Some(include_system) = self.source.include_system else {
            self.include_failure(&path, path_token.loc)?;
            emit_generated(
                self.source.sink,
                b"noIncludeHandlerSpecified",
                &[("location", DiagnosticValue::Location(path_token.loc))],
            )?;
            return Ok(());
        };

        let mut found = PathInfo::default();
        if include_system.find_file(&path, &from.found_path, &mut found, mode) < 0 {
            return self.include_failure(&path, path_token.loc);
        }
        if !found.has_unique_identity() {
            emit_generated(
                self.source.sink,
                b"noUniqueIdentity",
                &[
                    ("path", DiagnosticValue::Bytes(&path)),
                    ("location", DiagnosticValue::Location(path_token.loc)),
                ],
            )?;
            return Ok(());
        }

        if self.source.inputs.len() == 1
            && let Some(info) = &mut self.source.content_assist
        {
            info.file_includes.push(FileIncludeContentAssist {
                location: path_token.loc,
                length: path_token.content().len() as i32,
                path: found.found_path.clone(),
            });
        }
        self.expect_end()?;
        if self.source.pragma_once.contains(&found.unique_identity) {
            return Ok(());
        }
        let file = if let Some(file) = manager.find_source_file_recursively(&found.unique_identity)
        {
            file
        } else {
            let mut blob = None;
            if self
                .source
                .file_system
                .load_file(c_string_prefix(&found.found_path), &mut blob)
                < 0
            {
                return self.include_failure(&path, path_token.loc);
            }
            let blob = blob.expect("a successful include file load supplies a blob");
            manager.cache_source_file_with_blob(&found, blob).0
        };
        let identity = file.read().unwrap().path().most_unique_identity().to_vec();
        if self.source.included_files.contains(&identity) {
            emit_generated(
                self.source.sink,
                b"cyclicInclude",
                &[
                    ("path", DiagnosticValue::Bytes(path_token.content())),
                    ("location", DiagnosticValue::Location(path_token.loc)),
                ],
            )?;
            return Ok(());
        }
        if let Some(handler) = &mut self.source.handler {
            handler.handle_file_dependency(&file);
        }
        let view = manager.create_source_view(file, Some(&found), location);
        self.source.push_input(view, location, identity)
    }

    fn parse_macro_parameters(&mut self) -> Emission<Vec<MacroParam>> {
        self.advance(DirectiveInput::Raw)?;
        let mut parameters = Vec::new();
        let mut seen = HashSet::new();
        if self.source.peek(DirectiveInput::Raw)?.kind != TokenType::RParent {
            loop {
                let explicit = if self.source.peek(DirectiveInput::Raw)?.kind == TokenType::Ellipsis
                {
                    None
                } else {
                    let name = self.expect(
                        DirectiveInput::Raw,
                        TokenType::Identifier,
                        DirectiveExpectation::MacroParameters,
                    )?;
                    if name.is_none() {
                        break;
                    }
                    name
                };
                let ellipsis = if self.source.peek(DirectiveInput::Raw)?.kind == TokenType::Ellipsis
                {
                    Some(self.advance(DirectiveInput::Raw)?)
                } else {
                    None
                };
                let variadic = ellipsis.is_some();
                let (name, location) = if let Some(token) = explicit {
                    (
                        token.name().expect("an interned parameter name").clone(),
                        token.loc,
                    )
                } else {
                    (
                        self.source.names.intern(b"__VA_ARGS__"),
                        ellipsis.expect("an unnamed parameter is variadic").loc,
                    )
                };
                if !seen.insert(name.text().to_vec()) {
                    emit_generated(
                        self.source.sink,
                        b"duplicateMacroParameterName",
                        &[
                            ("name", DiagnosticValue::Bytes(name.text())),
                            ("location", DiagnosticValue::Location(location)),
                        ],
                    )?;
                }
                parameters.push(MacroParam {
                    name,
                    location,
                    variadic,
                });
                if self.source.peek(DirectiveInput::Raw)?.kind == TokenType::RParent {
                    break;
                }
                self.expect(
                    DirectiveInput::Raw,
                    TokenType::Comma,
                    DirectiveExpectation::MacroParameters,
                )?;
            }
        }
        self.expect(
            DirectiveInput::Raw,
            TokenType::RParent,
            DirectiveExpectation::MacroParameters,
        )?;
        if let Some((_, earlier)) = parameters.split_last_mut() {
            for parameter in earlier.iter_mut().filter(|parameter| parameter.variadic) {
                emit_generated(
                    self.source.sink,
                    b"variadicMacroParameterMustBeLast",
                    &[("location", DiagnosticValue::Location(parameter.location))],
                )?;
                parameter.variadic = false;
            }
        }
        Ok(parameters)
    }

    fn handle_define(&mut self) -> Emission<()> {
        let Some(name_token) = self.expect(
            DirectiveInput::Raw,
            TokenType::Identifier,
            DirectiveExpectation::Directive,
        )?
        else {
            return Ok(());
        };
        let name = name_token.name().expect("an interned macro name");
        if let Some(old) = self.source.macros.get(name.text()) {
            let location = DiagnosticValue::Location(name_token.loc);
            if old.flavor == MacroFlavor::BuiltinObjectLike {
                emit_generated(
                    self.source.sink,
                    b"builtinMacroRedefinition",
                    &[
                        ("name", DiagnosticValue::Bytes(name.text())),
                        ("location", location),
                    ],
                )?;
            } else {
                emit_generated(
                    self.source.sink,
                    b"macroRedefinition",
                    &[
                        ("name", DiagnosticValue::Name(name)),
                        ("location", location),
                        ("originalLocation", DiagnosticValue::Location(old.loc)),
                    ],
                )?;
            }
        }
        let next = self.source.peek(DirectiveInput::Raw)?;
        let function = next.kind == TokenType::LParent && next.flags() & AFTER_WHITESPACE == 0;
        let (flavor, params) = if function {
            (MacroFlavor::FunctionLike, self.parse_macro_parameters()?)
        } else {
            (MacroFlavor::ObjectLike, Vec::new())
        };
        let mut tokens = Vec::new();
        while !self.at_end_of_line()? {
            tokens.push(self.advance(DirectiveInput::Raw)?);
        }
        let mut eof = self.source.peek(DirectiveInput::Raw)?;
        eof.kind = TokenType::EndOfFile;
        tokens.push(eof);
        let mut definition = MacroDefinition {
            flavor,
            name: name.clone(),
            loc: name_token.loc,
            tokens,
            ops: Vec::new(),
            params,
        };
        definition.parse_ops(self.source.sink)?;
        self.source.insert_macro(definition);
        Ok(())
    }

    fn handle_undef(&mut self) -> Emission<()> {
        let Some(name) = self.expect(
            DirectiveInput::Raw,
            TokenType::Identifier,
            DirectiveExpectation::Directive,
        )?
        else {
            return Ok(());
        };
        if self.source.macros.remove(name.content()).is_none() {
            emit_generated(
                self.source.sink,
                b"macroNotDefined",
                &[
                    ("name", DiagnosticValue::Bytes(name.content())),
                    ("location", DiagnosticValue::Location(name.loc)),
                ],
            )?;
        }
        Ok(())
    }

    fn handle_message(&mut self, diagnostic: &[u8]) -> Emission<()> {
        self.source.input_mut().lexer_mut().suppress_diagnostics = true;
        self.advance(DirectiveInput::Raw)?;
        let mut message = Vec::new();
        while !self.at_end_of_line()? {
            let token = self.advance(DirectiveInput::Raw)?;
            if token.flags() & AFTER_WHITESPACE != 0 && !message.is_empty() {
                message.push(b' ');
            }
            message.extend_from_slice(token.content());
        }
        self.source.input_mut().lexer_mut().suppress_diagnostics = false;
        self.diagnose_here(diagnostic, &[("message", DiagnosticValue::Bytes(&message))])
    }

    fn handle_line(&mut self) -> Emission<()> {
        let location = self.directive.loc;
        let view = Arc::clone(&self.source.input().view);
        let token = self.source.peek(DirectiveInput::Expanded)?;
        let line = match token.kind {
            TokenType::IntegerLiteral => {
                directive_integer(self.advance(DirectiveInput::Expanded)?.content())
            }
            TokenType::EndOfFile | TokenType::NewLine => {
                view.write().unwrap().add_default_line_directive(location);
                return Ok(());
            }
            TokenType::Identifier if token.content() == b"default" => {
                self.advance(DirectiveInput::Expanded)?;
                view.write().unwrap().add_default_line_directive(location);
                return Ok(());
            }
            _ => {
                let next = self.location()?;
                emit_generated(
                    self.source.sink,
                    b"expected2TokensInPreprocessorDirective",
                    &[
                        (
                            "token1",
                            DiagnosticValue::Bytes(
                                TokenType::IntegerLiteral.description().as_bytes(),
                            ),
                        ),
                        ("token2", DiagnosticValue::Bytes(b"default")),
                        (
                            "directive",
                            DiagnosticValue::Bytes(self.directive.content()),
                        ),
                        ("location", DiagnosticValue::Location(next)),
                    ],
                )?;
                self.parse_error = true;
                return Ok(());
            }
        };
        let path = match self.source.peek(DirectiveInput::Expanded)?.kind {
            TokenType::EndOfFile | TokenType::NewLine => {
                self.source
                    .source_manager
                    .path_info(location, SourceLocType::Nominal)
                    .found_path
            }
            TokenType::StringLiteral => {
                let token = self.advance(DirectiveInput::Expanded)?;
                let mut diagnostics = Vec::new();
                let value = string_literal_value(&token, &mut diagnostics);
                for diagnostic in diagnostics {
                    diagnostic.emit(self.source.sink)?;
                }
                value
            }
            TokenType::IntegerLiteral => self.advance(DirectiveInput::Expanded)?.content().to_vec(),
            _ => {
                self.expect(
                    DirectiveInput::Expanded,
                    TokenType::StringLiteral,
                    DirectiveExpectation::Directive,
                )?;
                return Ok(());
            }
        };
        view.write()
            .unwrap()
            .add_line_directive(location, &path, line);
        Ok(())
    }
}

impl DirectiveContext<'_, Preprocessor<'_>> {
    fn handle_pragma(&mut self) -> Emission<()> {
        let subdirective = self.source.peek(DirectiveInput::Raw)?;
        if subdirective.kind != TokenType::Identifier {
            self.diagnose_here(b"expectedPragmaDirectiveName", &[])?;
            return self.skip_to_end();
        }
        self.advance(DirectiveInput::Raw)?;
        match subdirective.content() {
            b"once" => {
                let from = self
                    .source
                    .source_manager
                    .path_info(self.directive.loc, SourceLocType::Actual);
                if from.has_unique_identity() {
                    self.source.pragma_once.insert(from.unique_identity);
                } else {
                    emit_generated(
                        self.source.sink,
                        b"pragmaOnceIgnored",
                        &[("location", DiagnosticValue::Location(subdirective.loc))],
                    )?;
                }
                Ok(())
            }
            b"warning" => self.handle_pragma_warning(),
            _ => {
                emit_generated(
                    self.source.sink,
                    b"unknownPragmaDirectiveIgnored",
                    &[
                        ("directive", DiagnosticValue::Bytes(subdirective.content())),
                        ("location", DiagnosticValue::Location(subdirective.loc)),
                    ],
                )?;
                self.skip_to_end()
            }
        }
    }

    fn warning_syntax_error(&mut self, location: SourceLoc) -> Emission<()> {
        emit_generated(
            self.source.sink,
            b"syntaxError",
            &[("location", DiagnosticValue::Location(location))],
        )?;
        Ok(())
    }

    fn pragma_warning_punctuation(&mut self, kind: TokenType) -> Emission<bool> {
        let token = self.source.peek(DirectiveInput::Expanded)?;
        if token.kind != kind {
            self.warning_syntax_error(token.loc)?;
            return Ok(false);
        }
        self.advance(DirectiveInput::Expanded)?;
        Ok(true)
    }

    fn handle_pragma_warning(&mut self) -> Emission<()> {
        if !self.pragma_warning_punctuation(TokenType::LParent)? {
            return Ok(());
        }
        let token = self.source.peek(DirectiveInput::Expanded)?;
        if token.kind != TokenType::Identifier {
            self.warning_syntax_error(token.loc)?;
            return self.skip_to_end();
        }
        let tracker = self.source.warnings.clone();
        match token.content() {
            b"push" => {
                self.advance(DirectiveInput::Expanded)?;
                if let Some(tracker) = &tracker {
                    tracker.push(token.loc);
                }
            }
            b"pop" => {
                self.advance(DirectiveInput::Expanded)?;
                if let Some(tracker) = &tracker {
                    tracker.pop(token.loc, Some(self.source.sink))?;
                }
            }
            _ => {
                if !self.parse_warning_groups(tracker.as_deref())? {
                    return self.skip_to_end();
                }
            }
        }
        self.pragma_warning_punctuation(TokenType::RParent)?;
        Ok(())
    }

    fn parse_warning_groups(&mut self, tracker: Option<&WarningStateTracker>) -> Emission<bool> {
        loop {
            // Macro expansion may point into the macro definition. The warning change is
            // anchored at the raw token being read at the pragma site.
            let specification_loc = self.source.peek(DirectiveInput::Raw)?.loc;
            if self.source.peek(DirectiveInput::Expanded)?.kind != TokenType::Identifier {
                self.warning_syntax_error(specification_loc)?;
                return Ok(false);
            }
            let token = self.advance(DirectiveInput::Expanded)?;
            let specifier = match token.content() {
                b"default" => PragmaWarningSpecifier::Default,
                b"disable" => PragmaWarningSpecifier::Disable,
                b"error" => PragmaWarningSpecifier::Error,
                b"once" => PragmaWarningSpecifier::Once,
                b"suppress" => PragmaWarningSpecifier::Suppress,
                spelling => {
                    emit_generated(
                        self.source.sink,
                        b"pragmaWarningUnknownSpecifier",
                        &[
                            ("specifier", DiagnosticValue::Bytes(spelling)),
                            ("location", DiagnosticValue::Location(specification_loc)),
                        ],
                    )?;
                    return Ok(false);
                }
            };
            let mut next_line_end = SourceLoc::default();
            if specifier == PragmaWarningSpecifier::Suppress {
                next_line_end = self
                    .source
                    .input()
                    .stream
                    .streams
                    .find_next_line_end(specification_loc, 2);
                if !next_line_end.is_valid() {
                    emit_generated(
                        self.source.sink,
                        b"pragmaWarningSuppressCannotIdentifyNextLine",
                        &[("location", DiagnosticValue::Location(specification_loc))],
                    )?;
                    return Ok(false);
                }
            }
            if !self.pragma_warning_punctuation(TokenType::Colon)? {
                return Ok(false);
            }
            loop {
                let id_loc = self.source.peek(DirectiveInput::Raw)?.loc;
                let token = self.source.peek(DirectiveInput::Expanded)?;
                if token.kind != TokenType::IntegerLiteral {
                    break;
                }
                self.advance(DirectiveInput::Expanded)?;
                if let Some(tracker) = tracker {
                    tracker.add_entry(
                        id_loc,
                        next_line_end,
                        directive_integer(token.content()),
                        specifier,
                        Some(self.source.sink),
                    )?;
                }
            }
            let end_loc = self.source.peek(DirectiveInput::Raw)?.loc;
            let end = self.source.peek(DirectiveInput::Expanded)?;
            match end.kind {
                TokenType::RParent => return Ok(true),
                TokenType::Semicolon => {
                    self.advance(DirectiveInput::Expanded)?;
                }
                _ => {
                    emit_generated(
                        self.source.sink,
                        b"unexpectedToken",
                        &[
                            ("tokenType", DiagnosticValue::Bytes(end.content())),
                            ("location", DiagnosticValue::Location(end_loc)),
                        ],
                    )?;
                    return Ok(false);
                }
            }
        }
    }

    fn select_language(&mut self, language: i32, version: i32) -> Emission<()> {
        let selected = self.source.language;
        if selected.language == 0 {
            self.source.language = SourceLanguageDirective {
                language,
                location: self.directive.loc,
                slang_language_version: version,
            };
            return Ok(());
        }
        let diagnostic = if selected.language != language {
            b"conflictingSourceLanguageDirectives".as_slice()
        } else if language == find_source_language(b"slang") {
            assert!(selected.slang_language_version != 0 && version != 0);
            if selected.slang_language_version == version {
                return Ok(());
            }
            b"conflictingSlangLanguageVersionDirectives".as_slice()
        } else {
            return Ok(());
        };
        self.diagnose_here(
            diagnostic,
            &[(
                "firstLocation",
                DiagnosticValue::Location(selected.location),
            )],
        )
    }

    fn handle_version(&mut self) -> Emission<()> {
        let token = self.source.peek(DirectiveInput::Expanded)?;
        let version = if token.kind == TokenType::IntegerLiteral {
            directive_integer(self.advance(DirectiveInput::Expanded)?.content())
        } else {
            self.diagnose_here(b"expectedIntegralVersionNumber", &[])?;
            0
        };
        self.skip_to_end()?;
        if is_valid_glsl_version(version) {
            self.select_language(find_source_language(b"glsl"), 0)
        } else {
            self.diagnose_here(
                b"unknownLanguageVersion",
                &[(
                    "version",
                    DiagnosticValue::Bytes(version.to_string().as_bytes()),
                )],
            )
        }
    }

    fn handle_language(&mut self) -> Emission<()> {
        let token = self.source.peek(DirectiveInput::Expanded)?;
        let mut explicit_language = false;
        let version_token = match token.kind {
            TokenType::Identifier => {
                let token = self.advance(DirectiveInput::Expanded)?;
                if token.content().eq_ignore_ascii_case(b"slang") {
                    explicit_language = true;
                    self.advance(DirectiveInput::Expanded)?
                } else {
                    token
                }
            }
            TokenType::IntegerLiteral => self.advance(DirectiveInput::Expanded)?,
            _ => {
                self.diagnose_here(b"expectedIntegralVersionNumber", &[])?;
                return self.skip_to_end();
            }
        };
        self.skip_to_end()?;
        let version = find_language_version(version_token.content());
        if is_valid_slang_language_version(version) {
            return self.select_language(find_source_language(b"slang"), version);
        }
        match version_token.kind {
            TokenType::Identifier if !explicit_language => self.diagnose_here(
                b"unknownLanguage",
                &[("language", DiagnosticValue::Bytes(version_token.content()))],
            ),
            TokenType::IntegerLiteral | TokenType::Identifier => self.diagnose_here(
                b"unknownLanguageVersion",
                &[("version", DiagnosticValue::Bytes(version_token.content()))],
            ),
            _ => self.diagnose_here(b"expectedIntegralVersionNumber", &[]),
        }
    }
}
