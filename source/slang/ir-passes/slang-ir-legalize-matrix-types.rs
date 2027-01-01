// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-legalize-matrix-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_layout::is_metal_target,
    ir_missing_return::{is_khronos_target, is_wgpu_target},
    ir_util::{is_cpu_target_via_llvm, try_get_constant_int_lit},
};
use indexmap::IndexMap;

#[derive(Clone, Copy)]
enum Policy {
    All,
    IntegerAndBool,
}

impl Policy {
    fn for_target(target: i32, emit_cpu_via_llvm: bool) -> Option<Self> {
        if is_cpu_target_via_llvm(target, emit_cpu_via_llvm) {
            Some(Self::All)
        } else if is_khronos_target(target) || is_wgpu_target(target) || is_metal_target(target) {
            Some(Self::IntegerAndBool)
        } else {
            None
        }
    }
    fn lower(self, m: &IrModule, ty: InstId) -> Result<bool, IrError> {
        if matches!(self, Self::All) {
            return Ok(true);
        }
        let element = m.require(ty)?.checked_operand(0)?;
        Ok(
            m.match_through_attributed_type(element, |op| op.main_op() == IrOp::BoolType)?
                .is_some()
                || m.is_integral_type(element)?,
        )
    }
}

/// Buffer lowering queries this before matrix legalization erases the layout.
pub fn is_matrix_type_legalized_to_vector_array(
    m: &IrModule,
    target: i32,
    emit_cpu_via_llvm: bool,
    ty: InstId,
) -> Result<bool, IrError> {
    let Some(policy) = Policy::for_target(target, emit_cpu_via_llvm) else {
        return Ok(false);
    };
    policy.lower(m, ty)
}

fn matrix(m: &IrModule, id: Option<InstId>) -> Result<Option<InstId>, IrError> {
    m.match_id_through_attributed_type(id, |op| op.main_op() == IrOp::MatrixType)
}

fn dimension(m: &IrModule, id: Option<InstId>) -> Result<usize, IrError> {
    let value = try_get_constant_int_lit(m, id)?.ok_or(IrError::InvalidOperand)?;
    usize::try_from(value).map_err(|_| IrError::InvalidOperand)
}

struct Shape {
    element: Option<InstId>,
    rows: Option<InstId>,
    cols: Option<InstId>,
}

impl Shape {
    fn read(m: &IrModule, ty: InstId) -> Result<Self, IrError> {
        let inst = m.require(ty)?;
        Ok(Self {
            element: inst.checked_operand(0)?,
            rows: inst.checked_operand(1)?,
            cols: inst.checked_operand(2)?,
        })
    }
    fn literal_dimensions(&mut self, m: &IrModule) -> Result<(usize, usize), IrError> {
        let literal = |op: IrOp| op.main_op() == IrOp::IntLit;
        self.rows = m.match_id_through_attributed_type(self.rows, literal)?;
        self.cols = m.match_id_through_attributed_type(self.cols, literal)?;
        Ok((dimension(m, self.rows)?, dimension(m, self.cols)?))
    }
    fn types(&self, b: &mut IrBuilder<'_>) -> Result<(InstId, InstId), IrError> {
        let vector = b.get_type(IrOp::VectorType, &[self.element, self.cols])?;
        let array = b.get_array_type(vector, self.rows, None)?;
        Ok((vector, array))
    }
}

struct Context {
    policy: Policy,
    replacements: IndexMap<InstId, InstId>,
}

impl Context {
    fn needs_lowering(&self, m: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
        match matrix(m, ty)? {
            Some(ty) => self.policy.lower(m, ty),
            None => Ok(false),
        }
    }

    fn replacement(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<InstId, IrError> {
        if let Some(&new) = self.replacements.get(&id) {
            return Ok(new);
        }
        let mut result = id;
        if let Some(ty) = matrix(b.module(), Some(id))?
            && self.policy.lower(b.module(), ty)?
        {
            let shape = Shape::read(b.module(), ty)?;
            result = b
                .with_insert_location(InsertLocation::Before(ty), |b| shape.types(b))?
                .1;
        }
        let m = b.module();
        if let Some(ty) = matrix(m, m.data_type(id)?)? {
            let operand = m.require(id)?.operands().next().flatten();
            let operand_ty = operand.map(|v| m.data_type(v)).transpose()?.flatten();
            if self.policy.lower(m, ty)? || self.needs_lowering(m, operand_ty)? {
                result = b.with_insert_location(InsertLocation::Before(id), |b| {
                    self.produce(b, id, ty)
                })?;
            }
        }
        self.replacements.insert(id, result);
        Ok(result)
    }

    fn construct(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        mut shape: Shape,
    ) -> Result<InstId, IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let (rows, cols) = shape.literal_dimensions(m)?;
        let mut vectors = Vec::new();
        if inst.op() == IrOp::MakeMatrixFromScalar {
            if inst.operand_count() != 1 {
                return Err(IrError::InvalidOperand);
            }
            let value = inst.required_operand(0)?;
            let scalar = self.replacement(b, value)?;
            let (vector, array) = shape.types(b)?;
            let row = b.emit_make_vector(Some(vector), &vec![Some(scalar); cols])?;
            return b.emit_make_array(Some(array), &vec![Some(row); rows]);
        }
        let count = inst.operand_count() as usize;
        let (vector, array) = shape.types(b)?;
        if rows.checked_mul(cols) == Some(count) {
            let mut index = 0;
            for _ in 0..rows {
                let mut elements = Vec::new();
                for _ in 0..cols {
                    let item = b.module().require(id)?.required_operand(index)?;
                    elements.push(Some(self.replacement(b, item)?));
                    index += 1;
                }
                vectors.push(Some(b.emit_make_vector(Some(vector), &elements)?));
            }
        } else if count == rows {
            for i in 0..rows {
                let arg = b.module().require(id)?.required_operand(i)?;
                let row = self.replacement(b, arg)?;
                let m = b.module();
                let ty = m
                    .match_through_attributed_type(m.data_type(row)?, |op| {
                        op.main_op() == IrOp::VectorType
                    })?
                    .ok_or(IrError::InvalidOperand)?;
                if dimension(m, ty.checked_operand(1)?)? != cols {
                    return Err(IrError::InvalidOperand);
                }
                vectors.push(Some(row));
            }
        } else {
            return Err(IrError::InvalidOperand);
        }
        b.emit_make_array(Some(array), &vectors)
    }

