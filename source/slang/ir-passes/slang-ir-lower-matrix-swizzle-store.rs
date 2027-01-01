// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-lower-matrix-swizzle-store.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InsertLocation, InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

fn lower(b: &mut IrBuilder<'_>, id: InstId) -> Result<(), IrError> {
    let m = b.module();
    let inst = m.require(id)?;
    let dest = inst.required_operand(0)?;
    let source = inst.required_operand(1)?;
    let mut rows: [Vec<(u64, u64)>; 4] = Default::default();
    let count = (inst.operand_count() - 2) / 2;
    for index in 0..count {
        let row = inst.operand(2 + 2 * index);
        let col = inst.operand(3 + 2 * index);
        let r = m.int_literal_value(row)?.ok_or(IrError::InvalidOperand)? as usize;
        let c = m.int_literal_value(col)?.ok_or(IrError::InvalidOperand)? as u32;
        assert!(r < 4 && rows[r].len() < 4);
        rows[r].push((u64::from(index), u64::from(c)));
    }
    let element = m
        .match_through_attributed_type(m.data_type(source)?, |op| op.main_op() == IrOp::VectorType)?
        .and_then(|ty| ty.operand(0));
    b.set_insert_location(InsertLocation::Before(id));
    for (r, entries) in rows.iter().enumerate() {
        if entries.is_empty() {
            continue;
        }
        let addr = b.emit_element_address_at_index(dest, r as i64)?;
        if let &[(i, col)] = entries.as_slice() {
            let scalar_addr = b.emit_element_address_at_index(addr, col as i64)?;
            let value = if element.is_some() {
                b.emit_element_extract_at_index(source, i as i64)?
            } else {
                source
            };
            b.emit_store(scalar_addr, value)?;
        } else {
            let (source_indices, cols): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
            let value = if let Some(element) = element {
                let vector = b.get_vector_type(element, entries.len() as i64)?;
                b.emit_swizzle_indices(vector, source, &source_indices)?
            } else {
                source
            };
            b.emit_swizzled_store_indices(addr, value, &cols)?;
        }
    }
    b.retire_siblings(&[id])
}

pub fn lower_matrix_swizzle_stores(m: &mut IrModule) -> Result<(), IrError> {
    let mut stores = Vec::new();
    for global in m.children(m.root())? {
        let Some(func) = m.global_function_or_generic_result(global)? else {
            continue;
        };
        for block in m.children(func)? {
            for inst in m.children(block)? {
                if let Some(store) = m.match_id_through_attributed_type(Some(inst), |op| {
                    op.main_op() == IrOp::MatrixSwizzleStore
                })? {
                    stores.push(store);
                }
            }
        }
    }
    if stores.is_empty() {
        return Ok(());
    }
    IrBuilder::new(m).transact(|b| {
        for store in stores {
            lower(b, store)?;
        }
        Ok(())
    })
}
