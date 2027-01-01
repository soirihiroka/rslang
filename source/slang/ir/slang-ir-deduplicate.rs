// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-deduplicate.cpp at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::{HashMap, HashSet};

use crate::{
    ir::{InsertLocation, InstId, InstPayload, IrError, IrInst, IrModule},
    ir_insts_info::{IrOp, get_ir_op_info},
};

#[derive(Debug, Eq, Hash, PartialEq)]
pub(crate) struct InstKey {
    op: IrOp,
    ty: Option<InstId>,
    operands: Vec<Option<InstId>>,
}

impl From<&IrInst> for InstKey {
    fn from(inst: &IrInst) -> Self {
        Self {
            op: inst.op(),
            ty: inst.full_type(),
            operands: inst.operands().collect(),
        }
    }
}

#[derive(Debug, Eq, Hash, PartialEq)]
struct ConstantKey {
    op: IrOp,
    ty: Option<InstId>,
    value: InstPayload,
}

impl ConstantKey {
    fn of(inst: &IrInst) -> Option<Self> {
        inst.op()
            .is_in(IrOp::FirstConstant, IrOp::LastConstant)
            .then(|| Self {
                op: inst.op(),
                ty: inst.full_type(),
                value: inst.payload().clone(),
            })
    }
}

#[derive(Debug, Default)]
pub struct IrDeduplicationContext {
    global_numbering: HashMap<InstKey, InstId>,
    constants: HashMap<ConstantKey, InstId>,
    replacements: HashMap<InstId, InstId>,
}

impl IrDeduplicationContext {
    pub fn clear_numbering(&mut self) {
        self.global_numbering.clear();
        self.constants.clear();
    }

    pub fn remove_replacement(&mut self, id: InstId) {
        self.replacements.remove(&id);
    }

    pub fn replacement(&self, id: InstId) -> Option<InstId> {
        self.replacements.get(&id).copied()
    }

    pub fn record_replacement(&mut self, original: InstId, replacement: InstId) {
        self.replacements.insert(original, replacement);
    }
}

impl IrModule {
    pub fn canonical_value(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        let inst = self.require(id)?;
        if let Some(key) = ConstantKey::of(inst) {
            Ok(self.deduplication.constants.get(&key).copied())
        } else {
            Ok(self
                .deduplication
                .global_numbering
                .get(&InstKey::from(inst))
                .copied())
        }
    }

    pub fn add_constant_entry(&mut self, id: InstId) -> Result<(), IrError> {
        let key = ConstantKey::of(self.require(id)?).ok_or(IrError::InvalidPayload)?;
        match self.deduplication.constants.entry(key) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(id);
            }
            std::collections::hash_map::Entry::Occupied(_) => return Err(IrError::DuplicateValue),
        }
        Ok(())
    }

    pub fn add_global_numbering_entry(&mut self, id: InstId) -> Result<(), IrError> {
        let inst = self.require(id)?;
        if inst.op().is_in(IrOp::FirstConstant, IrOp::LastConstant)
            || (!get_ir_op_info(inst.op()).is_hoistable() && !self.has_spec_const_rate(id)?)
        {
            return Err(IrError::InvalidPayload);
        }
        let key = InstKey::from(inst);
        if self.deduplication.global_numbering.contains_key(&key) {
            return Err(IrError::DuplicateValue);
        }
        self.try_hoist_inst(id)?;
        self.deduplication.global_numbering.insert(key, id);
        self.deduplication.remove_replacement(id);
        Ok(())
    }

    pub(crate) fn restore_numbering_entry(&mut self, id: InstId) {
        let inst = self.require(id).expect("previously numbered instruction");
        if let Some(key) = ConstantKey::of(inst) {
            self.deduplication.constants.insert(key, id);
        } else {
            let key = InstKey::from(inst);
            self.deduplication.global_numbering.insert(key, id);
        }
    }

    pub(crate) fn numbered_shape(
        &self,
        op: IrOp,
        ty: Option<InstId>,
        operands: Vec<Option<InstId>>,
    ) -> Option<InstId> {
        self.deduplication
            .global_numbering
            .get(&InstKey { op, ty, operands })
            .copied()
    }

    pub(crate) fn numbered_constant(
        &self,
        op: IrOp,
        ty: Option<InstId>,
        value: &InstPayload,
    ) -> Option<InstId> {
        self.deduplication
            .constants
            .get(&ConstantKey {
                op,
                ty,
                value: value.clone(),
            })
            .copied()
    }

    pub(crate) fn remove_global_numbering_entry(&mut self, id: InstId) -> Result<(), IrError> {
        let key = InstKey::from(self.require(id)?);
        if self.deduplication.global_numbering.get(&key) == Some(&id) {
            self.deduplication.global_numbering.remove(&key);
        }
        Ok(())
    }

    pub(crate) fn remove_hoistable_from_global_numbering(
        &mut self,
        id: InstId,
    ) -> Result<(), IrError> {
        if self.require(id)?.first_use().is_none() {
            return self.remove_global_numbering_entry(id);
        }
        let mut discovered = HashSet::from([id]);
        let mut pending = vec![id];
        let mut next = 0;
        while let Some(&id) = pending.get(next) {
            next += 1;
            if get_ir_op_info(self.require(id)?.op()).is_hoistable() {
                self.remove_global_numbering_entry(id)?;
                for edge in self.uses(id)? {
                    if discovered.insert(edge.user) {
                        pending.push(edge.user);
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn remove_from_constant_map(&mut self, id: InstId) -> Result<(), IrError> {
        if let Some(key) = ConstantKey::of(self.require(id)?)
            && self.deduplication.constants.get(&key) == Some(&id)
        {
            self.deduplication.constants.remove(&key);
        }
        Ok(())
    }

    pub fn try_hoist_inst(&mut self, id: InstId) -> Result<(), IrError> {
        let mut undo = Vec::new();
        let result = self.hoist_dependents(id, &mut undo);
        if result.is_err() {
            self.restore_placements(undo);
        }
        result
    }

    pub(crate) fn hoist_dependents(
        &mut self,
        id: InstId,
        undo: &mut Vec<(InstId, InsertLocation)>,
    ) -> Result<(), IrError> {
        let mut pending = vec![id];
        let mut next = 0;
        while let Some(&item) = pending.get(next) {
            next += 1;
            let instruction = self.require(item)?;
            let parent = instruction.parent();
            if instruction.operand_count() == 0 {
                continue;
            }
            if let Some(ty) = instruction.full_type()
                && self.require(ty)?.parent() == parent
            {
                continue;
            }
            let mut has_local_operand = false;
            for operand in instruction.operands() {
                let operand = operand.ok_or(IrError::InvalidOperand)?;
                if self.require(operand)?.parent() == parent {
                    has_local_operand = true;
                    break;
                }
            }
            if !has_local_operand {
                let previous = instruction.insertion_location();
                self.place_hoistable(item)?;
                undo.push((item, previous));
                for edge in self.uses(item)? {
                    if get_ir_op_info(self.require(edge.user)?.op()).is_hoistable() {
                        pending.push(edge.user);
                    }
                }
            }
        }
        Ok(())
    }
}
