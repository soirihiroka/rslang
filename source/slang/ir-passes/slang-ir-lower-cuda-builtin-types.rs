// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-cuda-builtin-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    compiler_options::MATRIX_LAYOUT_COLUMN_MAJOR,
    ir::{InsertLocation, InstId, IrBuilder, IrError},
    ir_insts_info::IrOp,
    ir_util::{get_type_name_hint, struct_fields},
};
use indexmap::IndexMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoweredBuiltinTypeInfo {
    pub original_type: Option<InstId>,
    pub lowered_type: Option<InstId>,
    pub lowered_inner_array_type: Option<InstId>,
    pub lowered_inner_struct_key: Option<InstId>,
    pub convert_original_to_lowered: Option<InstId>,
    pub convert_lowered_to_original: Option<InstId>,
}

impl LoweredBuiltinTypeInfo {
    fn new(original_type: InstId, lowered_type: InstId) -> Self {
        Self {
            original_type: Some(original_type),
            lowered_type: Some(lowered_type),
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub struct BuiltinTypeLoweringEnv {
    lowered_types: Arc<Mutex<IndexMap<InstId, LoweredBuiltinTypeInfo>>>,
}

fn begin_converter(
    b: &mut IrBuilder<'_>,
    after: InstId,
    from: InstId,
    to: InstId,
    name: &[u8],
) -> Result<(InstId, InstId), IrError> {
    b.set_insert_after(after)?;
    let func = b.create_func()?;
    let sig = b.get_func_type(to, &[from], None)?;
    b.set_full_type(func, sig)?;
    b.add_name_hint_decoration(func, name)?;
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block()?;
    let param = b.emit_param(Some(from))?;
    Ok((func, param))
}

#[derive(Clone, Copy)]
enum Shape {
    Matrix {
        rows: i64,
        columns: i64,
        column_major: bool,
    },
    Vector {
        count: i64,
    },
}

fn lower_storage(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    matrix: bool,
    suffix: &[u8],
) -> Result<LoweredBuiltinTypeInfo, IrError> {
    let structure = b.create_struct_type()?;
    let m = b.module();
    let inst = m.require(ty)?;
    let element = inst.required_operand(0)?;
    let dim = inst.required_operand(1)?;
    let count = m.int_value(dim)?;
    let mut name = if matrix {
        b"_MatrixStorage_".to_vec()
    } else {
        b"_VectorStorage_".to_vec()
    };
    get_type_name_hint(m, Some(element), &mut name)?;
    let shape = if matrix {
        let columns = m.int_value(inst.required_operand(2)?)?;
        let column_major =
            m.int_value(inst.required_operand(3)?)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR);
        name.extend_from_slice(format!("{count}x{columns}").as_bytes());
        if column_major {
            name.extend_from_slice(b"_ColMajor");
        }
        Shape::Matrix {
            rows: count,
            columns,
            column_major,
        }
    } else {
        name.extend_from_slice(format!("{count}_").as_bytes());
        Shape::Vector { count }
    };
    name.extend_from_slice(suffix);
    b.add_name_hint_decoration(structure, &name)?;
    let key = b.create_struct_key()?;
    b.add_name_hint_decoration(key, b"data")?;
    let mut info = LoweredBuiltinTypeInfo::new(ty, structure);
    let length = match shape {
        Shape::Matrix { rows, columns, .. } => {
            let uint = b.get_type(IrOp::UIntType, &[])?;
            b.get_int_value(uint, rows.checked_mul(columns).ok_or(IrError::Capacity)?)?
        }
        Shape::Vector { .. } => dim,
    };
    let array = b.get_array_type_base(IrOp::ArrayType, element, Some(length), None)?;
    b.create_struct_field(Some(structure), key, array)?;
    // Only matrix lowering publishes the inner array and key to callers.
    if matrix {
        info.lowered_inner_array_type = Some(array);
        info.lowered_inner_struct_key = Some(key);
    }
    info.convert_lowered_to_original = Some(b.with_fresh_context(|b| -> Result<_, IrError> {
        let name: &[u8] = if matrix {
            b"unpackStorage"
        } else {
            b"unpackVector"
        };
        let (func, param) = begin_converter(b, structure, structure, ty, name)?;
        let data = b.emit_field_extract_as(array, param, key)?;
        let result = match shape {
            Shape::Matrix {
                rows,
                columns,
                column_major,
            } => {
                let size = usize::try_from(rows * columns).map_err(|_| IrError::Capacity)?;
                let mut args = Vec::new();
                args.try_reserve_exact(size)
                    .map_err(|_| IrError::Capacity)?;
                args.resize(size, None);
                // Both layouts read the same linear indices. Slang changes
                // the constructor argument order for row-major matrices.
                for c in 0..columns {
                    for r in 0..rows {
                        let index = r * columns + c;
                        let dest = if column_major { index } else { c * rows + r };
                        args[dest as usize] = Some(b.emit_element_extract_at_index(data, index)?);
                    }
                }
                b.emit_make_matrix(Some(ty), &args)?
            }
            Shape::Vector { count } => {
                let args = extract_elements(b, data, count)?;
                b.emit_make_vector(Some(ty), &args)?
            }
        };
        b.emit_return_value(Some(result))?;
        Ok(func)
    })?);
    info.convert_original_to_lowered = Some(b.with_fresh_context(|b| -> Result<_, IrError> {
        let name: &[u8] = if matrix { b"packMatrix" } else { b"packVector" };
        let (func, param) = begin_converter(b, structure, ty, structure, name)?;
        let args = match shape {
            Shape::Matrix { rows, columns, .. } => {
                let mut args = Vec::new();
                for r in 0..rows {
                    let row = b.emit_element_extract_at_index(param, r)?;
                    for c in 0..columns {
                        args.push(Some(b.emit_element_extract_at_index(row, c)?));
                    }
                }
                args
            }
            Shape::Vector { count } => extract_elements(b, param, count)?,
        };
        let packed = b.emit_make_array(Some(array), &args)?;
        let value = b.emit_make_struct(Some(structure), &[Some(packed)])?;
        b.emit_return_value(Some(value))?;
        Ok(func)
    })?);
    Ok(info)
}

fn extract_elements(
    b: &mut IrBuilder<'_>,
    base: InstId,
    count: i64,
) -> Result<Vec<Option<InstId>>, IrError> {
    (0..count)
        .map(|i| b.emit_element_extract_at_index(base, i).map(Some))
        .collect()
}

pub fn lower_matrix_type(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    suffix: &[u8],
) -> Result<LoweredBuiltinTypeInfo, IrError> {
    b.transact(|b| lower_storage(b, ty, true, suffix))
}

pub fn lower_vector_type(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    suffix: &[u8],
) -> Result<LoweredBuiltinTypeInfo, IrError> {
    b.transact(|b| lower_storage(b, ty, false, suffix))
}

#[derive(Clone, Copy)]
enum Direction {
    Unpack,
    Pack,
}

impl Direction {
    fn types(
        self,
        info: LoweredBuiltinTypeInfo,
    ) -> (Option<InstId>, Option<InstId>, Option<InstId>) {
        match self {
            Self::Unpack => (
                info.lowered_type,
                info.original_type,
                info.convert_lowered_to_original,
            ),
            Self::Pack => (
                info.original_type,
                info.lowered_type,
                info.convert_original_to_lowered,
            ),
        }
    }
}

enum Aggregate<'a> {
    Struct(&'a [(InstId, LoweredBuiltinTypeInfo)]),
    Array {
        element: LoweredBuiltinTypeInfo,
        count: Option<InstId>,
        original: Option<InstId>,
    },
}

fn converters(
    b: &mut IrBuilder<'_>,
    info: &mut LoweredBuiltinTypeInfo,
    aggregate: Aggregate<'_>,
) -> Result<(), IrError> {
    for direction in [Direction::Unpack, Direction::Pack] {
        if let Aggregate::Array { element, .. } = aggregate
            && direction.types(element).2.is_none()
        {
            continue;
        }
        let (Some(from), Some(to), _) = direction.types(*info) else {
            return Err(IrError::InvalidOperand);
        };
        let name: &[u8] = match direction {
            Direction::Unpack => b"convertLoweredToOriginal",
            Direction::Pack => b"convertOriginalToLowered",
        };
        let (func, param) = begin_converter(b, from, from, to, name)?;
        let mut args = Vec::new();
        let result = match aggregate {
            Aggregate::Struct(fields) => {
                for &(key, field) in fields {
                    let (src, dst, convert) = direction.types(field);
                    let value = b.emit_field_extract_as(src, param, key)?;
                    let value = if let Some(callee) = convert {
                        b.emit_call(dst, callee, &[Some(value)])?
                    } else {
                        value
                    };
                    args.push(Some(value));
                }
                b.emit_make_struct(Some(to), &args)?
            }
            Aggregate::Array {
                element,
                count,
                original,
            } => {
                let (_, _, convert) = direction.types(element);
                let dst = match direction {
                    Direction::Unpack => original,
                    Direction::Pack => element.lowered_type,
                };
                let callee = convert.ok_or(IrError::InvalidInstruction)?;
                for i in 0..b
                    .module()
                    .int_value(count.ok_or(IrError::InvalidOperand)?)?
                {
                    let item = b.emit_element_extract_at_index(param, i)?;
                    args.push(Some(b.emit_call(dst, callee, &[Some(item)])?));
                }
                b.emit_make_array(Some(to), &args)?
            }
        };
        b.emit_return_value(Some(result))?;
        match direction {
            Direction::Unpack => info.convert_lowered_to_original = Some(func),
            Direction::Pack => info.convert_original_to_lowered = Some(func),
        }
    }
    Ok(())
}

impl BuiltinTypeLoweringEnv {
    pub fn cached_type_count(&self) -> usize {
        self.lowered_types.lock().unwrap().len()
    }

    pub fn cached_type(&self, ty: InstId) -> Option<LoweredBuiltinTypeInfo> {
        self.lowered_types.lock().unwrap().get(&ty).copied()
    }

    fn structure(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        suffix: &[u8],
    ) -> Result<LoweredBuiltinTypeInfo, IrError> {
        let fields = struct_fields(b.module(), ty)?.collect::<Result<Vec<_>, _>>()?;
        let lowered = b.create_struct_type()?;
        let mut name = b"_StructStorage_".to_vec();
        let m = b.module();
        for d in m.decorations(ty)? {
            if let Some(hint) = m.match_through_attributed_type(Some(d), |op| {
                op.main_op() == IrOp::NameHintDecoration
            })? {
                name.extend_from_slice(m.string_value(hint.required_operand(0)?)?);
            }
        }
        name.extend_from_slice(suffix);
        b.add_name_hint_decoration(lowered, &name)?;
        let mut members = Vec::new();
        for (id, field) in fields {
            let key = b.module().require(id)?.required_operand(0)?;
            let field = self.lower(b, field, suffix)?;
            b.create_struct_field(Some(lowered), key, field.lowered_type)?;
            members.push((key, field));
        }
        if members
            .iter()
            .all(|(_, field)| field.convert_lowered_to_original.is_none())
        {
            return Ok(LoweredBuiltinTypeInfo::new(ty, ty));
        }
        let mut info = LoweredBuiltinTypeInfo::new(ty, lowered);
        converters(b, &mut info, Aggregate::Struct(&members))?;
        Ok(info)
    }

    fn array(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        suffix: &[u8],
    ) -> Result<LoweredBuiltinTypeInfo, IrError> {
        let array = b.module().require(ty)?;
        let count = array.checked_operand(1)?;
        let original_element = array.checked_operand(0)?;
        let element = self.lower(b, original_element, suffix)?;
        let lowered = b.get_array_type_base(IrOp::ArrayType, element.lowered_type, count, None)?;
        let mut info = LoweredBuiltinTypeInfo::new(ty, lowered);
        converters(
            b,
            &mut info,
            Aggregate::Array {
                element,
                count,
                original: original_element,
            },
        )?;
        Ok(info)
    }

    fn lower(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: Option<InstId>,
        suffix: &[u8],
    ) -> Result<LoweredBuiltinTypeInfo, IrError> {
        let Some(ty) = ty else {
            return Ok(LoweredBuiltinTypeInfo::default());
        };
        if let Some(info) = self.cached_type(ty) {
            return Ok(info);
        }
        let Some(inner) = b
            .module()
            .match_id_through_attributed_type(Some(ty), |op| {
                matches!(
                    op.main_op(),
                    IrOp::MatrixType | IrOp::VectorType | IrOp::StructType | IrOp::ArrayType
                )
            })?
        else {
            return Ok(LoweredBuiltinTypeInfo::new(ty, ty));
        };
        let info = match b.module().require(inner)?.op().main_op() {
            IrOp::MatrixType => lower_storage(b, inner, true, suffix)?,
            IrOp::VectorType => lower_storage(b, inner, false, suffix)?,
            IrOp::StructType => self.structure(b, inner, suffix)?,
            IrOp::ArrayType => self.array(b, inner, suffix)?,
            _ => unreachable!(),
        };
        self.lowered_types.lock().unwrap().insert(ty, info);
        Ok(info)
    }

    fn transact(
        &mut self,
        b: &mut IrBuilder<'_>,
        f: impl FnOnce(&mut Self, &mut IrBuilder<'_>) -> Result<LoweredBuiltinTypeInfo, IrError>,
    ) -> Result<LoweredBuiltinTypeInfo, IrError> {
        b.transact(|b| {
            b.record_legal_type_cache(&self.lowered_types, self.cached_type_count());
            f(self, b)
        })
    }
}

pub fn lower_struct_type(
    env: &mut BuiltinTypeLoweringEnv,
    b: &mut IrBuilder<'_>,
    ty: InstId,
    suffix: &[u8],
) -> Result<LoweredBuiltinTypeInfo, IrError> {
    env.transact(b, |env, b| env.structure(b, ty, suffix))
}

pub fn lower_type(
    env: &mut BuiltinTypeLoweringEnv,
    b: &mut IrBuilder<'_>,
    ty: impl Into<Option<InstId>>,
    suffix: &[u8],
) -> Result<LoweredBuiltinTypeInfo, IrError> {
    env.transact(b, |env, b| env.lower(b, ty.into(), suffix))
}
