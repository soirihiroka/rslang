// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-diagnostic-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_associated_impl::{ArtifactDiagnostic, DiagnosticStore, Severity, Stage},
    char_util::is_alpha,
    include_system::{FAIL, OK, SlangResult},
    slang_string::UnownedStringSlice,
    slice_allocator::SliceAllocator,
    string_util::{lines, parse_int, split, split_into},
};

pub fn severity_text(severity: Severity) -> &'static [u8] {
    match severity {
        Severity::Info => b"Info",
        Severity::Warning => b"Warning",
        Severity::Error => b"Error",
        _ => b"Unknown",
    }
}
fn trim(bytes: &[u8]) -> &[u8] {
    UnownedStringSlice::from(bytes).trim().bytes()
}

pub fn split_path_location<'a>(
    allocator: &'a SliceAllocator,
    path: &[u8],
    out: &mut ArtifactDiagnostic<'a>,
) -> SlangResult {
    let Some(start) = path.iter().rposition(|&b| b == b'(') else {
        out.file_path = allocator.allocate(path);
        return OK;
    };
    out.file_path = allocator.allocate(trim(&path[..start]));
    let tail = &path[start + 1..];
    if let Some(end) = tail.iter().position(|&b| b == b')') {
        let mut fields = [b"".as_slice(); 2];
        out.location.line = if split_into(&tail[..end], b',', &mut fields) == 0 {
            0
        } else if let Some(line) = parse_int(fields[0]) {
            line
        } else {
            return FAIL;
        };
    }
    OK
}

/// Retain the colon and whitespace of a drive-qualified path in a single slice.
pub fn split_colon_delimited_line(line: &[u8], path_index: usize) -> Vec<&[u8]> {
    let mut fields: Vec<_> = split(line, b':').collect();
    if let Some(&path) = fields.get(path_index)
        && let [drive] = trim(path)
        && is_alpha(*drive)
        && let Some(next) = fields.get(path_index + 1)
    {
        let start = path.as_ptr().addr() - line.as_ptr().addr();
        fields[path_index] = &line[start..start + path.len() + 1 + next.len()];
        fields.remove(path_index + 1);
    }
    fields
}

pub fn maybe_add_note(line: &[u8], out: &mut impl DiagnosticStore) {
    if trim(line).is_empty() || out.count() == 0 {
        return;
    }
    let mut bytes = line.to_vec();
    bytes.push(0);
    out.add(ArtifactDiagnostic {
        severity: Severity::Info,
        text: crate::slice_allocator::TerminatedCharSlice::new(&bytes),
        ..Default::default()
    });
}

pub fn parse_colon_delimited_diagnostics<'a>(
    allocator: &'a SliceAllocator,
    text: &[u8],
    path_index: usize,
    mut parse: impl FnMut(
        &'a SliceAllocator,
        &[u8],
        &mut Vec<&[u8]>,
        &mut ArtifactDiagnostic<'a>,
    ) -> SlangResult,
    diagnostics: &mut impl DiagnosticStore,
) -> SlangResult {
    for line in lines(text) {
        let mut fields = split_colon_delimited_line(line, path_index);
        let mut diagnostic = ArtifactDiagnostic {
            severity: Severity::Error,
            stage: Stage::Compile,
            ..Default::default()
        };
        if parse(allocator, line, &mut fields, &mut diagnostic) >= 0 {
            diagnostics.add(diagnostic);
        } else {
            maybe_add_note(line, diagnostics);
        }
    }
    OK
}
