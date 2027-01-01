// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-util-hlsl.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashSet;

use crate::{
    ir::{InstId, IrError, IrModule},
    ir_insts_info::IrOp,
    type_system_shared::{BarrierMemoryTypeFlag, BarrierSemanticFlag},
};

pub fn is_barrier_flag_getter_op(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::GetEnumBarrierMemoryTypeFlags | IrOp::GetEnumBarrierSemanticFlags
    )
}

pub fn get_barrier_flag_value_inst(m: &IrModule, mut id: InstId) -> Result<InstId, IrError> {
    let mut seen = HashSet::new();
    while matches!(
        m.require(id)?.op(),
        IrOp::InOutImplicitCast | IrOp::OutImplicitCast
    ) {
        if !seen.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        id = m.require(id)?.required_operand(0)?;
    }
    Ok(id)
}

pub const fn get_known_barrier_memory_type_flags() -> u32 {
    use BarrierMemoryTypeFlag as Flags;
    Flags::UavMemory as u32
        | Flags::GroupSharedMemory as u32
        | Flags::NodeInputMemory as u32
        | Flags::NodeOutputMemory as u32
}

pub const fn get_known_barrier_semantic_flags() -> u32 {
    use BarrierSemanticFlag as Flags;
    Flags::GroupSync as u32 | Flags::GroupScope as u32 | Flags::DeviceScope as u32
}

pub const fn is_valid_barrier_memory_type_flags(value: u32) -> bool {
    value == BarrierMemoryTypeFlag::AllMemory as u32
        || (value != 0 && value & !get_known_barrier_memory_type_flags() == 0)
}

pub const fn is_valid_barrier_semantic_flags(value: u32) -> bool {
    value == BarrierSemanticFlag::Reorder as u32
        || (value != 0 && value & !get_known_barrier_semantic_flags() == 0)
}

pub fn is_barrier_flag_value_cast(
    m: &IrModule,
    cast: InstId,
    from: Option<InstId>,
    to: Option<InstId>,
) -> Result<bool, IrError> {
    for ty in [from, to] {
        if m.match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .is_some()
        {
            return Ok(false);
        }
    }
    let mut used = false;
    for edge in m.uses(cast)? {
        if !is_barrier_flag_getter_op(m.require(edge.user)?.op()) {
            return Ok(false);
        }
        used = true;
    }
    Ok(used)
}
