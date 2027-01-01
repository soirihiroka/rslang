// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-impl.{h,cpp} and its interfaces
// in slang-artifact.h and include/slang.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::ffi::{c_char, c_void};

use crate::{
    artifact_desc_util::ArtifactDesc,
    blob::SlangBlob,
    castable::{SlangCastable, SlangCastableVTable, SlangInterface, SlangUuid},
};

pub const UNINITIALIZED: i32 = 0x8200_0002_u32 as i32;
pub const NOT_AVAILABLE: i32 = 0x8200_0007_u32 as i32;
pub const NOT_IMPLEMENTED: i32 = 0x8000_4001_u32 as i32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct ArtifactKeep(i32);

#[allow(non_upper_case_globals)]
impl ArtifactKeep {
    pub const No: Self = Self(0);
    pub const Yes: Self = Self(1);
    pub const All: Self = Self(2);

    pub const fn can_keep_intermediate(self) -> bool {
        self.0 == Self::All.0
    }

    pub const fn can_keep(self) -> bool {
        self.0 >= Self::Yes.0
    }

    pub const fn intermediate_keep(self) -> Self {
        if self.can_keep_intermediate() {
            Self::All
        } else {
            Self::No
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct ContainedKind(i32);

#[allow(non_upper_case_globals)]
impl ContainedKind {
    pub const Representation: Self = Self(0);
    pub const Associated: Self = Self(1);
    pub const Children: Self = Self(2);
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct ArtifactSlice<T> {
    pub data: *const T,
    pub count: isize,
}

#[repr(C)]
pub struct CompileResultVTable {
    pub castable: SlangCastableVTable,
    pub get_item_count: unsafe extern "system" fn(*mut c_void) -> u32,
    pub get_item_data: unsafe extern "system" fn(*mut c_void, u32, *mut *mut SlangBlob) -> i32,
    pub get_metadata: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct CompileResultInterface {
    pub vtable: *const CompileResultVTable,
}

unsafe impl SlangInterface for CompileResultInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x5fa9380e,
        0xb62f,
        0x41e5,
        [0x9f, 0x12, 0x4b, 0xad, 0x4d, 0x9e, 0xaa, 0xe4],
    );
}

#[cfg(target_env = "msvc")]
pub type MemberResult<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> *mut T;
#[cfg(not(target_env = "msvc"))]
pub type MemberResult<T> = unsafe extern "system" fn(*mut c_void) -> T;

#[repr(C)]
pub struct ArtifactVTable {
    pub result: CompileResultVTable,
    pub get_desc: MemberResult<ArtifactDesc>,
    pub exists: unsafe extern "system" fn(*mut c_void) -> bool,
    pub load_blob: unsafe extern "system" fn(*mut c_void, ArtifactKeep, *mut *mut SlangBlob) -> i32,
    pub require_file: unsafe extern "system" fn(*mut c_void, ArtifactKeep, *mut *mut c_void) -> i32,
    pub load_shared_library:
        unsafe extern "system" fn(*mut c_void, ArtifactKeep, *mut *mut c_void) -> i32,
    pub get_name: unsafe extern "system" fn(*mut c_void) -> *const c_char,
    pub set_name: unsafe extern "system" fn(*mut c_void, *const c_char),
    pub add_associated: unsafe extern "system" fn(*mut c_void, *mut ArtifactInterface),
    pub get_associated: MemberResult<ArtifactSlice<*mut ArtifactInterface>>,
    pub add_representation: unsafe extern "system" fn(*mut c_void, *mut SlangCastable),
    pub add_representation_unknown:
        unsafe extern "system" fn(*mut c_void, *mut crate::castable::SlangUnknown),
    pub get_representations: MemberResult<ArtifactSlice<*mut SlangCastable>>,
    pub get_or_create_representation: unsafe extern "system" fn(
        *mut c_void,
        *const SlangUuid,
        ArtifactKeep,
        *mut *mut SlangCastable,
    ) -> i32,
    pub get_handler: unsafe extern "system" fn(*mut c_void) -> *mut ArtifactHandlerInterface,
    pub set_handler: unsafe extern "system" fn(*mut c_void, *mut ArtifactHandlerInterface),
    pub get_expand_children_result: unsafe extern "system" fn(*mut c_void) -> i32,
    pub set_children: unsafe extern "system" fn(*mut c_void, *const *mut ArtifactInterface, isize),
    pub expand_children: unsafe extern "system" fn(*mut c_void) -> i32,
    pub add_child: unsafe extern "system" fn(*mut c_void, *mut ArtifactInterface),
    pub get_children: MemberResult<ArtifactSlice<*mut ArtifactInterface>>,
    pub find_representation:
        unsafe extern "system" fn(*mut c_void, ContainedKind, *const SlangUuid) -> *mut c_void,
    pub clear: unsafe extern "system" fn(*mut c_void, ContainedKind),
    pub remove_at: unsafe extern "system" fn(*mut c_void, ContainedKind, isize),
}

#[repr(C)]
pub struct ArtifactInterface {
    pub vtable: *const ArtifactVTable,
}

unsafe impl SlangInterface for ArtifactInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0xf90acdb0,
        0x9a4a,
        0x414e,
        [0x85, 0x45, 0x8b, 0x26, 0xc9, 0x2d, 0x94, 0x42],
    );
}

#[repr(C)]
pub struct ArtifactHandlerVTable {
    pub castable: SlangCastableVTable,
    pub expand_children: unsafe extern "system" fn(*mut c_void, *mut ArtifactInterface) -> i32,
    pub get_or_create_representation: unsafe extern "system" fn(
        *mut c_void,
        *mut ArtifactInterface,
        *const SlangUuid,
        ArtifactKeep,
        *mut *mut SlangCastable,
    ) -> i32,
}

#[repr(C)]
pub struct ArtifactHandlerInterface {
    pub vtable: *const ArtifactHandlerVTable,
}

unsafe impl SlangInterface for ArtifactHandlerInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x6a646f57,
        0xb3ac,
        0x4c6a,
        [0xb6, 0xf1, 0x33, 0xb6, 0xef, 0x60, 0xa6, 0xae],
    );
}

