// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-sccp.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, InstPayload, IrBuilder, IrDiagnosticError, IrError, IrModule,
        SideEffectAnalysisOptions, narrow_f64_bits, widen_f32_bits,
    },
    ir_insts_info::IrOp,
    ir_layout::LayoutTarget,
    math_int_ops::{MathIntOps, MathIntResult, MathIntType as Int, MathIntValue},
    rich_diagnostics::{DiagnosticValue, emit_generated},
};
use std::collections::{HashMap, HashSet};

/// TranslationContext::resolveInst is consulted only for external values
/// during the single-function pass.
pub type ResolveInst<'a> =
    dyn FnMut(&mut IrBuilder<'_>, InstId) -> Result<InstId, IrDiagnosticError> + 'a;

#[derive(Default)]
struct Shared<'s, 'r> {
    target: Option<LayoutTarget>,
    sink: Option<&'s mut DiagnosticSink>,
    resolve: Option<&'r mut ResolveInst<'r>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Unknown,
    Constant(InstId),
    Any,
}
use Value::*;

impl Value {
    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Unknown, v) | (v, Unknown) => v,
            (a, b) if a == b => a,
            _ => Any,
        }
    }
}

fn literal(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::IntLit | IrOp::BoolLit | IrOp::FloatLit | IrOp::StringLit
    )
}

fn cast(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::CastIntToFloat
            | IrOp::CastFloatToInt
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::ConstexprIntCast
            | IrOp::ConstexprCastIntToFloat
            | IrOp::ConstexprCastFloatToInt
            | IrOp::ConstexprFloatCast
            | IrOp::ConstexprCastIntToEnum
            | IrOp::ConstexprCastEnumToInt
            | IrOp::ConstexprEnumCast
    )
}

/// The exported query in Slang omits some constant-expression opcodes
/// handled internally during global propagation.
pub fn is_evaluable_op_code(op: IrOp) -> bool {
    literal(op)
        || cast(op)
        || matches!(
            op,
            IrOp::Add
                | IrOp::Sub
                | IrOp::Mul
                | IrOp::Div
                | IrOp::Neg
                | IrOp::Not
                | IrOp::Eql
                | IrOp::Neq
                | IrOp::Leq
                | IrOp::Geq
                | IrOp::Less
                | IrOp::And
                | IrOp::Or
                | IrOp::IRem
                | IrOp::FRem
                | IrOp::Greater
                | IrOp::Lsh
                | IrOp::Rsh
                | IrOp::BitAnd
                | IrOp::BitOr
                | IrOp::BitXor
                | IrOp::BitNot
                | IrOp::BitCast
                | IrOp::Select
                | IrOp::ConstexprAdd
                | IrOp::ConstexprSub
                | IrOp::ConstexprMul
                | IrOp::ConstexprDiv
                | IrOp::ConstexprNeg
        )
}

fn operation(op: IrOp) -> IrOp {
    match op {
        IrOp::ConstexprAdd => IrOp::Add,
        IrOp::ConstexprSub => IrOp::Sub,
        IrOp::ConstexprMul => IrOp::Mul,
        IrOp::ConstexprDiv => IrOp::Div,
        IrOp::ConstexprNeg => IrOp::Neg,
        IrOp::ConstexprIRem => IrOp::IRem,
        IrOp::ConstexprShl => IrOp::Lsh,
        IrOp::ConstexprShr => IrOp::Rsh,
        IrOp::ConstexprBitAnd => IrOp::BitAnd,
        IrOp::ConstexprBitOr => IrOp::BitOr,
        IrOp::ConstexprBitXor => IrOp::BitXor,
        IrOp::ConstexprBitNot => IrOp::BitNot,
        IrOp::ConstexprNot => IrOp::Not,
        IrOp::ConstexprEql => IrOp::Eql,
        IrOp::ConstexprNeq => IrOp::Neq,
        IrOp::ConstexprGreater => IrOp::Greater,
        IrOp::ConstexprLess => IrOp::Less,
        IrOp::ConstexprGeq => IrOp::Geq,
        IrOp::ConstexprLeq => IrOp::Leq,
        IrOp::ConstexprAnd => IrOp::And,
        IrOp::ConstexprOr => IrOp::Or,
        IrOp::ConstexprSelect => IrOp::Select,
        _ => op,
    }
}

