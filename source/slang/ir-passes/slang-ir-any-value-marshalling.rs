// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-any-value-marshalling.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    compiler_options::MATRIX_LAYOUT_COLUMN_MAJOR,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, TypeLayoutRuleName as Rule},
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutError, LayoutTarget, SizeAndAlignment, TypeLayoutRules, align, cpu_or_cuda,
        is_cuda_target, is_metal_target, layout_in_builder, resources_are_bindless,
    },
    ir_util::{
        INVALID_ANY_VALUE_SIZE, find_interface_requirement_matching, get_interface_any_value_size,
        is_cpu_target_via_llvm, struct_fields,
    },
    legalize_types::is_resource_type,
};
use std::{collections::HashMap, rc::Rc};

fn operand(m: &IrModule, id: InstId, index: usize) -> Result<InstId, IrError> {
    m.require(id)?.required_operand(index)
}

fn integer(m: &IrModule, id: InstId, index: usize) -> Result<i64, IrError> {
    m.int_value(operand(m, id, index)?)
}

fn layout(
    b: &mut IrBuilder<'_>,
    target: LayoutTarget,
    rule: Rule,
    ty: InstId,
) -> Result<Option<SizeAndAlignment>, IrError> {
    match layout_in_builder(b, target, TypeLayoutRules::get(rule).unwrap(), ty) {
        Ok(value) if value.size >= 0 => Ok(Some(value)),
        Err(LayoutError::Ir(e)) => Err(e),
        _ => Ok(None),
    }
}

/// Size in bytes rounded to whole words. A negative value indicates unknown size.
pub fn get_any_value_size(
    m: &mut IrModule,
    ty: InstId,
    target: LayoutTarget,
) -> Result<i64, IrError> {
    IrBuilder::new(m).transact(|b| any_value_size_in_builder(b, ty, target))
}

pub(crate) fn any_value_size_in_builder(
    b: &mut IrBuilder<'_>,
    ty: InstId,
    target: LayoutTarget,
) -> Result<i64, IrError> {
    let size = raw_size(b, ty, target)?;
    Ok(if size < 0 { size } else { align(size, 4) })
}

// All recursive calls start at the same zero offset as the public size query.
fn raw_size(b: &mut IrBuilder<'_>, ty: InstId, target: LayoutTarget) -> Result<i64, IrError> {
    if let Some(info) = layout(b, target, Rule::Natural, ty)? {
        return Ok(info.size);
    }
    let m = b.module();
    let inst = m.require(ty)?;
    Ok(match inst.op() {
        IrOp::AssociatedType => {
            let constraints = inst.operands().collect::<Vec<_>>();
            let mut max = 0;
            for constraint in constraints {
                max = max.max(raw_size(
                    b,
                    constraint.ok_or(IrError::InvalidOperand)?,
                    target,
                )?);
            }
            max
        }
        IrOp::ThisType | IrOp::ExtractExistentialType => {
            let value = inst.required_operand(0)?;
            let interface = if inst.op() == IrOp::ThisType {
                value
            } else {
                m.data_type(value)?.ok_or(IrError::InvalidOperand)?
            };
            align(get_interface_any_value_size(m, interface)?, 4)
        }
        IrOp::LookupWitnessMethod => {
            let witness = inst.required_operand(0)?;
            let Some(table) = m.match_through_attributed_type(m.data_type(witness)?, |op| {
                op.is_in(
                    IrOp::FirstWitnessTableTypeBase,
                    IrOp::LastWitnessTableTypeBase,
                )
            })?
            else {
                return Ok(-1);
            };
            let Some(interface) = m
                .match_id_through_attributed_type(table.checked_operand(0)?, |op| {
                    op.main_op() == IrOp::InterfaceType
                })?
            else {
                return Ok(-1);
            };
            let Some(assoc) = find_interface_requirement_matching(
                m,
                interface,
                inst.checked_operand(1)?,
                |value| {
                    Ok(m.match_through_attributed_type(value, |op| {
                        op.main_op() == IrOp::AssociatedType
                    })?
                    .is_some())
                },
            )?
            else {
                return Ok(-1);
            };
            let assoc = m.require(assoc)?;
            let mut size = INVALID_ANY_VALUE_SIZE;
            for constraint in assoc.operands() {
                size = size.min(get_interface_any_value_size(
                    m,
                    constraint.ok_or(IrError::InvalidOperand)?,
                )?);
            }
            if size == INVALID_ANY_VALUE_SIZE {
                -1
            } else {
                align(size, 4)
            }
        }
        IrOp::CoopVectorType => 8,
        _ => -1,
    })
}

