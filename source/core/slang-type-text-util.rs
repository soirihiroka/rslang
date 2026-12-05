// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-type-text-util.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::name_value::{NamesDescriptionValue, ValueInt, find_name, find_value, split_names};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum FileSystemType {
    Default = 0,
    LoadFile = 1,
    Os = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompileTargetInfo {
    pub target: i32,
    pub extensions: &'static [u8],
    pub names: &'static [u8],
    pub description: Option<&'static [u8]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UnknownName;

pub const LANGUAGE_VERSION_UNKNOWN: i32 = 0;
pub const LANGUAGE_VERSION_LEGACY: i32 = 2018;
pub const LANGUAGE_VERSION_2025: i32 = 2025;
pub const LANGUAGE_VERSION_2026: i32 = 2026;
pub const LANGUAGE_VERSION_202C: i32 = 2027;

const SOURCE_LANGUAGE_UNKNOWN: i32 = 0;
const PASS_THROUGH_NONE: i32 = 0;
const ARCHIVE_TYPE_UNDEFINED: i32 = 0;
const TARGET_UNKNOWN: i32 = 0;
const SCALAR_TYPE_NONE: u32 = 0;

const fn option_info(
    value: ValueInt,
    names: &'static [u8],
    description: &'static [u8],
) -> NamesDescriptionValue<'static> {
    NamesDescriptionValue {
        value,
        names,
        description: Some(description),
    }
}

const fn target_info(
    target: i32,
    extensions: &'static [u8],
    names: &'static [u8],
    description: Option<&'static [u8]>,
) -> CompileTargetInfo {
    CompileTargetInfo {
        target,
        extensions,
        names,
        description,
    }
}

// Each table uses the values from the pinned public slang.h. Lookup order is
// significant for shared extensions such as obj and ll.
const SCALAR_TYPES: &[(u32, &[u8])] = &[
    (0, b"none"),
    (1, b"void"),
    (2, b"bool"),
    (7, b"half"),
    (11, b"uint8_t"),
    (10, b"int8_t"),
    (13, b"uint16_t"),
    (12, b"int16_t"),
    (4, b"uint32_t"),
    (3, b"int32_t"),
    (5, b"int64_t"),
    (6, b"uint64_t"),
    (8, b"float"),
    (9, b"double"),
    (14, b"intptr_t"),
    (15, b"uintptr_t"),
    (16, b"bfloat16"),
    (17, b"float_e4m3"),
    (18, b"float_e5m2"),
];

const COMPILE_TARGET_INFOS: &[CompileTargetInfo] = &[
    target_info(0, b"", b"unknown", None),
    target_info(1, b"", b"none", None),
    target_info(5, b"hlsl,fx", b"hlsl", Some(b"HLSL source code")),
    target_info(8, b"dxbc", b"dxbc", Some(b"DirectX shader bytecode binary")),
    target_info(
        9,
        b"dxbc-asm",
        b"dxbc-asm,dxbc-assembly",
        Some(b"DirectX shader bytecode assembly"),
    ),
    target_info(
        10,
        b"dxil",
        b"dxil",
        Some(b"DirectX Intermediate Language binary"),
    ),
    target_info(
        11,
        b"dxil-asm",
        b"dxil-asm,dxil-assembly",
        Some(b"DirectX Intermediate Language assembly"),
    ),
    target_info(
        2,
        b"glsl,vert,frag,geom,tesc,tese,comp",
        b"glsl",
        Some(b"GLSL(Vulkan) source code"),
    ),
    target_info(6, b"spv", b"spirv", Some(b"SPIR-V binary")),
    target_info(
        7,
        b"spv-asm",
        b"spirv-asm,spirv-assembly",
        Some(b"SPIR-V assembly"),
    ),
    target_info(12, b"c", b"c", Some(b"C source code")),
    target_info(13, b"cpp,c++,cxx", b"cpp,c++,cxx", Some(b"C++ source code")),
    target_info(32, b"hpp", b"hpp", Some(b"C++ source header")),
    target_info(
        23,
        b"cpp,c++,cxx",
        b"torch,torch-binding,torch-cpp,torch-cpp-binding",
        Some(b"C++ for pytorch binding"),
    ),
    target_info(
        21,
        b"cpp,c++,cxx",
        b"host-cpp,host-c++,host-cxx",
        Some(b"C++ source for host execution"),
    ),
    target_info(14, b"exe", b"exe,executable", Some(b"Executable binary")),
    target_info(
        15,
        b"shader-dll,shader-so",
        b"shader-sharedlib,shader-sharedlibrary,shader-dll",
        Some(b"Shared library/Dll for shader kernel"),
    ),
    target_info(
        27,
        b"dll,so",
        b"sharedlib,sharedlibrary,dll",
        Some(b"Shared library/Dll for host execution"),
    ),
    target_info(17, b"cu", b"cuda,cu", Some(b"CUDA source code")),
    target_info(33, b"cuh", b"cuh", Some(b"CUDA source header")),
    target_info(18, b"ptx", b"ptx", Some(b"PTX assembly")),
    target_info(19, b"obj,o", b"cuobj,cubin", Some(b"CUDA binary")),
    target_info(16, b"", b"host-callable,callable", Some(b"Host callable")),
    target_info(
        20,
        b"obj,o",
        b"object-code,shader-object-code",
        Some(b"Object code for host execution (shader style)"),
    ),
    target_info(
        22,
        b"",
        b"host-host-callable",
        Some(b"Host callable for host execution"),
    ),
    target_info(24, b"metal", b"metal", Some(b"Metal shader source")),
    target_info(
        25,
        b"metallib",
        b"metallib",
        Some(b"Metal Library Bytecode"),
    ),
    target_info(
        26,
        b"metallib-asm",
        b"metallib-asm",
        Some(b"Metal Library Bytecode assembly"),
    ),
    target_info(
        28,
        b"wgsl",
        b"wgsl",
        Some(b"WebGPU shading language source"),
    ),
    target_info(
        29,
        b"wgsl-spirv-asm",
        b"wgsl-spirv-asm,wgsl-spirv-assembly",
        Some(b"SPIR-V assembly via WebGPU shading language"),
    ),
    target_info(
        30,
        b"wgsl-spirv",
        b"wgsl-spirv",
        Some(b"SPIR-V via WebGPU shading language"),
    ),
    target_info(
        31,
        b"slang-vm",
        b"slangvm,slang-vm",
        Some(b"Slang VM byte code"),
    ),
    target_info(
        34,
        b"obj,o",
        b"host-object-code",
        Some(b"Object code for host execution (host style)"),
    ),
    target_info(
        35,
        b"ll",
        b"llvm-host-ir,llvm-ir",
        Some(b"LLVM IR assembly (host style)"),
    ),
    target_info(
        36,
        b"ll",
        b"llvm-shader-ir",
        Some(b"LLVM IR assembly (shader style)"),
    ),
];

