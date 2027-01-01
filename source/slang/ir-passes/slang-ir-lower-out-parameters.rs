// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-out-parameters.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_clone::clone_decoration_from,
    ir_inline::inline_call_with_builder,
    ir_insts_info::IrOp,
    source_loc::c_string_prefix,
};

type ResultIr<T> = Result<T, IrError>;

// Only a function's own decoration takes precedence over the result layout.
// A user semantic in the layout does not represent a system value.
fn result_semantic(m: &IrModule, f: InstId) -> ResultIr<Option<InstId>> {
    if let Some(decor) = m.find_decoration(f, IrOp::SemanticDecoration)? {
        return Ok(Some(decor));
    }
    for d in m.decorations(f)? {
        let decor = m.require(d)?;
        if decor.op() != IrOp::LayoutDecoration {
            continue;
        }
        let Some(entry) = m.match_through_attributed_type(decor.checked_operand(0)?, |op| {
            op == IrOp::EntryPointLayout
        })?
        else {
            continue;
        };
        if entry.operand_count() < 2 {
            continue;
        }
        let result = entry.required_operand(1)?;
        return m.var_layout_find_system_value_semantic_attr(result);
    }
    Ok(None)
}

fn add_semantic(b: &mut IrBuilder<'_>, key: InstId, src: InstId) -> ResultIr<()> {
    let m = b.module();
    let inst = m.require(src)?;
    let name = inst.required_operand(0)?;
    let mut index = m.int_value(inst.required_operand(1)?)?;
    if inst.op() == IrOp::SemanticDecoration {
        index = i64::from(index as i32);
    }
    let literal = b.get_default_int_value(index)?;
    b.add_decoration(key, IrOp::SemanticDecoration, &[Some(name), Some(literal)])?;
    Ok(())
}

fn key(b: &mut IrBuilder<'_>, name: &[u8]) -> ResultIr<InstId> {
    let id = b.create_struct_key()?;
    b.add_name_hint_decoration(id, name)?;
    Ok(id)
}
fn clone_decorations(b: &mut IrBuilder<'_>, source: InstId, target: InstId) -> ResultIr<()> {
    let decorations = b.module().decorations(source)?.collect::<Vec<_>>();
    for d in decorations {
        clone_decoration_from(None, None, b, d, target)?;
    }
    Ok(())
}

struct Param {
    original: InstId,
    ty: InstId,
    field: Option<InstId>,
    inout: bool,
}
impl Param {
    fn input(&self) -> bool {
        self.field.is_none() || self.inout
    }
}
fn parameters(b: &mut IrBuilder<'_>, func: InstId) -> ResultIr<Vec<Param>> {
    let original = b.module().entry_params(func)?.collect::<Vec<_>>();
    let mut params = Vec::with_capacity(original.len());
    for p in original {
        let m = b.module();
        let data = m.data_type(p)?.ok_or(IrError::InvalidPayload)?;
        let Some(ptr) = m.match_through_attributed_type(Some(data), |op| {
            op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
        })?
        else {
            params.push(Param {
                original: p,
                ty: data,
                field: None,
                inout: false,
            });
            continue;
        };
        let ty = ptr.required_operand(0)?;
        let inout = ptr.op() == IrOp::BorrowInOutParamType;
        let name = m.name_hint(p)?.unwrap_or(b"param").to_vec();
        let field = key(b, c_string_prefix(&name))?;
        let decorations = b.module().decorations(p)?.collect::<Vec<_>>();
        for d in decorations {
            if b.module().require(d)?.op() == IrOp::SemanticDecoration {
                add_semantic(b, field, d)?;
            }
        }
        params.push(Param {
            original: p,
            ty,
            field: Some(field),
            inout,
        });
    }
    Ok(params)
}

fn lower(b: &mut IrBuilder<'_>, func: InstId, force: bool) -> ResultIr<InstId> {
    let original_result = b
        .module()
        .function_result_type(func)?
        .ok_or(IrError::InvalidPayload)?;
    let result_key = if b
        .module()
        .match_through_attributed_type(Some(original_result), |op| op == IrOp::VoidType)?
        .is_some()
    {
        None
    } else {
        let field = key(b, b"result")?;
        if let Some(source) = result_semantic(b.module(), func)? {
            add_semantic(b, field, source)?;
        }
        Some(field)
    };
    let params = parameters(b, func)?;
    // Upstream creates keys even when the original function is returned.
    if !force && params.iter().all(Param::input) {
        return Ok(func);
    }
    let wrapper = b.create_func()?;
    clone_decorations(b, func, wrapper)?;
    let mut fields = params.iter().filter_map(|p| p.field.map(|k| (k, p.ty)));
    let record = force || result_key.is_some() || fields.clone().nth(1).is_some();
    let result = if record {
        let record = b.create_struct_type()?;
        let mut name = b.module().name_hint(func)?.unwrap_or(b"Function").to_vec();
        name.extend_from_slice(b"_Result");
        b.add_name_hint_decoration(record, c_string_prefix(&name))?;
        if let Some(k) = result_key {
            b.create_struct_field(Some(record), k, original_result)?;
        }
        for (k, ty) in fields {
            b.create_struct_field(Some(record), k, ty)?;
        }
        record
    } else {
        fields
            .next()
            .expect("a scalar result requires one output")
            .1
    };
    let inputs = params
        .iter()
        .filter(|p| p.input())
        .map(|p| p.ty)
        .collect::<Vec<_>>();
    let signature = b.get_func_type(result, &inputs, None)?;
    b.set_full_type(wrapper, signature)?;
    b.set_insert_location(InsertLocation::AtEnd(wrapper));
    b.emit_block()?;
    let mut args = Vec::with_capacity(params.len());
    let mut outputs = Vec::new();
    for p in params {
        let input = if p.input() {
            let id = b.emit_param(Some(p.ty))?;
            clone_decorations(b, p.original, id)?;
            Some(id)
        } else {
            None
        };
        if p.field.is_some() {
            let var = b.emit_var(p.ty, None)?;
            if let Some(id) = input {
                b.emit_store(var, id)?;
            }
            outputs.push(var);
            args.push(Some(var));
        } else {
            args.push(input);
        }
    }
    let call = b.emit_call(Some(original_result), func, &args)?;
    let mut values = Vec::new();
    if result_key.is_some() {
        values.push(Some(call));
    }
    for var in outputs {
        values.push(Some(b.emit_load(var)?));
    }
    let value = if record {
        Some(b.emit_make_struct(Some(result), &values)?)
    } else {
        values[0]
    };
    b.emit_return_value(value)?;
    if b.module().uses(func)?.count() == 1 {
        if !inline_call_with_builder(b, call)? {
            return Err(IrError::InvalidControlFlow);
        }
        let decorations = b.module().decorations(func)?.collect::<Vec<_>>();
        for d in decorations {
            if matches!(
                b.module().require(d)?.op(),
                IrOp::KeepAliveDecoration | IrOp::EntryPointDecoration
            ) {
                b.insert_with_undo(d, InsertLocation::Detached)?;
            }
        }
        b.retire_siblings(&[func])?;
    }
    Ok(wrapper)
}

pub fn lower_out_parameters(
    m: &mut IrModule,
    func: InstId,
    always_use_return_struct: bool,
) -> ResultIr<InstId> {
    IrBuilder::new(m).transact(|b| lower(b, func, always_use_return_struct))
}
