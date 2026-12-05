// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-command-line-args.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    command_line::append_command_line_word,
    core_diagnostics::misc,
    diagnostic_sink::{AbortCompilation, DiagnosticArg, DiagnosticSink},
    name_value::split_delimited,
    source_loc::{DisplayPathResolver, PathInfo, SourceLoc, SourceManager, c_string_prefix},
    type_text_util::pass_through_name,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandLineArg {
    pub value: Vec<u8>,
    pub loc: SourceLoc,
}

#[derive(Clone)]
pub struct CommandLineContext {
    source_manager: SourceManager,
}

impl CommandLineContext {
    pub fn new(display_path_resolver: Option<DisplayPathResolver>) -> Self {
        let source_manager = SourceManager::new(None, display_path_resolver);
        source_manager.allocate_source_range(1 << 31);
        Self { source_manager }
    }

    pub fn source_manager(&self) -> &SourceManager {
        &self.source_manager
    }
}

impl Default for CommandLineContext {
    fn default() -> Self {
        Self::new(None)
    }
}

#[derive(Clone, Default)]
pub struct CommandLineArgs {
    pub args: Vec<CommandLineArg>,
    pub context: Option<CommandLineContext>,
}

impl CommandLineArgs {
    pub fn new(context: CommandLineContext) -> Self {
        Self {
            args: Vec::new(),
            context: Some(context),
        }
    }

    pub fn set_args(&mut self, args: impl IntoIterator<Item = impl AsRef<[u8]>>) {
        let manager = self.context.as_ref().unwrap().source_manager();
        self.args.clear();
        let mut source = Vec::new();
        for arg in args {
            let value = c_string_prefix(arg.as_ref());
            self.args.push(CommandLineArg {
                loc: SourceLoc::from_raw(source.len() as u32),
                value: value.to_vec(),
            });
            append_command_line_word(value, &mut source);
            source.push(b' ');
        }
        let file = manager.create_source_file_with_string(PathInfo::command_line(), &source);
        let view = manager.create_source_view(file, None, SourceLoc::default());
        let start = view.read().unwrap().range().begin;
        for arg in &mut self.args {
            arg.loc = start.offset(i64::from(arg.loc.raw()));
        }
    }

    pub fn arg_count(&self) -> usize {
        self.args.len()
    }

    pub fn add(&mut self, arg: CommandLineArg) {
        self.args.push(arg);
    }

    pub fn has_args<B: AsRef<[u8]>>(&self, args: &[B]) -> bool {
        self.args.len() == args.len()
            && self.args.iter().zip(args).all(|(arg, expected)| {
                c_string_prefix(&arg.value) == c_string_prefix(expected.as_ref())
            })
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut output = Vec::new();
        for arg in &self.args {
            output.extend_from_slice(&arg.value);
            output.push(b'\n');
        }
        output
    }

    pub fn deserialize(&mut self, content: &[u8]) {
        self.args
            .extend(split_delimited(content, b'\n').map(|line| CommandLineArg {
                value: line.to_vec(),
                loc: SourceLoc::default(),
            }));
    }
}

impl std::ops::Index<usize> for CommandLineArgs {
    type Output = CommandLineArg;

    fn index(&self, index: usize) -> &Self::Output {
        &self.args[index]
    }
}

impl<'a> IntoIterator for &'a CommandLineArgs {
    type Item = &'a CommandLineArg;
    type IntoIter = std::slice::Iter<'a, CommandLineArg>;

    fn into_iter(self) -> Self::IntoIter {
        self.args.iter()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandLineError {
    Invalid,
    Abort(AbortCompilation),
}

impl From<AbortCompilation> for CommandLineError {
    fn from(abort: AbortCompilation) -> Self {
        Self::Abort(abort)
    }
}

#[derive(Default)]
pub struct CommandLineReader<'a> {
    args: Option<&'a mut CommandLineArgs>,
    sink: Option<&'a mut DiagnosticSink>,
    index: usize,
}

fn diagnose_missing_argument(
    sink: &mut DiagnosticSink,
    loc: SourceLoc,
    option: &[u8],
) -> Result<(), AbortCompilation> {
    sink.diagnose(
        &loc,
        &misc::EXPECTED_ARGUMENT_FOR_OPTION,
        &[DiagnosticArg::Bytes(option)],
    )?;
    Ok(())
}

impl<'a> CommandLineReader<'a> {
    pub fn new(args: &'a mut CommandLineArgs, sink: Option<&'a mut DiagnosticSink>) -> Self {
        Self {
            args: Some(args),
            sink,
            index: 0,
        }
    }