#[repr(C)]
pub struct ArtifactRepresentationVTable {
    pub castable: SlangCastableVTable,
    pub create_representation:
        unsafe extern "system" fn(*mut c_void, *const SlangUuid, *mut *mut SlangCastable) -> i32,
    pub exists: unsafe extern "system" fn(*mut c_void) -> bool,
}

#[repr(C)]
pub struct ArtifactRepresentationInterface {
    pub vtable: *const ArtifactRepresentationVTable,
}

unsafe impl SlangInterface for ArtifactRepresentationInterface {
    const UUID: SlangUuid = SlangUuid::new(
        0x0a3790eb,
        0x22b9,
        0x430e,
        [0xbf, 0xc6, 0x24, 0x6c, 0x5b, 0x5c, 0xcd, 0],
    );
}

use std::{
    cell::RefCell,
    ffi::CStr,
    mem::ManuallyDrop,
    ptr,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

use crate::{
    artifact_handler_impl::default_artifact_handler,
    castable::{ComPtr, NO_INTERFACE, SlangUnknown, SlangUnknownVTable, artifact_castable},
    include_system::FAIL,
};

const POST_EMIT_METADATA: SlangUuid = SlangUuid::new(
    0x5d03bce9,
    0xafb1,
    0x4fc8,
    [0xa4, 0x6f, 0x3c, 0xe0, 0x7b, 0x06, 0x1b, 0x1b],
);

// The ABI lends an array of pointers until the next mutation of that list.
// Callbacks use a snapshot of its owners so retaining the snapshot never
// calls into foreign AddRef implementations.
struct ArtifactList<I: SlangInterface> {
    pointers: Vec<*mut I>,
    // Slang's List<ComPtr<I>> retains inactive slots until they are overwritten or deallocated.
    owners: Vec<Rc<ComPtr<I>>>,
}

impl<I: SlangInterface> Default for ArtifactList<I> {
    fn default() -> Self {
        Self {
            pointers: Vec::new(),
            owners: Vec::new(),
        }
    }
}

impl<I: SlangInterface> ArtifactList<I> {
    fn slice(&self) -> ArtifactSlice<*mut I> {
        ArtifactSlice {
            data: if self.pointers.capacity() == 0 {
                ptr::null()
            } else {
                self.pointers.as_ptr()
            },
            count: self.pointers.len() as isize,
        }
    }

    fn snapshot(&self) -> Vec<Rc<ComPtr<I>>> {
        self.owners[..self.pointers.len()].to_vec()
    }

    fn push(&mut self, value: ComPtr<I>) -> Option<Rc<ComPtr<I>>> {
        let index = self.pointers.len();
        // Publish the new slot before releasing its previous owner, which may call back into us.
        self.pointers.push(value.get());
        let owner = Rc::new(value);
        if index < self.owners.len() {
            Some(std::mem::replace(&mut self.owners[index], owner))
        } else {
            self.owners.push(owner);
            None
        }
    }

    fn remove(&mut self, index: usize) {
        let count = self.pointers.len();
        assert!(index <= count);
        if index == count {
            return;
        }
        self.pointers.remove(index);
        // ComPtr move assignment swaps slots, leaving the removed owner just after the active range.
        self.owners[index..count].rotate_left(1);
    }

    fn clear(&mut self) {
        self.pointers.clear();
    }
}

struct Contents {
    // Rust drops fields in declaration order. C++ drops Artifact's fields in reverse order.
    children: ArtifactList<ArtifactInterface>,
    associated: ArtifactList<ArtifactInterface>,
    representations: ArtifactList<SlangCastable>,
    handler: Option<Rc<ComPtr<ArtifactHandlerInterface>>>,
    expand_result: i32,
    name: Vec<u8>,
}

#[repr(C)]
struct ArtifactObject {
    interface: ArtifactInterface,
    reference_count: AtomicU32,
    desc: ArtifactDesc,
    contents: RefCell<Contents>,
}

impl ArtifactObject {
    fn create(desc: ArtifactDesc, name: &[u8]) -> ComPtr<ArtifactInterface> {
        let mut name = name.to_vec();
        name.push(0);
        let object = Box::new(Self {
            interface: ArtifactInterface {
                vtable: &ARTIFACT_VTABLE,
            },
            reference_count: AtomicU32::new(1),
            desc,
            contents: RefCell::new(Contents {
                children: ArtifactList::default(),
                associated: ArtifactList::default(),
                representations: ArtifactList::default(),
                handler: None,
                expand_result: UNINITIALIZED,
                name,
            }),
        });
        unsafe { ComPtr::from_owned(Box::into_raw(object).cast()) }
    }

    fn has_interface(uuid: SlangUuid) -> bool {
        matches!(
            uuid,
            SlangUnknown::UUID | SlangCastable::UUID | ArtifactInterface::UUID
        )
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        uuid: *const SlangUuid,
        out: *mut *mut c_void,
    ) -> i32 {
        if !Self::has_interface(unsafe { *uuid }) {
            return NO_INTERFACE;
        }
        unsafe {
            Self::add_ref(this);
            out.write(this);
        }
        0
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe {
            (*this.cast::<Self>())
                .reference_count
                .fetch_add(1, Ordering::SeqCst)
        }
        .wrapping_add(1)
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let remaining = unsafe {
            (*this.cast::<Self>())
                .reference_count
                .fetch_sub(1, Ordering::SeqCst)
        }
        .wrapping_sub(1);
        if remaining == 0 {
            unsafe { drop(Box::from_raw(this.cast::<Self>())) };
        }
        remaining
    }

    unsafe extern "system" fn cast_as(this: *mut c_void, guid: *const SlangUuid) -> *mut c_void {
        if Self::has_interface(unsafe { *guid }) {
            this
        } else {
            ptr::null_mut()
        }
    }

    fn with_handler<R>(&self, call: impl FnOnce(*mut ArtifactHandlerInterface) -> R) -> R {
        let handler = self.contents.borrow().handler.clone();
        if let Some(handler) = handler {
            call(handler.get())
        } else {
            call(default_artifact_handler().get())
        }
    }

    fn require_children(&self, this: *mut c_void) {
        if self.contents.borrow().expand_result == UNINITIALIZED {
            let result = unsafe { Self::expand_children(this) };
            debug_assert!(result >= 0 || result == NOT_IMPLEMENTED);
        }
    }

    unsafe extern "system" fn expand_children(this: *mut c_void) -> i32 {
        let object = unsafe { &*this.cast::<Self>() };
        object.with_handler(|handler| unsafe {
            ((*(*handler).vtable).expand_children)(handler.cast(), this.cast())
        })
    }

    unsafe extern "system" fn get_or_create(
        this: *mut c_void,
        guid: *const SlangUuid,
        keep: ArtifactKeep,
        out: *mut *mut SlangCastable,
    ) -> i32 {
        let object = unsafe { &*this.cast::<Self>() };
        object.with_handler(|handler| unsafe {
            ((*(*handler).vtable).get_or_create_representation)(
                handler.cast(),
                this.cast(),
                guid,
                keep,
                out,
            )
        })
    }

    unsafe fn require_representation<T: SlangInterface>(
        this: *mut c_void,
        keep: ArtifactKeep,
        out: *mut *mut T,
    ) -> i32 {
        let mut representation = ComPtr::<SlangCastable>::default();
        let result =
            unsafe { Self::get_or_create(this, &T::UUID, keep, representation.write_ref()) };
        if result < 0 {
            return result;
        }
        let pointer = representation.cast_interface::<T>();
        assert!(!pointer.is_null());
        let owned = unsafe { ComPtr::from_borrowed(pointer) };
        write_owned(out, owned);
        0
    }

    unsafe extern "system" fn load_blob(
        this: *mut c_void,
        keep: ArtifactKeep,
        out: *mut *mut SlangBlob,
    ) -> i32 {
        unsafe { Self::require_representation(this, keep, out) }
    }

    unsafe extern "system" fn exists(this: *mut c_void) -> bool {
        let object = unsafe { &*this.cast::<Self>() };
        let representations = object.contents.borrow().representations.snapshot();
        representations.iter().any(|representation| {
            let specific = representation.cast_interface::<ArtifactRepresentationInterface>();
            specific.is_null() || unsafe { ((*(*specific).vtable).exists)(specific.cast()) }
        })
    }

    unsafe extern "system" fn get_item_count(this: *mut c_void) -> u32 {
        let object = unsafe { &*this.cast::<Self>() };
        let associated = object.contents.borrow().associated.snapshot();
        1 + associated
            .iter()
            .filter(|artifact| !artifact.is_metadata())
            .count() as u32
    }

    unsafe extern "system" fn get_item_data(
        this: *mut c_void,
        index: u32,
        out: *mut *mut SlangBlob,
    ) -> i32 {
        if index == 0 {
            return unsafe { Self::load_blob(this, ArtifactKeep::Yes, out) };
        }
        let object = unsafe { &*this.cast::<Self>() };
        let associated = object.contents.borrow().associated.snapshot();
        let selected = associated
            .iter()
            .filter(|artifact| !artifact.is_metadata())
            .nth(index as usize - 1);
        if let Some(selected) = selected {
            let raw = selected.get();
            return unsafe { ((*(*raw).vtable).load_blob)(raw.cast(), ArtifactKeep::Yes, out) };
        }
        FAIL
    }

    unsafe extern "system" fn get_metadata(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        let metadata = unsafe {
            Self::find_representation(this, ContainedKind::Associated, &POST_EMIT_METADATA)
        };
        if metadata.is_null() {
            return NOT_AVAILABLE;
        }
        let owned = unsafe { ComPtr::from_borrowed(metadata.cast::<SlangUnknown>()) };
        write_owned(out.cast(), owned);
        0
    }

    unsafe extern "system" fn find_representation(
        this: *mut c_void,
        kind: ContainedKind,
        guid: *const SlangUuid,
    ) -> *mut c_void {
        let object = unsafe { &*this.cast::<Self>() };
        if kind == ContainedKind::Children {
            object.require_children(this);
        }
        let guid = unsafe { &*guid };
        match kind {
            ContainedKind::Representation => {
                let representations = object.contents.borrow().representations.snapshot();
                for representation in representations {
                    let result = representation.cast_as(guid);
                    if !result.is_null()
                        && object
                            .contents
                            .borrow()
                            .representations
                            .pointers
                            .contains(&representation.get())
                    {
                        return result;
                    }
                }
                ptr::null_mut()
            }
            ContainedKind::Associated | ContainedKind::Children => {
                let snapshot = {
                    let contents = object.contents.borrow();
                    if kind == ContainedKind::Associated {
                        contents.associated.snapshot()
                    } else {
                        contents.children.snapshot()
                    }
                };
                for artifact in snapshot {
                    let raw = artifact.get();
                    let result = unsafe {
                        ((*(*raw).vtable).find_representation)(
                            raw.cast(),
                            ContainedKind::Representation,
                            guid,
                        )
                    };
                    if !result.is_null() {
                        let contents = object.contents.borrow();
                        let list = if kind == ContainedKind::Associated {
                            &contents.associated
                        } else {
                            &contents.children
                        };
                        if list.pointers.contains(&raw) {
                            return result;
                        }
                    }
                }
                ptr::null_mut()
            }
            _ => ptr::null_mut(),
        }
    }

    unsafe extern "system" fn add_associated(this: *mut c_void, artifact: *mut ArtifactInterface) {
        assert!(!artifact.is_null());
        let object = unsafe { &*this.cast::<Self>() };
        let artifact = unsafe { ComPtr::from_borrowed(artifact) };
        let replaced = object.contents.borrow_mut().associated.push(artifact);
        drop(replaced);
    }

    unsafe extern "system" fn add_representation(this: *mut c_void, castable: *mut SlangCastable) {
        assert!(!castable.is_null());
        let object = unsafe { &*this.cast::<Self>() };
        let duplicate = object
            .contents
            .borrow()
            .representations
            .pointers
            .contains(&castable);
        if duplicate {
            debug_assert!(false, "already have this artifact representation");
            return;
        }
        let castable = unsafe { ComPtr::from_borrowed(castable) };
        let replaced = object.contents.borrow_mut().representations.push(castable);
        drop(replaced);
    }

    unsafe extern "system" fn add_representation_unknown(
        this: *mut c_void,
        unknown: *mut SlangUnknown,
    ) {
        assert!(!unknown.is_null());
        let object = unsafe { &*this.cast::<Self>() };
        if object
            .contents
            .borrow()
            .representations
            .pointers
            .contains(&unknown.cast())
        {
            debug_assert!(false, "already have this artifact representation");
            return;
        }
        let unknown = ManuallyDrop::new(unsafe { ComPtr::from_owned(unknown) });
        let castable = artifact_castable(&unknown);
        if object
            .contents
            .borrow()
            .representations
            .pointers
            .contains(&castable.get())
        {
            debug_assert!(false, "already have this artifact representation");
            return;
        }
        let replaced = object.contents.borrow_mut().representations.push(castable);
        drop(replaced);
    }

    unsafe extern "system" fn set_children(
        this: *mut c_void,
        pointers: *const *mut ArtifactInterface,
        count: isize,
    ) {
        let object = unsafe { &*this.cast::<Self>() };
        let count = usize::try_from(count).expect("nonnegative child count");
        let mut children = ArtifactList::default();
        // A caller can supply existing children. Keep them alive while retaining the new list.
        let existing = object.contents.borrow().children.snapshot();
        let pointers = if count == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(pointers, count) }
        }
        .to_vec();
        children.pointers.reserve(count);
        children.owners.reserve(count);
        for pointer in pointers {
            let replaced = children.push(unsafe { ComPtr::from_borrowed(pointer) });
            debug_assert!(replaced.is_none());
        }
        drop(existing);
        let old = {
            let mut contents = object.contents.borrow_mut();
            contents.expand_result = 0;
            std::mem::replace(&mut contents.children, children)
        };
        drop(old);
    }
}

