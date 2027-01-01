// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-memory-arena.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::blob::ScopedAllocation;
use std::{ffi::CStr, mem, ptr};

struct Block {
    allocation: ScopedAllocation,
    start: *mut u8,
}

impl Block {
    fn new(allocation: ScopedAllocation, alignment: usize) -> Self {
        let data = allocation.data();
        let start = data.with_addr(
            data.addr()
                .checked_next_multiple_of(alignment)
                .expect("block alignment overflow"),
        );
        Self { allocation, start }
    }

    fn end(&self) -> usize {
        self.allocation.data().addr() + self.allocation.size_in_bytes()
    }

    fn contains(&self, address: usize, size: usize) -> bool {
        address >= self.start.addr() && address <= self.end() && size <= self.end() - address
    }
}

/// Bump allocator with separate, contiguous storage for block descriptors.
/// Moving descriptors between the two stacks never relocates the payloads.
/// All returned pointers are invalidated by reset, deallocation, or destruction.
/// Rewinding invalidates the suffix starting at the supplied cursor.
#[derive(Default)]
pub struct MemoryArena {
    used: Vec<Block>,
    available: Vec<Block>,
    cursor: *mut u8,
    payload_size: usize,
    alloc_size: usize,
    alignment: usize,
}

impl MemoryArena {
    pub const MIN_ALIGNMENT: usize = size_of::<*mut u8>();

    pub fn new(payload_size: usize, alignment: usize) -> Self {
        assert!(alignment.is_power_of_two());
        let alignment = alignment.max(Self::MIN_ALIGNMENT);
        let payload_size = payload_size
            .checked_next_multiple_of(alignment)
            .expect("payload size overflow");
        let alloc_size =
            Self::allocation_size(payload_size, alignment).expect("block size overflow");
        Self {
            payload_size,
            alloc_size,
            alignment,
            ..Self::default()
        }
    }

    fn allocation_size(size: usize, alignment: usize) -> Option<usize> {
        if alignment > Self::MIN_ALIGNMENT {
            size.checked_add(alignment)
        } else {
            Some(size)
        }
    }

    pub fn init(&mut self, payload_size: usize, alignment: usize) {
        *self = Self::new(payload_size, alignment);
    }
    pub fn swap_with(&mut self, rhs: &mut Self) {
        mem::swap(self, rhs);
    }
    pub fn block_alignment(&self) -> usize {
        self.alignment
    }
    pub fn block_payload_size(&self) -> usize {
        self.payload_size
    }
    pub fn cursor(&self) -> *mut u8 {
        self.cursor
    }

    fn previous(&self) -> &[Block] {
        &self.used[..self.used.len().saturating_sub(1)]
    }

    pub fn is_valid(&self, data: *const u8, size: usize) -> bool {
        assert!(size > 0);
        let address = data.addr();
        self.used.last().is_some_and(|block| {
            address >= block.start.addr() && self.cursor.addr().saturating_sub(address) >= size
        }) || self
            .previous()
            .iter()
            .any(|block| block.contains(address, size))
    }

    fn recycle_last(&mut self) {
        let block = self.used.pop().unwrap();
        if block.allocation.size_in_bytes() == self.alloc_size
            && block.start.addr().is_multiple_of(self.alignment)
        {
            self.available.push(block);
        }
        // Odd blocks release their payload on drop.
    }

    pub fn deallocate_all(&mut self) {
        while !self.used.is_empty() {
            self.recycle_last();
        }
        self.cursor = ptr::null_mut();
    }

    pub fn reset(&mut self) {
        self.used = Vec::new();
        self.available = Vec::new();
        self.cursor = ptr::null_mut();
    }

    pub fn rewind_to_cursor(&mut self, cursor: *const u8) {
        let address = cursor.addr();
        if self
            .used
            .last()
            .is_some_and(|block| address >= block.start.addr() && address <= self.cursor.addr())
        {
            self.cursor = self.cursor.with_addr(address);
            return;
        }
        if cursor.is_null() {
            // An external block alone does not set the current cursor.
            if !self.cursor.is_null() {
                self.deallocate_all();
            }
            return;
        }
        let Some(index) = self
            .previous()
            .iter()
            .rposition(|block| block.contains(address, 0))
        else {
            debug_assert!(false, "cursor outside live arena blocks");
            return;
        };
        while self.used.len() > index + 1 {
            self.recycle_last();
        }
        self.cursor = self.used[index].start.with_addr(address);
    }

    /// Take ownership of a standard allocation, preserving the current block.
    pub fn add_external_block(&mut self, allocation: ScopedAllocation) {
        assert!(self.alignment != 0 && !allocation.data().is_null());
        assert!(allocation.size_in_bytes() <= isize::MAX as usize);
        let index = self.used.len().saturating_sub(1);
        self.used
            .insert(index, Block::new(allocation, self.alignment));
    }

