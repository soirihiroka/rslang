// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-binding-query.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule,
        LayoutResourceKind as Kind,
    },
    ir_insts_info::IrOp,
    ir_util::{find_var_layout, get_param_index_in_block},
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_system_shared::{
        RESOURCE_ACCESS_READ_ONLY, TEXTURE_ACCESS_PARAMETER_INDEX,
        TEXTURE_IS_ARRAY_PARAMETER_INDEX, TEXTURE_SHAPE_PARAMETER_INDEX,
    },
};
use indexmap::IndexSet;
use std::collections::HashMap;

type ResultIr<T> = Result<T, IrError>;
type Binding = [Option<InstId>; 2];
const QUERIES: [IrOp; 2] = [IrOp::GetRegisterIndex, IrOp::GetRegisterSpace];

fn element_kind(m: &IrModule, ty: InstId) -> ResultIr<Option<Kind>> {
    let Some(id) = m.unwrap_attributed_type(Some(ty))? else {
        return Ok(None);
    };
    let node = m.require(id)?;
    let op = node.op();
    if op.is_in(
        IrOp::FirstSamplerStateTypeBase,
        IrOp::LastSamplerStateTypeBase,
    ) {
        return Ok(Some(Kind::SamplerState));
    }
    if op == IrOp::ConstantBufferType {
        return Ok(Some(Kind::ConstantBuffer));
    }
    if !op.is_in(IrOp::FirstResourceType, IrOp::LastResourceType) {
        return Ok(None);
    }
    let shape = m
        .require(node.required_operand(TEXTURE_SHAPE_PARAMETER_INDEX as usize)?)?
        .op();
    // getShape includes the array flag. Only the unflagged shapes have
    // cases in the binding-query lowering switch.
    if !matches!(
        shape,
        IrOp::TextureShape1DType
            | IrOp::TextureShape2DType
            | IrOp::TextureShape3DType
            | IrOp::TextureShapeCubeType
            | IrOp::TextureShapeBufferType
    ) || m.int_value(node.required_operand(TEXTURE_IS_ARRAY_PARAMETER_INDEX as usize)?)? != 0
    {
        return Ok(None);
    }
    let access = m.match_id_through_attributed_type(
        node.checked_operand(TEXTURE_ACCESS_PARAMETER_INDEX as usize)?,
        |op| op == IrOp::IntLit,
    )?;
    Ok(Some(
        if let Some(value) = access
            && m.int_value(value)? == i64::from(RESOURCE_ACCESS_READ_ONLY)
        {
            Kind::ShaderResource
        } else {
            Kind::UnorderedAccess
        },
    ))
}

fn stride(m: &IrModule, ty: InstId) -> ResultIr<Option<usize>> {
    let Some(kind) = element_kind(m, ty)? else {
        return Ok(None);
    };
    let Some(decor) = m.find_decoration(ty, IrOp::LayoutDecoration)? else {
        return Ok(Some(1));
    };
    let Some(layout) = m
        .match_id_through_attributed_type(m.require(decor)?.checked_operand(0)?, |op| {
            op.is_in(IrOp::FirstTypeLayout, IrOp::LastTypeLayout)
        })?
    else {
        return Ok(Some(1));
    };
    let attr = match m.type_layout_find_size_attr(layout, kind)? {
        Some(id) => Some(id),
        None => m.type_layout_find_size_attr(layout, Kind::DescriptorTableSlot)?,
    };
    let Some(attr) = attr else {
        return Ok(None);
    };
    Ok(Some(
        m.type_size_attr_size(attr)?
            .finite_value()
            .ok_or(IrError::InvalidPayload)?,
    ))
}

