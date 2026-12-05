// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    any::Any,
    cell::{Ref, RefCell, RefMut},
    hash::{BuildHasher, Hash},
    rc::Rc,
};

use indexmap::IndexMap;

use crate::fossil::{ReadError, Scalar};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SerializationMode {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScopeKind {
    Array,
    Optional,
    Dictionary,
    Tuple,
    Struct,
    Variant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FieldKey<'a> {
    pub name: Option<&'a [u8]>,
    pub index: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerKind {
    Shared,
    Unique,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SerializationError {
    InvalidImage(ReadError),
    UnexpectedEnd,
    ArrayTooLarge,
    DuplicateDictionaryKey,
    TypeMismatch,
    SizeOverflow,
    Circularity,
    BorrowedObject,
    BorrowedContext,
    AbandonedRead,
}

impl From<ReadError> for SerializationError {
    fn from(error: ReadError) -> Self {
        Self::InvalidImage(error)
    }
}

pub type Result<T = ()> = std::result::Result<T, SerializationError>;
pub type ObjectCallback<B, C, T> = fn(&mut Serializer<'_, B, C>, &ObjectSlot<T>) -> Result;
pub type ContentsCallback<B, C, T> = fn(&mut Serializer<'_, B, C>, &ObjectRef<T>) -> Result;

/// Format operations used by the shared read/write serialization functions.
pub trait SerializerImpl<C>: Sized {
    type Scope;

    fn mode(&self) -> SerializationMode;
    fn scalar(&mut self, value: &mut Scalar) -> Result;
    fn string(&mut self, value: &mut Vec<u8>) -> Result;
    fn begin_scope(&mut self, kind: ScopeKind) -> Result<Self::Scope>;
    fn end_scope(&mut self, scope: Self::Scope, completed: bool) -> Result;
    fn has_elements(&self) -> bool;
    fn field_key(&mut self, key: FieldKey<'_>) -> Result;

    fn object<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        kind: PointerKind,
        object: &mut Option<ObjectRef<T>>,
        callback: ObjectCallback<Self, C, T>,
    ) -> Result;

    fn defer_object_contents<T: 'static>(
        &mut self,
        context: &SerializationContext<C>,
        object: ObjectRef<T>,
        callback: ContentsCallback<Self, C, T>,
    ) -> Result;
}

/// A caller context retained by deferred object callbacks.
pub struct SerializationContext<C>(Rc<RefCell<C>>);

impl<C> SerializationContext<C> {
    pub fn new(value: C) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }

    pub fn borrow(&self) -> Result<Ref<'_, C>> {
        self.0
            .try_borrow()
            .map_err(|_| SerializationError::BorrowedContext)
    }

    pub fn borrow_mut(&self) -> Result<RefMut<'_, C>> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SerializationError::BorrowedContext)
    }
}

impl<C> Clone for SerializationContext<C> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<C: Default> Default for SerializationContext<C> {
    fn default() -> Self {
        Self::new(C::default())
    }
}

pub struct Serializer<'a, B, C> {
    implementation: &'a mut B,
    context: &'a SerializationContext<C>,
}

impl<'a, B: SerializerImpl<C>, C> Serializer<'a, B, C> {
    pub fn new(implementation: &'a mut B, context: &'a SerializationContext<C>) -> Self {
        Self {
            implementation,
            context,
        }
    }

    pub fn context(&self) -> &SerializationContext<C> {
        self.context
    }

    pub fn implementation(&mut self) -> &mut B {
        self.implementation
    }

    pub fn mode(&self) -> SerializationMode {
        self.implementation.mode()
    }

    pub fn has_elements(&self) -> bool {
        self.implementation.has_elements()
    }

    pub fn field_key(&mut self, key: FieldKey<'_>) -> Result {
        self.implementation.field_key(key)
    }

