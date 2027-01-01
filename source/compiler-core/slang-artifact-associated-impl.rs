// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-associated-impl.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_diagnostic_util::{maybe_add_note, severity_text},
    artifact_impl::{ArtifactSlice, MemberResult, returned_value},
    blob::{INVALID_ARG, SlangBlob, StringBlob},
    castable::{
        ComPtr, NO_INTERFACE, SlangCastable, SlangCastableVTable, SlangClonable,
        SlangClonableVTable, SlangInterface, SlangUnknown, SlangUnknownVTable, SlangUuid,
    },
    include_system::{NOT_FOUND, OK, SlangResult},
    ir::ParameterCategory,
    slang_string::{NativeString, SlangString, StringBuilder},
    slice_allocator::{SliceAllocator, TerminatedCharSlice},
};
use std::{
    cell::RefCell,
    ffi::{c_char, c_void},
    mem::offset_of,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};

macro_rules! abi_values {
    ($name:ident : $repr:ty { $($variant:ident = $n:expr),+ $(,)? }) => {
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
        pub struct $name(pub $repr);

        #[allow(non_upper_case_globals)]
        impl $name {
            $(pub const $variant: Self = Self($n);)+
        }
    };
}
abi_values!(Severity: u8 {
    Unknown = 0,
    Info = 1,
    Warning = 2,
    Error = 3,
    CountOf = 4,
});
abi_values!(Stage: u8 {
    Compile = 0,
    Link = 1,
});
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Location {
    pub line: isize,
    pub column: isize,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct ArtifactDiagnostic<'a> {
    pub severity: Severity,
    pub stage: Stage,
    pub text: TerminatedCharSlice<'a>,
    pub code: TerminatedCharSlice<'a>,
    pub file_path: TerminatedCharSlice<'a>,
    pub location: Location,
}
impl PartialEq for ArtifactDiagnostic<'_> {
    fn eq(&self, rhs: &Self) -> bool {
        // Upstream intentionally leaves the file path out of diagnostic equality.
        self.severity == rhs.severity
            && self.stage == rhs.stage
            && self.text == rhs.text
            && self.code == rhs.code
            && self.location == rhs.location
    }
}
impl Eq for ArtifactDiagnostic<'_> {}
pub trait DiagnosticStore {
    fn count(&self) -> usize;
    fn add(&mut self, diagnostic: ArtifactDiagnostic<'_>);
}

#[derive(Default)]
pub struct ArtifactDiagnostics {
    pub result: SlangResult,
    raw: StringBuilder,
    // Only the allocator owns the bytes. The private lifetime is erased for
    // storage and shortened to the borrow of this object on every safe read.
    entries: Vec<ArtifactDiagnostic<'static>>,
    allocator: SliceAllocator,
}
impl DiagnosticStore for ArtifactDiagnostics {
    fn count(&self) -> usize {
        self.entries.len()
    }
    fn add(&mut self, d: ArtifactDiagnostic<'_>) {
        let owned = ArtifactDiagnostic {
            text: self.allocator.allocate(d.text.bytes()),
            code: self.allocator.allocate(d.code.bytes()),
            file_path: self.allocator.allocate(d.file_path.bytes()),
            ..d
        };
        // The arena allocations remain at stable addresses until reset or drop.
        self.entries.push(unsafe {
            std::mem::transmute::<ArtifactDiagnostic<'_>, ArtifactDiagnostic<'static>>(owned)
        });
    }
}
impl Clone for ArtifactDiagnostics {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        copy.result = self.result;
        copy.set_raw(self.raw.bytes());
        for d in self.entries() {
            copy.add(*d);
        }
        copy
    }
}
impl ArtifactDiagnostics {
    pub fn entries(&self) -> &[ArtifactDiagnostic<'_>] {
        &self.entries
    }
    pub fn remove_at(&mut self, index: usize) {
        self.entries.remove(index);
    }
    pub fn reset(&mut self) {
        self.entries.clear();
        self.raw.clear();
        self.result = OK;
        self.allocator.deallocate_all();
    }
    pub fn set_raw(&mut self, bytes: &[u8]) {
        self.raw.clear();
        self.raw.append(bytes);
    }
    pub fn append_raw(&mut self, bytes: &[u8]) {
        if !self.raw.bytes().is_empty() && !self.raw.bytes().ends_with(b"\n") {
            self.raw.append_char(b'\n');
        }
        self.raw.append(bytes);
    }
    pub fn raw(&self) -> TerminatedCharSlice<'_> {
        TerminatedCharSlice::new(self.raw.terminated())
    }
    pub fn count_at_least_severity(&self, s: Severity) -> usize {
        self.entries.iter().filter(|d| d.severity >= s).count()
    }
    pub fn count_by_severity(&self, s: Severity) -> usize {
        self.entries.iter().filter(|d| d.severity == s).count()
    }
    pub fn has_of_at_least_severity(&self, s: Severity) -> bool {
        self.entries.iter().any(|d| d.severity >= s)
    }
    pub fn count_by_stage(&self, stage: Stage) -> (isize, [isize; 4]) {
        let mut counts = [0; 4];
        let mut count = 0;
        for d in &self.entries {
            if d.stage == stage {
                count += 1;
                if let Some(n) = counts.get_mut(d.severity.0 as usize) {
                    *n += 1;
                }
            }
        }
        (count, counts)
    }
    pub fn remove_by_severity(&mut self, s: Severity) {
        self.entries.retain(|d| d.severity != s);
    }
    pub fn require_error_diagnostic(&mut self) {
        if !self.has_of_at_least_severity(Severity::Error) {
            let raw = self.raw.terminated().to_vec();
            self.add(ArtifactDiagnostic {
                severity: Severity::Error,
                text: TerminatedCharSlice::new(&raw),
                ..Default::default()
            });
        }
    }
    pub fn summary(&self, simplified: bool) -> ComPtr<SlangBlob> {
        let mut bytes = Vec::new();
        for (stage, label) in [
            (Stage::Compile, b"Compile: ".as_slice()),
            (Stage::Link, b"Link: "),
        ] {
            let (total, counts) = self.count_by_stage(stage);
            if total == 0 {
                continue;
            }
            bytes.extend_from_slice(label);
            for (i, count) in counts.into_iter().enumerate() {
                if count == 0 {
                    continue;
                }
                bytes.extend_from_slice(severity_text(Severity(i as u8)));
                if !simplified {
                    bytes.extend_from_slice(format!("({count})").as_bytes());
                }
                bytes.push(b' ');
            }
            bytes.push(b'\n');
        }
        StringBlob::create(&bytes)
    }
    pub fn into_interface(self) -> ComPtr<ArtifactDiagnosticsInterface> {
        unsafe { ComPtr::from_owned(DiagnosticsObject::allocate(self, 1).cast()) }
    }
}

