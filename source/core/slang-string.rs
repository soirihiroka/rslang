// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: (Apache-2.0 WITH LLVM-exception) AND MIT
// Ported from source/core/slang-string.{h,cpp} at Slang
// 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    char_encode::{Encoding, encode_utf8_point},
    char_util::is_horizontal_whitespace,
    source_loc::c_string_prefix,
};
use std::{
    cmp::Ordering,
    ffi::CStr,
    io::Write,
    mem::size_of_val,
    ops::{Add, Deref, DerefMut, Range},
    ptr,
    sync::Arc,
};

#[cfg(target_env = "msvc")]
#[link(name = "legacy_stdio_definitions")]
unsafe extern "C" {
    #[link_name = "sprintf_s"]
    fn print_float(
        buffer: *mut libc::c_char,
        size: usize,
        format: *const libc::c_char,
        ...
    ) -> libc::c_int;
}
#[cfg(not(target_env = "msvc"))]
use libc::snprintf as print_float;
#[cfg(windows)]
unsafe extern "C" {
    #[link_name = "_stricmp"]
    fn compare_icase(left: *const libc::c_char, right: *const libc::c_char) -> libc::c_int;
}
#[cfg(not(windows))]
use libc::strcasecmp as compare_icase;

// Slang's in-process byte hash from external/unordered_dense 4.5.0.
// Licensed under the MIT License <http://opensource.org/licenses/MIT>.
// SPDX-License-Identifier: MIT
// Copyright (c) 2022-2024 Martin Leitner-Ankerl <martin.ankerl@gmail.com>
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
pub fn hash_code(data: &[u8]) -> u64 {
    const S: [u64; 4] = [
        0xa0761d6478bd642f,
        0xe7037ed1a0b428db,
        0x8ebc6af09c88c6e3,
        0x589965cc75374cc3,
    ];
    fn mix(x: u64, y: u64) -> u64 {
        let p = u128::from(x) * u128::from(y);
        p as u64 ^ (p >> 64) as u64
    }
    let len = data.len();
    let read4 = |i: usize| u64::from(u32::from_ne_bytes(data[i..i + 4].try_into().unwrap()));
    let read8 = |i: usize| u64::from_ne_bytes(data[i..i + 8].try_into().unwrap());
    let mut seed = S[0];
    let (a, b) = match len {
        0 => (0, 0),
        1..=3 => (
            (u64::from(data[0]) << 16) | (u64::from(data[len / 2]) << 8) | u64::from(data[len - 1]),
            0,
        ),
        4..=16 => {
            let step = (len >> 3) << 2;
            (
                (read4(0) << 32) | read4(step),
                (read4(len - 4) << 32) | read4(len - 4 - step),
            )
        }
        _ => {
            let mut offset = 0;
            if len > 48 {
                let mut lanes = [seed; 3];
                while len - offset > 48 {
                    for (j, lane) in lanes.iter_mut().enumerate() {
                        let i = offset + 16 * j;
                        *lane = mix(read8(i) ^ S[j + 1], read8(i + 8) ^ *lane);
                    }
                    offset += 48;
                }
                seed = lanes[0] ^ lanes[1] ^ lanes[2];
            }
            while len - offset > 16 {
                seed = mix(read8(offset) ^ S[1], read8(offset + 8) ^ seed);
                offset += 16;
            }
            (read8(len - 16), read8(len - 8))
        }
    };
    mix(S[1] ^ len as u64, mix(a ^ S[1], b ^ seed))
}

pub fn int_to_ascii(buffer: &mut [u8], value: impl Into<i128>, radix: u32, pad_to: usize) -> usize {
    assert!((2..=36).contains(&radix));
    let value = value.into();
    let mut magnitude = value.unsigned_abs();
    let base = u128::from(radix);
    let mut count = 0;
    loop {
        buffer[count] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[(magnitude % base) as usize];
        count += 1;
        magnitude /= base;
        if magnitude == 0 {
            break;
        }
    }
    if count < pad_to {
        buffer[count..pad_to].fill(b'0');
        count = pad_to;
    }
    if value < 0 {
        buffer[count] = b'-';
        count += 1;
    }
    buffer[..count].reverse();
    buffer[count] = 0;
    count
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnownedStringSlice<'a>(pub Option<&'a [u8]>);

