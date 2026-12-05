// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/serialization/slang-serialize-ir-types.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{riff::FourCC, serialize_types::SerialListUtil};

pub struct IrSerialBinary;

impl IrSerialBinary {
    pub const INST: FourCC = FourCC::from_bytes(*b"SLin");
    pub const CHILD_RUN: FourCC = FourCC::from_bytes(*b"SLcr");
    pub const EXTERNAL_OPERANDS: FourCC = FourCC::from_bytes(*b"SLeo");
    pub const RAW_SOURCE_LOCS: FourCC = FourCC::from_bytes(*b"Srs4");
    pub const DEBUG_SOURCE_LOC_RUN: FourCC = FourCC::from_bytes(*b"Sdsr");
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct InstIndex(pub u32);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct ArrayIndex(pub u32);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct RawSourceLoc(pub u32);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct InstRun {
    pub parent_index: InstIndex,
    pub start_inst_index: InstIndex,
    pub num_children: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct SourceLocRun {
    pub source_loc: u32,
    pub start_inst_index: InstIndex,
    pub num_insts: u32,
}

impl SourceLocRun {
    /// Slang orders runs by their serialized source location.
    pub fn compare_location(&self, other: &Self) -> std::cmp::Ordering {
        self.source_loc.cmp(&other.source_loc)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(C)]
pub struct PayloadInfo {
    pub num_operands: u8,
    pub num_strings: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub struct PayloadType(pub u8);

impl PayloadType {
    pub const EMPTY: Self = Self(0);
    pub const OPERAND_1: Self = Self(1);
    pub const OPERAND_2: Self = Self(2);
    pub const OPERAND_AND_UINT32: Self = Self(3);
    pub const OPERAND_EXTERNAL: Self = Self(4);
    pub const STRING_1: Self = Self(5);
    pub const STRING_2: Self = Self(6);
    pub const UINT32: Self = Self(7);
    pub const FLOAT64: Self = Self(8);
    pub const INT64: Self = Self(9);
    pub const COUNT: usize = 10;

    pub const fn info(self) -> Option<PayloadInfo> {
        if (self.0 as usize) < IrSerialData::PAYLOAD_INFOS.len() {
            Some(IrSerialData::PAYLOAD_INFOS[self.0 as usize])
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
union Payload {
    bits: u64,
    words: [InstIndex; IrSerialInst::MAX_OPERANDS],
}

/// Fixed-width serialized form for an instruction and its inline payload.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct IrSerialInst {
    pub opcode: u16,
    pub payload_type: PayloadType,
    pub padding: u8,
    pub result_type_index: InstIndex,
    payload: Payload,
}

impl IrSerialInst {
    pub const MAX_OPERANDS: usize = 2;
    pub const PAYLOAD_OFFSET: usize = std::mem::offset_of!(Self, payload);

    pub const fn with_payload_bits(
        opcode: u16,
        payload_type: PayloadType,
        result_type_index: InstIndex,
        bits: u64,
    ) -> Self {
        Self {
            opcode,
            payload_type,
            padding: 0,
            result_type_index,
            payload: Payload { bits },
        }
    }

    pub const fn with_payload_words(
        opcode: u16,
        payload_type: PayloadType,
        result_type_index: InstIndex,
        words: [InstIndex; 2],
    ) -> Self {
        Self {
            opcode,
            payload_type,
            padding: 0,
            result_type_index,
            payload: Payload { words },
        }
    }

    pub const fn payload_bits(self) -> u64 {
        // Both payload views occupy all eight initialized bytes and accept every bit pattern.
        unsafe { self.payload.bits }
    }

    pub const fn payload_words(&self) -> &[InstIndex; Self::MAX_OPERANDS] {
        // InstIndex is a transparent u32 and the union gives the words their required alignment.
        unsafe { &self.payload.words }
    }

    pub const fn num_operands(&self) -> Option<usize> {
        if self.payload_type.0 == PayloadType::OPERAND_EXTERNAL.0 {
            return Some(self.payload_words()[1].0 as usize);
        }
        match self.payload_type.info() {
            Some(layout) => Some(layout.num_operands as usize),
            None => None,
        }
    }
}

impl Default for IrSerialInst {
    fn default() -> Self {
        Self::with_payload_bits(0, PayloadType::EMPTY, InstIndex(0), 0)
    }
}

impl PartialEq for IrSerialInst {
    fn eq(&self, other: &Self) -> bool {
        if self.opcode != other.opcode
            || self.payload_type != other.payload_type
            || self.result_type_index != other.result_type_index
        {
            return false;
        }
        match self.payload_type {
            PayloadType::EMPTY => true,
            PayloadType::OPERAND_1 | PayloadType::STRING_1 | PayloadType::UINT32 => {
                self.payload_words()[0] == other.payload_words()[0]
            }
            PayloadType::OPERAND_AND_UINT32
            | PayloadType::OPERAND_EXTERNAL
            | PayloadType::OPERAND_2
            | PayloadType::STRING_2 => self.payload_words() == other.payload_words(),
            PayloadType::FLOAT64 | PayloadType::INT64 => {
                self.payload_bits() == other.payload_bits()
            }
            _ => false,
        }
    }
}

#[derive(Clone)]
pub struct IrSerialData {
    pub insts: Vec<IrSerialInst>,
    pub raw_source_locs: Vec<RawSourceLoc>,
    pub child_runs: Vec<InstRun>,
    pub external_operands: Vec<InstIndex>,
    pub string_table: Vec<u8>,
    pub debug_source_loc_runs: Vec<SourceLocRun>,
}

impl IrSerialData {
    pub const PAYLOAD_INFOS: [PayloadInfo; PayloadType::COUNT] = [
        PayloadInfo {
            num_operands: 0,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 1,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 2,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 1,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 1,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 2,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 0,
        },
        PayloadInfo {
            num_operands: 0,
            num_strings: 0,
        },
    ];

    pub fn clear(&mut self) {
        self.insts.resize(1, IrSerialInst::default());
        self.insts[0] = IrSerialInst::default();
        self.raw_source_locs.clear();
        self.child_runs.clear();
        self.external_operands.clear();
        self.string_table.clear();
        self.debug_source_loc_runs.clear();
    }

    pub fn operands<'a>(&'a self, inst: &'a IrSerialInst) -> Option<&'a [InstIndex]> {
        let count = inst.num_operands()?;
        if inst.payload_type == PayloadType::OPERAND_EXTERNAL {
            let offset = inst.payload_words()[0].0 as usize;
            self.external_operands
                .get(offset..offset.checked_add(count)?)
        } else {
            inst.payload_words().get(..count)
        }
    }

    pub fn calc_size_in_bytes(&self) -> usize {
        SerialListUtil::calc_array_size(&self.insts)
            + SerialListUtil::calc_array_size(&self.child_runs)
            + SerialListUtil::calc_array_size(&self.external_operands)
            + SerialListUtil::calc_array_size(&self.string_table)
            + SerialListUtil::calc_array_size(&self.raw_source_locs)
            + SerialListUtil::calc_array_size(&self.debug_source_loc_runs)
    }
}

impl Default for IrSerialData {
    fn default() -> Self {
        Self {
            insts: vec![IrSerialInst::default()],
            raw_source_locs: Vec::new(),
            child_runs: Vec::new(),
            external_operands: Vec::new(),
            string_table: Vec::new(),
            debug_source_loc_runs: Vec::new(),
        }
    }
}

impl PartialEq for IrSerialData {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || (SerialListUtil::is_equal(&self.insts, &other.insts)
                && SerialListUtil::is_equal(&self.child_runs, &other.child_runs)
                && SerialListUtil::is_equal(&self.external_operands, &other.external_operands)
                && SerialListUtil::is_equal(&self.raw_source_locs, &other.raw_source_locs)
                && SerialListUtil::is_equal(&self.string_table, &other.string_table)
                && SerialListUtil::is_equal(
                    &self.debug_source_loc_runs,
                    &other.debug_source_loc_runs,
                ))
    }
}
