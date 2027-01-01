// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-constexpr.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, SideEffectAnalysisOptions},
    ir_insts_info::IrOp,
    ir_util::is_generic_param,
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use indexmap::IndexSet;
use std::collections::HashSet;

fn constant_type(m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let Some(rated) =
        m.match_through_attributed_type(ty, |op| op.main_op() == IrOp::RateQualifiedType)?
    else {
        return Ok(false);
    };
    Ok(
        m.match_through_attributed_type(rated.checked_operand(0)?, |op| {
            op.main_op() == IrOp::ConstExprRate
        })?
        .is_some(),
    )
}

fn constant(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let inst = m.require(id)?;
    match inst.op() {
        IrOp::IntLit
        | IrOp::FloatLit
        | IrOp::BoolLit
        | IrOp::Func
        | IrOp::StructKey
        | IrOp::WitnessTable
        | IrOp::Generic
        | IrOp::GlobalConstant => Ok(true),
        IrOp::Param if is_generic_param(m, id)? => Ok(true),
        _ => constant_type(m, inst.full_type()),
    }
}

fn eligible(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::IntLit
            | IrOp::FloatLit
            | IrOp::BoolLit
            | IrOp::Param
            | IrOp::Add
            | IrOp::ConstexprAdd
            | IrOp::Sub
            | IrOp::ConstexprSub
            | IrOp::Mul
            | IrOp::ConstexprMul
            | IrOp::Div
            | IrOp::ConstexprDiv
            | IrOp::IRem
            | IrOp::ConstexprIRem
            | IrOp::FRem
            | IrOp::Neg
            | IrOp::ConstexprNeg
            | IrOp::Geq
            | IrOp::ConstexprGeq
            | IrOp::Leq
            | IrOp::ConstexprLeq
            | IrOp::Greater
            | IrOp::ConstexprGreater
            | IrOp::Less
            | IrOp::ConstexprLess
            | IrOp::Neq
            | IrOp::ConstexprNeq
            | IrOp::Eql
            | IrOp::ConstexprEql
            | IrOp::And
            | IrOp::ConstexprAnd
            | IrOp::Or
            | IrOp::ConstexprOr
            | IrOp::BitAnd
            | IrOp::ConstexprBitAnd
            | IrOp::BitOr
            | IrOp::ConstexprBitOr
            | IrOp::BitXor
            | IrOp::ConstexprBitXor
            | IrOp::BitNot
            | IrOp::ConstexprBitNot
            | IrOp::Not
            | IrOp::ConstexprNot
            | IrOp::Lsh
            | IrOp::ConstexprShl
            | IrOp::Rsh
            | IrOp::ConstexprShr
            | IrOp::Select
            | IrOp::ConstexprSelect
            | IrOp::MakeVectorFromScalar
            | IrOp::MakeVector
            | IrOp::MakeMatrix
            | IrOp::MakeMatrixFromScalar
            | IrOp::MatrixReshape
            | IrOp::MakeCoopVector
            | IrOp::VectorReshape
            | IrOp::CastFloatToInt
            | IrOp::ConstexprCastFloatToInt
            | IrOp::CastIntToFloat
            | IrOp::ConstexprCastIntToFloat
            | IrOp::IntCast
            | IrOp::ConstexprIntCast
            | IrOp::FloatCast
            | IrOp::ConstexprFloatCast
            | IrOp::CastIntToEnum
            | IrOp::ConstexprCastIntToEnum
            | IrOp::CastEnumToInt
            | IrOp::ConstexprCastEnumToInt
            | IrOp::EnumCast
            | IrOp::ConstexprEnumCast
            | IrOp::CastIntToPtr
            | IrOp::CastPtrToInt
            | IrOp::CastPtrToBool
            | IrOp::PtrCast
            | IrOp::Reinterpret
            | IrOp::BitCast
            | IrOp::BuiltinCast
            | IrOp::MakeTuple
            | IrOp::MakeDifferentialPair
            | IrOp::MakeExistential
            | IrOp::MakeExistentialWithRTTI
            | IrOp::MakeOptionalNone
            | IrOp::MakeOptionalValue
            | IrOp::MakeConditionalValue
            | IrOp::MakeResultError
            | IrOp::MakeResultValue
            | IrOp::MakeString
            | IrOp::MakeUInt64
            | IrOp::MakeArray
            | IrOp::MakeArrayFromElement
            | IrOp::Swizzle
            | IrOp::GetElement
            | IrOp::FieldExtract
            | IrOp::UpdateElement
            | IrOp::ExtractExistentialType
            | IrOp::ExtractExistentialValue
            | IrOp::ExtractExistentialWitnessTable
            | IrOp::WrapExistential
            | IrOp::GetResultError
            | IrOp::GetResultValue
            | IrOp::GetOptionalValue
            | IrOp::GetConditionalValue
            | IrOp::DifferentialPairGetDifferential
            | IrOp::DifferentialPairGetPrimal
            | IrOp::LookupWitnessMethod
            | IrOp::Specialize
            | IrOp::ExtractFirstFromPack
            | IrOp::ExtractLastFromPack
            | IrOp::TrimFirstOfPack
            | IrOp::TrimLastOfPack
            | IrOp::ShapeConcat
            | IrOp::ShapePermute
            | IrOp::ShapeSwap
            | IrOp::ShapeReduce
            | IrOp::PackBranch
    )
}

