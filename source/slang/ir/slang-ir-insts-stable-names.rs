// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-insts-stable-names.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::ir_insts_info::{IrOp, OPCODE_STABLE_NAMES};

/// The upstream invalid name is an unsigned 32-bit mask widened to UInt.
pub const INVALID_STABLE_NAME: usize = u32::MAX as usize;

const fn max_stable_name() -> usize {
    let mut max = 0;
    let mut opcode = 0;
    while opcode < OPCODE_STABLE_NAMES.len() {
        let name = OPCODE_STABLE_NAMES[opcode];
        if name > max {
            max = name;
        }
        opcode += 1;
    }
    max
}

const STABLE_NAME_COUNT: usize = max_stable_name() + 1;
const STABLE_NAME_TO_OPCODE: [IrOp; STABLE_NAME_COUNT] = {
    let mut map = [IrOp::INVALID; STABLE_NAME_COUNT];
    let mut opcode = 0;
    while opcode < OPCODE_STABLE_NAMES.len() {
        let name = OPCODE_STABLE_NAMES[opcode];
        assert!(map[name].raw() == IrOp::INVALID.raw());
        map[name] = IrOp::from_raw(opcode as i32);
        opcode += 1;
    }
    map
};

pub const fn get_opcode_stable_name(opcode: IrOp) -> usize {
    let index = opcode.raw() as usize;
    if index < OPCODE_STABLE_NAMES.len() {
        OPCODE_STABLE_NAMES[index]
    } else {
        INVALID_STABLE_NAME
    }
}

pub const fn get_stable_name_opcode(stable_name: usize) -> IrOp {
    if stable_name < STABLE_NAME_TO_OPCODE.len() {
        STABLE_NAME_TO_OPCODE[stable_name]
    } else {
        IrOp::INVALID
    }
}

macro_rules! check_stable_names {
    ($( $opcode:ident = $name:literal; )*) => {
        const _: () = {
            $(
                assert!(get_opcode_stable_name(IrOp::$opcode) == $name);
                assert!(get_stable_name_opcode($name).raw() == IrOp::$opcode.raw());
            )*
        };
    };
}

check_stable_names! {
    NodeLaunchDecoration = 867;
    NodeMaxDispatchGridDecoration = 868;
    NodeDispatchGridDecoration = 869;
    MaxRecordsDecoration = 870;
    NodeOutputRecordGetElementPtr = 871;
    GetEnumBarrierMemoryTypeFlags = 872;
    GetEnumBarrierSemanticFlags = 873;
    WorkGraphRecordTypeDecoration = 874;
    NodeIDDecoration = 875;
    NodeIsProgramEntryDecoration = 876;
    NodeArraySizeDecoration = 877;
    AllowSparseNodesDecoration = 878;
    WorkGraphRecordElementTypeDecoration = 879;
    DispatchNodeInputRecordType = 880;
    ThreadNodeInputRecordType = 881;
    GroupNodeInputRecordsType = 882;
    EmptyNodeInputType = 883;
    ThreadNodeOutputRecordsType = 884;
    GroupNodeOutputRecordsType = 885;
    NodeOutputType = 886;
    NodeOutputArrayType = 887;
    EmptyNodeOutputType = 888;
    EmptyNodeOutputArrayType = 889;
}
