// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-native.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashMap;

use crate::{
    diagnostic_sink::{AbortCompilation, DiagnosticArg, DiagnosticInfo, DiagnosticSink},
    include_system::{FAIL, SlangResult},
    json_diagnostics as diagnostics,
    json_value::{JsonContainer, JsonKeyValue, JsonKind, JsonType, JsonValue},
    source_loc::SourceLoc,
    string_slice_pool::Handle,
};

pub const NOT_IMPLEMENTED: SlangResult = 0x8000_4001_u32 as i32;

#[derive(Debug)]
pub enum ConversionError {
    Status(SlangResult),
    Abort(AbortCompilation),
}

impl From<AbortCompilation> for ConversionError {
    fn from(error: AbortCompilation) -> Self {
        Self::Abort(error)
    }
}

pub type Conversion<T = ()> = Result<T, ConversionError>;

pub use crate::rtti_info::FieldDefault;

/// The native representation of one value. Struct fields use typed projections
/// in place of applying byte offsets to a Rust value.
pub trait NativeJson {
    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion;
    fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue>;
    fn is_json_default(&self, default: FieldDefault) -> bool;
    fn initialize_reflected(&mut self);

    fn record_name(&self) -> Option<&'static [u8]> {
        None
    }

    /// Positional argument conversion applies only to reflected records.
    fn read_args(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        self.read_json(json, converter)
    }
    fn write_args(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        self.write_json(converter)
    }
}

pub struct JsonToNative<'a> {
    pub container: &'a mut JsonContainer,
    pub sink: &'a mut DiagnosticSink,
}

impl JsonToNative<'_> {
    pub fn convert<T: NativeJson>(&mut self, json: &JsonValue, value: &mut T) -> Conversion {
        value.read_json(json, self)
    }

    pub fn convert_array_to_struct<T: JsonRecord>(
        &mut self,
        json: &JsonValue,
        value: &mut T,
    ) -> Conversion {
        let schema = T::json_schema();
        if json.kind() != JsonKind::Array {
            return Err(ConversionError::Status(FAIL));
        }
        let args = self.container.get_array(json).to_vec();
        if args.len() != schema.fields.len() {
            return Err(ConversionError::Status(FAIL));
        }
        for (field, arg) in schema.fields.iter().zip(&args) {
            (field.read)(value, arg, self)?;
        }
        Ok(())
    }

    fn read_record<T: JsonRecord>(&mut self, json: &JsonValue, value: &mut T) -> Conversion {
        if json.kind() != JsonKind::Object {
            return Err(ConversionError::Status(FAIL));
        }
        let schema = T::json_schema();
        let pairs = self.container.get_object(json).to_vec();
        let mut count = 0;
        for field in &schema.fields {
            let key = self.container.find_key(field.name);
            let pair = pairs
                .iter()
                .find(|pair| key != Handle::NULL && pair.key == key);
            if let Some(pair) = pair {
                (field.read)(value, &pair.value, self)?;
                count += 1;
            } else if !field.optional {
                diagnose_field(
                    self.sink,
                    SourceLoc::default(),
                    &diagnostics::FIELD_REQUIRED_ON_TYPE,
                    field.name,
                    field.owner,
                )?;
                return Err(ConversionError::Status(FAIL));
            }
        }

        if count != pairs.len() && !schema.ignore_unknown_fields {
            for pair in &pairs {
                let name = self.container.get_string_from_key(pair.key);
                if !schema.fields.iter().any(|field| field.name == name) {
                    diagnose_field(
                        self.sink,
                        pair.key_location,
                        &diagnostics::FIELD_NOT_DEFINED_ON_TYPE,
                        name,
                        schema.name,
                    )?;
                }
            }
            return Err(ConversionError::Status(FAIL));
        }
        Ok(())
    }
}

pub struct NativeToJson<'a> {
    pub container: &'a mut JsonContainer,
    pub sink: &'a mut DiagnosticSink,
}

