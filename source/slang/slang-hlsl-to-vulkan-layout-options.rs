// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-hlsl-to-vulkan-layout-options.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashMap;

use crate::{
    compiler_options::{CompilerOptionName, CompilerOptionSet},
    name_value::NamesDescriptionValue,
};

pub const INVALID_SHIFT: isize = 0x8000_0000_u32 as isize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub set: isize,
    pub index: isize,
}

impl Default for Binding {
    fn default() -> Self {
        Self { set: -1, index: -1 }
    }
}

impl Binding {
    pub const fn is_set(self) -> bool {
        self.set >= 0 && self.index >= 0
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub const fn is_invalid(self) -> bool {
        !self.is_set()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct ShiftKind(i32);

#[allow(non_upper_case_globals)]
impl ShiftKind {
    pub const Invalid: Self = Self(-1);
    pub const UnorderedAccess: Self = Self(0);
    pub const Sampler: Self = Self(1);
    pub const ShaderResource: Self = Self(2);
    pub const ConstantBuffer: Self = Self(3);
    pub const CountOf: Self = Self(4);

    pub const fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> i32 {
        self.0
    }

    pub const fn flag(self) -> u32 {
        assert!(self.0 >= 0 && self.0 < 32);
        1 << (self.0 as u32)
    }

    pub const fn for_parameter_category(category: u32) -> Self {
        match category {
            2 | 8 => Self::ConstantBuffer,
            3 => Self::ShaderResource,
            4 => Self::UnorderedAccess,
            7 => Self::Sampler,
            _ => Self::Invalid,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ShiftKey {
    pub kind: ShiftKind,
    pub set: isize,
}

const KINDS: &[NamesDescriptionValue<'static>] = &[
    NamesDescriptionValue {
        value: ShiftKind::ConstantBuffer.raw(),
        names: b"b",
        description: Some(b"Constant buffer view"),
    },
    NamesDescriptionValue {
        value: ShiftKind::Sampler.raw(),
        names: b"s",
        description: Some(b"Sampler"),
    },
    NamesDescriptionValue {
        value: ShiftKind::ShaderResource.raw(),
        names: b"t",
        description: Some(b"Shader resource view"),
    },
    NamesDescriptionValue {
        value: ShiftKind::UnorderedAccess.raw(),
        names: b"u",
        description: Some(b"Unorderd access view"),
    },
];

#[derive(Clone, Debug)]
pub struct HlslToVulkanLayoutOptions {
    globals_binding: Binding,
    all_shifts: [isize; ShiftKind::CountOf.raw() as usize],
    enabled: u32,
    shifts: HashMap<ShiftKey, isize>,
    use_original_entry_point_name: bool,
    use_gl_layout: bool,
    emit_spirv_reflection_info: bool,
}

impl Default for HlslToVulkanLayoutOptions {
    fn default() -> Self {
        let options = Self {
            globals_binding: Binding::default(),
            all_shifts: [INVALID_SHIFT; ShiftKind::CountOf.raw() as usize],
            enabled: 0,
            shifts: HashMap::new(),
            use_original_entry_point_name: false,
            use_gl_layout: false,
            emit_spirv_reflection_info: false,
        };
        debug_assert!(options.is_reset());
        options
    }
}

impl HlslToVulkanLayoutOptions {
    pub const fn kind_infos() -> &'static [NamesDescriptionValue<'static>] {
        KINDS
    }

    pub fn load_from_option_set(&mut self, options: &CompilerOptionSet) {
        use CompilerOptionName as Name;

        for value in options.get_array(Name::VulkanBindShiftAll) {
            self.set_all_shift(
                ShiftKind::from_raw(value.int_value),
                value.int_value2 as isize,
            );
        }
        for value in options.get_array(Name::VulkanBindShift) {
            let (kind, set, shift) = value.unpack_int3();
            self.set_shift(
                ShiftKind::from_raw(i32::from(kind)),
                set as isize,
                shift as isize,
            );
        }
        self.emit_spirv_reflection_info = options.get_bool_option(Name::VulkanEmitReflection);
        if let Some(value) = options.get_array(Name::VulkanBindGlobals).first() {
            self.globals_binding = Binding {
                set: value.int_value2 as isize,
                index: value.int_value as isize,
            };
        }
        self.use_gl_layout = options.get_bool_option(Name::VulkanUseGLLayout);
        self.use_original_entry_point_name = options.get_bool_option(Name::VulkanUseEntryPointName);
    }

    pub fn set_globals_binding(&mut self, binding: Binding) {
        self.globals_binding = binding;
    }

    pub fn globals_binding(&self) -> Binding {
        self.globals_binding
    }

    pub fn has_globals_binding(&self) -> bool {
        self.globals_binding.is_set()
    }

    /// Clears the per-kind and per-set shift rules.
    pub fn reset(&mut self) {
        self.enabled = 0;
        self.all_shifts.fill(INVALID_SHIFT);
        self.shifts.clear();
    }

    pub fn set_all_shift(&mut self, kind: ShiftKind, shift: isize) {
        debug_assert_ne!(shift, INVALID_SHIFT);
        self.all_shifts[kind.raw() as usize] = shift;
        self.enabled |= kind.flag();
    }

    pub fn set_shift(&mut self, kind: ShiftKind, set: isize, shift: isize) {
        debug_assert_ne!(shift, INVALID_SHIFT);
        self.shifts.insert(ShiftKey { kind, set }, shift);
        self.enabled |= kind.flag();
    }

    pub fn shift(&self, kind: ShiftKind, set: isize) -> isize {
        if self.can_infer_binding_for_kind(kind) {
            self.shifts
                .get(&ShiftKey { kind, set })
                .copied()
                .unwrap_or_else(|| self.all_shifts[kind.raw() as usize])
        } else {
            INVALID_SHIFT
        }
    }

    pub fn can_infer_bindings(&self) -> bool {
        self.enabled != 0
    }

    pub fn can_infer(&self, kind: ShiftKind, set: isize) -> bool {
        self.shift(kind, set) != INVALID_SHIFT
    }

    pub fn can_infer_binding_for_kind(&self, kind: ShiftKind) -> bool {
        self.enabled & kind.flag() != 0
    }

    pub fn kind_shift_enabled_flags(&self) -> u32 {
        self.enabled
    }

    pub fn set_use_gl_layout(&mut self, value: bool) {
        self.use_gl_layout = value;
    }

    pub fn should_use_gl_layout(&self) -> bool {
        self.use_gl_layout
    }

    pub fn set_emit_spirv_reflection_info(&mut self, value: bool) {
        self.emit_spirv_reflection_info = value;
    }

    pub fn should_emit_spirv_reflection_info(&self) -> bool {
        self.emit_spirv_reflection_info
    }

    pub fn set_use_original_entry_point_name(&mut self, value: bool) {
        self.use_original_entry_point_name = value;
    }

    pub fn use_original_entry_point_name(&self) -> bool {
        self.use_original_entry_point_name
    }

    pub fn has_state(&self) -> bool {
        self.can_infer_bindings()
            || self.has_globals_binding()
            || self.use_original_entry_point_name()
            || self.should_use_gl_layout()
            || self.should_emit_spirv_reflection_info()
    }

    pub fn is_reset(&self) -> bool {
        !self.has_state()
    }

    pub fn infer_binding(&self, kind: ShiftKind, binding: Binding) -> Binding {
        let shift = self.shift(kind, binding.set);
        if shift != INVALID_SHIFT {
            Binding {
                set: binding.set,
                index: binding.index.wrapping_add(shift),
            }
        } else {
            Binding::default()
        }
    }
}