fn word_scalar(op: IrOp) -> bool {
    matches!(op, IrOp::IntType | IrOp::UIntType | IrOp::FloatType)
}

fn count_words(m: &IrModule, ty: InstId) -> Result<i64, IrError> {
    let inst = m.require(ty)?;
    let total = match inst.op() {
        op if word_scalar(op) => 1,
        IrOp::EnumType => count_words(m, inst.required_operand(0)?)?,
        IrOp::VectorType | IrOp::ArrayType => {
            let leaves = count_words(m, inst.required_operand(0)?)?;
            if leaves < 0 {
                return Ok(-1);
            }
            leaves
                .checked_mul(integer(m, ty, 1)?)
                .ok_or(IrError::InvalidOperand)?
        }
        IrOp::StructType => {
            let mut total = 0i64;
            for field in struct_fields(m, ty)? {
                let leaves = count_words(m, field?.1.ok_or(IrError::InvalidOperand)?)?;
                if leaves < 0 {
                    return Ok(-1);
                }
                total = total.checked_add(leaves).ok_or(IrError::InvalidOperand)?;
            }
            total
        }
        _ => -1,
    };
    Ok(if total > 0 { total } else { -1 })
}

struct Payload {
    ty: InstId,
    keys: Vec<InstId>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Direction {
    Pack,
    Unpack,
}

struct Context {
    target: LayoutTarget,
    emit_cpu_via_llvm: bool,
    payloads: HashMap<i64, Rc<Payload>>,
    functions: HashMap<(InstId, i64), (InstId, InstId)>,
}

fn export(b: &mut IrBuilder<'_>, id: InstId, name: &str) -> Result<(), IrError> {
    let name = b.get_string_value(name.as_bytes())?;
    b.add_decoration(id, IrOp::ExportDecoration, &[Some(name)])?;
    Ok(())
}

impl Context {
    fn payload(&mut self, b: &mut IrBuilder<'_>, any: InstId) -> Result<Rc<Payload>, IrError> {
        let size = integer(b.module(), any, 0)?;
        if let Some(found) = self.payloads.get(&size) {
            return Ok(found.clone());
        }
        let count = usize::try_from(size)
            .map_err(|_| IrError::InvalidOperand)?
            .div_ceil(4);
        let info = b.with_fresh_context(|b| -> Result<_, IrError> {
            b.set_insert_location(InsertLocation::Before(any));
            let ty = b.create_struct_type()?;
            export(b, ty, &format!("AnyValue{size}"))?;
            let mut keys = Vec::new();
            for index in 0..count {
                let key = b.create_struct_key()?;
                b.add_name_hint_decoration(key, format!("field{index}").as_bytes())?;
                export(b, key, &format!("field{index}_anyVal{size}"))?;
                let uint = b.get_type(IrOp::UIntType, &[])?;
                b.create_struct_field(Some(ty), key, uint)?;
                keys.push(key);
            }
            Ok(Rc::new(Payload { ty, keys }))
        })?;
        self.payloads.insert(size, info.clone());
        Ok(info)
    }

    fn bulk_copy(&self, b: &mut IrBuilder<'_>, ty: InstId, size: i64) -> Result<bool, IrError> {
        let target = self.target.target;
        if !cpu_or_cuda(target) || is_cpu_target_via_llvm(target, self.emit_cpu_via_llvm) {
            return Ok(false);
        }
        let count = count_words(b.module(), ty)?;
        if count < 0 {
            return Ok(false);
        }
        let rule = if is_cuda_target(target) {
            Rule::CUDA
        } else {
            Rule::C
        };
        Ok(layout(b, self.target, rule, ty)?.is_some_and(|info| {
            info.size > 0
                && info.alignment <= 4
                && info.size == size
                && count.checked_mul(4) == Some(size)
        }))
    }

