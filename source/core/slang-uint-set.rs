// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-uint-set.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::iter::FusedIterator;

const BLOCK_BITS: usize = u64::BITS as usize;

/// A set indexed by unsigned integers, in native 64-bit storage blocks.
#[derive(Clone, Debug, Default)]
pub struct UIntSet {
    blocks: Vec<u64>,
}

impl UIntSet {
    pub fn new(bit_count: usize) -> Self {
        let mut set = Self::default();
        set.resize(bit_count);
        set
    }

    /// Returns all representable bits, rounded up to a storage block boundary.
    pub fn bit_count(&self) -> usize {
        self.blocks.len() * BLOCK_BITS
    }

    pub fn blocks(&self) -> &[u64] {
        &self.blocks
    }

    pub fn hash_code(&self) -> u64 {
        self.blocks
            .iter()
            .copied()
            .fold(0, |hash, block| hash ^ block) as i32 as u64
    }

    pub fn resize_and_unset_all(&mut self, bit_count: usize) {
        self.resize(bit_count);
        self.unset_all();
    }

    /// Newly added blocks are empty. Bits past the requested count in an
    /// existing final block are retained.
    pub fn resize(&mut self, bit_count: usize) {
        self.resize_blocks(bit_count.wrapping_add(BLOCK_BITS - 1) / BLOCK_BITS);
    }

    pub fn resize_blocks(&mut self, block_count: usize) {
        self.blocks.resize(block_count, 0);
    }

    pub fn set_all(&mut self) {
        self.blocks.fill(u64::MAX);
    }

    pub fn unset_all(&mut self) {
        self.blocks.fill(0);
    }

    pub fn clear_and_deallocate(&mut self) {
        self.blocks = Vec::new();
    }

    pub fn add(&mut self, value: usize) {
        self.add_raw_element(1u64 << (value % BLOCK_BITS), value / BLOCK_BITS);
    }

    pub fn add_range(&mut self, values: impl IntoIterator<Item = usize>) {
        for value in values {
            self.add(value);
        }
    }

    pub fn add_raw_element(&mut self, word: u64, index: usize) {
        if index >= self.blocks.len() {
            self.resize_blocks(index + 1);
        }
        self.blocks[index] |= word;
    }

    pub fn remove(&mut self, value: usize) {
        if let Some(block) = self.blocks.get_mut(value / BLOCK_BITS) {
            *block &= !(1u64 << (value % BLOCK_BITS));
        }
    }

    pub fn contains(&self, value: usize) -> bool {
        self.blocks
            .get(value / BLOCK_BITS)
            .is_some_and(|&block| block & (1u64 << (value % BLOCK_BITS)) != 0)
    }

    pub fn contains_set(&self, subset: &Self) -> bool {
        subset
            .blocks
            .iter()
            .enumerate()
            .all(|(index, &word)| word & self.blocks.get(index).copied().unwrap_or(0) == word)
    }

    pub fn union_with(&mut self, other: &Self) {
        self.union_with_words(&other.blocks);
    }

    /// Adds the storage words of a set, retaining any trailing zero blocks.
    pub fn union_with_words(&mut self, words: &[u64]) {
        let overlap = self.blocks.len().min(words.len());
        for (word, &add) in self.blocks[..overlap].iter_mut().zip(words) {
            *word |= add;
        }
        self.blocks.extend_from_slice(&words[overlap..]);
    }

    pub fn intersect_with(&mut self, other: &Self) {
        let overlap = self.blocks.len().min(other.blocks.len());
        for (word, &mask) in self.blocks[..overlap].iter_mut().zip(&other.blocks) {
            *word &= mask;
        }
        self.blocks[overlap..].fill(0);
    }

    pub fn subtract_with(&mut self, other: &Self) {
        for (word, &clear) in self.blocks.iter_mut().zip(&other.blocks) {
            *word &= !clear;
        }
    }

    pub fn calc_union(&mut self, first: &Self, second: &Self) {
        self.blocks.clone_from(&first.blocks);
        self.union_with(second);
    }

    pub fn calc_intersection(&mut self, first: &Self, second: &Self) {
        self.blocks.clear();
        self.blocks.extend(
            first
                .blocks
                .iter()
                .zip(&second.blocks)
                .map(|(&left, &right)| left & right),
        );
    }

    pub fn calc_subtract(&mut self, first: &Self, second: &Self) {
        self.blocks.clone_from(&first.blocks);
        self.subtract_with(second);
    }

    pub fn has_intersection(&self, other: &Self) -> bool {
        self.blocks
            .iter()
            .zip(&other.blocks)
            .any(|(&left, &right)| left & right != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|&block| block == 0)
    }

    pub fn swap_with(&mut self, other: &mut Self) {
        std::mem::swap(self, other);
    }

    pub fn elements(&self) -> Vec<usize> {
        self.iter().collect()
    }

    pub fn count_elements(&self) -> usize {
        self.blocks
            .iter()
            .map(|block| block.count_ones() as usize)
            .sum()
    }

    /// Returns the smallest integer missing from this set.
    pub fn first_missing(&self) -> usize {
        self.blocks
            .iter()
            .enumerate()
            .find_map(|(index, &word)| {
                (word != u64::MAX).then(|| index * BLOCK_BITS + (!word).trailing_zeros() as usize)
            })
            .unwrap_or_else(|| self.bit_count())
    }

    pub fn iter(&self) -> UIntSetIter<'_> {
        UIntSetIter {
            rest: self.blocks.iter().enumerate(),
            block_index: 0,
            pending: 0,
        }
    }
}

impl PartialEq for UIntSet {
    fn eq(&self, other: &Self) -> bool {
        if self.blocks.is_empty() || other.blocks.is_empty() {
            return self.blocks.is_empty() == other.blocks.is_empty();
        }
        let overlap = self.blocks.len().min(other.blocks.len());
        self.blocks[..overlap] == other.blocks[..overlap]
            && self.blocks[overlap..].iter().all(|&block| block == 0)
            && other.blocks[overlap..].iter().all(|&block| block == 0)
    }
}

impl Eq for UIntSet {}

pub struct UIntSetIter<'a> {
    rest: std::iter::Enumerate<std::slice::Iter<'a, u64>>,
    block_index: usize,
    pending: u64,
}

impl Iterator for UIntSetIter<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        while self.pending == 0 {
            let (index, &block) = self.rest.next()?;
            self.block_index = index;
            self.pending = block;
        }
        let bit = self.pending.trailing_zeros() as usize;
        self.pending &= self.pending - 1;
        Some(self.block_index * BLOCK_BITS + bit)
    }
}

impl FusedIterator for UIntSetIter<'_> {}

impl<'a> IntoIterator for &'a UIntSet {
    type Item = usize;
    type IntoIter = UIntSetIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
