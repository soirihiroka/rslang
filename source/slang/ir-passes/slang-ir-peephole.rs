// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-peephole.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    downstream_compiler::FloatingPointMode,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, TypeLayoutRuleName, is_ir_type_op},
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutError, LayoutTarget, SizeAndAlignment, TypeLayoutRules,
        get_type_layout_rule_name_from_op, layout_in_builder,
    },
    ir_sccp::fold_in_builder,
    ir_util::{
        self, are_known_equal_shape_elements, emit_pack_like_in_builder, get_matrix_element_type,
        get_vector_element_type, is_child_inst_of, is_descriptor_handle_represented_as_uint64,
        is_one, is_zero, struct_fields, try_get_constant_int_lit,
    },
    type_system_shared::TEXTURE_IS_COMBINED_PARAMETER_INDEX,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Default)]
pub struct PeepholeOptimizationOptions {
    pub is_prelinking: bool,
}
impl PeepholeOptimizationOptions {
    pub const fn prelinking() -> Self {
        Self {
            is_prelinking: true,
        }
    }
}

#[derive(Clone, Copy)]
pub struct PeepholeTarget {
    pub layout: LayoutTarget,
    pub emit_spirv_directly: bool,
    pub minimum_optimizations: bool,
}

type Fold = Result<Option<InstId>, IrError>;
fn required(id: Option<InstId>) -> Result<InstId, IrError> {
    id.ok_or(IrError::InvalidOperand)
}
fn typed(m: &IrModule, id: InstId) -> Result<InstId, IrError> {
    required(m.data_type(id)?)
}
fn as_op(m: &IrModule, id: Option<InstId>, op: IrOp) -> Fold {
    m.match_id_through_attributed_type(id, |candidate| candidate.main_op() == op)
}
fn arg(m: &IrModule, id: InstId, index: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(index)
}
fn args(m: &IrModule, id: InstId) -> Result<Vec<InstId>, IrError> {
    m.require(id)?.operands().map(required).collect()
}