impl<'a> From<&'a [u8]> for UnownedStringSlice<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Self(Some(bytes))
    }
}

impl<'a> UnownedStringSlice<'a> {
    pub fn bytes(self) -> &'a [u8] {
        self.0.unwrap_or_default()
    }
    pub fn head(self, index: usize) -> Self {
        assert!(index <= self.bytes().len());
        Self(self.0.map(|s| &s[..index]))
    }
    pub fn tail(self, index: usize) -> Self {
        assert!(index <= self.bytes().len());
        Self(self.0.map(|s| &s[index..]))
    }
    pub fn substring(self, index: usize, length: usize) -> Self {
        let tail = self.tail(index);
        tail.head(length.min(tail.bytes().len()))
    }
    pub fn is_char(self, byte: u8) -> bool {
        self.bytes() == [byte]
    }
    pub fn index_of_char(self, byte: u8) -> Option<usize> {
        self.bytes().iter().position(|&b| b == byte)
    }
    pub fn contains_address(self, ptr: *const u8) -> bool {
        match self.0 {
            None => ptr.is_null(),
            Some(bytes) => ptr >= bytes.as_ptr() && ptr <= bytes.as_ptr_range().end,
        }
    }
    pub fn contains_slice(self, other: Self) -> bool {
        match other.0 {
            None => self.0.is_none(),
            Some(bytes) => {
                self.contains_address(bytes.as_ptr())
                    && self.contains_address(bytes.as_ptr_range().end)
            }
        }
    }
    pub fn index_of(self, needle: &[u8]) -> Option<usize> {
        if needle.is_empty() {
            return Some(0);
        }
        self.bytes().windows(needle.len()).position(|w| w == needle)
    }
    pub fn last_index_of(self, c: u8) -> Option<usize> {
        self.bytes().iter().rposition(|&b| b == c)
    }
    pub fn starts_with_case_insensitive(self, other: &[u8]) -> bool {
        self.bytes()
            .get(..other.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(other))
    }
    pub fn ends_with_case_insensitive(self, other: &[u8]) -> bool {
        let bytes = self.bytes();
        bytes[bytes.len().saturating_sub(other.len())..].eq_ignore_ascii_case(other)
    }
    fn trim_by(self, predicate: impl Fn(u8) -> bool, end: bool) -> Self {
        let s = self.bytes();
        let start = s.iter().take_while(|&&b| predicate(b)).count();
        let count = if end {
            s[start..]
                .iter()
                .rev()
                .take_while(|&&b| predicate(b))
                .count()
        } else {
            0
        };
        self.tail(start).head(s.len() - start - count)
    }
    pub fn trim(self) -> Self {
        self.trim_by(is_horizontal_whitespace, true)
    }
    pub fn trim_start(self) -> Self {
        self.trim_by(is_horizontal_whitespace, false)
    }
    pub fn trim_char(self, c: u8) -> Self {
        self.trim_by(|b| b == c, true)
    }
    pub fn hash_code(self) -> u64 {
        hash_code(self.bytes())
    }
}

impl Deref for UnownedStringSlice<'_> {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        self.bytes()
    }
}
impl PartialEq for UnownedStringSlice<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes() == other.bytes()
    }
}
impl Eq for UnownedStringSlice<'_> {}

pub fn compare(lhs: &[u8], rhs: &[u8]) -> i32 {
    let common = lhs.len().min(rhs.len());
    let cmp = unsafe { libc::memcmp(lhs.as_ptr().cast(), rhs.as_ptr().cast(), common) };
    if cmp == 0 {
        lhs.len().wrapping_sub(rhs.len()) as i32
    } else {
        cmp
    }
}

#[derive(Clone, Copy)]
pub struct UnownedTerminatedStringSlice<'a>(&'a [u8]);

