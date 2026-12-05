// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-offset-container.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    alloc::{self, Layout},
    ffi::CStr,
    marker::PhantomData,
    mem::{MaybeUninit, align_of, size_of},
    ptr::{self, NonNull},
    slice,
};

pub const NULL_OFFSET: u32 = 0;
pub const START_OFFSET: u32 = size_of::<u64>() as u32;
pub const MAX_OFFSET: u32 = u32::MAX;

#[repr(transparent)]
#[derive(Debug)]
pub struct Offset32Ptr<T> {
    raw: u32,
    marker: PhantomData<fn() -> T>,
}

impl<T> Copy for Offset32Ptr<T> {}

impl<T> Clone for Offset32Ptr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Default for Offset32Ptr<T> {
    fn default() -> Self {
        Self::from_raw(NULL_OFFSET)
    }
}

impl<T> PartialEq for Offset32Ptr<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl<T> Eq for Offset32Ptr<T> {}

impl<T> PartialOrd for Offset32Ptr<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Offset32Ptr<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.raw.cmp(&other.raw)
    }
}

impl<T> Offset32Ptr<T> {
    pub const fn from_raw(raw: u32) -> Self {
        Self {
            raw,
            marker: PhantomData,
        }
    }

    pub const fn raw(self) -> u32 {
        self.raw
    }

    pub const fn is_null(self) -> bool {
        self.raw == NULL_OFFSET
    }

    pub const fn offset(self, elements: isize) -> Self {
        let bytes = (size_of::<T>() as u32).wrapping_mul(elements as u32);
        Self::from_raw(self.raw.wrapping_add(bytes))
    }

    pub fn as_reference(self) -> Offset32Ref<T> {
        assert!(!self.is_null(), "null offset reference");
        Offset32Ref(self)
    }
}

#[repr(transparent)]
#[derive(Debug)]
pub struct Offset32Ref<T>(Offset32Ptr<T>);

impl<T> Copy for Offset32Ref<T> {}

impl<T> Clone for Offset32Ref<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Offset32Ref<T> {
    pub const fn as_pointer(self) -> Offset32Ptr<T> {
        self.0
    }
}

#[repr(C)]
#[derive(Debug)]
pub struct Offset32Array<T> {
    data: Offset32Ptr<T>,
    count: u32,
}

impl<T> Copy for Offset32Array<T> {}

impl<T> Clone for Offset32Array<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Default for Offset32Array<T> {
    fn default() -> Self {
        Self::new(Offset32Ptr::default(), 0)
    }
}

impl<T> Offset32Array<T> {
    pub const fn new(data: Offset32Ptr<T>, count: u32) -> Self {
        Self { data, count }
    }

    pub const fn len(self) -> u32 {
        self.count
    }

    pub const fn is_empty(self) -> bool {
        self.count == 0
    }

    pub const fn begin(self) -> Offset32Ptr<T> {
        self.data
    }

    pub const fn end(self) -> Offset32Ptr<T> {
        self.data.offset(self.count as isize)
    }

    pub fn at(self, index: usize) -> Offset32Ref<T> {
        assert!(
            index < self.count as usize,
            "offset array index out of bounds"
        );
        self.data.offset(index as isize).as_reference()
    }

    pub fn iter(self) -> impl ExactSizeIterator<Item = Offset32Ref<T>> {
        (0..self.count as usize).map(move |index| self.at(index))
    }
}

/// The string begins with its byte length, followed by the bytes and a zero terminator.
#[repr(transparent)]
pub struct OffsetString(u8);

impl OffsetString {
    pub const SIZE_BASE: u8 = 251;
    pub const MAX_SIZE_ENCODING: usize = 5;

    pub fn encode_size(size: u32, encoded: &mut [u8; Self::MAX_SIZE_ENCODING]) -> usize {
        if size <= u32::from(Self::SIZE_BASE) {
            encoded[0] = size as u8;
            return 1;
        }

        let width = (u32::BITS - size.leading_zeros()).div_ceil(8) as usize;
        encoded[0] = Self::SIZE_BASE + width as u8;
        encoded[1..=width].copy_from_slice(&size.to_le_bytes()[..width]);
        1 + width
    }

    pub fn decode_size(bytes: &[u8]) -> Option<(usize, &[u8])> {
        let (&first, bytes) = bytes.split_first()?;
        if first <= Self::SIZE_BASE {
            return Some((usize::from(first), bytes));
        }

        let width = usize::from(first - Self::SIZE_BASE);
        let (encoded, remaining) = bytes.split_at_checked(width)?;
        let mut size = [0; 4];
        size[..width].copy_from_slice(encoded);
        Some((u32::from_le_bytes(size) as usize, remaining))
    }

    pub fn allocation_size(string_size: u32) -> Option<usize> {
        let mut encoded = [0; Self::MAX_SIZE_ENCODING];
        let header = Self::encode_size(string_size, &mut encoded);
        (string_size as usize).checked_add(header + 1)
    }