fn integral(op: IrOp) -> Option<Int> {
    Some(match op {
        IrOp::BoolType => Int::BOOL,
        IrOp::Int8Type => Int::INT8,
        IrOp::Int16Type => Int::INT16,
        IrOp::IntType => Int::INT32,
        IrOp::Int64Type | IrOp::IntPtrType => Int::INT64,
        IrOp::UInt8Type => Int::UINT8,
        IrOp::UInt16Type => Int::UINT16,
        IrOp::UIntType => Int::UINT32,
        IrOp::UInt64Type | IrOp::UIntPtrType => Int::UINT64,
        _ => return None,
    })
}

fn floating(op: IrOp) -> bool {
    matches!(op, IrOp::FloatType | IrOp::DoubleType | IrOp::HalfType)
}

fn float_or_packed(op: IrOp) -> bool {
    floating(op)
        || matches!(
            op,
            IrOp::FloatE4M3Type | IrOp::FloatE5M2Type | IrOp::BFloat16Type
        )
}

fn bits(m: &IrModule, id: InstId) -> Result<u64, IrError> {
    match m.require(id)?.payload() {
        InstPayload::Integer(x) | InstPayload::Float(x) => Ok(*x),
        _ => Err(IrError::InvalidPayload),
    }
}

fn data_op(m: &IrModule, id: InstId) -> Result<IrOp, IrError> {
    Ok(m.require(m.data_type(id)?.ok_or(IrError::InvalidOperand)?)?
        .op())
}

fn convert(b: &mut IrBuilder<'_>, ty: InstId, id: InstId) -> Result<Value, IrError> {
    let m = b.module();
    let op = m.require(ty)?.op();
    let src = m.require(id)?.op();
    if src == op {
        return Ok(Constant(id));
    }
    if !matches!(src, IrOp::IntLit | IrOp::FloatLit | IrOp::BoolLit) {
        return Ok(Any);
    }
    let raw = bits(m, id)?;
    let float = src == IrOp::FloatLit;
    let result = if op == IrOp::BoolType {
        b.get_bool_value(if float {
            f64::from_bits(raw) != 0.0
        } else {
            raw != 0
        })?
    } else if let Some(kind) = integral(op) {
        let x = if float {
            let conv = MathIntOps::convert_float_value(kind, f64::from_bits(raw));
            if conv.flags & MathIntResult::TARGET_DEFINED != 0 {
                return Ok(Any);
            }
            conv.value.signed_value()
        } else {
            raw as i64
        };
        b.get_int_value(ty, x)?
    } else if float_or_packed(op) {
        let x = if float {
            let x = f64::from_bits(raw);
            if x.is_nan() && data_op(m, id)? != op {
                f64::from_bits(raw | (1 << 51))
            } else {
                x
            }
        } else {
            raw as i64 as f64
        };
        b.get_float_value(ty, x)?
    } else {
        return Ok(Any);
    };
    Ok(Constant(result))
}

fn bit_cast(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    id: InstId,
    target: Option<LayoutTarget>,
) -> Result<Value, IrError> {
    let m = b.module();
    let raw = match data_op(m, id)? {
        IrOp::FloatType => u64::from(narrow_f64_bits(f64::from_bits(bits(m, id)?))),
        IrOp::DoubleType | IrOp::BoolType => bits(m, id)?,
        _ if m.is_integral_type(m.data_type(id)?)? => bits(m, id)?,
        _ => return Ok(Any),
    };
    let value = match m.require(ty)?.op() {
        IrOp::Int64Type | IrOp::UInt64Type => b.get_int_value(ty, raw as i64)?,
        IrOp::IntType | IrOp::UIntType => b.get_int_value(ty, raw as u32 as i64)?,
        IrOp::IntPtrType | IrOp::UIntPtrType => {
            let Some(target) = target else { return Ok(Any) };
            b.get_int_value(
                ty,
                if target.pointer_size == 8 {
                    raw as i64
                } else {
                    raw as u32 as i64
                },
            )?
        }
        IrOp::FloatType => b.get_float_value(ty, f64::from_bits(widen_f32_bits(raw as u32)))?,
        IrOp::DoubleType => b.get_float_value(ty, f64::from_bits(raw))?,
        _ => return Ok(Any),
    };
    Ok(Constant(value))
}