    pub fn field<T: Serializable<C>>(&mut self, key: FieldKey<'_>, value: &mut T) -> Result {
        self.field_key(key)?;
        value.serialize(self)
    }

    pub fn scope<T>(
        &mut self,
        kind: ScopeKind,
        write_or_read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let scope = self.implementation.begin_scope(kind)?;
        let result = write_or_read(self);
        let closed = self.implementation.end_scope(scope, result.is_ok());
        let value = result?;
        closed?;
        Ok(value)
    }

    pub fn object<T: 'static>(
        &mut self,
        kind: PointerKind,
        object: &mut Option<ObjectRef<T>>,
        callback: ObjectCallback<B, C, T>,
    ) -> Result {
        self.implementation
            .object(self.context, kind, object, callback)
    }

    pub fn defer_object_contents<T: 'static>(
        &mut self,
        object: ObjectRef<T>,
        callback: ContentsCallback<B, C, T>,
    ) -> Result {
        self.implementation
            .defer_object_contents(self.context, object, callback)
    }

    pub fn via<T, Encoded: Serializable<C>>(
        &mut self,
        value: &mut T,
        encode: impl FnOnce(&T) -> Encoded,
        decode: impl FnOnce(Encoded) -> Result<T>,
    ) -> Result {
        let mut encoded = encode(value);
        encoded.serialize(self)?;
        if self.mode() == SerializationMode::Read {
            *value = decode(encoded)?;
        }
        Ok(())
    }
}

pub trait Serializable<C> {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result;
}

macro_rules! scalar {
    ($($type:ty => $variant:ident),+ $(,)?) => {
        $(impl<C> Serializable<C> for $type {
            fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
                let mut value = Scalar::$variant(*self);
                serializer.implementation.scalar(&mut value)?;
                let Scalar::$variant(value) = value else { return Err(SerializationError::TypeMismatch); };
                *self = value;
                Ok(())
            }
        })+
    };
}

scalar!(
    bool => Bool, i8 => Int8, i16 => Int16, i32 => Int32, i64 => Int64,
    u8 => UInt8, u16 => UInt16, u32 => UInt32, u64 => UInt64,
    f32 => Float32, f64 => Float64,
);

/// Slang strings can contain arbitrary bytes, including embedded zero bytes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StringBytes(pub Vec<u8>);

impl<C> Serializable<C> for StringBytes {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.implementation.string(&mut self.0)
    }
}

impl<C, T: Serializable<C> + Default + Clone> Serializable<C> for Vec<T> {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.scope(ScopeKind::Array, |serializer| {
            if serializer.mode() == SerializationMode::Write {
                for value in self.iter() {
                    value.clone().serialize(serializer)?;
                }
            } else {
                self.clear();
                while serializer.has_elements() {
                    let mut value = T::default();
                    value.serialize(serializer)?;
                    self.push(value);
                }
            }
            Ok(())
        })
    }
}

impl<C, T: Serializable<C> + Default + Clone, const N: usize> Serializable<C> for [T; N] {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.scope(ScopeKind::Array, |serializer| {
            if serializer.mode() == SerializationMode::Write {
                for value in self.iter() {
                    value.clone().serialize(serializer)?;
                }
            } else {
                let mut destinations = self.iter_mut();
                while serializer.has_elements() {
                    let mut value = T::default();
                    value.serialize(serializer)?;
                    *destinations
                        .next()
                        .ok_or(SerializationError::ArrayTooLarge)? = value;
                }
            }
            Ok(())
        })
    }
}

impl<C, T: Serializable<C> + Default> Serializable<C> for Option<T> {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.scope(ScopeKind::Optional, |serializer| {
            if serializer.mode() == SerializationMode::Read {
                *self = serializer.has_elements().then(T::default);
            }
            if let Some(value) = self {
                value.serialize(serializer)?;
            }
            Ok(())
        })
    }
}