fn nested(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    for value in m.require(id)?.operands() {
        if matches!(
            m.require(required(value)?)?.op(),
            IrOp::MakeValuePack
                | IrOp::Expand
                | IrOp::TypePack
                | IrOp::ExpandTypeOrVal
                | IrOp::TrimFirstOfPack
                | IrOp::TrimLastOfPack
                | IrOp::ShapeConcat
                | IrOp::ShapePermute
                | IrOp::ShapeSwap
                | IrOp::ShapeReduce
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn concrete_pack(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(matches!(m.require(id)?.op(), IrOp::MakeValuePack | IrOp::MakeTuple) && !nested(m, id)?)
}

fn arithmetic(b: &mut IrBuilder<'_>, id: InstId, fast: bool) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let ty = inst.full_type();
    let (x, y) = (inst.required_operand(0)?, inst.required_operand(1)?);
    let unsafe_math = fast || m.is_integral_scalar_or_composite_type(m.data_type(id)?)?;
    let candidate = match inst.op() {
        IrOp::Add | IrOp::ConstexprAdd | IrOp::Or | IrOp::ConstexprOr => {
            let or = matches!(inst.op(), IrOp::Or | IrOp::ConstexprOr);
            if is_zero(m, x)? {
                y
            } else if is_zero(m, y)? {
                x
            } else if or && is_one(m, y)? {
                y
            } else if or && is_one(m, x)? {
                x
            } else {
                return Ok(None);
            }
        }
        IrOp::Sub | IrOp::ConstexprSub => {
            if is_zero(m, y)? {
                x
            } else if x == y {
                let ty = typed(m, id)?;
                required(b.emit_default_construct(ty, true)?)?
            } else {
                return Ok(None);
            }
        }
        IrOp::Mul | IrOp::ConstexprMul => {
            if is_one(m, x)? {
                y
            } else if is_one(m, y)? || unsafe_math && is_zero(m, x)? {
                x
            } else if unsafe_math && is_zero(m, y)? {
                y
            } else {
                return Ok(None);
            }
        }
        IrOp::Div | IrOp::ConstexprDiv => {
            if unsafe_math && is_zero(m, x)? || is_one(m, y)? {
                x
            } else {
                return Ok(None);
            }
        }
        IrOp::And | IrOp::ConstexprAnd => {
            if is_zero(m, x)? {
                x
            } else if is_zero(m, y)? {
                y
            } else if is_one(m, y)? {
                x
            } else if is_one(m, x)? {
                y
            } else {
                return Ok(None);
            }
        }
        _ => return Ok(None),
    };
    let m = b.module();
    let cty = m.require(candidate)?.full_type();
    if cty == ty {
        return Ok(Some(candidate));
    }
    if let Some(vector) = as_op(m, ty, IrOp::VectorType)?
        && m.require(vector)?.checked_operand(0)? == cty
    {
        return b.emit_make_vector_from_scalar(ty, candidate).map(Some);
    }
    Ok(None)
}

fn cast_composite(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let source = arg(m, id, 0)?;
    let op = m.require(source)?.op();
    if !matches!(op, IrOp::MakeVector | IrOp::MakeMatrix) {
        return Ok(None);
    }
    let dest = m.data_type(id)?;
    let elem = if as_op(m, dest, IrOp::MatrixType)?.is_some() {
        get_matrix_element_type(m, dest)?
    } else if as_op(m, dest, IrOp::VectorType)?.is_some() {
        get_vector_element_type(m, dest)?
    } else {
        return Ok(None);
    };
    let values = args(m, source)?;
    for &value in &values {
        if m.match_id_through_attributed_type(Some(value), |op| {
            op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
        })?
        .is_none()
        {
            return Ok(None);
        }
    }
    let cast = m.require(id)?.op();
    let mut elements = Vec::new();
    for value in values {
        elements.push(Some(b.emit_inst(cast, elem, &[Some(value)])?));
    }
    b.emit_inst(op, dest, &elements).map(Some)
}

fn fold_layout(b: &mut IrBuilder<'_>, id: InstId, target: LayoutTarget, in_generic: bool) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let op = inst.op();
    let operand = inst.required_operand(0)?;
    let natural = matches!(op, IrOp::GetNaturalStride | IrOp::GetNaturalAlignment);
    if natural && in_generic {
        return Ok(None);
    }
    let mut base = if !natural
        && let Some(ty) = m.match_id_through_attributed_type(Some(operand), is_ir_type_op)?
    {
        ty
    } else {
        typed(m, operand)?
    };
    let rules = if !natural && inst.operand_count() >= 2 {
        let rule = m.require(inst.required_operand(1)?)?.op();
        let Some(name) = get_type_layout_rule_name_from_op(rule, TypeLayoutRuleName::Natural)
        else {
            return Ok(None);
        };
        name
    } else {
        TypeLayoutRuleName::Natural
    };
    let Some(rules) = TypeLayoutRules::get(rules) else {
        return Ok(None);
    };
    if !natural && as_op(m, Some(base), IrOp::DescriptorHandleType)?.is_some() {
        base = if is_descriptor_handle_represented_as_uint64(
            m,
            Some(base),
            target.bindless_texture_nv,
        )? {
            b.get_type(IrOp::UInt64Type, &[])?
        } else {
            let uint = b.get_type(IrOp::UIntType, &[])?;
            b.get_vector_type(uint, 2)?
        };
    }
    let layout = match layout_in_builder(b, target, rules, base) {
        Ok(layout) => layout,
        Err(LayoutError::Ir(err)) => return Err(err),
        Err(_) => return Ok(None),
    };
    if !natural && layout.size == SizeAndAlignment::INDETERMINATE_SIZE {
        return Ok(None);
    }
    let value = match op {
        IrOp::SizeOf => layout.size,
        IrOp::AlignOf => i64::from(layout.alignment),
        IrOp::GetNaturalStride => layout.stride(),
        IrOp::GetNaturalAlignment => layout.stride() & layout.stride().wrapping_neg(),
        _ => unreachable!(),
    };
    b.get_int_value(typed(b.module(), id)?, value).map(Some)
}

fn fold_pack(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let op = inst.op();
    if matches!(op, IrOp::MakeValuePack | IrOp::MakeTuple) {
        let mut flat = Vec::new();
        let mut found = false;
        for value in inst.operands() {
            if let Some(pack) = as_op(m, value, IrOp::MakeValuePack)? {
                found = true;
                flat.extend(args(m, pack)?);
            } else {
                flat.push(required(value)?);
            }
        }
        if !found {
            return Ok(None);
        }
        return if op == IrOp::MakeTuple {
            b.emit_make_tuple_inferred(&flat)
        } else {
            b.emit_make_value_pack_inferred(&flat)
        }
        .map(Some);
    }
    let base = inst.required_operand(0)?;
    let pack = m.require(base)?;
    if op == IrOp::MakeCoopVectorFromValuePack {
        let Some(ty) = as_op(m, m.data_type(base)?, IrOp::TypePack)? else {
            return Ok(None);
        };
        let elements = m.require(ty)?.operands().collect::<Vec<_>>();
        let full = inst.full_type();
        let mut values = Vec::new();
        for (index, ty) in elements.into_iter().enumerate() {
            values.push(b.emit_get_tuple_element_constant_index(ty, base, index)?);
        }
        return b.emit_make_coop_vector(full, &values).map(Some);
    }
    let kind = pack.op();
    if !matches!(
        kind,
        IrOp::MakeTuple
            | IrOp::MakeValuePack
            | IrOp::MakeWitnessPack
            | IrOp::TupleType
            | IrOp::TypePack
    ) || nested(m, base)?
    {
        return Ok(None);
    }
    let count = pack.operand_count();
    if op == IrOp::GetTupleElement {
        if kind != IrOp::TupleType
            && let Some(index) = try_get_constant_int_lit(m, inst.checked_operand(1)?)?
            && (index as usize) < count as usize
        {
            return pack.checked_operand(index as usize);
        }
        return Ok(None);
    }
    if matches!(op, IrOp::ExtractFirstFromPack | IrOp::ExtractLastFromPack) {
        return Ok(if count == 0 {
            None
        } else {
            pack.operand(if op == IrOp::ExtractFirstFromPack {
                0
            } else {
                count - 1
            })
        });
    }
    let mut sliced = args(m, base)?;
    if op == IrOp::TrimLastOfPack {
        sliced.pop();
    } else if count > 0 {
        sliced.remove(0);
    }
    if matches!(kind, IrOp::TypePack | IrOp::TupleType) {
        let ops = sliced.iter().copied().map(Some).collect::<Vec<_>>();
        return b.get_type(kind, &ops).map(Some);
    }
    if kind == IrOp::MakeWitnessPack {
        let mut types = Vec::new();
        for &item in &sliced {
            types.push(m.require(item)?.full_type());
        }
        let ty = b.get_type(IrOp::TypePack, &types)?;
        let items = sliced.into_iter().map(Some).collect::<Vec<_>>();
        return b.emit_inst(kind, Some(ty), &items).map(Some);
    }
    if kind == IrOp::MakeTuple {
        b.emit_make_tuple_inferred(&sliced)
    } else {
        b.emit_make_value_pack_inferred(&sliced)
    }
    .map(Some)
}

fn fold_shape(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let base = inst.required_operand(0)?;
    if !concrete_pack(m, base)? {
        return Ok(None);
    }
    let mut values = args(m, base)?;
    let count = values.len();
    let index = |i| try_get_constant_int_lit(m, inst.checked_operand(i)?);
    match inst.op() {
        IrOp::ShapeSwap => {
            let (Some(a), Some(c)) = (index(1)?, index(2)?) else {
                return Ok(None);
            };
            if a == c {
                return Ok(Some(base));
            }
            if a < 0 || c < 0 || (a as usize) >= count || (c as usize) >= count {
                return Ok(None);
            }
            values.swap(a as usize, c as usize);
        }
        IrOp::ShapeReduce => {
            let Some(axis) = index(1)?.filter(|&i| i >= 0 && (i as usize) < count) else {
                return Ok(None);
            };
            let value = &mut values[axis as usize];
            let ty =
                required(m.match_id_through_attributed_type(m.data_type(*value)?, is_ir_type_op)?)?;
            *value = b.get_int_value(ty, 1)?;
        }
        IrOp::ShapeConcat | IrOp::ShapePermute => {
            let other = inst.required_operand(1)?;
            if !concrete_pack(m, other)? || m.require(other)?.operand_count() as usize != count {
                return Ok(None);
            }
            let right = args(m, other)?;
            if inst.op() == IrOp::ShapePermute {
                let mut seen = HashSet::new();
                let mut permuted = Vec::new();
                for item in right {
                    let Some(key) = try_get_constant_int_lit(m, Some(item))? else {
                        return Ok(None);
                    };
                    if key < 0 || (key as usize) >= count || !seen.insert(key as usize) {
                        return Ok(None);
                    }
                    permuted.push(values[key as usize]);
                }
                values = permuted;
            } else {
                let Some(axis) = index(2)?.filter(|&i| i >= 0 && (i as usize) < count) else {
                    return Ok(None);
                };
                for (i, (x, y)) in values.iter_mut().zip(right).enumerate() {
                    let m = b.module();
                    if i == axis as usize {
                        let ty = required(
                            m.match_id_through_attributed_type(m.data_type(*x)?, is_ir_type_op)?,
                        )?;
                        *x = b.emit_add(ty, *x, y)?;
                    } else if !are_known_equal_shape_elements(m, Some(*x), Some(y))? {
                        return Ok(None);
                    }
                }
            }
        }
        _ => unreachable!(),
    }
    let elements = values.into_iter().map(Some).collect::<Vec<_>>();
    emit_pack_like_in_builder(b, id, &elements)
}

fn fold_extract(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let base = inst.required_operand(0)?;
    let key = inst.checked_operand(1)?;
    let source = m.require(base)?;
    match (inst.op(), source.op()) {
        (IrOp::FieldExtract, IrOp::MakeStruct) => {
            let Some(ty) = as_op(m, m.data_type(base)?, IrOp::StructType)? else {
                return Ok(None);
            };
            let mut index = 0;
            for field in struct_fields(m, ty)? {
                let (field, ty) = field?;
                if as_op(m, ty, IrOp::VoidType)?.is_some() {
                    continue;
                }
                if m.require(field)?.checked_operand(0)? == key {
                    return Ok(source.operands().nth(index).flatten());
                }
                index += 1;
            }
            return Ok(None);
        }
        (IrOp::GetElement, IrOp::MakeArrayFromElement | IrOp::MakeVectorFromScalar) => {
            return source.checked_operand(0);
        }
        (IrOp::GetElement, IrOp::MakeArray | IrOp::MakeVector) => {
            let Some(index) = try_get_constant_int_lit(m, key)? else {
                return Ok(None);
            };
            if source.op() == IrOp::MakeArray {
                return Ok(source.operands().nth(index as usize).flatten());
            }
            let mut start = 0_i64;
            let items = args(m, base)?;
            for item in items {
                let ty = m.match_through_attributed_type(m.data_type(item)?, |op| {
                    matches!(op.main_op(), IrOp::VectorType | IrOp::MetalPackedVectorType)
                })?;
                if let Some(count) = ty.map(|ty| ty.checked_operand(1)).transpose()?.flatten() {
                    let Some(size) = try_get_constant_int_lit(m, Some(count))? else {
                        break;
                    };
                    let end = start.checked_add(size).ok_or(IrError::Capacity)?;
                    if (start..end).contains(&index) {
                        let offset = index - start;
                        return b.emit_element_extract_at_index(item, offset).map(Some);
                    }
                    start = end;
                } else {
                    if index == start {
                        return Ok(Some(item));
                    }
                    start = start.checked_add(1).ok_or(IrError::Capacity)?;
                }
            }
            return Ok(None);
        }
        _ => {}
    }
    let mut path = Vec::new();
    let mut chain = id;
    let mut seen = HashSet::new();
    while matches!(
        m.require(chain)?.op(),
        IrOp::GetElement | IrOp::FieldExtract
    ) {
        if !seen.insert(chain) {
            return Err(IrError::CyclicDependency);
        }
        let Some(key) = m.require(chain)?.checked_operand(1)? else {
            return Ok(None);
        };
        path.push(key);
        chain = arg(m, chain, 0)?;
    }
    path.reverse();
    let Some(update) = as_op(m, Some(chain), IrOp::UpdateElement)? else {
        return Ok(None);
    };
    let node = m.require(update)?;
    let keys = node.operands().skip(2).collect::<Vec<_>>();
    if keys.len() > path.len() {
        return Ok(None);
    }
    let mut equal = true;
    for (&key, &actual) in keys.iter().zip(&path) {
        if key == Some(actual) {
            continue;
        }
        equal = false;
        let different = as_op(m, Some(actual), IrOp::StructKey)?.is_some()
            || matches!((try_get_constant_int_lit(m,key)?,try_get_constant_int_lit(m,Some(actual))?),(Some(a),Some(c)) if a!=c);
        if different {
            let old = node.required_operand(0)?;
            return b.emit_element_extract_chain(old, &path).map(Some);
        }
    }
    if equal {
        let value = node.required_operand(1)?;
        return b
            .emit_element_extract_chain(value, &path[keys.len()..])
            .map(Some);
    }
    Ok(None)
}

fn fold_update(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let node = m.require(id)?;
    if node.operand_count() != 3 {
        return Ok(None);
    }
    let old = node.required_operand(0)?;
    let source = m.require(old)?;
    let key = node.checked_operand(2)?;
    let element = node.checked_operand(1)?;
    let mut values = Vec::new();
    let mut seen = HashSet::new();
    if let Some(index) = try_get_constant_int_lit(m, key)? {
        let Some(ty) = as_op(m, m.data_type(id)?, IrOp::ArrayType)? else {
            return Ok(None);
        };
        let Some(size) = try_get_constant_int_lit(m, m.array_element_count(ty)?)? else {
            return Ok(None);
        };
        let Ok(count) = usize::try_from(size) else {
            return Ok(None);
        };
        if matches!(source.op(), IrOp::MakeArray | IrOp::MakeArrayFromElement) {
            if count != 0 && source.operand_count() == 0 {
                return Ok(None);
            }
            values
                .try_reserve_exact(count)
                .map_err(|_| IrError::Capacity)?;
            for i in 0..count {
                let offset = if i < source.operand_count() as usize {
                    i
                } else {
                    0
                };
                values.push(if i as i64 == index {
                    element
                } else {
                    source.checked_operand(offset)?
                });
            }
        } else {
            // Walk newest to oldest. Earlier writes to an already covered
            // element do not contribute to the reconstructed array.
            let mut writes = HashMap::new();
            let mut current = Some(id);
            while let Some(update) = as_op(m, current, IrOp::UpdateElement)? {
                if !seen.insert(update) {
                    return Err(IrError::CyclicDependency);
                }
                let node = m.require(update)?;
                let Some(index) = try_get_constant_int_lit(m, node.checked_operand(2)?)? else {
                    break;
                };
                if (index as u64) >= count as u64 {
                    break;
                }
                if let Some(value) = node.checked_operand(1)? {
                    writes.entry(index as usize).or_insert(value);
                }
                current = node.checked_operand(0)?;
            }
            if writes.len() != count {
                return Ok(None);
            }
            values.extend((0..count).map(|i| Some(writes[&i])));
        }
        return b.emit_make_array(Some(ty), &values).map(Some);
    }
    if as_op(m, key, IrOp::StructKey)?.is_none() {
        return Ok(None);
    }
    let Some(ty) = as_op(m, m.data_type(id)?, IrOp::StructType)? else {
        return Ok(None);
    };
    if source.op() == IrOp::MakeStruct {
        for (i, field) in struct_fields(m, ty)?.enumerate() {
            let item = if m.require(field?.0)?.checked_operand(0)? == key {
                element
            } else {
                source.operands().nth(i).flatten()
            };
            if item.is_none() {
                return Ok(None);
            }
            values.push(item);
        }
    } else {
        let mut writes = HashMap::new();
        let mut current = Some(id);
        while let Some(update) = as_op(m, current, IrOp::UpdateElement)? {
            if !seen.insert(update) {
                return Err(IrError::CyclicDependency);
            }
            let node = m.require(update)?;
            if node.operand_count() != 3 {
                break;
            }
            let Some(field) = as_op(m, node.checked_operand(2)?, IrOp::StructKey)? else {
                break;
            };
            writes.entry(field).or_insert(node.checked_operand(1)?);
            current = node.checked_operand(0)?;
        }
        for field in struct_fields(m, ty)? {
            let Some(value) = writes.get(&arg(m, field?.0, 0)?) else {
                return Ok(None);
            };
            values.push(*value);
        }
    }
    b.emit_make_struct(Some(ty), &values).map(Some)
}

fn root_interface(m: &IrModule, mut ty: Option<InstId>) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    while let Some(spec) = as_op(m, ty, IrOp::Specialize)? {
        if !visited.insert(spec) {
            return Err(IrError::CyclicDependency);
        }
        ty = m.require(spec)?.checked_operand(0)?;
    }
    Ok(as_op(m, m.get_generic_return_value(ty)?, IrOp::InterfaceType)?.is_some())
}

fn texture(b: &mut IrBuilder<'_>, id: InstId, direct: bool) -> Fold {
    let m = b.module();
    let inst = m.require(id)?;
    let full = inst.full_type();
    if inst.op() == IrOp::LoadFromUninitializedMemory {
        if !direct || inst.first_use().is_none() {
            return Ok(None);
        }
        let Some(base) = m.match_through_attributed_type(m.data_type(id)?, |op| {
            op.is_in(IrOp::FirstTextureTypeBase, IrOp::LastTextureTypeBase)
        })?
        else {
            return Ok(None);
        };
        let index = TEXTURE_IS_COMBINED_PARAMETER_INDEX as usize;
        let flag = base.required_operand(index)?;
        if m.int_value(flag)? == 0 {
            return Ok(None);
        }
        // Preserve the concrete texture opcode and flag type.
        let op = base.op();
        let mut operands = base.operands().collect::<Vec<_>>();
        let flag_ty = typed(m, flag)?;
        operands[index] = Some(b.get_int_value(flag_ty, 0)?);
        let ty = b.get_type(op, &operands)?;
        let texture = b.emit_load_from_uninitialized_memory(ty)?;
        let sampler_ty = b.get_type(IrOp::SamplerStateType, &[])?;
        let sampler = b.emit_load_from_uninitialized_memory(sampler_ty)?;
        return b
            .emit_make_combined_texture_sampler(required(full)?, texture, sampler)
            .map(Some);
    }
    let value = inst.checked_operand(0)?;
    if let Some(combined) = as_op(m, value, IrOp::MakeCombinedTextureSampler)? {
        let part = arg(
            m,
            combined,
            usize::from(inst.op() == IrOp::CombinedTextureSamplerGetSampler),
        )?;
        if m.require(part)?.full_type() == full {
            return Ok(Some(part));
        }
        if as_op(m, Some(part), IrOp::LoadFromUninitializedMemory)?.is_some() {
            return b.emit_load_from_uninitialized_memory(full).map(Some);
        }
    } else if as_op(m, value, IrOp::Poison)?.is_some() {
        return b.get_poison(full).map(Some);
    }
    Ok(None)
}

fn builtin_cast(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let dest = required(m.require(id)?.full_type())?;
    let value = arg(m, id, 0)?;
    if let Some(result) = b.emit_cast(dest, value, false)? {
        return Ok(Some(result));
    }
    let m = b.module();
    let array = |ty| {
        m.match_id_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        })
    };
    let src = m.data_type(value)?;
    let (from, to, op, cast) = if let Some(from) = as_op(m, src, IrOp::VectorType)? {
        let Some(to) = array(Some(dest))? else {
            return Ok(None);
        };
        (from, to, IrOp::MakeArray, false)
    } else if let Some(from) = array(src)? {
        if let Some(to) = as_op(m, Some(dest), IrOp::VectorType)? {
            (from, to, IrOp::MakeVector, false)
        } else if let Some(to) = as_op(m, Some(dest), IrOp::ArrayType)?
            && m.require(from)?.op().main_op() == IrOp::ArrayType
        {
            (from, to, IrOp::MakeArray, true)
        } else {
            return Ok(None);
        }
    } else {
        return Ok(None);
    };
    let element = arg(m, to, 0)?;
    if !cast && !m.is_type_equal(m.require(from)?.checked_operand(0)?, Some(element))? {
        return Ok(None);
    }
    let count = |ty| try_get_constant_int_lit(m, m.require(ty)?.operands().nth(1).flatten());
    let (Some(x), Some(y)) = (count(from)?, count(to)?) else {
        return Ok(None);
    };
    if x != y || x < 0 {
        return Ok(None);
    }
    let mut values = Vec::new();
    for i in 0..x {
        let extracted = b.emit_element_extract_at_index(value, i)?;
        values.push(if cast {
            b.emit_cast(element, extracted, true)?
        } else {
            Some(extracted)
        });
    }
    b.emit_inst(op, Some(dest), &values).map(Some)
}

