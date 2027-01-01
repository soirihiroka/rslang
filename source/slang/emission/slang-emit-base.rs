// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/emission/slang-emit-base.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
    type_system_shared::BaseType,
};
use std::collections::{HashMap, HashSet};

pub use crate::ir_util::find_var_layout as get_var_layout;

/// Each nested specialization consumes one generic result. A declaration
/// without a return terminator remains the value being specialized.
pub fn get_specialized_value(module: &IrModule, spec: InstId) -> Result<Option<InstId>, IrError> {
    let mut current = Some(spec);
    let mut depth = 0usize;
    let mut pending = HashMap::new();
    loop {
        if let Some(id) = specialization(module, current)? {
            // A generic can return a previous specialization. Revisiting it
            // still makes progress if fewer outer layers remain to resolve.
            if pending
                .insert(id, depth)
                .is_some_and(|previous| depth >= previous)
            {
                return Err(IrError::CyclicDependency);
            }
            depth += 1;
            current = module
                .require(id)?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?;
            continue;
        }
        if depth == 0 {
            return Err(IrError::InvalidInstruction);
        }
        let Some(generic) =
            module.match_id_through_attributed_type(current, |op| op.main_op() == IrOp::Generic)?
        else {
            return Ok(current);
        };
        let Some(ret) = module.generic_return_inst(generic)? else {
            return Ok(current);
        };
        current = ret.operands().next().ok_or(IrError::InvalidOperand)?;
        depth -= 1;
        if depth == 0 {
            return Ok(current);
        }
    }
}

fn specialization(module: &IrModule, inst: Option<InstId>) -> Result<Option<InstId>, IrError> {
    module.match_id_through_attributed_type(inst, |op| op.main_op() == IrOp::Specialize)
}

pub trait SourceEmitterBase {
    fn handle_required_capabilities(
        &mut self,
        module: &IrModule,
        inst: Option<InstId>,
    ) -> Result<(), IrError> {
        let mut decorated = inst;
        let mut seen = HashSet::new();
        while let Some(spec) = specialization(module, decorated)? {
            if !seen.insert(spec) {
                return Err(IrError::CyclicDependency);
            }
            decorated = get_specialized_value(module, spec)?;
        }
        self.handle_required_capabilities_impl(module, decorated)
    }

    /// Targets with extension tracking inspect the resolved declaration here.
    fn handle_required_capabilities_impl(
        &mut self,
        _module: &IrModule,
        _inst: Option<InstId>,
    ) -> Result<(), IrError> {
        Ok(())
    }
}

pub fn extract_base_type(module: &IrModule, mut ty: Option<InstId>) -> Result<BaseType, IrError> {
    let mut visited = HashSet::new();
    while let Some(id) = module.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType) || op.main_op() == IrOp::VectorType
    })? {
        let inst = module.require(id)?;
        if let Some(base) = inst.basic_type() {
            return Ok(base);
        }
        if !visited.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        ty = inst.operands().next().ok_or(IrError::InvalidOperand)?;
    }
    Ok(BaseType::Void)
}
