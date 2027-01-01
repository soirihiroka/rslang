// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-rtti-info.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    memory_arena::MemoryArena,
    rtti_util::default_type_funcs,
    slang_string::{SlangString, StringBuilder, UnownedStringSlice},
};
use std::{
    any::TypeId,
    collections::HashMap,
    ops::Deref,
    sync::{Arc, LazyLock, Mutex},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Invalid,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Bool,
    String,
    UnownedStringSlice,
    Ptr,
    RefPtr,
    FixedArray,
    Struct,
    Other,
    Enum,
    List,
    Dictionary,
    Optional,
    CountOf,
}
impl Kind {
    pub fn is_integral(self) -> bool {
        matches!(self, Self::I32 | Self::U32 | Self::I64 | Self::U64)
    }
    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }
    pub fn is_built_in(self) -> bool {
        self.is_integral() || self.is_float() || self == Self::Bool
    }
    pub fn is_named(self) -> bool {
        matches!(self, Self::Struct | Self::Other | Self::Enum)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum FieldDefault {
    #[default]
    Normal,
    One,
    MinusOne,
}
impl FieldDefault {
    pub const MASK: u8 = 7;
    pub fn from_flags(flags: u8) -> Self {
        match flags & Self::MASK {
            1 => Self::One,
            2 => Self::MinusOne,
            _ => Self::Normal,
        }
    }
    pub fn combine(self, flags: u8) -> u8 {
        flags | self as u8
    }
    pub fn numeric(self) -> i64 {
        match self {
            Self::Normal => 0,
            Self::One => 1,
            Self::MinusOne => -1,
        }
    }
}

pub type ArrayFn = unsafe fn(&mut TypeFuncsMap, &RttiInfo, *mut u8, usize);
pub type CopyFn = unsafe fn(&mut TypeFuncsMap, &RttiInfo, *mut u8, *const u8, usize);
pub type IsDefaultFn = unsafe fn(&RttiInfo, *const u8) -> bool;

/// Callbacks work on disjoint arrays matching the descriptor. They must
/// not reenter the owning storage or alias it through another pointer.
/// Constructors and destructors must not unwind. A copy that unwinds must
/// leave its destination initialized and safe to destroy.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypeFuncs {
    pub ctor: Option<ArrayFn>,
    pub dtor: Option<ArrayFn>,
    pub copy: Option<CopyFn>,
}
impl TypeFuncs {
    pub fn is_valid(self) -> bool {
        self.ctor.is_some() && self.dtor.is_some() && self.copy.is_some()
    }
    pub fn new(ctor: ArrayFn, dtor: ArrayFn, copy: CopyFn) -> Self {
        Self {
            ctor: Some(ctor),
            dtor: Some(dtor),
            copy: Some(copy),
        }
    }
    pub fn for_type<T: Clone + Default>() -> Self {
        unsafe fn ctor<T: Default>(_: &mut TypeFuncsMap, _: &RttiInfo, dst: *mut u8, n: usize) {
            for i in 0..n {
                unsafe { dst.cast::<T>().add(i).write(T::default()) };
            }
        }
        unsafe fn dtor<T>(_: &mut TypeFuncsMap, _: &RttiInfo, dst: *mut u8, n: usize) {
            for i in 0..n {
                unsafe { dst.cast::<T>().add(i).drop_in_place() };
            }
        }
        unsafe fn copy<T: Clone>(
            _: &mut TypeFuncsMap,
            _: &RttiInfo,
            dst: *mut u8,
            src: *const u8,
            n: usize,
        ) {
            for i in 0..n {
                unsafe { (*dst.cast::<T>().add(i)).clone_from(&*src.cast::<T>().add(i)) };
            }
        }
        Self::new(ctor::<T>, dtor::<T>, copy::<T>)
    }

    pub fn zero_pod<T: Copy>() -> Self {
        unsafe fn ctor<T>(_: &mut TypeFuncsMap, _: &RttiInfo, dst: *mut u8, n: usize) {
            if n > 0 {
                unsafe { dst.write_bytes(0, n * size_of::<T>()) };
            }
        }
        unsafe fn copy<T>(
            _: &mut TypeFuncsMap,
            _: &RttiInfo,
            dst: *mut u8,
            src: *const u8,
            n: usize,
        ) {
            if n > 0 {
                unsafe { src.copy_to_nonoverlapping(dst, n * size_of::<T>()) };
            }
        }
        unsafe fn dtor(_: &mut TypeFuncsMap, _: &RttiInfo, _: *mut u8, _: usize) {}
        Self::new(ctor::<T>, dtor, copy::<T>)
    }
}

#[derive(Default)]
pub struct TypeFuncsMap {
    // Retain the descriptor to prevent reuse of a key after its last external owner drops it.
    entries: HashMap<usize, (RttiInfo, TypeFuncs)>,
}
impl TypeFuncsMap {
    pub fn get(&mut self, info: &RttiInfo) -> TypeFuncs {
        self.entries
            .entry(info.id())
            .or_insert_with(|| (info.clone(), default_type_funcs(info)))
            .1
    }
    pub fn add(&mut self, info: &RttiInfo, funcs: TypeFuncs) {
        let entry = self
            .entries
            .entry(info.id())
            .or_insert_with(|| (info.clone(), TypeFuncs::default()));
        assert!(!entry.1.is_valid());
        entry.1 = funcs;
    }
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: &'static str,
    pub ty: RttiInfo,
    pub offset: u32,
    pub flags: u8,
}
impl Field {
    pub const OPTIONAL: u8 = 8;
}

