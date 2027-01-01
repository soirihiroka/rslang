// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-entry-point-decorations.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrDiagnosticError, IrError, IrModule},
    ir_entry_point_pass::entry_point_info,
    ir_insts_info::IrOp,
    ir_layout::{is_cuda_target, is_metal_target},
    ir_missing_return::{is_khronos_target, is_wgpu_target},
    profile::{Stage, stage_name},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
    source_loc::c_string_prefix,
    type_text_util::{compile_target as target, compile_target_name},
};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[repr(i32)]
pub enum OutputTopologyType {
    Unknown = 0,
    Point,
    Line,
    Triangle,
    TriangleCW,
    TriangleCCW,
}

pub fn convert_output_topology_string_to_enum(name: &[u8]) -> OutputTopologyType {
    use OutputTopologyType::*;
    // Slang compares the lowercased String with strcmp.
    let name = c_string_prefix(name);
    [
        (b"point".as_slice(), Point),
        (b"line", Line),
        (b"triangle", Triangle),
        (b"triangle_cw", TriangleCW),
        (b"triangle_ccw", TriangleCCW),
    ]
    .into_iter()
    .find_map(|(text, kind)| name.eq_ignore_ascii_case(text).then_some(kind))
    .unwrap_or(Unknown)
}

struct Check<'a> {
    m: &'a IrModule,
    sink: &'a mut DiagnosticSink,
    target: i32,
}

impl Check<'_> {
    fn wave(&mut self, f: InstId, decor: InstId) -> Result<(), IrDiagnosticError> {
        const CUDA_WARP_SIZE: isize = 32;
        let inst = self.m.require(decor)?;
        let target = ("target", Value::Bytes(compile_target_name(self.target)));
        let loc = ("location", Value::Location(inst.source_loc));
        // Metal drops the attribute even if its argument is still a link-time expression.
        if is_metal_target(self.target) {
            emit_generated(self.sink, b"waveSizeUnsupportedOnTarget", &[target, loc])?;
            return Ok(());
        }
        let Some(wave) = self.m.int_literal_value(inst.checked_operand(0)?)? else {
            return Ok(());
        };
        let wave = wave as isize;
        let size = ("waveSize", Value::Integer(i64::from(wave as i32)));
        if is_cuda_target(self.target) {
            if wave != CUDA_WARP_SIZE {
                emit_generated(
                    self.sink,
                    b"waveSizeMismatchOnTarget",
                    &[
                        size,
                        target,
                        ("targetWaveSize", Value::Integer(CUDA_WARP_SIZE as i64)),
                        loc,
                    ],
                )?;
            }
        } else if is_wgpu_target(self.target) {
            let mut x = 1;
            if let Some(threads) = self
                .m
                .find_decoration_matching(f, |op| op.main_op() == IrOp::NumThreadsDecoration)?
            {
                let Some(literal) = self
                    .m
                    .int_literal_value(self.m.require(threads)?.checked_operand(0)?)?
                else {
                    return Ok(());
                };
                x = literal as isize;
            }
            if x.checked_rem(wave).ok_or(IrError::InvalidOperand)? != 0 {
                emit_generated(
                    self.sink,
                    b"waveSizeNotDivisorOfWorkgroupX",
                    &[
                        ("workgroupSizeX", Value::Integer(i64::from(x as i32))),
                        size,
                        target,
                        loc,
                    ],
                )?;
            }
        }
        Ok(())
    }

    fn topology(&mut self, stage: Stage, decor: InstId) -> Result<(), IrDiagnosticError> {
        use OutputTopologyType::*;
        let inst = self.m.require(decor)?;
        let value = self.m.int_value(inst.required_operand(1)?)? as i32;
        let valid = |allowed: &[OutputTopologyType]| {
            allowed.iter().any(|&topology| topology as i32 == value)
        };
        let loc = ("location", Value::Location(inst.source_loc));
        let topology = || self.m.string_value(inst.required_operand(0)?);
        if matches!(stage, Stage::Domain | Stage::Hull) {
            if !valid(&[Point, Line, TriangleCW, TriangleCCW]) {
                emit_generated(
                    self.sink,
                    b"invalidStageOutputTopology",
                    &[
                        ("topology", Value::Bytes(topology()?)),
                        (
                            "stage",
                            Value::Bytes(stage_name(stage).unwrap_or(b"unknown")),
                        ),
                        (
                            "validTopologies",
                            Value::Bytes(b"'point', 'line', 'triangle_cw', 'triangle_ccw'"),
                        ),
                        loc,
                    ],
                )?;
            }
        } else if stage == Stage::Mesh {
            let allowed: &[u8] = if is_khronos_target(self.target) || is_metal_target(self.target) {
                if valid(&[Point, Line, Triangle]) {
                    return Ok(());
                }
                b"'point', 'line', 'triangle'"
            } else if self.target == target::HLSL {
                if valid(&[Line, Triangle]) {
                    return Ok(());
                }
                b"'line', 'triangle'"
            } else {
                return Err(IrError::InvalidPayload.into());
            };
            emit_generated(
                self.sink,
                b"invalidMeshStageOutputTopology",
                &[
                    ("topology", Value::Bytes(topology()?)),
                    ("target", Value::Bytes(compile_target_name(self.target))),
                    ("validTopologies", Value::Bytes(allowed)),
                    loc,
                ],
            )?;
        }
        Ok(())
    }
}

/// Check the lowered attribute at its own source location, before constant folding.
pub fn check_entry_point_decorations(
    m: &IrModule,
    target: i32,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut check = Check { m, target, sink };
    for id in m.children(m.root())? {
        let Some(entry) = entry_point_info(m, id)? else {
            continue;
        };
        let stage = m
            .entry_point_profile(entry.func)?
            .ok_or(IrError::InvalidPayload)?
            .stage();
        for decor in m.decorations(entry.func)? {
            let Some(id) = m.match_id_through_attributed_type(Some(decor), |op| {
                matches!(
                    op.main_op(),
                    IrOp::OutputTopologyDecoration
                        | IrOp::PostDepthCoverageDecoration
                        | IrOp::WaveSizeDecoration
                )
            })?
            else {
                continue;
            };
            match m.require(id)?.op().main_op() {
                IrOp::OutputTopologyDecoration => check.topology(stage, id)?,
                IrOp::PostDepthCoverageDecoration if !is_khronos_target(target) => {
                    emit_generated(
                        check.sink,
                        b"postDepthCoverageTargetNotSupported",
                        &[
                            ("target", Value::Bytes(compile_target_name(target))),
                            ("location", Value::Location(m.require(id)?.source_loc)),
                        ],
                    )?;
                }
                IrOp::WaveSizeDecoration => check.wave(entry.func, id)?,
                _ => {}
            }
        }
    }
    Ok(())
}
