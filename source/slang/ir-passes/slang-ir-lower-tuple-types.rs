// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-tuple-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.
use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};
use indexmap::IndexSet;
use std::collections::HashMap;

struct Tuple {
    original: InstId,
    structure: InstId,
    fields: Vec<InstId>,
}

impl Tuple {
    fn field(&self, index: usize) -> Result<InstId, IrError> {
        self.fields
            .get(index)
            .copied()
            .ok_or(IrError::InvalidOperand)
    }
}

#[derive(Default)]
struct Context {
    // Either the tuple or its replacement may appear along a nested access path.
    by_type: HashMap<InstId, usize>,
    tuples: Vec<Tuple>,
}

fn extract(b: &mut IrBuilder<'_>, base: InstId, field: InstId) -> Result<InstId, IrError> {
    let field = b.module().require(field)?;
    b.emit_field_extract_as(field.checked_operand(1)?, base, field.required_operand(0)?)
}

fn address(b: &mut IrBuilder<'_>, base: InstId, field: InstId) -> Result<InstId, IrError> {
    let field = b.module().require(field)?;
    let key = field.required_operand(0)?;
    let ptr = b.get_type(IrOp::PtrType, &[field.checked_operand(1)?])?;
    b.emit_field_address_as(ptr, base, key)
}

fn replace(b: &mut IrBuilder<'_>, old: InstId, new: InstId) -> Result<(), IrError> {
    b.replace_uses(old, new)?;
    b.retire_siblings(&[old])
}

fn index(m: &IrModule, operand: Option<InstId>) -> Result<usize, IrError> {
    let value = m.int_value(operand.ok_or(IrError::InvalidOperand)?)?;
    Ok(usize::try_from(value).unwrap_or(usize::MAX))
}

impl Context {
    fn lower(
        &mut self,
        b: &mut IrBuilder<'_>,
        ty: Option<InstId>,
    ) -> Result<Option<usize>, IrError> {
        let Some(ty) = ty else { return Ok(None) };
        if let Some(&id) = self.by_type.get(&ty) {
            return Ok(Some(id));
        }
        let inst = b.module().require(ty)?;
        if inst.op() != IrOp::TupleType {
            return Ok(None);
        }
        let mut elements = inst.operands().collect::<Vec<_>>();
        let structure = b.create_struct_type()?;
        if let Some(sentinel) = b
            .module()
            .match_id_through_attributed_type(elements.last().copied().flatten(), |op| {
                op.main_op() == IrOp::TupleNameType
            })?
        {
            elements.pop();
            let name = b.module().require(sentinel)?.required_operand(0)?;
            let name = b.module().string_value(name)?.to_vec();
            b.add_name_hint_decoration(structure, &name)?;
            b.add_decoration(structure, IrOp::OptimizableTypeDecoration, &[])?;
            let context = IrOp::AutodiffParameterContextTypeDecoration;
            if b.module().find_decoration(sentinel, context)?.is_some() {
                b.add_decoration(structure, context, &[])?;
            }
        } else {
            b.add_name_hint_decoration(structure, b"Tuple")?;
        }
        let mut fields = Vec::with_capacity(elements.len());
        for (i, element) in elements.into_iter().enumerate() {
            let ty = match self.lower(b, element)? {
                Some(id) => Some(self.tuples[id].structure),
                None => element,
            };
            let key = b.create_struct_key()?;
            b.add_name_hint_decoration(key, format!("value{i}").as_bytes())?;
            fields.push(b.create_struct_field(Some(structure), key, ty)?);
        }
        let id = self.tuples.len();
        self.tuples.push(Tuple {
            original: ty,
            structure,
            fields,
        });
        self.by_type.insert(ty, id);
        self.by_type.insert(structure, id);
        Ok(Some(id))
    }

