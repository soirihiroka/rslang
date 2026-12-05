// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-json-diagnostics.{h,cpp} and
// slang-json-diagnostic-defs.h at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::OnceLock;

use crate::{
    core_diagnostics::catalog,
    diagnostic_sink::{DiagnosticInfo, DiagnosticsLookup, Severity, WarningLevel},
};

catalog! {
    UNEXPECTED_CHARACTER, 20000, ERROR, b"unexpectedCharacter", b"unexpected character '$0'";
    END_OF_FILE_IN_LITERAL, 20001, ERROR, b"endOfFileInLiteral", b"end of file in literal";
    NEWLINE_IN_LITERAL, 20002, ERROR, b"newlineInLiteral", b"newline in literal";
    END_OF_FILE_IN_COMMENT, 20003, ERROR, b"endOfFileInComment", b"end of file in comment";
    EXPECTING_A_HEX_DIGIT, 20004, ERROR, b"expectingAHexDigit", b"expecting a hex digit";
    EXPECTING_A_DIGIT, 20005, ERROR, b"expectingADigit", b"expecting a digit";
    EXPECTING_VALUE_NAME, 20006, ERROR, b"expectingValueName", b"expecting value name [null, true, false]";
    UNEXPECTED_TOKEN_EXPECTED_TOKEN_TYPE, 20007, ERROR, b"unexpectedTokenExpectedTokenType", b"unexpected '$0', expected '$1'";
    UNEXPECTED_TOKEN, 20008, ERROR, b"unexpectedToken", b"unexpected '$0'";
    UNABLE_TO_CONVERT_FIELD, 20009, ERROR, b"unableToConvertField", b"unable to convert field '$0' in type '$1'";
    FIELD_NOT_FOUND, 20010, ERROR, b"fieldNotFound", b"field '$0' not found in type '$1'";
    FIELD_NOT_DEFINED_ON_TYPE, 20011, ERROR, b"fieldNotDefinedOnType", b"field '$0' not defined on type '$1'";
    FIELD_REQUIRED_ON_TYPE, 20011, ERROR, b"fieldRequiredOnType", b"field '$0' required on '$1'";
    TOO_MANY_ELEMENTS_FOR_ARRAY, 20012, ERROR, b"tooManyElementsForArray", b"too many elements ($0) for array array. Max allowed is $1";
    ARGS_ARE_INVALID, 30000, ERROR, b"argsAreInvalid", b"Args for '%0' are invalid";
}

pub fn json_diagnostics_lookup() -> &'static DiagnosticsLookup<'static> {
    static LOOKUP: OnceLock<DiagnosticsLookup<'static>> = OnceLock::new();
    LOOKUP.get_or_init(|| {
        let mut lookup = DiagnosticsLookup::default();
        lookup.add_all(ALL);
        lookup
    })
}