    fn produce(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        ty: InstId,
    ) -> Result<InstId, IrError> {
        let inst = b.module().require(id)?;
        let op = inst.op();
        let mut shape = Shape::read(b.module(), ty)?;
        let (arity, comparison) = match op {
            IrOp::MakeMatrix | IrOp::MakeMatrixFromScalar => return self.construct(b, id, shape),
            IrOp::Add
            | IrOp::Sub
            | IrOp::Mul
            | IrOp::Div
            | IrOp::IRem
            | IrOp::FRem
            | IrOp::Lsh
            | IrOp::Rsh
            | IrOp::And
            | IrOp::Or
            | IrOp::BitAnd
            | IrOp::BitOr
            | IrOp::BitXor => (2, false),
            IrOp::Eql | IrOp::Neq | IrOp::Greater | IrOp::Less | IrOp::Geq | IrOp::Leq => (2, true),
            IrOp::Not
            | IrOp::BitNot
            | IrOp::Neg
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::CastIntToFloat
            | IrOp::CastFloatToInt => (1, false),
            _ => return Ok(id),
        };
        let mut operands = [None; 2];
        let mut extract = [false; 2];
        for i in 0..arity {
            let value = inst.required_operand(i)?;
            let m = b.module();
            let src = m.data_type(value)?;
            operands[i] = Some(value);
            extract[i] = if comparison {
                let matrix = matrix(m, src)?.is_some();
                if !matrix
                    && m.match_through_attributed_type(src, |op| {
                        op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                    })?
                    .is_none()
                {
                    return Err(IrError::InvalidOperand);
                }
                matrix
            } else {
                arity == 1 || self.needs_lowering(m, src)?
            };
        }
        if !extract[..arity].contains(&true) {
            return Err(IrError::InvalidOperand);
        }
        for i in 0..arity {
            let value = self.replacement(b, operands[i].ok_or(IrError::InvalidOperand)?)?;
            operands[i] = Some(value);
            if !comparison && !extract[i] {
                let m = b.module();
                if m.match_through_attributed_type(m.data_type(value)?, |op| {
                    op.main_op() == IrOp::VectorType
                        || op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                })?
                .is_none()
                {
                    return Err(IrError::InvalidOperand);
                }
            }
        }
        let (rows, _) = shape.literal_dimensions(b.module())?;
        if comparison {
            shape.element = Some(b.get_type(IrOp::BoolType, &[])?);
        }
        let (vector, array) = shape.types(b)?;
        // Comparison scalars are broadcast once. Mixed arithmetic retains
        // the original scalar or vector on its original side of the operator.
        if comparison {
            for i in 0..arity {
                if !extract[i] {
                    let scalar = operands[i].ok_or(IrError::InvalidOperand)?;
                    let element = b.module().data_type(scalar)?;
                    let row = b.get_type(IrOp::VectorType, &[element, shape.cols])?;
                    operands[i] = Some(b.emit_make_vector_from_scalar(row, scalar)?);
                }
            }
        }
        let mut results = Vec::new();
        for row in 0..rows {
            let index = b.get_default_int_value(row as i64)?;
            let mut args = operands;
            for i in 0..arity {
                if extract[i] {
                    let value = operands[i].ok_or(IrError::InvalidOperand)?;
                    args[i] = Some(b.emit_element_extract(value, index)?);
                }
            }
            results.push(Some(b.emit_inst(op, Some(vector), &args[..arity])?));
        }
        if arity == 1 && !self.policy.lower(b.module(), ty)? {
            b.emit_make_matrix(Some(ty), &results)
        } else {
            b.emit_make_array(Some(array), &results)
        }
    }
}

pub fn legalize_matrix_types(
    module: &mut IrModule,
    target: i32,
    emit_cpu_via_llvm: bool,
    _sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrError> {
    let Some(policy) = Policy::for_target(target, emit_cpu_via_llvm) else {
        return Ok(());
    };
    let mut needed = false;
    for id in module.children(module.root())? {
        if let Some(ty) = matrix(module, Some(id))?
            && policy.lower(module, ty)?
        {
            needed = true;
            break;
        }
    }
    if !needed {
        return Ok(());
    }
    IrBuilder::new(module).transact(|b| {
        let mut context = Context {
            policy,
            replacements: IndexMap::new(),
        };
        b.process_inst_worklist(|b, id, _| context.replacement(b, id).map(|_| ()), true)?;
        // Defer rewriting uses until every producer has been classified
        // using its original matrix type and its operands' original types.
        for (old, new) in context.replacements {
            if old != new && b.module().inst(old).is_some() {
                b.replace_uses(old, new)?;
                b.retire_siblings(&[old])?;
            }
        }
        Ok(())
    })
}