macro_rules! interface {
    ($name:ident,$vt:ident,$a:expr,$b:expr,$c:expr,$d:expr) => {
        #[repr(C)]
        pub struct $name {
            pub vtable: *const $vt,
        }
        unsafe impl SlangInterface for $name {
            const UUID: SlangUuid = SlangUuid::new($a, $b, $c, $d);
        }
    };
}
interface!(
    ArtifactDiagnosticsInterface,
    DiagnosticsVTable,
    0x91f9b857,
    0xcd6b,
    0x45ca,
    [0x8e, 0x3, 0x8f, 0xa3, 0x3c, 0x5c, 0xf0, 0x1a]
);

type This = *mut c_void;
type SliceInput = unsafe extern "system" fn(This, *const ArtifactSlice<u8>);
type Summary = unsafe extern "system" fn(This, *mut *mut SlangBlob);

#[repr(C)]
pub struct DiagnosticsVTable {
    pub clonable: SlangClonableVTable,
    pub get_at: unsafe extern "system" fn(This, isize) -> *const ArtifactDiagnostic<'static>,
    pub get_count: unsafe extern "system" fn(This) -> isize,
    pub add: for<'a> unsafe extern "system" fn(This, *const ArtifactDiagnostic<'a>),
    pub remove_at: unsafe extern "system" fn(This, isize),
    pub get_raw: MemberResult<TerminatedCharSlice<'static>>,
    pub set_raw: SliceInput,
    pub append_raw: SliceInput,
    pub get_result: unsafe extern "system" fn(This) -> SlangResult,
    pub set_result: unsafe extern "system" fn(This, SlangResult),
    pub reset: unsafe extern "system" fn(This),
    pub get_count_at_least_severity: unsafe extern "system" fn(This, Severity) -> isize,
    pub get_count_by_severity: unsafe extern "system" fn(This, Severity) -> isize,
    pub has_of_at_least_severity: unsafe extern "system" fn(This, Severity) -> bool,
    pub get_count_by_stage: unsafe extern "system" fn(This, Stage, *mut isize) -> isize,
    pub remove_by_severity: unsafe extern "system" fn(This, Severity),
    pub maybe_add_note: SliceInput,
    pub require_error_diagnostic: unsafe extern "system" fn(This),
    pub calc_summary: Summary,
    pub calc_simplified_summary: Summary,
}
impl DiagnosticStore for ComPtr<ArtifactDiagnosticsInterface> {
    fn count(&self) -> usize {
        assert!(!self.is_null());
        unsafe { ((*(*self.get()).vtable).get_count)(self.get().cast()) as usize }
    }
    fn add(&mut self, d: ArtifactDiagnostic<'_>) {
        assert!(!self.is_null());
        unsafe { ((*(*self.get()).vtable).add)(self.get().cast(), &d) }
    }
}