impl Default for UnownedTerminatedStringSlice<'_> {
    fn default() -> Self {
        Self(b"\0")
    }
}

impl<'a> UnownedTerminatedStringSlice<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        assert_eq!(data.last(), Some(&0));
        Self(data)
    }
    pub fn from_c_str(value: &'a CStr) -> Self {
        Self(value.to_bytes_with_nul())
    }
    pub fn terminated(self) -> &'a [u8] {
        self.0
    }
    pub fn as_slice(self) -> UnownedStringSlice<'a> {
        UnownedStringSlice::from(&self.0[..self.0.len() - 1])
    }
}

#[derive(Debug)]
pub struct StringRepresentation {
    storage: Box<[u8]>,
    len: usize,
}

impl StringRepresentation {
    pub fn with_capacity_and_length(capacity: usize, len: usize) -> Self {
        assert!(len <= capacity);
        let size = capacity.checked_add(1).expect("string capacity overflow");
        Self {
            storage: vec![0; size].into_boxed_slice(),
            len,
        }
    }
    pub fn create(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        let mut value = Self::with_capacity_and_length(bytes.len(), 0);
        value.set_contents(bytes);
        Some(value)
    }
    pub fn create_with_reference(bytes: &[u8]) -> Option<Arc<Self>> {
        Self::create(bytes).map(Arc::new)
    }
    pub fn set_contents_from_range(&mut self, range: Range<usize>) {
        assert!(range.end <= self.len);
        self.storage.copy_within(range.clone(), 0);
        self.len = range.len();
        self.storage[self.len] = 0;
    }
    pub fn set_contents(&mut self, bytes: &[u8]) {
        assert!(bytes.len() <= self.capacity());
        self.storage[..bytes.len()].copy_from_slice(bytes);
        self.len = bytes.len();
        self.storage[self.len] = 0;
    }
    pub fn capacity(&self) -> usize {
        self.storage.len() - 1
    }
    pub fn bytes(&self) -> &[u8] {
        &self.storage[..self.len]
    }
    pub fn terminated(&self) -> &[u8] {
        &self.storage[..=self.len]
    }
    pub fn clone_with_capacity(&self, capacity: usize) -> Self {
        let mut copy = Self::with_capacity_and_length(capacity, self.len);
        copy.storage[..=self.len].copy_from_slice(self.terminated());
        copy
    }
    pub fn ensure_capacity(&mut self, required: usize) {
        if required <= self.capacity() {
            return;
        }
        let mut size = self.capacity();
        if size == 0 {
            size = 16;
        }
        while size < required {
            size = size.checked_mul(2).expect("string capacity overflow");
        }
        *self = self.clone_with_capacity(size);
    }
}

impl Clone for StringRepresentation {
    fn clone(&self) -> Self {
        self.clone_with_capacity(self.len)
    }
}

#[derive(Clone, Default, Debug)]
pub struct StringSlice {
    rep: Option<Arc<StringRepresentation>>,
    range: Range<usize>,
}

impl StringSlice {
    pub fn new(value: &SlangString, range: Range<usize>) -> Self {
        assert!(range.start <= range.end && range.end <= value.len());
        Self {
            rep: value.rep.clone(),
            range,
        }
    }
    pub fn bytes(&self) -> &[u8] {
        self.rep
            .as_ref()
            .map_or(&[], |rep| &rep.bytes()[self.range.clone()])
    }
}

