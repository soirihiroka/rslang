// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-specialize-matrix-layout.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    compiler_options::{CompilerOptionSet, MATRIX_LAYOUT_ROW_MAJOR, MATRIX_LAYOUT_UNKNOWN},
    ir::{InstId, IrBuilder, IrError, IrModule},
    ir_insts_info::IrOp,
};

/// Matrix types can remain inside a generic. Their last operand uses the
/// layout enum's type, which distinguishes its zero from an integer zero.
fn find_matrix_layout_mode_type(m: &IrModule) -> Result<Option<InstId>, IrError> {
    let mut frames = vec![m.children(m.root())?];
    while let Some(children) = frames.last_mut() {
        let Some(child) = children.next() else {
            frames.pop();
            continue;
        };
        if let Some(matrix) =
            m.match_through_attributed_type(Some(child), |op| op.main_op() == IrOp::MatrixType)?
        {
            let layout = m.require(matrix.required_operand(3)?)?;
            if let Some(ty) = layout.full_type() {
                return Ok(Some(ty));
            }
            frames.pop();
        } else {
            frames.push(m.children(child)?);
        }
    }
    Ok(None)
}

pub fn specialize_matrix_layout(
    module: &mut IrModule,
    options: &CompilerOptionSet,
) -> Result<(), IrError> {
    let Some(ty) = find_matrix_layout_mode_type(module)? else {
        return Ok(());
    };
    let layout = match options.matrix_layout_mode() {
        MATRIX_LAYOUT_UNKNOWN => MATRIX_LAYOUT_ROW_MAJOR,
        mode => mode,
    };
    IrBuilder::new(module).transact(|b| {
        let unknown = b.get_int_value(ty, i64::from(MATRIX_LAYOUT_UNKNOWN))?;
        let resolved = b.get_int_value(ty, i64::from(layout))?;
        // Keep user-authored enum constants intact. Replacing a use may merge
        // the matrix or specialization with an existing numbered instruction.
        b.traverse_uses(unknown, |b, edge| {
            if b.module()
                .match_through_attributed_type(Some(edge.user), |op| {
                    matches!(op.main_op(), IrOp::MatrixType | IrOp::Specialize)
                })?
                .is_some()
            {
                b.replace_operand(edge, Some(resolved))?;
            }
            Ok(())
        })
    })
}
