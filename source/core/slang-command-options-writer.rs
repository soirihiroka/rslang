// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-command-options-writer.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{collections::HashMap, io::Write};

use crate::{
    char_util::{is_horizontal_whitespace, is_vertical_whitespace, is_whitespace, to_lower},
    command_options::{CategoryKind, CommandOptions, LookupKind, NameKey},
    name_value::{NamesDescriptionValue, split_delimited},
    string_slice_pool::{Handle, StringSlicePool, Style as PoolStyle},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Style {
    Text = 0,
    Markdown = 1,
    NoLinkMarkdown = 2,
}

const STYLES: &[NamesDescriptionValue<'static>] = &[
    NamesDescriptionValue {
        value: Style::Text as i32,
        names: b"text",
        description: Some(b"Text suitable for output to a terminal"),
    },
    NamesDescriptionValue {
        value: Style::Markdown as i32,
        names: b"markdown",
        description: Some(b"Markdown"),
    },
    NamesDescriptionValue {
        value: Style::NoLinkMarkdown as i32,
        names: b"no-link-markdown",
        description: Some(b"Markdown without links"),
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Options {
    pub style: Style,
    pub line_length: isize,
    pub indent: Vec<u8>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            style: Style::Text,
            line_length: 120,
            indent: b"  ".to_vec(),
        }
    }
}

pub struct CommandOptionsWriter {
    options: Options,
    output: Vec<u8>,
    pool: StringSlicePool,
    link_map: HashMap<NameKey, Handle>,
}

fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut remaining = Some(text);
    std::iter::from_fn(move || {
        let text = remaining.take()?;
        if let Some(end) = text.iter().position(|&byte| is_vertical_whitespace(byte)) {
            let pair = text
                .get(end + 1)
                .is_some_and(|&next| (text[end] ^ next) == (b'\r' ^ b'\n'));
            remaining = Some(&text[end + 1 + usize::from(pair)..]);
            Some(&text[..end])
        } else {
            Some(text)
        }
    })
}

fn escape_markdown(out: &mut Vec<u8>, text: &[u8]) {
    for &byte in text {
        match byte {
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'&' => out.extend_from_slice(b"&amp;"),
            b'[' => out.extend_from_slice(b"\\["),
            b']' => out.extend_from_slice(b"\\]"),
            _ => out.push(byte),
        }
    }
}

fn join(out: &mut Vec<u8>, words: impl IntoIterator<Item = impl AsRef<[u8]>>, delimiter: &[u8]) {
    for (index, word) in words.into_iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(delimiter);
        }
        out.extend_from_slice(word.as_ref());
    }
}

impl CommandOptionsWriter {
    pub fn new(options: Options) -> Self {
        let mut pool = StringSlicePool::new(PoolStyle::Default);
        pool.add(&options.indent);
        Self {
            options,
            output: Vec::new(),
            pool,
            link_map: HashMap::new(),
        }
    }