struct Pass {
    uint: InstId,
    values: HashMap<InstId, Binding>,
    work: IndexSet<InstId>,
}
impl Pass {
    fn global(&self, b: &mut IrBuilder<'_>, id: InstId) -> ResultIr<Binding> {
        let m = b.module();
        if let Some(layout) = find_var_layout(m, id)? {
            for attr in m.var_layout_offset_attrs(layout)? {
                if matches!(
                    m.layout_attr_kind(attr)?,
                    Kind::ShaderResource
                        | Kind::UnorderedAccess
                        | Kind::ConstantBuffer
                        | Kind::SamplerState
                        | Kind::DescriptorTableSlot
                ) {
                    let (index, space) = m.var_offset_attr_values(attr)?;
                    return Ok([
                        Some(b.get_int_value(self.uint, index as i64)?),
                        Some(b.get_int_value(self.uint, space as i64)?),
                    ]);
                }
            }
        }
        Ok([None; 2])
    }
    fn element(&self, b: &mut IrBuilder<'_>, id: InstId, base: Binding) -> ResultIr<Binding> {
        let [Some(index), Some(space)] = base else {
            return Ok(base);
        };
        let m = b.module();
        let subscript = m.require(id)?.required_operand(1)?;
        let ty = m.data_type(id)?.ok_or(IrError::InvalidPayload)?;
        let Some(step) = stride(m, ty)? else {
            return Ok([None; 2]);
        };
        b.with_insert_location(InsertLocation::Before(id), |b| {
            let factor = b.get_int_value(self.uint, step as i64)?;
            let offset = b.emit_mul(self.uint, factor, subscript)?;
            Ok([Some(b.emit_add(self.uint, offset, index)?), Some(space)])
        })
    }
    fn rewrite(&mut self, b: &mut IrBuilder<'_>, id: InstId, slot: usize) -> ResultIr<()> {
        let inst = b.module().require(id)?;
        let op = inst.op();
        let ty = inst.full_type();
        let arg = inst.required_operand(slot)?;
        let mut args = inst.operands().collect::<Vec<_>>();
        b.with_insert_location(InsertLocation::Before(id), |b| {
            let binding = if let Some(&binding) = self.values.get(&arg) {
                binding
            } else {
                let mut queries = [None; 2];
                for (dst, op) in queries.iter_mut().zip(QUERIES) {
                    let query = b.emit_inst(op, Some(self.uint), &[Some(arg)])?;
                    self.work.insert(query);
                    *dst = Some(query);
                }
                queries
            };
            args.splice(slot + 1..slot + 1, binding);
            let new = b.emit_inst(op, ty, &args)?;
            b.transfer_decorations(id, new)?;
            b.replace_uses(id, new)?;
            b.retire_siblings(&[id])
        })
    }
    fn parameter(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> ResultIr<Binding> {
        let m = b.module();
        let block = m.require(id)?.parent().ok_or(IrError::InvalidControlFlow)?;
        let n = usize::try_from(get_param_index_in_block(m, id)?)
            .map_err(|_| IrError::InvalidControlFlow)?;
        let func = m
            .require(block)?
            .parent()
            .ok_or(IrError::InvalidControlFlow)?;
        let entry = m.children(func)?.next() == Some(block);
        let loc = m.require(id)?.source_loc;
        let name = m.name_hint(id)?.map(<[u8]>::to_vec);
        let index = b.create_param(Some(self.uint))?;
        let space = b.create_param(Some(self.uint))?;
        b.insert_with_undo(space, InsertLocation::After(id))?;
        b.insert_with_undo(index, InsertLocation::After(id))?;
        if let Some(name) = name {
            for (param, suffix) in [(index, b".index"), (space, b".space")] {
                b.add_name_hint_decoration(param, &[name.as_slice(), suffix].concat())?;
            }
        }
        b.set_inst_source_loc(index, loc)?;
        b.set_inst_source_loc(space, loc)?;
        let target = if entry { func } else { block };
        // Removing the original instruction clears the current IRUse's
        // nextUse link in Slang. Its loop stops at the first rewritten site.
        let m = b.module();
        let mut site = None;
        for edge in m.uses(target)? {
            let user = m.require(edge.user)?;
            let start = match user.op() {
                IrOp::Call if entry => 1,
                IrOp::UnconditionalBranch | IrOp::Loop if !entry => {
                    user.operand_count() as usize - m.branch_arguments(edge.user)?.len()
                }
                _ => continue,
            };
            if user.checked_operand(0)? == Some(target) {
                site = Some((edge.user, start + n));
                break;
            }
        }
        if let Some((user, slot)) = site {
            self.rewrite(b, user, slot)?;
        }
        Ok([Some(index), Some(space)])
    }

    fn binding(&mut self, b: &mut IrBuilder<'_>, mut value: InstId) -> ResultIr<Binding> {
        // Resolve long indexing chains without recursion. Cache each prefix so
        // index and space queries share arithmetic and added parameter slots.
        let mut path = IndexSet::new();
        let mut binding = loop {
            if let Some(&cached) = self.values.get(&value) {
                break cached;
            }
            let inst = b.module().require(value)?;
            let binding = match inst.op() {
                IrOp::GetElement => {
                    if !path.insert(value) {
                        return Err(IrError::CyclicDependency);
                    }
                    value = inst.required_operand(0)?;
                    continue;
                }
                IrOp::GlobalParam => self.global(b, value)?,
                IrOp::Param => self.parameter(b, value)?,
                _ => [None; 2],
            };
            self.values.insert(value, binding);
            break binding;
        };
        while let Some(id) = path.pop() {
            binding = self.element(b, id, binding)?;
            self.values.insert(id, binding);
        }
        Ok(binding)
    }
    fn run(
        &mut self,
        b: &mut IrBuilder<'_>,
        sink: &mut DiagnosticSink,
    ) -> Result<(), IrDiagnosticError> {
        self.work.insert(b.module().root());
        while let Some(id) = self.work.pop() {
            // A call or branch already queued by its parent can be replaced
            // while we are processing a query in a different block.
            let Some(inst) = b.module().inst(id) else {
                continue;
            };
            if let Some(slot) = QUERIES.iter().position(|&op| op == inst.op()) {
                let value = inst.required_operand(0)?;
                let loc = inst.source_loc;
                if let Some(result) = self.binding(b, value)?[slot] {
                    b.replace_uses(id, result)?;
                    b.retire_siblings(&[id])?;
                    continue;
                }
                emit_generated(
                    sink,
                    b"opaqueReferenceMustResolveToGlobal",
                    &[("location", DiagnosticValue::Location(loc))],
                )?;
            }
            // getLastChild starts only on an ordinary child. Following prev
            // from there also visits the parent's leading decorations.
            let m = b.module();
            let mut child = m.require(id)?.last_decoration_or_child();
            if let Some(last) = child
                && m.require(last)?.is_decoration()
            {
                continue;
            }
            while let Some(next) = child {
                self.work.insert(next);
                child = m.require(next)?.prev();
            }
        }
        Ok(())
    }
}
pub fn lower_binding_queries(
    m: &mut IrModule,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    IrBuilder::new(m).transact_result(|b| {
        let uint = b.get_type(IrOp::UIntType, &[])?;
        Pass {
            uint,
            values: HashMap::new(),
            work: IndexSet::new(),
        }
        .run(b, sink)
    })
}
