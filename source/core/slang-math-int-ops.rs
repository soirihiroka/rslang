// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-math-int-ops.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::fmt;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct MathIntType {
    width: u8,
    signed: bool,
}

impl MathIntType {
    pub const NULL: Self = Self::new(0, false);
    pub const BOOL: Self = Self::new(1, false);
    pub const INT8: Self = Self::new(8, true);
    pub const INT16: Self = Self::new(16, true);
    pub const INT32: Self = Self::new(32, true);
    pub const INT64: Self = Self::new(64, true);
    pub const UINT8: Self = Self::new(8, false);
    pub const UINT16: Self = Self::new(16, false);
    pub const UINT32: Self = Self::new(32, false);
    pub const UINT64: Self = Self::new(64, false);

    pub const fn new(width: u8, signed: bool) -> Self {
        assert!(width <= 64);
        Self { width, signed }
    }
    pub const fn width(self) -> u8 {
        self.width
    }
    pub const fn is_signed(self) -> bool {
        self.signed
    }
    fn min(self) -> i128 {
        if self.signed && self.width > 0 {
            -(1i128 << (self.width - 1))
        } else {
            0
        }
    }
    fn max(self) -> i128 {
        if self.signed && self.width > 0 {
            -self.min() - 1
        } else {
            (1i128 << self.width) - 1
        }
    }
    fn contains(self, value: i128) -> bool {
        (self.min()..=self.max()).contains(&value)
    }
}

/// Values carry the normalized two's-complement bits of the original type.
/// Signed narrow integers are sign extended even when read as unsigned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct MathIntValue {
    raw: u64,
    ty: MathIntType,
}

impl MathIntValue {
    pub fn new(ty: MathIntType, value: impl Into<i128>) -> Self {
        let raw = value.into() as u64;
        let raw = match ty.width {
            0 => 0,
            64 => raw,
            width => {
                let shift = 64 - width;
                if ty.signed {
                    (((raw << shift) as i64) >> shift) as u64
                } else {
                    (raw << shift) >> shift
                }
            }
        };
        Self { raw, ty }
    }
    pub fn set_value(&mut self, ty: MathIntType, value: impl Into<i128>) {
        *self = Self::new(ty, value);
    }
    pub fn unsigned_value(self) -> u64 {
        self.raw
    }
    pub fn signed_value(self) -> i64 {
        self.raw as i64
    }
    pub fn ty(self) -> MathIntType {
        self.ty
    }
    pub fn has_value(self) -> bool {
        self.ty.width > 0
    }
    pub fn is_zero(self) -> bool {
        self.raw == 0
    }
    pub fn is_negative(self) -> bool {
        self.ty.signed && self.signed_value() < 0
    }
    pub fn is_positive(self) -> bool {
        !self.is_zero() && !self.is_negative()
    }

    // i128 holds every normalized operand, including UINT64_MAX.
    fn extended(self) -> i128 {
        if self.ty.signed {
            i128::from(self.signed_value())
        } else {
            i128::from(self.raw)
        }
    }
}

