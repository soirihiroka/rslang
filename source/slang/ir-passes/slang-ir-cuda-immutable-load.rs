// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-cuda-immutable-load.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    compiler_options::MATRIX_LAYOUT_COLUMN_MAJOR,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, TypeLayoutRuleName},
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutError, LayoutTarget, SizeAndAlignment, TypeLayoutRules, layout_in_builder,
        natural_layout_in_builder,
    },
    ir_util::{
        get_root_addr, get_type_name_hint, is_pointer_to_immutable_location,
        peel_address_forwarding_ops, struct_fields,
    },
    type_system_shared::AddressSpace,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
enum LoadMethod {
    Direct,
    Function(InstId),
}
impl LoadMethod {
    fn apply(self, b: &mut IrBuilder<'_>, ty: InstId, ptr: InstId) -> Result<InstId, IrError> {
        match self {
            Self::Direct => b.emit_inst(IrOp::CUDALDG, Some(ty), &[Some(ptr)]),
            Self::Function(func) => b.emit_call(Some(ty), func, &[Some(ptr)]),
        }
    }
}

fn constant_group(m: &IrModule, ptr: InstId) -> Result<bool, IrError> {
    let base = peel_address_forwarding_ops(m, ptr)?;
    let Some(global) =
        m.match_id_through_attributed_type(Some(base), |op| op.main_op() == IrOp::GlobalParam)?
    else {
        return Ok(false);
    };
    Ok(m.match_through_attributed_type(m.data_type(global)?, |op| {
        op.is_in(
            IrOp::FirstUniformParameterGroupType,
            IrOp::LastUniformParameterGroupType,
        )
    })?
    .is_some())
}

#[derive(Clone, Copy)]
struct Wrapper {
    ty: InstId,
    key: InstId,
}

struct Context {
    target: LayoutTarget,
    methods: HashMap<InstId, Option<LoadMethod>>,
    active: HashSet<InstId>,
    wrappers: HashMap<(InstId, i64), Wrapper>,
}

fn ptr_type(b: &mut IrBuilder<'_>, ty: impl Into<Option<InstId>>) -> Result<InstId, IrError> {
    b.get_type(IrOp::PtrType, &[ty.into()])
}

fn literal(m: &IrModule, ty: InstId, slot: usize) -> Result<i64, IrError> {
    m.int_value(m.require(ty)?.required_operand(slot)?)
}

fn dimension(m: &IrModule, ty: InstId, slot: usize) -> Result<usize, IrError> {
    usize::try_from(literal(m, ty, slot)?).map_err(|_| IrError::InvalidOperand)
}

impl Context {
    // Only increase alignment when the padded wrapper has the same size.
    fn aligned_wrapper(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        ptr: InstId,
        ty: Option<InstId>,
    ) -> Result<Option<Wrapper>, IrError> {
        let m = b.module();
        let Some(attr) = m.find_attr(id, IrOp::AlignedAttr)? else {
            return Ok(None);
        };
        let Some(pointer) =
            m.match_through_attributed_type(m.data_type(ptr)?, |op| op.main_op() == IrOp::PtrType)?
        else {
            return Ok(None);
        };
        if m.pointer_type_address_and_layout(pointer)?.0 != AddressSpace::UserPointer as u64 {
            return Ok(None);
        }
        let Some(ty) = ty else { return Ok(None) };
        let rules = TypeLayoutRules::get(TypeLayoutRuleName::CUDA).unwrap();
        let layout = match layout_in_builder(b, self.target, rules, ty) {
            Ok(value) => value,
            Err(LayoutError::Ir(error)) => return Err(error),
            Err(_) => return Ok(None),
        };
        let alignment = literal(b.module(), attr, 0)?;
        if i64::from(layout.alignment) >= alignment
            || layout.size == SizeAndAlignment::INDETERMINATE_SIZE
            || layout.size % alignment != 0
        {
            return Ok(None);
        }
        if let Some(&wrapper) = self.wrappers.get(&(ty, alignment)) {
            return Ok(Some(wrapper));
        }
        let wrapper =
            b.with_insert_location(InsertLocation::After(ty), |b| -> Result<_, IrError> {
                let wrapper = Wrapper {
                    ty: b.create_struct_type()?,
                    key: b.create_struct_key()?,
                };
                let mut name = Vec::new();
                get_type_name_hint(b.module(), Some(ty), &mut name)?;
                name.extend_from_slice(format!("_aligned{alignment}").as_bytes());
                b.add_name_hint_decoration(wrapper.ty, &name)?;
                let align = b.get_default_int_value(alignment)?;
                b.add_decoration(wrapper.ty, IrOp::AlignmentDecoration, &[Some(align)])?;
                b.add_name_hint_decoration(wrapper.key, b"val")?;
                b.create_struct_field(Some(wrapper.ty), wrapper.key, ty)?;
                Ok(wrapper)
            })?;
        self.wrappers.insert((ty, alignment), wrapper);
        Ok(Some(wrapper))
    }