fn write_owned<T: SlangInterface>(out: *mut *mut T, mut value: ComPtr<T>) {
    unsafe { out.write(value.detach()) };
}

macro_rules! returned_value {
    ($function:ident, $read:ident, $type:ty) => {
        #[cfg(not(target_env = "msvc"))]
        unsafe extern "system" fn $function(this: *mut c_void) -> $type {
            unsafe { Self::$read(this) }
        }

        #[cfg(target_env = "msvc")]
        unsafe extern "system" fn $function(this: *mut c_void, result: *mut $type) -> *mut $type {
            unsafe { result.write(Self::$read(this)) };
            result
        }
    };
}

impl ArtifactObject {
    const VTABLE: ArtifactVTable = ArtifactVTable {
        result: CompileResultVTable {
            castable: SlangCastableVTable {
                unknown: SlangUnknownVTable {
                    query_interface: Self::query_interface,
                    add_ref: Self::add_ref,
                    release: Self::release,
                },
                cast_as: Self::cast_as,
            },
            get_item_count: Self::get_item_count,
            get_item_data: Self::get_item_data,
            get_metadata: Self::get_metadata,
        },
        get_desc: Self::get_desc,
        exists: Self::exists,
        load_blob: Self::load_blob,
        require_file: Self::require_file,
        load_shared_library: Self::load_shared_library,
        get_name: Self::get_name,
        set_name: Self::set_name,
        add_associated: Self::add_associated,
        get_associated: Self::get_associated,
        add_representation: Self::add_representation,
        add_representation_unknown: Self::add_representation_unknown,
        get_representations: Self::get_representations,
        get_or_create_representation: Self::get_or_create,
        get_handler: Self::get_handler,
        set_handler: Self::set_handler,
        get_expand_children_result: Self::get_expand_children_result,
        set_children: Self::set_children,
        expand_children: Self::expand_children,
        add_child: Self::add_child,
        get_children: Self::get_children,
        find_representation: Self::find_representation,
        clear: Self::clear,
        remove_at: Self::remove_at,
    };