impl fmt::Display for MathIntValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ty == MathIntType::BOOL {
            return write!(f, "{}", !self.is_zero());
        }
        let n = self.extended();
        let width = self.ty.width;
        if matches!(width, 32 | 64) {
            write!(f, "{n}")?;
            if !self.ty.signed {
                f.write_str("U")?;
            }
            if width == 64 {
                f.write_str("LL")?;
            }
            Ok(())
        } else {
            if !self.ty.signed {
                f.write_str("u")?;
            }
            write!(f, "int{width}_t({n})")
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MathIntResult {
    pub value: MathIntValue,
    pub flags: u32,
}

impl MathIntResult {
    pub const UNDEFINED: u32 = 1;
    pub const OVERFLOW: u32 = 2;
    pub const TARGET_DEFINED: u32 = 4;
}

use MathIntResult as Result;
use MathIntType as Type;
use MathIntValue as Value;

pub enum MathIntOps {}

impl MathIntOps {
    pub fn construct_result(ty: Type, value: impl Into<i128>, flags: u32) -> Result {
        Result {
            value: Value::new(ty, value),
            flags,
        }
    }

    pub fn construct_bool_result(value: bool) -> Result {
        Self::construct_result(Type::BOOL, u8::from(value), 0)
    }

    fn checked(ty: Type, value: i128) -> Result {
        let flags = if ty.contains(value) {
            0
        } else {
            Result::OVERFLOW
        };
        Self::construct_result(ty, value, flags)
    }

    pub fn convert_float_value(ty: Type, value: f64) -> Result {
        assert!(ty.width > 0);
        if value.is_nan() {
            return Self::construct_result(ty, 0, Result::TARGET_DEFINED);
        }
        if ty.width == 1 {
            return Self::construct_bool_result(value != 0.0);
        }
        let n = value.trunc();
        // An exclusive limit avoids rounding the maximum uint64_t to 2^64.
        if n >= ty.min() as f64 && n < (ty.max() + 1) as f64 {
            Self::construct_result(ty, n as i128, 0)
        } else {
            Self::construct_result(ty, 0, Result::TARGET_DEFINED)
        }
    }

    pub fn cast(ty: Type, a: Value) -> Result {
        Self::checked(ty, a.extended())
    }
    pub fn cast_to_bool(a: Value) -> Result {
        Self::construct_bool_result(!a.is_zero())
    }
    pub fn comp_eql(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() == b.extended())
    }
    pub fn comp_neq(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() != b.extended())
    }
    pub fn comp_geq(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() >= b.extended())
    }
    pub fn comp_leq(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() <= b.extended())
    }
    pub fn comp_greater(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() > b.extended())
    }
    pub fn comp_less(a: Value, b: Value) -> Result {
        Self::construct_bool_result(a.extended() < b.extended())
    }

    pub fn add(ty: Type, a: Value, b: Value) -> Result {
        Self::checked(ty, a.extended() + b.extended())
    }
    pub fn sub(ty: Type, a: Value, b: Value) -> Result {
        Self::checked(ty, a.extended() - b.extended())
    }
    pub fn mul(ty: Type, a: Value, b: Value) -> Result {
        // A product of two unsigned 64-bit values can exceed i128::MAX.
        // Its low bits still give the wrapped value for every result width.
        let (product, overflow) = a.extended().overflowing_mul(b.extended());
        if overflow {
            Self::construct_result(ty, product, Result::OVERFLOW)
        } else {
            Self::checked(ty, product)
        }
    }
    pub fn div(ty: Type, a: Value, b: Value) -> Result {
        if b.is_zero() {
            return Self::construct_result(ty, ty.max(), Result::UNDEFINED);
        }
        let mut result = Self::checked(ty, a.extended() / b.extended());
        if result.flags & Result::OVERFLOW != 0 {
            result.flags |= Result::TARGET_DEFINED;
        }
        result
    }
    pub fn rem(ty: Type, a: Value, b: Value) -> Result {
        if b.is_zero() {
            return Self::construct_result(ty, 0, Result::UNDEFINED);
        }
        let mut result = Self::checked(ty, a.extended() % b.extended());
        // INT_MIN % -1 is zero, but the associated division is target-defined.
        result.flags |= Self::div(ty, a, b).flags & Result::TARGET_DEFINED;
        result
    }
    pub fn neg(ty: Type, a: Value) -> Result {
        Self::checked(ty, -a.extended())
    }

    pub fn bitwise_and(ty: Type, a: Value, b: Value) -> Result {
        Self::construct_result(ty, a.raw & b.raw, 0)
    }
    pub fn bitwise_or(ty: Type, a: Value, b: Value) -> Result {
        Self::construct_result(ty, a.raw | b.raw, 0)
    }
    pub fn bitwise_xor(ty: Type, a: Value, b: Value) -> Result {
        Self::construct_result(ty, a.raw ^ b.raw, 0)
    }
    pub fn bitwise_not(ty: Type, a: Value) -> Result {
        Self::construct_result(ty, !a.raw, 0)
    }

    fn shift(ty: Type, b: Value) -> (u64, u32) {
        let width = u64::from(ty.width);
        let flags = if b.raw >= width {
            Result::TARGET_DEFINED
        } else {
            0
        };
        (b.raw.checked_rem(width).unwrap_or(0), flags)
    }
    pub fn lsh(ty: Type, a: Value, b: Value) -> Result {
        let (amount, flags) = Self::shift(ty, b);
        Self::construct_result(ty, a.raw << amount, flags)
    }
    pub fn rsh(ty: Type, a: Value, b: Value) -> Result {
        let (amount, flags) = Self::shift(ty, b);
        Self::construct_result(ty, a.extended() >> amount, flags)
    }
    pub fn logical_not(a: Value) -> Result {
        Self::construct_bool_result(a.is_zero())
    }
    pub fn logical_or(a: Value, b: Value) -> Result {
        Self::construct_bool_result(!a.is_zero() || !b.is_zero())
    }
    pub fn logical_and(a: Value, b: Value) -> Result {
        Self::construct_bool_result(!a.is_zero() && !b.is_zero())
    }
    pub fn ternary_conditional(a: Value, b: Value, c: Value) -> Result {
        Result {
            value: if a.is_zero() { c } else { b },
            flags: 0,
        }
    }
}