    fn cast_pointer(
        b: &mut IrBuilder<'_>,
        ptr: InstId,
        wrapper: Wrapper,
    ) -> Result<InstId, IrError> {
        let template = b
            .module()
            .match_id_through_attributed_type(b.module().data_type(ptr)?, |op| {
                op.main_op() == IrOp::PtrType
            })?
            .ok_or(IrError::InvalidOperand)?;
        let wrapped = b.get_pointer_type_with_address_space(wrapper.ty, template)?;
        b.emit_bit_cast(wrapped, ptr)
    }

    fn method(&mut self, b: &mut IrBuilder<'_>, ty: InstId) -> Result<Option<LoadMethod>, IrError> {
        if let Some(&known) = self.methods.get(&ty) {
            return Ok(known);
        }
        if !self.active.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
        let method =
            b.with_insert_location(InsertLocation::After(ty), |b| self.create_method(b, ty))?;
        self.active.remove(&ty);
        self.methods.insert(ty, method);
        Ok(method)
    }

    fn immutable_load(
        &mut self,
        b: &mut IrBuilder<'_>,
        ptr: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let Some(ty) = b.try_get_pointed_to_type(b.module().data_type(ptr)?)? else {
            return Ok(None);
        };
        self.method(b, ty)?
            .map(|method| method.apply(b, ty, ptr))
            .transpose()
    }

    fn create_method(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
    ) -> Result<Option<LoadMethod>, IrError> {
        let op = b.module().require(ty)?.op();
        match op {
            IrOp::FloatType
            | IrOp::HalfType
            | IrOp::DoubleType
            | IrOp::Int8Type
            | IrOp::Int16Type
            | IrOp::IntType
            | IrOp::Int64Type
            | IrOp::IntPtrType
            | IrOp::UInt8Type
            | IrOp::UInt16Type
            | IrOp::UIntType
            | IrOp::UInt64Type
            | IrOp::UIntPtrType
            | IrOp::BoolType
            | IrOp::CharType => return Ok(Some(LoadMethod::Direct)),
            IrOp::VectorType => {
                let element = b.module().require(ty)?.required_operand(0)?;
                let count = literal(b.module(), ty, 1)?;
                if let Err(LayoutError::Ir(error)) =
                    natural_layout_in_builder(b, self.target, element)
                {
                    return Err(error);
                }
                if count <= 2
                    || count == 4
                        && matches!(
                            b.module().require(element)?.op(),
                            IrOp::FloatType
                                | IrOp::UIntType
                                | IrOp::IntType
                                | IrOp::Int8Type
                                | IrOp::UInt8Type
                                | IrOp::Int16Type
                                | IrOp::UInt16Type
                        )
                {
                    return Ok(Some(LoadMethod::Direct));
                }
            }
            IrOp::PtrType | IrOp::MatrixType | IrOp::ArrayType | IrOp::StructType => {}
            _ => return Ok(None),
        }
        let func = b.create_func()?;
        b.add_name_hint_decoration(func, b"slang_ldg")?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let pointer = ptr_type(b, ty)?;
        let param = b.emit_param(Some(pointer))?;
        b.add_name_hint_decoration(param, b"ptr")?;
        let sig = b.get_func_type(ty, &[pointer], None)?;
        b.set_full_type(func, sig)?;
        let Some(value) = self.load_body(b, op, ty, param)? else {
            b.retire_siblings(&[func])?;
            return Ok(None);
        };
        b.emit_return_value(Some(value))?;
        Ok(Some(LoadMethod::Function(func)))
    }

