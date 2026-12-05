// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-value.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{borrow::Cow, ops::Range, sync::Arc};

use crate::{
    json_lexer::JsonTokenType,
    json_parser::JsonListener,
    source_loc::{SourceLoc, SourceManager},
    string_escape_util::{EscapeStyle, append_unquoted},
    string_slice_pool::{Handle, StringSlicePool, Style},
};

pub type JsonKey = Handle;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum JsonKind {
    Invalid,
    Null,
    Bool,
    String,
    Integer,
    Float,
    Array,
    Object,
    CountOf,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum JsonType {
    Invalid,
    True,
    False,
    Null,
    StringLexeme,
    IntegerLexeme,
    FloatLexeme,
    IntegerValue,
    FloatValue,
    StringValue,
    StringRepresentation,
    Array,
    Object,
    CountOf,
}

impl JsonType {
    pub const fn kind(self) -> JsonKind {
        match self {
            Self::Invalid => JsonKind::Invalid,
            Self::Null => JsonKind::Null,
            Self::True | Self::False => JsonKind::Bool,
            Self::StringLexeme | Self::StringValue | Self::StringRepresentation => JsonKind::String,
            Self::IntegerLexeme | Self::IntegerValue => JsonKind::Integer,
            Self::FloatLexeme | Self::FloatValue => JsonKind::Float,
            Self::Array => JsonKind::Array,
            Self::Object => JsonKind::Object,
            Self::CountOf => panic!("JSON value type expected"),
        }
    }

    pub const fn is_lexeme(self) -> bool {
        matches!(
            self,
            Self::StringLexeme | Self::IntegerLexeme | Self::FloatLexeme
        )
    }
}

#[derive(Clone, Copy, Debug)]
enum LexemeKind {
    String,
    Integer,
    Float,
}

impl LexemeKind {
    fn value_type(self) -> JsonType {
        match self {
            Self::String => JsonType::StringLexeme,
            Self::Integer => JsonType::IntegerLexeme,
            Self::Float => JsonType::FloatLexeme,
        }
    }
}

#[derive(Clone, Debug, Default)]
enum Data {
    #[default]
    Invalid,
    Bool(bool),
    Null,
    Lexeme(LexemeKind, usize),
    Integer(i64),
    Float(f64),
    String(JsonKey),
    PersistentString(Arc<[u8]>),
    Array(usize),
    Object(usize),
}

#[derive(Clone, Debug, Default)]
pub struct JsonValue {
    data: Data,
    pub location: SourceLoc,
}

impl JsonValue {
    fn new(data: Data, location: SourceLoc) -> Self {
        Self { data, location }
    }

    pub fn integer(value: i64, location: SourceLoc) -> Self {
        Self::new(Data::Integer(value), location)
    }

    pub fn float(value: f64, location: SourceLoc) -> Self {
        Self::new(Data::Float(value), location)
    }

    pub fn null(location: SourceLoc) -> Self {
        Self::new(Data::Null, location)
    }

    pub fn boolean(value: bool, location: SourceLoc) -> Self {
        Self::new(Data::Bool(value), location)
    }

    pub fn lexeme(kind: JsonType, location: SourceLoc, length: usize) -> Self {
        let lexeme_kind = match kind {
            JsonType::StringLexeme => LexemeKind::String,
            JsonType::IntegerLexeme => LexemeKind::Integer,
            JsonType::FloatLexeme => LexemeKind::Float,
            _ => panic!("expected a JSON lexeme type"),
        };
        Self::new(Data::Lexeme(lexeme_kind, length), location)
    }

    pub fn empty_array(location: SourceLoc) -> Self {
        Self::new(Data::Array(0), location)
    }

    pub fn empty_object(location: SourceLoc) -> Self {
        Self::new(Data::Object(0), location)
    }

    pub fn invalid(location: SourceLoc) -> Self {
        Self::new(Data::Invalid, location)
    }

    pub fn value_type(&self) -> JsonType {
        match self.data {
            Data::Invalid => JsonType::Invalid,
            Data::Bool(true) => JsonType::True,
            Data::Bool(false) => JsonType::False,
            Data::Null => JsonType::Null,
            Data::Lexeme(kind, _) => kind.value_type(),
            Data::Integer(_) => JsonType::IntegerValue,
            Data::Float(_) => JsonType::FloatValue,
            Data::String(_) => JsonType::StringValue,
            Data::PersistentString(_) => JsonType::StringRepresentation,
            Data::Array(_) => JsonType::Array,
            Data::Object(_) => JsonType::Object,
        }
    }

    pub fn kind(&self) -> JsonKind {
        self.value_type().kind()
    }

    pub fn as_bool(&self) -> bool {
        match self.data {
            Data::Null => false,
            Data::Bool(value) => value,
            Data::Integer(value) => value != 0,
            Data::Float(value) => value != 0.0,
            _ => panic!("JSON value cannot be converted directly to a boolean"),
        }
    }

    pub fn as_integer(&self) -> i64 {
        match self.data {
            Data::Null => 0,
            Data::Bool(value) => {
                if value {
                    1
                } else {
                    0
                }
            }
            Data::Integer(value) => value,
            Data::Float(value) => value as i64,
            _ => panic!("JSON value cannot be converted directly to an integer"),
        }
    }

    pub fn as_float(&self) -> f64 {
        match self.data {
            Data::Null => 0.0,
            Data::Bool(value) => {
                if value {
                    1.0
                } else {
                    0.0
                }
            }
            Data::Integer(value) => value as f64,
            Data::Float(value) => value,
            _ => panic!("JSON value cannot be converted directly to a float"),
        }
    }

    pub fn is_object_like(&self) -> bool {
        matches!(self.data, Data::Array(_) | Data::Object(_))
    }

    pub fn is_valid(&self) -> bool {
        !matches!(self.data, Data::Invalid)
    }

    fn range_index(&self) -> Option<usize> {
        match self.data {
            Data::Array(index) | Data::Object(index) => Some(index),
            _ => None,
        }
    }

    pub fn needs_destroy(&self) -> bool {
        self.range_index().is_some_and(|index| index != 0)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_default(&self) -> bool {
        !self.is_valid()
    }
}

#[derive(Clone, Debug)]
pub struct JsonKeyValue {
    pub key: JsonKey,
    pub key_location: SourceLoc,
    pub value: JsonValue,
}

impl Default for JsonKeyValue {
    fn default() -> Self {
        Self::new(Handle::NULL, JsonValue::default(), SourceLoc::default())
    }
}

impl JsonKeyValue {
    pub fn new(key: JsonKey, value: JsonValue, key_location: SourceLoc) -> Self {
        Self {
            key,
            key_location,
            value,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_valid(&self) -> bool {
        self.value.is_valid()
    }
}

#[derive(Clone, Debug, Default)]
pub struct PersistentJsonValue(JsonValue);

impl PersistentJsonValue {
    pub fn new(value: &JsonValue, container: Option<&JsonContainer>) -> Self {
        let data = match value.data {
            Data::String(_) | Data::Lexeme(LexemeKind::String, _) => {
                let container = container.expect("pooled strings require their JSON container");
                Data::PersistentString(Arc::from(container.get_transient_string(value).as_ref()))
            }
            Data::Lexeme(LexemeKind::Integer, _) => Data::Integer(
                container
                    .expect("integer lexeme requires its source")
                    .as_integer(value),
            ),
            Data::Lexeme(LexemeKind::Float, _) => Data::Float(
                container
                    .expect("float lexeme requires its source")
                    .as_float(value),
            ),
            Data::Array(_) | Data::Object(_) => panic!("expected a simple JSON value"),
            _ => value.data.clone(),
        };
        Self(JsonValue::new(data, value.location))
    }

    pub fn at_location(
        value: &JsonValue,
        container: Option<&JsonContainer>,
        location: SourceLoc,
    ) -> Self {
        let mut persistent = Self::new(value, container);
        persistent.0.location = location;
        persistent
    }

    pub fn value(&self) -> &JsonValue {
        &self.0
    }

    pub fn string(&self) -> &[u8] {
        if let Data::PersistentString(bytes) = &self.0.data {
            bytes
        } else {
            panic!("expected a persistent JSON string")
        }
    }

    pub fn set(&mut self, value: &JsonValue, container: Option<&JsonContainer>) {
        *self = Self::new(value, container);
    }

    pub fn set_string(&mut self, bytes: &[u8], location: SourceLoc) {
        self.0 = JsonValue::new(Data::PersistentString(Arc::from(bytes)), location);
    }
}

impl PartialEq for PersistentJsonValue {
    fn eq(&self, other: &Self) -> bool {
        if std::ptr::eq(self, other) {
            return true;
        }
        if self.0.location != other.0.location || self.0.value_type() != other.0.value_type() {
            return false;
        }
        match (&self.0.data, &other.0.data) {
            (Data::Invalid | Data::Bool(_) | Data::Null, _) => true,
            (Data::Integer(a), Data::Integer(b)) => a == b,
            (Data::Float(a), Data::Float(b)) => a == b,
            (Data::PersistentString(a), Data::PersistentString(b)) => a == b,
            _ => unreachable!("persistent values store only simple JSON data"),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RangeKind {
    Empty,
    Destroyed,
    Array,
    Object,
}

#[derive(Clone, Copy)]
struct ValueRange {
    kind: RangeKind,
    start: usize,
    count: usize,
    capacity: usize,
}

impl ValueRange {
    fn new(kind: RangeKind, start: usize, count: usize) -> Self {
        Self {
            kind,
            start,
            count,
            capacity: count,
        }
    }

    fn occupied(self) -> Range<usize> {
        self.start..self.start + self.count
    }

    fn active(self) -> bool {
        matches!(self.kind, RangeKind::Array | RangeKind::Object)
    }

    fn push<T: Clone>(&mut self, list: &mut Vec<T>, value: T) {
        if self.count < self.capacity {
            list[self.start + self.count] = value;
        } else {
            if self.start + self.capacity != list.len() {
                let new_start = list.len();
                list.extend_from_within(self.occupied());
                self.start = new_start;
            }
            list.push(value);
            self.capacity += 1;
        }
        self.count += 1;
    }
}

pub struct JsonContainer {
    source_manager: Option<SourceManager>,
    strings: StringSlicePool,
    ranges: Vec<ValueRange>,
    free_ranges: Vec<usize>,
    array_values: Vec<JsonValue>,
    object_values: Vec<JsonKeyValue>,
}

impl JsonContainer {
    pub fn new(source_manager: Option<SourceManager>) -> Self {
        Self {
            source_manager,
            strings: StringSlicePool::new(Style::Default),
            ranges: vec![ValueRange::new(RangeKind::Empty, 0, 0)],
            free_ranges: Vec::new(),
            array_values: Vec::new(),
            object_values: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.strings.clear();
        self.ranges.truncate(1);
        self.free_ranges.clear();
        self.array_values.clear();
        self.object_values.clear();
    }

    pub fn source_manager(&self) -> Option<&SourceManager> {
        self.source_manager.as_ref()
    }

    pub fn set_source_manager(&mut self, manager: Option<SourceManager>) {
        self.source_manager = manager;
    }

    pub fn strings_mut(&mut self) -> &mut StringSlicePool {
        &mut self.strings
    }

    fn add_range(&mut self, kind: RangeKind, start: usize, count: usize) -> usize {
        let range = ValueRange::new(kind, start, count);
        if let Some(index) = self.free_ranges.pop() {
            self.ranges[index] = range;
            index
        } else {
            let index = self.ranges.len();
            self.ranges.push(range);
            index
        }
    }

    pub fn create_array(&mut self, values: &[JsonValue], location: SourceLoc) -> JsonValue {
        if values.is_empty() {
            return JsonValue::empty_array(location);
        }
        let range = self.add_range(RangeKind::Array, self.array_values.len(), values.len());
        self.array_values.extend_from_slice(values);
        JsonValue::new(Data::Array(range), location)
    }

    pub fn create_object(&mut self, values: &[JsonKeyValue], location: SourceLoc) -> JsonValue {
        if values.is_empty() {
            return JsonValue::empty_object(location);
        }
        let range = self.add_range(RangeKind::Object, self.object_values.len(), values.len());
        self.object_values.extend_from_slice(values);
        JsonValue::new(Data::Object(range), location)
    }

    pub fn create_string(&mut self, bytes: &[u8], location: SourceLoc) -> JsonValue {
        JsonValue::new(Data::String(self.get_key(bytes)), location)
    }

    pub fn get_key(&mut self, bytes: &[u8]) -> JsonKey {
        self.strings.add(bytes)
    }

    pub fn find_key(&self, bytes: &[u8]) -> JsonKey {
        self.strings.find(bytes).unwrap_or(Handle::NULL)
    }

    pub fn get_string_from_key(&self, key: JsonKey) -> &[u8] {
        self.strings.get(key).unwrap_or_default()
    }

    pub fn get_array(&self, value: &JsonValue) -> &[JsonValue] {
        &self.array_values[self.array_range(value)]
    }

    pub fn get_array_mut(&mut self, value: &JsonValue) -> &mut [JsonValue] {
        let range = self.array_range(value);
        &mut self.array_values[range]
    }

    fn array_range(&self, value: &JsonValue) -> Range<usize> {
        let Data::Array(index) = value.data else {
            panic!("expected a JSON array");
        };
        self.ranges[index].occupied()
    }

    pub fn get_object(&self, value: &JsonValue) -> &[JsonKeyValue] {
        &self.object_values[self.object_range(value)]
    }

    pub fn get_object_mut(&mut self, value: &JsonValue) -> &mut [JsonKeyValue] {
        let range = self.object_range(value);
        &mut self.object_values[range]
    }

    fn object_range(&self, value: &JsonValue) -> Range<usize> {
        let Data::Object(index) = value.data else {
            panic!("expected a JSON object");
        };
        self.ranges[index].occupied()
    }

    pub fn get_at(&mut self, array: &JsonValue, index: usize) -> &mut JsonValue {
        &mut self.get_array_mut(array)[index]
    }

    pub fn add_to_array(&mut self, array: &mut JsonValue, value: JsonValue) {
        let Data::Array(ref mut index) = array.data else {
            panic!("expected a JSON array");
        };
        if *index == 0 {
            *index = self.add_range(RangeKind::Array, self.array_values.len(), 1);
            self.array_values.push(value);
        } else {
            self.ranges[*index].push(&mut self.array_values, value);
        }
    }

    pub fn find_object_index(&self, object: &JsonValue, key: JsonKey) -> Option<usize> {
        self.get_object(object)
            .iter()
            .position(|pair| pair.key == key)
    }

    pub fn find_object_value(&self, object: &JsonValue, key: JsonKey) -> JsonValue {
        self.find_object_index(object, key)
            .map_or_else(JsonValue::default, |index| {
                self.get_object(object)[index].value.clone()
            })
    }

    pub fn find_key_global_index(&self, object: &JsonValue, key: JsonKey) -> Option<usize> {
        self.object_range(object)
            .find(|&index| self.object_values[index].key == key)
    }

    pub fn find_spelling_global_index(&self, object: &JsonValue, bytes: &[u8]) -> Option<usize> {
        self.strings
            .find(bytes)
            .and_then(|key| self.find_key_global_index(object, key))
    }

    pub fn set_key_value(
        &mut self,
        object: &mut JsonValue,
        key: JsonKey,
        value: JsonValue,
        location: SourceLoc,
    ) {
        let pair = JsonKeyValue::new(key, value, location);
        if let Data::Object(index) = object.data {
            if index == 0 {
                let index = self.add_range(RangeKind::Object, self.object_values.len(), 1);
                object.data = Data::Object(index);
                self.object_values.push(pair);
            } else if let Some(global) = self.find_key_global_index(object, key) {
                self.object_values[global] = pair;
            } else {
                self.ranges[index].push(&mut self.object_values, pair);
            }
        } else {
            panic!("expected a JSON object")
        }
    }
}

fn parse_integer(bytes: &[u8]) -> Option<i64> {
    let negative = bytes.first() == Some(&b'-');
    let digits = match bytes.first() {
        Some(b'-' | b'+') => &bytes[1..],
        _ => bytes,
    };
    let hexadecimal = digits
        .strip_prefix(b"0x")
        .or_else(|| digits.strip_prefix(b"0X"));
    let Some(hex_digits) = hexadecimal else {
        return std::str::from_utf8(bytes).ok()?.parse().ok();
    };
    let magnitude = u64::from_str_radix(std::str::from_utf8(hex_digits).ok()?, 16).ok()?;
    if negative && magnitude == 1 << 63 {
        Some(i64::MIN)
    } else {
        let value = i64::try_from(magnitude).ok()?;
        Some(if negative { -value } else { value })
    }
}

fn parse_float(bytes: &[u8]) -> f64 {
    let mut terminated = Vec::with_capacity(bytes.len() + 1);
    terminated.extend_from_slice(bytes);
    terminated.push(0);
    // SAFETY: the temporary byte buffer is NUL terminated and not retained by atof.
    unsafe { libc::atof(terminated.as_ptr().cast()) }
}

fn decode_quoted_string(bytes: &[u8]) -> Vec<u8> {
    let handler = EscapeStyle::Json.handler().expect("JSON escape handler");
    let mut decoded = Vec::new();
    let _ = append_unquoted(handler, bytes, &mut decoded);
    decoded
}

impl JsonContainer {
    pub fn get_lexeme(&self, value: &JsonValue) -> Vec<u8> {
        let Data::Lexeme(_, length) = value.data else {
            panic!("expected a JSON lexeme");
        };
        let manager = self
            .source_manager
            .as_ref()
            .expect("lexeme requires a source manager");
        let Some(view) = manager.find_source_view(value.location) else {
            return Vec::new();
        };
        let view = view.read().unwrap();
        let start = view
            .range()
            .offset_of(value.location)
            .expect("lexeme within source view") as usize;
        let content = view.content().expect("JSON source content");
        content[start..start + length].to_vec()
    }

    pub fn get_transient_string<'a>(&'a self, value: &'a JsonValue) -> Cow<'a, [u8]> {
        match &value.data {
            Data::PersistentString(bytes) => Cow::Borrowed(bytes),
            Data::String(key) => Cow::Borrowed(self.get_string_from_key(*key)),
            Data::Lexeme(LexemeKind::String, _) => {
                Cow::Owned(decode_quoted_string(&self.get_lexeme(value)))
            }
            Data::Null => Cow::Borrowed(&[]),
            _ => panic!("expected a JSON string"),
        }
    }

    pub fn get_string<'a>(&'a mut self, value: &'a JsonValue) -> &'a [u8] {
        match &value.data {
            Data::PersistentString(bytes) => bytes,
            Data::String(key) => self.get_string_from_key(*key),
            Data::Lexeme(LexemeKind::String, _) => {
                let key = self.get_string_key(value);
                self.get_string_from_key(key)
            }
            Data::Null => &[],
            _ => panic!("expected a JSON string"),
        }
    }

    pub fn get_string_key(&mut self, value: &JsonValue) -> JsonKey {
        if let Data::String(key) = value.data {
            return key;
        }
        let bytes = self.get_transient_string(value).into_owned();
        self.get_key(&bytes)
    }

    pub fn as_bool(&self, value: &JsonValue) -> bool {
        match value.data {
            Data::Lexeme(LexemeKind::Integer, _) => self.as_integer(value) != 0,
            Data::Lexeme(LexemeKind::Float, _) => self.as_float(value) != 0.0,
            Data::Lexeme(LexemeKind::String, _) => {
                let string = self.get_transient_string(value);
                string.eq_ignore_ascii_case(b"true") || string.as_ref() == b"1"
            }
            _ => value.as_bool(),
        }
    }

    pub fn as_integer(&self, value: &JsonValue) -> i64 {
        match value.data {
            Data::Lexeme(LexemeKind::Integer, _) => {
                parse_integer(&self.get_lexeme(value)).expect("integer JSON lexeme")
            }
            Data::Lexeme(LexemeKind::Float, _) => self.as_float(value) as i64,
            _ => value.as_integer(),
        }
    }

    pub fn as_float(&self, value: &JsonValue) -> f64 {
        match value.data {
            Data::Lexeme(LexemeKind::Integer, _) => self.as_integer(value) as f64,
            Data::Lexeme(LexemeKind::Float, _) => parse_float(&self.get_lexeme(value)),
            _ => value.as_float(),
        }
    }

    pub fn as_value(&mut self, value: &JsonValue) -> JsonValue {
        let data = match value.data {
            Data::Lexeme(LexemeKind::String, _) => Data::String(self.get_string_key(value)),
            Data::Lexeme(LexemeKind::Integer, _) => Data::Integer(self.as_integer(value)),
            Data::Lexeme(LexemeKind::Float, _) => Data::Float(self.as_float(value)),
            _ => value.data.clone(),
        };
        JsonValue::new(data, value.location)
    }

    fn detached_value(&mut self, value: &JsonValue) -> JsonValue {
        let mut detached = self.as_value(value);
        detached.location = SourceLoc::default();
        detached
    }

    pub fn clear_source_manager_dependency(&mut self, roots: &mut [JsonValue]) {
        for root in roots {
            *root = self.detached_value(root);
        }
        for range_index in 1..self.ranges.len() {
            let range = self.ranges[range_index];
            match range.kind {
                RangeKind::Array => {
                    for index in range.occupied() {
                        self.array_values[index] =
                            self.detached_value(&self.array_values[index].clone());
                    }
                }
                RangeKind::Object => {
                    for index in range.occupied() {
                        let pair = &self.object_values[index];
                        self.object_values[index] = JsonKeyValue::new(
                            pair.key,
                            self.detached_value(&pair.value.clone()),
                            SourceLoc::default(),
                        );
                    }
                }
                RangeKind::Empty | RangeKind::Destroyed => {}
            }
        }
        self.source_manager = None;
    }
}

impl JsonContainer {
    pub fn remove_key(&mut self, object: &JsonValue, key: JsonKey) -> bool {
        if let Some(index) = self.find_key_global_index(object, key) {
            self.remove_global_key(object, index);
            true
        } else {
            false
        }
    }

    pub fn remove_spelling(&mut self, object: &JsonValue, bytes: &[u8]) -> bool {
        if let Some(index) = self.find_spelling_global_index(object, bytes) {
            self.remove_global_key(object, index);
            true
        } else {
            false
        }
    }

    fn remove_global_key(&mut self, object: &JsonValue, global: usize) {
        let Data::Object(index) = object.data else {
            unreachable!("only JSON objects have keys");
        };
        let range = &mut self.ranges[index];
        // Match the pinned container's index arithmetic for relocated objects.
        let local = global + range.start;
        if local < range.count - 1 {
            self.object_values[range.start + local..range.start + range.count].rotate_left(1);
        }
        range.count -= 1;
    }

    fn destroy_range(&mut self, index: usize) {
        let range = &mut self.ranges[index];
        let range_end = range.start + range.capacity;
        match range.kind {
            RangeKind::Array if range_end == self.array_values.len() => {
                self.array_values.truncate(range.start);
            }
            RangeKind::Object if range_end == self.object_values.len() => {
                self.object_values.truncate(range.start);
            }
            _ => {}
        }
        range.kind = RangeKind::Destroyed;
        self.free_ranges.push(index);
    }

    pub fn destroy(&mut self, value: &mut JsonValue) {
        if let Some(index) = value.range_index().filter(|&index| index != 0) {
            self.destroy_range(index);
        }
        value.data = Data::Invalid;
    }

    pub fn destroy_recursively(&mut self, value: &mut JsonValue) {
        let mut ranges = Vec::new();
        self.collect_for_destroy(value, &mut ranges);
        value.data = Data::Invalid;
        while let Some(children) = ranges.pop() {
            for child in &children {
                self.collect_for_destroy(child, &mut ranges);
            }
        }
    }

    fn collect_for_destroy(&mut self, value: &JsonValue, ranges: &mut Vec<Vec<JsonValue>>) {
        let Some(index) = value
            .range_index()
            .filter(|&index| self.ranges[index].active())
        else {
            return;
        };
        let children = match self.ranges[index].kind {
            RangeKind::Array => self.get_array(value).to_vec(),
            RangeKind::Object => self
                .get_object(value)
                .iter()
                .map(|pair| pair.value.clone())
                .collect(),
            _ => unreachable!("active JSON range stores an array or object"),
        };
        ranges.push(children);
        self.destroy_range(index);
    }

    pub fn are_keys_unique(pairs: &[JsonKeyValue]) -> bool {
        pairs.iter().enumerate().skip(1).all(|(index, pair)| {
            pairs[..index - 1]
                .iter()
                .all(|previous| previous.key != pair.key)
        })
    }

    pub fn strings_equal(&self, value: &JsonValue, bytes: &[u8]) -> bool {
        value.kind() == JsonKind::String && self.get_transient_string(value).as_ref() == bytes
    }

    pub fn arrays_equal(&mut self, a: &[JsonValue], b: &[JsonValue]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(left, right)| self.are_equal(left, right))
    }

    pub fn objects_equal(&mut self, a: &[JsonKeyValue], b: &[JsonKeyValue]) -> bool {
        if a.len() != b.len() {
            return false;
        }
        if a.len() <= 1 || a.iter().zip(b).all(|(left, right)| left.key == right.key) {
            return self.ordered_objects_equal(a, b);
        }
        let mut a = a.to_vec();
        let mut b = b.to_vec();
        a.sort_unstable_by_key(|pair| pair.key.index());
        b.sort_unstable_by_key(|pair| pair.key.index());
        self.ordered_objects_equal(&a, &b)
    }

    fn ordered_objects_equal(&mut self, a: &[JsonKeyValue], b: &[JsonKeyValue]) -> bool {
        a.iter()
            .zip(b)
            .all(|(left, right)| left.key == right.key && self.are_equal(&left.value, &right.value))
    }

    pub fn are_equal(&mut self, a: &JsonValue, b: &JsonValue) -> bool {
        if std::ptr::eq(a, b) {
            return true;
        }
        match (&a.data, &b.data) {
            (Data::Bool(left), Data::Bool(right)) => left == right,
            (Data::Null, Data::Null) => true,
            (Data::Integer(left), Data::Integer(right)) => left == right,
            (Data::Float(left), Data::Float(right)) => left == right,
            (Data::String(left), Data::String(right)) => left == right,
            (Data::PersistentString(left), Data::PersistentString(right)) => left == right,
            (Data::Lexeme(LexemeKind::String, _), Data::Lexeme(LexemeKind::String, _)) => {
                self.get_lexeme(a) == self.get_lexeme(b)
                    || self.get_string_key(a) == self.get_string_key(b)
            }
            (Data::Array(left), Data::Array(right)) => {
                left == right
                    || self.arrays_equal(&self.get_array(a).to_vec(), &self.get_array(b).to_vec())
            }
            (Data::Object(left), Data::Object(right)) => {
                left == right
                    || self
                        .objects_equal(&self.get_object(a).to_vec(), &self.get_object(b).to_vec())
            }
            _ if a.kind() == b.kind() => match a.kind() {
                JsonKind::String => self.get_string_key(a) == self.get_string_key(b),
                JsonKind::Integer => self.as_integer(a) == self.as_integer(b),
                JsonKind::Float => self.as_float(a) == self.as_float(b),
                _ => false,
            },
            _ => false,
        }
    }

    pub fn traverse_recursively(&self, value: &JsonValue, listener: &mut dyn JsonListener) {
        let location = value.location;
        match value.data {
            Data::Bool(value) => listener.add_bool_value(value, location),
            Data::Null => listener.add_null_value(location),
            Data::Integer(value) => listener.add_integer_value(value, location),
            Data::Float(value) => listener.add_float_value(value, location),
            Data::String(key) => listener.add_string_value(self.get_string_from_key(key), location),
            Data::PersistentString(ref bytes) => listener.add_string_value(bytes, location),
            Data::Lexeme(kind, _) => {
                let token = match kind {
                    LexemeKind::String => JsonTokenType::StringLiteral,
                    LexemeKind::Integer => JsonTokenType::IntegerLiteral,
                    LexemeKind::Float => JsonTokenType::FloatLiteral,
                };
                listener.add_lexeme_value(token, &self.get_lexeme(value), location);
            }
            Data::Array(_) => {
                listener.start_array(location);
                for child in self.get_array(value) {
                    self.traverse_recursively(child, listener);
                }
                listener.end_array(SourceLoc::default());
            }
            Data::Object(_) => {
                listener.start_object(location);
                for pair in self.get_object(value) {
                    listener
                        .add_unquoted_key(self.get_string_from_key(pair.key), pair.key_location);
                    self.traverse_recursively(&pair.value, listener);
                }
                listener.end_object(SourceLoc::default());
            }
            Data::Invalid => panic!("invalid JSON values cannot be emitted"),
        }
    }
}

enum BuildFrame {
    Array {
        location: SourceLoc,
        values: Vec<JsonValue>,
    },
    Object {
        location: SourceLoc,
        pairs: Vec<JsonKeyValue>,
        key: Option<(JsonKey, SourceLoc)>,
    },
}

pub const CONVERT_LEXEMES: u32 = 0x01;

pub struct JsonBuilder<'a> {
    container: &'a mut JsonContainer,
    flags: u32,
    root: JsonValue,
    stack: Vec<BuildFrame>,
}

impl<'a> JsonBuilder<'a> {
    pub fn new(container: &'a mut JsonContainer, flags: u32) -> Self {
        Self {
            container,
            flags,
            root: JsonValue::default(),
            stack: Vec::new(),
        }
    }

    pub fn root(&self) -> &JsonValue {
        &self.root
    }

    pub fn reset(&mut self) {
        self.root.reset();
        self.stack.clear();
    }

    fn add(&mut self, value: JsonValue) {
        assert!(value.is_valid());
        match self.stack.last_mut() {
            None => {
                assert!(!self.root.is_valid());
                self.root = value;
            }
            Some(BuildFrame::Array { values, .. }) => values.push(value),
            Some(BuildFrame::Object { pairs, key, .. }) => {
                let (name, location) = key.take().expect("an object value follows its key");
                let pair = JsonKeyValue::new(name, value, location);
                if let Some(prior) = pairs.iter_mut().find(|prior| prior.key == name) {
                    *prior = pair;
                } else {
                    pairs.push(pair);
                }
            }
        }
    }
}

impl JsonListener for JsonBuilder<'_> {
    fn start_object(&mut self, location: SourceLoc) {
        self.stack.push(BuildFrame::Object {
            location,
            pairs: Vec::new(),
            key: None,
        });
    }

    fn end_object(&mut self, _: SourceLoc) {
        let Some(BuildFrame::Object {
            location, pairs, ..
        }) = self.stack.pop()
        else {
            panic!("closing JSON object requires an open object");
        };
        let object = self.container.create_object(&pairs, location);
        self.add(object);
    }

    fn start_array(&mut self, location: SourceLoc) {
        self.stack.push(BuildFrame::Array {
            location,
            values: Vec::new(),
        });
    }

    fn end_array(&mut self, _: SourceLoc) {
        let Some(BuildFrame::Array { location, values }) = self.stack.pop() else {
            panic!("closing JSON array requires an open array");
        };
        let array = self.container.create_array(&values, location);
        self.add(array);
    }

    fn add_quoted_key(&mut self, key: &[u8], location: SourceLoc) {
        self.add_unquoted_key(&decode_quoted_string(key), location);
    }

    fn add_unquoted_key(&mut self, name: &[u8], location: SourceLoc) {
        let Some(BuildFrame::Object { key, .. }) = self.stack.last_mut() else {
            panic!("JSON keys belong to objects");
        };
        assert!(key.is_none());
        *key = Some((self.container.get_key(name), location));
    }

    fn add_lexeme_value(&mut self, kind: JsonTokenType, bytes: &[u8], location: SourceLoc) {
        let value_type = match kind {
            JsonTokenType::True => return self.add_bool_value(true, location),
            JsonTokenType::False => return self.add_bool_value(false, location),
            JsonTokenType::Null => return self.add_null_value(location),
            JsonTokenType::IntegerLiteral => JsonType::IntegerLexeme,
            JsonTokenType::FloatLiteral => JsonType::FloatLexeme,
            JsonTokenType::StringLiteral => JsonType::StringLexeme,
            _ => panic!("expected a JSON value lexeme"),
        };
        if self.flags & CONVERT_LEXEMES != 0 {
            match value_type {
                JsonType::IntegerLexeme => self.add_integer_value(
                    parse_integer(bytes).expect("integer JSON lexeme"),
                    location,
                ),
                JsonType::FloatLexeme => self.add_float_value(parse_float(bytes), location),
                JsonType::StringLexeme => {
                    self.add_string_value(&decode_quoted_string(bytes), location)
                }
                _ => unreachable!("unsupported JSON lexeme type"),
            }
        } else {
            assert!(location.is_valid());
            self.add(JsonValue::lexeme(value_type, location, bytes.len()));
        }
    }

    fn add_integer_value(&mut self, value: i64, location: SourceLoc) {
        self.add(JsonValue::integer(value, location));
    }

    fn add_float_value(&mut self, value: f64, location: SourceLoc) {
        self.add(JsonValue::float(value, location));
    }

    fn add_bool_value(&mut self, value: bool, location: SourceLoc) {
        self.add(JsonValue::boolean(value, location));
    }

    fn add_string_value(&mut self, value: &[u8], location: SourceLoc) {
        let string = self.container.create_string(value, location);
        self.add(string);
    }

    fn add_null_value(&mut self, location: SourceLoc) {
        self.add(JsonValue::null(location));
    }
}
