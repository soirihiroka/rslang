// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-profile.{h,cpp} and slang-profile-defs.h
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilityAtom, CapabilityName, CapabilitySet},
    source_loc::c_string_prefix,
};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(i32)]
pub enum SourceLanguage {
    #[default]
    Unknown = 0,
    Slang = 1,
    HLSL = 2,
    GLSL = 3,
    C = 4,
    CPP = 5,
    CUDA = 6,
    SPIRV = 7,
    Metal = 8,
    WGSL = 9,
    LLVM = 10,
    CountOf = 11,
}

macro_rules! raw_types {
    ($($type:ident),+ $(,)?) => {
        $(
            #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
            #[repr(transparent)]
            pub struct $type(u32);

            impl $type {
                pub const fn from_raw(raw: u32) -> Self {
                    Self(raw)
                }

                pub const fn raw(self) -> u32 {
                    self.0
                }
            }
        )+
    };
}

raw_types!(Language, Stage, ProfileFamily, ProfileVersion);

#[derive(Clone, Default)]
pub struct Profile {
    pub raw: u32,
    pub additional_capabilities: Vec<CapabilitySet>,
}

impl Profile {
    pub const UNKNOWN: u32 = 0;

    pub fn from_raw(raw: u32) -> Self {
        Self {
            raw,
            additional_capabilities: Vec::new(),
        }
    }

    pub fn from_stage(stage: Stage) -> Self {
        let mut profile = Self::default();
        profile.set_stage(stage);
        profile
    }

    pub fn from_version(version: ProfileVersion) -> Self {
        let mut profile = Self::default();
        profile.set_version(version);
        profile
    }

    pub fn stage(&self) -> Stage {
        Stage::from_raw(self.raw & 0xffff)
    }

    pub fn set_stage(&mut self, stage: Stage) {
        self.raw = (self.raw & !0xffff) | stage.raw();
    }

    pub fn version(&self) -> ProfileVersion {
        ProfileVersion::from_raw(self.raw >> 16)
    }

    pub fn set_version(&mut self, version: ProfileVersion) {
        self.raw = (self.raw & 0xffff) | (version.raw() << 16);
    }

    pub fn family(&self) -> ProfileFamily {
        profile_family(self.version())
    }

    pub fn look_up(name: &[u8]) -> Self {
        let raw = PROFILES
            .iter()
            .find(|entry| entry.name == name)
            .map_or(Self::UNKNOWN, |entry| entry.raw);
        Self::from_raw(raw)
    }

    pub fn look_up_c_string(name: &[u8]) -> Self {
        Self::look_up(c_string_prefix(name))
    }

    pub fn name(&self) -> &'static [u8] {
        PROFILES
            .iter()
            .find(|entry| entry.primary && entry.raw == self.raw)
            .map_or(b"unknown", |entry| entry.name)
    }

    pub fn capability_name(&self) -> CapabilitySet {
        let version = self.version();
        let version_capability = VERSIONS
            .iter()
            .find(|info| info.version == version && version != ProfileVersion::Unknown)
            .map(|info| info.capability);
        let capabilities = version_capability
            .into_iter()
            .chain(stage_name(self.stage()))
            .map(|name| CapabilityName::lookup(name));
        let mut result = CapabilitySet::from_capabilities(capabilities);
        for additional in &self.additional_capabilities {
            result.join(additional);
        }
        result
    }
}

impl PartialEq for Profile {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for Profile {}

pub struct StageInfo {
    pub name: &'static [u8],
    pub stage: Stage,
    primary: bool,
}

struct ProfileInfo {
    name: &'static [u8],
    raw: u32,
    primary: bool,
}

struct VersionInfo {
    version: ProfileVersion,
    family: ProfileFamily,
    capability: &'static [u8],
}

pub fn stage_infos() -> &'static [StageInfo] {
    STAGES
}

pub fn find_stage_by_name(name: &[u8]) -> Stage {
    STAGES
        .iter()
        .find(|entry| entry.name == c_string_prefix(name))
        .map_or(Stage::Unknown, |entry| entry.stage)
}

pub fn stage_text(stage: Stage) -> &'static [u8] {
    STAGES
        .iter()
        .find(|entry| entry.stage == stage)
        .map_or(b"", |entry| entry.name)
}

pub fn stage_name(stage: Stage) -> Option<&'static [u8]> {
    STAGES
        .iter()
        .find(|entry| entry.primary && entry.stage == stage)
        .map(|entry| entry.name)
}

const STAGE_ATOMS: &[(Stage, &[u8])] = &[
    (Stage::Vertex, b"vertex"),
    (Stage::Hull, b"hull"),
    (Stage::Domain, b"domain"),
    (Stage::Geometry, b"geometry"),
    (Stage::Fragment, b"fragment"),
    (Stage::Compute, b"compute"),
    (Stage::Mesh, b"_mesh"),
    (Stage::Amplification, b"_amplification"),
    (Stage::AnyHit, b"_anyhit"),
    (Stage::ClosestHit, b"_closesthit"),
    (Stage::Intersection, b"_intersection"),
    (Stage::RayGeneration, b"_raygen"),
    (Stage::Miss, b"_miss"),
    (Stage::Callable, b"_callable"),
    (Stage::Dispatch, b"dispatch"),
    (Stage::Node, b"_node"),
];

pub fn stage_from_atom(atom: CapabilityAtom) -> Stage {
    STAGE_ATOMS
        .iter()
        .find(|&&(_, name)| CapabilityAtom::lookup_exact(name) == Some(atom))
        .map(|&(stage, _)| stage)
        .expect("known stage atom")
}

pub fn atom_from_stage(stage: Stage) -> CapabilityAtom {
    let (_, name) = STAGE_ATOMS
        .iter()
        .find(|&&(candidate, _)| candidate == stage)
        .expect("known stage");
    CapabilityAtom::lookup_exact(name).expect("stage atom defined by Slang")
}

pub fn profile_family(version: ProfileVersion) -> ProfileFamily {
    VERSIONS
        .iter()
        .find(|info| info.version == version)
        .map_or(ProfileFamily::Unknown, |info| info.family)
}

pub fn is_raytracing_stage(stage: Stage) -> bool {
    matches!(
        stage,
        Stage::RayGeneration
            | Stage::Miss
            | Stage::Intersection
            | Stage::ClosestHit
            | Stage::Callable
            | Stage::AnyHit
    )
}

pub fn append_stage(stage: Stage, output: &mut Vec<u8>) {
    output.extend_from_slice(stage_name(stage).unwrap_or_default());
}

