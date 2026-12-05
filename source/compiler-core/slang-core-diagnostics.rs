// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-core-diagnostics.{h,cpp} and the associated
// slang-{misc,lexer}-diagnostic-defs.h catalogs at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::OnceLock;

use crate::diagnostic_sink::DiagnosticsLookup;

macro_rules! catalog {
    ($($constant:ident, $id:literal, $severity:ident, $name:literal, $format:literal;)+) => {
        $(
            pub static $constant: DiagnosticInfo = DiagnosticInfo {
                id: $id,
                severity: Severity::$severity,
                name: $name,
                message_format: $format,
                level: WarningLevel::DEFAULT,
            };
        )+

        pub static ALL: &[&DiagnosticInfo] = &[$(&$constant),+];
    };
}

pub(crate) use catalog;

pub mod misc {
    use crate::diagnostic_sink::{DiagnosticInfo, Severity, WarningLevel};

    catalog! {
        SEE_TOKEN_PASTE_LOCATION, -1, NOTE, b"seeTokenPasteLocation", b"see token pasted location";
        DOWNSTREAM_NAME_NOT_KNOWN, 100000, ERROR, b"downstreamNameNotKnown", b"downstream tool name not known, allowed names are $0";
        EXPECTED_ARGUMENT_FOR_OPTION, 100001, ERROR, b"expectedArgumentForOption", b"expected an argument for command-line option '$0'";
        UNBALANCED_DOWNSTREAM_ARGUMENTS, 100002, ERROR, b"unbalancedDownstreamArguments", b"unbalanced downstream arguments";
        CLOSE_OF_UNOPEN_DOWNSTREAM_ARGS, 100003, ERROR, b"closeOfUnopenDownstreamArgs", b"close of an unopen downstream argument scope";
        DOWNSTREAM_TOOL_NAME_NOT_DEFINED, 100004, ERROR, b"downstreamToolNameNotDefined", b"downstream tool name not defined";
        INVALID_ARGUMENT_FOR_OPTION, 100005, ERROR, b"invalidArgumentForOption", b"invalid argument format for command-line option '$0'";
        NOTE_LOCATION_OF_INTERNAL_ERROR, 99999, NOTE, b"noteLocationOfInternalError", b"an internal error threw an exception while working on code near this location";
        SPIRV_CORE_GRAMMAR_JSON_PARSE_FAILURE, 29104, ERROR, b"spirvCoreGrammarJSONParseFailure", b"unexpected JSON in spirv core grammar file: $0";
    }
}

pub mod lexer {
    use crate::diagnostic_sink::{DiagnosticInfo, Severity, WarningLevel};

    catalog! {
        ILLEGAL_CHARACTER_PRINT, 10000, ERROR, b"illegalCharacterPrint", b"illegal character '$0'";
        ILLEGAL_CHARACTER_HEX, 10000, ERROR, b"illegalCharacterHex", b"illegal character (0x$0)";
        ILLEGAL_CHARACTER_LITERAL, 10001, ERROR, b"illegalCharacterLiteral", b"illegal character literal";
        OCTAL_LITERAL, 10002, WARNING, b"octalLiteral", b"'0' prefix indicates octal literal";
        INVALID_DIGIT_FOR_BASE, 10003, ERROR, b"invalidDigitForBase", b"invalid digit for base-$1 literal: '$0'";
        END_OF_FILE_IN_LITERAL, 10004, ERROR, b"endOfFileInLiteral", b"end of file in literal";
        NEWLINE_IN_LITERAL, 10005, ERROR, b"newlineInLiteral", b"newline in literal";
        INVALID_UTF8_BYTE_SEQUENCE, 10006, ERROR, b"invalidUtf8ByteSequence", b"invalid UTF-8 byte sequence: $0";
        INVALID_STRING_ESCAPE, 10007, ERROR, b"invalidStringEscape", b"invalid string escape: '$0'";
        INVALID_UNICODE_STRING_ESCAPE, 10008, ERROR, b"invalidUnicodeStringEscape", b"invalid string escape: \\$0 must be followed by $1 hex digits";
        OUT_OF_RANGE_CODE_UNIT, 10009, ERROR, b"outOfRangeCodeUnit", b"invalid string escape: code unit $0 (0x$1) is out of range";
        QUOTE_CANNOT_BE_DELIMITER, 10010, ERROR, b"quoteCannotBeDelimiter", b"'\"' encountered before '(' in raw string literal. '\"' cannot be a part of a delimiter.";
        UNEXPECTED_END_OF_INPUT, 10011, ERROR, b"unexpectedEndOfInput", b"unexpected end of input";
        INTEGER_LITERAL_TOO_LARGE_FOR_ANY_TYPE, 10012, ERROR, b"integerLiteralTooLargeForAnyType", b"integer literal is too large to be represented in any integer type";
        OUT_OF_RANGE_CODE_POINT_FOR_UTF8, 10013, ERROR, b"outOfRangeCodePointForUtf8", b"invalid string escape: Unicode code point $0 (0x$1) cannot be encoded as UTF-8";
    }
}

pub fn core_diagnostics_lookup() -> &'static DiagnosticsLookup<'static> {
    static LOOKUP: OnceLock<DiagnosticsLookup<'static>> = OnceLock::new();
    LOOKUP.get_or_init(|| {
        let mut lookup = DiagnosticsLookup::default();
        lookup.add_all(misc::ALL);
        lookup.add_all(lexer::ALL);
        lookup
    })
}
