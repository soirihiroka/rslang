// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-relative-ptr.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{marker::PhantomData, ptr};

pub trait RelativeOffset: Copy {
    const ZERO: Self;

    fn from_i64(value: i64) -> Option<Self>;
    fn to_i64(self) -> i64;
}

impl RelativeOffset for i32 {
    const ZERO: Self = 0;

    fn from_i64(value: i64) -> Option<Self> {
        value.try_into().ok()
    }

    fn to_i64(self) -> i64 {
        i64::from(self)
    }
}

impl RelativeOffset for i64 {
    const ZERO: Self = 0;

    fn from_i64(value: i64) -> Option<Self> {
        Some(value)
    }

    fn to_i64(self) -> i64 {
        self
    }
}

/// A signed byte displacement from the address of this field. Zero encodes null.
/// Use `copy_target_from` to assign a pointer at a new address to the same target.
#[repr(transparent)]
pub struct RelativePtr<T, O> {
    offset: O,
    target: PhantomData<fn() -> T>,
}

pub type RelativePtr32<T> = RelativePtr<T, i32>;
pub type RelativePtr64<T> = RelativePtr<T, i64>;

impl<T, O: RelativeOffset> Default for RelativePtr<T, O> {
    fn default() -> Self {
        Self::from_offset(O::ZERO)
    }
}

impl<T, O: RelativeOffset> RelativePtr<T, O> {
    pub const fn from_offset(offset: O) -> Self {
        Self {
            offset,
            target: PhantomData,
        }
    }

    pub const fn offset(&self) -> O {
        self.offset
    }

    /// Get the address computed from this field. Dereferencing the result
    /// requires valid exposed provenance for the target, as provided by `set`.
    /// Use `target_in` when interpreting bytes from a relocated or mapped image.
    pub fn get(&self) -> *mut T {
        let offset = self.offset.to_i64();
        if offset == 0 {
            return ptr::null_mut();
        }
        let address = ptr::from_ref(self)
            .addr()
            .wrapping_add_signed(offset as isize);
        ptr::with_exposed_provenance_mut(address)
    }

    /// Resolve an encoded pointer without forming a memory address.
    pub fn target_index(&self, field_index: usize) -> Option<usize> {
        let offset = isize::try_from(self.offset.to_i64()).ok()?;
        if offset == 0 {
            return None;
        }
        field_index.checked_add_signed(offset)
    }

    /// Resolve a pointer using the allocation that holds the whole image.
    /// A successful result has space and alignment for `T`. The caller must
    /// establish that the bytes form a valid `T` before dereferencing it.
    pub fn target_in(&self, image: &[u8], field_index: usize) -> Option<*const T> {
        image.get(field_index..field_index.checked_add(size_of::<O>())?)?;
        let index = self.target_index(field_index)?;
        let extent = image.get(index..index.checked_add(size_of::<T>())?)?;
        let target = extent.as_ptr().cast::<T>();
        target.is_aligned().then_some(target)
    }

    /// Assign a pointer after placing this field at its final address.
    /// Returns false and retains the old value if the distance does not fit.
    pub fn set(&mut self, target: *mut T) -> bool {
        let offset = if target.is_null() {
            0
        } else {
            target
                .expose_provenance()
                .wrapping_sub(ptr::from_ref(self).addr()) as isize as i64
        };
        let Some(offset) = O::from_i64(offset) else {
            return false;
        };
        self.offset = offset;
        true
    }

    pub fn copy_target_from(&mut self, other: &Self) -> bool {
        self.set(other.get())
    }
}