fn reshape(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let value = arg(m, id, 0)?;
    let src = m.data_type(value)?;
    let dest = m.data_type(id)?;
    let size = |ty, index| try_get_constant_int_lit(m, m.require(ty)?.checked_operand(index)?);
    if m.require(id)?.op() == IrOp::VectorReshape {
        let Some(from) = as_op(m, src, IrOp::VectorType)? else {
            return Ok(None);
        };
        let Some(to) = as_op(m, dest, IrOp::VectorType)? else {
            return b
                .emit_swizzle_indices(required(dest)?, value, &[0])
                .map(Some);
        };
        if size(from, 1)?.is_none() || size(to, 1)?.is_none() {
            return Ok(None);
        }
        let result = b.emit_vector_reshape(to, value)?;
        return Ok((result != id).then_some(result));
    }
    let from = required(as_op(m, src, IrOp::MatrixType)?)?;
    let to = required(as_op(m, dest, IrOp::MatrixType)?)?;
    let (Some(from_rows), Some(_), Some(to_rows), Some(_)) =
        (size(from, 1)?, size(from, 2)?, size(to, 1)?, size(to, 2)?)
    else {
        return Ok(None);
    };
    let elem = arg(m, to, 0)?;
    let columns = arg(m, to, 2)?;
    let row_ty = b.get_type(IrOp::VectorType, &[Some(elem), Some(columns)])?;
    let mut rows = Vec::new();
    for i in 0..to_rows {
        let row = if i < from_rows {
            let row = b.emit_element_extract_at_index(value, i)?;
            b.emit_vector_reshape(row_ty, row)?
        } else {
            let zero = required(b.emit_default_construct(elem, true)?)?;
            b.emit_make_vector_from_scalar(row_ty, zero)?
        };
        rows.push(Some(row));
    }
    b.emit_make_matrix(Some(to), &rows).map(Some)
}

