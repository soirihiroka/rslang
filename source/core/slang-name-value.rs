// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-name-value.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

pub type ValueInt = i32;

// Empty slices also represent null C string pointers in the upstream entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NameValue<'a> {
    pub value: ValueInt,
    pub name: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NamesValue<'a> {
    pub value: ValueInt,
    pub names: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NamesDescriptionValue<'a> {
    pub value: ValueInt,
    pub names: &'a [u8],
    pub description: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameKind {
    First,
    All,
}

pub trait NameEntry<'a> {
    fn value(&self) -> ValueInt;
    fn names(&self) -> impl Iterator<Item = &'a [u8]>;
}

impl<'a> NameEntry<'a> for NameValue<'a> {
    fn value(&self) -> ValueInt {
        self.value
    }

    fn names(&self) -> impl Iterator<Item = &'a [u8]> {
        std::iter::once(c_string_prefix(self.name))
    }
}

impl<'a> NameEntry<'a> for NamesValue<'a> {
    fn value(&self) -> ValueInt {
        self.value
    }

    fn names(&self) -> impl Iterator<Item = &'a [u8]> {
        split_names(self.names)
    }
}

impl<'a> NameEntry<'a> for NamesDescriptionValue<'a> {
    fn value(&self) -> ValueInt {
        self.value
    }

    fn names(&self) -> impl Iterator<Item = &'a [u8]> {
        split_names(self.names)
    }
}

pub fn find_value<'a>(options: &[impl NameEntry<'a>], name: &[u8], default: ValueInt) -> ValueInt {
    options
        .iter()
        .find(|entry| entry.names().any(|alias| alias == name))
        .map_or(default, NameEntry::value)
}

pub fn find_name<'a>(
    options: &[impl NameEntry<'a>],
    value: ValueInt,
    default: &'a [u8],
) -> &'a [u8] {
    options
        .iter()
        .find(|entry| entry.value() == value)
        .map_or(default, |entry| entry.names().next().unwrap_or_default())
}

pub fn find_description<'a>(
    options: &[NamesDescriptionValue<'a>],
    value: ValueInt,
    default: &'a [u8],
) -> &'a [u8] {
    options
        .iter()
        .filter(|entry| entry.value == value)
        .find_map(|entry| entry.description.map(c_string_prefix))
        .unwrap_or(default)
}

pub fn append_names<'a>(kind: NameKind, options: &[impl NameEntry<'a>], out: &mut Vec<&'a [u8]>) {
    for entry in options {
        match kind {
            NameKind::First => out.push(entry.names().next().unwrap_or_default()),
            NameKind::All => out.extend(entry.names()),
        }
    }
}

pub fn get_names<'a>(kind: NameKind, options: &[impl NameEntry<'a>]) -> Vec<&'a [u8]> {
    let mut names = Vec::new();
    append_names(kind, options, &mut names);
    names
}

pub(crate) fn split_names(names: &[u8]) -> impl Iterator<Item = &[u8]> {
    split_delimited(c_string_prefix(names), b',')
}

/// A trailing separator terminates the last field. Leading and internal empty fields count.
pub(crate) fn split_delimited(bytes: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    bytes
        .split_inclusive(move |&byte| byte == separator)
        .map(move |field| field.strip_suffix(&[separator]).unwrap_or(field))
}

fn c_string_prefix(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or_default()
}