impl NativeToJson<'_> {
    pub fn convert<T: NativeJson>(&mut self, value: &T) -> Conversion<JsonValue> {
        value.write_json(self)
    }

    pub fn convert_struct_to_array<T: JsonRecord>(&mut self, value: &T) -> Conversion<JsonValue> {
        let schema = T::json_schema();
        let values = schema
            .fields
            .iter()
            .map(|field| (field.write)(value, self))
            .collect::<Conversion<Vec<_>>>()?;
        Ok(self.container.create_array(&values, SourceLoc::default()))
    }

    fn write_record<T: JsonRecord>(&mut self, value: &T) -> Conversion<JsonValue> {
        let schema = T::json_schema();
        let mut pairs = Vec::with_capacity(schema.fields.len());
        for field in &schema.fields {
            if field.optional && (field.is_default)(value, field.default) {
                continue;
            }
            let key = self.container.get_key(field.name);
            let field_value = match (field.write)(value, self) {
                Ok(field_value) => field_value,
                Err(error) => {
                    diagnose_field(
                        self.sink,
                        SourceLoc::default(),
                        &diagnostics::UNABLE_TO_CONVERT_FIELD,
                        field.name,
                        field.owner,
                    )?;
                    return Err(error);
                }
            };
            pairs.push(JsonKeyValue::new(key, field_value, SourceLoc::default()));
        }
        Ok(self.container.create_object(&pairs, SourceLoc::default()))
    }
}

fn diagnose_field(
    sink: &mut DiagnosticSink,
    location: SourceLoc,
    info: &DiagnosticInfo,
    name: &[u8],
    owner: &[u8],
) -> Conversion {
    sink.diagnose(
        &location,
        info,
        &[DiagnosticArg::Bytes(name), DiagnosticArg::Bytes(owner)],
    )?;
    Ok(())
}

type ReadField<T> = Box<dyn Fn(&mut T, &JsonValue, &mut JsonToNative<'_>) -> Conversion>;
type WriteField<T> = Box<dyn Fn(&T, &mut NativeToJson<'_>) -> Conversion<JsonValue>>;
type TestFieldDefault<T> = Box<dyn Fn(&T, FieldDefault) -> bool>;

struct RecordField<T> {
    name: &'static [u8],
    owner: &'static [u8],
    optional: bool,
    default: FieldDefault,
    read: ReadField<T>,
    write: WriteField<T>,
    is_default: TestFieldDefault<T>,
    initialize: Box<dyn Fn(&mut T)>,
}

pub struct RecordSchema<T> {
    name: &'static [u8],
    fields: Vec<RecordField<T>>,
    ignore_unknown_fields: bool,
}

impl<T: 'static> RecordSchema<T> {
    pub fn new(name: &'static [u8]) -> Self {
        Self {
            name,
            fields: Vec::new(),
            ignore_unknown_fields: false,
        }
    }

    pub fn ignore_unknown_fields(mut self) -> Self {
        self.ignore_unknown_fields = true;
        self
    }

    pub fn field<F: NativeJson + 'static>(
        self,
        name: &'static [u8],
        optional: Option<FieldDefault>,
        get: fn(&T) -> &F,
        get_mut: fn(&mut T) -> &mut F,
    ) -> Self {
        self.field_with_default(
            name,
            optional.is_some(),
            optional.unwrap_or_default(),
            get,
            get_mut,
        )
    }

    pub fn field_with_default<F: NativeJson + 'static>(
        mut self,
        name: &'static [u8],
        optional: bool,
        default: FieldDefault,
        get: fn(&T) -> &F,
        get_mut: fn(&mut T) -> &mut F,
    ) -> Self {
        self.fields.push(RecordField {
            name,
            owner: self.name,
            optional,
            default,
            read: Box::new(move |parent, json, converter| converter.convert(json, get_mut(parent))),
            write: Box::new(move |parent, converter| converter.convert(get(parent))),
            is_default: Box::new(move |parent, default| get(parent).is_json_default(default)),
            initialize: Box::new(move |parent| get_mut(parent).initialize_reflected()),
        });
        self
    }

    /// Adds the base record before the derived fields in the wire order.
    pub fn with_base<B: JsonRecord + 'static>(
        mut self,
        read: fn(&T) -> &B,
        write: fn(&mut T) -> &mut B,
    ) -> Self {
        let mut fields: Vec<RecordField<T>> = B::json_schema()
            .fields
            .into_iter()
            .map(|base| {
                let RecordField {
                    name,
                    owner,
                    optional,
                    default,
                    read: read_field,
                    write: write_field,
                    is_default,
                    initialize,
                } = base;
                RecordField {
                    name,
                    owner,
                    optional,
                    default,
                    read: Box::new(
                        move |parent: &mut T,
                              json: &JsonValue,
                              converter: &mut JsonToNative<'_>| {
                            read_field(write(parent), json, converter)
                        },
                    ),
                    write: Box::new(move |parent: &T, converter| {
                        write_field(read(parent), converter)
                    }),
                    is_default: Box::new(move |parent: &T, default| {
                        is_default(read(parent), default)
                    }),
                    initialize: Box::new(move |parent: &mut T| initialize(write(parent))),
                }
            })
            .collect();
        fields.append(&mut self.fields);
        self.fields = fields;
        self
    }
}

