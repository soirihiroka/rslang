// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-strip-debug-info.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{IrError, IrModule},
    ir_insts_info::IrOp,
    ir_strip::strip_subtrees,
};

pub fn strip_debug_info(module: &mut IrModule) -> Result<(), IrError> {
    strip_subtrees(module, false, |op| {
        matches!(
            op,
            IrOp::DebugValue
                | IrOp::DebugDeclare
                | IrOp::DebugVar
                | IrOp::DebugLine
                | IrOp::DebugLocationDecoration
                | IrOp::DebugSource
                | IrOp::DebugInlinedAt
                | IrOp::DebugScope
                | IrOp::DebugNoScope
                | IrOp::DebugLexicalBlock
                | IrOp::DebugFuncDecoration
                | IrOp::DebugInlinedVariable
                | IrOp::DebugFunction
                | IrOp::DebugBuildIdentifier
                | IrOp::DebugCompilationUnit
        )
    })
}