impl Deref for StringSlice {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.bytes()
    }
}
impl AsRef<[u8]> for StringSlice {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

type Wide = libc::wchar_t;
const WIDE_ENCODING: Encoding = if size_of::<Wide>() == 2 {
    Encoding::Utf16
} else {
    Encoding::Utf32
};

#[derive(Clone, Debug, Default)]
pub struct OsString(Vec<Wide>);

impl OsString {
    pub fn new(units: &[Wide]) -> Self {
        let mut value = Self::default();
        value.set(units);
        value
    }
    pub fn set(&mut self, units: &[Wide]) {
        self.0 = units.to_vec();
        if !units.is_empty() {
            self.0.push(0);
        }
    }
    pub fn terminated(&self) -> &[Wide] {
        if self.0.is_empty() { &[0] } else { &self.0 }
    }
    pub fn units(&self) -> &[Wide] {
        let w = self.terminated();
        &w[..w.len() - 1]
    }
}

#[derive(Clone, Debug, Default)]
pub struct SlangString {
    rep: Option<Arc<StringRepresentation>>,
}

impl SlangString {
    pub fn new(bytes: &[u8]) -> Self {
        let mut value = Self::default();
        value.append(bytes);
        value
    }
    pub fn from_representation(rep: Option<Arc<StringRepresentation>>) -> Self {
        Self { rep }
    }
    pub fn representation(&self) -> Option<&Arc<StringRepresentation>> {
        self.rep.as_ref()
    }
    pub fn detach(&mut self) -> Option<Arc<StringRepresentation>> {
        self.rep.take()
    }
    pub fn bytes(&self) -> &[u8] {
        self.rep.as_ref().map_or(&[], |rep| rep.bytes())
    }
    pub fn len(&self) -> usize {
        self.bytes().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn capacity(&self) -> usize {
        self.rep.as_ref().map_or(0, |r| r.capacity())
    }
    pub fn terminated(&self) -> &[u8] {
        self.rep.as_ref().map_or(&b"\0"[..], |rep| rep.terminated())
    }
    pub fn as_slice(&self) -> UnownedStringSlice<'_> {
        UnownedStringSlice(self.rep.as_ref().map(|r| r.bytes()))
    }

    pub fn from_wide(units: &[Wide]) -> Self {
        // Wide integers have no padding. CharEncoding consumes native byte order.
        let bytes =
            unsafe { std::slice::from_raw_parts(units.as_ptr().cast(), size_of_val(units)) };
        let mut decoded = Vec::new();
        WIDE_ENCODING.decode(bytes, &mut decoded);
        Self::new(&decoded)
    }
    pub fn from_wide_c_str(units: &[Wide]) -> Self {
        let len = units.iter().position(|&w| w == 0).unwrap_or(units.len());
        Self::from_wide(&units[..len])
    }
    pub fn from_unicode_point(point: u32) -> Self {
        let mut buffer = [0; 4];
        let n = encode_utf8_point(point, &mut buffer);
        Self::new(&buffer[..n])
    }
    pub fn to_wide(&self, out_length: Option<&mut usize>) -> OsString {
        if self.rep.is_none() {
            return OsString::default();
        }
        let mut encoded = Vec::new();
        WIDE_ENCODING.encode(self.bytes(), &mut encoded);
        let mut units: Vec<Wide> = encoded
            .chunks_exact(size_of::<Wide>())
            .map(|chunk| Wide::from_ne_bytes(chunk.try_into().unwrap()))
            .collect();
        if let Some(length) = out_length {
            *length = units.len();
        }
        if !units.is_empty() {
            units.push(0);
        }
        OsString(units)
    }