    fn generate(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        any: InstId,
        dir: Direction,
    ) -> Result<InstId, IrError> {
        let size = integer(b.module(), any, 0)?;
        let info = self.payload(b, any)?;
        let (prefix, input, output) = match dir {
            Direction::Pack => ("pack", ty, info.ty),
            Direction::Unpack => ("unpack", info.ty, ty),
        };
        b.set_insert_location(InsertLocation::Before(ty));
        let func = b.create_func()?;
        b.add_name_hint_decoration(func, format!("{prefix}AnyValue{size}").as_bytes())?;
        let sig = b.get_func_type(output, &[input], None)?;
        b.set_full_type(func, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let param = b.emit_param(Some(input))?;
        let result = if self.bulk_copy(b, ty, size)? {
            b.emit_bit_cast(output, param)?
        } else {
            let src = b.emit_var(input, None)?;
            b.emit_store(src, param)?;
            let dst = b.emit_var(output, None)?;
            let (payload, concrete) = if dir == Direction::Pack {
                (dst, src)
            } else {
                (src, dst)
            };
            let uint = b.get_type(IrOp::UIntType, &[])?;
            let uint_ptr = b.get_type(IrOp::PtrType, &[Some(uint)])?;
            let mut cursor = Cursor {
                dir,
                info: &info,
                payload,
                uint,
                uint_ptr,
                offset: 0,
            };
            if dir == Direction::Pack {
                for &key in &info.keys {
                    let addr = b.emit_field_address_as(uint_ptr, payload, key)?;
                    let zero = b.get_int_value(uint, 0)?;
                    b.emit_store(addr, zero)?;
                }
            }
            cursor.marshal(b, self, concrete)?;
            b.emit_load(dst)?
        };
        b.emit_return_value(Some(result))?;
        Ok(func)
    }

    fn rewrite(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        dir: Direction,
    ) -> Result<(), IrError> {
        let m = b.module();
        let value = operand(m, id, 0)?;
        let result = m.data_type(id)?.ok_or(IrError::InvalidOperand)?;
        let input = m.data_type(value)?.ok_or(IrError::InvalidOperand)?;
        let (ty, any) = if dir == Direction::Pack {
            (input, result)
        } else {
            (result, input)
        };
        let any =
            m.match_id_through_attributed_type(Some(any), |op| op.main_op() == IrOp::AnyValueType)?;
        let replacement = if input == result && any.is_none() {
            value
        } else {
            let any = any.ok_or(IrError::InvalidOperand)?;
            let size = integer(m, any, 0)?;
            let pair = if let Some(&funcs) = self.functions.get(&(ty, size)) {
                funcs
            } else {
                let pack = b.with_fresh_context(|b| self.generate(b, ty, any, Direction::Pack))?;
                let unpack =
                    b.with_fresh_context(|b| self.generate(b, ty, any, Direction::Unpack))?;
                self.functions.insert((ty, size), (pack, unpack));
                (pack, unpack)
            };
            let func = if dir == Direction::Pack {
                pair.0
            } else {
                pair.1
            };
            b.set_insert_location(InsertLocation::Before(id));
            b.emit_call(Some(result), func, &[Some(value)])?
        };
        b.replace_uses(id, replacement)?;
        b.retire_siblings(&[id])
    }

    fn run(&mut self, b: &mut IrBuilder<'_>) -> Result<(), IrError> {
        let root = b.module().root();
        b.process_inst_worklist(
            |b, id, _| match b.module().require(id)?.op().main_op() {
                IrOp::PackAnyValue => self.rewrite(b, id, Direction::Pack),
                IrOp::UnpackAnyValue => self.rewrite(b, id, Direction::Unpack),
                _ => Ok(()),
            },
            true,
        )?;
        let globals = b.module().children(root)?.collect::<Vec<_>>();
        for id in globals {
            if b.module().inst(id).is_none() {
                continue;
            }
            if let Some(ty) = b
                .module()
                .match_id_through_attributed_type(Some(id), |op| {
                    op.main_op() == IrOp::AnyValueType
                })?
            {
                let payload = self.payload(b, ty)?;
                b.replace_uses(ty, payload.ty)?;
            }
        }
        Ok(())
    }
}

pub fn generate_any_value_marshalling_functions(
    module: &mut IrModule,
    target: LayoutTarget,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    let mut context = Context {
        target,
        emit_cpu_via_llvm,
        payloads: HashMap::new(),
        functions: HashMap::new(),
    };
    IrBuilder::new(module).transact(|b| context.run(b))
}

struct Cursor<'a> {
    dir: Direction,
    info: &'a Payload,
    payload: InstId,
    uint: InstId,
    uint_ptr: InstId,
    // The low two bits give the byte position within the current uint field.
    offset: u32,
}

fn cast(b: &mut IrBuilder<'_>, ty: InstId, src: InstId) -> Result<InstId, IrError> {
    b.emit_cast(ty, src, true)?.ok_or(IrError::InvalidOperand)
}

fn element(b: &mut IrBuilder<'_>, base: InstId, index: i64) -> Result<InstId, IrError> {
    let index = b.get_default_int_value(index)?;
    b.emit_element_address(base, index)
}

impl Cursor<'_> {
    fn align(&mut self, alignment: i32) {
        self.offset = align(i64::from(self.offset), alignment) as u32;
    }
    fn advance(&mut self, bytes: u32) {
        self.offset = self.offset.wrapping_add(bytes);
    }
    fn index(&self) -> usize {
        (self.offset / 4) as usize
    }
    fn fits(&self, count: usize) -> bool {
        self.index() + count <= self.info.keys.len()
    }
    fn field(&self, b: &mut IrBuilder<'_>, relative: usize) -> Result<InstId, IrError> {
        b.emit_field_address_as(
            self.uint_ptr,
            self.payload,
            self.info.keys[self.index() + relative],
        )
    }
    fn load(&self, b: &mut IrBuilder<'_>, relative: usize) -> Result<InstId, IrError> {
        let field = self.field(b, relative)?;
        b.emit_load(field)
    }
    fn store(&self, b: &mut IrBuilder<'_>, relative: usize, value: InstId) -> Result<(), IrError> {
        let field = self.field(b, relative)?;
        b.emit_store(field, value)?;
        Ok(())
    }