pub fn append_profile_version(version: ProfileVersion, output: &mut Vec<u8>) {
    output.extend_from_slice(Profile::from_version(version).name());
}

pub fn hlsl_profile_name(profile: &Profile) -> Vec<u8> {
    let version = if profile.family() == ProfileFamily::DX {
        profile.version()
    } else {
        ProfileVersion::DX_5_1
    };
    let prefix: &[u8] = match profile.stage() {
        Stage::Vertex => b"vs",
        Stage::Hull => b"hs",
        Stage::Domain => b"ds",
        Stage::Geometry => b"gs",
        Stage::Fragment => b"ps",
        Stage::Compute => b"cs",
        Stage::Amplification => b"as",
        Stage::Mesh => b"ms",
        _ => b"lib",
    };
    let suffix: &[u8] = match version {
        ProfileVersion::DX_4_0 => b"_4_0",
        ProfileVersion::DX_4_1 => b"_4_1",
        ProfileVersion::DX_5_0 => b"_5_0",
        ProfileVersion::DX_5_1 => b"_5_1",
        ProfileVersion::DX_6_0 => b"_6_0",
        ProfileVersion::DX_6_1 => b"_6_1",
        ProfileVersion::DX_6_2 => b"_6_2",
        ProfileVersion::DX_6_3 => b"_6_3",
        ProfileVersion::DX_6_4 => b"_6_4",
        ProfileVersion::DX_6_5 => b"_6_5",
        ProfileVersion::DX_6_6 => b"_6_6",
        ProfileVersion::DX_6_7 => b"_6_7",
        ProfileVersion::DX_6_8 => b"_6_8",
        ProfileVersion::DX_6_9 => b"_6_9",
        ProfileVersion::DX_6_10 => b"_6_10",
        _ => return b"unknown".to_vec(),
    };
    [prefix, suffix].concat()
}
// Generated by tools/generate-profile-tables.py from pinned Slang.

#[allow(non_upper_case_globals)]
impl Language {
    pub const Unknown: Self = Self(0);
    pub const HLSL: Self = Self(1);
    pub const DXBytecode: Self = Self(2);
    pub const DXBytecodeAssembly: Self = Self(3);
    pub const DXIL: Self = Self(4);
    pub const DXILAssembly: Self = Self(5);
    pub const GLSL: Self = Self(6);
    pub const GLSL_ES: Self = Self(7);
    pub const GLSL_VK: Self = Self(8);
    pub const SPIRV: Self = Self(9);
    pub const SPIRV_GL: Self = Self(10);
    pub const C: Self = Self(11);
    pub const CPP: Self = Self(12);
    pub const METAL: Self = Self(13);
}

#[allow(non_upper_case_globals)]
impl Stage {
    pub const Unknown: Self = Self(0);
    pub const Vertex: Self = Self(1);
    pub const Hull: Self = Self(2);
    pub const TessControl: Self = Self(2);
    pub const Domain: Self = Self(3);
    pub const TessEval: Self = Self(3);
    pub const Geometry: Self = Self(4);
    pub const Pixel: Self = Self(5);
    pub const Compute: Self = Self(6);
    pub const RayGeneration: Self = Self(7);
    pub const Intersection: Self = Self(8);
    pub const AnyHit: Self = Self(9);
    pub const ClosestHit: Self = Self(10);
    pub const Miss: Self = Self(11);
    pub const Callable: Self = Self(12);
    pub const Mesh: Self = Self(13);
    pub const Amplification: Self = Self(14);
    pub const Task: Self = Self(14);
    pub const Dispatch: Self = Self(15);
    pub const Node: Self = Self(16);
    pub const Fragment: Self = Self(5);
}

#[allow(non_upper_case_globals)]
impl ProfileFamily {
    pub const Unknown: Self = Self(0);
    pub const DX: Self = Self(1);
    pub const GLSL: Self = Self(2);
    pub const METAL: Self = Self(3);
    pub const SPIRV: Self = Self(4);
}

#[allow(non_upper_case_globals)]
impl ProfileVersion {
    pub const Unknown: Self = Self(0);
    pub const DX_4_0: Self = Self(1);
    pub const DX_4_1: Self = Self(2);
    pub const DX_5_0: Self = Self(3);
    pub const DX_5_1: Self = Self(4);
    pub const DX_6_0: Self = Self(5);
    pub const DX_6_1: Self = Self(6);
    pub const DX_6_2: Self = Self(7);
    pub const DX_6_3: Self = Self(8);
    pub const DX_6_4: Self = Self(9);
    pub const DX_6_5: Self = Self(10);
    pub const DX_6_6: Self = Self(11);
    pub const DX_6_7: Self = Self(12);
    pub const DX_6_8: Self = Self(13);
    pub const DX_6_9: Self = Self(14);
    pub const DX_6_10: Self = Self(15);
    pub const GLSL_150: Self = Self(16);
    pub const GLSL_330: Self = Self(17);
    pub const GLSL_400: Self = Self(18);
    pub const GLSL_410: Self = Self(19);
    pub const GLSL_420: Self = Self(20);
    pub const GLSL_430: Self = Self(21);
    pub const GLSL_440: Self = Self(22);
    pub const GLSL_450: Self = Self(23);
    pub const GLSL_460: Self = Self(24);
    pub const METAL_2_3: Self = Self(25);
    pub const METAL_2_4: Self = Self(26);
    pub const SPIRV_1_0: Self = Self(27);
    pub const SPIRV_1_1: Self = Self(28);
    pub const SPIRV_1_2: Self = Self(29);
    pub const SPIRV_1_3: Self = Self(30);
    pub const SPIRV_1_4: Self = Self(31);
    pub const SPIRV_1_5: Self = Self(32);
    pub const SPIRV_1_6: Self = Self(33);
}