    fn load_body(
        &mut self,
        b: &mut IrBuilder<'_>,
        op: IrOp,
        ty: InstId,
        param: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let mut args = Vec::new();
        let result = match op {
            IrOp::PtrType => {
                // CUDA has no pointer overload. Load its 64-bit representation.
                let bits = b.get_type(IrOp::UInt64Type, &[])?;
                let ptr = ptr_type(b, bits)?;
                let source = b.emit_bit_cast(ptr, param)?;
                let value = LoadMethod::Direct.apply(b, bits, source)?;
                b.emit_bit_cast(ty, value)?
            }
            IrOp::VectorType | IrOp::ArrayType => {
                let element = b.module().require(ty)?.checked_operand(0)?;
                for i in 0..dimension(b.module(), ty, 1)? {
                    let ptr = ptr_type(b, element)?;
                    let index = b.get_default_int_value(i as i64)?;
                    let address = b.emit_element_address_as(ptr, param, index)?;
                    let value = if op == IrOp::VectorType {
                        LoadMethod::Direct.apply(
                            b,
                            element.ok_or(IrError::InvalidOperand)?,
                            address,
                        )?
                    } else {
                        let Some(item) = self.immutable_load(b, address)? else {
                            return Ok(None);
                        };
                        item
                    };
                    args.push(Some(value));
                }
                if op == IrOp::VectorType {
                    b.emit_make_vector(Some(ty), &args)?
                } else {
                    b.emit_make_array(Some(ty), &args)?
                }
            }
            IrOp::MatrixType => {
                let m = b.module();
                let element = m.require(ty)?.required_operand(0)?;
                let rows = dimension(m, ty, 1)?;
                let cols = dimension(m, ty, 2)?;
                let column_major = literal(m, ty, 3)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR);
                let (width, count) = if column_major {
                    (rows, cols)
                } else {
                    (cols, rows)
                };
                let vector = b.get_vector_type(element, width as i64)?;
                let pointer = ptr_type(b, vector)?;
                let base = b.emit_bit_cast(pointer, param)?;
                for i in 0..count {
                    let offset = b.get_default_int_value(i as i64)?;
                    let address = b.emit_get_offset_ptr(base, offset)?;
                    args.push(self.immutable_load(b, address)?);
                }
                // Column loads must be flattened in row-major constructor order.
                if column_major {
                    let columns = std::mem::take(&mut args);
                    for row in 0..rows {
                        for &column in &columns {
                            let index = b.get_default_int_value(row as i64)?;
                            let element = b.emit_element_extract_as(
                                Some(element),
                                column.ok_or(IrError::InvalidOperand)?,
                                index,
                            )?;
                            args.push(Some(element));
                        }
                    }
                }
                b.emit_make_matrix(Some(ty), &args)?
            }
            IrOp::StructType => {
                let fields = struct_fields(b.module(), ty)?.collect::<Result<Vec<_>, _>>()?;
                for (field, field_ty) in fields {
                    let key = b.module().require(field)?.checked_operand(0)?;
                    let ptr = ptr_type(b, field_ty)?;
                    let address = b.emit_field_address_as(ptr, param, key)?;
                    let Some(value) = self.immutable_load(b, address)? else {
                        return Ok(None);
                    };
                    args.push(Some(value));
                }
                b.emit_make_struct(Some(ty), &args)?
            }
            _ => unreachable!(),
        };
        Ok(Some(result))
    }

    fn process(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let m = b.module();
        let inst = m.require(id)?;
        let value = match inst.op() {
            IrOp::Load => {
                let ptr = inst.required_operand(0)?;
                let root = get_root_addr(m, ptr)?;
                let immutable =
                    !constant_group(m, ptr)? && is_pointer_to_immutable_location(m, root)?;
                let ty = m.data_type(id)?;
                let wrapper = self.aligned_wrapper(b, id, ptr, ty)?;
                if !immutable && wrapper.is_none() {
                    return Ok(());
                }
                b.set_insert_location(InsertLocation::Before(id));
                let source = if let Some(wrapper) = wrapper {
                    Self::cast_pointer(b, ptr, wrapper)?
                } else {
                    ptr
                };
                let loaded = if immutable {
                    self.immutable_load(b, source)?
                } else {
                    None
                };
                match wrapper {
                    Some(wrapper) => {
                        let inner = match loaded {
                            Some(value) => value,
                            None => b.emit_load(source)?,
                        };
                        b.emit_field_extract(inner, wrapper.key)?
                    }
                    None => match loaded {
                        Some(value) => value,
                        None => return Ok(()),
                    },
                }
            }
            IrOp::Store => {
                let ptr = inst.required_operand(0)?;
                let value = inst.required_operand(1)?;
                let ty = m.data_type(value)?;
                let Some(wrapper) = self.aligned_wrapper(b, id, ptr, ty)? else {
                    return Ok(());
                };
                b.set_insert_location(InsertLocation::Before(id));
                let dest = Self::cast_pointer(b, ptr, wrapper)?;
                let wrapped = b.emit_make_struct(Some(wrapper.ty), &[Some(value)])?;
                b.emit_store(dest, wrapped)?;
                return b.retire_siblings(&[id]);
            }
            IrOp::StructuredBufferLoad => {
                let buffer = inst.required_operand(0)?;
                let index = inst.checked_operand(1)?;
                b.set_insert_location(InsertLocation::Before(id));
                let address = b.emit_rw_structured_buffer_get_element_ptr(buffer, index)?;
                let Some(value) = self.immutable_load(b, address)? else {
                    return b.retire_siblings(&[address]);
                };
                value
            }
            IrOp::CUDALDG => {
                let ptr = inst.required_operand(0)?;
                b.set_insert_location(InsertLocation::Before(id));
                let Some(ty) = b.try_get_pointed_to_type(b.module().data_type(ptr)?)? else {
                    return Ok(());
                };
                let Some(method @ LoadMethod::Function(_)) = self.method(b, ty)? else {
                    return Ok(());
                };
                method.apply(b, ty, ptr)?
            }
            _ => return Ok(()),
        };
        b.replace_uses(id, value)?;
        b.retire_siblings(&[id])
    }
}

/// Lower immutable loads and aligned user-pointer accesses. Generated
/// helpers are shared by value type, wrappers by value type and alignment.
pub fn lower_immutable_or_aligned_buffer_load_for_cuda(
    m: &mut IrModule,
    target: LayoutTarget,
) -> Result<(), IrError> {
    let mut context = Context {
        target,
        methods: HashMap::new(),
        active: HashSet::new(),
        wrappers: HashMap::new(),
    };
    IrBuilder::new(m)
        .transact(|b| b.process_all_insts(|b, id| b.with_fresh_context(|b| context.process(b, id))))
}