    pub fn calc_total_memory_allocated(&self) -> usize {
        self.used
            .iter()
            .chain(&self.available)
            .map(|b| b.allocation.size_in_bytes())
            .sum()
    }

    pub fn calc_total_memory_used(&self) -> usize {
        let current = self
            .used
            .last()
            .map_or(0, |b| self.cursor.addr().saturating_sub(b.start.addr()));
        self.previous()
            .iter()
            // A short external block may contain no aligned payload.
            .map(|b| b.end().saturating_sub(b.start.addr()))
            .fold(current, |total, size| total + size)
    }

    fn start_block(&mut self, size: usize, alignment: usize) -> Option<()> {
        assert!(self.alloc_size > 0);
        let alignment = alignment.max(self.alignment);
        let alloc_size = Self::allocation_size(size, alignment)?;
        let odd = alloc_size > self.payload_size
            || (alignment > self.alignment
                && alloc_size.checked_add(alignment)? > self.payload_size);
        let block = if !odd && let Some(block) = self.available.pop() {
            block
        } else {
            let (bytes, align) = if odd {
                (alloc_size, alignment)
            } else {
                (self.alloc_size, self.alignment)
            };
            let mut storage = ScopedAllocation::default();
            if bytes > isize::MAX as usize || storage.allocate(bytes).is_null() {
                return None;
            }
            Block::new(storage, align)
        };
        self.cursor = block.start;
        self.used.push(block);
        Some(())
    }

    fn take_current(&mut self, size: usize, alignment: usize) -> Option<*mut u8> {
        if self.cursor.is_null() {
            return None;
        }
        let address = self.cursor.addr().checked_next_multiple_of(alignment)?;
        let end = address.checked_add(size)?;
        if end > self.used.last()?.end() {
            return None;
        }
        let data = self.cursor.with_addr(address);
        self.cursor = self.cursor.with_addr(end);
        Some(data)
    }

    pub fn allocate_current_unaligned(&mut self, size: usize) -> *mut u8 {
        self.take_current(size, 1).unwrap_or(ptr::null_mut())
    }

    pub fn allocate_unaligned(&mut self, size: usize) -> *mut u8 {
        self.allocate_aligned(size, 1)
    }

    pub fn allocate(&mut self, size: usize) -> *mut u8 {
        self.allocate_aligned(size, Self::MIN_ALIGNMENT)
    }

    pub fn allocate_aligned(&mut self, size: usize, alignment: usize) -> *mut u8 {
        assert!(size > 0 && alignment.is_power_of_two());
        if let Some(data) = self.take_current(size, alignment) {
            return data;
        }
        if self.start_block(size, alignment).is_none() {
            return ptr::null_mut();
        }
        self.take_current(size, alignment)
            .expect("new block must hold the requested allocation")
    }

    pub fn adjust_to_block_alignment(&mut self) {
        if !self.cursor.is_null() && self.take_current(0, self.alignment).is_none() {
            self.start_block(1, 1).expect("cannot align arena");
        }
    }

    pub fn allocate_and_zero(&mut self, size: usize) -> *mut u8 {
        let data = self.allocate(size);
        if !data.is_null() {
            unsafe { data.write_bytes(0, size) };
        }
        data
    }

    pub fn allocate_string(&mut self, bytes: &[u8]) -> *const u8 {
        if bytes.is_empty() {
            return c"".as_ptr().cast();
        }
        let data = self.allocate_unaligned(bytes.len() + 1);
        assert!(!data.is_null());
        // A new allocation is disjoint from every live source slice.
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            data.add(bytes.len()).write(0);
        }
        data
    }

    pub fn allocate_c_str(&mut self, value: &CStr) -> *const u8 {
        self.allocate_string(value.to_bytes())
    }

    /// Reserve uninitialized storage. The arena does not run destructors.
    pub fn allocate_for<T>(&mut self) -> *mut T {
        self.allocate_aligned(size_of::<T>(), align_of::<T>().max(Self::MIN_ALIGNMENT))
            .cast()
    }

    pub fn allocate_array<T>(&mut self, count: usize) -> *mut T {
        if count == 0 {
            return ptr::null_mut();
        }
        let bytes = size_of::<T>()
            .checked_mul(count)
            .expect("array size overflow");
        self.allocate_aligned(bytes, align_of::<T>()).cast()
    }

    pub fn allocate_and_copy_array<T: Copy>(&mut self, values: &[T]) -> *mut T {
        let data = self.allocate_array::<T>(values.len());
        if !data.is_null() {
            unsafe { ptr::copy_nonoverlapping(values.as_ptr(), data, values.len()) };
        }
        data
    }

    pub fn allocate_and_zero_array<T>(&mut self, count: usize) -> *mut T {
        let data = self.allocate_array::<T>(count);
        if !data.is_null() {
            unsafe { data.write_bytes(0, count) };
        }
        data
    }
}