    pub const fn style_infos() -> &'static [NamesDescriptionValue<'static>] {
        STYLES
    }

    pub fn builder(&mut self) -> &mut Vec<u8> {
        &mut self.output
    }

    pub fn output(&self) -> &[u8] {
        &self.output
    }

    pub fn append_description_for_category(&mut self, options: &CommandOptions, category: usize) {
        match self.options.style {
            Style::Text => self.append_text_category(options, category),
            Style::Markdown | Style::NoLinkMarkdown => {
                self.append_markdown_category(options, category, false)
            }
        }
    }

    pub fn append_description(&mut self, options: &CommandOptions) {
        match self.options.style {
            Style::Text => self.append_text_description(options),
            Style::Markdown | Style::NoLinkMarkdown => {
                let links = self.options.style == Style::Markdown;
                if links {
                    self.append_quick_links(options);
                }
                for category in 0..options.categories().len() {
                    self.append_markdown_category(options, category, links);
                }
            }
        }
    }

    fn put(&mut self, text: &[u8]) {
        self.output.extend_from_slice(text);
    }

    fn append_anchor(&mut self, options: &CommandOptions, kind: LookupKind, index: usize) {
        let key = if kind == LookupKind::CATEGORY {
            options.name_key_for_category(index)
        } else {
            options.name_key_for_option(index)
        };
        self.append_named_anchor(options, key, index);
    }

    fn append_named_anchor(&mut self, options: &CommandOptions, key: NameKey, index: usize) {
        let handle = match self.link_map.get(&key).copied() {
            Some(handle) => handle,
            None => {
                let primary = if key.kind == LookupKind::CATEGORY {
                    options.first_name_for_category(index)
                } else {
                    options.first_name_for_option(index)
                };
                let mut trimmed = primary;
                while let Some(rest) = trimmed.strip_prefix(b"-") {
                    trimmed = rest;
                }
                while let Some(rest) = trimmed.strip_suffix(b"-") {
                    trimmed = rest;
                }
                if trimmed.is_empty() {
                    trimmed = b"id";
                }
                let mut anchor: Vec<_> = trimmed.iter().copied().map(to_lower).collect();
                let base_length = anchor.len();
                for suffix in 0..1000 {
                    anchor.truncate(base_length);
                    if suffix > 0 {
                        write!(anchor, "-{suffix}").unwrap();
                    }
                    if !self.pool.has(&anchor) {
                        break;
                    }
                }
                let handle = self.pool.add(&anchor);
                self.link_map.insert(key, handle);
                handle
            }
        };
        self.output
            .extend_from_slice(self.pool.get(handle).unwrap());
    }

    fn append_quick_links(&mut self, options: &CommandOptions) {
        self.put(b"### Quick Links\n\n");
        for (index, category) in options.categories().iter().enumerate() {
            self.put(b"* [");
            escape_markdown(&mut self.output, &category.name);
            self.put(b"](#");
            self.append_anchor(options, LookupKind::CATEGORY, index);
            self.put(b")\n");
        }
        self.put(b"\n");
    }

    fn append_linkable_word(&mut self, options: &CommandOptions, text: &[u8]) {
        let start = text
            .iter()
            .take_while(|&&byte| matches!(byte, b'(' | b','))
            .count();
        let end = text[start..]
            .iter()
            .rposition(|&byte| !matches!(byte, b'.' | b')' | b','))
            .map_or(start, |position| start + position + 1);
        let word = &text[start..end];
        let mut key = NameKey {
            kind: LookupKind::BASE,
            name_index: None,
        };
        let index = if word.starts_with(b"-") {
            options.find_target_by_name(LookupKind::OPTION, word, Some(&mut key))
        } else if let Some(category) = word
            .strip_prefix(b"<")
            .and_then(|word| word.strip_suffix(b">"))
        {
            options.find_target_by_name(LookupKind::CATEGORY, category, Some(&mut key))
        } else {
            None
        };
        if let Some(index) = index.filter(|&index| index > 0) {
            escape_markdown(&mut self.output, &text[..start]);
            self.put(b"[");
            escape_markdown(&mut self.output, word);
            self.put(b"](#");
            self.append_named_anchor(options, key, index);
            self.put(b")");
            escape_markdown(&mut self.output, &text[end..]);
        } else {
            escape_markdown(&mut self.output, text);
        }
    }

    fn append_paragraph(&mut self, options: &CommandOptions, text: &[u8], links: bool) {
        for word in text
            .split(|&byte| is_whitespace(byte))
            .filter(|word| !word.is_empty())
        {
            if links {
                self.append_linkable_word(options, word);
            } else {
                escape_markdown(&mut self.output, word);
            }
            self.put(b" ");
        }
    }

    fn append_markdown_text(&mut self, options: &CommandOptions, text: &[u8], links: bool) {
        for line in lines(text) {
            if line.starts_with(b" ") {
                self.put(b"> ");
                self.put(line);
                self.put(b"\n");
            } else {
                self.append_paragraph(options, line, links);
                self.put(b"\n\n");
            }
        }
    }

    fn append_markdown_category(
        &mut self,
        options: &CommandOptions,
        category_index: usize,
        links: bool,
    ) {
        let category = &options.categories()[category_index];
        let is_value = category.kind == CategoryKind::Value;
        if links {
            self.put(b"<a id=\"");
            self.append_anchor(options, LookupKind::CATEGORY, category_index);
            self.put(b"\"></a>\n");
        }
        self.put(b"## ");
        self.put(&category.name);
        self.put(b"\n\n");
        if !category.description.is_empty() {
            self.append_markdown_text(options, &category.description, links);
        }

        for index in category.options.clone() {
            let option = options.option_at(index);
            let names = split_delimited(&option.names, b',');
            if is_value {
                self.put(b"* `");
                join(&mut self.output, names, b"`, `");
                self.put(b"` ");
            } else {
                if links {
                    self.put(b"<a id=\"");
                    self.append_anchor(options, LookupKind::OPTION, index);
                    self.put(b"\"></a>\n");
                }
                self.put(b"### ");
                if option.display_name.is_empty() {
                    join(&mut self.output, names, b", ");
                } else {
                    escape_markdown(&mut self.output, &option.display_name);
                }
                self.put(b"\n");

                if !option.usage.is_empty() {
                    self.put(b"\n**");
                    if links {
                        let mut categories = Vec::new();
                        options.split_usage(&option.usage, &mut categories);
                        let mut cursor = 0;
                        for name in categories {
                            // The split returns subslices of this option's usage buffer.
                            let start = name.as_ptr() as usize - option.usage.as_ptr() as usize;
                            escape_markdown(&mut self.output, &option.usage[cursor..start]);
                            self.put(b"[");
                            self.put(name);
                            self.put(b"](#");
                            self.append_anchor(
                                options,
                                LookupKind::CATEGORY,
                                options.find_category_by_name(name).unwrap(),
                            );
                            self.put(b")");
                            cursor = start + name.len();
                        }
                        escape_markdown(&mut self.output, &option.usage[cursor..]);
                    } else {
                        escape_markdown(&mut self.output, &option.usage);
                    }
                    self.put(b"**\n\n");
                }
            }

            if !option.description.is_empty() {
                if is_value {
                    self.put(b": ");
                    self.append_paragraph(options, &option.description, links);
                } else {
                    self.append_markdown_text(options, &option.description, links);
                }
            }
            if links {
                let references = options.links_for_option(option);
                if !references.is_empty() {
                    self.put(b"Links:\n");
                    for reference in references {
                        self.put(b"* [");
                        self.put(&reference.text);
                        self.put(b"](");
                        self.put(&reference.url);
                        self.put(b")\n");
                    }
                    self.put(b"\n");
                }
            }
            self.put(b"\n");
        }

        self.put(b"\n");
    }

    fn append_text_description(&mut self, options: &CommandOptions) {
        let categories = options.categories();
        for (index, category) in categories.iter().enumerate() {
            if category.kind != CategoryKind::Value
                && category.name != b"Internal"
                && category.name != b"Repro"
            {
                self.append_text_category(options, index);
            }
        }

        self.put(
            b"Getting Help for Specific Categories\n=====================================\n\n",
        );
        self.put(b"To get help for a specific category of options or values, use: slangc -h <help-category>\n");
        self.add_indent(1);
        self.put(b"<help-category> can be: ");
        self.append_wrapped(
            1,
            categories.iter().map(|category| category.name.as_slice()),
            b", ",
        );
        self.put(b"\n\n");
    }

    fn append_text_category(&mut self, options: &CommandOptions, index: usize) {
        let category = &options.categories()[index];
        let is_value = category.kind == CategoryKind::Value;
        if is_value {
            self.put(b"<");
        }
        self.put(&category.name);
        if is_value {
            self.put(b">");
        }
        self.put(b"\n");
        self.output.extend(std::iter::repeat_n(
            b'=',
            category.name.len() + usize::from(is_value) * 2,
        ));
        self.put(b"\n\n");
        if !category.description.is_empty() {
            self.append_text(0, &category.description);
            self.put(b"\n");
        }

        for option in options.options_for_category(index) {
            self.add_indent(1);
            if option.usage.is_empty() {
                self.append_wrapped(1, split_delimited(&option.names, b','), b", ");
            } else {
                self.put(&option.usage);
            }

            if option.description.is_empty() {
                self.put(b"\n");
            } else {
                self.put(b": ");
                self.append_text(2, &option.description);
                let mut used_categories = Vec::new();
                options.find_category_indices_from_usage(&option.usage, &mut used_categories);
                for index in used_categories {
                    let name = &options.categories()[index].name;
                    self.add_indent(2);
                    self.put(b"To get a list of values that can be used for <");
                    self.put(name);
                    self.put(b">, use \"slangc -h ");
                    self.put(name);
                    self.put(b"\"\n");
                }
            }

            let links = options.links_for_option(option);
            if !links.is_empty() {
                self.add_indent(2);
                self.put(b"Links:\n");
                for link in links {
                    self.add_indent(2);
                    self.put(b"* ");
                    self.put(&link.text);
                    self.put(b": ");
                    self.put(&link.url);
                    self.put(b"\n");
                }
            }
        }
        self.put(b"\n");
    }

    fn append_text(&mut self, indent: usize, text: &[u8]) {
        let mut lines: Vec<_> = lines(text).collect();
        let blank = |text: &[u8]| text.iter().copied().all(is_horizontal_whitespace);
        if lines.len() > 1 && lines.last().is_some_and(|line| blank(line)) {
            lines.pop();
        }
        for line in lines {
            if line.starts_with(b" ") {
                self.require_indent(indent);
                self.put(line);
            } else if !blank(line) {
                self.require_indent(indent);
                self.append_wrapped(indent, split_delimited(line, b' '), b" ");
            }
            self.put(b"\n");
        }
    }

    fn current_line_length(&self) -> isize {
        self.output
            .get(1..)
            .and_then(|tail| tail.iter().rposition(|&byte| is_vertical_whitespace(byte)))
            .map_or(self.output.len(), |position| {
                self.output.len() - position - 2
            }) as isize
    }

    fn add_indent(&mut self, count: usize) {
        for _ in 0..count {
            self.output.extend_from_slice(&self.options.indent);
        }
    }

    fn require_indent(&mut self, count: usize) {
        if self
            .output
            .last()
            .is_some_and(|&byte| is_vertical_whitespace(byte))
        {
            self.add_indent(count);
        }
    }

    fn append_wrapped<'a>(
        &mut self,
        indent: usize,
        words: impl IntoIterator<Item = &'a [u8]>,
        delimiter: &[u8],
    ) {
        let mut length = self.current_line_length();
        let mut words = words.into_iter().peekable();
        while let Some(word) = words.next() {
            let has_next = words.peek().is_some();
            let added = (word.len() + if has_next { delimiter.len() } else { 0 }) as isize;
            if length + added > self.options.line_length {
                self.put(b"\n");
                length = (indent * self.options.indent.len()) as isize;
                self.add_indent(indent);
            }
            self.put(word);
            if has_next {
                self.put(delimiter);
            }
            length += added;
        }
    }
}
