// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-result-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_any_value_marshalling::any_value_size_in_builder,
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
};
use indexmap::IndexMap;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct LoweredResult {
    structure: InstId,
    tag: InstId,
    tag_key: InstId,
    value: Option<InstId>,
    error: InstId,
    payload: InstId,
    payload_key: InstId,
}

struct Context {
    target: LayoutTarget,
    // Producers can already have their lowered type when processing a consumer.
    types: IndexMap<InstId, LoweredResult>,
    originals: HashMap<InstId, InstId>,
}

impl Context {
    fn lower(&mut self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<LoweredResult, IrError> {
        let ty = self.originals.get(&ty).copied().unwrap_or(ty);
        if let Some(&known) = self.types.get(&ty) {
            return Ok(known);
        }
        let node = b.module().require(ty)?;
        if node.op() != IrOp::ResultType {
            return Err(IrError::InvalidOperand);
        }
        let value = node.required_operand(0)?;
        let error = node.required_operand(1)?;
        let structure = b.create_struct_type()?;
        b.add_name_hint_decoration(structure, b"ResultType")?;
        let tag = b.get_type(IrOp::BoolType, &[])?;
        let tag_key = b.create_struct_key()?;
        b.add_name_hint_decoration(tag_key, b"tag")?;
        b.create_struct_field(Some(structure), tag_key, tag)?;

        let value = (b.module().require(value)?.op() != IrOp::VoidType).then_some(value);
        let size = if let Some(value) = value {
            any_value_size_in_builder(b, value, self.target)?
        } else {
            0
        };
        let error_size = any_value_size_in_builder(b, error, self.target)?;
        let payload = b.get_any_value_type(size.max(error_size))?;
        let payload_key = b.create_struct_key()?;
        b.add_name_hint_decoration(payload_key, b"anyValue")?;
        b.create_struct_field(Some(structure), payload_key, payload)?;

        let info = LoweredResult {
            structure,
            tag,
            tag_key,
            value,
            error,
            payload,
            payload_key,
        };
        self.types.insert(ty, info);
        self.originals.insert(structure, ty);
        Ok(info)
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, id: InstId, op: IrOp) -> Result<(), IrError> {
        b.set_insert_location(InsertLocation::Before(id));
        let result = match op {
            IrOp::ResultType => {
                self.lower(b, id)?;
                return Ok(());
            }
            IrOp::MakeResultValue | IrOp::MakeResultError => {
                let ty = b.module().data_type(id)?.ok_or(IrError::InvalidOperand)?;
                let info = self.lower(b, ty)?;
                let (tag, packed) = if op == IrOp::MakeResultError {
                    let error = b.module().require(id)?.checked_operand(0)?;
                    let packed = b.emit_pack_any_value(info.payload, error)?;
                    (b.get_bool_value(true)?, packed)
                } else {
                    let success = b.get_bool_value(false)?;
                    let value = if info.value.is_some() {
                        b.module().require(id)?.checked_operand(0)?
                    } else {
                        b.emit_default_construct(info.error, true)?
                    };
                    (success, b.emit_pack_any_value(info.payload, value)?)
                };
                b.emit_make_struct(Some(info.structure), &[tag, packed].map(Some))?
            }
            IrOp::GetResultError | IrOp::GetResultValue | IrOp::IsResultError => {
                let base = b.module().require(id)?.required_operand(0)?;
                let ty = b.module().data_type(base)?.ok_or(IrError::InvalidOperand)?;
                let info = self.lower(b, ty)?;
                if op == IrOp::IsResultError {
                    b.emit_field_extract_as(info.tag, base, info.tag_key)?
                } else {
                    // A void success still stores and unpacks the complete error.
                    let ty = if op == IrOp::GetResultError {
                        info.error
                    } else {
                        info.value.ok_or(IrError::InvalidOperand)?
                    };
                    let bits = b.emit_field_extract_as(info.payload, base, info.payload_key)?;
                    b.emit_unpack_any_value(ty, bits)?
                }
            }
            _ => unreachable!(),
        };
        b.replace_uses(id, result)?;
        b.retire_siblings(&[id])
    }

    fn run(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        b.process_inst_worklist(
            |b, id, _| {
                let op = b.module().require(id)?.op();
                match op {
                    IrOp::ResultType
                    | IrOp::MakeResultValue
                    | IrOp::MakeResultError
                    | IrOp::GetResultError
                    | IrOp::GetResultValue
                    | IrOp::IsResultError => b.with_fresh_context(|b| self.process(b, id, op)),
                    _ => Ok(()),
                }
            },
            true,
        )?;
        for (&ty, info) in &self.types {
            b.replace_uses(ty, info.structure)?;
        }
        Ok(())
    }
}

/// Replace result types by a tag and an AnyValue shared by both alternatives.
pub fn lower_result_type(
    module: &mut IrModule,
    target: LayoutTarget,
    _sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrError> {
    let mut context = Context {
        target,
        types: IndexMap::new(),
        originals: HashMap::new(),
    };
    IrBuilder::new(module).transact(|b| context.run(b))
}
