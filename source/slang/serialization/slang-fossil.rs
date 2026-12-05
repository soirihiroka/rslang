// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-fossil.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{blob::SlangBlob, castable::ComPtr, relative_ptr::RelativePtr32};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ValKind {
    Bool,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Float32,
    Float64,
    StringObj,
    ArrayObj,
    OptionalObj,
    DictionaryObj,
    Tuple,
    Struct,
    Ptr,
    VariantObj,
}

impl ValKind {
    const ALL: [Self; 19] = [
        Self::Bool,
        Self::Int8,
        Self::Int16,
        Self::Int32,
        Self::Int64,
        Self::UInt8,
        Self::UInt16,
        Self::UInt32,
        Self::UInt64,
        Self::Float32,
        Self::Float64,
        Self::StringObj,
        Self::ArrayObj,
        Self::OptionalObj,
        Self::DictionaryObj,
        Self::Tuple,
        Self::Struct,
        Self::Ptr,
        Self::VariantObj,
    ];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError {
    BadHeader,
    InvalidData,
    WrongKind,
    IndexOutOfRange,
}

#[repr(C)]
pub struct Header {
    pub magic: [u8; 16],
    pub total_size_including_header: u64,
    pub flags: u32,
    pub root_value: RelativePtr32<u8>,
}

impl Header {
    pub const MAGIC: [u8; 16] = *b"\xABfossil 100\xBB\r\n\x1A\n";
    pub const SIZE: usize = size_of::<Self>();
    pub const SIZE_FIELD: usize = std::mem::offset_of!(Self, total_size_including_header);
    pub const FLAGS_FIELD: usize = std::mem::offset_of!(Self, flags);
    pub const ROOT_FIELD: usize = std::mem::offset_of!(Self, root_value);
}

#[derive(Clone, Copy, Debug)]
struct Image<'a>(&'a [u8]);

impl<'a> Image<'a> {
    fn bytes(self, start: usize, len: usize) -> Result<&'a [u8], ReadError> {
        let end = start.checked_add(len).ok_or(ReadError::InvalidData)?;
        self.0.get(start..end).ok_or(ReadError::InvalidData)
    }

    fn word<const N: usize>(self, at: usize) -> Result<[u8; N], ReadError> {
        Ok(self.bytes(at, N)?.try_into().unwrap())
    }

    fn u32(self, at: usize) -> Result<u32, ReadError> {
        Ok(u32::from_ne_bytes(self.word(at)?))
    }

    fn relative(self, at: usize) -> Result<Option<usize>, ReadError> {
        let offset = i32::from_ne_bytes(self.word(at)?);
        if offset == 0 {
            return Ok(None);
        }
        let target = RelativePtr32::<u8>::from_offset(offset)
            .target_index(at)
            .filter(|&target| target <= self.0.len())
            .ok_or(ReadError::InvalidData)?;
        Ok(Some(target))
    }

    fn layout(self, at: usize) -> Result<ValLayout<'a>, ReadError> {
        self.bytes(at, size_of::<u32>())?;
        Ok(ValLayout { image: self, at })
    }

    fn variant_content(self, data: usize) -> Result<ValRef<'a>, ReadError> {
        let before = data
            .checked_sub(size_of::<i32>())
            .ok_or(ReadError::InvalidData)?;
        let layout = self.relative(before)?.ok_or(ReadError::InvalidData)?;
        Ok(ValRef {
            layout: self.layout(layout)?,
            data: Some(data),
        })
    }
}

/// Read a fossil root, retaining the input image as the bound for later reads.
pub fn get_root_value(image: &[u8]) -> Result<ValRef<'_>, ReadError> {
    if image.len() < Header::SIZE || !image.starts_with(&Header::MAGIC) {
        return Err(ReadError::BadHeader);
    }
    let image = Image(image);
    let reported = u64::from_ne_bytes(image.word(Header::SIZE_FIELD)?);
    if reported > image.0.len() as u64 {
        return Err(ReadError::BadHeader);
    }
    let root = image
        .relative(Header::ROOT_FIELD)?
        .ok_or(ReadError::BadHeader)?;
    image.variant_content(root)
}

