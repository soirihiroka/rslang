// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-slice-allocator.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    blob::{SlangBlob, TERMINATED_CHARS_UUID},
    castable::{ComPtr, SlangCastable, SlangInterface},
    memory_arena::MemoryArena,
    string_slice_pool::StringSlice,
};
use std::{
    cell::{Ref, RefCell},
    ffi::CStr,
    marker::PhantomData,
    slice,
};

/// A counted byte string with a trailing zero. Interior zeros are data.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TerminatedCharSlice<'a> {
    data: *const u8,
    count: isize,
    lifetime: PhantomData<&'a [u8]>,
}

impl Default for TerminatedCharSlice<'_> {
    fn default() -> Self {
        Self::new(b"\0")
    }
}

impl<'a> TerminatedCharSlice<'a> {
    pub fn new(terminated: &'a [u8]) -> Self {
        assert_eq!(terminated.last(), Some(&0));
        Self {
            data: terminated.as_ptr(),
            count: (terminated.len() - 1) as isize,
            lifetime: PhantomData,
        }
    }
    pub fn terminated(self) -> &'a [u8] {
        // Only constructed from terminated data that outlives the slice.
        unsafe { slice::from_raw_parts(self.data, self.count as usize + 1) }
    }
    pub fn bytes(self) -> &'a [u8] {
        &self.terminated()[..self.count as usize]
    }
}

impl PartialEq for TerminatedCharSlice<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes() == other.bytes()
    }
}

impl Eq for TerminatedCharSlice<'_> {}

pub struct SliceUtil;

impl SliceUtil {
    pub fn to_list(slices: &[TerminatedCharSlice<'_>]) -> Vec<Vec<u8>> {
        slices.iter().map(|s| s.bytes().to_vec()).collect()
    }

    pub fn as_terminated_char_slice(value: &StringSlice) -> TerminatedCharSlice<'_> {
        if value.bytes().is_empty() {
            TerminatedCharSlice::default()
        } else {
            TerminatedCharSlice::new(value.terminated())
        }
    }

    pub fn as_char_slice(value: &StringSlice) -> &[u8] {
        value.bytes()
    }

    pub fn as_com_slice<I: SlangInterface>(values: &[ComPtr<I>]) -> &[*mut I] {
        // ComPtr is repr(transparent) over the single interface pointer.
        unsafe { slice::from_raw_parts(values.as_ptr().cast(), values.len()) }
    }

    /// # Safety
    /// Each non-null pointer must refer to a live interface that can be retained.
    pub unsafe fn to_com_ptr_list<I: SlangInterface>(values: &[*mut I]) -> Vec<ComPtr<I>> {
        values
            .iter()
            .map(|&p| unsafe { ComPtr::from_borrowed(p) })
            .collect()
    }

    pub fn get_terminated(blob: &ComPtr<SlangBlob>) -> Option<TerminatedCharSlice<'_>> {
        let size = blob.buffer_size();
        if size == 0 {
            return Some(TerminatedCharSlice::default());
        }
        let data = blob.buffer_pointer();
        assert!(!data.is_null() && size <= isize::MAX as usize);
        // The blob keeps its buffer readable. A successful SlangTerminatedChars
        // cast guarantees one more readable byte at the logical end.
        let len = if unsafe { *data.add(size - 1) } == 0 {
            size
        } else {
            let castable = blob.query::<SlangCastable>().ok()?;
            if castable.cast_as(&TERMINATED_CHARS_UUID).is_null() {
                return None;
            }
            assert!(size < isize::MAX as usize);
            size + 1
        };
        Some(TerminatedCharSlice::new(unsafe {
            slice::from_raw_parts(data, len)
        }))
    }

    pub fn to_terminated_char_slice<'a>(
        allocator: &'a SliceAllocator,
        blob: &'a ComPtr<SlangBlob>,
    ) -> TerminatedCharSlice<'a> {
        Self::get_terminated(blob).unwrap_or_else(|| allocator.allocate(blob.buffer().unwrap()))
    }

    /// Leave storage untouched when borrowing from the blob. Otherwise its
    /// final byte contains the terminator and is excluded from the slice count.
    pub fn to_terminated_in_storage<'a>(
        storage: &'a mut Vec<u8>,
        blob: &'a ComPtr<SlangBlob>,
    ) -> TerminatedCharSlice<'a> {
        if let Some(slice) = Self::get_terminated(blob) {
            return slice;
        }
        storage.clear();
        storage.extend_from_slice(blob.buffer().unwrap());
        storage.push(0);
        TerminatedCharSlice::new(storage)
    }
}

pub struct SliceAllocator {
    arena: RefCell<MemoryArena>,
}

impl Default for SliceAllocator {
    fn default() -> Self {
        Self {
            arena: RefCell::new(MemoryArena::new(2097152, MemoryArena::MIN_ALIGNMENT)),
        }
    }
}

impl SliceAllocator {
    pub fn arena(&self) -> Ref<'_, MemoryArena> {
        self.arena.borrow()
    }
    pub fn arena_mut(&mut self) -> &mut MemoryArena {
        self.arena.get_mut()
    }

    /// Interleave non-string allocations without invalidating borrowed slices.
    pub fn allocate_raw(&self, size: usize) -> *mut u8 {
        self.arena.borrow_mut().allocate(size)
    }

    pub fn allocate(&self, bytes: &[u8]) -> TerminatedCharSlice<'_> {
        let data = self.arena.borrow_mut().allocate_string(bytes);
        // Shared access can only append. Rewinding or releasing requires
        // exclusive access to the allocator, so existing slices stay valid.
        TerminatedCharSlice::new(unsafe { slice::from_raw_parts(data, bytes.len() + 1) })
    }

    pub fn allocate_c_str(&self, value: &CStr) -> TerminatedCharSlice<'_> {
        self.allocate(value.to_bytes())
    }

    pub fn allocate_list<T: AsRef<[u8]>>(&self, values: &[T]) -> &[TerminatedCharSlice<'_>] {
        if values.is_empty() {
            return &[];
        }
        let out = self
            .arena
            .borrow_mut()
            .allocate_array::<TerminatedCharSlice<'_>>(values.len());
        assert!(!out.is_null());
        for (i, value) in values.iter().enumerate() {
            unsafe { out.add(i).write(self.allocate(value.as_ref())) };
        }
        unsafe { slice::from_raw_parts(out, values.len()) }
    }

    pub fn deallocate_all(&mut self) {
        self.arena_mut().deallocate_all();
    }
}