    pub fn init(&mut self, args: &'a mut CommandLineArgs, sink: Option<&'a mut DiagnosticSink>) {
        *self = Self::new(args, sink);
    }

    pub fn peek_loc(&self) -> SourceLoc {
        self.args
            .as_ref()
            .unwrap()
            .args
            .get(self.index)
            .map_or(SourceLoc::default(), |arg| arg.loc)
    }

    pub fn peek_arg(&self) -> &CommandLineArg {
        &self.args.as_ref().unwrap()[self.index]
    }

    pub fn peek_value(&self) -> &[u8] {
        &self.peek_arg().value
    }

    pub fn arg_and_advance(&mut self) -> CommandLineArg {
        let arg = self.peek_arg().clone();
        self.advance();
        arg
    }

    pub fn value_and_advance(&mut self) -> &[u8] {
        let index = self.index;
        self.advance();
        &self.args.as_ref().unwrap()[index].value
    }

    pub fn at_end(&self) -> bool {
        self.index >= self.args.as_ref().unwrap().arg_count()
    }

    pub fn has_arg(&self) -> bool {
        !self.at_end()
    }

    pub fn advance(&mut self) {
        debug_assert!(self.has_arg());
        self.index += 1;
    }

    pub fn remove_arg(&mut self) {
        self.args.as_mut().unwrap().args.remove(self.index);
    }

    pub fn previous_value(&self) -> &[u8] {
        debug_assert!(self.index > 0);
        self.index
            .checked_sub(1)
            .map_or(&[], |index| &self.args.as_ref().unwrap()[index].value)
    }

    pub fn expect_arg(&mut self) -> Result<CommandLineArg, CommandLineError> {
        if self.has_arg() {
            return Ok(self.arg_and_advance());
        }
        let loc = self.peek_loc();
        let option = self.previous_value().to_vec();
        diagnose_missing_argument(self.sink.as_deref_mut().unwrap(), loc, &option)?;
        Err(CommandLineError::Invalid)
    }

    pub fn expect_value(&mut self) -> Result<Vec<u8>, CommandLineError> {
        self.expect_arg().map(|arg| arg.value)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn set_index(&mut self, index: usize) {
        debug_assert!(index <= self.args.as_ref().unwrap().arg_count());
        self.index = index;
    }
}

#[derive(Clone)]
pub struct DownstreamEntry {
    pub name: Vec<u8>,
    pub args: CommandLineArgs,
}

#[derive(Default)]
pub struct DownstreamArgs {
    pub entries: Vec<DownstreamEntry>,
    context: Option<CommandLineContext>,
}

impl DownstreamArgs {
    pub const ALLOW_NEW_NAMES: u32 = 0x01;

    pub fn new(context: CommandLineContext) -> Self {
        let mut downstream = Self {
            entries: Vec::new(),
            context: Some(context),
        };
        // The public SlangPassThrough enum has valid tool IDs 1 through 14.
        for name in (1..15)
            .map(pass_through_name)
            .chain([b"downstream".as_slice(), b"linker"])
        {
            downstream.add_name(name);
        }
        downstream
    }

    pub fn context(&self) -> Option<&CommandLineContext> {
        self.context.as_ref()
    }

    pub fn add_name(&mut self, name: &[u8]) -> usize {
        if let Some(existing) = self.find_name(name) {
            return existing;
        }
        let index = self.entries.len();
        self.entries.push(DownstreamEntry {
            name: name.to_vec(),
            args: CommandLineArgs {
                args: Vec::new(),
                context: self.context.clone(),
            },
        });
        index
    }

