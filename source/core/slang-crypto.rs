// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-crypto.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.
// The pinned SHA-1 implementation derives from https://github.com/983/SHA1.
// Its notice is preserved below. RustCrypto supplies the compression function.

use crate::{
    blob::{RawBlob, SlangBlob},
    castable::ComPtr,
    char_util::{hex_char, hex_digit_value},
};

pub struct DigestUtil;

impl DigestUtil {
    /// Encodes the digest bytes as lowercase hexadecimal.
    pub fn digest_to_string(bytes: &[u8]) -> String {
        let mut text = String::with_capacity(bytes.len() * 2);
        for &byte in bytes {
            text.push(char::from(hex_char(byte >> 4)));
            text.push(char::from(hex_char(byte & 15)));
        }
        text
    }

    /// Decodes exactly two hexadecimal characters per byte, clearing the output on error.
    pub fn string_to_digest(text: &[u8], digest: &mut [u8]) -> bool {
        let (pairs, remainder) = text.as_chunks::<2>();
        if !remainder.is_empty() || pairs.len() != digest.len() {
            digest.fill(0);
            return false;
        }
        for (&[upper, lower], byte) in pairs.iter().zip(digest.iter_mut()) {
            let (Some(upper), Some(lower)) = (hex_digit_value(upper), hex_digit_value(lower))
            else {
                digest.fill(0);
                return false;
            };
            *byte = (upper << 4) | lower;
        }
        true
    }
}

/// A digest stored in byte order, with the four-byte alignment of Slang's word array.
#[repr(C, align(4))]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HashDigest<const N: usize> {
    bytes: [u8; N],
}

impl<const N: usize> Default for HashDigest<N> {
    fn default() -> Self {
        Self::from_bytes([0; N])
    }
}

impl<const N: usize> HashDigest<N> {
    pub const fn from_bytes(bytes: [u8; N]) -> Self {
        const { assert!(N >= 4 && N.is_multiple_of(4)) };
        Self { bytes }
    }

    pub fn from_hex(text: &[u8]) -> Self {
        let mut digest = Self::default();
        DigestUtil::string_to_digest(text, &mut digest.bytes);
        digest
    }

    pub fn from_blob(blob: &ComPtr<SlangBlob>) -> Self {
        if blob.buffer_size() != N {
            return Self::default();
        }
        let data = blob.buffer_pointer().cast::<[u8; N]>();
        if data.is_null() {
            return Self::default();
        }
        // A retained Slang blob reporting N bytes makes all N bytes readable.
        Self::from_bytes(unsafe { data.read() })
    }

    pub const fn as_bytes(&self) -> &[u8; N] {
        &self.bytes
    }

    pub fn to_blob(&self) -> ComPtr<SlangBlob> {
        RawBlob::create(&self.bytes)
    }

    /// Returns the first native-endian digest word used by Slang's hash tables.
    pub fn hash_code(&self) -> u32 {
        u32::from_ne_bytes(self.bytes[..4].try_into().unwrap())
    }
}

impl<const N: usize> std::fmt::Display for HashDigest<N> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&DigestUtil::digest_to_string(&self.bytes))
    }
}

pub type Sha1Digest = HashDigest<20>;

const SHA1_INITIAL_STATE: [u32; 5] = [
    0x6745_2301,
    0xefcd_ab89,
    0x98ba_dcfe,
    0x1032_5476,
    0xc3d2_e1f0,
];

/// Streaming SHA-1 with Slang's in-place finalization behavior.
#[derive(Clone)]
pub struct Sha1 {
    state: [u32; 5],
    buffer: [u8; 64],
    index: usize,
    bits: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self {
            state: SHA1_INITIAL_STATE,
            buffer: [0; 64],
            index: 0,
            bits: 0,
        }
    }
}

impl Sha1 {
    pub fn init(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, input: &[u8]) {
        self.bits = self.bits.wrapping_add((input.len() as u64).wrapping_mul(8));
        self.add_bytes(input);
    }

    pub fn finalize(&mut self) -> Sha1Digest {
        let padding_size = if self.index < 56 {
            56 - self.index
        } else {
            120 - self.index
        };
        let mut padding = [0; 64];
        padding[0] = 0x80;
        self.add_bytes(&padding[..padding_size]);
        self.add_bytes(&self.bits.to_be_bytes());

        let mut bytes = [0; 20];
        for (word, output) in self.state.iter().zip(bytes.chunks_exact_mut(4)) {
            output.copy_from_slice(&word.to_be_bytes());
        }
        Sha1Digest::from_bytes(bytes)
    }

