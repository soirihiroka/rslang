// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-free-list.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::blob::ScopedAllocation;
use std::{mem, ptr};

struct Block {
    _storage: ScopedAllocation,
    data: *mut u8,
}

/// Fixed-stride allocator. Slots store the next free link in their own bytes.
/// The newest block is the last entry in each stack.
pub struct FreeList {
    active: Vec<Block>,
    free: Vec<Block>,
    first: *mut u8,
    used: usize,
    element_size: usize,
    alignment: usize,
    block_size: usize,
}

impl Default for FreeList {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            free: Vec::new(),
            first: ptr::null_mut(),
            used: 0,
            element_size: 0,
            alignment: 1,
            block_size: 0,
        }
    }
}

impl FreeList {
    pub const DEFAULT_ALIGNMENT: usize = size_of::<*mut u8>();

    pub fn new(element_size: usize, alignment: usize, elems_per_block: usize) -> Self {
        let alignment = alignment.max(Self::DEFAULT_ALIGNMENT);
        assert!(alignment.is_power_of_two());
        let element_size = element_size.max(alignment);
        let block_size = element_size
            .checked_mul(elems_per_block)
            .expect("block size overflow");
        Self {
            element_size,
            alignment,
            block_size,
            ..Self::default()
        }
    }

    pub fn init(&mut self, element_size: usize, alignment: usize, elems_per_block: usize) {
        *self = Self::new(element_size, alignment, elems_per_block);
    }
    pub fn swap_with(&mut self, rhs: &mut Self) {
        mem::swap(self, rhs);
    }
    pub fn element_size(&self) -> usize {
        self.element_size
    }
    pub fn block_size(&self) -> usize {
        self.block_size
    }

    fn new_block(&self) -> Option<Block> {
        // Keep the block descriptor separate in the Vec. Allow enough slack
        // for over-alignment even when malloc provides only pointer alignment.
        let size = self.block_size.checked_add(self.alignment - 1)?;
        if size > isize::MAX as usize {
            return None;
        }
        let mut storage = ScopedAllocation::default();
        let raw = storage.allocate(size);
        if raw.is_null() {
            return None;
        }
        let data = raw.with_addr(raw.addr().checked_next_multiple_of(self.alignment)?);
        Some(Block {
            _storage: storage,
            data,
        })
    }

    pub fn allocate(&mut self) -> *mut u8 {
        assert!(self.block_size > 0);
        let slot = if !self.first.is_null() {
            let slot = self.first;
            // Only deallocate writes this link. Slang permits odd strides.
            self.first = unsafe { slot.cast::<*mut u8>().read_unaligned() };
            slot
        } else {
            if self.active.is_empty() || self.used == self.block_size {
                let Some(block) = self.free.pop().or_else(|| self.new_block()) else {
                    return ptr::null_mut();
                };
                self.active.push(block);
                self.used = 0;
            }
            let slot = self.active.last().unwrap().data.wrapping_add(self.used);
            self.used += self.element_size;
            slot
        };
        #[cfg(debug_assertions)]
        unsafe {
            slot.write_bytes(0xcd, self.element_size)
        };
        slot
    }

    pub fn is_valid_allocation(&self, data: *const u8) -> bool {
        for (i, block) in self.active.iter().rev().enumerate() {
            let offset = data.addr().wrapping_sub(block.data.addr());
            let limit = if i == 0 { self.used } else { self.block_size };
            if offset >= limit {
                continue;
            }
            if offset % self.element_size != 0 {
                return false;
            }
            let mut slot = self.first;
            while !slot.is_null() {
                if slot.cast_const() == data {
                    return false;
                }
                slot = unsafe { slot.cast::<*mut u8>().read_unaligned() };
            }
            return true;
        }
        false
    }

    /// # Safety
    /// The caller must return an exclusively owned live slot from this list
    /// exactly once and cease all access to it until reallocated.
    pub unsafe fn deallocate(&mut self, data: *mut u8) {
        debug_assert!(self.is_valid_allocation(data));
        #[cfg(debug_assertions)]
        unsafe {
            data.write_bytes(0xfd, self.element_size)
        };
        unsafe { data.cast::<*mut u8>().write_unaligned(self.first) };
        self.first = data;
    }

    /// Return active blocks to the front of the spare block chain.
    pub fn deallocate_all(&mut self) {
        // Pinned Slang leaves the element chain pointing into spare blocks.
        // Clear it here so reactivating a block cannot issue a live slot twice.
        self.first = ptr::null_mut();
        self.free.append(&mut self.active);
        self.used = 0;
    }

    pub fn reset(&mut self) {
        self.first = ptr::null_mut();
        self.used = 0;
        self.active = Vec::new();
        self.free = Vec::new();
    }
}
