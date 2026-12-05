// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-byte-encode-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

/// Returns the highest set bit index or -1 for zero.
pub const fn calc_msb32(value: u32) -> i32 {
    31 - value.leading_zeros() as i32
}

/// Lookup used by the upstream non-intrinsic implementation of the 8-bit query.
pub const MSB8: [i8; 256] = {
    let mut result = [0; 256];
    let mut value = 0;
    while value < result.len() {
        result[value] = calc_msb32(value as u32) as i8;
        value += 1;
    }
    result
};

/// Returns the highest set bit index or -1 for zero. The value must fit in eight bits.
pub const fn calc_msb8(value: u32) -> i32 {
    MSB8[value as usize] as i32
}