pub trait JsonRecord: Sized + 'static {
    fn json_schema() -> RecordSchema<Self>;
}

impl<T: JsonRecord> NativeJson for T {
    fn record_name(&self) -> Option<&'static [u8]> {
        Some(Self::json_schema().name)
    }

    fn read_args(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        if json.kind() == JsonKind::Array {
            converter.convert_array_to_struct(json, self)
        } else {
            self.read_json(json, converter)
        }
    }

    fn write_args(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        converter.convert_struct_to_array(self)
    }

    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        converter.read_record(json, self)
    }

    fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        converter.write_record(self)
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        Self::json_schema()
            .fields
            .iter()
            .all(|field| (field.is_default)(self, field.default))
    }

    fn initialize_reflected(&mut self) {
        for field in Self::json_schema().fields {
            (field.initialize)(self);
        }
    }
}

macro_rules! numeric_types {
    ($($type:ty),+; $kind:ident, $get:ident, $carrier:ty) => {
        $(
            impl NativeJson for $type {
                fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
                    if !matches!(json.kind(), JsonKind::Bool | JsonKind::Integer | JsonKind::Float | JsonKind::Null) {
                        return Err(ConversionError::Status(FAIL));
                    }
                    *self = converter.container.$get(json) as Self;
                    Ok(())
                }

                fn write_json(&self, _: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
                    Ok(JsonValue::$kind(*self as $carrier, SourceLoc::default()))
                }

                fn is_json_default(&self, default: FieldDefault) -> bool {
                    *self as $carrier == default.numeric() as $carrier
                }

                fn initialize_reflected(&mut self) {
                    *self = 0 as Self;
                }
            }
        )+
    };
}

numeric_types!(i32, u32, i64, u64; integer, as_integer, i64);
numeric_types!(f32, f64; float, as_float, f64);

impl NativeJson for bool {
    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        if !matches!(
            json.kind(),
            JsonKind::Bool | JsonKind::Integer | JsonKind::Float | JsonKind::Null
        ) && json.value_type() != JsonType::StringLexeme
        {
            return Err(ConversionError::Status(FAIL));
        }
        *self = converter.container.as_bool(json);
        Ok(())
    }

    fn write_json(&self, _: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        Ok(JsonValue::boolean(*self, SourceLoc::default()))
    }

    fn is_json_default(&self, default: FieldDefault) -> bool {
        *self == (default.numeric() != 0)
    }

    fn initialize_reflected(&mut self) {
        *self = false;
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NativeString(pub Vec<u8>);

/// A native slice is interned on decoding. This Rust representation owns its
/// bytes so a decoded record can outlive the container's string pool.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NativeStringSlice(pub Vec<u8>);

macro_rules! native_strings {
    ($($type:ty => $get:ident),+ $(,)?) => {
        $(
            impl NativeJson for $type {
                fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
                    if !matches!(json.kind(), JsonKind::String | JsonKind::Null) {
                        return Err(ConversionError::Status(FAIL));
                    }
                    self.0 = converter.container.$get(json).to_vec();
                    Ok(())
                }

                fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
                    Ok(converter.container.create_string(&self.0, SourceLoc::default()))
                }

                fn is_json_default(&self, _: FieldDefault) -> bool {
                    self.0.is_empty()
                }

                fn initialize_reflected(&mut self) {
                    self.0.clear();
                }
            }
        )+
    };
}

native_strings!(NativeString => get_transient_string, NativeStringSlice => get_string);

/// Native optionals retain storage for their element even while absent.
#[derive(Clone, Debug, Default)]
#[repr(C)]
pub struct NativeOptional<T> {
    pub has_value: bool,
    pub value: T,
}

impl<T> From<T> for NativeOptional<T> {
    fn from(value: T) -> Self {
        Self {
            has_value: true,
            value,
        }
    }
}

impl<T: NativeJson> NativeJson for NativeOptional<T> {
    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        if json.kind() != JsonKind::Null {
            self.has_value = true;
            converter.convert(json, &mut self.value)?;
        }
        Ok(())
    }

    fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        if self.has_value {
            converter.convert(&self.value)
        } else {
            Ok(JsonValue::null(SourceLoc::default()))
        }
    }

    fn is_json_default(&self, default: FieldDefault) -> bool {
        self.has_value == (default.numeric() != 0)
    }

    fn initialize_reflected(&mut self) {
        self.has_value = false;
        self.value.initialize_reflected();
    }
}

