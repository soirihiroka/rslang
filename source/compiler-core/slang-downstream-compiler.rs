// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-downstream-compiler.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_associated_impl::{ArtifactDiagnostics, ArtifactDiagnosticsInterface},
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload, ArtifactStyle},
    artifact_helper::DefaultArtifactHelper,
    artifact_impl::{
        Artifact, ArtifactInterface, ArtifactSlice, ContainedKind, NOT_AVAILABLE, NOT_IMPLEMENTED,
    },
    artifact_representation_impl::OsFileArtifactRepresentationInterface,
    artifact_util::add_associated_diagnostics,
    blob::{SlangBlob, StringBlob},
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangInterface, SlangUnknown,
        SlangUnknownVTable, SlangUuid,
    },
    command_line::CommandLine,
    file_system::SlangFileSystemExt,
    include_system::{FAIL, OK, SlangResult},
    platform::PlatformKind,
    process_util::{ExecuteResult, execute},
    profile::SourceLanguage,
    semantic_version::SemanticVersion,
    shared_library::shared_library_file_name,
    slang_string::NativeString,
    slice_allocator::TerminatedCharSlice,
    type_text_util::compile_target,
};
use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct PassThrough(pub i32);
impl PassThrough {
    pub const NONE: Self = Self(0);
    pub const FXC: Self = Self(1);
    pub const DXC: Self = Self(2);
    pub const GLSLANG: Self = Self(3);
    pub const SPIRV_DIS: Self = Self(4);
    pub const CLANG: Self = Self(5);
    pub const VISUAL_STUDIO: Self = Self(6);
    pub const GCC: Self = Self(7);
    pub const GENERIC_C_CPP: Self = Self(8);
    pub const NVRTC: Self = Self(9);
    pub const LLVM: Self = Self(10);
    pub const SPIRV_OPT: Self = Self(11);
    pub const METAL: Self = Self(12);
    pub const TINT: Self = Self(13);
    pub const SPIRV_LINK: Self = Self(14);
    pub const COUNT_OF: usize = 15;
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DownstreamCompilerDesc {
    pub kind: PassThrough,
    pub version: SemanticVersion,
}
impl DownstreamCompilerDesc {
    pub const fn new(kind: PassThrough, major: i32, minor: i32) -> Self {
        Self {
            kind,
            version: SemanticVersion::new(major, minor, 0),
        }
    }
    pub const fn version_value(self) -> isize {
        self.version.major as isize * 100 + self.version.minor as isize
    }
    pub const fn has_version(self) -> bool {
        self.version.is_set()
    }
    pub fn hash_code(self) -> u64 {
        (self.kind.0 as u64).wrapping_mul(16_777_619) ^ self.version.hash_code()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionedStruct {
    pub identifier: u32,
    pub size: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Define<'a> {
    pub name_with_sig: TerminatedCharSlice<'a>,
    pub value: TerminatedCharSlice<'a>,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CapabilityVersion {
    pub kind: CapabilityKind,
    pub version: SemanticVersion,
}

macro_rules! option_values {
    ($name:ident { $($key:ident = $value:expr),+ $(,)? }) => {
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        pub struct $name(pub u8);
        impl $name {
            $(pub const $key: Self = Self($value);)+
        }
    };
}
option_values!(OptimizationLevel { NONE = 0, DEFAULT = 1, HIGH = 2, MAXIMAL = 3 });
option_values!(DebugInfoType { NONE = 0, MINIMAL = 1, STANDARD = 2, MAXIMAL = 3 });
option_values!(FloatingPointMode { DEFAULT = 0, FAST = 1, PRECISE = 2 });
option_values!(FloatingPointDenormalMode { ANY = 0, PRESERVE = 1, FLUSH_TO_ZERO = 2 });
option_values!(PipelineType { UNKNOWN = 0, COMPUTE = 1, RASTERIZATION = 2, RAY_TRACING = 3 });
option_values!(CapabilityKind { CUDA_SM = 0, SPIRV = 1 });

pub mod product_flag {
    pub const DEBUG: u32 = 1;
    pub const EXECUTION: u32 = 2;
    pub const COMPILE: u32 = 4;
    pub const MISCELLANEOUS: u32 = 8;
    pub const ALL: u32 = 15;
}
pub mod flag {
    pub const ENABLE_EXCEPTION_HANDLING: u32 = 1;
    pub const VERBOSE: u32 = 2;
    pub const ENABLE_SECURITY_CHECKS: u32 = 4;
    pub const ENABLE_FLOAT16: u32 = 8;
    pub const ENABLE_FLOAT8: u32 = 16;
    pub const ENABLE_BFLOAT16: u32 = 32;
    pub const ENABLE_LOGGING: u32 = 64;
    pub const REQUIRES_OPTIX: u32 = 128;
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DownstreamCompileOptions<'a> {
    pub version: VersionedStruct,
    pub optimization_level: OptimizationLevel,
    pub debug_info_type: DebugInfoType,
    pub target_type: i32,
    pub source_language: i32,
    pub floating_point_mode: FloatingPointMode,
    pub pipeline_type: PipelineType,
    pub matrix_layout: u32,
    pub flags: u32,
    pub platform: u8,
    pub module_path: TerminatedCharSlice<'a>,
    pub defines: ArtifactSlice<Define<'a>>,
    pub source_artifacts: ArtifactSlice<*mut ArtifactInterface>,
    pub include_paths: ArtifactSlice<TerminatedCharSlice<'a>>,
    pub library_paths: ArtifactSlice<TerminatedCharSlice<'a>>,
    pub libraries: ArtifactSlice<*mut ArtifactInterface>,
    pub required_capability_versions: ArtifactSlice<CapabilityVersion>,
    pub entry_point_name: TerminatedCharSlice<'a>,
    pub profile_name: TerminatedCharSlice<'a>,
    pub enable_paq: bool,
    pub stage: u32,
    pub metal_language_version: SemanticVersion,
    pub compiler_specific_arguments: ArtifactSlice<TerminatedCharSlice<'a>>,
    pub file_system_ext: *mut SlangFileSystemExt,
    pub source_manager: *mut c_void,
    pub debug_info_format: u32,
    pub denormal_mode_fp16: FloatingPointDenormalMode,
    pub denormal_mode_fp32: FloatingPointDenormalMode,
    pub denormal_mode_fp64: FloatingPointDenormalMode,
}
impl Default for DownstreamCompileOptions<'_> {
    fn default() -> Self {
        fn empty<T>() -> ArtifactSlice<T> {
            ArtifactSlice {
                data: ptr::null(),
                count: 0,
            }
        }
        Self {
            version: Self::VERSION,
            optimization_level: OptimizationLevel::DEFAULT,
            debug_info_type: DebugInfoType::STANDARD,
            target_type: compile_target::HOST_EXECUTABLE,
            source_language: SourceLanguage::CPP as i32,
            floating_point_mode: FloatingPointMode::DEFAULT,
            pipeline_type: PipelineType::UNKNOWN,
            matrix_layout: 0,
            flags: flag::ENABLE_EXCEPTION_HANDLING,
            platform: PlatformKind::Unknown as u8,
            module_path: Default::default(),
            defines: empty(),
            source_artifacts: empty(),
            include_paths: empty(),
            library_paths: empty(),
            libraries: empty(),
            required_capability_versions: empty(),
            entry_point_name: Default::default(),
            profile_name: Default::default(),
            enable_paq: false,
            stage: 0,
            metal_language_version: SemanticVersion::default(),
            compiler_specific_arguments: empty(),
            file_system_ext: ptr::null_mut(),
            source_manager: ptr::null_mut(),
            debug_info_format: 0,
            denormal_mode_fp16: FloatingPointDenormalMode::ANY,
            denormal_mode_fp32: FloatingPointDenormalMode::ANY,
            denormal_mode_fp64: FloatingPointDenormalMode::ANY,
        }
    }
}
impl<'a> DownstreamCompileOptions<'a> {
    pub const VERSION: VersionedStruct = VersionedStruct {
        identifier: 0x34296897,
        size: size_of::<Self>() as u32,
    };
    pub fn is_compatible(version: VersionedStruct) -> bool {
        version.identifier == Self::VERSION.identifier
    }
    /// # Safety
    /// Input must start with a compatible version header and contain valid
    /// fields through the stated size, with all borrows valid for 'a.
    /// The prefix must end at a version boundary, never partway through
    /// a field. New fields cannot reuse padding inside an earlier prefix.
    pub unsafe fn compatible(input: *const Self) -> Self {
        let version = unsafe { input.cast::<VersionedStruct>().read() };
        assert!(Self::is_compatible(version));
        let mut result = Self::default();
        // Only read the provided prefix. New fields keep today's defaults.
        let size = (version.size as usize).min(size_of::<Self>());
        unsafe {
            ptr::copy_nonoverlapping(input.cast::<u8>(), ptr::from_mut(&mut result).cast(), size)
        };
        result.version = Self::VERSION;
        result
    }
}

pub type Compiler = ComPtr<DownstreamCompilerInterface>;
pub type Diagnostics = ComPtr<ArtifactDiagnosticsInterface>;
pub type FileRepresentation = ComPtr<OsFileArtifactRepresentationInterface>;
type This = *mut c_void;
type BinaryAction = unsafe extern "system" fn(This, *const u32, i32) -> i32;
type BlobAction = unsafe extern "system" fn(This, *mut *mut SlangBlob) -> i32;
type ArtifactOut = *mut *mut ArtifactInterface;

#[repr(C)]
pub struct CompilerVTable {
    pub castable: SlangCastableVTable,
    pub get_desc: unsafe extern "system" fn(This) -> *const DownstreamCompilerDesc,
    pub compile: for<'a> unsafe extern "system" fn(
        This,
        *const DownstreamCompileOptions<'a>,
        ArtifactOut,
    ) -> i32,
    pub can_convert:
        unsafe extern "system" fn(This, *const ArtifactDesc, *const ArtifactDesc) -> bool,
    pub convert: unsafe extern "system" fn(
        This,
        *mut ArtifactInterface,
        *const ArtifactDesc,
        ArtifactOut,
    ) -> i32,
    pub get_version_string: BlobAction,
    pub validate: BinaryAction,
    pub disassemble: BinaryAction,
    pub disassemble_with_result:
        unsafe extern "system" fn(This, *const u32, i32, *mut NativeString) -> i32,
    pub is_file_based: unsafe extern "system" fn(This) -> bool,
    pub link:
        unsafe extern "system" fn(This, *const *const u32, *const u32, u32, ArtifactOut) -> i32,
}
#[repr(C)]
pub struct DownstreamCompilerInterface {
    pub vtable: *const CompilerVTable,
}
unsafe impl SlangInterface for DownstreamCompilerInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x167b8ba7,
        0xbd41,
        0x469a,
        [0x92, 0x28, 0xb8, 0x53, 0xc8, 0xea, 0x56, 0x6d],
    );
}
#[repr(C)]
pub struct PathProviderVTable {
    pub get_path: BlobAction,
}
/// This borrowed facet has no IUnknown prefix and cannot be retained.
#[repr(C)]
pub struct DownstreamCompilerPathProvider {
    pub vtable: *const PathProviderVTable,
}
impl DownstreamCompilerPathProvider {
    pub const UUID: SlangUuid = SlangUuid::new(
        0x50b7be35,
        0x1157,
        0x4f8c,
        [0xa6, 0x68, 0x10, 0x6f, 0xfd, 0xd5, 0x65, 0xc5],
    );
}
impl ComPtr<DownstreamCompilerInterface> {
    pub fn desc(&self) -> DownstreamCompilerDesc {
        let p = self.get();
        assert!(!p.is_null());
        unsafe { *((*(*p).vtable).get_desc)(p.cast()) }
    }
    pub fn is_file_based(&self) -> bool {
        let p = self.get();
        assert!(!p.is_null());
        unsafe { ((*(*p).vtable).is_file_based)(p.cast()) }
    }
    pub fn path(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let p = self.get();
        assert!(!p.is_null());
        let provider = unsafe {
            ((*(*p).vtable).castable.cast_as)(p.cast(), &DownstreamCompilerPathProvider::UUID)
        }
        .cast::<DownstreamCompilerPathProvider>();
        if provider.is_null() {
            return Err(NOT_AVAILABLE);
        }
        let mut blob = ComPtr::default();
        let status = unsafe { ((*(*provider).vtable).get_path)(provider.cast(), blob.write_ref()) };
        if status < 0 { Err(status) } else { Ok(blob) }
    }
    /// # Safety
    /// All input pointers must be valid according to the options version
    /// and remain live until the compiler returns.
    pub unsafe fn compile(
        &self,
        options: &DownstreamCompileOptions<'_>,
    ) -> (SlangResult, Artifact) {
        let p = self.get();
        assert!(!p.is_null());
        let mut result = Artifact::default();
        let status = unsafe { ((*(*p).vtable).compile)(p.cast(), options, result.write_ref()) };
        (status, result)
    }
}