    returned_value!(get_desc, read_desc, ArtifactDesc);
    returned_value!(
        get_associated,
        read_associated,
        ArtifactSlice<*mut ArtifactInterface>
    );
    returned_value!(
        get_representations,
        read_representations,
        ArtifactSlice<*mut SlangCastable>
    );
    returned_value!(
        get_children,
        read_children,
        ArtifactSlice<*mut ArtifactInterface>
    );

    unsafe fn read_desc(this: *mut c_void) -> ArtifactDesc {
        unsafe { (*this.cast::<Self>()).desc }
    }

    unsafe fn read_associated(this: *mut c_void) -> ArtifactSlice<*mut ArtifactInterface> {
        let object = unsafe { &*this.cast::<Self>() };
        object.contents.borrow().associated.slice()
    }

    unsafe fn read_representations(this: *mut c_void) -> ArtifactSlice<*mut SlangCastable> {
        let object = unsafe { &*this.cast::<Self>() };
        object.contents.borrow().representations.slice()
    }

    unsafe fn read_children(this: *mut c_void) -> ArtifactSlice<*mut ArtifactInterface> {
        let object = unsafe { &*this.cast::<Self>() };
        object.require_children(this);
        object.contents.borrow().children.slice()
    }

    unsafe extern "system" fn get_name(this: *mut c_void) -> *const c_char {
        let object = unsafe { &*this.cast::<Self>() };
        object.contents.borrow().name.as_ptr().cast()
    }

