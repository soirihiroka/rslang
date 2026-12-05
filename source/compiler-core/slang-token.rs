// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-token.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

//! Token kinds, spellings, and flags used by the lexer.

macro_rules! define_token_types {
    ($($name:ident => $description:expr),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        #[repr(u8)]
        pub enum TokenType {
            $($name),+
        }

        impl TokenType {
            pub const ALL: &[Self] = &[$(Self::$name),+];

            pub const fn description(self) -> &'static str {
                match self {
                    $(Self::$name => $description),+
                }
            }
        }
    };
}

include!("slang-token-defs.rs");

pub type TokenFlags = u8;

pub const AT_START_OF_LINE: TokenFlags = 1 << 0;
pub const AFTER_WHITESPACE: TokenFlags = 1 << 1;
pub const SCRUBBING_NEEDED: TokenFlags = 1 << 2;
pub const NAME: TokenFlags = 1 << 3;