fn loop_phi(m: &IrModule, param: InstId) -> Result<Option<InstId>, IrError> {
    let block = m.require(param)?.parent().ok_or(IrError::InvalidOperand)?;
    for pred in m.block_predecessors(block)? {
        let term = m.block_terminator(pred?.ok_or(IrError::InvalidOperand)?)?;
        if let Some(lp) =
            m.match_id_through_attributed_type(term, |op| op.main_op() == IrOp::Loop)?
        {
            return Ok(Some(lp));
        }
    }
    Ok(None)
}

fn only_feeds_phi(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    let mut any = false;
    for edge in m.uses(id)? {
        let Some(branch) = m.match_id_through_attributed_type(Some(edge.user), |op| {
            op.is_in(
                IrOp::FirstUnconditionalBranch,
                IrOp::LastUnconditionalBranch,
            )
        })?
        else {
            return Ok(false);
        };
        if !m.branch_arguments(branch)?.any(|arg| arg == Some(id)) {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

fn unrollable(b: &mut IrBuilder<'_>, lp: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let node = m.require(lp)?;
    let end = node.required_operand(1)?;
    let parent = node.parent();
    let func = m.parent_func(lp)?.ok_or(IrError::InvalidOperand)?;
    let tree = b
        .find_or_create_dominator_tree(func)?
        .ok_or(IrError::InvalidInstruction)?;
    let m = b.module();
    let mut exit = false;
    for pred in m.block_predecessors(end)? {
        let mut bb = pred?.ok_or(IrError::InvalidOperand)?;
        loop {
            let term = m.block_terminator(bb)?.ok_or(IrError::InvalidInstruction)?;
            let node = m.require(term)?;
            // A switch also places its condition in operand zero. Read it
            // from the actual terminator, even when the branch cast failed.
            if (node
                .op()
                .is_in(IrOp::FirstConditionalBranch, IrOp::LastConditionalBranch)
                || node.op().main_op() == IrOp::Switch)
                && !constant(m, node.required_operand(0)?)?
            {
                return Ok(false);
            }
            let Some(idom) = tree.immediate_dominator(bb) else {
                break;
            };
            if Some(idom) == parent {
                break;
            }
            bb = idom;
        }
        exit = true;
    }
    Ok(exit)
}

fn forward(b: &mut IrBuilder<'_>, code: InstId) -> Result<bool, IrError> {
    let mut any = false;
    loop {
        let mut changed = false;
        let blocks = b.module().children(code)?.collect::<Vec<_>>();
        for block in blocks {
            let insts = b.module().children(block)?.collect::<Vec<_>>();
            'next: for id in insts {
                let m = b.module();
                let inst = m.require(id)?;
                let op = inst.op();
                if constant(m, id)? || matches!(op, IrOp::Param | IrOp::Specialize) || !eligible(op)
                {
                    continue;
                }
                for arg in inst.operands() {
                    if !constant(m, arg.ok_or(IrError::InvalidOperand)?)? {
                        continue 'next;
                    }
                }
                b.mark_const_expr(id)?;
                changed = true;
            }
        }
        if !changed {
            return Ok(any);
        }
        any = true;
    }
}

struct Context<'a> {
    work: IndexSet<InstId>,
    sink: &'a mut DiagnosticSink,
}

impl Context<'_> {
    fn mark_backward(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<bool, IrError> {
        let m = b.module();
        if constant(m, id)? {
            return Ok(false);
        }
        let op = m.require(id)?.op();
        let can_mark = match op {
            IrOp::Param => loop_phi(m, id)?.is_some(),
            _ if eligible(op) => true,
            _ if op.main_op() == IrOp::Call => !b.module_mut().might_have_side_effects(
                id,
                SideEffectAnalysisOptions::None,
                None,
            )?,
            _ => false,
        };
        if !can_mark {
            return Ok(false);
        }
        b.mark_const_expr(id)?;
        if op == IrOp::Param {
            let m = b.module();
            let block = m.require(id)?.parent().ok_or(IrError::InvalidOperand)?;
            let code = m.require(block)?.parent().ok_or(IrError::InvalidOperand)?;
            if m.children(code)?.next() == Some(block) {
                for edge in m.uses(code)? {
                    let call = m.require(edge.user)?;
                    if call.op() != IrOp::Call {
                        continue;
                    }
                    let parent = m
                        .require(call.parent().ok_or(IrError::InvalidOperand)?)?
                        .parent();
                    if let Some(caller) = m.match_id_through_attributed_type(parent, |op| {
                        op.is_in(
                            IrOp::FirstGlobalValueWithCode,
                            IrOp::LastGlobalValueWithCode,
                        )
                    })? {
                        self.work.insert(caller);
                    }
                }
            }
        }
        Ok(true)
    }

    fn call(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
    ) -> Result<Option<bool>, IrDiagnosticError> {
        let m = b.module();
        let inst = m.require(id)?;
        let loc = inst.source_loc;
        let mut callee = inst.required_operand(0)?;
        let mut visited = HashSet::new();
        while let Some(spec) =
            m.match_through_attributed_type(Some(callee), |op| op.main_op() == IrOp::Specialize)?
        {
            if !visited.insert(callee) {
                return Err(IrError::CyclicDependency.into());
            }
            let Some(generic) = m
                .match_id_through_attributed_type(spec.checked_operand(0)?, |op| {
                    op.main_op() == IrOp::Generic
                })?
            else {
                break;
            };
            let Some(value) = m.generic_return_value(generic)? else {
                break;
            };
            callee = value;
        }
        let Some(ty) = m.match_id_through_attributed_type(m.data_type(callee)?, |op| {
            op.main_op() == IrOp::FuncType
        })?
        else {
            return Ok(Some(false));
        };
        let params = m.function_type_params(ty)?.collect::<Vec<_>>();
        if params.len() + 1 != inst.operand_count() as usize {
            return Err(IrError::InvalidOperand.into());
        }
        let mut changed = false;
        for (index, param) in params.into_iter().enumerate() {
            if !constant_type(b.module(), param)? {
                continue;
            }
            let arg = b.module().require(id)?.required_operand(index + 1)?;
            changed |= self.mark_backward(b, arg)?;
            let m = b.module();
            if !constant(m, arg)? {
                let func = m.match_id_through_attributed_type(Some(callee), |op| {
                    op.main_op() == IrOp::Func
                })?;
                let subject = m.diagnostic_subject(func)?;
                emit_generated(
                    self.sink,
                    b"argIsNotConstexpr",
                    &[
                        ("argIndex", DiagnosticValue::Integer(index as i64 + 1)),
                        ("funcName", DiagnosticValue::IrInst(&subject)),
                        ("location", DiagnosticValue::Location(loc)),
                    ],
                )?;
                return Ok(None);
            }
        }
        Ok(Some(changed))
    }
    fn backward(&mut self, b: &mut IrBuilder<'_>, code: InstId) -> Result<bool, IrDiagnosticError> {
        let mut any = false;
        loop {
            let mut changed = false;
            let blocks = b.module().children(code)?.collect::<Vec<_>>();
            for (index, block) in blocks.into_iter().enumerate().rev() {
                let insts = b.module().children(block)?.collect::<Vec<_>>();
                for id in insts.into_iter().rev() {
                    let m = b.module();
                    if constant(m, id)? {
                        let operands = m.require(id)?.operands().collect::<Vec<_>>();
                        for arg in operands {
                            changed |=
                                self.mark_backward(b, arg.ok_or(IrError::InvalidOperand)?)?;
                        }
                    } else if m.require(id)?.op() == IrOp::Call {
                        let Some(progress) = self.call(b, id)? else {
                            return Ok(false);
                        };
                        changed |= progress;
                    }
                }
                if index == 0 {
                    continue;
                }
                let params = b.module().block_params(block)?.collect::<Vec<_>>();
                for (i, param) in params.into_iter().enumerate() {
                    if !constant(b.module(), param)? {
                        continue;
                    }
                    let preds = b
                        .module()
                        .block_predecessors(block)?
                        .collect::<Result<Vec<_>, _>>()?;
                    for pred in preds {
                        let m = b.module();
                        let term = m.block_terminator(pred.ok_or(IrError::InvalidOperand)?)?;
                        if let Some(branch) = m.match_id_through_attributed_type(term, |op| {
                            op.is_in(
                                IrOp::FirstUnconditionalBranch,
                                IrOp::LastUnconditionalBranch,
                            )
                        })? {
                            let arg = m
                                .branch_arguments(branch)?
                                .nth(i)
                                .flatten()
                                .ok_or(IrError::InvalidOperand)?;
                            changed |= self.mark_backward(b, arg)?;
                        }
                    }
                }
            }
            if !changed {
                return Ok(any);
            }
            any = true;
        }
    }

    fn validate(&mut self, b: &mut IrBuilder<'_>, code: InstId) -> Result<(), IrDiagnosticError> {
        let blocks = b.module().children(code)?.collect::<Vec<_>>();
        for block in blocks {
            let insts = b.module().children(block)?.collect::<Vec<_>>();
            for id in insts {
                let m = b.module();
                if !constant(m, id)? {
                    continue;
                }
                let feeder = only_feeds_phi(m, id)?;
                let inst = m.require(id)?;
                let loc = inst.source_loc;
                let operands = inst.operands().collect::<Vec<_>>();
                for arg in operands {
                    let arg = arg.ok_or(IrError::InvalidOperand)?;
                    let m = b.module();
                    if constant(m, arg)? {
                        let Some(param) = m.match_id_through_attributed_type(Some(arg), |op| {
                            op.main_op() == IrOp::Param
                        })?
                        else {
                            continue;
                        };
                        let Some(lp) = loop_phi(m, param)? else {
                            continue;
                        };
                        if unrollable(b, lp)? {
                            if b.module()
                                .find_decoration(lp, IrOp::ForceUnrollDecoration)?
                                .is_none()
                            {
                                let zero = b.get_default_int_value(0)?;
                                b.add_decoration(lp, IrOp::ForceUnrollDecoration, &[Some(zero)])?;
                            }
                            continue;
                        }
                    }
                    if !feeder {
                        emit_generated(
                            self.sink,
                            b"needCompileTimeConstant",
                            &[("location", DiagnosticValue::Location(loc))],
                        )?;
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    fn run(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrDiagnosticError> {
        let root = b.module().root();
        self.work.extend(b.module().children(root)?);
        // The native worklist removes index zero by moving the last item there.
        while let Some(global) = self.work.swap_remove_index(0) {
            let m = b.module();
            let code = match m.require(global)?.op() {
                IrOp::Func | IrOp::GlobalVar => global,
                IrOp::Generic => {
                    let Some(func) = m.global_function_or_generic_result(global)? else {
                        continue;
                    };
                    func
                }
                _ => continue,
            };
            loop {
                let forward_progress = forward(b, code)?;
                let backward_progress = self.backward(b, code)?;
                if !forward_progress && !backward_progress {
                    break;
                }
            }
        }
        let globals = b.module().children(root)?.collect::<Vec<_>>();
        for global in globals {
            if matches!(
                b.module().require(global)?.op(),
                IrOp::Func | IrOp::GlobalVar
            ) {
                self.validate(b, global)?;
            }
        }
        Ok(())
    }
}

pub fn propagate_const_expr(
    module: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut context = Context {
        work: IndexSet::new(),
        sink,
    };
    IrBuilder::new(module).transact_result(|b| context.run(b))
}