    fn result(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<&Tuple, IrError> {
        let ty = b.module().data_type(id)?;
        let i = self.lower(b, ty)?.ok_or(IrError::InvalidOperand)?;
        Ok(&self.tuples[i])
    }

    fn trim(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        work: &mut IndexSet<InstId>,
    ) -> Result<(), IrError> {
        let inst = b.module().require(id)?;
        let last = inst.op() == IrOp::TrimLastOfPack;
        let base = inst.required_operand(0)?;
        let type_tuple = self.lower(b, Some(base))?;
        let base_ty = b.module().data_type(base)?;
        let tuple = match type_tuple {
            Some(i) => i,
            None => match self.lower(b, base_ty)? {
                Some(i) => i,
                None => return Ok(()),
            },
        };
        let fields = &self.tuples[tuple].fields;
        let start = usize::from(!last && !fields.is_empty());
        let end = fields.len().saturating_sub(usize::from(last));
        let mut elements = Vec::with_capacity(end - start);
        let base_tuple = b
            .module()
            .match_id_through_attributed_type(base_ty, |op| op.main_op() == IrOp::TupleType)?;
        for i in start..end {
            let field = fields[i];
            let element = if type_tuple.is_some() {
                b.module().require(field)?.checked_operand(1)?
            } else if let Some(ty) = base_tuple {
                let ty = b.module().require(ty)?.checked_operand(i)?;
                b.emit_get_tuple_element_constant_index(ty, base, i)?
            } else {
                Some(extract(b, base, field)?)
            };
            if type_tuple.is_none() {
                work.insert(element.ok_or(IrError::InvalidOperand)?);
            }
            elements.push(element);
        }
        let new = if type_tuple.is_some() {
            b.get_type(IrOp::TupleType, &elements)?
        } else {
            b.emit_make_tuple(b.module().data_type(id)?, &elements)?
        };
        work.insert(new);
        replace(b, id, new)
    }

    fn update(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let inst = b.module().require(id)?;
        let old = inst.required_operand(0)?;
        let value = inst.checked_operand(1)?;
        let keys = inst.operands().skip(2).collect::<Vec<_>>();
        let mut ty = b.module().data_type(old)?;
        let mut changed = false;
        let mut chain = Vec::new();
        for key in keys {
            let m = b.module();
            if let Some(key) =
                m.match_id_through_attributed_type(key, |op| op.main_op() == IrOp::StructKey)?
            {
                let Some(structure) =
                    m.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::StructType)?
                else {
                    return Ok(());
                };
                let field = m
                    .find_struct_field(structure, key)?
                    .ok_or(IrError::InvalidOperand)?;
                ty = m.require(field)?.checked_operand(1)?;
                chain.push(Some(key));
            } else if let Some(array) = m.match_id_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            })? {
                ty = m.require(array)?.checked_operand(0)?;
                chain.push(key);
            } else if let Some(i) = self.lower(b, ty)? {
                let index = index(b.module(), key)?;
                let Some(&field) = self.tuples[i].fields.get(index) else {
                    break;
                };
                let field = b.module().require(field)?;
                ty = field.checked_operand(1)?;
                chain.push(field.checked_operand(0)?);
                changed = true;
            } else {
                break;
            }
        }
        if changed {
            let new = b.emit_update_element_chain(old, &chain, value)?;
            replace(b, id, new)?;
        }
        Ok(())
    }

    fn swizzle_write(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
        let inst = b.module().require(id)?;
        let store = inst.op() == IrOp::SwizzledStore;
        let base = inst.required_operand(0)?;
        let source = inst.required_operand(1)?;
        let indices = inst.operands().skip(2).collect::<Vec<_>>();
        let mut ty = b.module().data_type(base)?;
        if store {
            ty = b.try_get_pointed_to_type(ty)?;
        }
        let dest = self.lower(b, ty)?;
        let source_info = self.lower(b, b.module().data_type(source)?)?;
        let Some(dest) = dest else { return Ok(()) };
        let tuple = &self.tuples[dest];
        let mut elements = Vec::new();
        if !store {
            for &field in &tuple.fields {
                elements.push(Some(extract(b, base, field)?));
            }
        }
        for (i, key) in indices.into_iter().enumerate() {
            let index = index(b.module(), key)?;
            let dest = if store {
                Some(address(b, base, tuple.field(index)?)?)
            } else {
                None
            };
            let element = match source_info {
                Some(src) => extract(b, source, self.tuples[src].field(i)?)?,
                None => source,
            };
            if let Some(dest) = dest {
                b.emit_store(dest, element)?;
            } else {
                *elements.get_mut(index).ok_or(IrError::InvalidOperand)? = Some(element);
            }
        }
        if store {
            return b.retire_siblings(&[id]);
        }
        let ty = self.result(b, id)?.structure;
        let new = b.emit_make_struct(Some(ty), &elements)?;
        replace(b, id, new)
    }

    fn process(
        &mut self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        work: &mut IndexSet<InstId>,
    ) -> Result<(), IrError> {
        let op = b.module().require(id)?.op();
        if op != IrOp::IndexedFieldKey {
            b.set_insert_location(InsertLocation::Before(id));
        }
        let new = match op {
            IrOp::TupleType => {
                self.lower(b, Some(id))?;
                return Ok(());
            }
            IrOp::MakeTuple | IrOp::MakeValuePack => {
                let tuple = self.result(b, id)?;
                let args = b
                    .module()
                    .require(id)?
                    .operands()
                    .take(tuple.fields.len())
                    .collect::<Vec<_>>();
                if args.len() != tuple.fields.len() {
                    return Err(IrError::InvalidOperand);
                }
                b.emit_make_struct(Some(tuple.structure), &args)?
            }
            IrOp::GetTupleElement | IrOp::GetElementPtr | IrOp::IndexedFieldKey => {
                let inst = b.module().require(id)?;
                let base = inst.required_operand(0)?;
                let key = inst.checked_operand(1)?;
                let ty = match op {
                    IrOp::IndexedFieldKey => Some(base),
                    IrOp::GetElementPtr => {
                        b.try_get_pointed_to_type(b.module().data_type(base)?)?
                    }
                    _ => b.module().data_type(base)?,
                };
                let Some(i) = self.lower(b, ty)? else {
                    return if op == IrOp::GetTupleElement {
                        Err(IrError::InvalidOperand)
                    } else {
                        Ok(())
                    };
                };
                let field = self.tuples[i].field(index(b.module(), key)?)?;
                match op {
                    IrOp::IndexedFieldKey => b.module().require(field)?.required_operand(0)?,
                    IrOp::GetElementPtr => address(b, base, field)?,
                    _ => extract(b, base, field)?,
                }
            }
            IrOp::Swizzle => {
                let base = b.module().require(id)?.required_operand(0)?;
                let Some(i) = self.lower(b, b.module().data_type(base)?)? else {
                    return Ok(());
                };
                let keys = b
                    .module()
                    .require(id)?
                    .operands()
                    .skip(1)
                    .collect::<Vec<_>>();
                let mut elements = Vec::with_capacity(keys.len());
                for key in keys {
                    let field = self.tuples[i].field(index(b.module(), key)?)?;
                    elements.push(Some(extract(b, base, field)?));
                }
                if let [Some(value)] = elements.as_slice() {
                    *value
                } else {
                    let ty = self.result(b, id)?.structure;
                    b.emit_make_struct(Some(ty), &elements)?
                }
            }
            IrOp::SwizzleSet | IrOp::SwizzledStore => return self.swizzle_write(b, id),
            IrOp::TrimFirstOfPack | IrOp::TrimLastOfPack => return self.trim(b, id, work),
            IrOp::UpdateElement => return self.update(b, id),
            _ => return Ok(()),
        };
        replace(b, id, new)
    }
}

/// Lower global type packs first, then tuples and their uses outside generic bodies.
pub fn lower_tuples(
    module: &mut IrModule,
    _sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| {
        let m = b.module();
        let mut packs = Vec::new();
        for id in m.children(m.root())? {
            if m.require(id)?.op() == IrOp::TypePack {
                packs.push(id);
            }
        }
        for pack in packs {
            b.set_insert_location(InsertLocation::Before(pack));
            let args = b.module().require(pack)?.operands().collect::<Vec<_>>();
            let ty = b.get_type(IrOp::TupleType, &args)?;
            replace(b, pack, ty)?;
        }
        let mut context = Context::default();
        b.process_inst_worklist(
            |b, id, work| b.with_fresh_context(|b| context.process(b, id, work)),
            true,
        )?;
        for tuple in context.tuples {
            b.replace_uses(tuple.original, tuple.structure)?;
        }
        Ok(())
    })
}