#[allow(non_upper_case_globals)]
impl Profile {
    pub const DX_Compute_4_0: u32 = 0x00010006;
    pub const DX_Compute_4_1: u32 = 0x00020006;
    pub const DX_Compute_5_0: u32 = 0x00030006;
    pub const DX_Compute_5_1: u32 = 0x00040006;
    pub const DX_Compute_6_0: u32 = 0x00050006;
    pub const DX_Compute_6_1: u32 = 0x00060006;
    pub const DX_Compute_6_2: u32 = 0x00070006;
    pub const DX_Compute_6_3: u32 = 0x00080006;
    pub const DX_Compute_6_4: u32 = 0x00090006;
    pub const DX_Compute_6_5: u32 = 0x000a0006;
    pub const DX_Compute_6_6: u32 = 0x000b0006;
    pub const DX_Compute_6_7: u32 = 0x000c0006;
    pub const DX_Compute_6_8: u32 = 0x000d0006;
    pub const DX_Compute_6_9: u32 = 0x000e0006;
    pub const DX_Compute_6_10: u32 = 0x000f0006;
    pub const DX_Domain_5_0: u32 = 0x00030003;
    pub const DX_Domain_5_1: u32 = 0x00040003;
    pub const DX_Domain_6_0: u32 = 0x00050003;
    pub const DX_Domain_6_1: u32 = 0x00060003;
    pub const DX_Domain_6_2: u32 = 0x00070003;
    pub const DX_Domain_6_3: u32 = 0x00080003;
    pub const DX_Domain_6_4: u32 = 0x00090003;
    pub const DX_Domain_6_5: u32 = 0x000a0003;
    pub const DX_Domain_6_6: u32 = 0x000b0003;
    pub const DX_Domain_6_7: u32 = 0x000c0003;
    pub const DX_Domain_6_8: u32 = 0x000d0003;
    pub const DX_Domain_6_9: u32 = 0x000e0003;
    pub const DX_Domain_6_10: u32 = 0x000f0003;
    pub const DX_Geometry_4_0: u32 = 0x00010004;
    pub const DX_Geometry_4_1: u32 = 0x00020004;
    pub const DX_Geometry_5_0: u32 = 0x00030004;
    pub const DX_Geometry_5_1: u32 = 0x00040004;
    pub const DX_Geometry_6_0: u32 = 0x00050004;
    pub const DX_Geometry_6_1: u32 = 0x00060004;
    pub const DX_Geometry_6_2: u32 = 0x00070004;
    pub const DX_Geometry_6_3: u32 = 0x00080004;
    pub const DX_Geometry_6_4: u32 = 0x00090004;
    pub const DX_Geometry_6_5: u32 = 0x000a0004;
    pub const DX_Geometry_6_6: u32 = 0x000b0004;
    pub const DX_Geometry_6_7: u32 = 0x000c0004;
    pub const DX_Geometry_6_8: u32 = 0x000d0004;
    pub const DX_Geometry_6_9: u32 = 0x000e0004;
    pub const DX_Geometry_6_10: u32 = 0x000f0004;
    pub const DX_Hull_5_0: u32 = 0x00030002;
    pub const DX_Hull_5_1: u32 = 0x00040002;
    pub const DX_Hull_6_0: u32 = 0x00050002;
    pub const DX_Hull_6_1: u32 = 0x00060002;
    pub const DX_Hull_6_2: u32 = 0x00070002;
    pub const DX_Hull_6_3: u32 = 0x00080002;
    pub const DX_Hull_6_4: u32 = 0x00090002;
    pub const DX_Hull_6_5: u32 = 0x000a0002;
    pub const DX_Hull_6_6: u32 = 0x000b0002;
    pub const DX_Hull_6_7: u32 = 0x000c0002;
    pub const DX_Hull_6_8: u32 = 0x000d0002;
    pub const DX_Hull_6_9: u32 = 0x000e0002;
    pub const DX_Hull_6_10: u32 = 0x000f0002;
    pub const DX_Fragment_4_0: u32 = 0x00010005;
    pub const DX_Fragment_4_1: u32 = 0x00020005;
    pub const DX_Fragment_5_0: u32 = 0x00030005;
    pub const DX_Fragment_5_1: u32 = 0x00040005;
    pub const DX_Fragment_6_0: u32 = 0x00050005;
    pub const DX_Fragment_6_1: u32 = 0x00060005;
    pub const DX_Fragment_6_2: u32 = 0x00070005;
    pub const DX_Fragment_6_3: u32 = 0x00080005;
    pub const DX_Fragment_6_4: u32 = 0x00090005;
    pub const DX_Fragment_6_5: u32 = 0x000a0005;
    pub const DX_Fragment_6_6: u32 = 0x000b0005;
    pub const DX_Fragment_6_7: u32 = 0x000c0005;
    pub const DX_Fragment_6_8: u32 = 0x000d0005;
    pub const DX_Fragment_6_9: u32 = 0x000e0005;
    pub const DX_Fragment_6_10: u32 = 0x000f0005;
    pub const DX_Vertex_4_0: u32 = 0x00010001;
    pub const DX_Vertex_4_1: u32 = 0x00020001;
    pub const DX_Vertex_5_0: u32 = 0x00030001;
    pub const DX_Vertex_5_1: u32 = 0x00040001;
    pub const DX_Vertex_6_0: u32 = 0x00050001;
    pub const DX_Vertex_6_1: u32 = 0x00060001;
    pub const DX_Vertex_6_2: u32 = 0x00070001;
    pub const DX_Vertex_6_3: u32 = 0x00080001;
    pub const DX_Vertex_6_4: u32 = 0x00090001;
    pub const DX_Vertex_6_5: u32 = 0x000a0001;
    pub const DX_Vertex_6_6: u32 = 0x000b0001;
    pub const DX_Vertex_6_7: u32 = 0x000c0001;
    pub const DX_Vertex_6_8: u32 = 0x000d0001;
    pub const DX_Vertex_6_9: u32 = 0x000e0001;
    pub const DX_Vertex_6_10: u32 = 0x000f0001;
    pub const DX_Mesh_6_5: u32 = 0x000a000d;
    pub const DX_Mesh_6_6: u32 = 0x000b000d;
    pub const DX_Mesh_6_7: u32 = 0x000c000d;
    pub const DX_Mesh_6_8: u32 = 0x000d000d;
    pub const DX_Mesh_6_9: u32 = 0x000e000d;
    pub const DX_Mesh_6_10: u32 = 0x000f000d;
    pub const DX_Amplification_6_5: u32 = 0x000a000e;
    pub const DX_Amplification_6_6: u32 = 0x000b000e;
    pub const DX_Amplification_6_7: u32 = 0x000c000e;
    pub const DX_Amplification_6_8: u32 = 0x000d000e;
    pub const DX_Amplification_6_9: u32 = 0x000e000e;
    pub const DX_Amplification_6_10: u32 = 0x000f000e;
    pub const DX_None_4_0: u32 = 0x00010000;
    pub const DX_None_4_1: u32 = 0x00020000;
    pub const DX_None_5_0: u32 = 0x00030000;
    pub const DX_None_5_1: u32 = 0x00040000;
    pub const DX_None_6_0: u32 = 0x00050000;
    pub const DX_Lib_6_1: u32 = 0x00060000;
    pub const DX_Lib_6_2: u32 = 0x00070000;
    pub const DX_Lib_6_3: u32 = 0x00080000;
    pub const DX_Lib_6_4: u32 = 0x00090000;
    pub const DX_Lib_6_5: u32 = 0x000a0000;
    pub const DX_Lib_6_6: u32 = 0x000b0000;
    pub const DX_Lib_6_7: u32 = 0x000c0000;
    pub const DX_Lib_6_8: u32 = 0x000d0000;
    pub const DX_Lib_6_9: u32 = 0x000e0000;
    pub const DX_Lib_6_10: u32 = 0x000f0000;
    pub const DX_None_6_1: u32 = 0x00060000;
    pub const DX_None_6_2: u32 = 0x00070000;
    pub const DX_None_6_3: u32 = 0x00080000;
    pub const DX_None_6_4: u32 = 0x00090000;
    pub const DX_None_6_5: u32 = 0x000a0000;
    pub const DX_None_6_6: u32 = 0x000b0000;
    pub const DX_None_6_7: u32 = 0x000c0000;
    pub const DX_None_6_8: u32 = 0x000d0000;
    pub const DX_None_6_9: u32 = 0x000e0000;
    pub const DX_None_6_10: u32 = 0x000f0000;
    pub const METAL_LIB_2_3: u32 = 0x00190000;
    pub const METAL_LIB_2_4: u32 = 0x001a0000;
    pub const SPIRV_LIB_1_0: u32 = 0x001b0000;
    pub const SPIRV_LIB_1_1: u32 = 0x001c0000;
    pub const SPIRV_LIB_1_2: u32 = 0x001d0000;
    pub const SPIRV_LIB_1_3: u32 = 0x001e0000;
    pub const SPIRV_LIB_1_4: u32 = 0x001f0000;
    pub const SPIRV_LIB_1_5: u32 = 0x00200000;
    pub const SPIRV_LIB_1_6: u32 = 0x00210000;
    pub const GLSL_None_150: u32 = 0x00100000;
    pub const GLSL_None_330: u32 = 0x00110000;
    pub const GLSL_None_400: u32 = 0x00120000;
    pub const GLSL_None_410: u32 = 0x00130000;
    pub const GLSL_None_420: u32 = 0x00140000;
    pub const GLSL_None_430: u32 = 0x00150000;
    pub const GLSL_None_440: u32 = 0x00160000;
    pub const GLSL_None_450: u32 = 0x00170000;
    pub const GLSL_None_460: u32 = 0x00180000;
    pub const GLSL_Vertex_150: u32 = 0x00100001;
    pub const GLSL_Vertex_330: u32 = 0x00110001;
    pub const GLSL_Vertex_400: u32 = 0x00120001;
    pub const GLSL_Vertex_410: u32 = 0x00130001;
    pub const GLSL_Vertex_420: u32 = 0x00140001;
    pub const GLSL_Vertex_430: u32 = 0x00150001;
    pub const GLSL_Vertex_440: u32 = 0x00160001;
    pub const GLSL_Vertex_450: u32 = 0x00170001;
    pub const GLSL_Fragment_150: u32 = 0x00100005;
    pub const GLSL_Fragment_330: u32 = 0x00110005;
    pub const GLSL_Fragment_400: u32 = 0x00120005;
    pub const GLSL_Fragment_410: u32 = 0x00130005;
    pub const GLSL_Fragment_420: u32 = 0x00140005;
    pub const GLSL_Fragment_430: u32 = 0x00150005;
    pub const GLSL_Fragment_440: u32 = 0x00160005;
    pub const GLSL_Fragment_450: u32 = 0x00170005;
    pub const GLSL_Geometry_150: u32 = 0x00100004;
    pub const GLSL_Geometry_330: u32 = 0x00110004;
    pub const GLSL_Geometry_400: u32 = 0x00120004;
    pub const GLSL_Geometry_410: u32 = 0x00130004;
    pub const GLSL_Geometry_420: u32 = 0x00140004;
    pub const GLSL_Geometry_430: u32 = 0x00150004;
    pub const GLSL_Geometry_440: u32 = 0x00160004;
    pub const GLSL_Geometry_450: u32 = 0x00170004;
    pub const GLSL_Compute_430: u32 = 0x00150006;
    pub const GLSL_Compute_440: u32 = 0x00160006;
    pub const GLSL_Compute_450: u32 = 0x00170006;
    pub const GLSL_Mesh_450: u32 = 0x0017000d;
    pub const GLSL_TessControl_400: u32 = 0x00120002;
    pub const GLSL_TessControl_410: u32 = 0x00130002;
    pub const GLSL_TessControl_420: u32 = 0x00140002;
    pub const GLSL_TessControl_430: u32 = 0x00150002;
    pub const GLSL_TessControl_440: u32 = 0x00160002;
    pub const GLSL_TessControl_450: u32 = 0x00170002;
    pub const GLSL_TessEval_400: u32 = 0x00120003;
    pub const GLSL_TessEval_410: u32 = 0x00130003;
    pub const GLSL_TessEval_420: u32 = 0x00140003;
    pub const GLSL_TessEval_430: u32 = 0x00150003;
    pub const GLSL_TessEval_440: u32 = 0x00160003;
    pub const GLSL_TessEval_450: u32 = 0x00170003;
    pub const GLSL_Task_450: u32 = 0x0017000e;
    pub const GLSL_Vertex: u32 = 0x00170001;
    pub const GLSL_Fragment: u32 = 0x00170005;
    pub const GLSL_Geometry: u32 = 0x00170004;
    pub const GLSL_TessControl: u32 = 0x00170002;
    pub const GLSL_TessEval: u32 = 0x00170003;
    pub const GLSL_Compute: u32 = 0x00170006;
    pub const GLSL_Mesh: u32 = 0x0017000d;
    pub const GLSL_Task: u32 = 0x0017000e;
}