fn compare(m: &IrModule, op: IrOp, a: InstId, b: InstId) -> Result<bool, IrError> {
    let (ta, tb) = (data_op(m, a)?, data_op(m, b)?);
    let (va, vb) = (bits(m, a)?, bits(m, b)?);
    if floating(ta) || floating(tb) {
        let (x, y) = (f64::from_bits(va), f64::from_bits(vb));
        return Ok(match op {
            IrOp::Eql => x == y,
            IrOp::Neq => x != y,
            IrOp::Geq => x >= y,
            IrOp::Leq => x <= y,
            IrOp::Greater => x > y,
            IrOp::Less => x < y,
            _ => unreachable!(),
        });
    }
    let x = MathIntValue::new(integral(ta).ok_or(IrError::InvalidPayload)?, va as i64);
    let y = MathIntValue::new(integral(tb).ok_or(IrError::InvalidPayload)?, vb as i64);
    let result = match op {
        IrOp::Eql => MathIntOps::comp_eql(x, y),
        IrOp::Neq => MathIntOps::comp_neq(x, y),
        IrOp::Geq => MathIntOps::comp_geq(x, y),
        IrOp::Leq => MathIntOps::comp_leq(x, y),
        IrOp::Greater => MathIntOps::comp_greater(x, y),
        IrOp::Less => MathIntOps::comp_less(x, y),
        _ => unreachable!(),
    };
    Ok(!result.value.is_zero())
}

fn arithmetic(
    b: &mut IrBuilder<'_>,
    op: IrOp,
    ty: InstId,
    left: InstId,
    right: Option<InstId>,
) -> Result<Value, IrError> {
    let m = b.module();
    let kind = m.require(ty)?.op();
    if matches!(
        op,
        IrOp::Eql | IrOp::Neq | IrOp::Leq | IrOp::Geq | IrOp::Greater | IrOp::Less
    ) {
        let result = compare(m, op, left, right.ok_or(IrError::InvalidOperand)?)?;
        return Ok(Constant(b.get_bool_value(result)?));
    }
    let x = bits(m, left)?;
    let y = right.map(|id| bits(m, id)).transpose()?.unwrap_or(0);
    if floating(kind) {
        let (a, c) = (f64::from_bits(x), f64::from_bits(y));
        let result = match op {
            IrOp::Neg => -a,
            IrOp::Add => a + c,
            IrOp::Sub => a - c,
            IrOp::Mul => a * c,
            IrOp::Div => a / c,
            IrOp::FRem | IrOp::IRem => a % c,
            _ => return Ok(Any),
        };
        return Ok(Constant(b.get_float_value(ty, result)?));
    }
    let Some(int) = integral(kind) else {
        return Ok(Any);
    };
    let (a, c) = (x as i64, y as i64);
    let signed = int.is_signed() || kind == IrOp::BoolType;
    let result = match op {
        IrOp::Neg if kind != IrOp::BoolType => a.wrapping_neg(),
        IrOp::Add => a.wrapping_add(c),
        IrOp::Sub => a.wrapping_sub(c),
        IrOp::Mul => a.wrapping_mul(c),
        IrOp::Div | IrOp::IRem | IrOp::FRem if c == 0 => return Ok(Any),
        IrOp::Div if signed => a.wrapping_div(c),
        IrOp::Div => (x / y) as i64,
        IrOp::IRem | IrOp::FRem if signed => a.wrapping_rem(c),
        IrOp::IRem | IrOp::FRem => (x % y) as i64,
        IrOp::And => i64::from(a != 0 && c != 0),
        IrOp::Or => i64::from(a != 0 || c != 0),
        IrOp::Not => i64::from(a == 0),
        IrOp::BitNot => !a,
        IrOp::BitAnd => a & c,
        IrOp::BitOr => a | c,
        IrOp::BitXor => a ^ c,
        IrOp::Lsh | IrOp::Rsh => {
            let width = m.maybe_int_type_width(ty)?.unwrap_or(64);
            if y >= u64::from(width) {
                if op == IrOp::Rsh && signed && a < 0 {
                    -1
                } else {
                    0
                }
            } else if op == IrOp::Lsh {
                (x << y) as i64
            } else if signed {
                a >> y
            } else {
                (x >> y) as i64
            }
        }
        _ => return Ok(Any),
    };
    Ok(Constant(b.get_int_value(ty, result)?))
}

