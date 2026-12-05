// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-semantic-version.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::fmt;

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct SemanticVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidVersion;

impl SemanticVersion {
    pub const fn new(major: i32, minor: i32, patch: i32) -> Self {
        Self {
            major: major as u16,
            minor: minor as u16,
            patch: patch as u32,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set(&mut self, major: i32, minor: i32, patch: i32) {
        assert!(major >= 0 && minor >= 0 && patch >= 0);
        *self = Self::new(major, minor, patch);
    }

    pub const fn is_set(self) -> bool {
        self.raw_value() != 0
    }

    pub const fn raw_value(self) -> u64 {
        (self.major as u64) << 48 | (self.minor as u64) << 32 | self.patch as u64
    }

    pub const fn from_raw(raw: u64) -> Self {
        Self {
            major: (raw >> 48) as u16,
            minor: (raw >> 32) as u16,
            patch: raw as u32,
        }
    }

    pub fn set_raw_value(&mut self, raw: u64) {
        *self = Self::from_raw(raw);
    }

    /// Pinned Slang's numeric hash for this in-process key.
    pub fn hash_code(self) -> u64 {
        let product = u128::from(self.raw_value()) * 0x9e37_79b9_7f4a_7c15;
        (product as u64) ^ ((product >> 64) as u64)
    }

    pub fn parse(bytes: &[u8], out: &mut Self) -> Result<(), InvalidVersion> {
        Self::parse_with_separator(bytes, b'.', out)
    }

    pub fn parse_with_separator(
        bytes: &[u8],
        separator: u8,
        out: &mut Self,
    ) -> Result<(), InvalidVersion> {
        out.reset();
        if bytes.is_empty() {
            return Err(InvalidVersion);
        }
        let mut values = [0i32; 3];
        for (index, chunk) in bytes.split_inclusive(|&byte| byte == separator).enumerate() {
            let (value, terminated) = match chunk.strip_suffix(&[separator]) {
                Some(value) => (value, true),
                None => (chunk, false),
            };
            if index >= values.len() || (index == 2 && terminated) {
                return Err(InvalidVersion);
            }
            let number = parse_version_number(value).ok_or(InvalidVersion)?;
            let max = if index == 2 {
                i32::MAX
            } else {
                u16::MAX.into()
            };
            if !(0..=max).contains(&number) {
                return Err(InvalidVersion);
            }
            values[index] = number;
        }
        *out = Self::new(values[0], values[1], values[2]);
        Ok(())
    }

    pub fn earliest(versions: &[Self]) -> Self {
        versions.iter().min().copied().unwrap_or_default()
    }

    pub fn latest(versions: &[Self]) -> Self {
        versions.iter().max().copied().unwrap_or_default()
    }

    pub const fn is_backwards_compatible_with(self, other: Self) -> bool {
        self.major == other.major && self.minor >= other.minor
    }
}

fn parse_version_number(bytes: &[u8]) -> Option<i32> {
    let (negative, digits) = match bytes.first() {
        Some(b'+') => (false, &bytes[1..]),
        Some(b'-') => (true, &bytes[1..]),
        _ => (false, bytes),
    };
    let (base, digits) = digits
        .strip_prefix(b"0x")
        .or_else(|| digits.strip_prefix(b"0X"))
        .map_or((10, digits), |hex| (16, hex));
    if digits
        .first()
        .is_some_and(|byte| matches!(byte, b'+' | b'-'))
    {
        return None;
    }
    let number = i32::from_str_radix(std::str::from_utf8(digits).ok()?, base).ok()?;
    Some(if negative { -number } else { number })
}

impl fmt::Display for SemanticVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)?;
        if self.patch != 0 {
            write!(formatter, ".{}", self.patch)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum MatchKind {
    #[default]
    Unknown,
    Past,
    Future,
    Major,
    MajorMinor,
    MajorMinorPatch,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MatchSemanticVersion {
    pub kind: MatchKind,
    pub version: SemanticVersion,
}

impl MatchSemanticVersion {
    pub const fn new(kind: MatchKind, version: SemanticVersion) -> Self {
        Self { kind, version }
    }

    pub const fn future() -> Self {
        Self::new(MatchKind::Future, SemanticVersion::new(0, 0, 0))
    }

    pub const fn has_complete_version(self) -> bool {
        matches!(self.kind, MatchKind::MajorMinorPatch)
    }

    pub const fn has_version(self) -> bool {
        matches!(
            self.kind,
            MatchKind::Major | MatchKind::MajorMinor | MatchKind::MajorMinorPatch
        )
    }

    pub fn set_major(&mut self, major: isize) {
        *self = Self::new(MatchKind::Major, SemanticVersion::new(major as i32, 0, 0));
    }

    pub fn set_major_minor(&mut self, major: isize, minor: isize) {
        *self = Self::new(
            MatchKind::MajorMinor,
            SemanticVersion::new(major as i32, minor as i32, 0),
        );
    }

    pub fn set_complete(&mut self, major: isize, minor: isize, patch: isize) {
        *self = Self::new(
            MatchKind::MajorMinorPatch,
            SemanticVersion::new(major as i32, minor as i32, patch as i32),
        );
    }

    pub fn find_any_best(self, versions: &[SemanticVersion]) -> SemanticVersion {
        use MatchKind::*;
        match versions {
            [] => return SemanticVersion::default(),
            [only] => return *only,
            _ => {}
        }
        let version = self.version;
        let major = i32::from(version.major);
        let minor = i32::from(version.minor);
        let (start, end) = match self.kind {
            Past => return SemanticVersion::earliest(versions),
            Unknown | Future => return SemanticVersion::latest(versions),
            Major => (
                SemanticVersion::new(major, 0, 0),
                SemanticVersion::new(major + 1, 0, 0),
            ),
            MajorMinor => (
                SemanticVersion::new(major, minor, 0),
                SemanticVersion::new(major, minor + 1, 0),
            ),
            MajorMinorPatch => (
                version,
                SemanticVersion {
                    patch: version.patch.wrapping_add(1),
                    ..version
                },
            ),
        };
        let mut sorted = versions.to_vec();
        sorted.sort_unstable();
        let start_index = sorted.partition_point(|version| *version < start);
        let end_index =
            start_index + sorted[start_index..].partition_point(|version| *version < end);
        if start_index < end_index {
            sorted[end_index - 1]
        } else if let Some(&next) = sorted.get(end_index) {
            next
        } else {
            sorted[start_index - 1]
        }
    }
}

impl fmt::Display for MatchSemanticVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        use MatchKind::*;
        match self.kind {
            Unknown => formatter.write_str("unknown"),
            Past => formatter.write_str("past"),
            Future => formatter.write_str("future"),
            Major => write!(formatter, "{}", self.version.major),
            MajorMinor => write!(formatter, "{}.{}", self.version.major, self.version.minor),
            MajorMinorPatch => fmt::Display::fmt(&self.version, formatter),
        }
    }
}