    pub fn get_slice(bytes: &[u8]) -> Option<&[u8]> {
        let (size, contents) = Self::decode_size(bytes)?;
        contents.get(..size)
    }

    pub fn get_c_str(bytes: &[u8]) -> Option<&CStr> {
        let (size, contents) = Self::decode_size(bytes)?;
        let terminated = contents.get(..=size)?;
        CStr::from_bytes_until_nul(terminated).ok()
    }
}

/// An offset is relative to the beginning of this byte range.
#[derive(Default)]
pub struct OffsetBase<'a> {
    bytes: &'a [MaybeUninit<u8>],
}

impl<'a> OffsetBase<'a> {
    pub fn bytes(&self) -> &'a [MaybeUninit<u8>] {
        self.bytes
    }

    pub fn first(&self) -> Option<*const u8> {
        self.bytes
            .get(START_OFFSET as usize..)
            .map(|bytes| bytes.as_ptr().cast())
    }

    pub fn get_raw(&self, offset: u32, size: usize) -> Option<*const u8> {
        let offset = checked_offset_range(self.bytes.len(), offset, size)?;
        Some(self.bytes[offset..].as_ptr().cast())
    }

    /// Checks the fixed-size range. The caller verifies alignment and value validity before access.
    pub fn as_raw<T>(&self, pointer: Offset32Ptr<T>) -> Option<*const T> {
        Some(self.get_raw(pointer.raw(), size_of::<T>())?.cast())
    }

    /// Checks the fixed-size range and panics if it is invalid. It does not dereference the result.
    pub fn as_raw_reference<T>(&self, reference: Offset32Ref<T>) -> *const T {
        self.as_raw(reference.as_pointer())
            .expect("offset reference outside backing storage")
    }

    pub fn get_offset<T>(&self, pointer: *const T) -> Option<u32> {
        if pointer.is_null() {
            return Some(NULL_OFFSET);
        }

        let distance = pointer.addr().checked_sub(self.bytes.as_ptr().addr())?;
        if distance == 0 || distance >= self.bytes.len() {
            return None;
        }
        u32::try_from(distance).ok()
    }

    pub fn as_pointer<T>(&self, pointer: *const T) -> Option<Offset32Ptr<T>> {
        Some(Offset32Ptr::from_raw(self.get_offset(pointer)?))
    }

    pub fn as_reference<T>(&self, pointer: *const T) -> Option<Offset32Ref<T>> {
        let offset = self.as_pointer(pointer)?;
        (!offset.is_null()).then(|| offset.as_reference())
    }
}

#[derive(Default)]
pub struct MemoryOffsetBase<'a>(OffsetBase<'a>);

impl<'a> MemoryOffsetBase<'a> {
    pub fn set(&mut self, bytes: &'a [u8]) {
        // MaybeUninit<u8> has the layout of u8 and permits all initialized bytes.
        self.0.bytes = unsafe { slice::from_raw_parts(bytes.as_ptr().cast(), bytes.len()) };
    }

    pub fn as_base(&self) -> &OffsetBase<'a> {
        &self.0
    }
}

pub struct OffsetContainer {
    data: NonNull<u8>,
    layout: Layout,
    len: usize,
}

impl Default for OffsetContainer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for OffsetContainer {
    fn drop(&mut self) {
        unsafe { alloc::dealloc(self.data.as_ptr(), self.layout) };
    }
}

impl OffsetContainer {
    pub fn new() -> Self {
        let layout = Layout::from_size_align(2048, align_of::<u128>()).unwrap();
        let data = NonNull::new(unsafe { alloc::alloc(layout) })
            .unwrap_or_else(|| alloc::handle_alloc_error(layout));
        let len = START_OFFSET as usize;
        unsafe { data.as_ptr().write_bytes(0, len) };
        Self { data, layout, len }
    }

