// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    char_encode::{decode_utf8_point, encode_utf8_point},
    include_system::{FAIL, OK, SlangResult},
    riff::{BuildCursor, DataChunk, FourCC},
    string_slice_pool::{Handle, StringSlicePool},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct StringIndex(pub u32);

impl StringIndex {
    pub const NULL: Self = Self(Handle::NULL.index() as u32);
    pub const EMPTY: Self = Self(Handle::EMPTY.index() as u32);
}

pub struct SerialStringTableUtil;

impl SerialStringTableUtil {
    pub fn encode_pool(pool: &StringSlicePool) -> Result<Vec<u8>, SlangResult> {
        Self::encode_string_table(pool.added())
    }

    pub fn encode_string_table<'a>(
        slices: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Vec<u8>, SlangResult> {
        let mut table = Vec::new();
        for slice in slices {
            let length = i32::try_from(slice.len()).map_err(|_| FAIL)? as u32;
            let mut prefix = [0; 4];
            let prefix_len = encode_utf8_point(length, &mut prefix);
            // Lengths beyond the native encoder's 21-bit range contribute no prefix bytes.
            table.extend_from_slice(&prefix[..prefix_len]);
            table.extend_from_slice(slice);
        }
        Ok(table)
    }

    pub fn append_decoded_string_table<'a>(
        table: &'a [u8],
        slices: &mut Vec<Option<&'a [u8]>>,
    ) -> SlangResult {
        let Ok(decoded) = Self::decode_entries(table) else {
            return FAIL;
        };
        slices.extend(decoded.into_iter().map(Some));
        OK
    }

    pub fn decode_string_table(table: &[u8]) -> Result<Vec<Option<&[u8]>>, SlangResult> {
        let mut result = vec![None, Some(b"".as_slice())];
        result.extend(Self::decode_entries(table)?.into_iter().map(Some));
        Ok(result)
    }

    pub fn decode_into_pool(table: &[u8], pool: &mut StringSlicePool) -> SlangResult {
        let Ok(slices) = Self::decode_entries(table) else {
            return FAIL;
        };
        pool.clear();
        for slice in slices {
            pool.add(slice);
        }
        OK
    }

    pub fn calc_string_slice_pool_map(
        slices: &[Option<&[u8]>],
        pool: &mut StringSlicePool,
    ) -> Vec<Handle> {
        assert!(
            slices.len() >= 2 && slices[0].is_none() && slices[1].unwrap_or_default().is_empty()
        );
        let mut handles = Vec::with_capacity(slices.len());
        handles.extend_from_slice(&[Handle::NULL, Handle::EMPTY]);
        handles.extend(
            slices[2..]
                .iter()
                .map(|slice| pool.add(slice.unwrap_or_default())),
        );
        handles
    }

    fn decode_entries(mut table: &[u8]) -> Result<Vec<&[u8]>, SlangResult> {
        let mut values = Vec::new();
        while !table.is_empty() {
            let mut truncated = false;
            let length = decode_utf8_point(|| {
                let Some((&byte, rest)) = table.split_first() else {
                    truncated = true;
                    return 0xff;
                };
                table = rest;
                byte
            });
            if truncated {
                return Err(FAIL);
            }
            // Slang reads complete invalid prefixes as empty entries.
            let length = length.unwrap_or(0);
            // Slang's string-table decoder stores the length in a signed 32-bit integer.
            let length = i32::try_from(length).map_err(|_| FAIL)? as usize;
            let (slice, rest) = table.split_at_checked(length).ok_or(FAIL)?;
            table = rest;
            values.push(slice);
        }
        Ok(values)
    }
}

pub struct SerialListUtil;

impl SerialListUtil {
    pub fn calc_array_size<T>(list: &[T]) -> usize {
        size_of_val(list)
    }

    pub fn is_equal<T: PartialEq>(left: &[T], right: &[T]) -> bool {
        std::ptr::eq(left, right) || left == right
    }
}

pub struct ModulePropertyKeys;

impl ModulePropertyKeys {
    pub const DIGEST: FourCC = FourCC::from_bytes(*b"SHA1");
    pub const AST_MODULE: FourCC = FourCC::from_bytes(*b"ast ");
    pub const FILE_DEPENDENCIES: FourCC = FourCC::from_bytes(*b"fdep");
}

pub struct IrModulePropertyKeys;

impl IrModulePropertyKeys {
    pub const IR_MODULE: FourCC = FourCC::from_bytes(*b"ir  ");
}

pub struct SerialBinary;

impl SerialBinary {
    pub const RIFF: FourCC = FourCC::from_bytes(*b"RIFF");
    pub const CONTAINER: FourCC = FourCC::from_bytes(*b"SLmc");
    pub const STRING_TABLE: FourCC = FourCC::from_bytes(*b"SLst");
    pub const MODULE_LIST: FourCC = FourCC::from_bytes(*b"SLml");
    pub const ENTRY_POINT: FourCC = FourCC::from_bytes(*b"EPnt");
    pub const ENTRY_POINT_LIST: FourCC = FourCC::from_bytes(*b"epts");
    pub const MODULE: FourCC = FourCC::from_bytes(*b"smod");