    unsafe extern "system" fn set_name(this: *mut c_void, name: *const c_char) {
        let replacement = if name.is_null() {
            vec![0]
        } else {
            unsafe { CStr::from_ptr(name) }.to_bytes_with_nul().to_vec()
        };
        let object = unsafe { &*this.cast::<Self>() };
        object.contents.borrow_mut().name = replacement;
    }

    unsafe extern "system" fn require_file(
        this: *mut c_void,
        keep: ArtifactKeep,
        out: *mut *mut c_void,
    ) -> i32 {
        unsafe {
            Self::require_representation::<
                crate::artifact_representation_impl::OsFileArtifactRepresentationInterface,
            >(this, keep, out.cast())
        }
    }

    unsafe extern "system" fn load_shared_library(
        this: *mut c_void,
        keep: ArtifactKeep,
        out: *mut *mut c_void,
    ) -> i32 {
        unsafe {
            Self::require_representation::<crate::shared_library::SharedLibraryInterface>(
                this,
                keep,
                out.cast(),
            )
        }
    }

    unsafe extern "system" fn get_handler(this: *mut c_void) -> *mut ArtifactHandlerInterface {
        let object = unsafe { &*this.cast::<Self>() };
        object
            .contents
            .borrow()
            .handler
            .as_ref()
            .map_or(ptr::null_mut(), |handler| handler.get())
    }