    fn ensure_unique(&mut self, required: usize) -> &mut StringRepresentation {
        let ready = self
            .rep
            .as_mut()
            .and_then(Arc::get_mut)
            .is_some_and(|r| r.capacity() >= required);
        if !ready {
            let capacity = self
                .rep
                .as_ref()
                .map_or(16, |r| {
                    r.capacity()
                        .checked_mul(2)
                        .expect("string capacity overflow")
                })
                .max(required);
            let updated = match self.rep.as_ref() {
                Some(r) => r.clone_with_capacity(capacity),
                None => StringRepresentation::with_capacity_and_length(capacity, 0),
            };
            self.rep = Some(Arc::new(updated));
        }
        Arc::get_mut(self.rep.as_mut().unwrap()).unwrap()
    }
    pub fn prepare_for_append(&mut self, count: usize) -> Append<'_> {
        let required = self
            .len()
            .checked_add(count)
            .expect("string length overflow");
        let rep = self.ensure_unique(required);
        let start = rep.len;
        // Keep the allocation terminated even if the guard is forgotten.
        rep.len = required;
        rep.storage[required] = 0;
        Append {
            rep,
            start,
            final_len: start,
        }
    }
    pub fn append(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut dst = self.prepare_for_append(bytes.len());
        dst.copy_from_slice(bytes);
        dst.commit(bytes.len());
    }
    pub fn append_c_str(&mut self, value: &CStr) {
        self.append(value.to_bytes());
    }
    pub fn append_string(&mut self, other: &Self) {
        if self.rep.is_none() {
            self.rep = other.rep.clone();
        } else {
            self.append(other.bytes());
        }
    }
    pub fn append_repeated_char(&mut self, c: u8, count: usize) {
        if count == 0 {
            return;
        }
        let mut dst = self.prepare_for_append(count);
        dst.fill(c);
        dst.commit(count);
    }
    pub fn append_char(&mut self, c: u8) {
        self.append_repeated_char(c, 1);
    }
    pub fn reduce_length(&mut self, len: usize) {
        assert!(len <= self.len());
        if len == self.len() {
            return;
        }
        if let Some(rep) = self.rep.as_mut().and_then(Arc::get_mut) {
            rep.len = len;
            rep.storage[len] = 0;
        } else {
            self.rep = StringRepresentation::create_with_reference(&self.bytes()[..len]);
        }
    }
    fn append_number(&mut self, value: i128, radix: u32, pad: usize, reserve: usize) {
        let mut dst = self.prepare_for_append(reserve);
        let n = int_to_ascii(&mut dst, value, radix, pad);
        dst.commit(n);
    }
    pub fn append_i32(&mut self, n: i32, radix: u32) {
        self.append_number(n.into(), radix, 0, 34);
    }
    pub fn append_u32(&mut self, n: u32, radix: u32) {
        self.append_number(n.into(), radix, 0, 33);
    }
    pub fn append_i64(&mut self, n: i64, radix: u32) {
        self.append_number(n.into(), radix, 0, 66);
    }
    pub fn append_u64(&mut self, n: u64, radix: u32) {
        self.append_number(n.into(), radix, 0, 65);
    }
    pub fn append_hash32(&mut self, n: u32) {
        self.append_number(n.into(), 16, 8, 9);
    }
    pub fn append_hash64(&mut self, n: u64) {
        self.append_number(n.into(), 16, 16, 17);
    }
    pub fn append_float(&mut self, value: impl Into<f64>) {
        unsafe { self.append_float_format(value.into(), c"%g") };
    }
    /// # Safety
    /// The format must accept a single promoted double and no other arguments.
    pub unsafe fn append_float_format(&mut self, value: f64, format: &CStr) {
        let mut dst = self.prepare_for_append(128);
        let n = unsafe { print_float(dst.as_mut_ptr().cast(), dst.len(), format.as_ptr(), value) };
        let count = if (0..128).contains(&n) {
            c_string_prefix(&dst).len()
        } else {
            0
        };
        dst.commit(count);
    }
    pub fn from_wide_char(unit: Wide) -> Self {
        Self::from_wide(&[unit])
    }
    fn trimmed(&self, left: bool, right: bool) -> StringSlice {
        let whitespace = |&&c: &&u8| matches!(c, b' ' | b'\t' | b'\r' | b'\n');
        let start = if left {
            self.bytes().iter().take_while(whitespace).count()
        } else {
            0
        };
        let end = if right {
            self.len()
                - self.bytes()[start..]
                    .iter()
                    .rev()
                    .take_while(whitespace)
                    .count()
        } else {
            self.len()
        };
        StringSlice::new(self, start..end)
    }
    pub fn trim(&self) -> StringSlice {
        self.trimmed(true, true)
    }
    pub fn trim_start(&self) -> StringSlice {
        self.trimmed(true, false)
    }
    pub fn trim_end(&self) -> StringSlice {
        self.trimmed(false, true)
    }
    pub fn substring(&self, start: usize, len: usize) -> StringSlice {
        if len == 0 {
            return StringSlice::default();
        }
        StringSlice::new(self, start..start.saturating_add(len).min(self.len()))
    }
    fn map_chars(&self, f: fn(&u8) -> u8) -> Self {
        let mut result = Self::default();
        for c in self.bytes() {
            result.append_char(f(c));
        }
        result
    }
    pub fn to_upper(&self) -> Self {
        self.map_chars(u8::to_ascii_uppercase)
    }
    pub fn to_lower(&self) -> Self {
        self.map_chars(u8::to_ascii_lowercase)
    }
    pub fn index_of(&self, needle: &[u8], start: usize) -> Option<usize> {
        if start >= self.len() {
            return None;
        }
        UnownedStringSlice::from(c_string_prefix(&self.bytes()[start..]))
            .index_of(c_string_prefix(needle))
            .map(|i| i + start)
    }
    pub fn index_of_char(&self, c: u8, start: usize) -> Option<usize> {
        self.bytes()[start..]
            .iter()
            .position(|&b| b == c)
            .map(|i| i + start)
    }
    pub fn last_index_of(&self, c: u8) -> Option<usize> {
        self.as_slice().last_index_of(c)
    }
    pub fn starts_with(&self, needle: &[u8]) -> bool {
        self.rep.is_some() && self.bytes().starts_with(c_string_prefix(needle))
    }
    pub fn ends_with(&self, needle: &[u8]) -> bool {
        self.rep.is_some() && self.bytes().ends_with(c_string_prefix(needle))
    }
    pub fn contains(&self, needle: &[u8]) -> bool {
        self.index_of(needle, 0).is_some()
    }
    fn prefix(&self) -> &[u8] {
        c_string_prefix(self.bytes())
    }
    pub fn equals(&self, other: &Self, case_sensitive: bool) -> bool {
        if case_sensitive {
            self == other
        } else {
            // Owned strings use the current C locale. Slices use CharUtil.
            unsafe {
                compare_icase(
                    self.terminated().as_ptr().cast(),
                    other.terminated().as_ptr().cast(),
                ) == 0
            }
        }
    }
    pub fn write_to(&self, writer: &mut impl Write) -> std::io::Result<()> {
        writer.write_all(self.prefix())
    }
    // The native hash includes embedded zeroes even though strcmp stops at
    // the first zero. Keep this operation separate from Rust's Hash trait.
    pub fn hash_code(&self) -> u64 {
        hash_code(self.bytes())
    }
    fn radix(&self, base: i32) -> i32 {
        if self.starts_with(b"0x") {
            return 16;
        }
        assert!(base == 0 || (2..=36).contains(&base));
        base
    }
}