    fn marshal(
        &mut self,
        b: &mut IrBuilder<'_>,
        context: &mut Context,
        var: InstId,
    ) -> Result<(), IrError> {
        let m = b.module();
        let ptr = m.data_type(var)?.ok_or(IrError::InvalidOperand)?;
        let ty = operand(m, ptr, 0)?;
        let op = m.require(ty)?.op();
        match op {
            IrOp::VoidType => (),
            IrOp::EnumType => {
                let tag = operand(m, ty, 0)?;
                self.basic(b, context.target, tag, var)?;
            }
            IrOp::IntType
            | IrOp::UIntType
            | IrOp::FloatType
            | IrOp::BoolType
            | IrOp::Int8Type
            | IrOp::UInt8Type
            | IrOp::FloatE4M3Type
            | IrOp::FloatE5M2Type
            | IrOp::Int16Type
            | IrOp::UInt16Type
            | IrOp::HalfType
            | IrOp::BFloat16Type
            | IrOp::Int64Type
            | IrOp::UInt64Type
            | IrOp::DoubleType
            | IrOp::PtrType
            | IrOp::IntPtrType
            | IrOp::UIntPtrType => self.basic(b, context.target, ty, var)?,
            IrOp::ArrayType | IrOp::VectorType => {
                for i in 0..integer(m, ty, 1)? {
                    let addr = element(b, var, i)?;
                    self.marshal(b, context, addr)?;
                }
            }
            IrOp::MatrixType => {
                let rows = integer(m, ty, 1)?;
                let cols = integer(m, ty, 2)?;
                if integer(m, ty, 3)? == i64::from(MATRIX_LAYOUT_COLUMN_MAJOR) {
                    for col in 0..cols {
                        for row in 0..rows {
                            let row_addr = element(b, var, row)?;
                            let addr = element(b, row_addr, col)?;
                            self.marshal(b, context, addr)?;
                        }
                    }
                } else {
                    for row in 0..rows {
                        let row_addr = element(b, var, row)?;
                        for col in 0..cols {
                            let addr = element(b, row_addr, col)?;
                            self.marshal(b, context, addr)?;
                        }
                    }
                }
            }
            IrOp::StructType => {
                let info = layout(b, context.target, Rule::Natural, ty)?;
                if let Some(layout) = info {
                    self.align(layout.alignment);
                }
                let start = self.offset;
                let fields = struct_fields(b.module(), ty)?.collect::<Result<Vec<_>, _>>()?;
                for (field, field_ty) in fields {
                    let key = operand(b.module(), field, 0)?;
                    let ptr = b.get_type(IrOp::PtrType, &[field_ty])?;
                    let addr = b.emit_field_address_as(ptr, var, key)?;
                    self.marshal(b, context, addr)?;
                }
                if let Some(layout) = info {
                    let packed = i64::from(self.offset - start);
                    debug_assert!(packed <= layout.size);
                    if packed < layout.size {
                        self.advance((layout.size - packed) as u32);
                    }
                }
            }
            IrOp::AnyValueType => {
                let nested = context.payload(b, ty)?;
                for &key in &nested.keys {
                    let addr = b.emit_field_address_as(self.uint_ptr, var, key)?;
                    self.marshal(b, context, addr)?;
                }
            }
            IrOp::DescriptorHandleType => self.handle(b, context.target, ty, var, true)?,
            _ if is_resource_type(m, Some(ty))? => {
                self.handle(b, context.target, ty, var, false)?
            }
            _ => return Err(IrError::InvalidInstruction),
        }
        Ok(())
    }