fn undefined(m: &IrModule, id: Option<InstId>) -> Result<bool, IrError> {
    Ok(m.match_through_attributed_type(id, |op| {
        op.is_in(IrOp::FirstUndefined, IrOp::LastUndefined)
    })?
    .is_some())
}

fn phi(b: &mut IrBuilder<'_>, id: InstId, fast: bool) -> Fold {
    let m = b.module();
    let Some(block) = as_op(m, m.require(id)?.parent(), IrOp::Block)? else {
        return Ok(None);
    };
    let index = usize::try_from(ir_util::get_param_index_in_block(m, id)?)
        .map_err(|_| IrError::InvalidControlFlow)?;
    let mut candidate = None;
    for pred in m.block_predecessors(block)? {
        let Some(term) =
            m.match_id_through_attributed_type(m.block_terminator(required(pred?)?)?, |op| {
                op.is_in(
                    IrOp::FirstUnconditionalBranch,
                    IrOp::LastUnconditionalBranch,
                )
            })?
        else {
            continue;
        };
        let value = m
            .branch_arguments(term)?
            .nth(index)
            .ok_or(IrError::InvalidControlFlow)?;
        if value == Some(id) || undefined(m, value)? {
            continue;
        }
        if candidate.is_some() && candidate != value {
            return Ok(None);
        }
        candidate = value;
    }
    if let Some(value) = candidate
        && m.require(id)?.first_use().is_some()
    {
        let parent = m.require(value)?.parent();
        if let Some(owner) = parent
            && as_op(m, parent, IrOp::Block)?.is_none()
            && is_child_inst_of(m, id, owner)?
        {
            return Ok(candidate);
        }
        if !fast
            && let Some(func) = m.parent_func(id)?
            && let Some(tree) = b.find_or_create_dominator_tree(func)?
            && tree.dominates_inst(b.module(), value, id)?
        {
            return Ok(candidate);
        }
    }
    Ok(None)
}