impl AsRef<[u8]> for SlangString {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}
impl std::ops::Index<usize> for SlangString {
    type Output = u8;
    fn index(&self, index: usize) -> &u8 {
        &self.bytes()[index]
    }
}
impl PartialEq for SlangString {
    fn eq(&self, rhs: &Self) -> bool {
        self.prefix() == rhs.prefix()
    }
}
impl Eq for SlangString {}
impl Ord for SlangString {
    fn cmp(&self, rhs: &Self) -> Ordering {
        self.prefix().cmp(rhs.prefix())
    }
}
impl PartialOrd for SlangString {
    fn partial_cmp(&self, rhs: &Self) -> Option<Ordering> {
        Some(self.cmp(rhs))
    }
}
impl PartialEq<UnownedStringSlice<'_>> for SlangString {
    fn eq(&self, rhs: &UnownedStringSlice<'_>) -> bool {
        self.as_slice() == *rhs
    }
}

impl Add for &SlangString {
    type Output = SlangString;
    fn add(self, rhs: Self) -> SlangString {
        let mut s = self.clone();
        s.append_string(rhs);
        s
    }
}
impl Add<&CStr> for &SlangString {
    type Output = SlangString;
    fn add(self, rhs: &CStr) -> SlangString {
        let mut s = self.clone();
        s.append_c_str(rhs);
        s
    }
}
impl Add<&SlangString> for &CStr {
    type Output = SlangString;
    fn add(self, rhs: &SlangString) -> SlangString {
        let mut s = SlangString::new(self.to_bytes());
        s.append_string(rhs);
        s
    }
}

