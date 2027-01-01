// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-optional-type.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_util::{get_type_name_hint, is_com_interface_type},
};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
enum Representation {
    Struct { value: InstId, has_value: InstId },
    Pointer,
    Existential,
}
#[derive(Clone, Copy)]
struct Info {
    payload: InstId,
    lowered: InstId,
    repr: Representation,
}

fn representation(b: &mut IrBuilder<'_>, payload: InstId) -> Result<Info, IrError> {
    let repr = match b.module().require(payload)?.op() {
        IrOp::ComPtrType
        | IrOp::NativePtrType
        | IrOp::NativeStringType
        | IrOp::PtrType
        | IrOp::ClassType => Representation::Pointer,
        IrOp::InterfaceType if is_com_interface_type(b.module(), Some(payload))? => {
            Representation::Pointer
        }
        IrOp::InterfaceType => Representation::Existential,
        _ => {
            let root = b.module().root();
            return b.with_insert_location(InsertLocation::AtEnd(root), |b| {
                let value = b.create_struct_key()?;
                b.add_name_hint_decoration(value, b"value")?;
                let has_value = b.create_struct_key()?;
                b.add_name_hint_decoration(has_value, b"hasValue")?;
                let lowered = b.create_struct_type()?;
                let mut hint = b"_slang_Optional_".to_vec();
                get_type_name_hint(b.module(), Some(payload), &mut hint)?;
                b.add_name_hint_decoration(lowered, &hint)?;
                b.create_struct_field(Some(lowered), value, payload)?;
                let boolean = b.get_type(IrOp::BoolType, &[])?;
                b.create_struct_field(Some(lowered), has_value, boolean)?;
                Ok(Info {
                    payload,
                    lowered,
                    repr: Representation::Struct { value, has_value },
                })
            });
        }
    };
    Ok(Info {
        payload,
        lowered: payload,
        repr,
    })
}

#[derive(Default)]
struct Context {
    types: IndexMap<InstId, Info>,
    by_lowered: HashMap<InstId, InstId>,
}
impl Context {
    fn lookup(&self, id: InstId) -> Option<Info> {
        self.types
            .get(&id)
            .or_else(|| self.by_lowered.get(&id).and_then(|key| self.types.get(key)))
            .copied()
    }

    fn lower(&mut self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<Info, IrError> {
        if let Some(info) = self.lookup(ty) {
            return Ok(info);
        }
        if b.module().require(ty)?.op() != IrOp::OptionalType {
            return Err(IrError::InvalidPayload);
        }
        // Build nested representations from the innermost optional out. Nullable
        // payloads can give several different optionals the same lowered identity.
        let mut seen = HashSet::new();
        let mut pending = Vec::new();
        let mut current = ty;
        let mut payload = loop {
            if !seen.insert(current) {
                return Err(IrError::CyclicDependency);
            }
            pending.push(current);
            let value = b.module().require(current)?.required_operand(0)?;
            let Some(inner) = b
                .module()
                .match_id_through_attributed_type(Some(value), |op| {
                    op.main_op() == IrOp::OptionalType
                })?
            else {
                break value;
            };
            if let Some(info) = self.lookup(inner) {
                break info.lowered;
            }
            current = inner;
        };
        for key in pending.into_iter().rev() {
            let info = representation(b, payload)?;
            self.types.insert(key, info);
            self.by_lowered.insert(info.lowered, key);
            payload = info.lowered;
        }
        Ok(self.types[&ty])
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        let loc = inst.source_loc;
        let operand = inst.operands().next().flatten();
        let ty = match op {
            IrOp::OptionalType => {
                self.lower(b, id)?;
                return Ok(());
            }
            IrOp::MakeOptionalValue | IrOp::MakeOptionalNone => m.data_type(id)?,
            IrOp::OptionalHasValue | IrOp::GetOptionalValue => {
                m.data_type(inst.required_operand(0)?)?
            }
            _ => return Ok(()),
        }
        .ok_or(IrError::InvalidPayload)?;
        b.set_insert_location(InsertLocation::Before(id));
        let Info {
            payload,
            lowered,
            repr,
        } = self.lower(b, ty)?;
        let arg = || operand.ok_or(IrError::InvalidOperand);
        let replacement = match (op, repr) {
            (IrOp::MakeOptionalValue, Representation::Struct { .. }) => {
                let present = b.get_bool_value(true)?;
                b.emit_make_struct(Some(lowered), &[operand, Some(present)])?
            }
            (IrOp::MakeOptionalNone, Representation::Struct { .. }) => {
                // Only fresh instructions inside the default payload inherit the
                // location of none. Shared literals and the outer wrapper do not.
                let default =
                    b.with_source_loc(loc, |b| b.emit_default_construct(payload, true))?;
                let absent = b.get_bool_value(false)?;
                b.emit_make_struct(Some(lowered), &[default, Some(absent)])?
            }
            (IrOp::MakeOptionalNone, Representation::Existential) => b
                .emit_default_construct(lowered, true)?
                .ok_or(IrError::InvalidPayload)?,
            (IrOp::MakeOptionalNone, Representation::Pointer) => {
                b.get_null_pointer_value(Some(payload))?
            }
            (IrOp::OptionalHasValue, Representation::Struct { has_value, .. }) => {
                let boolean = b.get_type(IrOp::BoolType, &[])?;
                b.emit_field_extract_as(boolean, arg()?, has_value)?
            }
            (IrOp::OptionalHasValue, Representation::Pointer) => b.emit_cast_ptr_to_bool(arg()?)?,
            (IrOp::OptionalHasValue, Representation::Existential) => {
                b.emit_is_null_existential(arg()?)?
            }
            (IrOp::GetOptionalValue, Representation::Struct { value, .. }) => {
                b.emit_field_extract_as(payload, arg()?, value)?
            }
            (IrOp::MakeOptionalValue | IrOp::GetOptionalValue, _) => arg()?,
            _ => unreachable!(),
        };
        b.replace_uses(id, replacement)?;
        b.retire_siblings(&[id])
    }
}

/// Lower optionals in instruction order, then update the type references together.
pub fn lower_optional_type(module: &mut IrModule) -> Result<(), IrError> {
    let mut context = Context::default();
    IrBuilder::new(module).transact(|b| {
        b.process_all_insts(|b, id| context.process(b, id))?;
        for (original, info) in context.types {
            b.replace_uses(original, info.lowered)?;
        }
        Ok(())
    })
}
