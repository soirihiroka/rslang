// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-compiler-options.{h,cpp} and include/slang.h
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    ffi::{CStr, c_char},
    io::Write,
    sync::Arc,
};

use indexmap::IndexMap;
use sha1::{Digest, Sha1};

use crate::{
    capability::CapabilityName,
    char_util::is_horizontal_whitespace,
    command_options::CommandOptions,
    diagnostic_sink::{DiagnosticColor, DiagnosticSink, Emission, Severity, WarningLevel, flag},
    diagnostics::{override_diagnostic, override_diagnostics},
    hlsl_to_vulkan_layout_options::HlslToVulkanLayoutOptions,
    name_value::{find_name, split_delimited},
    profile::{Profile, ProfileVersion},
    rich_diagnostics_render::DiagnosticFormat,
    source_loc::c_string_prefix,
    type_text_util::{
        LANGUAGE_VERSION_LEGACY, bitfield_packing_rules_infos, debug_info_format_name,
        floating_point_mode_infos, fp_denormal_mode_infos, language_infos, language_version_infos,
        line_directive_infos, pass_through_name,
    },
};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct CompilerOptionName(pub i32);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct CompilerOptionValueKind(pub i32);

impl CompilerOptionValueKind {
    pub const INT: Self = Self(0);
    pub const STRING: Self = Self(1);
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CompilerOptionValue {
    pub kind: CompilerOptionValueKind,
    pub int_value: i32,
    pub int_value2: i32,
    pub string_value: Vec<u8>,
    pub string_value2: Vec<u8>,
}

impl CompilerOptionValue {
    pub fn from_int(value: i32) -> Self {
        Self::from_int2(value, 0)
    }

    pub fn from_int2(value: i32, second: i32) -> Self {
        Self {
            int_value: value,
            int_value2: second,
            ..Self::default()
        }
    }

    pub fn from_int3(high: u8, low: i32, second: i32) -> Self {
        Self::from_int2((i32::from(high) << 24) | (low & 0xff_ffff), second)
    }

    pub fn unpack_int3(&self) -> (u8, i32, i32) {
        (
            (self.int_value >> 24) as u8,
            self.int_value & 0xff_ffff,
            self.int_value2,
        )
    }