#[derive(Default)]
struct Context {
    code: Option<InstId>,
    values: HashMap<InstId, Value>,
    executed: HashSet<InstId>,
    cfg: Vec<InstId>,
    ssa: Vec<InstId>,
}
type PassResult<T> = Result<T, IrDiagnosticError>;

impl Context {
    fn value(
        &self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        mut id: InstId,
    ) -> PassResult<Value> {
        let mut visited = HashSet::new();
        loop {
            let m = b.module();
            let inst = m.require(id)?;
            if literal(inst.op()) {
                return Ok(Constant(id));
            }
            if let Some(&value) = self.values.get(&id) {
                return Ok(value);
            }
            let parent = m.match_id_through_attributed_type(inst.parent(), |op| {
                op.main_op() == IrOp::Block
            })?;
            if let Some(block) = parent {
                return Ok(if m.require(block)?.parent() == self.code {
                    Unknown
                } else {
                    Any
                });
            }
            if self.code.is_none() {
                return Ok(Unknown);
            }
            let Some(resolve) = shared.resolve.as_deref_mut() else {
                return Ok(Any);
            };
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency.into());
            }
            let next = resolve(b, id)?;
            if next == id {
                return Ok(Any);
            }
            id = next;
        }
    }

    fn interpret(
        &self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        id: InstId,
    ) -> PassResult<Value> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = operation(inst.op());
        if literal(op) {
            return Ok(Constant(id));
        }
        if op != IrOp::DefaultConstruct && !is_evaluable_op_code(op) {
            return Ok(Any);
        }
        let Some(ty) = m.data_type(id)? else {
            return Ok(Any);
        };
        if m.match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                || op.is_in(IrOp::FirstPackedFloatType, IrOp::LastPackedFloatType)
        })?
        .is_none()
        {
            return Ok(Any);
        }
        if op == IrOp::DefaultConstruct {
            let kind = m.require(ty)?.op();
            return Ok(Constant(if kind == IrOp::BoolType {
                b.get_bool_value(false)?
            } else if integral(kind).is_some() {
                b.get_int_value(ty, 0)?
            } else if float_or_packed(kind) {
                b.get_float_value(ty, 0.0)?
            } else {
                return Ok(Any);
            }));
        }
        if cast(op) && inst.operand_count() != 1 {
            return Ok(Any);
        }
        let arg = |b: &mut IrBuilder<'_>, shared: &mut Shared<'_, '_>, i| {
            let operand = b.module().require(id)?.required_operand(i)?;
            self.value(b, shared, operand)
        };
        // Evaluate in native argument order. A known zero divisor diagnoses
        // even when the dividend has no known value.
        let third = if op == IrOp::Select {
            arg(b, shared, 2)?
        } else {
            Unknown
        };
        let unary = cast(op) || matches!(op, IrOp::BitCast | IrOp::Neg | IrOp::Not | IrOp::BitNot);
        let second = if unary { Unknown } else { arg(b, shared, 1)? };
        if matches!(op, IrOp::Div | IrOp::IRem | IrOp::FRem)
            && let Constant(divisor) = second
            && b.module()
                .is_integral_type(b.module().data_type(divisor)?)?
            && bits(b.module(), divisor)? == 0
        {
            if let Some(sink) = shared.sink.as_deref_mut() {
                emit_generated(
                    sink,
                    b"divideByZero",
                    &[(
                        "location",
                        DiagnosticValue::Location(b.module().require(id)?.source_loc),
                    )],
                )?;
            }
            return Ok(Any);
        }
        let first = arg(b, shared, 0)?;
        let Constant(left) = first else {
            return Ok(first);
        };
        if op == IrOp::Select {
            return Ok(if bits(b.module(), left)? != 0 {
                second
            } else {
                third
            });
        }
        if cast(op) {
            return Ok(convert(b, ty, left)?);
        }
        if op == IrOp::BitCast {
            return Ok(bit_cast(b, ty, left, shared.target)?);
        }
        let right = if unary {
            None
        } else if let Constant(value) = second {
            Some(value)
        } else {
            return Ok(second);
        };
        Ok(arithmetic(b, op, ty, left, right)?)
    }

    fn publish(&mut self, m: &IrModule, id: InstId, old: Value, new: Value) -> Result<(), IrError> {
        if old != new {
            self.values.insert(id, new);
            self.ssa.extend(m.uses(id)?.map(|edge| edge.user));
        }
        Ok(())
    }

    fn update(
        &mut self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        id: InstId,
    ) -> PassResult<()> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        if op.main_op() == IrOp::Param {
            return Ok(());
        }
        if op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst) {
            if op.is_in(
                IrOp::FirstUnconditionalBranch,
                IrOp::LastUnconditionalBranch,
            ) {
                let target = inst.required_operand(0)?;
                self.cfg.push(target);
                let args = m.branch_arguments(id)?.collect::<Vec<_>>();
                let params = m.block_params(target)?.collect::<Vec<_>>();
                if args.len() > params.len() {
                    return Err(IrError::InvalidControlFlow.into());
                }
                for (arg, param) in args.into_iter().zip(params) {
                    let old = self.value(b, shared, param)?;
                    if old == Any {
                        continue;
                    }
                    let arg = self.value(b, shared, arg.ok_or(IrError::InvalidOperand)?)?;
                    self.publish(b.module(), param, old, old.meet(arg))?;
                }
            } else if matches!(op, IrOp::ConditionalBranch | IrOp::IfElse | IrOp::Switch) {
                let condition = inst.required_operand(0)?;
                let value = self.value(b, shared, condition)?;
                let m = b.module();
                if let Constant(lit) = value
                    && let Some(target) = destination(m, id, lit)?
                {
                    self.cfg.push(target);
                } else {
                    let inst = m.require(id)?;
                    if op == IrOp::Switch {
                        for i in (4..inst.operand_count() as usize).step_by(2) {
                            self.cfg.push(inst.required_operand(i)?);
                        }
                    } else {
                        self.cfg.push(inst.required_operand(1)?);
                    }
                    self.cfg.push(inst.required_operand(2)?);
                }
            } else if op == IrOp::TargetSwitch {
                for i in (2..inst.operand_count() as usize).step_by(2) {
                    self.cfg.push(inst.required_operand(i)?);
                }
            }
            return Ok(());
        }
        let old = self.value(b, shared, id)?;
        if old != Any {
            let new = self.interpret(b, shared, id)?;
            self.publish(b.module(), id, old, new)?;
        }
        Ok(())
    }

    fn global_scope(
        &mut self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        scope: InstId,
    ) -> PassResult<()> {
        let children = b.module().children(scope)?.collect::<Vec<_>>();
        for id in children {
            if is_evaluable_op_code(operation(b.module().require(id)?.op())) {
                self.update(b, shared, id)?;
            }
        }
        while !self.ssa.is_empty() {
            let id = self.ssa.swap_remove(0);
            let inst = b.module().require(id)?;
            if inst.parent() == Some(scope) && is_evaluable_op_code(operation(inst.op())) {
                self.update(b, shared, id)?;
            }
        }
        let children = b.module().children(scope)?.collect::<Vec<_>>();
        for id in children {
            if let Some(inst) = b.module().inst(id)
                && is_evaluable_op_code(operation(inst.op()))
                && let Constant(value) = self.value(b, shared, id)?
                && value != id
            {
                b.replace_uses(id, value)?;
                b.retire_siblings(&[id])?;
            }
        }
        Ok(())
    }

    fn globals(&mut self, b: &mut IrBuilder<'_>, shared: &mut Shared<'_, '_>) -> PassResult<()> {
        let root = b.module().root();
        self.global_scope(b, shared, root)?;
        let children = b.module().children(root)?.collect::<Vec<_>>();
        for id in children {
            if matches!(
                b.module().require(id)?.op(),
                IrOp::StructType | IrOp::ClassType | IrOp::InterfaceType | IrOp::WitnessTable
            ) {
                self.global_scope(b, shared, id)?;
            }
        }
        Ok(())
    }

    fn apply(
        &mut self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        code: InstId,
    ) -> PassResult<bool> {
        let blocks = b.module().children(code)?.collect::<Vec<_>>();
        let Some(&entry) = blocks.first() else {
            return Ok(false);
        };
        self.cfg.push(entry);
        for param in b.module().block_params(entry)? {
            self.values.insert(param, Any);
        }
        // Slang's fastRemoveAt(0) replaces the front with the last item.
        while !self.cfg.is_empty() || !self.ssa.is_empty() {
            while !self.cfg.is_empty() {
                let block = self.cfg.swap_remove(0);
                if self.executed.insert(block) {
                    let children = b
                        .module()
                        .decorations_and_children(block)?
                        .collect::<Vec<_>>();
                    for id in children {
                        self.update(b, shared, id)?;
                    }
                }
            }
            while !self.ssa.is_empty() {
                let id = self.ssa.swap_remove(0);
                let m = b.module();
                if let Some(block) = m
                    .match_id_through_attributed_type(m.require(id)?.parent(), |op| {
                        op.main_op() == IrOp::Block
                    })?
                    && m.require(block)?.parent() == Some(code)
                    && self.executed.contains(&block)
                {
                    self.update(b, shared, id)?;
                }
            }
        }

        let mut remove = Vec::new();
        for &block in &blocks {
            let children = b
                .module()
                .decorations_and_children(block)?
                .collect::<Vec<_>>();
            for id in children {
                if let Constant(value) = self.value(b, shared, id)?
                    && value != id
                {
                    b.replace_uses(id, value)?;
                    if !b.module_mut().might_have_side_effects(
                        id,
                        SideEffectAnalysisOptions::None,
                        None,
                    )? && b.module().require(id)?.op() != IrOp::Param
                    {
                        remove.push(id);
                    }
                }
            }
        }
        let mut changed = !remove.is_empty();
        b.retire_siblings(&remove)?;
        for &block in &blocks {
            let m = b.module();
            if let Some(term) = m.block_terminator(block)? {
                let inst = m.require(term)?;
                if matches!(
                    inst.op(),
                    IrOp::Switch | IrOp::IfElse | IrOp::ConditionalBranch
                ) && let Some(cond) = inst.checked_operand(0)?
                    && let Some(target) = destination(m, term, cond)?
                {
                    b.set_insert_location(InsertLocation::Before(term));
                    b.emit_branch(target, &[])?;
                    b.retire_siblings(&[term])?;
                    changed = true;
                }
            }
        }

        // Keep structural labels referenced from reachable code, clearing
        // the entire dead region before deciding which labels survive.
        let dead = blocks
            .into_iter()
            .filter(|block| !self.executed.contains(block))
            .collect::<Vec<_>>();
        let mut contents = Vec::new();
        for &block in &dead {
            contents.extend(b.module().decorations_and_children(block)?);
        }
        // Checkpoint metadata may retain weak references into the dead region.
        let mut deferred = Vec::new();
        for child in contents {
            b.detach_dead_subtree(child, &mut deferred)?;
        }
        b.retire_deferred(deferred)?;
        for block in dead {
            if b.module().require(block)?.first_use().is_none() {
                b.retire_siblings(&[block])?;
            } else {
                b.set_insert_location(InsertLocation::AtEnd(block));
                b.emit_unreachable()?;
            }
        }
        Ok(changed)
    }

    fn recurse(
        &self,
        b: &mut IrBuilder<'_>,
        shared: &mut Shared<'_, '_>,
        root: InstId,
    ) -> PassResult<bool> {
        let mut changed = false;
        let mut work = vec![root];
        while let Some(id) = work.pop() {
            let m = b.module();
            if let Some(code) = m.match_id_through_attributed_type(Some(id), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })? {
                let mut local = Self {
                    code: Some(code),
                    values: self.values.clone(),
                    ..Self::default()
                };
                changed |= b.with_fresh_context(|b| local.apply(b, shared, code))?;
            }
            let m = b.module();
            let start = work.len();
            for child in m.decorations_and_children(id)? {
                if matches!(
                    m.require(child)?.op(),
                    IrOp::Func | IrOp::Block | IrOp::Generic
                ) {
                    work.push(child);
                }
            }
            work[start..].reverse();
        }
        Ok(changed)
    }
}