fn swizzle(b: &mut IrBuilder<'_>, id: InstId, scalar: bool) -> Fold {
    let m = b.module();
    let base = arg(m, id, 0)?;
    let ty = m.data_type(id)?;
    if scalar {
        let Some(vector) = as_op(m, ty, IrOp::VectorType)? else {
            return Ok(Some(base));
        };
        let Some(size) = try_get_constant_int_lit(m, m.require(vector)?.checked_operand(1)?)?
        else {
            return Ok(None);
        };
        return if size == 1 {
            Ok(Some(base))
        } else {
            b.emit_make_vector_from_scalar(vector, base).map(Some)
        };
    }
    let inst = m.require(base)?;
    if inst.op() != IrOp::MakeVector {
        return Ok(None);
    }
    let Some(vector) = as_op(m, m.data_type(base)?, IrOp::VectorType)? else {
        return Ok(None);
    };
    if try_get_constant_int_lit(m, m.require(vector)?.checked_operand(1)?)?
        != Some(i64::from(inst.operand_count()))
    {
        return Ok(None);
    }
    let mut values = Vec::new();
    for key in m.require(id)?.operands().skip(1) {
        let Some(index) = try_get_constant_int_lit(m, key)? else {
            return Ok(None);
        };
        if index < 0 || index >= i64::from(inst.operand_count()) {
            return Ok(None);
        }
        values.push(inst.checked_operand(index as usize)?);
    }
    if values.len() == 1 {
        return Ok(values[0]);
    }
    b.emit_make_vector(ty, &values).map(Some)
}