    pub fn as_base(&self) -> OffsetBase<'_> {
        let bytes = unsafe { slice::from_raw_parts(self.data.as_ptr().cast(), self.len) };
        OffsetBase { bytes }
    }

    pub const fn capacity(&self) -> usize {
        self.layout.size()
    }

    pub fn allocate(&mut self, size: usize) -> Option<NonNull<u8>> {
        self.allocate_aligned(size, 1)
    }

    pub fn allocate_aligned(&mut self, size: usize, alignment: usize) -> Option<NonNull<u8>> {
        let (offset, end) = allocation_range(self.len, size, alignment)?;
        self.reserve(end, alignment)?;
        self.len = end;
        Some(unsafe { self.data.add(offset) })
    }

    pub fn allocate_and_zero(&mut self, size: usize, alignment: usize) -> Option<NonNull<u8>> {
        let result = self.allocate_aligned(size, alignment)?;
        unsafe { result.as_ptr().write_bytes(0, size) };
        Some(result)
    }

    pub fn fix_alignment(&mut self, alignment: usize) {
        let _ = self.allocate_aligned(0, alignment);
    }

    fn reserve(&mut self, minimum: usize, alignment: usize) -> Option<()> {
        let old_capacity = self.capacity();
        let new_capacity = if minimum > old_capacity {
            old_capacity
                .saturating_add(old_capacity / 2)
                .max(minimum)
                .min(MAX_OFFSET as usize)
        } else {
            old_capacity
        };
        let new_alignment = alignment.max(self.layout.align());
        if new_capacity == old_capacity && new_alignment == self.layout.align() {
            return Some(());
        }

        let new_layout = Layout::from_size_align(new_capacity, new_alignment).ok()?;
        let data = if new_alignment == self.layout.align() {
            NonNull::new(unsafe { alloc::realloc(self.data.as_ptr(), self.layout, new_capacity) })?
        } else {
            let data = NonNull::new(unsafe { alloc::alloc(new_layout) })?;
            unsafe {
                ptr::copy_nonoverlapping(self.data.as_ptr(), data.as_ptr(), self.len);
                alloc::dealloc(self.data.as_ptr(), self.layout);
            }
            data
        };
        self.data = data;
        self.layout = new_layout;
        Some(())
    }

    /// Allocates one default value. Serializable records must represent padding as initialized fields.
    pub fn new_object<T: Copy + Default>(&mut self) -> Offset32Ptr<T> {
        self.new_array::<T>(1).begin()
    }

    /// Allocates consecutive default values. Serializable records must represent padding as
    /// initialized fields because typed writes may leave implicit padding uninitialized.
    pub fn new_array<T: Copy + Default>(&mut self, count: usize) -> Offset32Array<T> {
        let width = size_of::<T>();
        assert_ne!(width, 0, "offset records must have a nonzero size");
        if count == 0 || count > MAX_OFFSET as usize {
            return Offset32Array::default();
        }
        let Some(size) = width.checked_mul(count) else {
            return Offset32Array::default();
        };

        let Some(data) = self.allocate_aligned(size, align_of::<T>()) else {
            return Offset32Array::default();
        };
        let records = data.as_ptr().cast::<T>();
        for index in 0..count {
            unsafe { records.add(index).write(T::default()) };
        }
        Offset32Array::new(self.as_base().as_pointer(records).unwrap(), count as u32)
    }

    pub fn new_string(&mut self, text: &[u8]) -> Offset32Ptr<OffsetString> {
        if text.len() > MAX_OFFSET as usize - OffsetString::MAX_SIZE_ENCODING - 1 {
            return Offset32Ptr::default();
        }

        let mut header = [0; OffsetString::MAX_SIZE_ENCODING];
        let size = OffsetString::encode_size(text.len() as u32, &mut header);
        let Some(data) = self.allocate(size + text.len() + 1) else {
            return Offset32Ptr::default();
        };
        let raw = data.as_ptr();
        unsafe {
            ptr::copy_nonoverlapping(header.as_ptr(), raw, size);
            ptr::copy_nonoverlapping(text.as_ptr(), raw.add(size), text.len());
            raw.add(size + text.len()).write(0);
        }
        self.as_base().as_pointer(raw.cast()).unwrap()
    }

    pub fn new_c_string(&mut self, text: Option<&CStr>) -> Offset32Ptr<OffsetString> {
        text.map_or_else(Offset32Ptr::default, |text| {
            self.new_string(text.to_bytes())
        })
    }

    /// The bytes contain an initialized, valid value of T at the reference.
    ///
    /// # Safety
    ///
    /// The caller must ensure that T is valid at this offset and has no incompatible aliases.
    pub unsafe fn as_mut<T>(&mut self, reference: Offset32Ref<T>) -> &mut T {
        let offset = checked_offset_range(self.len, reference.as_pointer().raw(), size_of::<T>())
            .expect("offset reference outside backing storage");
        let pointer = unsafe { self.data.as_ptr().add(offset) }.cast::<T>();
        assert!(pointer.is_aligned(), "misaligned offset reference");
        unsafe { &mut *pointer }
    }
}

fn checked_offset_range(len: usize, offset: u32, size: usize) -> Option<usize> {
    let offset = offset as usize;
    (offset != 0 && len.checked_sub(offset)? >= size).then_some(offset)
}

fn allocation_range(len: usize, size: usize, alignment: usize) -> Option<(usize, usize)> {
    if !alignment.is_power_of_two() {
        return None;
    }

    let maximum = MAX_OFFSET as usize;
    let mask = alignment - 1;
    if len > maximum.checked_sub(mask)? {
        return None;
    }
    let offset = (len + mask) & !mask;
    if size > maximum - offset {
        return None;
    }
    Some((offset, offset + size))
}