    fn basic(
        &mut self,
        b: &mut IrBuilder<'_>,
        target: LayoutTarget,
        ty: InstId,
        var: InstId,
    ) -> Result<(), IrError> {
        let op = b.module().require(ty)?.op();
        match op {
            IrOp::Int8Type | IrOp::UInt8Type | IrOp::FloatE4M3Type | IrOp::FloatE5M2Type => {
                self.narrow(b, ty, var, 1)
            }
            IrOp::Int16Type | IrOp::UInt16Type | IrOp::HalfType | IrOp::BFloat16Type => {
                self.narrow(b, ty, var, 2)
            }
            IrOp::Int64Type | IrOp::UInt64Type | IrOp::DoubleType => self.wide(b, ty, var, false),
            IrOp::PtrType | IrOp::IntPtrType | IrOp::UIntPtrType => match target.pointer_size {
                8 => self.wide(b, ty, var, true),
                4 => {
                    self.align(4);
                    if self.fits(1) {
                        if self.dir == Direction::Pack {
                            let val = b.emit_load(var)?;
                            let bits = b.emit_bit_cast(self.uint, val)?;
                            self.store(b, 0, bits)?;
                            // The pinned 32-bit pointer pack leaves the cursor in place.
                        } else {
                            let bits = self.load(b, 0)?;
                            let val = b.emit_bit_cast(ty, bits)?;
                            b.emit_store(var, val)?;
                            self.advance(4);
                        }
                    }
                    Ok(())
                }
                _ => Err(IrError::InvalidOperand),
            },
            _ if word_scalar(op) || op == IrOp::BoolType => {
                self.align(4);
                if self.fits(1) {
                    if self.dir == Direction::Pack {
                        let val = b.emit_load(var)?;
                        let bits = match op {
                            IrOp::BoolType => {
                                let one = b.get_int_value(self.uint, 1)?;
                                let zero = b.get_int_value(self.uint, 0)?;
                                b.emit_inst(
                                    IrOp::Select,
                                    Some(self.uint),
                                    &[val, one, zero].map(Some),
                                )?
                            }
                            IrOp::UIntType => val,
                            _ => b.emit_bit_cast(self.uint, val)?,
                        };
                        self.store(b, 0, bits)?;
                    } else {
                        let bits = self.load(b, 0)?;
                        let val = match op {
                            IrOp::BoolType => {
                                let zero = b.get_int_value(self.uint, 0)?;
                                b.emit_neq(bits, zero)?
                            }
                            IrOp::UIntType => bits,
                            _ => b.emit_bit_cast(ty, bits)?,
                        };
                        b.emit_store(var, val)?;
                    }
                }
                self.advance(4);
                Ok(())
            }
            _ => Err(IrError::InvalidOperand),
        }
    }

