// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-propagate-func-properties.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrBuilder, IrError, IrModule, SideEffectAnalysisOptions, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_util::{
        does_op_read_resource_contents, is_global_or_unknown_mutable_address,
        is_no_side_effect_callee, is_read_none_callee,
    },
};
use indexmap::IndexSet;

fn custom(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::IfElse
            | IrOp::UnconditionalBranch
            | IrOp::Switch
            | IrOp::Return
            | IrOp::Loop
            | IrOp::Call
            | IrOp::Param
            | IrOp::Unreachable
            | IrOp::Store
            | IrOp::SwizzledStore
    )
}

fn uses_mutable_address(m: &IrModule, func: InstId, inst: InstId) -> Result<bool, IrError> {
    for operand in m.require(inst)?.operands() {
        if m.match_through_attributed_type(operand, |op| {
            op.is_in(IrOp::FirstConstant, IrOp::LastConstant) || is_ir_type_op(op)
        })?
        .is_some()
        {
            continue;
        }
        if is_global_or_unknown_mutable_address(
            m,
            Some(func),
            operand.ok_or(IrError::InvalidOperand)?,
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Property {
    ReadNone,
    NoSideEffect,
}

impl Property {
    fn known(self, m: &IrModule, f: InstId) -> Result<bool, IrError> {
        Ok(m.find_decoration(f, IrOp::ReadNoneDecoration)?.is_some()
            || self == Self::NoSideEffect
                && m.find_decoration(f, IrOp::NoSideEffectDecoration)?
                    .is_some())
    }

    fn prevents(self, m: &mut IrModule, f: InstId, id: InstId) -> Result<bool, IrError> {
        let op = m.require(id)?.op();
        if !custom(op) {
            if m.might_have_side_effects(id, SideEffectAnalysisOptions::None, None)? {
                return Ok(true);
            }
            // Ordinary instructions may read mutable data without writing it.
            // The stronger contract also excludes reads from resources and globals.
            if self == Self::NoSideEffect {
                return Ok(false);
            }
            if does_op_read_resource_contents(op) {
                return Ok(true);
            }
        }
        if let Some(call) =
            m.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Call)?
        {
            let callee = call.checked_operand(0)?;
            let known = match self {
                Self::ReadNone => is_read_none_callee(m, callee)?,
                Self::NoSideEffect => is_no_side_effect_callee(m, callee)?,
            };
            if !known {
                return Ok(true);
            }
        }
        uses_mutable_address(m, f, id)
    }

    fn propagate(self, b: &mut IrBuilder<'_>, f: InstId) -> Result<bool, IrError> {
        if self.known(b.module(), f)?
            || b.module()
                .find_decoration(f, IrOp::TargetIntrinsicDecoration)?
                .is_some()
        {
            return Ok(false);
        }
        let m = b.module_mut();
        let mut block = m.children(f)?.next();
        while let Some(parent) = block {
            let mut child = m.children(parent)?.next();
            while let Some(id) = child {
                if self.prevents(m, f, id)? {
                    return Ok(false);
                }
                child = m.require(id)?.next();
            }
            block = m.require(parent)?.next();
        }
        let op = match self {
            Self::ReadNone => IrOp::ReadNoneDecoration,
            Self::NoSideEffect => IrOp::NoSideEffectDecoration,
        };
        b.add_decoration(f, op, &[])?;
        Ok(true)
    }

    fn fixed_point(self, b: &mut IrBuilder<'_>, functions: &[InstId]) -> Result<bool, IrError> {
        let mut any = false;
        let mut queue = IndexSet::new();
        loop {
            queue.clear();
            for &f in functions {
                if self.known(b.module(), f)? {
                    add_callers(b.module(), f, &mut queue)?;
                }
            }
            queue.extend(functions.iter().copied());
            let mut changed = false;
            let mut index = 0;
            while let Some(&f) = queue.get_index(index) {
                index += 1;
                if b.module().children(f)?.next().is_none() {
                    continue;
                }
                if self.propagate(b, f)? {
                    add_callers(b.module(), f, &mut queue)?;
                    changed = true;
                }
            }
            if !changed {
                return Ok(any);
            }
            any = true;
        }
    }
}

fn add_callers(m: &IrModule, f: InstId, queue: &mut IndexSet<InstId>) -> Result<(), IrError> {
    if let Some(generic) = m.find_outer_generic(Some(f))? {
        for edge in m.uses(generic)? {
            if m.require(edge.user)?.op() != IrOp::Specialize {
                continue;
            }
            for user in m.uses(edge.user)? {
                if let Some(caller) = m.parent_func(user.user)? {
                    queue.insert(caller);
                }
            }
        }
    } else {
        for edge in m.uses(f)? {
            if m.require(edge.user)?.op() == IrOp::Call
                && let Some(caller) = m.parent_func(edge.user)?
            {
                queue.insert(caller);
            }
        }
    }
    Ok(())
}

/// Infer read-none first, then propagate the weaker no-side-effect property.
pub fn propagate_func_properties(module: &mut IrModule) -> Result<bool, IrError> {
    let mut functions = Vec::new();
    for id in module.children(module.root())? {
        let ret = module.get_generic_return_value(Some(id))?;
        if let Some(f) =
            module.match_id_through_attributed_type(ret, |op| op.main_op() == IrOp::Func)?
        {
            functions.push(f);
        }
    }
    IrBuilder::new(module).transact(|b| {
        let read_none = Property::ReadNone.fixed_point(b, &functions)?;
        let no_side_effect = Property::NoSideEffect.fixed_point(b, &functions)?;
        Ok(read_none || no_side_effect)
    })
}

/// The single-function entry point also analyzes declarations without bodies.
pub fn propagate_properties_for_single_func(
    module: &mut IrModule,
    f: InstId,
) -> Result<bool, IrError> {
    if module.require(f)?.op() != IrOp::Func {
        return Err(IrError::InvalidInstruction);
    }
    IrBuilder::new(module).transact(|b| {
        let read_none = Property::ReadNone.propagate(b, f)?;
        let no_side_effect = Property::NoSideEffect.propagate(b, f)?;
        Ok(read_none || no_side_effect)
    })
}