fn concrete(m: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(m.require(ty)?.parent() == Some(m.root())
        && as_op(m, Some(ty), IrOp::GlobalGenericParam)?.is_none()
        && as_op(m, Some(ty), IrOp::LookupWitnessMethod)?.is_none())
}

fn type_predicate(b: &mut IrBuilder<'_>, id: InstId) -> Fold {
    let m = b.module();
    let node = m.require(id)?;
    let op = node.op();
    let operand = node.required_operand(0)?;
    if op == IrOp::TypeEquals {
        let ty = |value| -> Result<InstId, IrError> {
            let full = m.require(value)?.full_type();
            if full.is_none()
                || as_op(m, full, IrOp::TypeType)?.is_some()
                || as_op(m, full, IrOp::TypeKind)?.is_some()
            {
                Ok(value)
            } else {
                required(full)
            }
        };
        let x = ty(operand)?;
        let y = ty(node.required_operand(1)?)?;
        if concrete(m, x)? && concrete(m, y)? {
            return b.get_bool_value(x == y).map(Some);
        }
        return Ok(None);
    }
    let mut element = typed(m, operand)?;
    let vector = as_op(m, Some(element), IrOp::VectorType)?;
    if let Some(ty) = vector {
        element = arg(m, ty, 0)?;
    }
    if let Some(ty) = as_op(m, Some(element), IrOp::MatrixType)? {
        element = arg(m, ty, 0)?;
    }
    if !concrete(m, element)? {
        return Ok(None);
    }
    let kind = m.require(element)?.op();
    let test = match op {
        IrOp::IsInt => m.is_integral_type(Some(element))?,
        IrOp::IsBool => kind == IrOp::BoolType,
        IrOp::IsHalf => kind == IrOp::HalfType,
        IrOp::IsFloat => m.is_floating_type(Some(element))?,
        IrOp::IsCoopFloat => {
            m.is_floating_type(Some(element))?
                || matches!(
                    kind,
                    IrOp::FloatE5M2Type | IrOp::FloatE4M3Type | IrOp::BFloat16Type
                )
        }
        IrOp::IsUnsignedInt | IrOp::IsSignedInt => {
            m.is_integral_type(Some(element))?
                && m.int_type_signed(element)? == (op == IrOp::IsSignedInt)
        }
        IrOp::IsVector => vector.is_some(),
        IrOp::IsBindlessTextureNVEncodable => {
            ir_util::is_bindless_texture_nv_encodable_resource_type(m, Some(element))?
        }
        _ => unreachable!(),
    };
    b.get_bool_value(test).map(Some)
}

struct Context<'a> {
    deferred: Option<&'a mut Vec<InstId>>,
    target: Option<PeepholeTarget>,
    fast_analysis: bool,
    fast_math: bool,
    remove: bool,
    prelinking: bool,
    in_generic: bool,
    changed: bool,
}