    pub fn from_string(text: impl Into<Vec<u8>>) -> Self {
        Self {
            kind: CompilerOptionValueKind::STRING,
            string_value: text.into(),
            ..Self::default()
        }
    }
}

impl From<i32> for CompilerOptionValue {
    fn from(value: i32) -> Self {
        Self::from_int(value)
    }
}

impl From<bool> for CompilerOptionValue {
    fn from(value: bool) -> Self {
        Self::from_int(i32::from(value))
    }
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct CompilerOptionRawValue {
    pub kind: CompilerOptionValueKind,
    pub int_value0: i32,
    pub int_value1: i32,
    pub string_value0: *const c_char,
    pub string_value1: *const c_char,
}

impl Default for CompilerOptionRawValue {
    fn default() -> Self {
        Self {
            kind: CompilerOptionValueKind::INT,
            int_value0: 0,
            int_value1: 0,
            string_value0: std::ptr::null(),
            string_value1: std::ptr::null(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct CompilerOptionEntry {
    pub name: CompilerOptionName,
    pub value: CompilerOptionRawValue,
}

#[derive(Clone, Debug, Default)]
pub struct SerializedOptionsData {
    entries: Vec<CompilerOptionEntry>,
    string_pool: Vec<Arc<[u8]>>,
}

impl SerializedOptionsData {
    /// The C strings referenced by the entries are retained by this value.
    pub fn entries(&self) -> &[CompilerOptionEntry] {
        &self.entries
    }

    fn add_string(&mut self, bytes: &[u8]) -> *const c_char {
        let mut terminated = Vec::with_capacity(bytes.len() + 1);
        terminated.extend_from_slice(bytes);
        terminated.push(0);
        let text: Arc<[u8]> = terminated.into();
        let pointer = text.as_ptr().cast();
        self.string_pool.push(text);
        pointer
    }
}

#[derive(Clone, Debug, Default)]
pub struct CompilerOptionSet {
    pub options: IndexMap<CompilerOptionName, Vec<CompilerOptionValue>>,
}

pub const EMIT_SPIRV_DEFAULT: i32 = 0;
pub const EMIT_SPIRV_VIA_GLSL: i32 = 1;
pub const EMIT_SPIRV_DIRECTLY: i32 = 2;
pub const EMIT_CPU_VIA_CPP: i32 = 1;
pub const EMIT_CPU_VIA_LLVM: i32 = 2;
pub const MATRIX_LAYOUT_UNKNOWN: i32 = 0;
pub const MATRIX_LAYOUT_ROW_MAJOR: i32 = 1;
pub const MATRIX_LAYOUT_COLUMN_MAJOR: i32 = 2;
pub const TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES: u32 = 1 << 4;
pub const TARGET_GENERATE_WHOLE_PROGRAM: u32 = 1 << 8;
pub const TARGET_DUMP_IR: u32 = 1 << 9;
pub const TARGET_GENERATE_SPIRV_DIRECTLY: u32 = 1 << 10;

impl CompilerOptionSet {
    /// Appends API entries and resolves the legacy SPIR-V emission switches.
    ///
    /// # Safety
    ///
    /// Each non-null string pointer of a string entry must point to a readable
    /// NUL-terminated C string for the duration of this call.
    pub unsafe fn load(&mut self, entries: &[CompilerOptionEntry]) {
        use CompilerOptionName as Name;

        for &CompilerOptionEntry { name, value } in entries {
            let mut converted = CompilerOptionValue {
                kind: value.kind,
                int_value: value.int_value0,
                int_value2: value.int_value1,
                ..Default::default()
            };
            if value.kind == CompilerOptionValueKind::STRING {
                let copy = |pointer: *const c_char| {
                    if pointer.is_null() {
                        Vec::new()
                    } else {
                        // SAFETY: the caller guarantees each non-null pointer is a C string.
                        unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec()
                    }
                };
                converted.string_value = copy(value.string_value0);
                converted.string_value2 = copy(value.string_value1);
            }
            self.add(name, converted);
            if name == Name::EmitSpirvDirectly {
                self.set(
                    Name::EmitSpirvMethod,
                    if value.int_value0 != 0 {
                        EMIT_SPIRV_DIRECTLY
                    } else {
                        EMIT_SPIRV_VIA_GLSL
                    },
                );
            } else if name == Name::EmitSpirvViaGLSL
                && self.get_int_option(Name::EmitSpirvMethod) == EMIT_SPIRV_DEFAULT
                && value.int_value0 != 0
            {
                self.set(Name::EmitSpirvMethod, EMIT_SPIRV_VIA_GLSL);
            }
        }
    }

    pub fn build_hash(&self, digest: &mut Sha1) {
        use CompilerOptionName as Name;
        let mut names: Vec<_> = self.options.keys().copied().collect();
        names.sort_unstable();
        for name in names {
            if matches!(
                name,
                Name::CoverageManifestOutput
                    | Name::SeparateDebugInfoOutput
                    | Name::UseUpToDateBinaryModule
            ) {
                continue;
            }
            let values = &self.options[&name];
            digest.update(name.0.to_ne_bytes());
            digest.update(values.len().to_ne_bytes());
            for value in values {
                digest.update(value.kind.0.to_ne_bytes());
                if value.kind == CompilerOptionValueKind::INT {
                    digest.update(value.int_value.to_ne_bytes());
                    digest.update(value.int_value2.to_ne_bytes());
                } else {
                    for text in [&value.string_value, &value.string_value2] {
                        digest.update(text.len().to_ne_bytes());
                        digest.update(text);
                    }
                }
            }
        }
    }

    pub fn allow_duplicate(name: CompilerOptionName) -> bool {
        use CompilerOptionName as Name;
        matches!(
            name,
            Name::Include
                | Name::MacroDefine
                | Name::WarningsAsErrors
                | Name::DisableWarning
                | Name::DisableWarnings
                | Name::DisableNotes
                | Name::EnableWarning
                | Name::WarningLevel
                | Name::Capability
                | Name::VulkanBindShift
                | Name::VulkanBindShiftAll
                | Name::TypeConformance
                | Name::DumpIRBefore
                | Name::DumpIRAfter
                | Name::TraceCoverageReservedSpace
        )
    }

    pub fn is_level_local(name: CompilerOptionName) -> bool {
        name == CompilerOptionName::DownstreamArgs
    }

    pub fn copy_without_level_local_options(&self) -> Self {
        let mut copy = self.clone();
        copy.options
            .shift_remove(&CompilerOptionName::DownstreamArgs);
        copy
    }

    pub fn append_level_local(&mut self, name: CompilerOptionName, values: &[CompilerOptionValue]) {
        debug_assert!(Self::is_level_local(name));
        self.options
            .entry(name)
            .or_default()
            .extend_from_slice(values);
    }

    pub fn has_option(&self, name: CompilerOptionName) -> bool {
        self.options.contains_key(&name)
    }

    pub fn set(&mut self, name: CompilerOptionName, value: impl Into<CompilerOptionValue>) {
        self.set_values(name, vec![value.into()]);
    }

    pub fn set_values(&mut self, name: CompilerOptionName, values: Vec<CompilerOptionValue>) {
        self.options.insert(name, values);
    }

    pub fn add(&mut self, name: CompilerOptionName, value: impl Into<CompilerOptionValue>) {
        self.options.entry(name).or_default().push(value.into());
    }

    pub fn add_values(
        &mut self,
        name: CompilerOptionName,
        values: &[CompilerOptionValue],
        replace_duplicate: bool,
    ) {
        let Some(existing) = self.options.get_mut(&name) else {
            self.set_values(name, values.to_vec());
            return;
        };
        for value in values {
            let duplicate = existing.iter_mut().find(|old| {
                if old.kind == CompilerOptionValueKind::INT {
                    old.int_value == value.int_value
                } else {
                    c_string_prefix(&old.string_value) == c_string_prefix(&value.string_value)
                }
            });
            if let Some(old) = duplicate {
                if replace_duplicate {
                    old.int_value2 = value.int_value2;
                    old.string_value2.clone_from(&value.string_value2);
                }
            } else {
                existing.push(value.clone());
            }
        }
    }

    pub fn override_with(&mut self, other: &Self) {
        for (&name, values) in &other.options {
            if Self::is_level_local(name) {
                self.append_level_local(name, values);
            } else if Self::allow_duplicate(name) {
                self.add_values(name, values, true);
            } else {
                self.set_values(name, values.clone());
            }
        }
    }

    pub fn inherit_from(&mut self, other: &Self) {
        for (&name, values) in &other.options {
            if Self::is_level_local(name) {
                continue;
            }
            if Self::allow_duplicate(name) {
                self.add_values(name, values, false);
            } else if !self.has_option(name) {
                self.set_values(name, values.clone());
            }
        }
    }

    pub fn get_default(name: CompilerOptionName) -> CompilerOptionValue {
        use CompilerOptionName as Name;
        match name {
            Name::Optimization => CompilerOptionValue::from_int(1),
            Name::LanguageVersion => CompilerOptionValue::from_int(LANGUAGE_VERSION_LEGACY),
            Name::DebugInformation => CompilerOptionValue::from_int(0),
            _ => CompilerOptionValue::default(),
        }
    }

    pub fn get_bool_option(&self, name: CompilerOptionName) -> bool {
        match self.options.get(&name) {
            Some(values) => {
                debug_assert!(
                    values
                        .first()
                        .is_some_and(|value| value.kind == CompilerOptionValueKind::INT)
                );
                values.first().is_some_and(|value| value.int_value != 0)
            }
            None => Self::get_default(name).int_value != 0,
        }
    }

    pub fn get_int_option(&self, name: CompilerOptionName) -> i32 {
        self.options.get(&name).map_or_else(
            || Self::get_default(name).int_value,
            |values| {
                let value = &values[0];
                debug_assert_eq!(value.kind, CompilerOptionValueKind::INT);
                value.int_value
            },
        )
    }

    pub fn get_string_option(&self, name: CompilerOptionName) -> &[u8] {
        self.options.get(&name).map_or(b"", |values| {
            let value = &values[0];
            debug_assert_eq!(value.kind, CompilerOptionValueKind::STRING);
            &value.string_value
        })
    }

    pub fn get_array(&self, name: CompilerOptionName) -> &[CompilerOptionValue] {
        self.options.get(&name).map_or(&[], Vec::as_slice)
    }

    pub fn target(&self) -> i32 {
        self.get_int_option(CompilerOptionName::Target)
    }

    pub fn target_flags(&self) -> u32 {
        use CompilerOptionName as Name;
        let mut result = 0;
        if self.get_bool_option(Name::DumpIr) {
            result |= TARGET_DUMP_IR;
        }
        if self.get_bool_option(Name::GenerateWholeProgram) {
            result |= TARGET_GENERATE_WHOLE_PROGRAM;
        }
        if self.get_bool_option(Name::ParameterBlocksUseRegisterSpaces) {
            result |= TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES;
        }
        if self.should_emit_spirv_directly() {
            result |= TARGET_GENERATE_SPIRV_DIRECTLY;
        }
        result
    }

    pub fn set_target_flags(&mut self, flags: u32) {
        use CompilerOptionName as Name;
        self.set(Name::DumpIr, flags & TARGET_DUMP_IR != 0);
        self.set(
            Name::GenerateWholeProgram,
            flags & TARGET_GENERATE_WHOLE_PROGRAM != 0,
        );
        if flags & TARGET_GENERATE_SPIRV_DIRECTLY != 0 {
            self.set(Name::EmitSpirvMethod, EMIT_SPIRV_DIRECTLY);
        } else if self.get_int_option(Name::EmitSpirvMethod) != EMIT_SPIRV_DIRECTLY {
            self.set(Name::EmitSpirvMethod, EMIT_SPIRV_VIA_GLSL);
        }
        self.set(
            Name::ParameterBlocksUseRegisterSpaces,
            flags & TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES != 0,
        );
    }

    pub fn add_target_flags(&mut self, flags: u32) {
        use CompilerOptionName as Name;
        if flags & TARGET_DUMP_IR != 0 {
            self.set(Name::DumpIr, true);
        }
        if flags & TARGET_GENERATE_WHOLE_PROGRAM != 0 {
            self.set(Name::GenerateWholeProgram, true);
        }
        if flags & TARGET_GENERATE_SPIRV_DIRECTLY != 0 {
            self.set(Name::EmitSpirvMethod, EMIT_SPIRV_DIRECTLY);
        }
        if flags & TARGET_PARAMETER_BLOCKS_USE_REGISTER_SPACES != 0 {
            self.set(Name::ParameterBlocksUseRegisterSpaces, true);
        }
    }

    pub fn matrix_layout_mode(&self) -> i32 {
        use CompilerOptionName as Name;
        if self.get_bool_option(Name::MatrixLayoutRow) {
            return MATRIX_LAYOUT_ROW_MAJOR;
        }
        if self.get_bool_option(Name::MatrixLayoutColumn) {
            return MATRIX_LAYOUT_COLUMN_MAJOR;
        }
        MATRIX_LAYOUT_ROW_MAJOR
    }

    pub fn set_matrix_layout_mode(&mut self, mode: i32) {
        use CompilerOptionName as Name;
        self.options.shift_remove(&Name::MatrixLayoutColumn);
        self.options.shift_remove(&Name::MatrixLayoutRow);
        if mode == MATRIX_LAYOUT_COLUMN_MAJOR {
            self.set(Name::MatrixLayoutColumn, true);
        }
        if mode == MATRIX_LAYOUT_ROW_MAJOR {
            self.set(Name::MatrixLayoutRow, true);
        }
    }

    pub fn profile(&self) -> Profile {
        Profile::from_raw(self.get_int_option(CompilerOptionName::Profile) as u32)
    }

    pub fn set_profile(&mut self, profile: &Profile) {
        self.set(CompilerOptionName::Profile, profile.raw as i32);
    }

    pub fn profile_version(&self) -> ProfileVersion {
        self.profile().version()
    }

    pub fn set_profile_version(&mut self, version: ProfileVersion) {
        let mut profile = self.profile();
        profile.set_version(version);
        self.set_profile(&profile);
    }

    pub fn add_capability_atom(&mut self, capability: CapabilityName) {
        self.add(CompilerOptionName::Capability, i32::from(capability.raw()));
    }

    pub fn add_preprocessor_define(&mut self, name: impl Into<Vec<u8>>, value: impl Into<Vec<u8>>) {
        self.add(
            CompilerOptionName::MacroDefine,
            CompilerOptionValue {
                kind: CompilerOptionValueKind::STRING,
                string_value: name.into(),
                string_value2: value.into(),
                ..Default::default()
            },
        );
    }

    pub fn add_search_path(&mut self, path: impl Into<Vec<u8>>) {
        self.add(
            CompilerOptionName::Include,
            CompilerOptionValue::from_string(path),
        );
    }

    pub fn should_emit_spirv_directly(&self) -> bool {
        self.get_int_option(CompilerOptionName::EmitSpirvMethod) != EMIT_SPIRV_VIA_GLSL
    }

    pub fn downstream_args(&self, tool: &[u8]) -> Vec<Vec<u8>> {
        self.get_array(CompilerOptionName::DownstreamArgs)
            .iter()
            .filter(|value| c_string_prefix(&value.string_value) == c_string_prefix(tool))
            .flat_map(|value| split_delimited(&value.string_value2, b'\n'))
            .map(<[u8]>::to_vec)
            .collect()
    }

    pub fn serialize(&self, output: &mut SerializedOptionsData) {
        for (&name, values) in &self.options {
            for value in values {
                let string_value0 = output.add_string(&value.string_value);
                let string_value1 = output.add_string(&value.string_value2);
                output.entries.push(CompilerOptionEntry {
                    name,
                    value: CompilerOptionRawValue {
                        kind: value.kind,
                        int_value0: value.int_value,
                        int_value1: value.int_value2,
                        string_value0,
                        string_value1,
                    },
                });
            }
        }
    }
}

// Generated by tools/generate-compiler-option-names.py from pinned Slang.
#[allow(non_upper_case_globals)]
impl CompilerOptionName {
    pub const MacroDefine: Self = Self(0);
    pub const DepFile: Self = Self(1);
    pub const EntryPointName: Self = Self(2);
    pub const Specialize: Self = Self(3);
    pub const Help: Self = Self(4);
    pub const HelpStyle: Self = Self(5);
    pub const Include: Self = Self(6);
    pub const Language: Self = Self(7);
    pub const MatrixLayoutColumn: Self = Self(8);
    pub const MatrixLayoutRow: Self = Self(9);
    pub const ZeroInitialize: Self = Self(10);
    pub const IgnoreCapabilities: Self = Self(11);
    pub const RestrictiveCapabilityCheck: Self = Self(12);
    pub const ModuleName: Self = Self(13);
    pub const Output: Self = Self(14);
    pub const Profile: Self = Self(15);
    pub const Stage: Self = Self(16);
    pub const Target: Self = Self(17);
    pub const Version: Self = Self(18);
    pub const WarningsAsErrors: Self = Self(19);
    pub const DisableWarnings: Self = Self(20);
    pub const EnableWarning: Self = Self(21);
    pub const DisableWarning: Self = Self(22);
    pub const DumpWarningDiagnostics: Self = Self(23);
    pub const InputFilesRemain: Self = Self(24);
    pub const EmitIr: Self = Self(25);
    pub const ReportDownstreamTime: Self = Self(26);
    pub const ReportPerfBenchmark: Self = Self(27);
    pub const ReportCheckpointIntermediates: Self = Self(28);
    pub const SkipSPIRVValidation: Self = Self(29);
    pub const SourceEmbedStyle: Self = Self(30);
    pub const SourceEmbedName: Self = Self(31);
    pub const SourceEmbedLanguage: Self = Self(32);
    pub const DisableShortCircuit: Self = Self(33);
    pub const MinimumSlangOptimization: Self = Self(34);
    pub const DisableNonEssentialValidations: Self = Self(35);
    pub const DisableSourceMap: Self = Self(36);
    pub const UnscopedEnum: Self = Self(37);
    pub const PreserveParameters: Self = Self(38);
    pub const Capability: Self = Self(39);
    pub const DefaultImageFormatUnknown: Self = Self(40);
    pub const DisableDynamicDispatch: Self = Self(41);
    pub const DisableSpecialization: Self = Self(42);
    pub const FloatingPointMode: Self = Self(43);
    pub const DebugInformation: Self = Self(44);
    pub const LineDirectiveMode: Self = Self(45);
    pub const Optimization: Self = Self(46);
    pub const Obfuscate: Self = Self(47);
    pub const VulkanBindShift: Self = Self(48);
    pub const VulkanBindGlobals: Self = Self(49);
    pub const VulkanInvertY: Self = Self(50);
    pub const VulkanUseDxPositionW: Self = Self(51);
    pub const VulkanUseEntryPointName: Self = Self(52);
    pub const VulkanUseGLLayout: Self = Self(53);
    pub const VulkanEmitReflection: Self = Self(54);
    pub const GLSLForceScalarLayout: Self = Self(55);
    pub const EnableEffectAnnotations: Self = Self(56);
    pub const EmitSpirvViaGLSL: Self = Self(57);
    pub const EmitSpirvDirectly: Self = Self(58);
    pub const SPIRVCoreGrammarJSON: Self = Self(59);
    pub const IncompleteLibrary: Self = Self(60);
    pub const CompilerPath: Self = Self(61);
    pub const DefaultDownstreamCompiler: Self = Self(62);
    pub const DownstreamArgs: Self = Self(63);
    pub const PassThrough: Self = Self(64);
    pub const DumpRepro: Self = Self(65);
    pub const DumpReproOnError: Self = Self(66);
    pub const ExtractRepro: Self = Self(67);
    pub const LoadRepro: Self = Self(68);
    pub const LoadReproDirectory: Self = Self(69);
    pub const ReproFallbackDirectory: Self = Self(70);
    pub const DumpAst: Self = Self(71);
    pub const DumpIntermediatePrefix: Self = Self(72);
    pub const DumpIntermediates: Self = Self(73);
    pub const DumpIr: Self = Self(74);
    pub const DumpIrIds: Self = Self(75);
    pub const PreprocessorOutput: Self = Self(76);
    pub const OutputIncludes: Self = Self(77);
    pub const ReproFileSystem: Self = Self(78);
    pub const REMOVED_SerialIR: Self = Self(79);
    pub const SkipCodeGen: Self = Self(80);
    pub const ValidateIr: Self = Self(81);
    pub const VerbosePaths: Self = Self(82);
    pub const VerifyDebugSerialIr: Self = Self(83);
    pub const NoCodeGen: Self = Self(84);
    pub const FileSystem: Self = Self(85);
    pub const Heterogeneous: Self = Self(86);
    pub const NoMangle: Self = Self(87);
    pub const NoHLSLBinding: Self = Self(88);
    pub const NoHLSLPackConstantBufferElements: Self = Self(89);
    pub const ValidateUniformity: Self = Self(90);
    pub const AllowGLSL: Self = Self(91);
    pub const EnableExperimentalPasses: Self = Self(92);
    pub const BindlessSpaceIndex: Self = Self(93);
    pub const SPIRVResourceHeapStride: Self = Self(94);
    pub const SPIRVSamplerHeapStride: Self = Self(95);
    pub const ArchiveType: Self = Self(96);
    pub const CompileCoreModule: Self = Self(97);
    pub const Doc: Self = Self(98);
    pub const IrCompression: Self = Self(99);
    pub const LoadCoreModule: Self = Self(100);
    pub const ReferenceModule: Self = Self(101);
    pub const SaveCoreModule: Self = Self(102);
    pub const SaveCoreModuleBinSource: Self = Self(103);
    pub const TrackLiveness: Self = Self(104);
    pub const LoopInversion: Self = Self(105);
    pub const ParameterBlocksUseRegisterSpaces: Self = Self(106);
    pub const LanguageVersion: Self = Self(107);
    pub const TypeConformance: Self = Self(108);
    pub const EnableExperimentalDynamicDispatch: Self = Self(109);
    pub const EmitReflectionJSON: Self = Self(110);
    pub const CountOfParsableOptions: Self = Self(111);
    pub const DebugInformationFormat: Self = Self(112);
    pub const VulkanBindShiftAll: Self = Self(113);
    pub const GenerateWholeProgram: Self = Self(114);
    pub const UseUpToDateBinaryModule: Self = Self(115);
    pub const EmbedDownstreamIR: Self = Self(116);
    pub const ForceDXLayout: Self = Self(117);
    pub const EmitSpirvMethod: Self = Self(118);
    pub const SaveGLSLModuleBinSource: Self = Self(119);
    pub const SkipDownstreamLinking: Self = Self(120);
    pub const DumpModule: Self = Self(121);
    pub const GetModuleInfo: Self = Self(122);
    pub const GetSupportedModuleVersions: Self = Self(123);
    pub const EmitSeparateDebug: Self = Self(124);
    pub const DenormalModeFp16: Self = Self(125);
    pub const DenormalModeFp32: Self = Self(126);
    pub const DenormalModeFp64: Self = Self(127);
    pub const UseMSVCStyleBitfieldPacking: Self = Self(128);
    pub const ForceCLayout: Self = Self(129);
    pub const ExperimentalFeature: Self = Self(130);
    pub const ReportDetailedPerfBenchmark: Self = Self(131);
    pub const ValidateIRDetailed: Self = Self(132);
    pub const DumpIRBefore: Self = Self(133);
    pub const DumpIRAfter: Self = Self(134);
    pub const EmitCPUMethod: Self = Self(135);
    pub const EmitCPUViaCPP: Self = Self(136);
    pub const EmitCPUViaLLVM: Self = Self(137);
    pub const LLVMTargetTriple: Self = Self(138);
    pub const LLVMCPU: Self = Self(139);
    pub const LLVMFeatures: Self = Self(140);
    pub const EnableRichDiagnostics: Self = Self(141);
    pub const ReportDynamicDispatchSites: Self = Self(142);
    pub const EnableMachineReadableDiagnostics: Self = Self(143);
    pub const DiagnosticColor: Self = Self(144);
    pub const TraceCoverage: Self = Self(145);
    pub const TraceCoverageBinding: Self = Self(146);
    pub const TraceCoverageReservedSpace: Self = Self(147);
    pub const TraceFunctionCoverage: Self = Self(148);
    pub const TraceBranchCoverage: Self = Self(149);
    pub const CoverageManifestOutput: Self = Self(150);
    pub const TraceCoverageCounterByteWidth: Self = Self(151);
    pub const TraceCoverageBoolean: Self = Self(152);
    pub const SPIRVUnifiedDescriptorHeapStride: Self = Self(154);
    pub const WarningLevel: Self = Self(155);
    pub const SeparateDebugInfoOutput: Self = Self(156);
    pub const DebugInfoIncludeSource: Self = Self(157);
    pub const TraceCoverageBindlessIndex: Self = Self(158);
    pub const GetCompilerPath: Self = Self(159);
    pub const BitfieldPackingRules: Self = Self(160);
    pub const DisableNotes: Self = Self(161);
    pub const DiagnosticFormat: Self = Self(162);
    pub const EnableExtendedHLSLBackwardsCompatibility: Self = Self(163);
    pub const HLSLMethodsMutatingByDefault: Self = Self(164);
    pub const ValidateWithDownstreamCompiler: Self = Self(165);
    pub const CountOf: Self = Self(166);
}
// End of generated compiler option IDs.

macro_rules! boolean_option_accessors {
    ($($method:ident => $option:ident),* $(,)?) => {
        $(
            pub fn $method(&self) -> bool {
                self.get_bool_option(CompilerOptionName::$option)
            }
        )*
    };
}

macro_rules! integer_option_accessors {
    ($($method:ident => $option:ident),* $(,)?) => {
        $(
            pub fn $method(&self) -> i32 {
                self.get_int_option(CompilerOptionName::$option)
            }
        )*
    };
}

fn append_option_name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b' ');
    out.extend_from_slice(name);
}

fn append_option_value(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    append_option_name(out, name);
    out.push(b' ');
    out.extend_from_slice(value);
}

fn append_vulkan_shift_flag(out: &mut Vec<u8>, kind: i32) -> bool {
    let Some(info) = HlslToVulkanLayoutOptions::kind_infos()
        .iter()
        .find(|info| info.value == kind)
    else {
        return false;
    };
    out.extend_from_slice(b" -fvk-");
    out.extend_from_slice(info.names);
    out.extend_from_slice(b"-shift");
    true
}

fn trim_horizontal(text: &[u8]) -> &[u8] {
    let Some(begin) = text
        .iter()
        .position(|&byte| !is_horizontal_whitespace(byte))
    else {
        return &[];
    };
    let end = text
        .iter()
        .rposition(|&byte| !is_horizontal_whitespace(byte))
        .unwrap()
        + 1;
    &text[begin..end]
}

impl CompilerOptionSet {
    boolean_option_accessors!(
        should_use_scalar_layout => GLSLForceScalarLayout,
        should_use_dx_layout => ForceDXLayout,
        should_use_c_layout => ForceCLayout,
        should_dump_intermediates => DumpIntermediates,
        should_dump_ir => DumpIr,
        should_obfuscate_code => Obfuscate,
        should_perform_minimum_optimizations => MinimumSlangOptimization,
        should_emit_separate_debug_info => EmitSeparateDebug,
        should_include_source_in_debug_info => DebugInfoIncludeSource,
        should_emit_rich_diagnostics => EnableRichDiagnostics,
        should_emit_machine_readable_diagnostics => EnableMachineReadableDiagnostics,
    );

    integer_option_accessors!(
        floating_point_mode => FloatingPointMode,
        denormal_mode_fp16 => DenormalModeFp16,
        denormal_mode_fp32 => DenormalModeFp32,
        denormal_mode_fp64 => DenormalModeFp64,
        line_directive_mode => LineDirectiveMode,
        optimization_level => Optimization,
        debug_info_level => DebugInformation,
        language_version => LanguageVersion,
    );

    pub fn should_run_nonessential_validation(&self) -> bool {
        !self.get_bool_option(CompilerOptionName::DisableNonEssentialValidations)
    }

    pub fn should_have_source_map(&self) -> bool {
        !self.get_bool_option(CompilerOptionName::DisableSourceMap)
    }

    /// Reconstructs the settings represented in Slang's embedded debug command line.
    pub fn write_command_line_args(&self, out: &mut Vec<u8>, catalog: &CommandOptions) {
        use CompilerOptionName as Name;
        for (&key, values) in &self.options {
            let name = catalog
                .find_option_by_user_value(key.0)
                .map(|index| catalog.first_name_for_option(index))
                .unwrap_or_default();

            if key == Name::Capability {
                let mut joined = Vec::new();
                for value in values {
                    if !joined.is_empty() {
                        joined.push(b'+');
                    }
                    if value.kind == CompilerOptionValueKind::INT {
                        let raw =
                            u16::try_from(value.int_value).expect("capability ID fits the table");
                        joined.extend_from_slice(CapabilityName::from_raw(raw).unwrap().name());
                    } else {
                        joined.extend_from_slice(&value.string_value);
                    }
                }
                if !joined.is_empty() {
                    append_option_value(out, name, &joined);
                }
                continue;
            }

            if matches!(
                key,
                Name::GLSLForceScalarLayout
                    | Name::ForceDXLayout
                    | Name::ForceCLayout
                    | Name::MatrixLayoutRow
                    | Name::MatrixLayoutColumn
                    | Name::VulkanInvertY
                    | Name::VulkanUseDxPositionW
                    | Name::VulkanUseEntryPointName
                    | Name::VulkanUseGLLayout
                    | Name::VulkanEmitReflection
                    | Name::EnableEffectAnnotations
                    | Name::DefaultImageFormatUnknown
                    | Name::DisableDynamicDispatch
                    | Name::DisableSpecialization
                    | Name::DumpIntermediates
                    | Name::MinimumSlangOptimization
                    | Name::SkipSPIRVValidation
                    | Name::ValidateWithDownstreamCompiler
                    | Name::ZeroInitialize
                    | Name::IgnoreCapabilities
                    | Name::RestrictiveCapabilityCheck
                    | Name::DisableShortCircuit
                    | Name::DisableNonEssentialValidations
                    | Name::DisableSourceMap
                    | Name::UnscopedEnum
                    | Name::PreserveParameters
                    | Name::Obfuscate
                    | Name::IncompleteLibrary
                    | Name::EnableExperimentalDynamicDispatch
                    | Name::GenerateWholeProgram
                    | Name::ExperimentalFeature
                    | Name::EmitSeparateDebug
                    | Name::TraceCoverage
                    | Name::TraceFunctionCoverage
                    | Name::TraceBranchCoverage
                    | Name::TraceCoverageBoolean
                    | Name::SPIRVUnifiedDescriptorHeapStride
                    | Name::DebugInfoIncludeSource
                    | Name::EmbedDownstreamIR
                    | Name::NoMangle
                    | Name::NoHLSLBinding
                    | Name::NoHLSLPackConstantBufferElements
                    | Name::EnableExperimentalPasses
                    | Name::EnableExtendedHLSLBackwardsCompatibility
                    | Name::HLSLMethodsMutatingByDefault
                    | Name::TrackLiveness
                    | Name::LoopInversion
                    | Name::AllowGLSL
            ) || key == Name::UseMSVCStyleBitfieldPacking
            {
                if (key != Name::UseMSVCStyleBitfieldPacking
                    || !self.has_option(Name::BitfieldPackingRules))
                    && values.first().is_some_and(|value| value.int_value != 0)
                {
                    append_option_name(out, name);
                }
                continue;
            }

            for value in values {
                let integer = value.int_value;
                match key {
                    Name::Include => {
                        out.extend_from_slice(b" -I \"");
                        out.extend_from_slice(&value.string_value);
                        out.push(b'"');
                    }
                    Name::MacroDefine => {
                        out.extend_from_slice(b" -D");
                        out.extend_from_slice(&value.string_value);
                        if !value.string_value2.is_empty() {
                            out.push(b'=');
                            out.extend_from_slice(&value.string_value2);
                        }
                    }
                    Name::VulkanBindShift => {
                        let (kind, set, shift) = value.unpack_int3();
                        if append_vulkan_shift_flag(out, i32::from(kind)) {
                            write!(out, " {shift} {set}").unwrap();
                        }
                    }
                    Name::VulkanBindShiftAll => {
                        if append_vulkan_shift_flag(out, integer) {
                            write!(out, " {} all", value.int_value2).unwrap();
                        }
                    }
                    Name::VulkanBindGlobals | Name::TraceCoverageBinding => {
                        append_option_name(out, name);
                        write!(out, " {integer} {}", value.int_value2).unwrap();
                    }
                    Name::TraceCoverageReservedSpace
                    | Name::TraceCoverageBindlessIndex
                    | Name::BindlessSpaceIndex
                    | Name::SPIRVResourceHeapStride
                    | Name::SPIRVSamplerHeapStride => {
                        append_option_name(out, name);
                        write!(out, " {integer}").unwrap();
                    }
                    Name::Optimization => write!(out, " -O{integer}").unwrap(),
                    Name::DownstreamArgs => {
                        for line in split_delimited(&value.string_value2, b'\n') {
                            out.extend_from_slice(b" -X");
                            out.extend_from_slice(&value.string_value);
                            out.push(b' ');
                            out.extend_from_slice(trim_horizontal(line));
                        }
                    }
                    Name::DebugInformation => write!(out, " -g{integer}").unwrap(),
                    Name::DebugInformationFormat if integer != 0 => {
                        out.extend_from_slice(b" -g");
                        out.extend_from_slice(debug_info_format_name(integer as u32));
                    }
                    Name::Language => append_option_value(
                        out,
                        name,
                        find_name(language_infos(), integer, b"unknown"),
                    ),
                    Name::Profile if integer != 0 => {
                        append_option_value(out, name, Profile::from_raw(integer as u32).name())
                    }
                    Name::LineDirectiveMode => append_option_value(
                        out,
                        name,
                        find_name(line_directive_infos(), integer, b"default"),
                    ),
                    Name::FloatingPointMode => append_option_value(
                        out,
                        name,
                        find_name(floating_point_mode_infos(), integer, b"precise"),
                    ),
                    Name::DenormalModeFp16 | Name::DenormalModeFp32 | Name::DenormalModeFp64 => {
                        append_option_value(
                            out,
                            name,
                            find_name(fp_denormal_mode_infos(), integer, b"any"),
                        )
                    }
                    Name::LanguageVersion => append_option_value(
                        out,
                        name,
                        find_name(language_version_infos(), integer, b"latest"),
                    ),
                    Name::PassThrough if integer != 0 => {
                        append_option_value(out, name, pass_through_name(integer))
                    }
                    Name::TypeConformance
                    | Name::LLVMTargetTriple
                    | Name::LLVMCPU
                    | Name::LLVMFeatures => append_option_value(out, name, &value.string_value),
                    Name::EmitSpirvMethod => match integer {
                        EMIT_SPIRV_DIRECTLY => out.extend_from_slice(b" -emit-spirv-directly"),
                        EMIT_SPIRV_VIA_GLSL => out.extend_from_slice(b" -emit-spirv-via-glsl"),
                        _ => {}
                    },
                    Name::EmitCPUMethod => match integer {
                        EMIT_CPU_VIA_CPP => out.extend_from_slice(b" -emit-cpu-via-cpp"),
                        EMIT_CPU_VIA_LLVM => out.extend_from_slice(b" -emit-cpu-via-llvm"),
                        _ => {}
                    },
                    Name::TraceCoverageCounterByteWidth => {
                        append_option_name(out, name);
                        write!(out, " {}", integer.wrapping_mul(8)).unwrap();
                    }
                    Name::BitfieldPackingRules => {
                        assert_eq!(value.kind, CompilerOptionValueKind::INT);
                        let rule = find_name(bitfield_packing_rules_infos(), integer, b"");
                        assert!(!rule.is_empty());
                        append_option_value(out, name, rule);
                    }
                    _ => {}
                }
            }
        }
    }
}

pub fn apply_settings_to_diagnostic_sink(
    target: &mut DiagnosticSink,
    mut output: Option<&mut DiagnosticSink>,
    options: &CompilerOptionSet,
) -> Emission<()> {
    use CompilerOptionName as Name;

    for value in options.get_array(Name::DisableWarning) {
        override_diagnostic(
            target,
            output.as_deref_mut(),
            &value.string_value,
            Severity::WARNING,
            Severity::DISABLE,
        )?;
    }
    for (name, original, override_to) in [
        (Name::DisableWarnings, Severity::WARNING, Severity::DISABLE),
        (Name::DisableNotes, Severity::NOTE, Severity::DISABLE),
        (Name::EnableWarning, Severity::WARNING, Severity::WARNING),
    ] {
        for value in options.get_array(name) {
            override_diagnostics(
                target,
                output.as_deref_mut(),
                &value.string_value,
                original,
                override_to,
            )?;
        }
    }
    for value in options.get_array(Name::WarningsAsErrors) {
        if c_string_prefix(&value.string_value) == b"all" {
            target.set_flag(flag::TREAT_WARNINGS_AS_ERRORS);
        } else {
            override_diagnostics(
                target,
                output.as_deref_mut(),
                &value.string_value,
                Severity::WARNING,
                Severity::ERROR,
            )?;
        }
    }
    for value in options.get_array(Name::WarningLevel) {
        let level = WarningLevel(value.int_value as u32);
        if matches!(
            level,
            WarningLevel::ALL | WarningLevel::EXTRA | WarningLevel::PEDANTIC
        ) {
            target.enable_warning_level(level);
        }
    }
    if options.should_emit_rich_diagnostics() {
        target.set_flag(flag::ALWAYS_GENERATE_RICH_DIAGNOSTICS);
    }
    if options.should_emit_machine_readable_diagnostics() {
        target.set_flag(flag::MACHINE_READABLE_DIAGNOSTICS);
    }
    if options.has_option(Name::DiagnosticFormat) {
        target.set_diagnostic_format(DiagnosticFormat(
            options.get_int_option(Name::DiagnosticFormat) as u32,
        ));
    }
    if options.has_option(Name::DiagnosticColor) {
        target.set_diagnostic_color(DiagnosticColor(
            options.get_int_option(Name::DiagnosticColor) as u32,
        ));
    }
    Ok(())
}
