// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-diagnostics.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::OnceLock;

use crate::{
    char_util,
    core_diagnostics::core_diagnostics_lookup,
    diagnostic_sink::{
        DiagnosticInfo, DiagnosticPosition, DiagnosticSink, DiagnosticsLookup, Emission, Severity,
    },
    include_system::{FAIL, OK, SlangResult},
    name_value::split_delimited,
    rich_diagnostics::{DiagnosticValue, definitions, emit_generated},
};

pub fn diagnostics_lookup() -> &'static DiagnosticsLookup<'static> {
    static LOOKUP: OnceLock<DiagnosticsLookup<'static>> = OnceLock::new();
    LOOKUP.get_or_init(|| {
        let mut lookup = DiagnosticsLookup::default();
        for definition in definitions() {
            lookup.add(&definition.info);
        }
        for &info in core_diagnostics_lookup().diagnostics() {
            if lookup.by_exact_name(info.name).is_none() {
                lookup.add(info);
            }
        }
        lookup.add_alias(b"overlappingBindings", b"parameterBindingsOverlap");
        lookup
    })
}

pub fn find_diagnostic_by_name(name: &[u8]) -> Option<&'static DiagnosticInfo> {
    diagnostics_lookup().by_name(name)
}

fn diagnostic_number(identifier: &[u8]) -> Option<isize> {
    let (negative, digits) = identifier
        .strip_prefix(b"-")
        .map_or((false, identifier), |v| (true, v));
    let (radix, digits) = digits
        .strip_prefix(b"0x")
        .or_else(|| digits.strip_prefix(b"0X"))
        .map_or((10, digits), |hex| (16, hex));
    if !digits.first().copied().is_some_and(|c| {
        if radix == 16 {
            char_util::is_hex_digit(c)
        } else {
            char_util::is_digit(c)
        }
    }) {
        return None;
    }
    let magnitude = usize::from_str_radix(std::str::from_utf8(digits).ok()?, radix).ok()?;
    if negative && magnitude == isize::MIN.unsigned_abs() {
        return Some(isize::MIN);
    }
    let magnitude = isize::try_from(magnitude).ok()?;
    Some(if negative { -magnitude } else { magnitude })
}

/// An absent output sink emits validation diagnostics on the target sink.
pub fn override_diagnostic(
    sink: &mut DiagnosticSink,
    out: Option<&mut DiagnosticSink>,
    identifier: &[u8],
    original_severity: Severity,
    override_severity: Severity,
) -> Emission<SlangResult> {
    let lookup = diagnostics_lookup();
    let diagnose_unknown = |out: &mut DiagnosticSink| {
        emit_generated(
            out,
            b"unknownDiagnosticName",
            &[("diagnosticName", DiagnosticValue::Bytes(identifier))],
        )?;
        Ok(FAIL)
    };
    let (id, diagnostic) = if identifier
        .first()
        .copied()
        .is_some_and(|c| char_util::is_digit(c) || c == b'-')
    {
        let Some(id) = diagnostic_number(identifier) else {
            return diagnose_unknown(out.unwrap_or(sink));
        };
        (id as i32, lookup.by_id(id as i64))
    } else {
        let Some(diagnostic) = lookup.by_name(identifier) else {
            return diagnose_unknown(out.unwrap_or(sink));
        };
        (diagnostic.id, Some(diagnostic))
    };
    if diagnostic.is_some_and(|info| {
        original_severity != Severity::DISABLE && info.severity != original_severity
    }) {
        return diagnose_unknown(out.unwrap_or(sink));
    }
    sink.override_diagnostic_severity(id, override_severity, diagnostic);
    Ok(OK)
}

pub fn override_diagnostics(
    sink: &mut DiagnosticSink,
    mut out: Option<&mut DiagnosticSink>,
    identifiers: &[u8],
    original_severity: Severity,
    override_severity: Severity,
) -> Emission<SlangResult> {
    for identifier in split_delimited(identifiers, b',') {
        let result = override_diagnostic(
            sink,
            out.as_deref_mut(),
            identifier,
            original_severity,
            override_severity,
        )?;
        if result < 0 {
            return Ok(result);
        }
    }
    Ok(OK)
}

#[track_caller]
fn compiler_note(sink: &mut DiagnosticSink, kind: &str) -> Emission<()> {
    if cfg!(debug_assertions) {
        let caller = std::panic::Location::caller();
        let message = format!(
            "note: {kind} triggered at {}:{}\n",
            caller.file(),
            caller.line()
        );
        sink.diagnose_raw(Severity::NOTE, message.as_bytes())?;
    }
    Ok(())
}

#[track_caller]
pub fn internal_compiler_error(
    sink: &mut DiagnosticSink,
    position: &(impl DiagnosticPosition + ?Sized),
) -> Emission {
    compiler_note(sink, "internal error")?;
    emit_generated(
        sink,
        b"internalCompilerError",
        &[(
            "location",
            DiagnosticValue::Location(position.diagnostic_pos()),
        )],
    )
}

#[track_caller]
pub fn unimplemented(
    sink: &mut DiagnosticSink,
    position: &(impl DiagnosticPosition + ?Sized),
    feature: &[u8],
) -> Emission {
    compiler_note(sink, "unimplemented")?;
    emit_generated(
        sink,
        b"unimplemented",
        &[
            ("feature", DiagnosticValue::Bytes(feature)),
            (
                "location",
                DiagnosticValue::Location(position.diagnostic_pos()),
            ),
        ],
    )
}

pub fn unexpected(
    sink: &mut DiagnosticSink,
    position: &(impl DiagnosticPosition + ?Sized),
    message: &[u8],
) -> Emission {
    emit_generated(
        sink,
        b"unexpected",
        &[
            ("message", DiagnosticValue::Bytes(message)),
            (
                "location",
                DiagnosticValue::Location(position.diagnostic_pos()),
            ),
        ],
    )
}
