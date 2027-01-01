// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/emission/slang-extension-tracker.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    profile::ProfileVersion,
    semantic_version::SemanticVersion,
    slang_string::StringBuilder,
    string_slice_pool::{Handle, StringSlicePool, Style},
    type_system_shared::BaseType,
};

pub struct ShaderExtensionTracker {
    seen: u32,
    profile_version: ProfileVersion,
    extensions: StringSlicePool,
    spirv_version: SemanticVersion,
}
const fn flag(ty: BaseType) -> u32 {
    1 << ty as u8
}
impl Default for ShaderExtensionTracker {
    fn default() -> Self {
        use BaseType as T;
        Self {
            seen: flag(T::Float) | flag(T::Int) | flag(T::UInt) | flag(T::Void) | flag(T::Bool),
            profile_version: ProfileVersion::GLSL_150,
            extensions: StringSlicePool::new(Style::Empty),
            spirv_version: SemanticVersion::default(),
        }
    }
}
impl ShaderExtensionTracker {
    pub fn extensions(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.extensions.added()
    }
    pub fn terminated_extensions(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        (0..self.extensions.len()).map(|i| {
            self.extensions
                .get_terminated(Handle::from_raw(i as u32))
                .unwrap()
        })
    }
    pub fn require_extension(&mut self, name: &[u8]) {
        self.extensions.add(name);
    }
    pub fn required_profile_version(&self) -> ProfileVersion {
        self.profile_version
    }
    pub fn spirv_version(&self) -> SemanticVersion {
        self.spirv_version
    }
    pub fn require_version(&mut self, version: ProfileVersion) {
        if version.raw() > self.profile_version.raw() {
            self.profile_version = version;
        }
    }
    pub fn require_spirv_version(&mut self, version: SemanticVersion) {
        self.spirv_version = self.spirv_version.max(version);
    }
    pub fn require_base_type_extension(&mut self, ty: BaseType) {
        use BaseType as T;
        let bit = flag(ty);
        if self.seen & bit != 0 {
            return;
        }
        match ty {
            T::UInt8 | T::Int8 | T::Half | T::UInt16 | T::Int16 => {
                if matches!(ty, T::UInt8 | T::Int8) {
                    self.require_extension(b"GL_EXT_shader_8bit_storage");
                } else {
                    self.require_extension(b"GL_EXT_shader_16bit_storage");
                }
                self.require_extension(b"GL_EXT_shader_explicit_arithmetic_types");
            }
            T::UInt64 | T::Int64 | T::IntPtr | T::UIntPtr => {
                // GLSL and SPIR-V assume 64-bit pointers.
                self.require_extension(b"GL_EXT_shader_explicit_arithmetic_types_int64");
                self.seen |= flag(T::UInt64) | flag(T::Int64) | flag(T::IntPtr) | flag(T::UIntPtr);
            }
            _ => {}
        }
        self.seen |= bit;
    }
    fn append_lines(&self, builder: &mut StringBuilder, prefix: &[u8], suffix: &[u8]) {
        for extension in self.extensions() {
            builder.append(prefix);
            builder.append(extension);
            builder.append(suffix);
        }
    }
    pub fn append_extension_require_lines_for_glsl(&self, builder: &mut StringBuilder) {
        self.append_lines(builder, b"#extension ", b" : require\n");
    }
    pub fn append_extension_require_lines_for_wgsl(&self, builder: &mut StringBuilder) {
        self.append_lines(builder, b"enable ", b";\n");
    }
}