pub fn compile_target_infos() -> &'static [CompileTargetInfo] {
    COMPILE_TARGET_INFOS
}

const LANGUAGE_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(4, b"c,C", b"C language"),
    option_info(5, b"cpp,c++,C++,cxx", b"C++ language"),
    option_info(1, b"slang", b"Slang language"),
    option_info(3, b"glsl", b"GLSL language"),
    option_info(2, b"hlsl", b"HLSL language"),
    option_info(6, b"cu,cuda", b"CUDA"),
];

pub fn language_infos() -> &'static [NamesDescriptionValue<'static>] {
    LANGUAGE_INFOS
}

const LANGUAGE_VERSION_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(
        LANGUAGE_VERSION_LEGACY,
        b"legacy,default,2018",
        b"Legacy Slang language",
    ),
    option_info(
        LANGUAGE_VERSION_2025,
        b"2025,202a",
        b"Slang language rules for 2025 and older",
    ),
    option_info(
        LANGUAGE_VERSION_2026,
        b"2026,202b,latest",
        b"Slang language rules for 2026",
    ),
    option_info(
        LANGUAGE_VERSION_202C,
        b"202c,next",
        b"Slang language rules for 202c",
    ),
];

pub fn language_version_infos() -> &'static [NamesDescriptionValue<'static>] {
    LANGUAGE_VERSION_INFOS
}

const COMPILER_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(0, b"none", b"Unknown"),
    option_info(1, b"fxc", b"FXC HLSL compiler"),
    option_info(2, b"dxc", b"DXC HLSL compiler"),
    option_info(3, b"glslang", b"GLSLANG GLSL compiler"),
    option_info(4, b"spirv-dis", b"spirv-tools SPIRV disassembler"),
    option_info(5, b"clang", b"Clang C/C++ compiler"),
    option_info(6, b"visualstudio,vs", b"Visual Studio C/C++ compiler"),
    option_info(7, b"gcc", b"GCC C/C++ compiler"),
    option_info(
        8,
        b"genericcpp,c,cpp",
        b"A generic C++ compiler (can be any one of visual studio, clang or gcc depending on system \
          and availability)",
    ),
    option_info(9, b"nvrtc", b"NVRTC CUDA compiler"),
    option_info(10, b"llvm", b"LLVM/Clang `slang-llvm`"),
    option_info(11, b"spirv-opt", b"spirv-tools SPIRV optimizer"),
    option_info(12, b"metal", b"Metal shader compiler"),
    option_info(13, b"tint", b"Tint compiler"),
];