// Resolve indirect edges only after the enclosing record is registered.
// A recursive type then points back to its canonical descriptor.
pub type TypeResolver = fn() -> RttiInfo;

#[derive(Debug)]
pub enum Shape {
    Basic,
    Pointer(TypeResolver),
    RefPointer(TypeResolver, TypeFuncs),
    FixedArray {
        element: RttiInfo,
        count: usize,
    },
    Struct {
        name: &'static str,
        base: Option<RttiInfo>,
        fields: Box<[Field]>,
        ignore_unknown_fields: bool,
    },
    Other {
        name: &'static str,
        is_default: Option<IsDefaultFn>,
        funcs: TypeFuncs,
    },
    Enum(&'static str),
    List(TypeResolver),
    Dictionary {
        key: TypeResolver,
        value: TypeResolver,
        is_empty: IsDefaultFn,
    },
    Optional {
        element: RttiInfo,
        value_offset: u32,
    },
}

#[derive(Debug)]
pub struct Descriptor {
    pub kind: Kind,
    pub alignment: u8,
    pub size: u16,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub struct RttiInfo(Arc<Descriptor>);
impl Deref for RttiInfo {
    type Target = Descriptor;
    fn deref(&self) -> &Descriptor {
        &self.0
    }
}

// Only this private manager can access the arena. The lock protects all
// changes to its allocation state. Clients own the lifetime of raw payloads.
struct Manager(MemoryArena);
unsafe impl Send for Manager {}
static MANAGER: LazyLock<Mutex<Manager>> =
    LazyLock::new(|| Mutex::new(Manager(MemoryArena::new(1024, MemoryArena::MIN_ALIGNMENT))));
static TYPES: LazyLock<Mutex<HashMap<TypeId, RttiInfo>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

macro_rules! scalar_types {
    ($apply:ident) => {
        $apply!(I32: i32, U32: u32, I64: i64, U64: u64, F32: f32, F64: f64,
            Bool: bool, String: SlangString, UnownedStringSlice: UnownedStringSlice<'static>);
    };
}

impl RttiInfo {
    pub fn allocate(size: usize) -> *mut u8 {
        MANAGER.lock().unwrap().0.allocate(size)
    }
    /// # Safety
    /// No user may retain or access arena allocations after this call.
    pub unsafe fn deallocate_all() {
        MANAGER.lock().unwrap().0.reset();
    }
    fn id(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }
    pub fn identical(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    fn new(kind: Kind, alignment: usize, size: usize, shape: Shape) -> Self {
        Self(Arc::new(Descriptor {
            kind,
            alignment: alignment.try_into().expect("RTTI alignment exceeds u8"),
            size: size.try_into().expect("RTTI size exceeds u16"),
            shape,
        }))
    }
    pub fn of<T>(shape: Shape) -> Self {
        let kind = match shape {
            Shape::Basic => panic!("use basic for scalar descriptors"),
            Shape::Pointer(_) => Kind::Ptr,
            Shape::RefPointer(..) => Kind::RefPtr,
            Shape::FixedArray { .. } => Kind::FixedArray,
            Shape::Struct { .. } => Kind::Struct,
            Shape::Other { .. } => Kind::Other,
            Shape::Enum(_) => Kind::Enum,
            Shape::List(_) => Kind::List,
            Shape::Dictionary { .. } => Kind::Dictionary,
            Shape::Optional { .. } => Kind::Optional,
        };
        Self::new(kind, align_of::<T>(), size_of::<T>(), shape)
    }

    pub fn basic(kind: Kind) -> Self {
        static BASIC: LazyLock<[RttiInfo; Kind::CountOf as usize]> = LazyLock::new(|| {
            fn basic<T>(kind: Kind) -> RttiInfo {
                RttiInfo::new(kind, align_of::<T>(), size_of::<T>(), Shape::Basic)
            }
            let mut table =
                std::array::from_fn(|_| RttiInfo::new(Kind::Invalid, 0, 0, Shape::Basic));
            macro_rules! init {
                ($($kind:ident: $ty:ty),*) => {
                    $(table[Kind::$kind as usize] = basic::<$ty>(Kind::$kind);)*
                };
            }
            scalar_types!(init);
            init!(Ptr: *const u8, RefPtr: Option<Arc<u8>>);
            table
        });
        BASIC[kind as usize].clone()
    }

    pub fn append(&self, out: &mut StringBuilder) {
        match &self.shape {
            Shape::Basic => out.append(match self.kind {
                Kind::I32 => b"int32_t",
                Kind::U32 => b"uint32_t",
                Kind::I64 => b"int64_t",
                Kind::U64 => b"uint64_t",
                Kind::F32 => b"float",
                Kind::F64 => b"double",
                Kind::Bool => b"bool",
                Kind::String => b"String",
                Kind::UnownedStringSlice => b"UnownedStringSlice",
                _ => b"%Unknown%",
            }),
            Shape::Pointer(t) => {
                t().append(out);
                out.append_char(b'*');
            }
            Shape::RefPointer(t, _) | Shape::List(t) => {
                out.append(if self.kind == Kind::List {
                    b"List<"
                } else {
                    b"RefPtr<"
                });
                t().append(out);
                out.append_char(b'>');
            }
            Shape::FixedArray { .. } => {
                let mut ty = self;
                while let Shape::FixedArray { element, .. } = &ty.shape {
                    ty = element;
                }
                ty.append(out);
                ty = self;
                while let Shape::FixedArray { element, count } = &ty.shape {
                    out.append_char(b'[');
                    out.append_i32(*count as i32, 10);
                    out.append_char(b']');
                    ty = element;
                }
            }
            Shape::Dictionary { key, value, .. } => {
                out.append(b"Dictionary<");
                key().append(out);
                out.append_char(b',');
                value().append(out);
                out.append_char(b'>');
            }
            Shape::Struct { name, .. } | Shape::Other { name, .. } | Shape::Enum(name) => {
                out.append(name.as_bytes())
            }
            Shape::Optional { .. } => out.append(b"%Unknown%"),
        }
    }
}

pub trait GetRttiInfo: 'static {
    fn make_rtti() -> RttiInfo;
    fn rtti() -> RttiInfo
    where
        Self: Sized,
    {
        let key = TypeId::of::<Self>();
        if let Some(info) = TYPES.lock().unwrap().get(&key) {
            return info.clone();
        }
        // Construct nested descriptors without holding the cache lock.
        let info = Self::make_rtti();
        TYPES.lock().unwrap().entry(key).or_insert(info).clone()
    }
}
macro_rules! scalars {
    ($($kind:ident: $ty:ty),*) => {
        $(impl GetRttiInfo for $ty {
            fn make_rtti() -> RttiInfo {
                RttiInfo::basic(Kind::$kind)
            }
        })*
    };
}
scalar_types!(scalars);
impl<T: GetRttiInfo> GetRttiInfo for *const T {
    fn make_rtti() -> RttiInfo {
        RttiInfo::of::<Self>(Shape::Pointer(T::rtti))
    }
}
impl<T: GetRttiInfo> GetRttiInfo for *mut T {
    fn make_rtti() -> RttiInfo {
        RttiInfo::of::<Self>(Shape::Pointer(T::rtti))
    }
}
impl<T: GetRttiInfo> GetRttiInfo for Option<Arc<T>> {
    fn make_rtti() -> RttiInfo {
        RttiInfo::of::<Self>(Shape::RefPointer(T::rtti, TypeFuncs::for_type::<Self>()))
    }
}
impl<T: GetRttiInfo, const N: usize> GetRttiInfo for [T; N] {
    fn make_rtti() -> RttiInfo {
        RttiInfo::of::<Self>(Shape::FixedArray {
            element: T::rtti(),
            count: N,
        })
    }
}
impl<K: GetRttiInfo, V: GetRttiInfo> GetRttiInfo for HashMap<K, V> {
    fn make_rtti() -> RttiInfo {
        unsafe fn empty<K, V>(_: &RttiInfo, src: *const u8) -> bool {
            unsafe { (*src.cast::<HashMap<K, V>>()).is_empty() }
        }
        RttiInfo::of::<Self>(Shape::Dictionary {
            key: K::rtti,
            value: V::rtti,
            is_empty: empty::<K, V>,
        })
    }
}

pub struct StructBuilder<T> {
    name: &'static str,
    base: Option<RttiInfo>,
    fields: Vec<Field>,
    ignore_unknown_fields: bool,
    marker: std::marker::PhantomData<T>,
}
impl<T> StructBuilder<T> {
    pub fn new(name: &'static str, base: Option<RttiInfo>) -> Self {
        if let Some(parent) = &base {
            assert_eq!(parent.kind, Kind::Struct);
        }
        Self {
            name,
            base,
            fields: Vec::new(),
            ignore_unknown_fields: false,
            marker: std::marker::PhantomData,
        }
    }
    pub fn add_field(&mut self, name: &'static str, ty: RttiInfo, offset: usize, flags: u8) {
        let end = offset
            .checked_add(usize::from(ty.size))
            .expect("field offset overflow");
        assert!(end <= size_of::<T>());
        self.fields.push(Field {
            name,
            ty,
            offset: offset.try_into().expect("RTTI offset exceeds u32"),
            flags,
        });
    }
    pub fn ignore_unknown_fields(&mut self) {
        self.ignore_unknown_fields = true;
    }
    pub fn make(&self) -> RttiInfo {
        RttiInfo::of::<T>(Shape::Struct {
            name: self.name,
            base: self.base.clone(),
            fields: self.fields.clone().into_boxed_slice(),
            ignore_unknown_fields: self.ignore_unknown_fields,
        })
    }
}
