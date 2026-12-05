// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-compiler.cpp at 3024065830519bee5e45a13599ee5a6051edd90b.

/// Whether the version is a supported Slang language version.
pub const fn is_valid_slang_language_version(version: i32) -> bool {
    matches!(version, 2018 | 2025 | 2026 | 2027)
}

/// Whether the version identifies a supported GLSL dialect.
pub const fn is_valid_glsl_version(version: i32) -> bool {
    matches!(
        version,
        100 | 110
            | 120
            | 130
            | 140
            | 150
            | 300
            | 310
            | 320
            | 330
            | 400
            | 410
            | 420
            | 430
            | 440
            | 450
            | 460
    )
}