pub fn compiler_infos() -> &'static [NamesDescriptionValue<'static>] {
    COMPILER_INFOS
}

const ARCHIVE_TYPE_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(3, b"riff-deflate", b"Slang RIFF using deflate compression"),
    option_info(4, b"riff-lz4", b"Slang RIFF using LZ4 compression"),
    option_info(1, b"zip", b"Zip file"),
    option_info(2, b"riff", b"Slang RIFF without compression"),
];

pub fn archive_type_infos() -> &'static [NamesDescriptionValue<'static>] {
    ARCHIVE_TYPE_INFOS
}

const DEBUG_INFO_FORMAT_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(
        0,
        b"default-format",
        b"Use the default debugging format for the target",
    ),
    option_info(
        1,
        b"c7",
        b"CodeView C7 format (typically means debugging infomation is embedded in the binary)",
    ),
    option_info(2, b"pdb", b"Program database"),
    option_info(3, b"stabs", b"STABS debug format"),
    option_info(4, b"coff", b"COFF debug format"),
    option_info(5, b"dwarf", b"DWARF debug format"),
];

pub fn debug_info_format_infos() -> &'static [NamesDescriptionValue<'static>] {
    DEBUG_INFO_FORMAT_INFOS
}

const LINE_DIRECTIVE_INFOS: &[NamesDescriptionValue<'static>] = &[
    option_info(1, b"none", b"Don't emit `#line` directives at all"),
    option_info(
        4,
        b"source-map",
        b"Use source map to track line associations (doen't emit #line)",
    ),
    option_info(0, b"default", b"Default behavior"),
    option_info(2, b"standard", b"Emit standard C-style `#line` directives."),
    option_info(
        3,
        b"glsl",
        b"Emit GLSL-style directives with file *number* instead of name.",
    ),
];

pub fn line_directive_infos() -> &'static [NamesDescriptionValue<'static>] {
    LINE_DIRECTIVE_INFOS
}

const FLOATING_POINT_MODES: &[NamesDescriptionValue<'static>] = &[
    option_info(
        2,
        b"precise",
        b"Disable optimization that could change the output of floating-\
          point computations, including around infinities, NaNs, denormalized \
          values, and negative zero. Prefer the most precise versions of special \
          functions supported by the target.",
    ),
    option_info(
        1,
        b"fast",
        b"Allow optimizations that may change results of floating-point \
          computations. Prefer the fastest version of special functions supported \
          by the target.",
    ),
    option_info(0, b"default", b"Default floating point mode"),
];

pub fn floating_point_mode_infos() -> &'static [NamesDescriptionValue<'static>] {
    FLOATING_POINT_MODES
}

const FP_DENORMAL_MODES: &[NamesDescriptionValue<'static>] = &[
    option_info(
        0,
        b"any",
        b"Use any denormal handling mode (default). The mode used is implementation defined.",
    ),
    option_info(1, b"preserve", b"Preserve denormal values"),
    option_info(2, b"ftz", b"Flush denormals to zero"),
];

pub fn fp_denormal_mode_infos() -> &'static [NamesDescriptionValue<'static>] {
    FP_DENORMAL_MODES
}

const BITFIELD_PACKING_RULES: &[NamesDescriptionValue<'static>] = &[
    option_info(
        0,
        b"default",
        b"Bits are packed LSB-first; fields with different underlying type sizes may share a storage \
          unit.",
    ),
    option_info(
        1,
        b"msvc",
        b"Bits are packed LSB-first, and a new storage unit starts when the underlying type size \
          changes. Use for MSVC-compatible bitfield packing on little-endian platforms. Zero-width \
          bitfields are not supported.",
    ),
    option_info(
        2,
        b"legacy-msb-first-msvc",
        b"Bits are packed MSB-first, and a new storage unit starts when the underlying type size \
          changes. Not recommended; use only when the layout produced by -msvc-style-bitfield-packing is \
          required. This bit order differs from MSVC on little-endian platforms.",
    ),
];

pub fn bitfield_packing_rules_infos() -> &'static [NamesDescriptionValue<'static>] {
    BITFIELD_PACKING_RULES
}

const OPTIMIZATION_LEVELS: &[NamesDescriptionValue<'static>] = &[
    option_info(0, b"0,none", b"Disable all optimizations"),
    option_info(
        1,
        b"1,default",
        b"Enable a default level of optimization.This is the default if no -O options are used.",
    ),
    option_info(2, b"2,high", b"Enable aggressive optimizations for speed."),
    option_info(
        3,
        b"3,maximal",
        b"Enable further optimizations, which might have a significant impact on compile time, or \
          involve unwanted tradeoffs in terms of code size.",
    ),
];