/// Virtual methods of DownstreamCompilerBase. The default return values
/// and which outputs are written are part of the pinned interface contract.
pub trait DownstreamCompiler: 'static {
    fn is_file_based(&self) -> bool;
    /// # Safety
    /// Inputs and outputs must satisfy IDownstreamCompiler::compile, including
    /// the versioned prefix and all transitive borrows.
    unsafe fn compile(
        &self,
        input: *const DownstreamCompileOptions<'_>,
        out: ArtifactOut,
    ) -> SlangResult;
    fn path(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        Err(NOT_AVAILABLE)
    }
    fn can_convert(&self, _from: &ArtifactDesc, _to: &ArtifactDesc) -> bool {
        false
    }
    /// # Safety
    /// The source is a live artifact and out can receive an owned artifact.
    unsafe fn convert(
        &self,
        _from: *mut ArtifactInterface,
        _to: &ArtifactDesc,
        _out: ArtifactOut,
    ) -> SlangResult {
        NOT_AVAILABLE
    }
    fn version_string(&self) -> Result<ComPtr<SlangBlob>, SlangResult> {
        Err(FAIL)
    }
    /// # Safety
    /// The binary and size must satisfy the compiler's validate contract.
    unsafe fn validate(&self, _data: *const u32, _size: i32) -> SlangResult {
        NOT_AVAILABLE
    }
    /// # Safety
    /// The input points to the binary with the supplied size.
    unsafe fn disassemble(&self, _data: *const u32, _size: i32) -> SlangResult {
        FAIL
    }
    /// # Safety
    /// The input points to the binary and the output is a live Slang String.
    unsafe fn disassemble_with_result(
        &self,
        _data: *const u32,
        _size: i32,
        _out: *mut NativeString,
    ) -> SlangResult {
        FAIL
    }
    /// # Safety
    /// Both arrays must contain count elements, each module must be live,
    /// and out must be writable if the implementation produces a result.
    unsafe fn link(
        &self,
        _modules: *const *const u32,
        _sizes: *const u32,
        _count: u32,
        _out: ArtifactOut,
    ) -> i32 {
        0
    }
}