impl Context<'_> {
    fn new(target: Option<PeepholeTarget>) -> Self {
        Self {
            target,
            deferred: None,
            fast_analysis: true,
            fast_math: false,
            remove: true,
            prelinking: false,
            in_generic: false,
            changed: false,
        }
    }

    fn simplify(&self, b: &mut IrBuilder<'_>, id: InstId, scalar_swizzle: bool) -> Fold {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        let first = || inst.required_operand(0);
        let source = || m.require(first()?);
        match op {
            IrOp::AlignOf | IrOp::SizeOf | IrOp::GetNaturalStride | IrOp::GetNaturalAlignment => {
                let Some(target) = self.target else {
                    return Ok(None);
                };
                return fold_layout(b, id, target.layout, self.in_generic);
            }
            IrOp::GetArrayLength => {
                if let Some(array) = as_op(m, m.data_type(first()?)?, IrOp::ArrayType)? {
                    return m.array_element_count(array);
                }
            }
            IrOp::GetResultError | IrOp::GetResultValue | IrOp::GetOptionalValue => {
                if matches!(
                    (op, source()?.op()),
                    (IrOp::GetResultError, IrOp::MakeResultError)
                        | (IrOp::GetResultValue, IrOp::MakeResultValue)
                        | (IrOp::GetOptionalValue, IrOp::MakeOptionalValue)
                ) {
                    return source()?.checked_operand(0);
                }
            }
            IrOp::IsResultError => {
                let kind = source()?.op();
                if matches!(kind, IrOp::MakeResultValue | IrOp::MakeResultError) {
                    return b.get_bool_value(kind == IrOp::MakeResultError).map(Some);
                }
            }
            IrOp::GetTupleElement
            | IrOp::TrimFirstOfPack
            | IrOp::TrimLastOfPack
            | IrOp::ExtractFirstFromPack
            | IrOp::ExtractLastFromPack
            | IrOp::MakeValuePack
            | IrOp::MakeTuple
            | IrOp::MakeCoopVectorFromValuePack => return fold_pack(b, id),
            IrOp::ShapeConcat | IrOp::ShapePermute | IrOp::ShapeSwap | IrOp::ShapeReduce => {
                return fold_shape(b, id);
            }
            IrOp::FieldExtract | IrOp::GetElement => return fold_extract(b, id),
            IrOp::UpdateElement => return fold_update(b, id),
            IrOp::CastPtrToBool => {
                let value = first()?;
                let ty = m.data_type(value)?;
                let null = b.get_null_pointer_value(ty)?;
                return b.emit_neq(value, null).map(Some);
            }
            IrOp::IsType => {
                if m.is_type_equal(m.data_type(first()?)?, inst.checked_operand(2)?)? {
                    return b.get_bool_value(true).map(Some);
                }
            }
            IrOp::Reinterpret
            | IrOp::BitCast
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::PackAnyValue => {
                if m.is_type_equal(m.data_type(first()?)?, m.data_type(id)?)? {
                    return first().map(Some);
                }
                if matches!(op, IrOp::IntCast | IrOp::FloatCast) {
                    return cast_composite(b, id);
                }
            }
            IrOp::CastIntToFloat | IrOp::CastFloatToInt => return cast_composite(b, id),
            IrOp::CastUntypedResourceHandleToUInt
            | IrOp::CastUntypedSamplerHandleToUInt
            | IrOp::CastDescriptorHandleToUInt2
            | IrOp::CastDescriptorHandleToUInt64 => {
                let inverse = match op {
                    IrOp::CastUntypedResourceHandleToUInt => IrOp::CastUIntToUntypedResourceHandle,
                    IrOp::CastUntypedSamplerHandleToUInt => IrOp::CastUIntToUntypedSamplerHandle,
                    IrOp::CastDescriptorHandleToUInt2 => IrOp::CastUInt2ToDescriptorHandle,
                    _ => IrOp::CastUInt64ToDescriptorHandle,
                };
                if let Some(wrapped) = as_op(m, inst.checked_operand(0)?, inverse)? {
                    return m.require(wrapped)?.checked_operand(0);
                }
            }
            IrOp::UnpackAnyValue => {
                if source()?.op() == IrOp::PackAnyValue {
                    let value = source()?.required_operand(0)?;
                    if m.is_type_equal(m.data_type(value)?, m.data_type(id)?)? {
                        return Ok(Some(value));
                    }
                }
            }
            IrOp::GetConditionalValue => {
                if let Some(wrapped) =
                    as_op(m, inst.checked_operand(0)?, IrOp::MakeConditionalValue)?
                {
                    return m.require(wrapped)?.checked_operand(0);
                }
                let ty = m.data_type(first()?)?;
                if as_op(m, ty, IrOp::ConditionalType)?.is_none() {
                    let result = m.data_type(id)?;
                    if result == ty {
                        return first().map(Some);
                    }
                    return b.get_poison(result).map(Some);
                }
            }
            IrOp::CombinedTextureSamplerGetTexture
            | IrOp::CombinedTextureSamplerGetSampler
            | IrOp::LoadFromUninitializedMemory => {
                return texture(b, id, self.target.is_some_and(|t| t.emit_spirv_directly));
            }
            IrOp::OptionalHasValue => {
                let value = first()?;
                if source()?.op() == IrOp::MakeOptionalNone {
                    return b.get_bool_value(false).map(Some);
                }
                if source()?.op() == IrOp::MakeOptionalValue
                    && let Some(ty) = as_op(m, m.data_type(value)?, IrOp::OptionalType)?
                {
                    if as_op(m, m.require(ty)?.checked_operand(0)?, IrOp::OptionalType)?.is_some() {
                        let inner = b.emit_get_optional_value(value)?;
                        return b.emit_optional_has_value(inner).map(Some);
                    }
                    return b.get_bool_value(true).map(Some);
                }
            }
            IrOp::GetNativePtr if source()?.op() == IrOp::PtrLit => return first().map(Some),
            IrOp::MakeExistential if source()?.op() == IrOp::ExtractExistentialValue => {
                let value = source()?.required_operand(0)?;
                let (to, from) = (m.data_type(id)?, m.data_type(value)?);
                if !(root_interface(m, to)?
                    && root_interface(m, from)?
                    && !m.is_type_equal(to, from)?)
                {
                    return Ok(Some(value));
                }
            }
            IrOp::LookupWitnessMethod if source()?.op() == IrOp::WitnessTable => {
                let table = first()?;
                if self.prelinking
                    && m.find_decoration(table, IrOp::UserExternDecoration)?
                        .is_some()
                {
                    return Ok(None);
                }
                let key = inst.checked_operand(1)?;
                for child in m.children(table)? {
                    if let Some(entry) = as_op(m, Some(child), IrOp::WitnessTableEntry)?
                        && m.require(entry)?.checked_operand(0)? == key
                    {
                        return m.require(entry)?.checked_operand(1);
                    }
                }
            }
            IrOp::DefaultConstruct => {
                let ty = required(inst.full_type())?;
                return b.emit_default_construct(ty, false);
            }
            IrOp::BuiltinCast => return builtin_cast(b, id),
            IrOp::VectorReshape | IrOp::MatrixReshape => return reshape(b, id),
            IrOp::Add
            | IrOp::Sub
            | IrOp::Mul
            | IrOp::Div
            | IrOp::And
            | IrOp::Or
            | IrOp::ConstexprAdd
            | IrOp::ConstexprSub
            | IrOp::ConstexprMul
            | IrOp::ConstexprDiv
            | IrOp::ConstexprAnd
            | IrOp::ConstexprOr => return arithmetic(b, id, self.fast_math),
            IrOp::Param => return phi(b, id, self.fast_analysis),
            IrOp::Swizzle => return swizzle(b, id, scalar_swizzle),
            IrOp::TypeEquals
            | IrOp::IsInt
            | IrOp::IsBool
            | IrOp::IsFloat
            | IrOp::IsHalf
            | IrOp::IsUnsignedInt
            | IrOp::IsSignedInt
            | IrOp::IsVector
            | IrOp::IsBindlessTextureNVEncodable
            | IrOp::IsCoopFloat => return type_predicate(b, id),
            IrOp::Load if undefined(m, inst.checked_operand(0)?)? => {
                let ty = m.data_type(id)?;
                return b.get_poison(ty).map(Some);
            }
            _ => {}
        }
        Ok(None)
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let op = inst.op();
        if op.is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        ) && let Some(dec) = m.find_decoration(id, IrOp::FloatingPointModeOverrideDecoration)?
        {
            self.fast_math = m.int_value(arg(m, dec, 0)?)? == i64::from(FloatingPointMode::FAST.0);
        }
        if matches!(op, IrOp::Store | IrOp::DebugValue) {
            let value = inst.checked_operand(1)?;
            if undefined(m, value)?
                && (op == IrOp::DebugValue
                    || as_op(m, value, IrOp::LoadFromUninitializedMemory)?.is_none())
            {
                if self.remove {
                    b.retire_siblings(&[id])?;
                }
                self.changed = true;
            }
            return Ok(());
        }
        let scalar = op == IrOp::Swizzle
            && m.match_through_attributed_type(m.data_type(inst.required_operand(0)?)?, |op| {
                op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
            })?
            .is_some();
        let loc = inst.source_loc;
        let value = b.with_fresh_context(|b| {
            b.set_insert_location(InsertLocation::Before(id));
            if matches!(
                op,
                IrOp::MakeTuple | IrOp::MakeValuePack | IrOp::GetConditionalValue
            ) {
                self.simplify(b, id, scalar)
            } else {
                b.with_source_loc(loc, |b| self.simplify(b, id, scalar))
            }
        })?;
        if let Some(value) = value
            && value != id
        {
            b.replace_uses(id, value)?;
            // The native pass always retires these two instructions, even
            // when asked to simplify only the uses of the original value.
            let force = matches!(
                op,
                IrOp::MakeCoopVectorFromValuePack | IrOp::LookupWitnessMethod
            );
            if op != IrOp::Param && (force || self.remove) {
                if let Some(deferred) = self.deferred.as_deref_mut() {
                    b.detach_mapped_subtree(id, deferred)?;
                } else {
                    b.retire_siblings(&[id])?;
                }
            }
            // Neither of these rewrites requests another traversal upstream.
            self.changed |= !scalar && op != IrOp::MakeCoopVectorFromValuePack;
        }
        Ok(())
    }

    fn run(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        globals_only: bool,
    ) -> Result<bool, IrError> {
        if !globals_only {
            self.fast_analysis = self
                .target
                .is_none_or(|target| target.minimum_optimizations);
            if !self.fast_analysis {
                b.invalidate_all_analysis();
            }
            self.in_generic = as_op(b.module(), Some(id), IrOp::Generic)?.is_some();
        }
        let mut result = false;
        loop {
            self.changed = false;
            if globals_only {
                let globals = b.module().children(id)?.collect::<Vec<_>>();
                for global in globals {
                    if b.module().inst(global).is_some() {
                        self.process(b, global)?;
                    }
                }
            } else {
                b.process_inst_worklist_from(id, |b, inst, _| self.process(b, inst), false)?;
            }
            if !self.changed {
                return Ok(result);
            }
            result = true;
        }
    }
}