fn destination(m: &IrModule, id: InstId, condition: InstId) -> Result<Option<InstId>, IrError> {
    let inst = m.require(id)?;
    if inst.op() == IrOp::Switch {
        let Some(lit) =
            m.match_id_through_attributed_type(Some(condition), |op| op.main_op() == IrOp::IntLit)?
        else {
            return Ok(None);
        };
        let value = m.int_value(lit)?;
        for i in (4..inst.operand_count() as usize).step_by(2) {
            if let Some(key) = m
                .match_id_through_attributed_type(inst.checked_operand(i - 1)?, |op| {
                    op.main_op() == IrOp::IntLit
                })?
                && m.int_value(key)? == value
            {
                return Ok(Some(inst.required_operand(i)?));
            }
        }
        return Ok(Some(inst.required_operand(2)?));
    }
    if let Some(lit) =
        m.match_id_through_attributed_type(Some(condition), |op| op.main_op() == IrOp::BoolLit)?
    {
        return Ok(Some(inst.required_operand(if bits(m, lit)? != 0 {
            1
        } else {
            2
        })?));
    }
    Ok(None)
}

pub fn apply_sparse_conditional_constant_propagation(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    sink: Option<&mut DiagnosticSink>,
) -> PassResult<bool> {
    apply_module(module, target, sink, true)
}

