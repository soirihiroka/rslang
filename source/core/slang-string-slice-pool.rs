// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-string-slice-pool.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    borrow::Borrow,
    collections::HashMap,
    ffi::CStr,
    hash::{Hash, Hasher},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style {
    Default,
    Empty,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct Handle(u32);

impl Handle {
    pub const NULL: Self = Self(0);
    pub const EMPTY: Self = Self(1);
    pub const INVALID: Self = Self(u32::MAX);

    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// An interned slice retaining its bytes across pool insertions and moves.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StringSlice(Arc<[u8]>);

impl StringSlice {
    fn new(bytes: &[u8]) -> Self {
        let mut terminated = Vec::with_capacity(bytes.len() + 1);
        terminated.extend_from_slice(bytes);
        terminated.push(0);
        Self(terminated.into())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0[..self.0.len() - 1]
    }

    pub fn terminated(&self) -> &[u8] {
        &self.0
    }
}

impl Borrow<[u8]> for StringSlice {
    fn borrow(&self) -> &[u8] {
        self.bytes()
    }
}

impl Hash for StringSlice {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bytes().hash(state);
    }
}

/// A set of unique byte slices with stable numeric handles.
#[derive(Debug)]
pub struct StringSlicePool {
    style: Style,
    slices: Vec<Option<StringSlice>>,
    handles: HashMap<StringSlice, Handle>,
}

impl StringSlicePool {
    pub fn new(style: Style) -> Self {
        let mut pool = Self {
            style,
            slices: Vec::new(),
            handles: HashMap::new(),
        };
        pool.clear();
        pool
    }

    pub fn clear(&mut self) {
        self.slices.clear();
        self.handles.clear();
        if self.style == Style::Default {
            self.slices.push(None);
            self.insert(&[]);
        }
    }

    pub fn style(&self) -> Style {
        self.style
    }

    pub fn first_added_index(&self) -> usize {
        if self.style == Style::Default { 2 } else { 0 }
    }

    pub fn is_default_handle(&self, handle: Handle) -> bool {
        assert_eq!(self.style, Style::Default);
        handle.index() < self.first_added_index()
    }

    pub fn len(&self) -> usize {
        self.slices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slices.is_empty()
    }

    pub fn slices(&self) -> impl ExactSizeIterator<Item = Option<&[u8]>> {
        self.slices
            .iter()
            .map(|slice| slice.as_ref().map(StringSlice::bytes))
    }

    pub fn added(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.slices[self.first_added_index()..].iter().map(|slice| {
            slice
                .as_ref()
                .expect("only the default null handle has no slice")
                .bytes()
        })
    }

    pub fn get(&self, handle: Handle) -> Option<&[u8]> {
        self.slices[handle.index()].as_ref().map(StringSlice::bytes)
    }

    pub fn get_terminated(&self, handle: Handle) -> Option<&[u8]> {
        self.slices[handle.index()]
            .as_ref()
            .map(StringSlice::terminated)
    }

    pub fn find(&self, bytes: &[u8]) -> Option<Handle> {
        self.handles.get(bytes).copied()
    }

    pub fn has(&self, bytes: &[u8]) -> bool {
        self.find(bytes).is_some()
    }

    /// Returns the handle and whether the slice was already in the pool.
    pub fn find_or_add(&mut self, bytes: &[u8]) -> (Handle, bool) {
        if let Some(handle) = self.find(bytes) {
            (handle, true)
        } else {
            (self.insert(bytes), false)
        }
    }

    pub fn add(&mut self, bytes: &[u8]) -> Handle {
        self.find_or_add(bytes).0
    }

    pub fn add_and_get(&mut self, bytes: &[u8]) -> StringSlice {
        let handle = self.add(bytes);
        self.slices[handle.index()]
            .clone()
            .expect("adding a slice creates a non-null handle")
    }

    pub fn add_c_str(&mut self, value: Option<&CStr>) -> Handle {
        match value {
            Some(value) => self.add(value.to_bytes()),
            None if self.style == Style::Default => Handle::NULL,
            None => Handle::INVALID,
        }
    }

    pub fn add_representation(&mut self, value: Option<&[u8]>) -> Handle {
        match value {
            Some(bytes) => self.add(bytes),
            None if self.style == Style::Default => Handle::NULL,
            None => self.add(&[]),
        }
    }

    pub fn swap_with(&mut self, other: &mut Self) {
        std::mem::swap(self, other);
    }

    fn insert(&mut self, bytes: &[u8]) -> Handle {
        let handle = Handle(u32::try_from(self.slices.len()).expect("slice pool handle overflow"));
        assert_ne!(handle, Handle::INVALID);
        let slice = StringSlice::new(bytes);
        self.slices.push(Some(slice.clone()));
        self.handles.insert(slice, handle);
        handle
    }
}

impl Clone for StringSlicePool {
    fn clone(&self) -> Self {
        let mut clone = Self::new(self.style);
        for bytes in self.added() {
            clone.insert(bytes);
        }
        clone
    }
}

impl PartialEq for StringSlicePool {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style && self.slices == other.slices
    }
}

impl Eq for StringSlicePool {}