impl<T: NativeJson + Default> NativeJson for Vec<T> {
    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        match json.kind() {
            JsonKind::Null => return Ok(()),
            JsonKind::Array => {}
            _ => return Err(ConversionError::Status(FAIL)),
        }
        let entries = converter.container.get_array(json).to_vec();
        self.clear();
        // Native list storage initializes the reflected fields of each fresh element.
        self.resize_with(entries.len(), || {
            let mut value = T::default();
            value.initialize_reflected();
            value
        });
        for (entry, output) in entries.iter().zip(self) {
            converter.convert(entry, output)?;
        }
        Ok(())
    }

    fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        write_sequence(self, converter)
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        self.is_empty()
    }

    fn initialize_reflected(&mut self) {
        self.clear();
    }
}

impl<T: NativeJson, const N: usize> NativeJson for [T; N] {
    fn read_json(&mut self, json: &JsonValue, converter: &mut JsonToNative<'_>) -> Conversion {
        if json.kind() != JsonKind::Array {
            return Err(ConversionError::Status(FAIL));
        }
        let entries = converter.container.get_array(json).to_vec();
        if entries.len() > N {
            converter.sink.diagnose(
                &json.location,
                &diagnostics::TOO_MANY_ELEMENTS_FOR_ARRAY,
                &[
                    DiagnosticArg::Signed(entries.len() as i64),
                    DiagnosticArg::Signed(N as i64),
                ],
            )?;
            return Err(ConversionError::Status(FAIL));
        }
        if entries.len() != N {
            return Err(ConversionError::Status(FAIL));
        }
        for (entry, output) in entries.iter().zip(self) {
            converter.convert(entry, output)?;
        }
        Ok(())
    }

    fn write_json(&self, converter: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        write_sequence(self, converter)
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        false
    }

    fn initialize_reflected(&mut self) {
        for element in self {
            element.initialize_reflected();
        }
    }
}

fn write_sequence<T: NativeJson>(
    values: &[T],
    converter: &mut NativeToJson<'_>,
) -> Conversion<JsonValue> {
    let entries = values
        .iter()
        .map(|value| converter.convert(value))
        .collect::<Conversion<Vec<_>>>()?;
    Ok(converter
        .container
        .create_array(&entries, SourceLoc::default()))
}

impl NativeJson for JsonValue {
    fn read_json(&mut self, json: &JsonValue, _: &mut JsonToNative<'_>) -> Conversion {
        self.clone_from(json);
        Ok(())
    }

    fn write_json(&self, _: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        Ok(self.clone())
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        self.is_default()
    }

    fn initialize_reflected(&mut self) {
        self.reset();
    }
}

impl<K, V, S> NativeJson for HashMap<K, V, S> {
    fn read_json(&mut self, _: &JsonValue, _: &mut JsonToNative<'_>) -> Conversion {
        Err(ConversionError::Status(FAIL))
    }

    fn write_json(&self, _: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        Err(ConversionError::Status(NOT_IMPLEMENTED))
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        self.is_empty()
    }

    fn initialize_reflected(&mut self) {
        self.clear();
    }
}

/// The unconverted RTTI kinds and the native conversion result for each.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnsupportedNativeKind {
    Invalid,
    Enum,
    Pointer,
    Other,
}

impl NativeJson for UnsupportedNativeKind {
    fn read_json(&mut self, _: &JsonValue, _: &mut JsonToNative<'_>) -> Conversion {
        Err(ConversionError::Status(if *self == Self::Enum {
            NOT_IMPLEMENTED
        } else {
            FAIL
        }))
    }

    fn write_json(&self, _: &mut NativeToJson<'_>) -> Conversion<JsonValue> {
        Err(ConversionError::Status(if *self == Self::Invalid {
            FAIL
        } else {
            NOT_IMPLEMENTED
        }))
    }

    fn is_json_default(&self, _: FieldDefault) -> bool {
        *self == Self::Invalid
    }

    fn initialize_reflected(&mut self) {}
}

/// Declare the wire field order, names, defaults and native projections together.
macro_rules! json_record {
    ($record:ty, $name:literal $(, $policy:ident)? {
        $($field:ident => $key:literal $(, $default:ident)?;)*
    }) => {
        impl $crate::json_native::JsonRecord for $record {
            fn json_schema() -> $crate::json_native::RecordSchema<Self> {
                $crate::json_native::RecordSchema::<Self>::new($name)
                    $(.$policy())?
                    $(.field(
                        $key,
                        $crate::json_native::json_record!(@default $($default)?),
                        |s| &s.$field,
                        |s| &mut s.$field,
                    ))*
            }
        }
    };
    (@default) => { None };
    (@default $default:ident) => { Some($crate::json_native::FieldDefault::$default) };
}
pub(crate) use json_record;