#[rustfmt::skip]
const STAGES: &[StageInfo] = &[
    StageInfo { name: b"vertex", stage: Stage::Vertex, primary: true },
    StageInfo { name: b"hull", stage: Stage::Hull, primary: true },
    StageInfo { name: b"tesscontrol", stage: Stage::TessControl, primary: false },
    StageInfo { name: b"domain", stage: Stage::Domain, primary: true },
    StageInfo { name: b"tesseval", stage: Stage::TessEval, primary: false },
    StageInfo { name: b"geometry", stage: Stage::Geometry, primary: true },
    StageInfo { name: b"pixel", stage: Stage::Pixel, primary: true },
    StageInfo { name: b"compute", stage: Stage::Compute, primary: true },
    StageInfo { name: b"raygeneration", stage: Stage::RayGeneration, primary: true },
    StageInfo { name: b"intersection", stage: Stage::Intersection, primary: true },
    StageInfo { name: b"anyhit", stage: Stage::AnyHit, primary: true },
    StageInfo { name: b"closesthit", stage: Stage::ClosestHit, primary: true },
    StageInfo { name: b"miss", stage: Stage::Miss, primary: true },
    StageInfo { name: b"callable", stage: Stage::Callable, primary: true },
    StageInfo { name: b"mesh", stage: Stage::Mesh, primary: true },
    StageInfo { name: b"amplification", stage: Stage::Amplification, primary: true },
    StageInfo { name: b"task", stage: Stage::Task, primary: false },
    StageInfo { name: b"dispatch", stage: Stage::Dispatch, primary: true },
    StageInfo { name: b"node", stage: Stage::Node, primary: true },
    StageInfo { name: b"fragment", stage: Stage::Fragment, primary: false },
];