    fn narrow(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        var: InstId,
        bytes: u32,
    ) -> Result<(), IrError> {
        if bytes == 2 {
            self.align(2);
        }
        let shift = i64::from(self.offset % 4) * 8;
        let unsigned = if bytes == 1 {
            IrOp::UInt8Type
        } else {
            IrOp::UInt16Type
        };
        if self.fits(1) {
            if self.dir == Direction::Pack {
                let mut val = b.emit_load(var)?;
                if !b.module().is_integral_type(Some(ty))? {
                    let bits = b.get_type(unsigned, &[])?;
                    val = b.emit_bit_cast(bits, val)?;
                }
                let mut val = cast(b, self.uint, val)?;
                let field = self.field(b, 0)?;
                let old = b.emit_load(field)?;
                let new = if bytes == 1 {
                    let offset = b.get_int_value(self.uint, shift)?;
                    let width = b.get_int_value(self.uint, 8)?;
                    b.emit_bitfield_insert(self.uint, old, val, offset, width)?
                } else {
                    if shift != 0 {
                        let amount = b.get_int_value(self.uint, shift)?;
                        val = b.emit_shl(self.uint, val, amount)?;
                    }
                    let mask =
                        b.get_int_value(self.uint, if shift == 0 { 0xffff0000 } else { 0xffff })?;
                    let preserved = b.emit_bit_and(self.uint, old, mask)?;
                    b.emit_bit_or(self.uint, preserved, val)?
                };
                b.emit_store(field, new)?;
            } else {
                let word = self.load(b, 0)?;
                let bits = if bytes == 1 {
                    let offset = b.get_int_value(self.uint, shift)?;
                    let width = b.get_int_value(self.uint, 8)?;
                    b.emit_bitfield_extract(self.uint, word, offset, width)?
                } else if shift == 0 {
                    let mask = b.get_int_value(self.uint, 0xffff)?;
                    b.emit_bit_and(self.uint, word, mask)?
                } else {
                    let amount = b.get_int_value(self.uint, shift)?;
                    b.emit_shr(self.uint, word, amount)?
                };
                let op = b.module().require(ty)?.op();
                let narrow = b.get_type(
                    if matches!(op, IrOp::Int8Type | IrOp::Int16Type) {
                        op
                    } else {
                        unsigned
                    },
                    &[],
                )?;
                let mut val = cast(b, narrow, bits)?;
                if b.module().data_type(val)? != Some(ty) {
                    val = b.emit_bit_cast(ty, val)?;
                }
                b.emit_store(var, val)?;
            }
        }
        self.advance(bytes);
        Ok(())
    }

    fn split64(&self, b: &mut IrBuilder<'_>, src: InstId) -> Result<(InstId, InstId), IrError> {
        let low = cast(b, self.uint, src)?;
        let u64_ty = b.get_type(IrOp::UInt64Type, &[])?;
        let shift = b.get_default_int_value(32)?;
        let high = b.emit_shr(u64_ty, src, shift)?;
        Ok((low, cast(b, self.uint, high)?))
    }

    fn wide(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: InstId,
        var: InstId,
        pointer: bool,
    ) -> Result<(), IrError> {
        self.align(8);
        if !self.fits(1) {
            return Ok(());
        }
        if self.dir == Direction::Pack {
            let src = b.emit_load(var)?;
            let (low, high) = if pointer {
                let pair = b.get_vector_type(self.uint, 2)?;
                let bits = b.emit_bit_cast(pair, src)?;
                (
                    b.emit_element_extract_at_index(bits, 0)?,
                    b.emit_element_extract_at_index(bits, 1)?,
                )
            } else {
                let u64_ty = b.get_type(IrOp::UInt64Type, &[])?;
                let bits = b.emit_bit_cast(u64_ty, src)?;
                self.split64(b, bits)?
            };
            self.store(b, 0, low)?;
            self.advance(4);
            if self.fits(1) {
                self.store(b, 0, high)?;
                self.advance(4);
            }
        } else {
            let low = self.load(b, 0)?;
            self.advance(4);
            if self.fits(1) {
                let high = self.load(b, 0)?;
                self.advance(4);
                let val = if pointer {
                    let pair = b.get_vector_type(self.uint, 2)?;
                    let bits = b.emit_make_vector(Some(pair), &[low, high].map(Some))?;
                    b.emit_bit_cast(ty, bits)?
                } else {
                    let bits = b.emit_make_uint64(low, high)?;
                    if b.module().require(ty)?.op() == IrOp::UInt64Type {
                        bits
                    } else {
                        b.emit_bit_cast(ty, bits)?
                    }
                };
                b.emit_store(var, val)?;
            }
        }
        Ok(())
    }