#[repr(C)]
pub struct DownstreamCompilerBase {
    interface: DownstreamCompilerInterface,
    path_provider: DownstreamCompilerPathProvider,
    refs: AtomicU32,
    desc: DownstreamCompilerDesc,
    backend: Box<dyn DownstreamCompiler>,
}
impl DownstreamCompilerBase {
    const TABLE: CompilerVTable = CompilerVTable {
        castable: SlangCastableVTable {
            unknown: SlangUnknownVTable {
                query_interface: Self::query,
                add_ref: Self::retain,
                release: Self::release,
            },
            cast_as: Self::cast,
        },
        get_desc: Self::desc,
        compile: Self::compile,
        can_convert: Self::can_convert,
        convert: Self::convert,
        get_version_string: Self::version_string,
        validate: Self::validate,
        disassemble: Self::disassemble,
        disassemble_with_result: Self::disassemble_with_result,
        is_file_based: Self::is_file_based,
        link: Self::link,
    };
    const PATH_TABLE: PathProviderVTable = PathProviderVTable {
        get_path: Self::path,
    };
    pub fn create(desc: DownstreamCompilerDesc, backend: impl DownstreamCompiler) -> Compiler {
        let object = Box::new(Self {
            interface: DownstreamCompilerInterface {
                vtable: &Self::TABLE,
            },
            path_provider: DownstreamCompilerPathProvider {
                vtable: &Self::PATH_TABLE,
            },
            refs: AtomicU32::new(1),
            desc,
            backend: Box::new(backend),
        });
        unsafe { Compiler::from_owned(Box::into_raw(object).cast()) }
    }
    /// # Safety
    /// The symbol must point into a library held open during the lookup.
    pub unsafe fn path_from_symbol(
        symbol: *const c_void,
    ) -> Result<ComPtr<SlangBlob>, SlangResult> {
        let bytes = unsafe { shared_library_file_name(symbol) };
        if bytes.is_empty() {
            Err(NOT_AVAILABLE)
        } else {
            Ok(StringBlob::create(&bytes))
        }
    }
    fn has_interface(id: SlangUuid) -> bool {
        matches!(
            id,
            SlangUnknown::UUID | SlangCastable::UUID | DownstreamCompilerInterface::UUID
        )
    }
    unsafe extern "system" fn query(this: This, id: *const SlangUuid, out: *mut This) -> i32 {
        if !Self::has_interface(unsafe { *id }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::retain(this);
            out.write(this);
        }
        OK
    }
    unsafe extern "system" fn cast(this: This, id: *const SlangUuid) -> This {
        let id = unsafe { *id };
        if Self::has_interface(id) {
            this
        } else if id == DownstreamCompilerPathProvider::UUID {
            this.wrapping_byte_add(std::mem::offset_of!(Self, path_provider))
        } else {
            ptr::null_mut()
        }
    }
    unsafe extern "system" fn retain(this: This) -> u32 {
        unsafe { (*this.cast::<Self>()).refs.fetch_add(1, Ordering::SeqCst) + 1 }
    }
    unsafe extern "system" fn release(this: This) -> u32 {
        let count = unsafe { (*this.cast::<Self>()).refs.fetch_sub(1, Ordering::SeqCst) - 1 };
        if count == 0 {
            unsafe { drop(Box::from_raw(this.cast::<Self>())) };
        }
        count
    }
    unsafe fn backend<'a>(this: This) -> &'a dyn DownstreamCompiler {
        unsafe { &*(*this.cast::<Self>()).backend }
    }
    unsafe extern "system" fn path(provider: This, out: *mut *mut SlangBlob) -> i32 {
        let this = unsafe { provider.byte_sub(std::mem::offset_of!(Self, path_provider)) };
        match unsafe { Self::backend(this) }.path() {
            Ok(mut blob) => {
                unsafe { out.write(blob.detach()) };
                OK
            }
            Err(status) => status,
        }
    }
    unsafe extern "system" fn desc(this: This) -> *const DownstreamCompilerDesc {
        unsafe { ptr::addr_of!((*this.cast::<Self>()).desc) }
    }
    unsafe extern "system" fn compile(
        this: This,
        input: *const DownstreamCompileOptions<'_>,
        out: ArtifactOut,
    ) -> i32 {
        unsafe { Self::backend(this).compile(input, out) }
    }
    unsafe extern "system" fn can_convert(
        this: This,
        from: *const ArtifactDesc,
        to: *const ArtifactDesc,
    ) -> bool {
        unsafe { Self::backend(this).can_convert(&*from, &*to) }
    }
    unsafe extern "system" fn convert(
        this: This,
        from: *mut ArtifactInterface,
        to: *const ArtifactDesc,
        out: ArtifactOut,
    ) -> i32 {
        unsafe { Self::backend(this).convert(from, &*to, out) }
    }
    unsafe extern "system" fn version_string(this: This, out: *mut *mut SlangBlob) -> i32 {
        match unsafe { Self::backend(this) }.version_string() {
            Ok(mut blob) => {
                unsafe { out.write(blob.detach()) };
                OK
            }
            Err(status) => {
                unsafe { out.write(ptr::null_mut()) };
                status
            }
        }
    }
    unsafe extern "system" fn validate(this: This, p: *const u32, n: i32) -> i32 {
        unsafe { Self::backend(this).validate(p, n) }
    }
    unsafe extern "system" fn disassemble(this: This, p: *const u32, n: i32) -> i32 {
        unsafe { Self::backend(this).disassemble(p, n) }
    }
    unsafe extern "system" fn disassemble_with_result(
        this: This,
        p: *const u32,
        n: i32,
        out: *mut NativeString,
    ) -> i32 {
        unsafe { Self::backend(this).disassemble_with_result(p, n, out) }
    }
    unsafe extern "system" fn is_file_based(this: This) -> bool {
        unsafe { Self::backend(this) }.is_file_based()
    }
    unsafe extern "system" fn link(
        this: This,
        modules: *const *const u32,
        sizes: *const u32,
        count: u32,
        out: ArtifactOut,
    ) -> i32 {
        unsafe { Self::backend(this).link(modules, sizes, count, out) }
    }
}

