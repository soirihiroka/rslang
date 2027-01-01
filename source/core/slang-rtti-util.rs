// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-rtti-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    blob::{INVALID_ARG, OUT_OF_MEMORY},
    include_system::{FAIL, OK, SlangResult},
    rtti_info::{FieldDefault, GetRttiInfo, Kind, RttiInfo, Shape, TypeFuncs, TypeFuncsMap},
    slang_string::{SlangString, UnownedStringSlice},
};
use std::{
    alloc::{Layout, alloc, dealloc},
    marker::PhantomData,
    ptr,
};

/// # Safety
/// The destination must be live, aligned, writable storage of the indicated type.
pub unsafe fn set_int(value: i64, ty: &RttiInfo, dst: *mut u8) -> SlangResult {
    unsafe {
        match ty.kind {
            Kind::I32 => dst.cast::<i32>().write(value as i32),
            Kind::U32 => dst.cast::<u32>().write(value as u32),
            Kind::I64 => dst.cast::<i64>().write(value),
            Kind::U64 => dst.cast::<u64>().write(value as u64),
            _ => return FAIL,
        }
    }
    OK
}

/// # Safety
/// The source must be an initialized, aligned value of the indicated type.
pub unsafe fn get_int64(ty: &RttiInfo, src: *const u8) -> i64 {
    unsafe {
        match ty.kind {
            Kind::I32 => *src.cast::<i32>() as i64,
            Kind::U32 => *src.cast::<u32>() as i64,
            Kind::I64 => *src.cast::<i64>(),
            Kind::U64 => *src.cast::<u64>() as i64,
            _ => panic!("expected an integral value"),
        }
    }
}

/// # Safety
/// The source must be an initialized, aligned value of the indicated type.
pub unsafe fn as_double(ty: &RttiInfo, src: *const u8) -> f64 {
    unsafe {
        match ty.kind {
            Kind::F32 => *src.cast::<f32>() as f64,
            Kind::F64 => *src.cast::<f64>(),
            _ => get_int64(ty, src) as f64,
        }
    }
}

/// # Safety
/// The destination must be live, aligned, writable storage of the indicated type.
pub unsafe fn set_from_double(value: f64, ty: &RttiInfo, dst: *mut u8) -> SlangResult {
    unsafe {
        match ty.kind {
            Kind::F32 => dst.cast::<f32>().write(value as f32),
            Kind::F64 => dst.cast::<f64>().write(value),
            _ => return set_int(value as i64, ty, dst),
        }
    }
    OK
}

/// # Safety
/// The source must be an initialized, aligned value of the indicated type.
pub unsafe fn as_bool(ty: &RttiInfo, src: *const u8) -> bool {
    unsafe {
        if ty.kind == Kind::Bool {
            *src.cast::<bool>()
        } else if ty.kind.is_integral() {
            get_int64(ty, src) != 0
        } else {
            as_double(ty, src) != 0.0
        }
    }
}