#[rustfmt::skip]
const PROFILES: &[ProfileInfo] = &[
    ProfileInfo { name: b"cs_4_0", raw: Profile::DX_Compute_4_0, primary: true },
    ProfileInfo { name: b"cs_4_1", raw: Profile::DX_Compute_4_1, primary: true },
    ProfileInfo { name: b"cs_5_0", raw: Profile::DX_Compute_5_0, primary: true },
    ProfileInfo { name: b"cs_5_1", raw: Profile::DX_Compute_5_1, primary: true },
    ProfileInfo { name: b"cs_6_0", raw: Profile::DX_Compute_6_0, primary: true },
    ProfileInfo { name: b"cs_6_1", raw: Profile::DX_Compute_6_1, primary: true },
    ProfileInfo { name: b"cs_6_2", raw: Profile::DX_Compute_6_2, primary: true },
    ProfileInfo { name: b"cs_6_3", raw: Profile::DX_Compute_6_3, primary: true },
    ProfileInfo { name: b"cs_6_4", raw: Profile::DX_Compute_6_4, primary: true },
    ProfileInfo { name: b"cs_6_5", raw: Profile::DX_Compute_6_5, primary: true },
    ProfileInfo { name: b"cs_6_6", raw: Profile::DX_Compute_6_6, primary: true },
    ProfileInfo { name: b"cs_6_7", raw: Profile::DX_Compute_6_7, primary: true },
    ProfileInfo { name: b"cs_6_8", raw: Profile::DX_Compute_6_8, primary: true },
    ProfileInfo { name: b"cs_6_9", raw: Profile::DX_Compute_6_9, primary: true },
    ProfileInfo { name: b"cs_6_10", raw: Profile::DX_Compute_6_10, primary: true },
    ProfileInfo { name: b"ds_5_0", raw: Profile::DX_Domain_5_0, primary: true },
    ProfileInfo { name: b"ds_5_1", raw: Profile::DX_Domain_5_1, primary: true },
    ProfileInfo { name: b"ds_6_0", raw: Profile::DX_Domain_6_0, primary: true },
    ProfileInfo { name: b"ds_6_1", raw: Profile::DX_Domain_6_1, primary: true },
    ProfileInfo { name: b"ds_6_2", raw: Profile::DX_Domain_6_2, primary: true },
    ProfileInfo { name: b"ds_6_3", raw: Profile::DX_Domain_6_3, primary: true },
    ProfileInfo { name: b"ds_6_4", raw: Profile::DX_Domain_6_4, primary: true },
    ProfileInfo { name: b"ds_6_5", raw: Profile::DX_Domain_6_5, primary: true },
    ProfileInfo { name: b"ds_6_6", raw: Profile::DX_Domain_6_6, primary: true },
    ProfileInfo { name: b"ds_6_7", raw: Profile::DX_Domain_6_7, primary: true },
    ProfileInfo { name: b"ds_6_8", raw: Profile::DX_Domain_6_8, primary: true },
    ProfileInfo { name: b"ds_6_9", raw: Profile::DX_Domain_6_9, primary: true },
    ProfileInfo { name: b"ds_6_10", raw: Profile::DX_Domain_6_10, primary: true },
    ProfileInfo { name: b"gs_4_0", raw: Profile::DX_Geometry_4_0, primary: true },
    ProfileInfo { name: b"gs_4_1", raw: Profile::DX_Geometry_4_1, primary: true },
    ProfileInfo { name: b"gs_5_0", raw: Profile::DX_Geometry_5_0, primary: true },
    ProfileInfo { name: b"gs_5_1", raw: Profile::DX_Geometry_5_1, primary: true },
    ProfileInfo { name: b"gs_6_0", raw: Profile::DX_Geometry_6_0, primary: true },
    ProfileInfo { name: b"gs_6_1", raw: Profile::DX_Geometry_6_1, primary: true },
    ProfileInfo { name: b"gs_6_2", raw: Profile::DX_Geometry_6_2, primary: true },
    ProfileInfo { name: b"gs_6_3", raw: Profile::DX_Geometry_6_3, primary: true },
    ProfileInfo { name: b"gs_6_4", raw: Profile::DX_Geometry_6_4, primary: true },
    ProfileInfo { name: b"gs_6_5", raw: Profile::DX_Geometry_6_5, primary: true },
    ProfileInfo { name: b"gs_6_6", raw: Profile::DX_Geometry_6_6, primary: true },
    ProfileInfo { name: b"gs_6_7", raw: Profile::DX_Geometry_6_7, primary: true },
    ProfileInfo { name: b"gs_6_8", raw: Profile::DX_Geometry_6_8, primary: true },
    ProfileInfo { name: b"gs_6_9", raw: Profile::DX_Geometry_6_9, primary: true },
    ProfileInfo { name: b"gs_6_10", raw: Profile::DX_Geometry_6_10, primary: true },
    ProfileInfo { name: b"hs_5_0", raw: Profile::DX_Hull_5_0, primary: true },
    ProfileInfo { name: b"hs_5_1", raw: Profile::DX_Hull_5_1, primary: true },
    ProfileInfo { name: b"hs_6_0", raw: Profile::DX_Hull_6_0, primary: true },
    ProfileInfo { name: b"hs_6_1", raw: Profile::DX_Hull_6_1, primary: true },
    ProfileInfo { name: b"hs_6_2", raw: Profile::DX_Hull_6_2, primary: true },
    ProfileInfo { name: b"hs_6_3", raw: Profile::DX_Hull_6_3, primary: true },
    ProfileInfo { name: b"hs_6_4", raw: Profile::DX_Hull_6_4, primary: true },
    ProfileInfo { name: b"hs_6_5", raw: Profile::DX_Hull_6_5, primary: true },
    ProfileInfo { name: b"hs_6_6", raw: Profile::DX_Hull_6_6, primary: true },
    ProfileInfo { name: b"hs_6_7", raw: Profile::DX_Hull_6_7, primary: true },
    ProfileInfo { name: b"hs_6_8", raw: Profile::DX_Hull_6_8, primary: true },
    ProfileInfo { name: b"hs_6_9", raw: Profile::DX_Hull_6_9, primary: true },
    ProfileInfo { name: b"hs_6_10", raw: Profile::DX_Hull_6_10, primary: true },
    ProfileInfo { name: b"ps_4_0", raw: Profile::DX_Fragment_4_0, primary: true },
    ProfileInfo { name: b"ps_4_1", raw: Profile::DX_Fragment_4_1, primary: true },
    ProfileInfo { name: b"ps_5_0", raw: Profile::DX_Fragment_5_0, primary: true },
    ProfileInfo { name: b"ps_5_1", raw: Profile::DX_Fragment_5_1, primary: true },
    ProfileInfo { name: b"ps_6_0", raw: Profile::DX_Fragment_6_0, primary: true },
    ProfileInfo { name: b"ps_6_1", raw: Profile::DX_Fragment_6_1, primary: true },
    ProfileInfo { name: b"ps_6_2", raw: Profile::DX_Fragment_6_2, primary: true },
    ProfileInfo { name: b"ps_6_3", raw: Profile::DX_Fragment_6_3, primary: true },
    ProfileInfo { name: b"ps_6_4", raw: Profile::DX_Fragment_6_4, primary: true },
    ProfileInfo { name: b"ps_6_5", raw: Profile::DX_Fragment_6_5, primary: true },
    ProfileInfo { name: b"ps_6_6", raw: Profile::DX_Fragment_6_6, primary: true },
    ProfileInfo { name: b"ps_6_7", raw: Profile::DX_Fragment_6_7, primary: true },
    ProfileInfo { name: b"ps_6_8", raw: Profile::DX_Fragment_6_8, primary: true },
    ProfileInfo { name: b"ps_6_9", raw: Profile::DX_Fragment_6_9, primary: true },
    ProfileInfo { name: b"ps_6_10", raw: Profile::DX_Fragment_6_10, primary: true },
    ProfileInfo { name: b"vs_4_0", raw: Profile::DX_Vertex_4_0, primary: true },
    ProfileInfo { name: b"vs_4_1", raw: Profile::DX_Vertex_4_1, primary: true },
    ProfileInfo { name: b"vs_5_0", raw: Profile::DX_Vertex_5_0, primary: true },
    ProfileInfo { name: b"vs_5_1", raw: Profile::DX_Vertex_5_1, primary: true },
    ProfileInfo { name: b"vs_6_0", raw: Profile::DX_Vertex_6_0, primary: true },
    ProfileInfo { name: b"vs_6_1", raw: Profile::DX_Vertex_6_1, primary: true },
    ProfileInfo { name: b"vs_6_2", raw: Profile::DX_Vertex_6_2, primary: true },
    ProfileInfo { name: b"vs_6_3", raw: Profile::DX_Vertex_6_3, primary: true },
    ProfileInfo { name: b"vs_6_4", raw: Profile::DX_Vertex_6_4, primary: true },
    ProfileInfo { name: b"vs_6_5", raw: Profile::DX_Vertex_6_5, primary: true },
    ProfileInfo { name: b"vs_6_6", raw: Profile::DX_Vertex_6_6, primary: true },
    ProfileInfo { name: b"vs_6_7", raw: Profile::DX_Vertex_6_7, primary: true },
    ProfileInfo { name: b"vs_6_8", raw: Profile::DX_Vertex_6_8, primary: true },
    ProfileInfo { name: b"vs_6_9", raw: Profile::DX_Vertex_6_9, primary: true },
    ProfileInfo { name: b"vs_6_10", raw: Profile::DX_Vertex_6_10, primary: true },
    ProfileInfo { name: b"ms_6_5", raw: Profile::DX_Mesh_6_5, primary: true },
    ProfileInfo { name: b"ms_6_6", raw: Profile::DX_Mesh_6_6, primary: true },
    ProfileInfo { name: b"ms_6_7", raw: Profile::DX_Mesh_6_7, primary: true },
    ProfileInfo { name: b"ms_6_8", raw: Profile::DX_Mesh_6_8, primary: true },
    ProfileInfo { name: b"ms_6_9", raw: Profile::DX_Mesh_6_9, primary: true },
    ProfileInfo { name: b"ms_6_10", raw: Profile::DX_Mesh_6_10, primary: true },
    ProfileInfo { name: b"as_6_5", raw: Profile::DX_Amplification_6_5, primary: true },
    ProfileInfo { name: b"as_6_6", raw: Profile::DX_Amplification_6_6, primary: true },
    ProfileInfo { name: b"as_6_7", raw: Profile::DX_Amplification_6_7, primary: true },
    ProfileInfo { name: b"as_6_8", raw: Profile::DX_Amplification_6_8, primary: true },
    ProfileInfo { name: b"as_6_9", raw: Profile::DX_Amplification_6_9, primary: true },
    ProfileInfo { name: b"as_6_10", raw: Profile::DX_Amplification_6_10, primary: true },
    ProfileInfo { name: b"sm_4_0", raw: Profile::DX_None_4_0, primary: true },
    ProfileInfo { name: b"sm_4_1", raw: Profile::DX_None_4_1, primary: true },
    ProfileInfo { name: b"sm_5_0", raw: Profile::DX_None_5_0, primary: true },
    ProfileInfo { name: b"sm_5_1", raw: Profile::DX_None_5_1, primary: true },
    ProfileInfo { name: b"sm_6_0", raw: Profile::DX_None_6_0, primary: true },
    ProfileInfo { name: b"lib_6_1", raw: Profile::DX_Lib_6_1, primary: true },
    ProfileInfo { name: b"lib_6_2", raw: Profile::DX_Lib_6_2, primary: true },
    ProfileInfo { name: b"lib_6_3", raw: Profile::DX_Lib_6_3, primary: true },
    ProfileInfo { name: b"lib_6_4", raw: Profile::DX_Lib_6_4, primary: true },
    ProfileInfo { name: b"lib_6_5", raw: Profile::DX_Lib_6_5, primary: true },
    ProfileInfo { name: b"lib_6_6", raw: Profile::DX_Lib_6_6, primary: true },
    ProfileInfo { name: b"lib_6_7", raw: Profile::DX_Lib_6_7, primary: true },
    ProfileInfo { name: b"lib_6_8", raw: Profile::DX_Lib_6_8, primary: true },
    ProfileInfo { name: b"lib_6_9", raw: Profile::DX_Lib_6_9, primary: true },
    ProfileInfo { name: b"lib_6_10", raw: Profile::DX_Lib_6_10, primary: true },
    ProfileInfo { name: b"sm_6_1", raw: Profile::DX_None_6_1, primary: false },
    ProfileInfo { name: b"sm_6_2", raw: Profile::DX_None_6_2, primary: false },
    ProfileInfo { name: b"sm_6_3", raw: Profile::DX_None_6_3, primary: false },
    ProfileInfo { name: b"sm_6_4", raw: Profile::DX_None_6_4, primary: false },
    ProfileInfo { name: b"sm_6_5", raw: Profile::DX_None_6_5, primary: false },
    ProfileInfo { name: b"sm_6_6", raw: Profile::DX_None_6_6, primary: false },
    ProfileInfo { name: b"sm_6_7", raw: Profile::DX_None_6_7, primary: false },
    ProfileInfo { name: b"sm_6_8", raw: Profile::DX_None_6_8, primary: false },
    ProfileInfo { name: b"sm_6_9", raw: Profile::DX_None_6_9, primary: false },
    ProfileInfo { name: b"sm_6_10", raw: Profile::DX_None_6_10, primary: false },
    ProfileInfo { name: b"metallib_2_3", raw: Profile::METAL_LIB_2_3, primary: true },
    ProfileInfo { name: b"metallib_2_4", raw: Profile::METAL_LIB_2_4, primary: true },
    ProfileInfo { name: b"spirv_1_0", raw: Profile::SPIRV_LIB_1_0, primary: true },
    ProfileInfo { name: b"spirv_1_1", raw: Profile::SPIRV_LIB_1_1, primary: true },
    ProfileInfo { name: b"spirv_1_2", raw: Profile::SPIRV_LIB_1_2, primary: true },
    ProfileInfo { name: b"spirv_1_3", raw: Profile::SPIRV_LIB_1_3, primary: true },
    ProfileInfo { name: b"spirv_1_4", raw: Profile::SPIRV_LIB_1_4, primary: true },
    ProfileInfo { name: b"spirv_1_5", raw: Profile::SPIRV_LIB_1_5, primary: true },
    ProfileInfo { name: b"spirv_1_6", raw: Profile::SPIRV_LIB_1_6, primary: true },
    ProfileInfo { name: b"glsl_150", raw: Profile::GLSL_None_150, primary: true },
    ProfileInfo { name: b"glsl_330", raw: Profile::GLSL_None_330, primary: true },
    ProfileInfo { name: b"glsl_400", raw: Profile::GLSL_None_400, primary: true },
    ProfileInfo { name: b"glsl_410", raw: Profile::GLSL_None_410, primary: true },
    ProfileInfo { name: b"glsl_420", raw: Profile::GLSL_None_420, primary: true },
    ProfileInfo { name: b"glsl_430", raw: Profile::GLSL_None_430, primary: true },
    ProfileInfo { name: b"glsl_440", raw: Profile::GLSL_None_440, primary: true },
    ProfileInfo { name: b"glsl_450", raw: Profile::GLSL_None_450, primary: true },
    ProfileInfo { name: b"glsl_460", raw: Profile::GLSL_None_460, primary: true },
    ProfileInfo { name: b"glsl_vertex_150", raw: Profile::GLSL_Vertex_150, primary: true },
    ProfileInfo { name: b"glsl_vertex_330", raw: Profile::GLSL_Vertex_330, primary: true },
    ProfileInfo { name: b"glsl_vertex_400", raw: Profile::GLSL_Vertex_400, primary: true },
    ProfileInfo { name: b"glsl_vertex_410", raw: Profile::GLSL_Vertex_410, primary: true },
    ProfileInfo { name: b"glsl_vertex_420", raw: Profile::GLSL_Vertex_420, primary: true },
    ProfileInfo { name: b"glsl_vertex_430", raw: Profile::GLSL_Vertex_430, primary: true },
    ProfileInfo { name: b"glsl_vertex_440", raw: Profile::GLSL_Vertex_440, primary: true },
    ProfileInfo { name: b"glsl_vertex_450", raw: Profile::GLSL_Vertex_450, primary: true },
    ProfileInfo { name: b"glsl_fragment_150", raw: Profile::GLSL_Fragment_150, primary: true },
    ProfileInfo { name: b"glsl_fragment_330", raw: Profile::GLSL_Fragment_330, primary: true },
    ProfileInfo { name: b"glsl_fragment_400", raw: Profile::GLSL_Fragment_400, primary: true },
    ProfileInfo { name: b"glsl_fragment_410", raw: Profile::GLSL_Fragment_410, primary: true },
    ProfileInfo { name: b"glsl_fragment_420", raw: Profile::GLSL_Fragment_420, primary: true },
    ProfileInfo { name: b"glsl_fragment_430", raw: Profile::GLSL_Fragment_430, primary: true },
    ProfileInfo { name: b"glsl_fragment_440", raw: Profile::GLSL_Fragment_440, primary: true },
    ProfileInfo { name: b"glsl_fragment_450", raw: Profile::GLSL_Fragment_450, primary: true },
    ProfileInfo { name: b"glsl_geometry_150", raw: Profile::GLSL_Geometry_150, primary: true },
    ProfileInfo { name: b"glsl_geometry_330", raw: Profile::GLSL_Geometry_330, primary: true },
    ProfileInfo { name: b"glsl_geometry_400", raw: Profile::GLSL_Geometry_400, primary: true },
    ProfileInfo { name: b"glsl_geometry_410", raw: Profile::GLSL_Geometry_410, primary: true },
    ProfileInfo { name: b"glsl_geometry_420", raw: Profile::GLSL_Geometry_420, primary: true },
    ProfileInfo { name: b"glsl_geometry_430", raw: Profile::GLSL_Geometry_430, primary: true },
    ProfileInfo { name: b"glsl_geometry_440", raw: Profile::GLSL_Geometry_440, primary: true },
    ProfileInfo { name: b"glsl_geometry_450", raw: Profile::GLSL_Geometry_450, primary: true },
    ProfileInfo { name: b"glsl_compute_430", raw: Profile::GLSL_Compute_430, primary: true },
    ProfileInfo { name: b"glsl_compute_440", raw: Profile::GLSL_Compute_440, primary: true },
    ProfileInfo { name: b"glsl_compute_450", raw: Profile::GLSL_Compute_450, primary: true },
    ProfileInfo { name: b"glsl_mesh_450", raw: Profile::GLSL_Mesh_450, primary: true },
    ProfileInfo { name: b"glsl_tess_control_400", raw: Profile::GLSL_TessControl_400, primary: true },
    ProfileInfo { name: b"glsl_tess_control_410", raw: Profile::GLSL_TessControl_410, primary: true },
    ProfileInfo { name: b"glsl_tess_control_420", raw: Profile::GLSL_TessControl_420, primary: true },
    ProfileInfo { name: b"glsl_tess_control_430", raw: Profile::GLSL_TessControl_430, primary: true },
    ProfileInfo { name: b"glsl_tess_control_440", raw: Profile::GLSL_TessControl_440, primary: true },
    ProfileInfo { name: b"glsl_tess_control_450", raw: Profile::GLSL_TessControl_450, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_400", raw: Profile::GLSL_TessEval_400, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_410", raw: Profile::GLSL_TessEval_410, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_420", raw: Profile::GLSL_TessEval_420, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_430", raw: Profile::GLSL_TessEval_430, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_440", raw: Profile::GLSL_TessEval_440, primary: true },
    ProfileInfo { name: b"glsl_tess_eval_450", raw: Profile::GLSL_TessEval_450, primary: true },
    ProfileInfo { name: b"glsl_task_450", raw: Profile::GLSL_Task_450, primary: true },
    ProfileInfo { name: b"glsl_vertex", raw: Profile::GLSL_Vertex, primary: false },
    ProfileInfo { name: b"glsl_fragment", raw: Profile::GLSL_Fragment, primary: false },
    ProfileInfo { name: b"glsl_geometry", raw: Profile::GLSL_Geometry, primary: false },
    ProfileInfo { name: b"glsl_tess_control", raw: Profile::GLSL_TessControl, primary: false },
    ProfileInfo { name: b"glsl_tess_eval", raw: Profile::GLSL_TessEval, primary: false },
    ProfileInfo { name: b"glsl_compute", raw: Profile::GLSL_Compute, primary: false },
    ProfileInfo { name: b"glsl_mesh", raw: Profile::GLSL_Mesh, primary: false },
    ProfileInfo { name: b"glsl_task", raw: Profile::GLSL_Task, primary: false },
];

#[rustfmt::skip]
const VERSIONS: &[VersionInfo] = &[
    VersionInfo { version: ProfileVersion::Unknown, family: ProfileFamily::Unknown, capability: b"Unknown" },
    VersionInfo { version: ProfileVersion::DX_4_0, family: ProfileFamily::DX, capability: b"DX_4_0" },
    VersionInfo { version: ProfileVersion::DX_4_1, family: ProfileFamily::DX, capability: b"DX_4_1" },
    VersionInfo { version: ProfileVersion::DX_5_0, family: ProfileFamily::DX, capability: b"DX_5_0" },
    VersionInfo { version: ProfileVersion::DX_5_1, family: ProfileFamily::DX, capability: b"DX_5_1" },
    VersionInfo { version: ProfileVersion::DX_6_0, family: ProfileFamily::DX, capability: b"DX_6_0" },
    VersionInfo { version: ProfileVersion::DX_6_1, family: ProfileFamily::DX, capability: b"DX_6_1" },
    VersionInfo { version: ProfileVersion::DX_6_2, family: ProfileFamily::DX, capability: b"DX_6_2" },
    VersionInfo { version: ProfileVersion::DX_6_3, family: ProfileFamily::DX, capability: b"DX_6_3" },
    VersionInfo { version: ProfileVersion::DX_6_4, family: ProfileFamily::DX, capability: b"DX_6_4" },
    VersionInfo { version: ProfileVersion::DX_6_5, family: ProfileFamily::DX, capability: b"DX_6_5" },
    VersionInfo { version: ProfileVersion::DX_6_6, family: ProfileFamily::DX, capability: b"DX_6_6" },
    VersionInfo { version: ProfileVersion::DX_6_7, family: ProfileFamily::DX, capability: b"DX_6_7" },
    VersionInfo { version: ProfileVersion::DX_6_8, family: ProfileFamily::DX, capability: b"DX_6_8" },
    VersionInfo { version: ProfileVersion::DX_6_9, family: ProfileFamily::DX, capability: b"DX_6_9" },
    VersionInfo { version: ProfileVersion::DX_6_10, family: ProfileFamily::DX, capability: b"DX_6_10" },
    VersionInfo { version: ProfileVersion::GLSL_150, family: ProfileFamily::GLSL, capability: b"GLSL_150" },
    VersionInfo { version: ProfileVersion::GLSL_330, family: ProfileFamily::GLSL, capability: b"GLSL_330" },
    VersionInfo { version: ProfileVersion::GLSL_400, family: ProfileFamily::GLSL, capability: b"GLSL_400" },
    VersionInfo { version: ProfileVersion::GLSL_410, family: ProfileFamily::GLSL, capability: b"GLSL_410" },
    VersionInfo { version: ProfileVersion::GLSL_420, family: ProfileFamily::GLSL, capability: b"GLSL_420" },
    VersionInfo { version: ProfileVersion::GLSL_430, family: ProfileFamily::GLSL, capability: b"GLSL_430" },
    VersionInfo { version: ProfileVersion::GLSL_440, family: ProfileFamily::GLSL, capability: b"GLSL_440" },
    VersionInfo { version: ProfileVersion::GLSL_450, family: ProfileFamily::GLSL, capability: b"GLSL_450" },
    VersionInfo { version: ProfileVersion::GLSL_460, family: ProfileFamily::GLSL, capability: b"GLSL_460" },
    VersionInfo { version: ProfileVersion::METAL_2_3, family: ProfileFamily::METAL, capability: b"METAL_2_3" },
    VersionInfo { version: ProfileVersion::METAL_2_4, family: ProfileFamily::METAL, capability: b"METAL_2_4" },
    VersionInfo { version: ProfileVersion::SPIRV_1_0, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_0" },
    VersionInfo { version: ProfileVersion::SPIRV_1_1, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_1" },
    VersionInfo { version: ProfileVersion::SPIRV_1_2, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_2" },
    VersionInfo { version: ProfileVersion::SPIRV_1_3, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_3" },
    VersionInfo { version: ProfileVersion::SPIRV_1_4, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_4" },
    VersionInfo { version: ProfileVersion::SPIRV_1_5, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_5" },
    VersionInfo { version: ProfileVersion::SPIRV_1_6, family: ProfileFamily::SPIRV, capability: b"SPIRV_1_6" },
];