    unsafe extern "system" fn set_handler(
        this: *mut c_void,
        handler: *mut ArtifactHandlerInterface,
    ) {
        let object = unsafe { &*this.cast::<Self>() };
        let new_handler =
            (!handler.is_null()).then(|| Rc::new(unsafe { ComPtr::from_borrowed(handler) }));
        let old = std::mem::replace(&mut object.contents.borrow_mut().handler, new_handler);
        drop(old);
    }

    unsafe extern "system" fn get_expand_children_result(this: *mut c_void) -> i32 {
        let object = unsafe { &*this.cast::<Self>() };
        object.contents.borrow().expand_result
    }

    unsafe extern "system" fn add_child(this: *mut c_void, child: *mut ArtifactInterface) {
        assert!(!child.is_null());
        let object = unsafe { &*this.cast::<Self>() };
        debug_assert!(!object.contents.borrow().children.pointers.contains(&child));
        object.require_children(this);
        let child = unsafe { ComPtr::from_borrowed(child) };
        let replaced = object.contents.borrow_mut().children.push(child);
        drop(replaced);
    }

    unsafe extern "system" fn clear(this: *mut c_void, kind: ContainedKind) {
        let object = unsafe { &*this.cast::<Self>() };
        let mut contents = object.contents.borrow_mut();
        match kind {
            ContainedKind::Representation => contents.representations.clear(),
            ContainedKind::Associated => contents.associated.clear(),
            ContainedKind::Children => contents.children.clear(),
            _ => {}
        }
    }