/// # Safety
/// The descriptor, including field offsets and callbacks, must describe
/// the live value at src and every field visited recursively.
pub unsafe fn is_default(default: FieldDefault, ty: &RttiInfo, src: *const u8) -> bool {
    let expected = default.numeric();
    unsafe {
        match ty.kind {
            k if k.is_integral() => get_int64(ty, src) == expected,
            k if k.is_float() => as_double(ty, src) == expected as f64,
            Kind::Invalid => true,
            Kind::Bool | Kind::Optional => *src.cast::<bool>() == (expected != 0),
            Kind::String => (*src.cast::<SlangString>()).is_empty(),
            Kind::UnownedStringSlice => (*src.cast::<UnownedStringSlice<'_>>()).bytes().is_empty(),
            Kind::List => (*src.cast::<Storage>()).count == 0,
            _ => match &ty.shape {
                Shape::Struct { base, fields, .. } => {
                    base.as_ref()
                        .is_none_or(|b| is_default(FieldDefault::Normal, b, src))
                        && fields.iter().all(|field| {
                            is_default(
                                FieldDefault::from_flags(field.flags),
                                &field.ty,
                                src.add(field.offset as usize),
                            )
                        })
                }
                Shape::Dictionary { is_empty, .. } => is_empty(ty, src),
                Shape::Other { is_default, .. } => is_default.is_some_and(|check| check(ty, src)),
                _ => false,
            },
        }
    }
}

#[derive(Clone, Copy)]
struct Properties {
    zero: bool,
    copy: bool,
    drop: bool,
}
impl Properties {
    const POD: Self = Self {
        zero: true,
        copy: true,
        drop: false,
    };
    fn and(self, rhs: Self) -> Self {
        Self {
            zero: self.zero && rhs.zero,
            copy: self.copy && rhs.copy,
            drop: self.drop || rhs.drop,
        }
    }
}

fn properties(ty: &RttiInfo) -> Properties {
    match &ty.shape {
        Shape::FixedArray { element, .. } | Shape::Optional { element, .. } => properties(element),
        Shape::Struct { base, fields, .. } => {
            let start = base.as_ref().map_or(Properties::POD, properties);
            fields.iter().fold(start, |p, f| p.and(properties(&f.ty)))
        }
        _ => match ty.kind {
            Kind::Invalid => Properties {
                copy: false,
                ..Properties::POD
            },
            Kind::String | Kind::RefPtr => Properties {
                zero: true,
                copy: false,
                drop: true,
            },
            Kind::Dictionary | Kind::List | Kind::Other => Properties {
                zero: false,
                copy: false,
                drop: true,
            },
            _ => Properties::POD,
        },
    }
}
pub fn can_zero_init(ty: &RttiInfo) -> bool {
    properties(ty).zero
}
pub fn can_memcpy(ty: &RttiInfo) -> bool {
    properties(ty).copy
}
pub fn has_dtor(ty: &RttiInfo) -> bool {
    properties(ty).drop
}

// The entire capacity owns live elements, including the tail after shrinking.
#[derive(Default)]
#[repr(C)]
struct Storage {
    data: *mut u8,
    capacity: usize,
    count: usize,
}

#[repr(transparent)]
pub struct RttiList<T> {
    storage: Storage,
    marker: PhantomData<T>,
}
impl<T> Default for RttiList<T> {
    fn default() -> Self {
        Self {
            storage: Storage::default(),
            marker: PhantomData,
        }
    }
}
impl<T> From<Vec<T>> for RttiList<T> {
    fn from(values: Vec<T>) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        let count = values.len();
        let data = Box::into_raw(values.into_boxed_slice()).cast::<T>().cast();
        Self {
            storage: Storage {
                data,
                capacity: count,
                count,
            },
            marker: PhantomData,
        }
    }
}
impl<T> Drop for RttiList<T> {
    fn drop(&mut self) {
        if !self.storage.data.is_null() {
            // Created from a boxed slice or allocated with its exact layout.
            let all =
                ptr::slice_from_raw_parts_mut(self.storage.data.cast::<T>(), self.storage.capacity);
            unsafe { drop(Box::from_raw(all)) };
        }
    }
}
impl<T> RttiList<T> {
    pub fn capacity(&self) -> usize {
        self.storage.capacity
    }
    pub fn values(&self) -> &[T] {
        if self.storage.count == 0 {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(self.storage.data.cast::<T>(), self.storage.count) }
    }
}
impl<T: GetRttiInfo> GetRttiInfo for RttiList<T> {
    fn make_rtti() -> RttiInfo {
        RttiInfo::of::<Self>(Shape::List(T::rtti))
    }
}