    pub fn compute(input: &[u8]) -> Sha1Digest {
        let mut hash = Self::default();
        hash.update(input);
        hash.finalize()
    }

    fn add_bytes(&mut self, mut input: &[u8]) {
        if self.index != 0 {
            let count = input.len().min(self.buffer.len() - self.index);
            self.buffer[self.index..self.index + count].copy_from_slice(&input[..count]);
            self.index += count;
            if self.index < self.buffer.len() {
                return;
            }
            sha1::compress(&mut self.state, std::slice::from_ref((&self.buffer).into()));
            self.index = 0;
            input = &input[count..];
        }

        let (blocks, remainder) = input.as_chunks::<64>();
        for block in blocks {
            sha1::compress(&mut self.state, std::slice::from_ref(block.into()));
        }
        self.buffer[..remainder.len()].copy_from_slice(remainder);
        self.index = remainder.len();
    }
}

/// Supplies the hash operations used by a digest builder.
pub trait DigestAlgorithm: Default {
    type Output;

    fn update(&mut self, bytes: &[u8]);
    fn finalize(&mut self) -> Self::Output;
}

impl DigestAlgorithm for Sha1 {
    type Output = Sha1Digest;

    fn update(&mut self, bytes: &[u8]) {
        self.update(bytes);
    }

    fn finalize(&mut self) -> Self::Output {
        self.finalize()
    }
}

/// Encodes a scalar with the native object representation used by Slang.
pub trait DigestScalar {
    fn append_to<H: DigestAlgorithm>(&self, builder: &mut DigestBuilder<H>);
}

/// Marks scalars whose object representations can be appended consecutively as a list.
pub trait DigestListElement: DigestScalar {}

macro_rules! scalar {
    ($($kind:ty),* $(,)?) => {$(
        impl DigestScalar for $kind {
            fn append_to<H: DigestAlgorithm>(&self, builder: &mut DigestBuilder<H>) {
                builder.append(&self.to_ne_bytes());
            }
        }
    )*};
}

scalar!(
    u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize, f32, f64
);

macro_rules! list_scalar {
    ($($kind:ty),* $(,)?) => {$(impl DigestListElement for $kind {})*};
}

list_scalar!(
    bool, u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
);

impl DigestScalar for bool {
    fn append_to<H: DigestAlgorithm>(&self, builder: &mut DigestBuilder<H>) {
        builder.append(&[u8::from(*self)]);
    }
}

/// Appends the raw byte, string, scalar, blob, digest, and list inputs used in Slang hashes.
#[derive(Default)]
pub struct DigestBuilder<H: DigestAlgorithm = Sha1> {
    hash: H,
}

impl<H: DigestAlgorithm> DigestBuilder<H> {
    pub fn append(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
    }

    pub fn append_scalar(&mut self, value: impl DigestScalar) {
        value.append_to(self);
    }

    pub fn append_blob(&mut self, blob: &ComPtr<SlangBlob>) {
        if let Some(bytes) = blob.buffer() {
            self.append(bytes);
        }
    }

    pub fn append_digest<const N: usize>(&mut self, digest: &HashDigest<N>) {
        self.append(digest.as_bytes());
    }

    pub fn append_list(&mut self, list: &[impl DigestListElement]) {
        for value in list {
            value.append_to(self);
        }
    }

    pub fn finalize(&mut self) -> H::Output {
        self.hash.finalize()
    }
}
/*
 * This is free and unencumbered software released into the public domain.
 *
 * Anyone is free to copy, modify, publish, use, compile, sell, or
 * distribute this software, either in source code form or as a compiled
 * binary, for any purpose, commercial or non-commercial, and by any
 * means.
 *
 * In jurisdictions that recognize copyright laws, the author or authors
 * of this software dedicate any and all copyright interest in the
 * software to the public domain. We make this dedication for the benefit
 * of the public at large and to the detriment of our heirs and
 * successors. We intend this dedication to be an overt act of
 * relinquishment in perpetuity of all present and future rights to this
 * software under copyright law.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
 * EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
 * MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
 * IN NO EVENT SHALL THE AUTHORS BE LIABLE FOR ANY CLAIM, DAMAGES OR
 * OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
 * ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
 * OTHER DEALINGS IN THE SOFTWARE.
 *
 * For more information, please refer to <http://unlicense.org>
 */
