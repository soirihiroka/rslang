// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-resolve-varying-input-ref.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule, UseSlot},
    ir_insts_info::IrOp,
    ir_util::get_root_addr_with_access_chain,
};

fn is_param(m: &IrModule, id: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        m.require(id)?.op(),
        IrOp::Param | IrOp::GlobalParam
    ))
}

fn source_pointer(m: &IrModule, root: InstId) -> Result<Option<InstId>, IrError> {
    let mut source = None;
    for edge in m.uses(root)? {
        let Some(store) =
            m.match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == IrOp::Store)?
        else {
            continue;
        };
        if store != edge.user || edge.slot != UseSlot::Operand(0) {
            continue;
        }
        let value = m
            .require(store)?
            .operands()
            .nth(1)
            .ok_or(IrError::InvalidOperand)?;
        if let Some(load) =
            m.match_through_attributed_type(value, |op| op.main_op() == IrOp::Load)?
        {
            let ptr = load.required_operand(0)?;
            if is_param(m, ptr)? {
                // Even two stores from the same input are ambiguous.
                if source.is_some() {
                    return Ok(None);
                }
                source = Some(ptr);
            }
        }
    }
    Ok(source)
}

fn resolve_reference(b: &mut IrBuilder<'_>, id: InstId) -> Result<bool, IrError> {
    let m = b.module();
    let operand = m.require(id)?.required_operand(0)?;
    let mut keys = Vec::new();
    let mut types = Vec::new();
    let root = get_root_addr_with_access_chain(m, operand, &mut keys, Some(&mut types))?;
    let replacement = if is_param(m, root)? {
        operand
    } else if let Some(source) = source_pointer(m, root)? {
        b.set_insert_location(InsertLocation::Before(id));
        b.emit_element_address_chain_impl(source, &keys, Some(&types))?
    } else {
        return Ok(false);
    };
    b.replace_uses(id, replacement)?;
    Ok(true)
}

fn resolve(b: &mut IrBuilder<'_>, func: InstId) -> Result<(), IrError> {
    let m = b.module();
    if m.require(func)?.op().main_op() != IrOp::Func {
        return Err(IrError::InvalidInstruction);
    }
    let mut retire = Vec::new();
    let mut block = m.children(func)?.next();
    while let Some(bb) = block {
        let mut current = b.module().children(bb)?.next();
        while let Some(id) = current {
            if b.module().require(id)?.op() == IrOp::ResolveVaryingInputRef
                && resolve_reference(b, id)?
            {
                retire.push(id);
            }
            // Replacing an inner reference may hoist the outer one out of the block.
            current = b.module().require(id)?.next();
        }
        block = b.module().require(bb)?.next();
    }
    b.retire_siblings(&retire)
}

pub fn resolve_varying_input_ref_in_func(
    module: &mut IrModule,
    func: InstId,
) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| resolve(b, func))
}

pub fn resolve_varying_input_ref(module: &mut IrModule) -> Result<(), IrError> {
    // Ordinary entry-point clones may also contain interpolation operations.
    let globals = module.children(module.root())?.collect::<Vec<_>>();
    IrBuilder::new(module).transact(|b| {
        for global in globals {
            if let Some(func) = b
                .module()
                .match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Func)?
            {
                resolve(b, func)?;
            }
        }
        Ok(())
    })
}
