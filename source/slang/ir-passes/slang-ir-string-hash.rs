// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-string-hash.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    diagnostic_sink::DiagnosticSink,
    include_system::{FAIL, OK, SlangResult},
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    rich_diagnostics::{DiagnosticValue, emit_generated},
    string_slice_pool::StringSlicePool,
};

/// Preserve decoration-first preorder, including instructions inside generics.
pub fn find_get_string_hash_insts(m: &IrModule, out: &mut Vec<InstId>) -> Result<(), IrError> {
    let mut stack = Vec::new();
    if let Some(first) = m.require(m.root())?.first_decoration_or_child() {
        stack.push(first);
    }
    while let Some(id) = stack.pop() {
        if let Some(hash) =
            m.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::GetStringHash)?
        {
            out.push(hash);
        }
        let inst = m.require(id)?;
        if let Some(next) = inst.next() {
            stack.push(next);
        }
        if let Some(child) = inst.first_decoration_or_child() {
            stack.push(child);
        }
    }
    Ok(())
}

pub fn find_global_hashed_string_literals(
    m: &IrModule,
    pool: &mut StringSlicePool,
) -> Result<(), IrError> {
    if let Some(table) = m
        .get_or_create_linking_info()?
        .global_hashed_string_literals()
    {
        for value in m.require(table)?.operands() {
            pool.add(m.matched_string_value(value.ok_or(IrError::InvalidOperand)?)?);
        }
    }
    Ok(())
}

pub fn add_global_hashed_string_literals(
    pool: &StringSlicePool,
    m: &mut IrModule,
) -> Result<(), IrError> {
    if pool.added().len() == 0 {
        return Ok(());
    }
    let root = m.root();
    // Inspect live globals. Linking info is a snapshot taken during linking.
    for child in m.children(root)? {
        assert!(
            m.match_through_attributed_type(Some(child), |op| op.main_op()
                == IrOp::GlobalHashedStringLiterals)?
                .is_none(),
            "a module has only one hashed string table"
        );
    }
    IrBuilder::new(m).transact(|b| {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let args = pool
            .added()
            .map(|s| b.get_string_value(s).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let table = b.emit_inst(IrOp::GlobalHashedStringLiterals, None, &args)?;
        b.add_decoration(table, IrOp::KeepAliveDecoration, &[])?;
        Ok(())
    })
}

pub fn check_get_string_hash_insts(
    m: &IrModule,
    sink: Option<&mut DiagnosticSink>,
) -> Result<SlangResult, IrDiagnosticError> {
    let mut hashes = Vec::new();
    find_get_string_hash_insts(m, &mut hashes)?;
    for id in hashes {
        let inst = m.require(id)?;
        // A typed accessor would assume the literal that this pass has to prove.
        if m.match_through_attributed_type(inst.operand(0), |op| op.main_op() == IrOp::StringLit)?
            .is_none()
        {
            if let Some(sink) = sink {
                emit_generated(
                    sink,
                    b"getStringHashMustBeOnStringLiteral",
                    &[("location", DiagnosticValue::Location(inst.source_loc))],
                )?;
            }
            return Ok(FAIL);
        }
    }
    Ok(OK)
}