/// Product lists preserve inactive owners like Slang List<ComPtr<IArtifact>>.
/// Clearing the visible entries does not immediately delete owned files.
#[derive(Default)]
pub struct CompileProducts {
    slots: Vec<Artifact>,
    count: usize,
}
impl CompileProducts {
    pub fn clear(&mut self) {
        self.count = 0;
    }
    pub fn push(&mut self, artifact: Artifact) {
        if self.count == self.slots.len() {
            self.slots.push(artifact);
        } else {
            self.slots[self.count] = artifact;
        }
        self.count += 1;
    }
    fn remove_at(&mut self, i: usize) {
        // List::removeAt moves ComPtr values by swapping.
        self.slots[i..self.count].rotate_left(1);
        self.count -= 1;
    }
}
impl std::ops::Deref for CompileProducts {
    type Target = [Artifact];
    fn deref(&self) -> &Self::Target {
        &self.slots[..self.count]
    }
}

/// Hooks provided by a particular command-line compiler.
pub trait CommandLineTool: 'static {
    /// # Safety
    /// All options slices, their elements and any referenced interfaces
    /// must be valid throughout the call.
    unsafe fn calc_args(
        &self,
        options: &DownstreamCompileOptions<'_>,
        line: &mut CommandLine,
    ) -> SlangResult;
    /// # Safety
    /// The same borrow requirements apply as for calc_args.
    unsafe fn calc_compile_products(
        &self,
        options: &DownstreamCompileOptions<'_>,
        flags: u32,
        lock: &FileRepresentation,
        products: &mut CompileProducts,
    ) -> SlangResult;
    fn parse_output(&self, execution: &ExecuteResult, diagnostics: &mut Diagnostics)
    -> SlangResult;
}

