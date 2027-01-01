// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-string-slice-index-map.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::string_slice_pool::{Handle, StringSlicePool, Style};

pub type CountIndex = usize;

/// Keys are owned by the pool. Its handles are consecutive positions in the
/// value array, including position zero for the first key.
#[derive(Clone)]
pub struct StringSliceIndexMap<V = isize> {
    pool: StringSlicePool,
    values: Vec<V>,
}

impl<V> Default for StringSliceIndexMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> StringSliceIndexMap<V> {
    pub fn new() -> Self {
        Self {
            pool: StringSlicePool::new(Style::Empty),
            values: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.pool.clear();
        self.values.clear();
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn insert(&mut self, key: &[u8], value: V, replace: bool) -> CountIndex {
        let (handle, found) = self.pool.find_or_add(key);
        let index = handle.index();
        if !found {
            assert_eq!(index, self.values.len());
            self.values.push(value);
        } else if replace {
            self.values[index] = value;
        }
        index
    }

    pub fn add(&mut self, key: &[u8], value: V) -> CountIndex {
        self.insert(key, value, true)
    }

    pub fn find_or_add(&mut self, key: &[u8], default: V) -> CountIndex {
        self.insert(key, default, false)
    }

    pub fn get(&self, key: &[u8]) -> Option<&V> {
        self.pool.find(key).map(|h| &self.values[h.index()])
    }

    pub fn key_at(&self, index: CountIndex) -> &[u8] {
        self.pool.get(Self::handle(index)).unwrap()
    }

    pub fn terminated_key_at(&self, index: CountIndex) -> &[u8] {
        self.pool.get_terminated(Self::handle(index)).unwrap()
    }

    fn handle(index: CountIndex) -> Handle {
        Handle::from_raw(u32::try_from(index).expect("invalid pool index"))
    }

    pub fn value_at(&self, index: CountIndex) -> &V {
        &self.values[index]
    }

    pub fn value_at_mut(&mut self, index: CountIndex) -> &mut V {
        &mut self.values[index]
    }

    pub fn get_at(&self, index: CountIndex) -> (&[u8], V)
    where
        V: Copy,
    {
        (self.key_at(index), self.values[index])
    }
}

impl StringSliceIndexMap {
    pub fn get_value(&self, key: &[u8]) -> isize {
        self.get(key).copied().unwrap_or(-1)
    }
}