pub fn peephole_optimize(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    options: PeepholeOptimizationOptions,
) -> Result<bool, IrError> {
    let root = module.root();
    let mut context = Context::new(target);
    context.prelinking = options.is_prelinking;
    IrBuilder::new(module).transact(|b| context.run(b, root, false))
}

pub fn peephole_optimize_for_func(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    func: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| Context::new(target).run(b, func, false))
}

pub fn peephole_optimize_inst(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    inst: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| {
        let mut context = Context::new(target);
        context.process(b, inst)?;
        Ok(context.changed)
    })
}

pub fn peephole_optimize_global_scope(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
) -> Result<bool, IrError> {
    let root = module.root();
    IrBuilder::new(module).transact(|b| Context::new(target).run(b, root, true))
}

pub fn try_replace_inst_uses_with_simplified_value(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    inst: InstId,
) -> Result<bool, IrError> {
    IrBuilder::new(module).transact(|b| simplify_uses_in_builder(b, target, inst, None))
}

pub(crate) fn simplify_uses_in_builder(
    b: &mut IrBuilder<'_>,
    target: Option<PeepholeTarget>,
    inst: InstId,
    deferred: Option<&mut Vec<InstId>>,
) -> Result<bool, IrError> {
    if fold_in_builder(b, target.map(|t| t.layout), inst)? != inst {
        return Ok(true);
    }
    let mut context = Context::new(target);
    context.remove = false;
    context.deferred = deferred;
    context.process(b, inst)?;
    Ok(context.changed)
}