    pub fn find_name(&self, name: &[u8]) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| c_string_prefix(&entry.name) == c_string_prefix(name))
    }

    pub fn args_at(&mut self, index: usize) -> &mut CommandLineArgs {
        &mut self.entries[index].args
    }

    pub fn args_by_name(&self, name: &[u8]) -> &CommandLineArgs {
        &self.entries[self.find_name(name).unwrap()].args
    }

    pub fn args_by_name_mut(&mut self, name: &[u8]) -> &mut CommandLineArgs {
        let index = self.find_name(name).unwrap();
        self.args_at(index)
    }

    fn find_or_add_name(
        &mut self,
        loc: SourceLoc,
        name: &[u8],
        flags: u32,
        sink: Option<&mut DiagnosticSink>,
    ) -> Result<usize, CommandLineError> {
        if name.is_empty() {
            if let Some(sink) = sink {
                sink.diagnose(&loc, &misc::DOWNSTREAM_TOOL_NAME_NOT_DEFINED, &[])?;
            }
            return Err(CommandLineError::Invalid);
        }
        if flags & Self::ALLOW_NEW_NAMES != 0 {
            return Ok(self.add_name(name));
        }
        if let Some(index) = self.find_name(name) {
            return Ok(index);
        }
        if let Some(sink) = sink {
            let mut names = b"[ ".to_vec();
            for (index, entry) in self.entries.iter().enumerate() {
                if index > 0 {
                    names.extend_from_slice(b", ");
                }
                names.extend_from_slice(&entry.name);
            }
            names.extend_from_slice(b" ]");
            sink.diagnose(
                &loc,
                &misc::DOWNSTREAM_NAME_NOT_KNOWN,
                &[DiagnosticArg::Bytes(&names)],
            )?;
        }
        Err(CommandLineError::Invalid)
    }

    pub fn strip_downstream_args(
        &mut self,
        args: &mut CommandLineArgs,
        flags: u32,
        mut sink: Option<&mut DiagnosticSink>,
    ) -> Result<(), CommandLineError> {
        let mut index = 0;
        while let Some(arg) = args.args.get(index) {
            let Some(name) = arg.value.strip_prefix(b"-X") else {
                index += 1;
                continue;
            };
            if let Some(name) = name.strip_suffix(b"...") {
                let entry = self.find_or_add_name(arg.loc, name, flags, sink.as_deref_mut())?;
                let mut depth = 1;
                let mut end = index + 1;
                for next in &args.args[index + 1..] {
                    if c_string_prefix(&next.value) == b"-X." {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    } else if next.value.starts_with(b"-X") && next.value.ends_with(b"...") {
                        depth += 1;
                    }
                    end += 1;
                }
                if depth > 1 {
                    sink.as_deref_mut().unwrap().diagnose(
                        &arg.loc,
                        &misc::UNBALANCED_DOWNSTREAM_ARGUMENTS,
                        &[],
                    )?;
                    return Err(CommandLineError::Invalid);
                }
                let tool_args = self.args_at(entry);
                tool_args
                    .args
                    .extend(args.args[index + 1..end].iter().cloned());
                let end = end + usize::from(end < args.args.len());
                args.args.drain(index..end);
            } else if c_string_prefix(name) == b"." {
                sink.as_deref_mut().unwrap().diagnose(
                    &arg.loc,
                    &misc::CLOSE_OF_UNOPEN_DOWNSTREAM_ARGS,
                    &[],
                )?;
                return Err(CommandLineError::Invalid);
            } else {
                let entry = self.find_or_add_name(arg.loc, name, flags, sink.as_deref_mut())?;
                let Some(value) = args.args.get(index + 1).cloned() else {
                    diagnose_missing_argument(
                        sink.as_deref_mut().unwrap(),
                        SourceLoc::default(),
                        &arg.value,
                    )?;
                    return Err(CommandLineError::Invalid);
                };
                self.args_at(entry).add(value);
                args.args.drain(index..index + 2);
            }
        }
        Ok(())
    }
}