pub fn get_root_value_from_blob(blob: &ComPtr<SlangBlob>) -> Result<ValRef<'_>, ReadError> {
    get_root_value(blob.buffer().ok_or(ReadError::BadHeader)?)
}

#[derive(Clone, Copy, Debug)]
pub struct ValLayout<'a> {
    image: Image<'a>,
    at: usize,
}

impl<'a> ValLayout<'a> {
    pub fn kind(self) -> Result<ValKind, ReadError> {
        ValKind::ALL
            .get(self.image.u32(self.at)? as usize)
            .copied()
            .ok_or(ReadError::InvalidData)
    }

    pub fn offset(self) -> usize {
        self.at
    }

    fn word_at(self, offset: usize) -> Result<u32, ReadError> {
        self.image
            .u32(self.at.checked_add(offset).ok_or(ReadError::InvalidData)?)
    }

    fn linked_layout_at(self, offset: usize) -> Result<Self, ReadError> {
        self.optional_linked_layout_at(offset)?
            .ok_or(ReadError::InvalidData)
    }

    fn optional_linked_layout_at(self, offset: usize) -> Result<Option<Self>, ReadError> {
        let word_at = self.at.checked_add(offset).ok_or(ReadError::InvalidData)?;
        self.image
            .relative(word_at)?
            .map(|at| self.image.layout(at))
            .transpose()
    }

    pub fn field_count(self) -> Result<usize, ReadError> {
        if !matches!(self.kind()?, ValKind::Tuple | ValKind::Struct) {
            return Err(ReadError::WrongKind);
        }
        let count = self.word_at(4)? as usize;
        let layout_size = count
            .checked_mul(8)
            .and_then(|size| size.checked_add(8))
            .ok_or(ReadError::InvalidData)?;
        self.image.bytes(self.at, layout_size)?;
        Ok(count)
    }

