// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-base-type-info.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::type_system_shared::BaseType;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(C)]
pub struct BaseTypeInfo {
    pub size_in_bytes: u8,
    pub flags: u8,
    pub base_type: u8,
}

impl BaseTypeInfo {
    pub const SIGNED: u8 = 0x1;
    pub const FLOATING_POINT: u8 = 0x2;
    pub const INTEGER: u8 = 0x4;

    pub fn get_info(base_type: BaseType) -> &'static Self {
        &PRIMITIVES[base_type as usize].0
    }

    pub fn as_text(base_type: BaseType) -> &'static [u8] {
        if let Some((_, text)) = PRIMITIVES.get(base_type as usize) {
            text
        } else {
            debug_assert!(false, "unknown basic type");
            b""
        }
    }

    pub fn check() -> bool {
        let consistent = PRIMITIVES
            .iter()
            .enumerate()
            .all(|(index, (info, _))| info.base_type as usize == index);
        debug_assert!(consistent, "inconsistent primitive type table");
        consistent
    }
}

const fn info<T>(
    base_type: BaseType,
    flags: u8,
    text: &'static [u8],
) -> (BaseTypeInfo, &'static [u8]) {
    (
        BaseTypeInfo {
            size_in_bytes: size_of::<T>() as u8,
            flags,
            base_type: base_type as u8,
        },
        text,
    )
}

const INTEGER: u8 = BaseTypeInfo::INTEGER;
const SIGNED: u8 = INTEGER | BaseTypeInfo::SIGNED;
const FLOAT: u8 = BaseTypeInfo::FLOATING_POINT;

const PRIMITIVES: [(BaseTypeInfo, &[u8]); BaseType::CountOfPrimitives as usize] = [
    info::<()>(BaseType::Void, 0, b"void"),
    info::<bool>(BaseType::Bool, 0, b"bool"),
    info::<i8>(BaseType::Int8, SIGNED, b"int8_t"),
    info::<i16>(BaseType::Int16, SIGNED, b"int16_t"),
    info::<i32>(BaseType::Int, SIGNED, b"int"),
    info::<i64>(BaseType::Int64, SIGNED, b"int64_t"),
    info::<u8>(BaseType::UInt8, INTEGER, b"uint8_t"),
    info::<u16>(BaseType::UInt16, INTEGER, b"uint16_t"),
    info::<u32>(BaseType::UInt, INTEGER, b"uint"),
    info::<u64>(BaseType::UInt64, INTEGER, b"uint64_t"),
    info::<u16>(BaseType::Half, FLOAT, b"half"),
    info::<f32>(BaseType::Float, FLOAT, b"float"),
    info::<f64>(BaseType::Double, FLOAT, b"double"),
    info::<i8>(BaseType::Char, SIGNED, b"char"),
    info::<isize>(BaseType::IntPtr, SIGNED, b"intptr_t"),
    info::<usize>(BaseType::UIntPtr, INTEGER, b"uintptr_t"),
];