pub fn optimization_level_infos() -> &'static [NamesDescriptionValue<'static>] {
    OPTIMIZATION_LEVELS
}

const DEBUG_LEVELS: &[NamesDescriptionValue<'static>] = &[
    option_info(
        0,
        b"0,none",
        b"Don't emit debug information. This is the default. For SPIR-V, OpSource, OpName and \
          OpMemberName are still emitted.",
    ),
    option_info(
        1,
        b"1,minimal",
        b"Emit as little debug information as possible, while still supporting stack traces.",
    ),
    option_info(
        2,
        b"2,standard",
        b"Emit whatever is the standard level of debug information for each target.",
    ),
    option_info(
        3,
        b"3,maximal",
        b"Emit as much debug information as possible for each target.",
    ),
];

pub fn debug_level_infos() -> &'static [NamesDescriptionValue<'static>] {
    DEBUG_LEVELS
}

const FILE_SYSTEM_TYPES: &[NamesDescriptionValue<'static>] = &[
    option_info(
        FileSystemType::Default as ValueInt,
        b"default",
        b"Default file system.",
    ),
    option_info(
        FileSystemType::LoadFile as ValueInt,
        b"load-file",
        b"Just implements loadFile interface, so will be wrapped with CacheFileSystem internally.",
    ),
    option_info(
        FileSystemType::Os as ValueInt,
        b"os",
        b"Use the OS based file system directly (without file system caching)",
    ),
];

pub fn file_system_type_infos() -> &'static [NamesDescriptionValue<'static>] {
    FILE_SYSTEM_TYPES
}

pub fn find_archive_type(name: &[u8]) -> i32 {
    find_value(ARCHIVE_TYPE_INFOS, name, ARCHIVE_TYPE_UNDEFINED)
}

pub fn find_debug_info_format(name: &[u8], out: &mut u32) -> Result<(), UnknownName> {
    let value = find_value(DEBUG_INFO_FORMAT_INFOS, name, -1);
    *out = u32::try_from(value).map_err(|_| UnknownName)?;
    Ok(())
}

pub fn debug_info_format_name(format: u32) -> &'static [u8] {
    find_name(DEBUG_INFO_FORMAT_INFOS, format as ValueInt, b"unknown")
}

pub fn scalar_type_name(scalar_type: u32) -> &'static [u8] {
    SCALAR_TYPES
        .iter()
        .find(|(value, _)| *value == scalar_type)
        .map_or(b"", |(_, name)| *name)
}

pub fn find_scalar_type(name: &[u8]) -> u32 {
    SCALAR_TYPES
        .iter()
        .find(|(_, text)| *text == name)
        .map_or(SCALAR_TYPE_NONE, |(value, _)| *value)
}

pub fn pass_through_as_human_text(pass_through: i32) -> &'static [u8] {
    pass_through_name(pass_through)
}

pub fn find_source_language(name: &[u8]) -> i32 {
    find_value(LANGUAGE_INFOS, name, SOURCE_LANGUAGE_UNKNOWN)
}

pub fn find_language_version(name: &[u8]) -> i32 {
    find_value(LANGUAGE_VERSION_INFOS, name, LANGUAGE_VERSION_UNKNOWN)
}

pub fn find_pass_through(name: &[u8]) -> i32 {
    find_value(COMPILER_INFOS, name, PASS_THROUGH_NONE)
}

pub fn find_pass_through_checked(name: &[u8], out: &mut i32) -> Result<(), UnknownName> {
    *out = find_pass_through(name);
    if *out == PASS_THROUGH_NONE && name != b"none" {
        return Err(UnknownName);
    }
    Ok(())
}

pub fn pass_through_name(pass_through: i32) -> &'static [u8] {
    find_name(COMPILER_INFOS, pass_through, b"unknown")
}

fn find_compile_target(text: &[u8], fields: impl Fn(&CompileTargetInfo) -> &'static [u8]) -> i32 {
    if text.is_empty() {
        return TARGET_UNKNOWN;
    }
    COMPILE_TARGET_INFOS
        .iter()
        .find(|info| split_names(fields(info)).any(|name| name == text))
        .map_or(TARGET_UNKNOWN, |info| info.target)
}

pub fn find_compile_target_from_extension(extension: &[u8]) -> i32 {
    find_compile_target(extension, |info| info.extensions)
}

pub fn find_compile_target_from_name(name: &[u8]) -> i32 {
    find_compile_target(name, |info| info.names)
}

pub fn compile_target_name(target: i32) -> &'static [u8] {
    COMPILE_TARGET_INFOS
        .iter()
        .find(|info| info.target == target)
        .and_then(|info| split_names(info.names).next())
        .unwrap_or_default()
}