    unsafe extern "system" fn remove_at(this: *mut c_void, kind: ContainedKind, index: isize) {
        let object = unsafe { &*this.cast::<Self>() };
        let index = index as usize;
        let mut contents = object.contents.borrow_mut();
        match kind {
            ContainedKind::Representation => contents.representations.remove(index),
            ContainedKind::Associated => contents.associated.remove(index),
            ContainedKind::Children => contents.children.remove(index),
            _ => {}
        }
    }
}

static ARTIFACT_VTABLE: ArtifactVTable = ArtifactObject::VTABLE;

fn as_rust_artifact(artifact: &Artifact) -> Option<&ArtifactObject> {
    let raw = artifact.get();
    if raw.is_null() || unsafe { (*raw).vtable } != &raw const ARTIFACT_VTABLE {
        return None;
    }
    Some(unsafe { &*raw.cast::<ArtifactObject>() })
}

pub(crate) fn representation_snapshot(
    artifact: &Artifact,
) -> Option<Vec<Rc<ComPtr<SlangCastable>>>> {
    let object = as_rust_artifact(artifact)?;
    Some(object.contents.borrow().representations.snapshot())
}

pub(crate) fn child_snapshot(artifact: &Artifact) -> Option<Vec<Rc<Artifact>>> {
    let object = as_rust_artifact(artifact)?;
    object.require_children(artifact.get().cast());
    Some(object.contents.borrow().children.snapshot())
}

pub(crate) fn associated_snapshot(artifact: &Artifact) -> Option<Vec<Rc<Artifact>>> {
    let object = as_rust_artifact(artifact)?;
    Some(object.contents.borrow().associated.snapshot())
}

pub type Artifact = ComPtr<ArtifactInterface>;

impl ComPtr<ArtifactInterface> {
    pub fn new(desc: ArtifactDesc) -> Self {
        ArtifactObject::create(desc, b"")
    }

    pub fn named(desc: ArtifactDesc, name: &[u8]) -> Self {
        ArtifactObject::create(desc, name)
    }

    pub fn desc(&self) -> ArtifactDesc {
        let artifact = self.get();
        assert!(!artifact.is_null());
        let get_desc = unsafe { (*(*artifact).vtable).get_desc };
        #[cfg(not(target_env = "msvc"))]
        unsafe {
            get_desc(artifact.cast())
        }
        #[cfg(target_env = "msvc")]
        {
            let mut out = std::mem::MaybeUninit::uninit();
            unsafe {
                get_desc(artifact.cast(), out.as_mut_ptr());
                out.assume_init()
            }
        }
    }

    fn is_metadata(&self) -> bool {
        use crate::artifact_desc_util::ArtifactPayload;
        matches!(
            self.desc().payload,
            ArtifactPayload::Metadata | ArtifactPayload::PostEmitMetadata
        )
    }

    pub fn load_blob(&self, keep: ArtifactKeep) -> Result<ComPtr<SlangBlob>, i32> {
        let artifact = self.get();
        assert!(!artifact.is_null());
        let mut blob = ComPtr::default();
        let result =
            unsafe { ((*(*artifact).vtable).load_blob)(artifact.cast(), keep, blob.write_ref()) };
        if result < 0 { Err(result) } else { Ok(blob) }
    }

    pub fn add_blob(&self, blob: ComPtr<SlangBlob>) {
        let artifact = self.get();
        assert!(!artifact.is_null() && !blob.is_null());
        unsafe {
            ((*(*artifact).vtable).add_representation_unknown)(artifact.cast(), blob.get().cast())
        };
    }
}