    fn handle(
        &mut self,
        b: &mut IrBuilder<'_>,
        target: LayoutTarget,
        ty: InstId,
        var: InstId,
        descriptor: bool,
    ) -> Result<(), IrError> {
        self.align(4);
        let bindless = resources_are_bindless(target.target);
        let size = layout(b, target, Rule::Natural, ty)?
            .filter(|info| info.size > 0)
            .map_or(8, |info| info.size);
        let indexed = descriptor && !bindless;
        let size = if indexed { 8 } else { size };
        let words = (size as usize).div_ceil(4);
        if descriptor {
            debug_assert!(matches!(words, 2 | 4));
        }
        let metal = descriptor && bindless && is_metal_target(target.target);
        let fits = self.fits(words);
        if self.dir == Direction::Pack && (fits || descriptor && bindless) {
            let src = b.emit_load(var)?;
            if fits {
                if metal && size == 8 {
                    let u64_ty = b.get_type(IrOp::UInt64Type, &[])?;
                    let bits = b.emit_inst(
                        IrOp::CastDescriptorHandleToUInt64,
                        Some(u64_ty),
                        &[Some(src)],
                    )?;
                    let (low, high) = self.split64(b, bits)?;
                    self.store(b, 0, low)?;
                    self.store(b, 1, high)?;
                } else {
                    debug_assert!(!metal);
                    let vector = b.get_vector_type(self.uint, words as i64)?;
                    if indexed {
                        let bits = b.emit_inst(
                            IrOp::CastDescriptorHandleToUInt2,
                            Some(vector),
                            &[Some(src)],
                        )?;
                        let low = b.emit_element_extract_at_index(bits, 0)?;
                        let high = b.emit_element_extract_at_index(bits, 1)?;
                        self.store(b, 0, low)?;
                        self.store(b, 1, high)?;
                    } else {
                        let bits = b.emit_bit_cast(vector, src)?;
                        for i in 0..words {
                            let part = b.emit_element_extract_at_index(bits, i as i64)?;
                            self.store(b, i, part)?;
                        }
                    }
                }
            }
        } else if self.dir == Direction::Unpack && fits {
            let value = if metal && size == 8 {
                let low = self.load(b, 0)?;
                let high = self.load(b, 1)?;
                let u64_ty = b.get_type(IrOp::UInt64Type, &[])?;
                let low = cast(b, u64_ty, low)?;
                let high = cast(b, u64_ty, high)?;
                let shift = b.get_default_int_value(32)?;
                let shifted = b.emit_shl(u64_ty, high, shift)?;
                let bits = b.emit_bit_or(u64_ty, low, shifted)?;
                b.emit_inst(IrOp::CastUInt64ToDescriptorHandle, Some(ty), &[Some(bits)])?
            } else {
                debug_assert!(!metal);
                let mut components = Vec::with_capacity(words);
                for i in 0..words {
                    components.push(Some(self.load(b, i)?));
                }
                let vector = b.get_vector_type(self.uint, words as i64)?;
                let bits = b.emit_make_vector(Some(vector), &components)?;
                if indexed {
                    b.emit_inst(IrOp::CastUInt2ToDescriptorHandle, Some(ty), &[Some(bits)])?
                } else {
                    b.emit_bit_cast(ty, bits)?
                }
            };
            b.emit_store(var, value)?;
        }
        if fits || descriptor {
            self.advance(size as u32);
        }
        Ok(())
    }
}