impl<C, K: Serializable<C>, V: Serializable<C>> Serializable<C> for (K, V) {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.scope(ScopeKind::Tuple, |serializer| {
            self.0.serialize(serializer)?;
            self.1.serialize(serializer)
        })
    }
}

impl<C, K, V, H> Serializable<C> for IndexMap<K, V, H>
where
    K: Serializable<C> + Default + Clone + Hash + Eq,
    V: Serializable<C> + Default + Clone,
    H: BuildHasher,
{
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.scope(ScopeKind::Dictionary, |serializer| {
            if serializer.mode() == SerializationMode::Write {
                for (key, value) in self.iter() {
                    (key.clone(), value.clone()).serialize(serializer)?;
                }
            } else {
                self.clear();
                while serializer.has_elements() {
                    let mut entry = <(K, V)>::default();
                    entry.serialize(serializer)?;
                    match self.entry(entry.0) {
                        indexmap::map::Entry::Vacant(slot) => {
                            slot.insert(entry.1);
                        }
                        indexmap::map::Entry::Occupied(_) => {
                            return Err(SerializationError::DuplicateDictionaryKey);
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

pub struct ObjectRef<T>(Rc<RefCell<T>>);

impl<T> ObjectRef<T> {
    pub fn new(value: T) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }

    pub fn identity(&self) -> usize {
        Rc::as_ptr(&self.0).addr()
    }

    pub fn borrow(&self) -> Result<Ref<'_, T>> {
        self.0
            .try_borrow()
            .map_err(|_| SerializationError::BorrowedObject)
    }

    pub fn borrow_mut(&self) -> Result<RefMut<'_, T>> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SerializationError::BorrowedObject)
    }
}

impl<T> Clone for ObjectRef<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: 'static> ObjectRef<T> {
    pub(crate) fn erase(&self) -> Rc<dyn Any> {
        self.0.clone()
    }
}

/// The published object becomes visible to recursive pointer lookups as soon
/// as the allocation callback sets it.
pub struct ObjectSlot<T>(Rc<RefCell<Option<ObjectRef<T>>>>);

impl<T: 'static> ObjectSlot<T> {
    pub fn new(object: Option<ObjectRef<T>>) -> Self {
        Self(Rc::new(RefCell::new(object)))
    }

    pub fn set(&self, object: Option<ObjectRef<T>>) {
        self.0.replace(object);
    }

    pub fn current(&self) -> Option<ObjectRef<T>> {
        self.0.borrow().clone()
    }

    pub fn erase(&self) -> Rc<dyn Any> {
        self.0.clone()
    }

    pub fn downcast(slot: Rc<dyn Any>) -> Result<Self> {
        slot.downcast::<RefCell<Option<ObjectRef<T>>>>()
            .map(Self)
            .map_err(|_| SerializationError::TypeMismatch)
    }
}

/// An owning graph edge. Graphs that use owning back-edges must dismantle those
/// edges before releasing the last external reference.
pub struct Shared<T>(pub Option<ObjectRef<T>>);

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<C, T: Serializable<C> + Default + 'static> Serializable<C> for Shared<T> {
    fn serialize<B: SerializerImpl<C>>(&mut self, serializer: &mut Serializer<'_, B, C>) -> Result {
        serializer.object(
            PointerKind::Shared,
            &mut self.0,
            serialize_object::<B, C, T>,
        )
    }
}

pub fn serialize_object<B, C, T>(
    serializer: &mut Serializer<'_, B, C>,
    value: &ObjectSlot<T>,
) -> Result
where
    B: SerializerImpl<C>,
    T: Serializable<C> + Default + 'static,
{
    if serializer.mode() == SerializationMode::Read {
        value.set(Some(ObjectRef::new(T::default())));
    }
    let object = value.current().ok_or(SerializationError::TypeMismatch)?;
    serializer.defer_object_contents(object, |serializer, object| {
        object.borrow_mut()?.serialize(serializer)
    })
}