// Each representation owns a terminating zero and outlives the C call.
pub fn string_to_int(s: &SlangString, base: i32) -> i32 {
    unsafe {
        libc::strtoll(
            s.terminated().as_ptr().cast(),
            ptr::null_mut(),
            s.radix(base),
        ) as i32
    }
}
pub fn string_to_uint(s: &SlangString, base: i32) -> u32 {
    unsafe {
        libc::strtoull(
            s.terminated().as_ptr().cast(),
            ptr::null_mut(),
            s.radix(base),
        ) as u32
    }
}
pub fn string_to_double(s: &SlangString) -> f64 {
    unsafe { libc::strtod(s.terminated().as_ptr().cast(), ptr::null_mut()) }
}
pub fn string_to_float(s: &SlangString) -> f32 {
    unsafe { libc::strtof(s.terminated().as_ptr().cast(), ptr::null_mut()) }
}

/// A unique borrow ties appendInPlace to its prepareForAppend allocation.
pub struct Append<'a> {
    rep: &'a mut StringRepresentation,
    start: usize,
    final_len: usize,
}
impl Deref for Append<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.rep.storage[self.start..self.rep.len]
    }
}
impl DerefMut for Append<'_> {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.rep.storage[self.start..self.rep.len]
    }
}
impl Append<'_> {
    pub fn commit(mut self, n: usize) {
        assert!(n <= self.len());
        self.final_len = self.start + n;
    }
}
impl Drop for Append<'_> {
    fn drop(&mut self) {
        self.rep.len = self.final_len;
        self.rep.storage[self.rep.len] = 0;
    }
}

#[derive(Clone, Debug)]
pub struct StringBuilder(SlangString);
impl Default for StringBuilder {
    fn default() -> Self {
        Self::with_capacity(1024)
    }
}
impl StringBuilder {
    pub fn with_capacity(capacity: usize) -> Self {
        let mut builder = Self(SlangString::default());
        builder.ensure_capacity(capacity);
        builder
    }
    pub fn ensure_capacity(&mut self, size: usize) {
        self.0.ensure_unique(size);
    }
    pub fn end_line(&mut self) {
        self.append_char(b'\n');
    }
    pub fn produce_string(&self) -> SlangString {
        self.0.clone()
    }
    pub fn clear(&mut self) {
        self.0 = SlangString::default();
    }
}
impl Deref for StringBuilder {
    type Target = SlangString;
    fn deref(&self) -> &SlangString {
        &self.0
    }
}
impl DerefMut for StringBuilder {
    fn deref_mut(&mut self) -> &mut SlangString {
        &mut self.0
    }
}
impl Write for StringBuilder {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.append(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImmutableHashedString {
    slice: SlangString,
    hash_code: u64,
}
impl ImmutableHashedString {
    // The rvalue constructor hashes its argument after moving the representation.
    pub fn from_moved(slice: SlangString) -> Self {
        Self {
            slice,
            hash_code: hash_code(&[]),
        }
    }

    pub fn new(slice: &SlangString) -> Self {
        Self {
            slice: slice.clone(),
            hash_code: slice.hash_code(),
        }
    }
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            slice: SlangString::new(bytes),
            hash_code: hash_code(bytes),
        }
    }
    pub fn slice(&self) -> &SlangString {
        &self.slice
    }
    pub fn hash_code(&self) -> u64 {
        self.hash_code
    }
}
impl PartialEq<SlangString> for ImmutableHashedString {
    fn eq(&self, rhs: &SlangString) -> bool {
        self.slice.bytes() == rhs.bytes()
    }
}
impl PartialEq<UnownedStringSlice<'_>> for ImmutableHashedString {
    fn eq(&self, rhs: &UnownedStringSlice<'_>) -> bool {
        self.slice == *rhs
    }
}

