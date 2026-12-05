// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-type-convert-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{profile::SourceLanguage, type_text_util::compile_target::*};

pub const fn source_language_from_target(target: i32) -> SourceLanguage {
    match target {
        GLSL => SourceLanguage::GLSL,
        HLSL => SourceLanguage::HLSL,
        C_SOURCE => SourceLanguage::C,
        CPP_SOURCE | HOST_CPP_SOURCE | CPP_PYTORCH_BINDING => SourceLanguage::CPP,
        CUDA_SOURCE => SourceLanguage::CUDA,
        WGSL => SourceLanguage::WGSL,
        _ => SourceLanguage::Unknown,
    }
}

pub const fn compile_target_from_source_language(language: i32) -> i32 {
    match language {
        value if value == SourceLanguage::GLSL as i32 => GLSL,
        value if value == SourceLanguage::HLSL as i32 => HLSL,
        value if value == SourceLanguage::C as i32 => C_SOURCE,
        value if value == SourceLanguage::CPP as i32 => CPP_SOURCE,
        value if value == SourceLanguage::CUDA as i32 => CUDA_SOURCE,
        _ => TARGET_UNKNOWN,
    }
}