    pub const OBJECT: FourCC = FourCC::from_bytes(*b"obj ");
    pub const PAIR: FourCC = FourCC::from_bytes(*b"pair");
    pub const ARRAY: FourCC = FourCC::from_bytes(*b"arry");
    pub const DICTIONARY: FourCC = FourCC::from_bytes(*b"dict");
    pub const NULL: FourCC = FourCC::from_bytes(*b"null");
    pub const STRING: FourCC = FourCC::from_bytes(*b"str ");
    pub const TRUE: FourCC = FourCC::from_bytes(*b"true");
    pub const FALSE: FourCC = FourCC::from_bytes(*b"fals");
    pub const INT32: FourCC = FourCC::from_bytes(*b"i32 ");
    pub const UINT32: FourCC = FourCC::from_bytes(*b"u32 ");
    pub const FLOAT32: FourCC = FourCC::from_bytes(*b"f32 ");
    pub const INT64: FourCC = FourCC::from_bytes(*b"i64 ");
    pub const UINT64: FourCC = FourCC::from_bytes(*b"u64 ");
    pub const FLOAT64: FourCC = FourCC::from_bytes(*b"f64 ");

    pub const DIRECTORY: FourCC = FourCC::from_bytes(*b"dir ");
    pub const FILE: FourCC = FourCC::from_bytes(*b"file");
    pub const NAME: FourCC = FourCC::from_bytes(*b"name");
    pub const PATH: FourCC = FourCC::from_bytes(*b"path");
    pub const DATA: FourCC = FourCC::from_bytes(*b"data");
    pub const MANGLED_NAME: FourCC = FourCC::from_bytes(*b"mgnm");
    pub const PROFILE: FourCC = FourCC::from_bytes(*b"prof");
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(C)]
pub struct ArrayHeader {
    pub num_entries: u32,
}

/// Implementations describe a fixed-width native-endian RIFF element layout.
pub trait SerialArrayElement: Sized {
    const ELEMENT_SIZE: usize;
    fn encode_into(&self, bytes: &mut Vec<u8>);
    fn decode_from(bytes: &[u8]) -> Option<Self>;
}

macro_rules! numeric_serial_elements {
    ($($kind:ty),* $(,)?) => {$(
        impl SerialArrayElement for $kind {
            const ELEMENT_SIZE: usize = size_of::<Self>();

            fn encode_into(&self, bytes: &mut Vec<u8>) {
                bytes.extend(self.to_ne_bytes());
            }

            fn decode_from(bytes: &[u8]) -> Option<Self> {
                Some(Self::from_ne_bytes(bytes.try_into().ok()?))
            }
        }
    )*};
}

numeric_serial_elements!(u8, i8, u16, i16, u32, i32, u64, i64, usize, isize, f32, f64);

pub struct SerialRiffUtil;

impl SerialRiffUtil {
    pub fn write_array_bytes(
        id: FourCC,
        data: &[u8],
        count: usize,
        element_size: usize,
        cursor: &mut BuildCursor<'_, '_>,
    ) -> SlangResult {
        if count == 0 {
            return OK;
        }
        if count.checked_mul(element_size) != Some(data.len()) {
            return FAIL;
        }
        let Ok(count) = u32::try_from(count) else {
            return FAIL;
        };
        let mut chunk = cursor.scoped_data(id);
        chunk.add_data(&count.to_ne_bytes());
        chunk.add_data(data);
        OK
    }

    pub fn write_array_chunk<T: SerialArrayElement>(
        id: FourCC,
        elements: &[T],
        cursor: &mut BuildCursor<'_, '_>,
    ) -> SlangResult {
        let Some(size) = elements.len().checked_mul(T::ELEMENT_SIZE) else {
            return FAIL;
        };
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(size).is_err() {
            return FAIL;
        }
        for value in elements {
            value.encode_into(&mut bytes);
        }
        Self::write_array_bytes(id, &bytes, elements.len(), T::ELEMENT_SIZE, cursor)
    }

    pub fn read_array_bytes(
        chunk: DataChunk<'_>,
        element_size: usize,
    ) -> Result<&[u8], SlangResult> {
        let (header, bytes) = chunk.payload().split_first_chunk::<4>().ok_or(FAIL)?;
        let count = u32::from_ne_bytes(*header) as usize;
        if element_size == 0
            || count == 0
            || bytes.len() / element_size != count
            || !bytes.len().is_multiple_of(element_size)
        {
            return Err(FAIL);
        }
        Ok(bytes)
    }

    pub fn read_array_chunk<T: SerialArrayElement>(
        chunk: DataChunk<'_>,
    ) -> Result<Vec<T>, SlangResult> {
        Self::read_array_bytes(chunk, T::ELEMENT_SIZE)?
            .chunks_exact(T::ELEMENT_SIZE)
            .map(|bytes| T::decode_from(bytes).ok_or(FAIL))
            .collect()
    }
}