fn layout(element: &RttiInfo, count: usize) -> Option<Layout> {
    let bytes = count.checked_mul(element.size as usize)?;
    Layout::from_size_align(bytes, element.alignment as usize)
        .ok()
        .filter(|l| l.size() > 0)
}
unsafe fn new_list(
    map: &mut TypeFuncsMap,
    element: &RttiInfo,
    count: usize,
) -> Result<Storage, SlangResult> {
    let funcs = map.get(element);
    assert!(funcs.is_valid());
    let data = if count == 0 {
        ptr::null_mut()
    } else {
        let layout = layout(element, count).ok_or(OUT_OF_MEMORY)?;
        let data = unsafe { alloc(layout) };
        if data.is_null() {
            return Err(OUT_OF_MEMORY);
        }
        data
    };
    unsafe { funcs.ctor.unwrap()(map, element, data, count) };
    Ok(Storage {
        data,
        capacity: count,
        count,
    })
}
unsafe fn destroy_list(map: &mut TypeFuncsMap, element: &RttiInfo, list: Storage) {
    if list.data.is_null() {
        return;
    }
    let funcs = map.get(element);
    unsafe {
        funcs.dtor.unwrap()(map, element, list.data, list.capacity);
        dealloc(list.data, layout(element, list.capacity).unwrap());
    }
}

/// # Safety
/// dst must point to an initialized RttiList whose element layout and
/// registered operations exactly match element, including alignment.
pub unsafe fn set_list_count(
    map: &mut TypeFuncsMap,
    element: &RttiInfo,
    dst: *mut u8,
    count: isize,
) -> SlangResult {
    let Ok(count) = usize::try_from(count) else {
        return INVALID_ARG;
    };
    let new = match unsafe { new_list(map, element, count) } {
        Ok(v) => v,
        Err(e) => return e,
    };
    let old = unsafe { dst.cast::<Storage>().replace(new) };
    unsafe { destroy_list(map, element, old) };
    OK
}

unsafe fn list_ctor(_: &mut TypeFuncsMap, _: &RttiInfo, dst: *mut u8, count: usize) {
    for i in 0..count {
        unsafe { dst.cast::<Storage>().add(i).write(Storage::default()) };
    }
}
unsafe fn list_dtor(map: &mut TypeFuncsMap, ty: &RttiInfo, dst: *mut u8, count: usize) {
    let Shape::List(resolve) = &ty.shape else {
        unreachable!()
    };
    let element = &resolve();
    for i in 0..count {
        let list = unsafe { dst.cast::<Storage>().add(i).replace(Storage::default()) };
        unsafe { destroy_list(map, element, list) };
    }
}
unsafe fn list_copy(
    map: &mut TypeFuncsMap,
    ty: &RttiInfo,
    dst: *mut u8,
    src: *const u8,
    count: usize,
) {
    let Shape::List(resolve) = &ty.shape else {
        unreachable!()
    };
    let element = &resolve();
    let funcs = map.get(element);
    assert!(funcs.is_valid());
    for i in 0..count {
        let dst = unsafe { &mut *dst.cast::<Storage>().add(i) };
        let src = unsafe { &*src.cast::<Storage>().add(i) };
        if src.count > dst.count {
            // Keep the original allocation live until the copy succeeds.
            // On unwind, destroy the initialized temporary instead.
            struct Allocation<'a> {
                map: &'a mut TypeFuncsMap,
                element: &'a RttiInfo,
                storage: Storage,
            }
            impl Drop for Allocation<'_> {
                fn drop(&mut self) {
                    unsafe {
                        destroy_list(self.map, self.element, std::mem::take(&mut self.storage))
                    };
                }
            }
            let storage =
                unsafe { new_list(map, element, src.count) }.expect("list allocation failed");
            let mut guard = Allocation {
                map,
                element,
                storage,
            };
            unsafe {
                funcs.copy.unwrap()(guard.map, element, guard.storage.data, src.data, src.count)
            };
            std::mem::swap(dst, &mut guard.storage);
        } else {
            unsafe { funcs.copy.unwrap()(map, element, dst.data, src.data, src.count) };
            dst.count = src.count;
        }
    }
}