// A foreign product's final Release can observe diagnostics or the out
// pointer. Publish both before releasing any job-local owners, including
// products returned by an unsuccessful calcCompileProducts.
#[derive(Default)]
struct JobArtifacts {
    predicted: CompileProducts,
    product: Option<Artifact>,
    lock: FileRepresentation,
    artifacts: CompileProducts,
}

pub struct CommandLineDownstreamCompiler<T> {
    pub line: CommandLine,
    pub tool: T,
}
impl<T: CommandLineTool> DownstreamCompiler for CommandLineDownstreamCompiler<T> {
    fn is_file_based(&self) -> bool {
        true
    }
    unsafe fn compile(&self, input: *const DownstreamCompileOptions<'_>, out: ArtifactOut) -> i32 {
        let version = unsafe { input.cast::<VersionedStruct>().read() };
        let compatible = DownstreamCompileOptions::is_compatible(version);
        let options = compatible.then(|| unsafe { DownstreamCompileOptions::compatible(input) });
        let target = match &options {
            Some(o) => o.target_type,
            // An incompatible version still returns a target artifact and empty
            // diagnostics. Only access the target when it lies in the given prefix.
            None if version.size as usize
                >= std::mem::offset_of!(DownstreamCompileOptions<'_>, target_type)
                    + size_of::<i32>() =>
            unsafe { ptr::addr_of!((*input).target_type).read() },
            None => compile_target::HOST_EXECUTABLE,
        };
        let mut result = Artifact::new(ArtifactDesc::for_compile_target(target));
        let mut diagnostics = ArtifactDiagnostics::default().into_interface();
        add_associated_diagnostics(&result, &diagnostics.query::<SlangCastable>().unwrap());
        let mut job = JobArtifacts::default();
        let status = if let Some(options) = options {
            match unsafe { self.execute_job(options, &result, &mut diagnostics, &mut job) } {
                Ok(()) => OK,
                Err(status) => {
                    let p = diagnostics.get();
                    unsafe { ((*(*p).vtable).set_result)(p.cast(), status) };
                    status
                }
            }
        } else {
            NOT_IMPLEMENTED
        };
        unsafe { out.write(result.detach()) };
        drop(job);
        status
    }
}
fn check(status: SlangResult) -> Result<(), SlangResult> {
    if status < 0 { Err(status) } else { Ok(()) }
}
// findRepresentation lends the file for the lifetime of the unchanged
// artifact. In particular, probing for a lock must not retain the lock.
unsafe fn file_representation(
    p: *mut ArtifactInterface,
) -> *mut OsFileArtifactRepresentationInterface {
    unsafe {
        ((*(*p).vtable).find_representation)(
            p.cast(),
            ContainedKind::Representation,
            &OsFileArtifactRepresentationInterface::UUID,
        )
        .cast()
    }
}
pub(crate) fn add_file(artifact: &Artifact, file: &FileRepresentation) {
    let p = artifact.get();
    unsafe { ((*(*p).vtable).add_representation)(p.cast(), file.get().cast()) };
}
impl<T: CommandLineTool> CommandLineDownstreamCompiler<T> {
    pub fn create(desc: DownstreamCompilerDesc, line: CommandLine, tool: T) -> Compiler {
        DownstreamCompilerBase::create(desc, Self { line, tool })
    }
    unsafe fn execute_job(
        &self,
        input: DownstreamCompileOptions<'_>,
        result: &Artifact,
        diagnostics: &mut Diagnostics,
        job: &mut JobArtifacts,
    ) -> Result<(), SlangResult> {
        let mut line = self.line.clone();
        let artifacts = &mut job.artifacts;
        let path;
        let mut options = input;
        if options.module_path.bytes().is_empty() {
            job.lock = DefaultArtifactHelper::create_lock_file(b"slang-generated")?;
            let artifact = Artifact::new(ArtifactDesc::with_style(
                ArtifactKind::Base,
                ArtifactPayload::Lock,
                ArtifactStyle::None,
            ));
            add_file(&artifact, &job.lock);
            artifacts.push(artifact);
            path = job
                .lock
                .path()
                .expect("lock file path")
                .to_bytes_with_nul()
                .to_owned();
            options.module_path = TerminatedCharSlice::new(&path);
        }
        check(unsafe { self.tool.calc_args(&options, &mut line) })?;
        check(unsafe {
            self.tool.calc_compile_products(
                &options,
                product_flag::ALL,
                &job.lock,
                &mut job.predicted,
            )
        })?;
        for artifact in job.predicted.iter() {
            if artifact.desc() == result.desc() {
                debug_assert!(
                    job.product.is_none(),
                    "ambiguous downstream compiler product"
                );
                job.product = Some(artifact.clone());
            }
            artifacts.push(artifact.clone());
        }
        job.predicted = CompileProducts::default();
        if job.product.is_none() {
            return Err(FAIL);
        }
        let mut execution = ExecuteResult::default();
        check(execute(&line, &mut execution))?;

        // The predicted outputs can include optional files. Do not let an
        // absent output's owner remove a subsequently created file on release.
        let mut i = 0;
        while i < artifacts.len() {
            let artifact = &artifacts[i];
            let p = artifact.get();
            if unsafe { ((*(*p).vtable).exists)(p.cast()) } {
                i += 1;
                continue;
            }
            let file = unsafe { file_representation(p) };
            if !file.is_null() {
                unsafe { ((*(*file).vtable).disown)(file.cast()) };
            }
            if job.product.as_ref().is_some_and(|a| a.get() == p) {
                job.product = None;
            }
            artifacts.remove_at(i);
        }
        check(self.tool.parse_output(&execution, diagnostics))?;

        // Keep temporary inputs alive for as long as the result, including
        // their locks, so subsequent conversions can still open those files.
        let sources = options.source_artifacts;
        if sources.count > 0 {
            let sources =
                unsafe { std::slice::from_raw_parts(sources.data, sources.count as usize) };
            for &p in sources {
                let file = unsafe { file_representation(p) };
                if !file.is_null()
                    && !unsafe { ((*(*file).vtable).get_lock_file)(file.cast()) }.is_null()
                {
                    let source = unsafe { Artifact::from_borrowed(p) };
                    artifacts.push(source);
                }
            }
        }
        if let Some(product) = &job.product {
            let file = unsafe { file_representation(product.get()) };
            if !file.is_null() {
                let p = result.get();
                unsafe { ((*(*p).vtable).add_representation)(p.cast(), file.cast()) };
            }
        }
        if !artifacts.is_empty() {
            let container = Artifact::new(ArtifactDesc::new(
                ArtifactKind::Container,
                ArtifactPayload::Unknown,
            ));
            let children = crate::slice_allocator::SliceUtil::as_com_slice(artifacts);
            let c = container.get();
            let p = result.get();
            unsafe {
                ((*(*c).vtable).set_children)(c.cast(), children.as_ptr(), children.len() as isize);
                ((*(*p).vtable).add_associated)(p.cast(), c);
            }
        }
        Ok(())
    }
}