    /// Return the field's layout and its byte offset in the record.
    pub fn field(self, index: usize) -> Result<(Self, usize), ReadError> {
        if index >= self.field_count()? {
            return Err(ReadError::IndexOutOfRange);
        }
        let field = index
            .checked_mul(8)
            .and_then(|at| at.checked_add(8))
            .ok_or(ReadError::InvalidData)?;
        let value_offset =
            self.word_at(field.checked_add(4).ok_or(ReadError::InvalidData)?)? as usize;
        Ok((self.linked_layout_at(field)?, value_offset))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ValRef<'a> {
    layout: ValLayout<'a>,
    data: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scalar {
    Bool(bool),
    Int8(i8),
    Int16(i16),
    Int32(i32),
    Int64(i64),
    UInt8(u8),
    UInt16(u16),
    UInt32(u32),
    UInt64(u64),
    Float32(f32),
    Float64(f64),
}

impl<'a> ValRef<'a> {
    pub fn layout(self) -> ValLayout<'a> {
        self.layout
    }
    pub fn data_offset(self) -> Option<usize> {
        self.data
    }
    pub(crate) fn data_identity(self) -> Option<usize> {
        self.data
            .map(|offset| self.layout.image.0.as_ptr().wrapping_add(offset).addr())
    }
    pub fn kind(self) -> Result<ValKind, ReadError> {
        self.layout.kind()
    }

    fn at(self) -> Result<usize, ReadError> {
        self.data.ok_or(ReadError::InvalidData)
    }

    fn child_at(self, delta: usize, layout: ValLayout<'a>) -> Result<Self, ReadError> {
        let data = self
            .at()?
            .checked_add(delta)
            .ok_or(ReadError::InvalidData)?;
        self.layout.image.bytes(data, 0)?;
        Ok(Self {
            data: Some(data),
            layout,
        })
    }

    pub fn scalar(self) -> Result<Scalar, ReadError> {
        let image = self.layout.image;
        let at = self.at()?;
        Ok(match self.kind()? {
            ValKind::Bool => Scalar::Bool(image.word::<1>(at)?[0] != 0),
            ValKind::Int8 => Scalar::Int8(i8::from_ne_bytes(image.word(at)?)),
            ValKind::Int16 => Scalar::Int16(i16::from_ne_bytes(image.word(at)?)),
            ValKind::Int32 => Scalar::Int32(i32::from_ne_bytes(image.word(at)?)),
            ValKind::Int64 => Scalar::Int64(i64::from_ne_bytes(image.word(at)?)),
            ValKind::UInt8 => Scalar::UInt8(u8::from_ne_bytes(image.word(at)?)),
            ValKind::UInt16 => Scalar::UInt16(u16::from_ne_bytes(image.word(at)?)),
            ValKind::UInt32 => Scalar::UInt32(u32::from_ne_bytes(image.word(at)?)),
            ValKind::UInt64 => Scalar::UInt64(u64::from_ne_bytes(image.word(at)?)),
            ValKind::Float32 => Scalar::Float32(f32::from_ne_bytes(image.word(at)?)),
            ValKind::Float64 => Scalar::Float64(f64::from_ne_bytes(image.word(at)?)),
            _ => return Err(ReadError::WrongKind),
        })
    }

    pub fn field(self, index: usize) -> Result<Self, ReadError> {
        let (layout, offset) = self.layout.field(index)?;
        self.child_at(offset, layout)
    }

    pub fn element_count(self) -> Result<usize, ReadError> {
        if !matches!(self.kind()?, ValKind::ArrayObj | ValKind::DictionaryObj) {
            return Err(ReadError::WrongKind);
        }
        let Some(data) = self.data else {
            return Ok(0);
        };
        let before = data.checked_sub(4).ok_or(ReadError::InvalidData)?;
        let count = self.layout.image.u32(before)? as usize;
        if count != 0 {
            let stride = self.layout.word_at(8)? as usize;
            if stride == 0 {
                return Err(ReadError::InvalidData);
            }
            // The final element does not need the alignment padding between elements.
            let last_start = (count - 1)
                .checked_mul(stride)
                .ok_or(ReadError::InvalidData)?;
            self.layout.image.bytes(data, last_start)?;
        }
        Ok(count)
    }

    pub fn element(self, index: usize) -> Result<Self, ReadError> {
        if index >= self.element_count()? {
            return Err(ReadError::IndexOutOfRange);
        }
        let layout = self.layout.linked_layout_at(4)?;
        let stride = self.layout.word_at(8)? as usize;
        self.child_at(
            index.checked_mul(stride).ok_or(ReadError::InvalidData)?,
            layout,
        )
    }

    pub fn string(self) -> Result<&'a [u8], ReadError> {
        if self.kind()? != ValKind::StringObj {
            return Err(ReadError::WrongKind);
        }
        let Some(data) = self.data else {
            return Ok(&[]);
        };
        let before = data.checked_sub(4).ok_or(ReadError::InvalidData)?;
        let count = self.layout.image.u32(before)? as usize;
        let total = count.checked_add(1).ok_or(ReadError::InvalidData)?;
        let bytes = self.layout.image.bytes(data, total)?;
        if bytes[count] != 0 {
            return Err(ReadError::InvalidData);
        }
        Ok(&bytes[..count])
    }

    pub fn ptr_target(self) -> Result<Option<Self>, ReadError> {
        Ok(self
            .ptr_target_ref()?
            .filter(|target| target.data.is_some()))
    }

    /// Get the linked layout even when the encoded data pointer is null.
    /// An untyped null pointer has neither a value nor a linked layout.
    pub fn ptr_target_ref(self) -> Result<Option<Self>, ReadError> {
        if self.kind()? != ValKind::Ptr {
            return Err(ReadError::WrongKind);
        }
        let data = self.layout.image.relative(self.at()?)?;
        match self.layout.optional_linked_layout_at(4)? {
            Some(layout) => Ok(Some(Self { layout, data })),
            None if data.is_none() => Ok(None),
            None => Err(ReadError::InvalidData),
        }
    }

    pub fn optional_content(self) -> Result<Option<Self>, ReadError> {
        if self.kind()? != ValKind::OptionalObj {
            return Err(ReadError::WrongKind);
        }
        if self.data.is_none() {
            return Ok(None);
        }
        Ok(Some(Self {
            layout: self.layout.linked_layout_at(4)?,
            data: self.data,
        }))
    }

    pub fn variant_content(self) -> Result<Self, ReadError> {
        if self.kind()? != ValKind::VariantObj {
            return Err(ReadError::WrongKind);
        }
        self.layout.image.variant_content(self.at()?)
    }
}