pub fn apply_sparse_conditional_constant_propagation_for_global_scope(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    sink: Option<&mut DiagnosticSink>,
) -> PassResult<bool> {
    apply_module(module, target, sink, false)
}

fn apply_module(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    sink: Option<&mut DiagnosticSink>,
    recurse: bool,
) -> PassResult<bool> {
    if sink.as_ref().is_some_and(|s| s.error_count() != 0) {
        return Ok(false);
    }
    IrBuilder::new(module).transact_result(|b| {
        let mut shared = Shared {
            target,
            sink,
            resolve: None,
        };
        let mut context = Context::default();
        context.globals(b, &mut shared)?;
        // Upstream reports only function changes, even if globals folded.
        if recurse {
            let root = b.module().root();
            context.recurse(b, &mut shared, root)
        } else {
            Ok(false)
        }
    })
}

pub fn apply_sparse_conditional_constant_propagation_for_inst<'r>(
    module: &mut IrModule,
    inst: InstId,
    target: Option<LayoutTarget>,
    sink: Option<&mut DiagnosticSink>,
    resolve: Option<&'r mut ResolveInst<'r>>,
) -> PassResult<bool> {
    if sink.as_ref().is_some_and(|s| s.error_count() != 0) {
        return Ok(false);
    }
    IrBuilder::new(module).transact_result(|b| {
        Context::default().recurse(
            b,
            &mut Shared {
                target,
                sink,
                resolve,
            },
            inst,
        )
    })
}

pub fn try_constant_fold_inst(
    module: &mut IrModule,
    target: Option<LayoutTarget>,
    inst: InstId,
) -> Result<InstId, IrError> {
    IrBuilder::new(module).transact(|b| fold_in_builder(b, target, inst))
}

pub(crate) fn fold_in_builder(
    b: &mut IrBuilder<'_>,
    target: Option<LayoutTarget>,
    inst: InstId,
) -> Result<InstId, IrError> {
    b.with_fresh_context(|b| {
        let mut shared = Shared {
            target,
            ..Shared::default()
        };
        let value = Context::default()
            .interpret(b, &mut shared, inst)
            .map_err(|e| match e {
                IrDiagnosticError::Ir(err) => err,
                IrDiagnosticError::Emission(_) => unreachable!("no diagnostic sink"),
            })?;
        if let Constant(value) = value
            && value != inst
        {
            b.replace_uses(inst, value)?;
            Ok(value)
        } else {
            Ok(inst)
        }
    })
}