// Every facet points into the same allocation. Its vtable encodes the
// adjustment back to the object, so queries share identity and refcount.
// Preserve the allocation pointer through query and cast. Any queried
// interface can own the last reference and deallocate the entire object.
trait AssociatedObject: Sized {
    fn refs(&self) -> &AtomicU32;
    fn interface(base: This, id: SlangUuid) -> This;
    fn object(_base: This, _id: SlangUuid) -> This {
        ptr::null_mut()
    }
    unsafe fn owner<'a, const OFFSET: usize>(this: This) -> &'a Self {
        unsafe { &*this.byte_sub(OFFSET).cast::<Self>() }
    }
    unsafe extern "system" fn query<const OFFSET: usize>(
        this: This,
        id: *const SlangUuid,
        out: *mut This,
    ) -> i32 {
        let base = unsafe { this.byte_sub(OFFSET) };
        let iface = Self::interface(base, unsafe { *id });
        if iface.is_null() {
            NO_INTERFACE
        } else {
            unsafe { *out = iface };
            unsafe { Self::retain::<OFFSET>(this) };
            OK
        }
    }
    unsafe extern "system" fn cast<const OFFSET: usize>(this: This, id: *const SlangUuid) -> This {
        let base = unsafe { this.byte_sub(OFFSET) };
        let id = unsafe { *id };
        let iface = Self::interface(base, id);
        if iface.is_null() {
            Self::object(base, id)
        } else {
            iface
        }
    }
    unsafe extern "system" fn retain<const OFFSET: usize>(this: This) -> u32 {
        unsafe { Self::owner::<OFFSET>(this) }
            .refs()
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
    unsafe extern "system" fn release<const OFFSET: usize>(this: This) -> u32 {
        let count = unsafe { Self::owner::<OFFSET>(this) }
            .refs()
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if count == 0 {
            unsafe { drop(Box::from_raw(this.byte_sub(OFFSET).cast::<Self>())) };
        }
        count
    }
}
const fn castable<T: AssociatedObject, const OFFSET: usize>() -> SlangCastableVTable {
    SlangCastableVTable {
        unknown: SlangUnknownVTable {
            query_interface: T::query::<OFFSET>,
            add_ref: T::retain::<OFFSET>,
            release: T::release::<OFFSET>,
        },
        cast_as: T::cast::<OFFSET>,
    }
}

#[repr(C)]
struct DiagnosticsObject {
    interface: ArtifactDiagnosticsInterface,
    refs: AtomicU32,
    data: RefCell<ArtifactDiagnostics>,
}
impl AssociatedObject for DiagnosticsObject {
    fn refs(&self) -> &AtomicU32 {
        &self.refs
    }
    fn interface(base: This, id: SlangUuid) -> This {
        match id {
            SlangUnknown::UUID
            | SlangCastable::UUID
            | SlangClonable::UUID
            | ArtifactDiagnosticsInterface::UUID => base,
            _ => ptr::null_mut(),
        }
    }
}

impl DiagnosticsObject {
    const VT: DiagnosticsVTable = DiagnosticsVTable {
        clonable: SlangClonableVTable {
            castable: castable::<Self, 0>(),
            clone: Self::clone_as,
        },
        get_at: Self::get_at,
        get_count: Self::get_count,
        add: Self::add,
        remove_at: Self::remove_at,
        get_raw: Self::get_raw,
        set_raw: Self::set_raw,
        append_raw: Self::append_raw,
        get_result: Self::get_result,
        set_result: Self::set_result,
        reset: Self::reset,
        get_count_at_least_severity: Self::at_least,
        get_count_by_severity: Self::by_severity,
        has_of_at_least_severity: Self::has_severity,
        get_count_by_stage: Self::by_stage,
        remove_by_severity: Self::remove_by_severity,
        maybe_add_note: Self::note,
        require_error_diagnostic: Self::require_error,
        calc_summary: Self::summary::<false>,
        calc_simplified_summary: Self::summary::<true>,
    };
    fn allocate(data: ArtifactDiagnostics, refs: u32) -> This {
        Box::into_raw(Box::new(Self {
            interface: ArtifactDiagnosticsInterface { vtable: &Self::VT },
            refs: AtomicU32::new(refs),
            data: RefCell::new(data),
        }))
        .cast()
    }
    unsafe fn data<'a>(this: This) -> &'a RefCell<ArtifactDiagnostics> {
        unsafe { &Self::owner::<0>(this).data }
    }
    unsafe extern "system" fn clone_as(this: This, id: *const SlangUuid) -> This {
        if unsafe { Self::cast::<0>(this, id) }.is_null() {
            return ptr::null_mut();
        }
        // IClonable returns an unretained pointer. The caller performs the first AddRef.
        Self::allocate(unsafe { Self::data(this) }.borrow().clone(), 0)
    }
    unsafe extern "system" fn get_at(this: This, i: isize) -> *const ArtifactDiagnostic<'static> {
        unsafe { Self::data(this) }
            .borrow()
            .entries
            .get(i as usize)
            .map_or(ptr::null(), ptr::from_ref)
    }
    unsafe extern "system" fn get_count(this: This) -> isize {
        unsafe { Self::data(this) }.borrow().count() as isize
    }
    unsafe extern "system" fn add(this: This, d: *const ArtifactDiagnostic<'_>) {
        let d = unsafe { *d };
        unsafe { Self::data(this) }.borrow_mut().add(d);
    }
    unsafe extern "system" fn remove_at(this: This, i: isize) {
        unsafe { Self::data(this) }
            .borrow_mut()
            .remove_at(i as usize);
    }
    returned_value!(get_raw, read_raw, TerminatedCharSlice<'static>);
    unsafe fn read_raw(this: This) -> TerminatedCharSlice<'static> {
        // ABI borrow, valid only until the next raw text mutation or release.
        unsafe {
            std::mem::transmute::<TerminatedCharSlice<'_>, TerminatedCharSlice<'static>>(
                Self::data(this).borrow().raw(),
            )
        }
    }
    unsafe fn input(slice: *const ArtifactSlice<u8>) -> Vec<u8> {
        // The supplied bytes can alias the current raw text.
        let slice = unsafe { *slice };
        if slice.count <= 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(slice.data, slice.count as usize) }.to_vec()
        }
    }
    unsafe extern "system" fn set_raw(this: This, input: *const ArtifactSlice<u8>) {
        let bytes = unsafe { Self::input(input) };
        unsafe { Self::data(this) }.borrow_mut().set_raw(&bytes);
    }
    unsafe extern "system" fn append_raw(this: This, input: *const ArtifactSlice<u8>) {
        let bytes = unsafe { Self::input(input) };
        unsafe { Self::data(this) }.borrow_mut().append_raw(&bytes);
    }
    unsafe extern "system" fn get_result(this: This) -> i32 {
        unsafe { Self::data(this) }.borrow().result
    }
    unsafe extern "system" fn set_result(this: This, result: i32) {
        unsafe { Self::data(this) }.borrow_mut().result = result;
    }
    unsafe extern "system" fn reset(this: This) {
        unsafe { Self::data(this) }.borrow_mut().reset();
    }
    unsafe extern "system" fn at_least(this: This, s: Severity) -> isize {
        unsafe { Self::data(this) }
            .borrow()
            .count_at_least_severity(s) as isize
    }
    unsafe extern "system" fn by_severity(this: This, s: Severity) -> isize {
        unsafe { Self::data(this) }.borrow().count_by_severity(s) as isize
    }
    unsafe extern "system" fn has_severity(this: This, s: Severity) -> bool {
        unsafe { Self::data(this) }
            .borrow()
            .has_of_at_least_severity(s)
    }
    unsafe extern "system" fn by_stage(this: This, stage: Stage, out: *mut isize) -> isize {
        let (n, counts) = unsafe { Self::data(this) }.borrow().count_by_stage(stage);
        unsafe { out.copy_from_nonoverlapping(counts.as_ptr(), counts.len()) };
        n
    }
    unsafe extern "system" fn remove_by_severity(this: This, s: Severity) {
        unsafe { Self::data(this) }
            .borrow_mut()
            .remove_by_severity(s);
    }
    unsafe extern "system" fn note(this: This, input: *const ArtifactSlice<u8>) {
        let bytes = unsafe { Self::input(input) };
        maybe_add_note(&bytes, &mut *unsafe { Self::data(this) }.borrow_mut());
    }
    unsafe extern "system" fn require_error(this: This) {
        unsafe { Self::data(this) }
            .borrow_mut()
            .require_error_diagnostic();
    }
    unsafe extern "system" fn summary<const SIMPLE: bool>(this: This, out: *mut *mut SlangBlob) {
        unsafe { out.write(Self::data(this).borrow().summary(SIMPLE).detach()) };
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct ShaderBindingRange {
    pub category: ParameterCategory,
    pub space_index: usize,
    pub register_index: usize,
    pub register_count: usize,
}
impl ShaderBindingRange {
    pub fn is_infinite(self) -> bool {
        self.register_count == 0
    }
    fn end(self) -> usize {
        self.register_index.wrapping_add(self.register_count)
    }
    pub fn contains_binding(self, category: ParameterCategory, space: usize, index: usize) -> bool {
        self.category == category
            && self.space_index == space
            && self.register_index <= index
            && (self.is_infinite() || self.end() > index)
    }
    fn overlaps(self, other: Self, touching: bool) -> bool {
        let reaches = |a: Self, b: Self| {
            a.is_infinite()
                || a.end() > b.register_index
                || (touching && a.end() == b.register_index)
        };
        self.category == other.category
            && self.space_index == other.space_index
            && reaches(self, other)
            && reaches(other, self)
    }
    pub fn intersects_with(self, other: Self) -> bool {
        self.overlaps(other, false)
    }
    pub fn adjacent_to(self, other: Self) -> bool {
        self.overlaps(other, true)
    }
    pub fn merge_with(&mut self, other: Self) {
        let start = self.register_index.min(other.register_index);
        self.register_count = if self.is_infinite() || other.is_infinite() {
            0
        } else {
            self.end().max(other.end()).wrapping_sub(start)
        };
        self.register_index = start;
    }
    pub fn is_usage_tracked(category: ParameterCategory) -> bool {
        use ParameterCategory as P;
        matches!(
            category,
            P::ConstantBuffer
                | P::ShaderResource
                | P::UnorderedAccess
                | P::SamplerState
                | P::DescriptorTableSlot
                | P::VaryingInput
                | P::VaryingOutput
                | P::SpecializationConstant
                | P::SubElementRegisterSpace
        )
    }
}

abi_values!(CoverageEntryKind: u32 {
    Unknown = 0,
    Line = 1,
    Branch = 2,
    Function = 3,
    Region = 4,
});
abi_values!(CoverageCounterMode: u32 {
    Count = 0,
    Boolean = 1,
});
abi_values!(CoverageBranchArmKind: u32 {
    Unknown = 0,
    TrueArm = 1,
    FalseArm = 2,
    CaseArm = 3,
    DefaultArm = 4,
});
abi_values!(SyntheticResourceScope: u32 {
    Global = 0,
    EntryPoint = 1,
});
abi_values!(SyntheticResourceAccess: u32 {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
});
abi_values!(SyntheticResourceKnownID: u32 {
    None = 0,
    Coverage = 1,
});
abi_values!(BindingType: u32 {
    Unknown = 0,
    Sampler = 1,
    Texture = 2,
    ConstantBuffer = 3,
    ParameterBlock = 4,
    TypedBuffer = 5,
    RawBuffer = 6,
    CombinedTextureSampler = 7,
    InputRenderTarget = 8,
    InlineUniformData = 9,
    RayTracingAccelerationStructure = 10,
    VaryingInput = 11,
    VaryingOutput = 12,
    ExistentialValue = 13,
    PushConstant = 14,
    MutableFlag = 0x100,
    MutableTexture = 0x102,
    MutableTypedBuffer = 0x105,
    MutableRawBuffer = 0x106,
    BaseMask = 0xff,
    ExtMask = 0xff00,
});
pub const INVALID_COVERAGE_COUNTER_INDEX: u32 = u32::MAX;
pub const UNBOUNDED_SYNTHETIC_RESOURCE_ARRAY_SIZE: u32 = u32::MAX;

// String fields in a stored record own their text, while a caller's ABI
// record borrows pointers for the lifetime of the metadata object.
fn nullable(value: &SlangString) -> *const c_char {
    if value.is_empty() {
        ptr::null()
    } else {
        value.terminated().as_ptr().cast()
    }
}
macro_rules! abi_type {
    (SlangString) => { *const c_char };
    ($ty:ident) => { $ty };
}
macro_rules! abi_field {
    (SlangString,$v:expr) => {
        nullable(&$v)
    };
    ($ty:ident,$v:expr) => {
        $v
    };
}

// Keep each field's storage type, order, ABI default and versioned write
// together. The v1 boundary is frozen even when new tail fields are added.
macro_rules! versioned_record {
    ($record:ident, $info:ident, $last:ident : $last_type:ty, {
        $($field:ident : $ty:ident = $default:expr),+ $(,)?
    }) => {
        #[derive(Clone, Debug)]
        pub struct $record {
            $(pub $field: $ty,)+
        }
        impl Default for $record {
            fn default() -> Self {
                Self { $($field: $default,)+ }
            }
        }

        #[repr(C)]
        #[derive(Clone, Copy, Debug)]
        pub struct $info {
            pub struct_size: usize,
            $(pub $field: abi_type!($ty),)+
        }
        impl Default for $info {
            fn default() -> Self {
                let record = $record::default();
                Self {
                    struct_size: size_of::<Self>(),
                    $($field: abi_field!($ty, record.$field),)+
                }
            }
        }
        impl $record {
            unsafe fn write_info(&self, out: *mut $info) -> SlangResult {
                if out.is_null() {
                    return INVALID_ARG;
                }
                // A v1 caller can supply a shorter allocation. Never form a
                // reference to a full struct or write outside a complete field.
                let size = unsafe { out.cast::<usize>().read() };
                if size < offset_of!($info, $last) + size_of::<$last_type>() {
                    return INVALID_ARG;
                }
                $(
                    if size >= offset_of!($info, $field) + size_of::<abi_type!($ty)>() {
                        unsafe {
                            ptr::addr_of_mut!((*out).$field).write(abi_field!($ty, self.$field))
                        };
                    }
                )+
                OK
            }
        }
    };
}
versioned_record!(CoverageTracingEntry, CoverageEntryInfo, line: u32, {
    file: SlangString = SlangString::default(),
    line: u32 = 0,
    counter_index: u32 = INVALID_COVERAGE_COUNTER_INDEX,
    kind: CoverageEntryKind = CoverageEntryKind::Unknown,
    counter_mode: CoverageCounterMode = CoverageCounterMode::Count,
    start_column: u32 = 0,
    end_line: u32 = 0,
    end_column: u32 = 0,
    function_name: SlangString = SlangString::default(),
    function_mangled_name: SlangString = SlangString::default(),
    branch_site_id: u32 = 0,
    branch_arm_id: u32 = 0,
    branch_arm_kind: CoverageBranchArmKind = CoverageBranchArmKind::Unknown,
});
versioned_record!(CoverageBuffer, CoverageBufferInfo, binding: i32, {
    space: i32 = -1,
    binding: i32 = -1,
    element_byte_width: u32 = 4,
});
versioned_record!(SyntheticResourceRecord, SyntheticResourceInfo, debug_name: *const c_char, {
    id: u32 = 0,
    binding_type: BindingType = BindingType::Unknown,
    array_size: u32 = 1,
    scope: SyntheticResourceScope = SyntheticResourceScope::Global,
    access: SyntheticResourceAccess = SyntheticResourceAccess::Read,
    entry_point_index: i32 = -1,
    space: i32 = -1,
    binding: i32 = -1,
    uniform_offset: i32 = -1,
    uniform_stride: i32 = 0,
    debug_name: SlangString = SlangString::default(),
    bindless_index: i32 = -1,
});

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CooperativeMatrixType {
    pub component_type: u32,
    pub scope: u32,
    pub row_count: u32,
    pub column_count: u32,
    pub usage: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CooperativeMatrixCombination {
    pub m: u32,
    pub n: u32,
    pub k: u32,
    pub component_type_a: u32,
    pub component_type_b: u32,
    pub component_type_c: u32,
    pub component_type_result: u32,
    pub saturate: bool,
    pub scope: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CooperativeVectorTypeUsageInfo {
    pub component_type: u32,
    pub max_size: u32,
    pub used_for_training_op: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CooperativeVectorCombination {
    pub input_type: u32,
    pub input_interpretation: u32,
    pub input_packing_factor: u32,
    pub matrix_interpretation: u32,
    pub bias_interpretation: u32,
    pub result_type: u32,
    pub transpose: bool,
}
impl Default for CooperativeVectorCombination {
    fn default() -> Self {
        Self {
            input_type: 0,
            input_interpretation: 0,
            input_packing_factor: 1,
            matrix_interpretation: 0,
            bias_interpretation: 0,
            result_type: 0,
            transpose: false,
        }
    }
}

pub struct ArtifactPostEmitMetadata {
    pub used_bindings: Vec<ShaderBindingRange>,
    pub exported_function_mangled_names: Vec<NativeString>,
    pub cooperative_matrix_types: Vec<CooperativeMatrixType>,
    pub cooperative_matrix_combinations: Vec<CooperativeMatrixCombination>,
    pub cooperative_vector_types: Vec<CooperativeVectorTypeUsageInfo>,
    pub cooperative_vector_combinations: Vec<CooperativeVectorCombination>,
    pub debug_build_identifier: SlangString,
    pub uses_bindless_resource_heap: bool,
    pub coverage_counter_count: u32,
    pub coverage_counter_byte_width: u32,
    pub coverage_entries: Vec<CoverageTracingEntry>,
    pub synthetic_resources: Vec<SyntheticResourceRecord>,
}
impl Default for ArtifactPostEmitMetadata {
    fn default() -> Self {
        Self {
            used_bindings: Vec::new(),
            exported_function_mangled_names: Vec::new(),
            cooperative_matrix_types: Vec::new(),
            cooperative_matrix_combinations: Vec::new(),
            cooperative_vector_types: Vec::new(),
            cooperative_vector_combinations: Vec::new(),
            debug_build_identifier: SlangString::default(),
            uses_bindless_resource_heap: false,
            coverage_counter_count: 0,
            coverage_counter_byte_width: 4,
            coverage_entries: Vec::new(),
            synthetic_resources: Vec::new(),
        }
    }
}
impl ArtifactPostEmitMetadata {
    pub const UUID: SlangUuid = SlangUuid::new(
        0x6f82509f,
        0xe48b,
        0x4b83,
        [0xa3, 0x84, 0x5d, 0x70, 0x83, 0x19, 0x83, 0xcc],
    );
    pub fn is_parameter_location_used(
        &self,
        category: ParameterCategory,
        space: usize,
        index: usize,
    ) -> bool {
        self.used_bindings
            .iter()
            .any(|r| r.contains_binding(category, space, index))
    }
    pub fn find_resource_index_by_id(&self, id: u32) -> Option<usize> {
        if id == 0 {
            return None;
        }
        self.synthetic_resources.iter().position(|r| r.id == id)
    }
    pub fn coverage_buffer(&self) -> CoverageBuffer {
        let mut result = CoverageBuffer {
            element_byte_width: self.coverage_counter_byte_width,
            ..Default::default()
        };
        if let Some(i) = self.find_resource_index_by_id(SyntheticResourceKnownID::Coverage.0) {
            let record = &self.synthetic_resources[i];
            result.space = record.space;
            result.binding = record.binding;
        }
        result
    }
    pub fn into_interface(self) -> ComPtr<ArtifactPostEmitMetadataInterface> {
        MetadataObject::create(self)
    }
}

interface!(
    MetadataInterface,
    MetadataVTable,
    0x8044a8a3,
    0xddc0,
    0x4b7f,
    [0xaf, 0x8e, 0x02, 0x6e, 0x90, 0x5d, 0x73, 0x32]
);
interface!(
    ArtifactPostEmitMetadataInterface,
    PostEmitVTable,
    0x5d03bce9,
    0xafb1,
    0x4fc8,
    [0xa4, 0x6f, 0x3c, 0xe0, 0x7b, 0x06, 0x1b, 0x1b]
);
interface!(
    BindlessResourceMetadata,
    BindlessVTable,
    0xeafa96d3,
    0x2352,
    0x4bf4,
    [0x88, 0x64, 0x32, 0x28, 0xa4, 0x07, 0x7a, 0x83]
);
interface!(
    CoverageTracingMetadata,
    CoverageVTable,
    0x7c9f1d50,
    0x1e4a,
    0x4b9c,
    [0x8e, 0x21, 0x3f, 0x7b, 0x82, 0xa3, 0xd9, 0x51]
);
interface!(
    SyntheticResourceMetadata,
    SyntheticVTable,
    0x47a33723,
    0x181b,
    0x4d2b,
    [0xb8, 0x9e, 0x21, 0x54, 0x95, 0xbb, 0x38, 0x8b]
);
interface!(
    CooperativeTypesMetadata,
    CooperativeVTable,
    0x64c4d536,
    0xd949,
    0x49c3,
    [0x9f, 0xde, 0x3f, 0x0f, 0x9c, 0x6f, 0x01, 0x31]
);

// IMetadata::isParameterLocationUsed lacks SLANG_MCALL in the public header.
macro_rules! location_query {
    ($abi:tt) => {
        pub type IsParameterLocationUsed =
            unsafe extern $abi fn(This, ParameterCategory, usize, usize, *mut bool) -> i32;

        unsafe extern $abi fn location_used(
            this: This, category: ParameterCategory, space: usize, index: usize, out: *mut bool
        ) -> i32 {
            let data = unsafe { MetadataObject::data::<MAIN>(this) };
            unsafe { out.write(data.is_parameter_location_used(category, space, index)) };
            OK
        }
    };
}
#[cfg(all(windows, target_arch = "x86"))]
location_query!("thiscall");
#[cfg(not(all(windows, target_arch = "x86")))]
location_query!("C");
#[repr(C)]
pub struct MetadataVTable {
    pub castable: SlangCastableVTable,
    pub is_parameter_location_used: IsParameterLocationUsed,
    pub get_debug_build_identifier: unsafe extern "system" fn(This) -> *const c_char,
}
#[repr(C)]
pub struct PostEmitVTable {
    pub metadata: MetadataVTable,
    pub get_used_binding_ranges: MemberResult<ArtifactSlice<ShaderBindingRange>>,
    pub get_exported_function_mangled_names: MemberResult<ArtifactSlice<NativeString>>,
}
#[repr(C)]
pub struct BindlessVTable {
    pub castable: SlangCastableVTable,
    pub uses_bindless_resource_heap: unsafe extern "system" fn(This) -> bool,
}
#[repr(C)]
pub struct CoverageVTable {
    pub castable: SlangCastableVTable,
    pub get_counter_count: unsafe extern "system" fn(This) -> u32,
    pub get_entry_info: unsafe extern "system" fn(This, u32, *mut CoverageEntryInfo) -> i32,
    pub get_buffer_info: unsafe extern "system" fn(This, *mut CoverageBufferInfo) -> i32,
    pub get_entry_count: unsafe extern "system" fn(This) -> u32,
}
#[repr(C)]
pub struct SyntheticVTable {
    pub castable: SlangCastableVTable,
    pub get_resource_count: unsafe extern "system" fn(This) -> u32,
    pub get_resource_info: unsafe extern "system" fn(This, u32, *mut SyntheticResourceInfo) -> i32,
    pub find_resource_index_by_id: unsafe extern "system" fn(This, u32, *mut u32) -> i32,
}
type Count = unsafe extern "system" fn(This) -> usize;
type ByIndex<T> = unsafe extern "system" fn(This, usize, *mut T) -> i32;
#[repr(C)]
pub struct CooperativeVTable {
    pub castable: SlangCastableVTable,
    pub get_cooperative_matrix_type_count: Count,
    pub get_cooperative_matrix_type_by_index: ByIndex<CooperativeMatrixType>,
    pub get_cooperative_matrix_combination_count: Count,
    pub get_cooperative_matrix_combination_by_index: ByIndex<CooperativeMatrixCombination>,
    pub get_cooperative_vector_type_count: Count,
    pub get_cooperative_vector_type_by_index: ByIndex<CooperativeVectorTypeUsageInfo>,
    pub get_cooperative_vector_combination_count: Count,
    pub get_cooperative_vector_combination_by_index: ByIndex<CooperativeVectorCombination>,
}

#[repr(C)]
struct MetadataObject {
    refs: AtomicU32,
    main: ArtifactPostEmitMetadataInterface,
    bindless: BindlessResourceMetadata,
    coverage: CoverageTracingMetadata,
    synthetic: SyntheticResourceMetadata,
    cooperative: CooperativeTypesMetadata,
    data: ArtifactPostEmitMetadata,
}
const MAIN: usize = offset_of!(MetadataObject, main);
const BINDLESS: usize = offset_of!(MetadataObject, bindless);
const COVERAGE: usize = offset_of!(MetadataObject, coverage);
const SYNTHETIC: usize = offset_of!(MetadataObject, synthetic);
const COOPERATIVE: usize = offset_of!(MetadataObject, cooperative);
impl AssociatedObject for MetadataObject {
    fn refs(&self) -> &AtomicU32 {
        &self.refs
    }
    fn interface(base: This, id: SlangUuid) -> This {
        let offset = match id {
            SlangUnknown::UUID
            | SlangCastable::UUID
            | ArtifactPostEmitMetadataInterface::UUID
            | MetadataInterface::UUID => MAIN,
            BindlessResourceMetadata::UUID => BINDLESS,
            CoverageTracingMetadata::UUID => COVERAGE,
            SyntheticResourceMetadata::UUID => SYNTHETIC,
            CooperativeTypesMetadata::UUID => COOPERATIVE,
            _ => return ptr::null_mut(),
        };
        base.wrapping_byte_add(offset)
    }
    fn object(base: This, id: SlangUuid) -> This {
        if id == ArtifactPostEmitMetadata::UUID {
            base
        } else {
            ptr::null_mut()
        }
    }
}

macro_rules! cooperative_accessors {
    ($count:ident,$get:ident,$field:ident,$ty:ty) => {
        unsafe extern "system" fn $count(this: This) -> usize {
            unsafe { Self::data::<COOPERATIVE>(this) }.$field.len()
        }
        unsafe extern "system" fn $get(this: This, index: usize, out: *mut $ty) -> i32 {
            if out.is_null() {
                return INVALID_ARG;
            }
            let Some(value) = unsafe { Self::data::<COOPERATIVE>(this) }.$field.get(index) else {
                return INVALID_ARG;
            };
            unsafe { out.write(*value) };
            OK
        }
    };
}
impl MetadataObject {
    const MAIN_VT: PostEmitVTable = PostEmitVTable {
        metadata: MetadataVTable {
            castable: castable::<Self, MAIN>(),
            is_parameter_location_used: location_used,
            get_debug_build_identifier: Self::identifier,
        },
        get_used_binding_ranges: Self::bindings,
        get_exported_function_mangled_names: Self::names,
    };
    const BINDLESS_VT: BindlessVTable = BindlessVTable {
        castable: castable::<Self, BINDLESS>(),
        uses_bindless_resource_heap: Self::uses_bindless,
    };
    const COVERAGE_VT: CoverageVTable = CoverageVTable {
        castable: castable::<Self, COVERAGE>(),
        get_counter_count: Self::counter_count,
        get_entry_info: Self::entry,
        get_buffer_info: Self::buffer,
        get_entry_count: Self::entry_count,
    };
    const SYNTHETIC_VT: SyntheticVTable = SyntheticVTable {
        castable: castable::<Self, SYNTHETIC>(),
        get_resource_count: Self::resource_count,
        get_resource_info: Self::resource,
        find_resource_index_by_id: Self::find,
    };
    const COOPERATIVE_VT: CooperativeVTable = CooperativeVTable {
        castable: castable::<Self, COOPERATIVE>(),
        get_cooperative_matrix_type_count: Self::matrix_count,
        get_cooperative_matrix_type_by_index: Self::matrix,
        get_cooperative_matrix_combination_count: Self::matrix_combination_count,
        get_cooperative_matrix_combination_by_index: Self::matrix_combination,
        get_cooperative_vector_type_count: Self::vector_count,
        get_cooperative_vector_type_by_index: Self::vector,
        get_cooperative_vector_combination_count: Self::vector_combination_count,
        get_cooperative_vector_combination_by_index: Self::vector_combination,
    };
    fn create(data: ArtifactPostEmitMetadata) -> ComPtr<ArtifactPostEmitMetadataInterface> {
        let object = Box::into_raw(Box::new(Self {
            refs: AtomicU32::new(1),
            main: ArtifactPostEmitMetadataInterface {
                vtable: &Self::MAIN_VT,
            },
            bindless: BindlessResourceMetadata {
                vtable: &Self::BINDLESS_VT,
            },
            coverage: CoverageTracingMetadata {
                vtable: &Self::COVERAGE_VT,
            },
            synthetic: SyntheticResourceMetadata {
                vtable: &Self::SYNTHETIC_VT,
            },
            cooperative: CooperativeTypesMetadata {
                vtable: &Self::COOPERATIVE_VT,
            },
            data,
        }));
        unsafe { ComPtr::from_owned(object.byte_add(MAIN).cast()) }
    }
    unsafe fn data<'a, const OFFSET: usize>(this: This) -> &'a ArtifactPostEmitMetadata {
        unsafe { &Self::owner::<OFFSET>(this).data }
    }
    fn slice<T>(v: &Vec<T>) -> ArtifactSlice<T> {
        ArtifactSlice {
            data: if v.capacity() == 0 {
                ptr::null()
            } else {
                v.as_ptr()
            },
            count: v.len() as isize,
        }
    }
    returned_value!(bindings, read_bindings, ArtifactSlice<ShaderBindingRange>);
    returned_value!(names, read_names, ArtifactSlice<NativeString>);
    unsafe fn read_bindings(this: This) -> ArtifactSlice<ShaderBindingRange> {
        Self::slice(&unsafe { Self::data::<MAIN>(this) }.used_bindings)
    }
    unsafe fn read_names(this: This) -> ArtifactSlice<NativeString> {
        Self::slice(&unsafe { Self::data::<MAIN>(this) }.exported_function_mangled_names)
    }
    unsafe extern "system" fn identifier(this: This) -> *const c_char {
        unsafe { Self::data::<MAIN>(this) }
            .debug_build_identifier
            .terminated()
            .as_ptr()
            .cast()
    }
    unsafe extern "system" fn uses_bindless(this: This) -> bool {
        unsafe { Self::data::<BINDLESS>(this) }.uses_bindless_resource_heap
    }
    unsafe extern "system" fn counter_count(this: This) -> u32 {
        unsafe { Self::data::<COVERAGE>(this) }.coverage_counter_count
    }
    unsafe extern "system" fn entry_count(this: This) -> u32 {
        unsafe { Self::data::<COVERAGE>(this) }
            .coverage_entries
            .len() as u32
    }
    unsafe extern "system" fn entry(this: This, index: u32, out: *mut CoverageEntryInfo) -> i32 {
        let Some(entry) = unsafe { Self::data::<COVERAGE>(this) }
            .coverage_entries
            .get(index as usize)
        else {
            return INVALID_ARG;
        };
        unsafe { entry.write_info(out) }
    }
    unsafe extern "system" fn buffer(this: This, out: *mut CoverageBufferInfo) -> i32 {
        unsafe {
            Self::data::<COVERAGE>(this)
                .coverage_buffer()
                .write_info(out)
        }
    }
    unsafe extern "system" fn resource_count(this: This) -> u32 {
        unsafe { Self::data::<SYNTHETIC>(this) }
            .synthetic_resources
            .len() as u32
    }
    unsafe extern "system" fn resource(
        this: This,
        index: u32,
        out: *mut SyntheticResourceInfo,
    ) -> i32 {
        let Some(entry) = unsafe { Self::data::<SYNTHETIC>(this) }
            .synthetic_resources
            .get(index as usize)
        else {
            return INVALID_ARG;
        };
        unsafe { entry.write_info(out) }
    }
    unsafe extern "system" fn find(this: This, id: u32, out: *mut u32) -> i32 {
        if out.is_null() {
            return INVALID_ARG;
        }
        let Some(index) = unsafe { Self::data::<SYNTHETIC>(this) }.find_resource_index_by_id(id)
        else {
            return NOT_FOUND;
        };
        unsafe { out.write(index as u32) };
        OK
    }
    cooperative_accessors!(
        matrix_count,
        matrix,
        cooperative_matrix_types,
        CooperativeMatrixType
    );
    cooperative_accessors!(
        matrix_combination_count,
        matrix_combination,
        cooperative_matrix_combinations,
        CooperativeMatrixCombination
    );
    cooperative_accessors!(
        vector_count,
        vector,
        cooperative_vector_types,
        CooperativeVectorTypeUsageInfo
    );
    cooperative_accessors!(
        vector_combination_count,
        vector_combination,
        cooperative_vector_combinations,
        CooperativeVectorCombination
    );
}
