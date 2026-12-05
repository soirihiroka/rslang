// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-command-options.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Range,
};

use crate::{
    byte_encode_util::calc_msb32,
    char_util::is_alpha_or_digit,
    name_value::{NameValue, NamesValue, split_delimited},
    source_loc::c_string_prefix,
    string_slice_pool::{Handle, StringSlicePool, Style},
};

pub type UserValue = i32;
pub const INVALID_USER_VALUE: UserValue = i32::MIN;
pub const CAN_PREFIX: u32 = 0x01;
pub const IS_PREFIX: u32 = 0x02;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct LookupKind(i32);

impl LookupKind {
    pub const CATEGORY: Self = Self(-2);
    pub const OPTION: Self = Self(-1);
    pub const BASE: Self = Self(0);

    pub const fn raw(self) -> i32 {
        self.0
    }

    pub const fn category(index: usize) -> Self {
        Self(index as i32)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NameKey {
    pub kind: LookupKind,
    pub name_index: Option<Handle>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum CategoryKind {
    Option,
    Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Category {
    pub kind: CategoryKind,
    pub name: Vec<u8>,
    pub description: Vec<u8>,
    pub user_value: UserValue,
    pub options: Range<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Link {
    pub text: Vec<u8>,
    pub url: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandOption {
    pub names: Vec<u8>,
    pub display_name: Vec<u8>,
    pub usage: Vec<u8>,
    pub description: Vec<u8>,
    pub links: Range<usize>,
    pub user_value: UserValue,
    pub category_index: Option<usize>,
    pub flags: u32,
}

impl Default for CommandOption {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            display_name: Vec::new(),
            usage: Vec::new(),
            description: Vec::new(),
            links: 0..0,
            user_value: INVALID_USER_VALUE,
            category_index: None,
            flags: 0,
        }
    }
}

pub struct CommandOptions {
    current_category: Option<usize>,
    categories: Vec<Category>,
    prefix_sizes: u32,
    options: Vec<CommandOption>,
    links: Vec<Link>,
    pool: StringSlicePool,
    name_map: HashMap<(LookupKind, Handle), usize>,
    user_values: HashMap<(LookupKind, UserValue), usize>,
}

impl Default for CommandOptions {
    fn default() -> Self {
        Self {
            current_category: None,
            categories: Vec::new(),
            prefix_sizes: 0,
            options: Vec::new(),
            links: Vec::new(),
            pool: StringSlicePool::new(Style::Default),
            name_map: HashMap::new(),
            user_values: HashMap::new(),
        }
    }
}

impl CommandOptions {
    pub fn categories(&self) -> &[Category] {
        &self.categories
    }

    pub fn options(&self) -> &[CommandOption] {
        &self.options
    }

    pub fn option_at(&self, index: usize) -> &CommandOption {
        &self.options[index]
    }

    pub fn links_for_option(&self, option: &CommandOption) -> &[Link] {
        if option.links.is_empty() || self.links.is_empty() {
            &[]
        } else {
            &self.links[option.links.clone()]
        }
    }

    pub fn first_name_for_option(&self, index: usize) -> &[u8] {
        split_delimited(&self.options[index].names, b',')
            .next()
            .unwrap_or_default()
    }

    pub fn first_name_for_category(&self, index: usize) -> &[u8] {
        &self.categories[index].name
    }

    pub fn name_key_for_option(&self, index: usize) -> NameKey {
        let category = self.options[index].category_index.unwrap();
        let kind = if self.categories[category].kind == CategoryKind::Option {
            LookupKind::OPTION
        } else {
            LookupKind::category(category)
        };
        NameKey {
            kind,
            name_index: self.pool.find(self.first_name_for_option(index)),
        }
    }

    pub fn name_key_for_category(&self, index: usize) -> NameKey {
        NameKey {
            kind: LookupKind::CATEGORY,
            name_index: self.pool.find(self.first_name_for_category(index)),
        }
    }

    fn add_name(&mut self, kind: LookupKind, name: &[u8], index: usize) -> bool {
        let handle = self.pool.add(name);
        match self.name_map.entry((kind, handle)) {
            Entry::Vacant(entry) => {
                entry.insert(index);
                true
            }
            Entry::Occupied(_) => {
                debug_assert!(false, "command option name already added");
                false
            }
        }
    }

    fn add_user_value(&mut self, kind: LookupKind, value: UserValue, index: usize) -> bool {
        if value == INVALID_USER_VALUE {
            return true;
        }
        match self.user_values.entry((kind, value)) {
            Entry::Vacant(entry) => {
                entry.insert(index);
                true
            }
            Entry::Occupied(_) => {
                debug_assert!(false, "command option value already added");
                false
            }
        }
    }

    pub fn add_category(
        &mut self,
        kind: CategoryKind,
        name: &[u8],
        description: &[u8],
        user_value: UserValue,
    ) -> Option<usize> {
        let name = c_string_prefix(name);
        let index = self.categories.len();
        if !self.add_name(LookupKind::CATEGORY, name, index) {
            return None;
        }
        self.add_user_value(LookupKind::CATEGORY, user_value, index);
        self.current_category = Some(index);
        self.categories.push(Category {
            kind,
            name: name.to_vec(),
            description: c_string_prefix(description).to_vec(),
            user_value,
            options: 0..0,
        });
        Some(index)
    }

    pub fn set_category(&mut self, name: &[u8]) {
        let selected = self
            .categories
            .iter()
            .position(|category| category.name == c_string_prefix(name));
        debug_assert!(selected.is_some(), "unknown command option category");
        self.current_category = selected;
    }

    fn register(&mut self, names: &[&[u8]], mut option: CommandOption) -> Option<usize> {
        debug_assert!(!names.is_empty() && option.category_index.is_some());
        let category = option.category_index?;
        if names.is_empty() {
            return None;
        }
        let index = self.options.len();
        let state = &mut self.categories[category];
        if state.options.is_empty() {
            state.options = index..index;
        } else if state.options.end != index {
            return None;
        }

        let kind = if state.kind == CategoryKind::Option {
            LookupKind::OPTION
        } else {
            LookupKind::category(category)
        };
        for name in names {
            let added = self.add_name(kind, name, index);
            if kind == LookupKind::OPTION {
                if !added {
                    return None;
                }
                if option.flags & (CAN_PREFIX | IS_PREFIX) != 0 {
                    debug_assert!(name.len() < 32);
                    self.prefix_sizes |= 1_u32.wrapping_shl(name.len() as u32);
                }
            }
        }
        if !self.add_user_value(kind, option.user_value, index) {
            return None;
        }
        option.names = names.join(&b',');
        self.options.push(option);
        self.categories[category].options.end = index + 1;
        Some(index)
    }

    pub fn add_option(
        &mut self,
        names: &[u8],
        usage: &[u8],
        description: &[u8],
        user_value: UserValue,
        display_name: &[u8],
        links: &[Link],
    ) -> Option<usize> {
        let names = c_string_prefix(names);
        let mut option = CommandOption {
            category_index: self.current_category,
            usage: c_string_prefix(usage).to_vec(),
            description: c_string_prefix(description).to_vec(),
            display_name: c_string_prefix(display_name).to_vec(),
            user_value,
            ..CommandOption::default()
        };
        if !links.is_empty() {
            let start = self.links.len();
            self.links.extend(links.iter().map(|link| Link {
                text: c_string_prefix(&link.text).to_vec(),
                url: c_string_prefix(&link.url).to_vec(),
            }));
            option.links = start..self.links.len();
        }
        let mut parts: Vec<_> = if names.contains(&b',') {
            split_delimited(names, b',').collect()
        } else {
            vec![names]
        };
        for part in &mut parts {
            if let Some(name) = part.strip_suffix(b"?...") {
                option.flags |= CAN_PREFIX;
                *part = name;
            } else if let Some(name) = part.strip_suffix(b"...") {
                option.flags |= IS_PREFIX;
                *part = name;
            }
        }
        self.register(&parts, option)
    }

    pub fn add_option_names(
        &mut self,
        names: &[&[u8]],
        usage: &[u8],
        description: &[u8],
        user_value: UserValue,
        flags: u32,
    ) -> Option<usize> {
        self.register(
            names,
            CommandOption {
                category_index: self.current_category,
                usage: c_string_prefix(usage).to_vec(),
                description: c_string_prefix(description).to_vec(),
                user_value,
                flags,
                ..CommandOption::default()
            },
        )
    }
}

impl CommandOptions {
    pub fn add_value(
        &mut self,
        name: &[u8],
        description: &[u8],
        user_value: UserValue,
    ) -> Option<usize> {
        let parts: Vec<_> = if name.contains(&b',') {
            split_delimited(name, b',').collect()
        } else {
            vec![name]
        };
        self.add_value_aliases(&parts, description, user_value)
    }

    pub fn add_value_aliases(
        &mut self,
        names: &[&[u8]],
        description: &[u8],
        user_value: UserValue,
    ) -> Option<usize> {
        debug_assert!(
            self.current_category
                .is_some_and(|index| self.categories[index].kind == CategoryKind::Value)
        );
        self.register(
            names,
            CommandOption {
                category_index: self.current_category,
                description: description.to_vec(),
                user_value,
                ..CommandOption::default()
            },
        )
    }

    pub fn add_value_pairs(&mut self, values: &[(&[u8], &[u8])]) {
        for &(name, description) in values {
            self.add_value(
                c_string_prefix(name),
                c_string_prefix(description),
                INVALID_USER_VALUE,
            );
        }
    }

    pub fn add_values(&mut self, values: &[NameValue<'_>]) {
        for value in values {
            self.add_value(c_string_prefix(value.name), &[], value.value);
        }
    }

    pub fn add_named_values(&mut self, values: &[NamesValue<'_>]) {
        for value in values {
            self.add_value(c_string_prefix(value.names), &[], value.value);
        }
    }

    pub fn add_described_values(
        &mut self,
        values: &[crate::name_value::NamesDescriptionValue<'_>],
    ) {
        for value in values {
            self.add_value(
                c_string_prefix(value.names),
                c_string_prefix(value.description.unwrap_or_default()),
                value.value,
            );
        }
    }

    pub fn add_values_with_aliases(&mut self, values: &[NameValue<'_>]) {
        let mut values = values.to_vec();
        values.sort_by_key(|value| value.value);
        for group in values.chunk_by(|first, second| first.value == second.value) {
            let names: Vec<_> = group
                .iter()
                .map(|value| c_string_prefix(value.name))
                .collect();
            self.add_value_aliases(&names, &[], group[0].value);
        }
    }

    fn find_exact(
        &self,
        kind: LookupKind,
        name: &[u8],
        out_key: Option<&mut NameKey>,
    ) -> Option<usize> {
        let handle = self.pool.find(name)?;
        let index = *self.name_map.get(&(kind, handle))?;
        if let Some(key) = out_key {
            *key = NameKey {
                kind,
                name_index: Some(handle),
            };
        }
        Some(index)
    }

    pub fn find_target_by_name(
        &self,
        kind: LookupKind,
        name: &[u8],
        mut out_key: Option<&mut NameKey>,
    ) -> Option<usize> {
        if let Some(index) = self.find_exact(kind, name, out_key.as_deref_mut()) {
            return Some(index);
        }
        if kind == LookupKind::OPTION {
            let mut sizes = self.prefix_sizes;
            while sizes != 0 {
                let size = calc_msb32(sizes) as usize;
                if size < name.len()
                    && let Some(index) =
                        self.find_exact(kind, &name[..size], out_key.as_deref_mut())
                    && self.options[index].flags & (CAN_PREFIX | IS_PREFIX) != 0
                {
                    return Some(index);
                }
                sizes &= !(1 << size);
            }
        }
        None
    }

    pub fn find_target_by_user_value(&self, kind: LookupKind, value: UserValue) -> Option<usize> {
        self.user_values.get(&(kind, value)).copied()
    }

    pub fn find_category_by_name(&self, name: &[u8]) -> Option<usize> {
        self.find_target_by_name(LookupKind::CATEGORY, name, None)
    }

    pub fn find_option_by_name(&self, name: &[u8]) -> Option<usize> {
        self.find_target_by_name(LookupKind::OPTION, name, None)
    }

    pub fn find_value_by_name(&self, category: usize, name: &[u8]) -> Option<usize> {
        self.find_target_by_name(LookupKind::category(category), name, None)
    }

    pub fn find_category_by_user_value(&self, value: UserValue) -> Option<usize> {
        self.find_target_by_user_value(LookupKind::CATEGORY, value)
    }

    pub fn find_option_by_user_value(&self, value: UserValue) -> Option<usize> {
        self.find_target_by_user_value(LookupKind::OPTION, value)
    }

    pub fn find_value_by_user_value(&self, category: usize, value: UserValue) -> Option<usize> {
        self.find_target_by_user_value(LookupKind::category(category), value)
    }

    pub fn find_option_by_category_user_value(
        &self,
        value: UserValue,
        name: &[u8],
    ) -> Option<usize> {
        self.find_value_by_name(self.find_category_by_user_value(value)?, name)
    }

    pub fn find_category_by_case_insensitive_name(&self, name: &[u8]) -> Option<usize> {
        self.categories
            .iter()
            .position(|category| category.name.eq_ignore_ascii_case(name))
    }

    pub fn options_for_category(&self, index: usize) -> &[CommandOption] {
        &self.options[self.categories[index].options.clone()]
    }

    pub fn append_category_option_names<'a>(&'a self, category: usize, out: &mut Vec<&'a [u8]>) {
        for option in self.options_for_category(category) {
            out.extend(split_delimited(&option.names, b','));
        }
    }

    pub fn category_option_names(&self, category: usize) -> Vec<&[u8]> {
        let mut names = Vec::new();
        self.append_category_option_names(category, &mut names);
        names
    }

    pub fn split_usage<'a>(&self, usage: &'a [u8], output: &mut Vec<&'a [u8]>) {
        let mut cursor = 0;
        while let Some(offset) = usage
            .get(cursor..)
            .and_then(|rest| rest.iter().position(|&byte| byte == b'<'))
        {
            let begin = cursor + offset + 1;
            cursor = begin;
            while usage
                .get(cursor)
                .is_some_and(|&byte| is_alpha_or_digit(byte) || matches!(byte, b'-' | b'_'))
            {
                cursor += 1;
            }
            if usage.get(cursor) == Some(&b'>') {
                let name = &usage[begin..cursor];
                if self.find_category_by_name(name).is_some() {
                    output.push(name);
                }
            }
            cursor += 1;
        }
    }

    pub fn find_category_indices_from_usage(&self, usage: &[u8], output: &mut Vec<usize>) {
        let mut names = Vec::new();
        self.split_usage(usage, &mut names);
        for name in names {
            if let Some(index) = self.find_category_by_name(name)
                && !output.contains(&index)
            {
                output.push(index);
            }
        }
    }

    pub fn option_count_for_category_in_range(
        &self,
        category: usize,
        range: Range<UserValue>,
    ) -> usize {
        self.options_for_category(category)
            .iter()
            .filter(|option| {
                option.user_value != INVALID_USER_VALUE && range.contains(&option.user_value)
            })
            .count()
    }

    pub fn option_count_in_range(&self, kind: LookupKind, range: Range<UserValue>) -> usize {
        if kind == LookupKind::CATEGORY {
            return self
                .categories
                .iter()
                .filter(|category| {
                    category.user_value != INVALID_USER_VALUE
                        && range.contains(&category.user_value)
                })
                .count();
        }
        if kind == LookupKind::OPTION {
            return self
                .categories
                .iter()
                .enumerate()
                .filter(|(_, category)| category.kind == CategoryKind::Option)
                .map(|(index, _)| self.option_count_for_category_in_range(index, range.clone()))
                .sum();
        }
        usize::try_from(kind.0).ok().map_or(0, |category| {
            self.option_count_for_category_in_range(category, range)
        })
    }

    pub fn has_contiguous_user_value_range(
        &self,
        kind: LookupKind,
        range: Range<UserValue>,
    ) -> bool {
        let count = i64::from(range.end) - i64::from(range.start);
        debug_assert!(count >= 0);
        count <= 0 || self.option_count_in_range(kind, range) as i64 == count
    }
}