pub fn default_type_funcs(ty: &RttiInfo) -> TypeFuncs {
    if ty.kind.is_built_in() {
        return match ty.size {
            1 => TypeFuncs::zero_pod::<u8>(),
            2 => TypeFuncs::zero_pod::<u16>(),
            4 => TypeFuncs::zero_pod::<u32>(),
            8 => TypeFuncs::zero_pod::<u64>(),
            _ => TypeFuncs::default(),
        };
    }
    match ty.kind {
        Kind::String => TypeFuncs::for_type::<SlangString>(),
        Kind::UnownedStringSlice => TypeFuncs::for_type::<UnownedStringSlice<'static>>(),
        Kind::List => TypeFuncs::new(list_ctor, list_dtor, list_copy),
        Kind::Struct | Kind::Optional => TypeFuncs::new(
            |map, ty, dst, n| unsafe { ctor_array(map, ty, dst, ty.size as isize, n as isize) },
            |map, ty, dst, n| unsafe { dtor_array(map, ty, dst, ty.size as isize, n as isize) },
            |map, ty, dst, src, n| unsafe {
                copy_array(map, ty, dst, src, ty.size as isize, n as isize)
            },
        ),
        _ => TypeFuncs::default(),
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Construct,
    Copy(*const u8),
    Destroy,
}
impl Operation {
    fn offset(self, bytes: isize) -> Self {
        match self {
            Self::Copy(src) => Self::Copy(src.wrapping_offset(bytes)),
            _ => self,
        }
    }
    unsafe fn invoke(
        self,
        map: &mut TypeFuncsMap,
        funcs: TypeFuncs,
        ty: &RttiInfo,
        dst: *mut u8,
        n: usize,
    ) {
        assert!(funcs.is_valid(), "missing functions for {:?}", ty.kind);
        unsafe {
            match self {
                Self::Construct => funcs.ctor.unwrap()(map, ty, dst, n),
                Self::Copy(src) => funcs.copy.unwrap()(map, ty, dst, src, n),
                Self::Destroy => funcs.dtor.unwrap()(map, ty, dst, n),
            }
        }
    }
}

unsafe fn apply(
    map: &mut TypeFuncsMap,
    ty: &RttiInfo,
    dst: *mut u8,
    stride: isize,
    n: usize,
    op: Operation,
) {
    if n == 0 {
        return;
    }
    let p = properties(ty);
    let size = usize::from(ty.size);
    let packed = stride == size as isize;
    if matches!(op, Operation::Destroy) && !p.drop {
        return;
    }
    // Use real Rust constructors for owning fields, including the empty
    // representation of a shared pointer. No assumptions about Arc's niche.
    if (matches!(op, Operation::Construct) && p.zero)
        || (matches!(op, Operation::Copy(_)) && p.copy)
    {
        let width = if packed { n * size } else { size };
        for i in 0..if packed { 1 } else { n } {
            let offset = stride * i as isize;
            let dst = dst.wrapping_offset(offset);
            unsafe {
                match op.offset(offset) {
                    Operation::Construct => dst.write_bytes(0, width),
                    Operation::Copy(src) => src.copy_to_nonoverlapping(dst, width),
                    Operation::Destroy => unreachable!(),
                }
            }
        }
        if !p.drop {
            return;
        }
    }
    match &ty.shape {
        Shape::FixedArray { element, count } => {
            let element_stride = element.size as isize;
            if packed {
                unsafe { apply(map, element, dst, element_stride, n * count, op) };
            } else {
                for i in 0..n {
                    let delta = i as isize * stride;
                    unsafe {
                        apply(
                            map,
                            element,
                            dst.wrapping_offset(delta),
                            element_stride,
                            *count,
                            op.offset(delta),
                        )
                    };
                }
            }
        }
        Shape::Struct { .. } => {
            let mut current = Some(ty);
            while let Some(ty) = current {
                let Shape::Struct { base, fields, .. } = &ty.shape else {
                    unreachable!()
                };
                for field in fields {
                    let delta = field.offset as isize;
                    unsafe {
                        apply(
                            map,
                            &field.ty,
                            dst.wrapping_offset(delta),
                            stride,
                            n,
                            op.offset(delta),
                        )
                    };
                }
                current = base.as_ref();
            }
        }
        Shape::Optional {
            element,
            value_offset,
        } => {
            let delta = *value_offset as isize;
            unsafe {
                apply(map, &bool::rtti(), dst, stride, n, op);
                apply(
                    map,
                    element,
                    dst.wrapping_offset(delta),
                    stride,
                    n,
                    op.offset(delta),
                );
            }
        }
        _ => {
            let funcs = match &ty.shape {
                Shape::RefPointer(_, funcs) => *funcs,
                _ => map.get(ty),
            };
            if packed {
                unsafe { op.invoke(map, funcs, ty, dst, n) };
            } else {
                for i in 0..n {
                    let delta = i as isize * stride;
                    unsafe {
                        op.offset(delta)
                            .invoke(map, funcs, ty, dst.wrapping_offset(delta), 1)
                    };
                }
            }
        }
    }
}

/// # Safety
/// Each destination must be unique, writable, aligned storage matching the
/// descriptor, its size, field offsets and registered operations. All-zero
/// POD fields must be valid. Each slot must be uninitialized or trivially
/// overwritable, with no overlapping elements.
pub unsafe fn ctor_array(
    map: &mut TypeFuncsMap,
    ty: &RttiInfo,
    dst: *mut u8,
    stride: isize,
    count: isize,
) {
    unsafe {
        apply(
            map,
            ty,
            dst,
            stride,
            count.max(0) as usize,
            Operation::Construct,
        )
    };
}
/// # Safety
/// Source and destination must be disjoint initialized arrays with the
/// indicated stride and layout. Every descriptor and registered callback
/// must match its Rust value, including nested list elements and fields.
pub unsafe fn copy_array(
    map: &mut TypeFuncsMap,
    ty: &RttiInfo,
    dst: *mut u8,
    src: *const u8,
    stride: isize,
    count: isize,
) {
    unsafe {
        apply(
            map,
            ty,
            dst,
            stride,
            count.max(0) as usize,
            Operation::Copy(src),
        )
    };
}
/// # Safety
/// Each slot must contain an initialized value matching the descriptor and
/// registered operations. No element may be used or dropped again afterward.
pub unsafe fn dtor_array(
    map: &mut TypeFuncsMap,
    ty: &RttiInfo,
    dst: *mut u8,
    stride: isize,
    count: isize,
) {
    unsafe {
        apply(
            map,
            ty,
            dst,
            stride,
            count.max(0) as usize,
            Operation::Destroy,
        )
    };
}

/// Build a JSON record descriptor with compile-time field offsets.
#[macro_export]
macro_rules! make_struct_rtti {
    ($record:ty, $( $field:ident : $ty:ty $(=> $flags:expr)? ),* $(,)?) => {
        impl $crate::rtti_info::GetRttiInfo for $record {
            fn make_rtti() -> $crate::rtti_info::RttiInfo {
                let mut builder = $crate::rtti_info::StructBuilder::<Self>::new(stringify!($record), None);
                builder.ignore_unknown_fields();
                $(
                    let _: fn(&Self) -> *const $ty = |s| std::ptr::addr_of!(s.$field);
                    builder.add_field(
                        stringify!($field),
                        <$ty as $crate::rtti_info::GetRttiInfo>::rtti(),
                        std::mem::offset_of!(Self, $field),
                        0 $(| $flags)?,
                    );
                )*
                builder.make()
            }
        }
    };
}