/// An owning Slang::String for arrays shared with native callers. C++
/// inlines the intrusive retain/release and reads the characters at the
/// end of StringRepresentation, including after its original owner dies.
pub use native_string::NativeString;

mod native_string {
    use std::{
        alloc::{Layout, alloc, dealloc, handle_alloc_error},
        ffi::c_void,
        ptr,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[repr(transparent)]
    pub struct NativeString(*mut Storage);

    #[repr(C)]
    struct Storage {
        vtable: *const c_void,
        refs: AtomicUsize,
        length: isize,
        capacity: isize,
    }

    fn layout(capacity: usize) -> Layout {
        Layout::new::<Storage>()
            .extend(Layout::array::<u8>(capacity + 1).unwrap())
            .unwrap()
            .0
    }
    unsafe fn free(storage: *mut Storage) {
        unsafe { dealloc(storage.cast(), layout((*storage).capacity as usize)) };
    }

    // The last RefObject::releaseReference in a native caller dispatches
    // through the deleting destructor. The storage itself has no members
    // needing destruction. Only the deleting variant returns the allocation.
    macro_rules! destructors {
        ($abi:tt) => {
            #[cfg(target_env = "msvc")]
            unsafe extern $abi fn scalar_delete(storage: *mut Storage, flags: u32) -> *mut Storage {
                if flags & 1 != 0 {
                    unsafe { free(storage) };
                }
                storage
            }

            #[cfg(target_env = "msvc")]
            fn address_point() -> *const c_void {
                type Destructor = unsafe extern $abi fn(*mut Storage, u32) -> *mut Storage;
                static VTABLE: [Destructor; 1] = [scalar_delete];
                VTABLE.as_ptr().cast()
            }

            #[cfg(not(target_env = "msvc"))]
            unsafe extern $abi fn destroy(_: *mut Storage) {}

            #[cfg(not(target_env = "msvc"))]
            unsafe extern $abi fn delete(storage: *mut Storage) {
                unsafe { free(storage) }
            }

            #[cfg(not(target_env = "msvc"))]
            fn address_point() -> *const c_void {
                // Itanium offset-to-top, typeinfo, complete and deleting destructors.
                type Destructor = unsafe extern $abi fn(*mut Storage);
                static VTABLE: [Option<Destructor>; 4] = [None, None, Some(destroy), Some(delete)];
                VTABLE.as_ptr().wrapping_add(2).cast()
            }
        };
    }
    #[cfg(all(windows, target_arch = "x86"))]
    destructors!("thiscall");
    #[cfg(not(all(windows, target_arch = "x86")))]
    destructors!("C");

    impl NativeString {
        pub fn new(bytes: &[u8]) -> Self {
            if bytes.is_empty() {
                return Self(ptr::null_mut());
            }
            let layout = layout(bytes.len());
            let storage = unsafe { alloc(layout) }.cast::<Storage>();
            if storage.is_null() {
                handle_alloc_error(layout);
            }
            unsafe {
                storage.write(Storage {
                    vtable: address_point(),
                    refs: AtomicUsize::new(1),
                    length: bytes.len() as isize,
                    capacity: bytes.len() as isize,
                });
                let data = storage.add(1).cast::<u8>();
                data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                data.add(bytes.len()).write(0);
            }
            Self(storage)
        }
        pub fn bytes(&self) -> &[u8] {
            if self.0.is_null() {
                return &[];
            }
            unsafe { std::slice::from_raw_parts(self.0.add(1).cast(), (*self.0).length as usize) }
        }
    }
    impl Clone for NativeString {
        fn clone(&self) -> Self {
            if let Some(storage) = unsafe { self.0.as_ref() } {
                storage.refs.fetch_add(1, Ordering::Relaxed);
            }
            Self(self.0)
        }
    }
    impl Drop for NativeString {
        fn drop(&mut self) {
            if let Some(storage) = unsafe { self.0.as_ref() }
                && storage.refs.fetch_sub(1, Ordering::AcqRel) == 1
            {
                unsafe { free(self.0) }
            }
        }
    }
}
