// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-type-system-shared.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u32)]
pub enum BarrierMemoryTypeFlag {
    UavMemory = 0x01,
    GroupSharedMemory = 0x02,
    NodeInputMemory = 0x04,
    NodeOutputMemory = 0x08,
    AllMemory = 0x0f,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u32)]
pub enum BarrierSemanticFlag {
    Reorder = 0x00,
    GroupSync = 0x01,
    GroupScope = 0x02,
    DeviceScope = 0x04,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(i32)]
pub enum BaseType {
    Void = 0,
    Bool = 1,
    Int8 = 2,
    Int16 = 3,
    Int = 4,
    Int64 = 5,
    UInt8 = 6,
    UInt16 = 7,
    UInt = 8,
    UInt64 = 9,
    Half = 10,
    Float = 11,
    Double = 12,
    Char = 13,
    IntPtr = 14,
    UIntPtr = 15,
    CountOfPrimitives = 16,
    CountOf = 17,
}

impl BaseType {
    pub const PRIMITIVES: [Self; Self::CountOfPrimitives as usize] = [
        Self::Void,
        Self::Bool,
        Self::Int8,
        Self::Int16,
        Self::Int,
        Self::Int64,
        Self::UInt8,
        Self::UInt16,
        Self::UInt,
        Self::UInt64,
        Self::Half,
        Self::Float,
        Self::Double,
        Self::Char,
        Self::IntPtr,
        Self::UIntPtr,
    ];
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum SamplerStateFlavor {
    SamplerState = 0,
    SamplerComparisonState = 1,
}

pub const RESOURCE_ACCESS_READ_ONLY: i32 = 0;
pub const RESOURCE_ACCESS_READ_WRITE: i32 = 1;
pub const RESOURCE_ACCESS_WRITE_ONLY: i32 = 2;
pub const RESOURCE_ACCESS_RASTERIZER_ORDERED: i32 = 3;
pub const RESOURCE_ACCESS_FEEDBACK: i32 = 4;

pub const SHAPE_INDEX_1D: i32 = 0;
pub const SHAPE_INDEX_2D: i32 = 1;
pub const SHAPE_INDEX_3D: i32 = 2;
pub const SHAPE_INDEX_CUBE: i32 = 3;
pub const SHAPE_INDEX_BUFFER: i32 = 4;

pub const TEXTURE_SHAPE_PARAMETER_INDEX: i32 = 1;
pub const TEXTURE_IS_ARRAY_PARAMETER_INDEX: i32 = 2;
pub const TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX: i32 = 3;
pub const TEXTURE_SAMPLE_COUNT_PARAMETER_INDEX: i32 = 4;
pub const TEXTURE_ACCESS_PARAMETER_INDEX: i32 = 5;
pub const TEXTURE_IS_SHADOW_PARAMETER_INDEX: i32 = 6;
pub const TEXTURE_IS_COMBINED_PARAMETER_INDEX: i32 = 7;
pub const TEXTURE_FORMAT_PARAMETER_INDEX: i32 = 8;

// The explicit discriminants are shared with .meta.slang and IR.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u64)]
pub enum AddressSpace {
    Generic = 0x7fff_ffff,
    ThreadLocal = 1,
    Global = 2,
    GroupShared = 3,
    Uniform = 4,
    MetalObjectData = 5,
    Input = 6,
    BuiltinInput = 7,
    Output = 8,
    BuiltinOutput = 9,
    TaskPayloadWorkgroup = 10,
    Function = 11,
    StorageBuffer = 12,
    PushConstant = 13,
    RayPayloadKHR = 14,
    IncomingRayPayload = 15,
    CallableDataKHR = 16,
    IncomingCallableData = 17,
    HitObjectAttribute = 18,
    HitAttribute = 19,
    ShaderRecordBuffer = 20,
    UniformConstant = 21,
    Image = 22,
    SpecializationConstant = 23,
    NodePayloadAMDX = 24,
    LaunchParameter = 25,
    UserPointer = 0x1_0000_0001,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(i32)]
pub enum MemoryScope {
    CrossDevice = 0,
    Device = 1,
    Workgroup = 2,
    Subgroup = 3,
    Invocation = 4,
    QueueFamily = 5,
    ShaderCall = 6,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u64)]
pub enum AccessQualifier {
    ReadWrite = 0,
    /// This pointer cannot write the data. Writes through other pointers remain legal.
    Read = 1,
    /// The data must remain immutable through every pointer during execution.
    Immutable = 2,
    /// The IR can mark a parameter write-only. The core Ptr and Ref enums cannot name this value.
    WriteOnly = 3,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(i32)]
pub enum AnnotationKind {
    Unknown = 0,
    ForwardDerivative = 1,
    FwdDiffForwardDerivativeWitnessTable = 2,
    FwdDiffBackwardDerivativeWitnessTable = 3,
    BackwardDerivativeApply = 4,
    BackwardDerivativeContextRemat = 5,
    BackwardDerivativeMinimalContext = 6,
    BackwardDerivativeContext = 7,
    BackwardDerivativePropagate = 9,
    DifferentialPairType = 10,
    DifferentialType = 11,
    DifferentialPtrType = 12,
    DifferentialPtrPairType = 13,
    DifferentialZero = 14,
    DifferentialAdd = 15,
    // The IR linker skips these annotations for programs that do not use automatic differentiation.
    CountOf = 16,
}
