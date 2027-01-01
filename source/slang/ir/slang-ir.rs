// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir.{h,cpp} and slang-ir-insts.h
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, Write},
    num::NonZeroU32,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU32, Ordering},
    },
};

use indexmap::IndexMap;

use crate::{
    capability::{CapabilityName, CapabilitySet, CapabilitySetVal},
    diagnostic_sink::{AbortCompilation, DiagnosticSink, append_general_float},
    ir_deduplicate::IrDeduplicationContext,
    ir_dominators::{DominatorTree, compute_dominator_tree},
    ir_insts_info::{IrOp, get_ir_op_info},
    ir_util::{
        CalleeSideEffectCache, can_relax_inst_order_rule, get_type_name_hint, get_type_style,
        is_pure_functional_call, is_side_effect_free_functional_call,
    },
    name::Name,
    profile::{Profile, Stage},
    rich_diagnostics::{DiagnosticSubject, DiagnosticValue, emit_generated},
    source_loc::{PathInfo, SourceLoc, SourceLocType, SourceManager, c_string_prefix},
    source_map::SourceMap,
    string_escape_util::{EscapeStyle, append_quoted},
    type_system_shared::{AccessQualifier, AddressSpace, AnnotationKind, BaseType},
    type_text_util::compile_target,
};

#[cfg(test)]
#[path = "../../../tests/parity/ir/ir-graph-tests.rs"]
mod tests;

pub(crate) fn is_ir_type_op(op: IrOp) -> bool {
    op.is_in(IrOp::FirstType, IrOp::LastType) || op.main_op() == IrOp::Specialize
}

pub struct IrDiagnosticSubject {
    location: SourceLoc,
    text: Vec<u8>,
}

impl DiagnosticSubject for IrDiagnosticSubject {
    fn diagnostic_location(&self) -> SourceLoc {
        self.location
    }

    fn append_diagnostic_text(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.text);
    }
}

#[derive(Debug)]
pub enum IrDiagnosticError {
    Ir(IrError),
    Emission(AbortCompilation),
}

impl From<IrError> for IrDiagnosticError {
    fn from(error: IrError) -> Self {
        Self::Ir(error)
    }
}

impl From<AbortCompilation> for IrDiagnosticError {
    fn from(error: AbortCompilation) -> Self {
        Self::Emission(error)
    }
}

impl IrModule {
    pub fn get_diagnostic_pos(&self, mut inst: Option<InstId>) -> Result<SourceLoc, IrError> {
        while let Some(id) = inst {
            let value = self.require(id)?;
            if value.source_loc.is_valid() {
                return Ok(value.source_loc);
            }
            inst = value.parent();
        }
        Ok(SourceLoc::default())
    }

    pub fn append_diagnostic_arg(
        &self,
        id: Option<InstId>,
        output: &mut Vec<u8>,
    ) -> Result<(), IrError> {
        let Some(inst) = id else {
            return Ok(());
        };
        if self
            .match_through_attributed_type(id, is_ir_type_op)?
            .is_some()
        {
            return get_type_name_hint(self, id, output);
        }
        if let Some(name) = self.name_hint(inst)? {
            output.extend_from_slice(name);
            return Ok(());
        }
        for decoration in self.decorations(inst)? {
            if let Some(linkage) = self.match_through_attributed_type(Some(decoration), |op| {
                op.is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
            })? {
                output.extend_from_slice(self.string_value(linkage.required_operand(0)?)?);
                return Ok(());
            }
        }
        if self
            .match_through_attributed_type(id, |op| op.main_op() == IrOp::Param)?
            .is_some()
        {
            output.extend_from_slice(b"unnamed parameter");
        }
        Ok(())
    }

    pub fn diagnostic_subject(
        &self,
        id: impl Into<Option<InstId>>,
    ) -> Result<IrDiagnosticSubject, IrError> {
        let id = id.into();
        let location = self.get_diagnostic_pos(id)?;
        let text = crate::rich_diagnostics::ir_inst_to_printable_string(self, id)?;
        Ok(IrDiagnosticSubject { location, text })
    }

    pub fn diagnose_call_stack(
        &self,
        mut inst: InstId,
        sink: &mut DiagnosticSink,
    ) -> Result<(), IrDiagnosticError> {
        for _ in 0..5 {
            let Some(func) = self.parent_func(inst)? else {
                return Ok(());
            };
            let mut caller = None;
            for edge in self.uses(func)? {
                if let Some(call) = self
                    .match_id_through_attributed_type(Some(edge.user), |op| {
                        op.main_op() == IrOp::Call
                    })?
                {
                    caller = Some(call);
                    break;
                }
            }
            let Some(call) = caller else {
                return Ok(());
            };
            let subject = self.diagnostic_subject(func)?;
            let location = self.require(call)?.source_loc;
            emit_generated(
                sink,
                b"seeCallOfFuncIr",
                &[
                    ("inst", DiagnosticValue::IrInst(&subject)),
                    ("location", DiagnosticValue::Location(location)),
                ],
            )?;
            inst = call;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct InstId {
    module: u32,
    slot: NonZeroU32,
}

impl InstId {
    fn index(self) -> usize {
        (self.slot.get() - 1) as usize
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum UseSlot {
    FullType,
    Operand(u32),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct UseId {
    pub user: InstId,
    pub slot: UseSlot,
}

#[derive(Clone, Copy, Debug, Default)]
struct IrUse {
    initialized: bool,
    value: Option<InstId>,
    prev: Option<UseId>,
    next: Option<UseId>,
}

#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum InstPayload {
    #[default]
    None,
    Integer(u64),
    Float(u64),
    Pointer(usize),
    Bytes(Vec<u8>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FloatKind {
    Finite,
    PositiveInfinity,
    NegativeInfinity,
    Nan,
}

impl IrInst {
    pub fn float_kind(&self) -> Result<FloatKind, IrError> {
        let InstPayload::Float(bits) = self.payload else {
            return Err(IrError::InvalidPayload);
        };
        let value = f64::from_bits(bits);
        Ok(if value.is_finite() {
            FloatKind::Finite
        } else if value.is_nan() {
            FloatKind::Nan
        } else if value.is_sign_negative() {
            FloatKind::NegativeInfinity
        } else {
            FloatKind::PositiveInfinity
        })
    }
    pub fn is_finite(&self) -> Result<bool, IrError> {
        Ok(self.float_kind()? == FloatKind::Finite)
    }
    pub fn is_value_equal(&self, rhs: &Self) -> bool {
        self.op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
            && self.op == rhs.op
            && self.payload == rhs.payload
    }
    pub fn constant_equal(&self, rhs: &Self) -> bool {
        self.full_type() == rhs.full_type() && self.is_value_equal(rhs)
    }
}

#[derive(Debug)]
pub struct IrInst {
    op: IrOp,
    #[cfg(feature = "ir-break-alloc")]
    debug_uid: u32,
    pub source_loc: SourceLoc,
    pub scratch_data: u64,
    payload: InstPayload,
    type_use: IrUse,
    operands: Vec<IrUse>,
    first_use: Option<UseId>,
    parent: Option<InstId>,
    prev: Option<InstId>,
    next: Option<InstId>,
    first_child: Option<InstId>,
    last_child: Option<InstId>,
}

impl IrInst {
    pub fn basic_type(&self) -> Option<BaseType> {
        let offset = self.op.main_op().raw() - IrOp::FirstBasicType.raw();
        BaseType::PRIMITIVES.get(offset as usize).copied()
    }

    pub fn op(&self) -> IrOp {
        self.op
    }
    pub fn parent(&self) -> Option<InstId> {
        self.parent
    }
    pub fn prev(&self) -> Option<InstId> {
        self.prev
    }
    pub fn next(&self) -> Option<InstId> {
        self.next
    }
    pub fn first_decoration_or_child(&self) -> Option<InstId> {
        self.first_child
    }
    pub fn last_decoration_or_child(&self) -> Option<InstId> {
        self.last_child
    }
    pub fn full_type(&self) -> Option<InstId> {
        self.type_use.value
    }
    pub fn first_use(&self) -> Option<UseId> {
        self.first_use
    }
    pub fn payload(&self) -> &InstPayload {
        &self.payload
    }
    pub fn operand_count(&self) -> u32 {
        self.operands.len() as u32
    }

    pub fn operand(&self, index: u32) -> Option<InstId> {
        self.operands[index as usize].value
    }

    pub(crate) fn operand_is_initialized(&self, index: usize) -> bool {
        self.operands[index].initialized
    }

    pub fn operands(
        &self,
    ) -> impl ExactSizeIterator<Item = Option<InstId>> + DoubleEndedIterator + Clone + '_ {
        self.operands.iter().map(|entry| entry.value)
    }

    pub fn is_decoration(&self) -> bool {
        self.op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
    }

    pub(crate) fn insertion_location(&self) -> InsertLocation {
        match (self.parent, self.next) {
            (Some(_), Some(next)) => InsertLocation::Before(next),
            (Some(parent), None) => InsertLocation::AtEnd(parent),
            (None, _) => InsertLocation::Detached,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InsertLocation {
    Detached,
    Before(InstId),
    After(InstId),
    AtStart(InstId),
    AtEnd(InstId),
}

impl InsertLocation {
    fn parent(self, module: &IrModule) -> Result<Option<InstId>, IrError> {
        Ok(match self {
            Self::Detached => None,
            Self::Before(id) | Self::After(id) => module.require(id)?.parent,
            Self::AtStart(id) | Self::AtEnd(id) => {
                module.require(id)?;
                Some(id)
            }
        })
    }
}

#[derive(Clone, Copy)]
struct IrBuildContext {
    insert: InsertLocation,
    source_loc: SourceLoc,
}

impl Default for IrBuildContext {
    fn default() -> Self {
        Self {
            insert: InsertLocation::Detached,
            source_loc: SourceLoc::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IrError {
    InvalidInstruction,
    InvalidOperand,
    InvalidPayload,
    HoistableOperand,
    InvalidModuleRoot,
    DetachedNeighbor,
    CyclicContainment,
    CyclicDependency,
    LiveUse,
    DuplicateValue,
    RegisteredValue,
    InvalidHoistScope,
    InvalidSet,
    InvalidControlFlow,
    UnhandledTerminator,
    LinkingInfoUnavailable,
    Capacity,
}

// Both legalization and builtin storage conversion append mappings to
// ordered type caches. Rewind them with the IR that owns the cached IDs.
trait TypeCache: Send + Sync {
    fn rewind(&self, len: usize);
}

impl<T: Send> TypeCache for Mutex<IndexMap<InstId, T>> {
    fn rewind(&self, len: usize) {
        self.lock().unwrap().truncate(len);
    }
}

enum GraphUndo {
    Use(UseId, IrUse),
    SourceLocation(InstId, SourceLoc),
    ScratchData(InstId, u64),
    PoppedOperand(InstId),
    InvalidatedAnalysis(HashMap<InstId, Option<Arc<DominatorTree>>>),
    CloneMapping(
        Weak<Mutex<IndexMap<InstId, Option<InstId>>>>,
        InstId,
        Option<Option<InstId>>,
    ),
    LegalTypeCache(Weak<dyn TypeCache>, usize),
    LocalNumbering(Weak<Mutex<HashMap<u64, Vec<InstId>>>>, u64),
    Placement(InstId, InsertLocation),
    Replacement(InstId, Option<InstId>),
    RemovedNumbering(InstId),
    AddedNumbering(InstId),
    Allocated(InstId),
    Retired(InstId, Box<IrInst>),
    AssignedUniqueId(InstId),
    AddedDominatorTree(InstId),
    RemovedDominatorTree(InstId, Option<Arc<DominatorTree>>),
}

#[derive(Debug)]
pub struct IrModule {
    id: u32,
    instructions: Vec<Option<IrInst>>,
    root: Option<InstId>,
    name: Option<Name>,
    version: u64,
    mangled_names: HashMap<Vec<u8>, Vec<InstId>>,
    linking_info: Mutex<Option<Arc<ModuleLinkingInfo>>>,
    annotation_lookup: HashMap<(InstId, i32), Option<InstId>>,
    obfuscated_source_map: Option<Arc<SourceMap>>,
    translation_dictionary: Option<InstId>,
    unique_ids: HashMap<InstId, u32>,
    dominator_trees: HashMap<InstId, Option<Arc<DominatorTree>>>,
    pub(crate) deduplication: IrDeduplicationContext,
}

impl IrModule {
    pub const MIN_SUPPORTED_VERSION: u64 = 45;
    pub const MAX_SUPPORTED_VERSION: u64 = 45;

    pub fn new() -> Self {
        let mut module = Self::empty();
        let root = module
            .allocate_inst(IrOp::ModuleInst, 0)
            .expect("module root allocation");
        module.root = Some(root);
        module
    }

    pub(crate) fn empty() -> Self {
        static NEXT_MODULE_ID: AtomicU32 = AtomicU32::new(1);
        let id = NEXT_MODULE_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .expect("module handles exhausted");
        Self {
            id,
            instructions: Vec::new(),
            root: None,
            name: None,
            version: Self::MAX_SUPPORTED_VERSION,
            mangled_names: HashMap::new(),
            linking_info: Mutex::new(None),
            annotation_lookup: HashMap::new(),
            obfuscated_source_map: None,
            translation_dictionary: None,
            unique_ids: HashMap::new(),
            dominator_trees: HashMap::new(),
            deduplication: IrDeduplicationContext::default(),
        }
    }

    pub fn supports_version(version: u64) -> bool {
        (Self::MIN_SUPPORTED_VERSION..=Self::MAX_SUPPORTED_VERSION).contains(&version)
    }

    pub fn root(&self) -> InstId {
        self.root.expect("module root initialized")
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn name(&self) -> Option<&Name> {
        self.name.as_ref()
    }
    pub fn obfuscated_source_map(&self) -> Option<&Arc<SourceMap>> {
        self.obfuscated_source_map.as_ref()
    }
    pub fn set_obfuscated_source_map(&mut self, map: Option<Arc<SourceMap>>) {
        self.obfuscated_source_map = map;
    }
    pub fn set_name(&mut self, name: Option<Name>) {
        self.name = name;
    }

    pub fn find_dominator_tree(&self, code: InstId) -> Option<Arc<DominatorTree>> {
        self.dominator_trees.get(&code)?.clone()
    }

    pub fn find_or_create_dominator_tree(
        &mut self,
        code: InstId,
    ) -> Result<Option<Arc<DominatorTree>>, IrError> {
        if let Some(tree) = self.dominator_trees.get(&code) {
            return Ok(tree.clone());
        }
        let tree = compute_dominator_tree(self, code)?.map(Arc::new);
        self.dominator_trees.insert(code, tree.clone());
        Ok(tree)
    }

    pub fn invalidate_analysis_for_inst(&mut self, code: InstId) {
        self.dominator_trees.remove(&code);
    }

    pub fn invalidate_all_analysis(&mut self) {
        self.dominator_trees.clear();
    }

    pub(crate) fn set_loaded_root(&mut self, root: InstId, version: u64) -> Result<(), IrError> {
        let instruction = self.require(root)?;
        if instruction.op != IrOp::ModuleInst || instruction.parent.is_some() || self.root.is_some()
        {
            return Err(IrError::InvalidModuleRoot);
        }
        self.root = Some(root);
        self.version = version;
        Ok(())
    }

    pub(crate) fn allocate_inst(&mut self, op: IrOp, count: u32) -> Result<InstId, IrError> {
        let slot = u32::try_from(self.instructions.len())
            .ok()
            .and_then(|index| index.checked_add(1))
            .and_then(NonZeroU32::new)
            .ok_or(IrError::Capacity)?;
        self.instructions
            .try_reserve(1)
            .map_err(|_| IrError::Capacity)?;
        let mut operands = Vec::new();
        operands
            .try_reserve_exact(count as usize)
            .map_err(|_| IrError::Capacity)?;
        operands.resize(count as usize, IrUse::default());
        self.instructions.push(Some(IrInst {
            op,
            #[cfg(feature = "ir-break-alloc")]
            debug_uid: 0,
            source_loc: SourceLoc::default(),
            scratch_data: 0,
            payload: InstPayload::None,
            type_use: IrUse::default(),
            operands,
            first_use: None,
            parent: None,
            prev: None,
            next: None,
            first_child: None,
            last_child: None,
        }));
        Ok(InstId {
            module: self.id,
            slot,
        })
    }

    pub fn inst(&self, id: InstId) -> Option<&IrInst> {
        if id.module != self.id {
            return None;
        }
        self.instructions.get(id.index())?.as_ref()
    }

    pub fn set_source_loc(&mut self, id: InstId, loc: SourceLoc) -> Result<(), IrError> {
        self.require(id)?;
        self.inst_mut(id).source_loc = loc;
        Ok(())
    }

    pub fn set_payload(&mut self, id: InstId, payload: InstPayload) -> Result<(), IrError> {
        let inst = self.require(id)?;
        let op = inst.op;
        match (op, &payload) {
            (IrOp::BoolLit | IrOp::IntLit, InstPayload::Integer(_))
            | (IrOp::FloatLit, InstPayload::Float(_))
            | (IrOp::PtrLit, InstPayload::Pointer(_))
            | (IrOp::StringLit | IrOp::BlobLit, InstPayload::Bytes(_)) => {}
            (_, InstPayload::None)
                if !op.is_in(IrOp::FirstConstant, IrOp::LastConstant) || op == IrOp::VoidLit => {}
            _ => return Err(IrError::InvalidPayload),
        }
        if inst.payload != payload {
            self.require_mutable_shape(id)?;
        }
        self.inst_mut(id).payload = payload;
        Ok(())
    }

    pub(crate) fn require(&self, id: InstId) -> Result<&IrInst, IrError> {
        self.inst(id).ok_or(IrError::InvalidInstruction)
    }

    fn require_mutable_shape(&self, id: InstId) -> Result<(), IrError> {
        if self.canonical_value(id)? == Some(id) {
            return Err(IrError::RegisteredValue);
        }
        Ok(())
    }

    fn inst_mut(&mut self, id: InstId) -> &mut IrInst {
        debug_assert_eq!(id.module, self.id);
        self.instructions[id.index()].as_mut().unwrap()
    }

    fn use_at(&self, edge: UseId) -> Result<IrUse, IrError> {
        let inst = self.require(edge.user)?;
        match edge.slot {
            UseSlot::FullType => Ok(inst.type_use),
            UseSlot::Operand(index) => inst
                .operands
                .get(index as usize)
                .copied()
                .ok_or(IrError::InvalidOperand),
        }
    }

    fn use_mut(&mut self, edge: UseId) -> &mut IrUse {
        let inst = self.inst_mut(edge.user);
        match edge.slot {
            UseSlot::FullType => &mut inst.type_use,
            UseSlot::Operand(index) => &mut inst.operands[index as usize],
        }
    }

    pub fn used_value(&self, edge: UseId) -> Result<Option<InstId>, IrError> {
        self.use_at(edge).map(|reference| reference.value)
    }

    /// Initializes or retargets a use and puts it at the front of the target's use list.
    pub(crate) fn init_use(&mut self, edge: UseId, value: Option<InstId>) -> Result<(), IrError> {
        if let Some(value) = value {
            self.require(value)?;
        }
        self.clear_use(edge)?;
        self.link_use_after(edge, value, None);
        #[cfg(all(feature = "ir-validation", debug_assertions))]
        self.debug_validate_use(edge);
        Ok(())
    }

    #[cfg(all(feature = "ir-validation", debug_assertions))]
    fn debug_validate_use(&self, edge: UseId) {
        let entry = self.use_at(edge).unwrap();
        let Some(value) = entry.value else {
            assert!(entry.prev.is_none() && entry.next.is_none());
            return;
        };
        let mut prev = None;
        for current in self.uses(value).unwrap() {
            let link = self.use_at(current).unwrap();
            assert_eq!(link.value, Some(value));
            assert_eq!(link.prev, prev);
            prev = Some(current);
        }
    }

    /// Links a detached use to a definition, following the supplied use if present.
    fn link_use_after(&mut self, edge: UseId, value: Option<InstId>, prev: Option<UseId>) {
        let next = match (value, prev) {
            (_, Some(prev)) => self.use_at(prev).unwrap().next,
            (Some(value), None) => self.inst(value).unwrap().first_use,
            (None, None) => None,
        };
        *self.use_mut(edge) = IrUse {
            initialized: true,
            value,
            prev,
            next,
        };
        if let Some(next) = next {
            self.use_mut(next).prev = Some(edge);
        }
        if let Some(prev) = prev {
            self.use_mut(prev).next = Some(edge);
        } else if let Some(value) = value {
            self.inst_mut(value).first_use = Some(edge);
        }
    }

    fn clear_use(&mut self, edge: UseId) -> Result<(), IrError> {
        let old = self.use_at(edge)?;
        let Some(old_value) = old.value else {
            return Ok(());
        };
        if let Some(prev) = old.prev {
            self.use_mut(prev).next = old.next;
        } else {
            self.inst_mut(old_value).first_use = old.next;
        }
        if let Some(next) = old.next {
            self.use_mut(next).prev = old.prev;
        }
        *self.use_mut(edge) = IrUse::default();
        #[cfg(all(feature = "ir-validation", debug_assertions))]
        if let Some(first) = self.inst(old_value).unwrap().first_use {
            self.debug_validate_use(first);
        }
        Ok(())
    }

    pub fn set_operand(
        &mut self,
        user: InstId,
        index: u32,
        value: Option<InstId>,
    ) -> Result<(), IrError> {
        let slot = UseId {
            user,
            slot: UseSlot::Operand(index),
        };
        let old = self.use_at(slot)?;
        if !old.initialized {
            return Err(IrError::InvalidOperand);
        }
        if old.value != value {
            if get_ir_op_info(self.require(user)?.op).is_hoistable() {
                return Err(IrError::HoistableOperand);
            }
            self.require_mutable_shape(user)?;
        }
        self.init_use(slot, value)
    }

    pub fn set_full_type(&mut self, user: InstId, value: Option<InstId>) -> Result<(), IrError> {
        if self.require(user)?.full_type() != value {
            self.require_mutable_shape(user)?;
        }
        self.init_use(
            UseId {
                user,
                slot: UseSlot::FullType,
            },
            value,
        )
    }

    pub fn remove_operand(&mut self, user: InstId, index: u32) -> Result<(), IrError> {
        self.validate_operand_removal(user, index)?;
        self.with_graph_undo(|module, undo| module.remove_checked_operand(user, index, undo))
    }

    fn remove_checked_operand(
        &mut self,
        user: InstId,
        index: u32,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let count = self.require(user)?.operand_count();
        for i in index..count {
            let edge = UseId {
                user,
                slot: UseSlot::Operand(i),
            };
            undo.push(GraphUndo::Use(edge, self.use_at(edge)?));
            if i + 1 < count {
                let next = self.require(user)?.operand(i + 1);
                self.set_operand(user, i, next)?;
            } else {
                self.clear_use(edge)?;
            }
        }
        self.inst_mut(user).operands.pop();
        undo.push(GraphUndo::PoppedOperand(user));
        Ok(())
    }

    fn validate_operand_removal(&self, user: InstId, index: u32) -> Result<(), IrError> {
        let count = self.require(user)?.operand_count();
        if index >= count {
            return Err(IrError::InvalidOperand);
        }
        let inst = self.require(user)?;
        if inst.operands[index as usize..(count - 1) as usize]
            .iter()
            .any(|edge| !edge.initialized)
        {
            return Err(IrError::InvalidOperand);
        }
        self.require_mutable_shape(user)?;
        if get_ir_op_info(inst.op).is_hoistable()
            && (index..count - 1).any(|i| inst.operand(i) != inst.operand(i + 1))
        {
            return Err(IrError::HoistableOperand);
        }
        Ok(())
    }

    pub fn uses(&self, value: InstId) -> Result<impl Iterator<Item = UseId> + '_, IrError> {
        let first = self.require(value)?.first_use;
        Ok(std::iter::successors(first, |&edge| {
            self.use_at(edge).unwrap().next
        }))
    }

    pub fn rate(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        let Some(qualified) = self.rate_qualified_type(self.require(id)?.full_type())? else {
            return Ok(None);
        };
        qualified.operands().next().ok_or(IrError::InvalidOperand)
    }

    pub(crate) fn has_spec_const_rate(&self, id: InstId) -> Result<bool, IrError> {
        self.is_spec_const_rate_type(self.require(id)?.full_type())
    }

    pub fn data_type(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        self.without_rate(self.require(id)?.full_type())
    }

    pub(crate) fn without_rate(
        &self,
        full_type: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let Some(qualified) = self.rate_qualified_type(full_type)? else {
            return Ok(full_type);
        };
        qualified.operands().nth(1).ok_or(IrError::InvalidOperand)
    }

    pub fn is_floating_type(&self, id: Option<InstId>) -> Result<bool, IrError> {
        Ok(self
            .match_through_attributed_type(id, |op| {
                matches!(op, IrOp::HalfType | IrOp::FloatType | IrOp::DoubleType)
            })?
            .is_some())
    }

    pub(crate) fn structured_buffer_type(
        &self,
        id: Option<InstId>,
    ) -> Result<Option<&IrInst>, IrError> {
        self.match_through_attributed_type(id, |op| {
            op.is_in(
                IrOp::FirstHLSLStructuredBufferTypeBase,
                IrOp::LastHLSLStructuredBufferTypeBase,
            )
        })
    }

    pub(crate) fn rate_qualified_type(
        &self,
        id: Option<InstId>,
    ) -> Result<Option<&IrInst>, IrError> {
        self.match_through_attributed_type(id, |op| op.main_op() == IrOp::RateQualifiedType)
    }

    pub(crate) fn match_through_attributed_type(
        &self,
        id: Option<InstId>,
        matches_op: impl Fn(IrOp) -> bool,
    ) -> Result<Option<&IrInst>, IrError> {
        Ok(self
            .match_id_through_attributed_type(id, matches_op)?
            .and_then(|id| self.inst(id)))
    }

    pub(crate) fn match_id_through_attributed_type(
        &self,
        mut id: Option<InstId>,
        matches_op: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        let mut visited = HashSet::new();
        while let Some(ty) = id {
            let inst = self.require(ty)?;
            if matches_op(inst.op) {
                return Ok(Some(ty));
            }
            if inst.op != IrOp::AttributedType {
                return Ok(None);
            }
            if !visited.insert(ty) {
                return Err(IrError::CyclicDependency);
            }
            id = inst.operands().next().ok_or(IrError::InvalidOperand)?;
        }
        Ok(None)
    }

    fn maybe_hoist_operand(
        &mut self,
        initial: UseId,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let mut work = VecDeque::from([initial]);
        let mut moved_edges = HashSet::new();
        let mut order_constraints: HashMap<InstId, Vec<InstId>> = HashMap::new();
        while let Some(edge) = work.pop_front() {
            let Some(value) = self.used_value(edge)? else {
                continue;
            };
            let operand = self.require(value)?;
            let user = self.require(edge.user)?;
            if !get_ir_op_info(operand.op).is_hoistable()
                || operand.parent != user.parent
                || operand.parent == self.root
                || !std::iter::successors(user.next, |&id| self.inst(id).unwrap().next)
                    .any(|id| id == value)
                || can_relax_inst_order_rule(self, value, edge.user)?
            {
                continue;
            }
            if moved_edges.insert(edge) {
                // Each move imposes an order within the block. A cycle would keep moving the
                // same instructions ahead of one another without ever satisfying their uses.
                let mut dependencies = vec![value];
                let mut visited = HashSet::new();
                while let Some(dependency) = dependencies.pop() {
                    if dependency == edge.user {
                        return Err(IrError::CyclicDependency);
                    }
                    if visited.insert(dependency)
                        && let Some(references) = order_constraints.get(&dependency)
                    {
                        dependencies.extend(references);
                    }
                }
                order_constraints.entry(edge.user).or_default().push(value);
            }
            let previous = operand.insertion_location();
            work.extend((0..operand.operand_count()).map(|index| UseId {
                user: value,
                slot: UseSlot::Operand(index),
            }));
            work.push_back(UseId {
                user: value,
                slot: UseSlot::FullType,
            });
            self.insert(value, InsertLocation::Before(edge.user))?;
            undo.push(GraphUndo::Placement(value, previous));
        }
        Ok(())
    }

    pub(crate) fn restore_placements(&mut self, undo: Vec<(InstId, InsertLocation)>) {
        for (inst, previous) in undo.into_iter().rev() {
            self.insert(inst, previous)
                .expect("previous IR placement is valid");
        }
    }

    fn with_graph_undo<T>(
        &mut self,
        run: impl FnOnce(&mut Self, &mut Vec<GraphUndo>) -> Result<T, IrError>,
    ) -> Result<T, IrError> {
        let mut undo = Vec::new();
        let result = run(self, &mut undo);
        if result.is_err() {
            self.undo_graph(undo.into_iter().rev());
        }
        result
    }

    fn undo_graph(&mut self, changes: impl IntoIterator<Item = GraphUndo>) {
        for change in changes {
            match change {
                GraphUndo::Use(edge, previous) => {
                    self.clear_use(edge).expect("undo use exists");
                    if previous.initialized {
                        self.link_use_after(edge, previous.value, previous.prev);
                    } else {
                        *self.use_mut(edge) = previous;
                    }
                }
                GraphUndo::SourceLocation(id, previous) => self.inst_mut(id).source_loc = previous,
                GraphUndo::ScratchData(id, previous) => self.inst_mut(id).scratch_data = previous,
                GraphUndo::PoppedOperand(id) => self.inst_mut(id).operands.push(IrUse::default()),
                GraphUndo::InvalidatedAnalysis(previous) => self.dominator_trees = previous,
                GraphUndo::CloneMapping(entries, old, previous) => {
                    if let Some(entries) = entries.upgrade() {
                        let mut entries = entries.lock().unwrap();
                        if let Some(previous) = previous {
                            entries.insert(old, previous);
                        } else {
                            entries.shift_remove(&old);
                        }
                    }
                }
                GraphUndo::LegalTypeCache(cache, len) => {
                    if let Some(cache) = cache.upgrade() {
                        cache.rewind(len);
                    }
                }
                GraphUndo::LocalNumbering(table, hash) => {
                    if let Some(table) = table.upgrade() {
                        let mut table = table.lock().unwrap();
                        let bucket = table.get_mut(&hash).expect("recorded local numbering");
                        bucket.pop();
                        if bucket.is_empty() {
                            table.remove(&hash);
                        }
                    }
                }
                GraphUndo::Placement(id, previous) => {
                    self.insert(id, previous).expect("undo placement is valid");
                }
                GraphUndo::Replacement(id, previous) => self.set_replacement(id, previous),
                GraphUndo::RemovedNumbering(id) => self.restore_numbering_entry(id),
                GraphUndo::AddedNumbering(id) => {
                    self.remove_numbering_entry(id)
                        .expect("undo instruction exists");
                }
                GraphUndo::Allocated(id) => {
                    self.clear_arguments(id).expect("undo allocation exists");
                    self.detach(id).expect("undo allocation is valid");
                    debug_assert_eq!(id.index() + 1, self.instructions.len());
                    self.instructions.pop();
                }
                GraphUndo::Retired(id, inst) => self.instructions[id.index()] = Some(*inst),
                GraphUndo::AssignedUniqueId(id) => {
                    self.unique_ids.remove(&id);
                }
                GraphUndo::AddedDominatorTree(id) => {
                    self.dominator_trees.remove(&id);
                }
                GraphUndo::RemovedDominatorTree(id, tree) => {
                    self.dominator_trees.insert(id, tree);
                }
            }
        }
    }

    fn set_replacement(&mut self, original: InstId, replacement: Option<InstId>) {
        if let Some(replacement) = replacement {
            self.deduplication.record_replacement(original, replacement);
        } else {
            self.deduplication.remove_replacement(original);
        }
    }

    fn remove_numbering_entry(&mut self, id: InstId) -> Result<(), IrError> {
        if self
            .require(id)?
            .op
            .is_in(IrOp::FirstConstant, IrOp::LastConstant)
        {
            self.remove_from_constant_map(id)
        } else {
            self.remove_global_numbering_entry(id)
        }
    }

    /// Rewrites uses and deduplicates their users. If any change fails, the original graph is restored.
    pub fn replace_uses(&mut self, source: InstId, target: InstId) -> Result<(), IrError> {
        self.require(source)?;
        self.require(target)?;
        self.with_graph_undo(|module, undo| module.replace_uses_impl(source, target, undo))
    }

    fn replace_uses_impl(
        &mut self,
        source: InstId,
        target: InstId,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let mut work = VecDeque::from([(source, target)]);
        let mut discovered = HashSet::from([source]);
        let mut duplicate_annotations = Vec::new();
        let mut sets_to_update = Vec::new();

        while let Some((source, target)) = work.pop_front() {
            if source == target {
                continue;
            }
            if get_ir_op_info(self.require(source)?.op).is_hoistable() {
                undo.push(GraphUndo::Replacement(
                    source,
                    self.deduplication.replacement(source),
                ));
                self.set_replacement(source, Some(target));
            }

            // Prepend the entire source use list, keeping the original order within both lists.
            let mut preceding_edge = None;
            while let Some(edge) = self.require(source)?.first_use {
                let duplicate = self.replace_use(edge, target, preceding_edge, undo)?;
                preceding_edge = Some(edge);
                let user = self.require(edge.user)?;
                if user.op.is_in(IrOp::FirstSetBase, IrOp::LastSetBase) {
                    sets_to_update.push(edge.user);
                }
                if let Some(duplicate) = duplicate {
                    if user.op == IrOp::Annotation && user.first_use.is_none() {
                        duplicate_annotations.push(edge.user);
                    }
                    if discovered.insert(edge.user) {
                        work.push_back((edge.user, duplicate));
                    }
                }
            }
        }

        for annotation in duplicate_annotations {
            if self.inst(annotation).is_some() {
                self.retire_subtree_impl(annotation, undo)?;
            }
        }
        for set in sets_to_update {
            let Some(inst) = self.inst(set) else {
                continue;
            };
            let op = inst.op;
            let elements = inst
                .operands()
                .map(|id| id.ok_or(IrError::InvalidSet))
                .collect::<Result<Vec<_>, _>>()?;
            let canonical = self.get_set_impl(op, elements, undo)?;
            if canonical != set {
                self.replace_uses_impl(set, canonical, undo)?;
                self.retire_subtree_impl(set, undo)?;
            }
        }
        Ok(())
    }

    fn replace_use(
        &mut self,
        edge: UseId,
        target: InstId,
        preceding_edge: Option<UseId>,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<Option<InstId>, IrError> {
        let op = self.require(edge.user)?.op;
        let is_constant = op.is_in(IrOp::FirstConstant, IrOp::LastConstant);
        let is_hoistable = get_ir_op_info(op).is_hoistable();
        let rekey = (is_constant || is_hoistable) && op != IrOp::WitnessTable;
        let was_numbered = (is_constant || is_hoistable || self.has_spec_const_rate(edge.user)?)
            && self.canonical_value(edge.user)? == Some(edge.user);
        if was_numbered {
            self.remove_numbering_entry(edge.user)?;
            undo.push(GraphUndo::RemovedNumbering(edge.user));
        }
        undo.push(GraphUndo::Use(edge, self.use_at(edge)?));
        self.clear_use(edge)?;
        self.link_use_after(edge, Some(target), preceding_edge);

        self.maybe_hoist_operand(edge, undo)?;

        if !rekey {
            // Witness tables and specialization constants keep their own identities here. The
            // copied numbering key still has to reflect the new shape if it has no representative.
            if was_numbered {
                self.restore_numbered_identity(edge.user, undo)?;
            }
            return Ok(None);
        }
        if let Some(canonical) = self.canonical_value(edge.user)? {
            return Ok(Some(
                self.deduplication
                    .replacement(canonical)
                    .unwrap_or(canonical),
            ));
        }
        if is_constant {
            self.restore_numbering_entry(edge.user);
            undo.push(GraphUndo::AddedNumbering(edge.user));
        } else {
            self.renumber_hoistable(edge.user, undo)?;
        }
        Ok(None)
    }

    fn renumber_hoistable(&mut self, id: InstId, undo: &mut Vec<GraphUndo>) -> Result<(), IrError> {
        let mut placements = Vec::new();
        let result = self.hoist_dependents(id, &mut placements);
        undo.extend(
            placements
                .into_iter()
                .map(|(id, previous)| GraphUndo::Placement(id, previous)),
        );
        result?;
        if let Some(previous) = self.deduplication.replacement(id) {
            undo.push(GraphUndo::Replacement(id, Some(previous)));
            self.set_replacement(id, None);
        }
        self.restore_numbering_entry(id);
        undo.push(GraphUndo::AddedNumbering(id));
        Ok(())
    }

    pub fn unique_id(&mut self, id: InstId) -> Result<u32, IrError> {
        self.require(id)?;
        if let Some(&existing) = self.unique_ids.get(&id) {
            return Ok(existing);
        }
        let next = u32::try_from(self.unique_ids.len() + 1).map_err(|_| IrError::Capacity)?;
        self.unique_ids.insert(id, next);
        Ok(next)
    }

    /// Pass elements in the dense iteration order of Slang’s set. Before IDs
    /// are assigned, iteration order determines which ID each element receives.
    pub fn get_set(
        &mut self,
        op: IrOp,
        elements: impl IntoIterator<Item = InstId>,
    ) -> Result<InstId, IrError> {
        self.with_graph_undo(|module, undo| module.get_set_impl(op, elements, undo))
    }

    fn get_set_impl(
        &mut self,
        op: IrOp,
        elements: impl IntoIterator<Item = InstId>,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let mut seen = HashSet::new();
        let mut elements: Vec<_> = elements.into_iter().filter(|id| seen.insert(*id)).collect();
        self.check_set_elements(op, &elements)?;
        if elements.len() > 1 {
            self.assign_set_ids(&mut elements, undo)?;
            elements.sort_unstable_by_key(|id| self.unique_ids[id]);
        }
        self.intern_set(op, &elements, undo)
    }

    /// Slang allocates IDs inside the comparison, making the first comparison
    /// involving each element observable. Follow the Linux reference build's
    /// libstdc++ encounter order, then sort the assigned integer keys in Rust.
    fn assign_set_ids(
        &mut self,
        elements: &mut [InstId],
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        if elements.iter().all(|id| self.unique_ids.contains_key(id)) {
            return Ok(());
        }
        let mut visit = |element: InstId| -> Result<u32, IrError> {
            if let Some(&id) = self.unique_ids.get(&element) {
                return Ok(id);
            }
            let id = self.unique_id(element)?;
            undo.push(GraphUndo::AssignedUniqueId(element));
            Ok(id)
        };
        if elements.len() <= 16 {
            // The insertion pass starts by comparing the second item to the first.
            visit(elements[1])?;
            visit(elements[0])?;
            for &element in &elements[2..] {
                visit(element)?;
            }
        } else {
            // The first partition visits every item. Moving the median sample
            // to the front changes when the original first element gets its ID.
            let (a, b, c) = (1, elements.len() / 2, elements.len() - 1);
            let mut candidates = [
                (visit(elements[a])?, a),
                (visit(elements[b])?, b),
                (visit(elements[c])?, c),
            ];
            candidates.sort_unstable();
            let (pivot, index) = candidates[1];
            elements.swap(0, index);
            let (mut left, mut right) = (1, elements.len());
            while left < right {
                if visit(elements[left])? >= pivot {
                    while left + 1 < right {
                        right -= 1;
                        if visit(elements[right])? <= pivot {
                            break;
                        }
                    }
                }
                left += 1;
            }
        }
        Ok(())
    }

    pub fn get_singleton_set(&mut self, op: IrOp, element: InstId) -> Result<InstId, IrError> {
        self.get_set(op, [element])
    }

    fn require_set(&self, set: InstId) -> Result<&IrInst, IrError> {
        let inst = self.require(set)?;
        if !inst.op.is_in(IrOp::FirstSetBase, IrOp::LastSetBase) {
            return Err(IrError::InvalidSet);
        }
        Ok(inst)
    }

    fn find_set_element(
        &self,
        set: InstId,
        matches: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        let inst = self.require_set(set)?;
        for element in inst.operands() {
            let element = element.ok_or(IrError::InvalidSet)?;
            if matches(self.require(element)?.op) {
                return Ok(Some(element));
            }
        }
        Ok(None)
    }

    pub fn try_get_unbounded_element(&self, set: InstId) -> Result<Option<InstId>, IrError> {
        self.find_set_element(set, |op| {
            matches!(
                op,
                IrOp::UnboundedTypeElement
                    | IrOp::UnboundedWitnessTableElement
                    | IrOp::UnboundedFuncElement
                    | IrOp::UnboundedGenericElement
            )
        })
    }

    pub fn try_get_uninitialized_element(&self, set: InstId) -> Result<Option<InstId>, IrError> {
        self.find_set_element(set, |op| {
            matches!(
                op,
                IrOp::UninitializedTypeElement | IrOp::UninitializedWitnessTableElement
            )
        })
    }

    pub fn is_unbounded_set(&self, set: InstId) -> Result<bool, IrError> {
        Ok(self.try_get_unbounded_element(set)?.is_some())
    }

    pub fn contains_uninitialized_element(&self, set: InstId) -> Result<bool, IrError> {
        Ok(self.try_get_uninitialized_element(set)?.is_some())
    }

    pub fn is_singleton_set(&self, set: InstId) -> Result<bool, IrError> {
        Ok(self.require_set(set)?.operand_count() == 1 && !self.is_unbounded_set(set)?)
    }

    pub fn set_for_type(&self, ty: InstId) -> Result<Option<InstId>, IrError> {
        let inst = self.require(ty)?;
        if !matches!(
            inst.op,
            IrOp::SetTagType | IrOp::ElementOfSetType | IrOp::UntaggedUnionType
        ) {
            return Err(IrError::InvalidInstruction);
        }
        self.match_id_through_attributed_type(
            inst.operands().next().ok_or(IrError::InvalidOperand)?,
            |op| op.is_in(IrOp::FirstSetBase, IrOp::LastSetBase),
        )
    }

    pub fn is_singleton_set_type(&self, ty: InstId) -> Result<bool, IrError> {
        let inst = self.require(ty)?;
        if inst.op == IrOp::TaggedUnionType {
            for (index, op) in [(1, IrOp::TypeSet), (0, IrOp::WitnessTableSet)] {
                let set = self
                    .match_id_through_attributed_type(
                        Some(inst.required_operand(index)?),
                        |candidate| candidate.main_op() == op,
                    )?
                    .ok_or(IrError::InvalidSet)?;
                if !self.is_singleton_set(set)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        if inst.op != IrOp::SetTagType {
            return Err(IrError::InvalidInstruction);
        }
        self.is_singleton_set(self.set_for_type(ty)?.ok_or(IrError::InvalidSet)?)
    }

    pub fn get_set_from_sorted_elements(
        &mut self,
        op: IrOp,
        elements: &[InstId],
    ) -> Result<InstId, IrError> {
        self.check_set_elements(op, elements)?;
        for pair in elements.windows(2) {
            if pair[0] == pair[1]
                || matches!((self.unique_ids.get(&pair[0]), self.unique_ids.get(&pair[1])),
                    (Some(left), Some(right)) if left >= right)
            {
                return Err(IrError::InvalidSet);
            }
        }
        self.with_graph_undo(|module, undo| module.intern_set(op, elements, undo))
    }

    fn check_set_elements(&self, op: IrOp, elements: &[InstId]) -> Result<(), IrError> {
        if !op.is_in(IrOp::FirstSetBase, IrOp::LastSetBase) {
            return Err(IrError::InvalidSet);
        }
        for &element in elements {
            if self.require(element)?.parent != self.root {
                return Err(IrError::InvalidSet);
            }
        }
        Ok(())
    }

    fn intern_set(
        &mut self,
        op: IrOp,
        elements: &[InstId],
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let operands: Vec<_> = elements
            .iter()
            .map(|&element| Some(self.deduplication.replacement(element).unwrap_or(element)))
            .collect();
        self.intern_hoistable_shape(op, None, operands, IrBuildContext::default(), undo)
    }

    fn intern_hoistable_shape(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        operands: Vec<Option<InstId>>,
        context: IrBuildContext,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        for &arg in ty.iter().chain(operands.iter().flatten()) {
            self.require(arg)?;
        }
        #[cfg(feature = "ir-break-alloc")]
        let debug_uid = next_ir_debug_id();
        if let Some(existing) = self.numbered_shape(op, ty, operands.clone()) {
            if let InsertLocation::Before(anchor) = context.insert {
                let found = self.require(existing)?;
                let anchor_inst = self.require(anchor)?;
                if found.parent.is_some()
                    && found.parent != self.root
                    && found.parent == anchor_inst.parent
                    && std::iter::successors(anchor_inst.next, |&id| self.inst(id).unwrap().next)
                        .any(|id| id == existing)
                {
                    undo.push(GraphUndo::Placement(existing, found.insertion_location()));
                    self.insert(existing, context.insert)?;
                }
            }
            return Ok(existing);
        }
        let id = self.allocate_initialized_inst(op, ty, operands, context, false, undo)?;
        #[cfg(feature = "ir-break-alloc")]
        {
            self.inst_mut(id).debug_uid = debug_uid;
        }
        if op == IrOp::WitnessTable {
            self.place_global_value(id, context.insert)?;
        } else {
            self.place_hoistable(id)?;
        }
        self.restore_numbering_entry(id);
        undo.push(GraphUndo::AddedNumbering(id));
        Ok(id)
    }

    fn allocate_initialized_inst(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        operands: Vec<Option<InstId>>,
        context: IrBuildContext,
        initialize_null_type: bool,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let count = u32::try_from(operands.len()).map_err(|_| IrError::Capacity)?;
        let id = self.allocate_inst(op, count)?;
        undo.push(GraphUndo::Allocated(id));
        self.set_source_loc(id, context.source_loc)?;
        if ty.is_some() || initialize_null_type {
            self.init_use(
                UseId {
                    user: id,
                    slot: UseSlot::FullType,
                },
                ty,
            )?;
        }
        for (index, value) in (0..count).zip(operands) {
            self.init_use(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(index),
                },
                value,
            )?;
        }
        Ok(id)
    }

    fn place_global_value(&mut self, id: InstId, insert: InsertLocation) -> Result<(), IrError> {
        if self.require(id)?.parent.is_some() {
            return Ok(());
        }
        let default_parent = insert.parent(self)?;
        let mut candidate = default_parent;
        while let Some(parent) = candidate {
            let inst = self.require(parent)?;
            let module_scope = self
                .match_through_attributed_type(Some(parent), |op| op.main_op() == IrOp::ModuleInst)?
                .is_some();
            let block =
                self.match_through_attributed_type(Some(parent), |op| op.main_op() == IrOp::Block)?;
            let generic_scope = self
                .match_through_attributed_type(block.and_then(IrInst::parent), |op| {
                    op.main_op() == IrOp::Generic
                })?
                .is_some();
            if module_scope || generic_scope {
                if Some(parent) == default_parent {
                    return self.insert(id, insert);
                }
                return self.insert(id, InsertLocation::AtEnd(parent));
            }
            candidate = inst.parent;
        }
        self.insert(id, InsertLocation::AtEnd(self.root()))
    }

    fn resolve_replacement(&self, id: Option<InstId>) -> Option<InstId> {
        id.map(|value| self.deduplication.replacement(value).unwrap_or(value))
    }

    pub fn detach(&mut self, id: InstId) -> Result<(), IrError> {
        let &IrInst {
            parent, prev, next, ..
        } = self.require(id)?;
        let Some(parent) = parent else {
            return Ok(());
        };
        if let Some(prev) = prev {
            self.inst_mut(prev).next = next;
        } else {
            self.inst_mut(parent).first_child = next;
        }
        if let Some(next) = next {
            self.inst_mut(next).prev = prev;
        } else {
            self.inst_mut(parent).last_child = prev;
        }
        let detached = self.inst_mut(id);
        detached.parent = None;
        detached.prev = None;
        detached.next = None;
        Ok(())
    }

    pub fn insert(&mut self, id: InstId, location: InsertLocation) -> Result<(), IrError> {
        self.require(id)?;
        let parent = match location {
            InsertLocation::Detached => return self.detach(id),
            InsertLocation::Before(other) | InsertLocation::After(other) => {
                let neighbor = self.require(other)?;
                if other == id {
                    return Ok(());
                }
                neighbor.parent.ok_or(IrError::DetachedNeighbor)?
            }
            InsertLocation::AtStart(parent) | InsertLocation::AtEnd(parent) => parent,
        };
        if self.root == Some(id) {
            return Err(IrError::InvalidModuleRoot);
        }
        let mut ancestor = Some(parent);
        while let Some(current) = ancestor {
            if current == id {
                return Err(IrError::CyclicContainment);
            }
            ancestor = self.require(current)?.parent;
        }

        self.detach(id)?;
        let (prev, next) = match location {
            InsertLocation::Before(other) => (self.require(other)?.prev, Some(other)),
            InsertLocation::After(other) => (Some(other), self.require(other)?.next),
            InsertLocation::AtStart(_) => (None, self.require(parent)?.first_child),
            InsertLocation::AtEnd(_) => (self.require(parent)?.last_child, None),
            InsertLocation::Detached => unreachable!(),
        };
        if let Some(prev) = prev {
            self.inst_mut(prev).next = Some(id);
        } else {
            self.inst_mut(parent).first_child = Some(id);
        }
        if let Some(next) = next {
            self.inst_mut(next).prev = Some(id);
        } else {
            self.inst_mut(parent).last_child = Some(id);
        }
        let placed = self.inst_mut(id);
        placed.parent = Some(parent);
        placed.prev = prev;
        placed.next = next;
        #[cfg(debug_assertions)]
        crate::ir_validate::validate_ir_inst_operands(self, id);
        Ok(())
    }

    pub(crate) fn reaches_ancestor(&self, start: InstId, ancestor: InstId) -> bool {
        let mut current = Some(start);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.inst(id).unwrap().parent;
        }
        false
    }

    fn merge_hoist_parents(&self, left: InstId, right: Option<InstId>) -> Result<InstId, IrError> {
        let Some(right) = right else {
            return Ok(left);
        };
        if left == right {
            return Ok(left);
        }
        let lhs = self.require(left)?;
        let rhs = self.require(right)?;
        let left_block = lhs.op == IrOp::Block;
        let right_block = rhs.op == IrOp::Block;
        if left_block && right_block && lhs.parent == rhs.parent {
            let mut current = Some(left);
            while let Some(id) = current {
                if id == right {
                    return Ok(right);
                }
                current = self.inst(id).unwrap().next;
            }
            return Ok(left);
        }

        let left_scope = if left_block { lhs.parent } else { Some(left) };
        let right_scope = if right_block { rhs.parent } else { Some(right) };
        let Some(left_scope) = left_scope else {
            return Ok(right);
        };
        let Some(right_scope) = right_scope else {
            return Ok(left);
        };
        let scope = if self.reaches_ancestor(right_scope, left_scope) {
            right_scope
        } else if self.reaches_ancestor(left_scope, right_scope) {
            left_scope
        } else {
            return Err(IrError::InvalidHoistScope);
        };
        let parent = if left_block && scope == left_scope {
            left
        } else if right_block && scope == right_scope {
            right
        } else {
            scope
        };
        let inst = self.require(parent)?;
        if inst.op.is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        ) {
            return inst.parent.ok_or(IrError::InvalidHoistScope);
        }
        Ok(parent)
    }

    fn later_sibling(&self, left: Option<InstId>, right: Option<InstId>) -> Option<InstId> {
        let (Some(left), Some(right)) = (left, right) else {
            return None;
        };
        let mut l = Some(left);
        let mut r = Some(right);
        loop {
            if l == Some(right) {
                return Some(left);
            }
            if r == Some(left) {
                return Some(right);
            }
            let Some(li) = l else {
                return Some(right);
            };
            let Some(ri) = r else {
                return Some(left);
            };
            l = self.inst(li).unwrap().prev;
            r = self.inst(ri).unwrap().prev;
        }
    }

    /// Insert a hoistable value at the earliest point allowed by its operands and type.
    pub(crate) fn place_hoistable(&mut self, id: InstId) -> Result<(), IrError> {
        let location = self.hoist_location(id)?;
        self.insert(id, location)
    }

    pub(crate) fn hoist_location(&self, id: InstId) -> Result<InsertLocation, IrError> {
        let inst = self.require(id)?;
        let references = || {
            inst.operands()
                .chain(std::iter::once(inst.full_type()))
                .flatten()
        };
        let mut parent = self.root();
        for reference in references() {
            parent = self.merge_hoist_parents(parent, self.require(reference)?.parent)?;
        }
        let mut insertion = self
            .children(parent)?
            .find(|&child| child != id && self.inst(child).unwrap().op != IrOp::Param);
        if self.require(parent)?.op != IrOp::ModuleInst {
            for reference in references() {
                let reference = self.require(reference)?;
                if reference.parent == Some(parent) {
                    let next = if reference.next == Some(id) {
                        inst.next
                    } else {
                        reference.next
                    };
                    insertion = self.later_sibling(insertion, next);
                }
            }
        }
        Ok(insertion.map_or(InsertLocation::AtEnd(parent), InsertLocation::Before))
    }

    pub fn decorations_and_children(
        &self,
        id: InstId,
    ) -> Result<impl Iterator<Item = InstId> + '_, IrError> {
        let first = self.require(id)?.first_child;
        Ok(std::iter::successors(first, |&child| {
            self.inst(child).unwrap().next
        }))
    }

    pub fn decorations(&self, id: InstId) -> Result<impl Iterator<Item = InstId> + '_, IrError> {
        Ok(self
            .decorations_and_children(id)?
            .take_while(|&child| self.inst(child).unwrap().is_decoration()))
    }

    pub fn children(&self, id: InstId) -> Result<impl Iterator<Item = InstId> + '_, IrError> {
        Ok(self
            .decorations_and_children(id)?
            .skip_while(|&child| self.inst(child).unwrap().is_decoration()))
    }

    /// Visit the root and its descendants in child order, excluding decorations.
    pub(crate) fn visit_children_preorder<E: From<IrError>>(
        &self,
        root: InstId,
        mut visit: impl FnMut(InstId) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            visit(id)?;
            let start = pending.len();
            pending.extend(self.children(id)?);
            pending[start..].reverse();
        }
        Ok(())
    }

    pub fn find_decoration(&self, id: InstId, op: IrOp) -> Result<Option<InstId>, IrError> {
        Ok(self
            .decorations(id)?
            .find(|&child| self.inst(child).unwrap().op == op))
    }

    pub fn entry_point_profile(&self, func: InstId) -> Result<Option<Profile>, IrError> {
        let Some(decoration) =
            self.find_decoration_matching(func, |op| op.main_op() == IrOp::EntryPointDecoration)?
        else {
            return Ok(None);
        };
        let value = self.require(decoration)?.required_operand(0)?;
        Ok(Some(Profile::from_raw(self.int_value(value)? as u32)))
    }

    pub(crate) fn find_decoration_matching(
        &self,
        id: InstId,
        matches: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        for decoration in self.decorations(id)? {
            if let Some(decoration) =
                self.match_id_through_attributed_type(Some(decoration), &matches)?
            {
                return Ok(Some(decoration));
            }
        }
        Ok(None)
    }

    pub fn transfer_decorations(&mut self, from: InstId, to: InstId) -> Result<(), IrError> {
        IrBuilder::new(self).transfer_decorations(from, to)
    }

    fn clear_arguments(&mut self, id: InstId) -> Result<(), IrError> {
        self.clear_use(UseId {
            user: id,
            slot: UseSlot::FullType,
        })?;
        for index in 0..self.require(id)?.operand_count() {
            self.clear_use(UseId {
                user: id,
                slot: UseSlot::Operand(index),
            })?;
        }
        Ok(())
    }

    pub fn retire_subtree(&mut self, id: InstId) -> Result<(), IrError> {
        self.with_graph_undo(|module, undo| module.retire_subtree_impl(id, undo))
    }

    /// Remove a forest as Slang's arena does. A surviving edge can still refer
    /// to the identity of an unlinked instruction with its arguments cleared.
    pub(crate) fn strip_instruction_forest(&mut self, roots: &[InstId]) -> Result<(), IrError> {
        // Two imported generics can select the same witness or nested witnesses.
        // A selected ancestor already removes all its descendants.
        let selected: indexmap::IndexSet<_> = roots.iter().copied().collect();
        let mut disjoint = Vec::new();
        'root: for &id in &selected {
            let mut parent = self.require(id)?.parent();
            while let Some(owner) = parent {
                if selected.contains(&owner) {
                    continue 'root;
                }
                parent = self.require(owner)?.parent();
            }
            disjoint.push(id);
        }
        self.with_graph_undo(|module, undo| {
            module.detach_forest(&disjoint, undo, Some(&mut Vec::new()), false)
        })
    }

    pub(crate) fn set_scratch_data(&mut self, id: InstId, value: u64) -> Result<(), IrError> {
        self.require(id)?;
        self.inst_mut(id).scratch_data = value;
        Ok(())
    }

    fn retire_subtree_impl(
        &mut self,
        id: InstId,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        self.retire_forest_impl(&[id], undo)
    }

    fn retire_forest_impl(
        &mut self,
        roots: &[InstId],
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        self.detach_forest(roots, undo, None, false)
    }

    fn detach_forest(
        &mut self,
        roots: &[InstId],
        undo: &mut Vec<GraphUndo>,
        mut deferred: Option<&mut Vec<InstId>>,
        preserve_ids: bool,
    ) -> Result<(), IrError> {
        if self.root.is_some_and(|root| roots.contains(&root)) {
            return Err(IrError::InvalidModuleRoot);
        }
        let mut contents = roots.to_vec();
        let mut next = 0;
        while next < contents.len() {
            let parent = contents[next];
            contents.extend(self.decorations_and_children(parent)?);
            next += 1;
        }
        let owned: HashSet<_> = contents.iter().copied().collect();
        if owned.len() != contents.len() {
            return Err(IrError::DuplicateValue);
        }
        if deferred.is_none() {
            for &inst in &contents {
                if self.uses(inst)?.any(|edge| !owned.contains(&edge.user)) {
                    return Err(IrError::LiveUse);
                }
            }
        }
        for &inst in &contents {
            if self.canonical_value(inst)? == Some(inst) {
                self.remove_numbering_entry(inst)?;
                undo.push(GraphUndo::RemovedNumbering(inst));
            }
            if let Some(previous) = self.deduplication.replacement(inst) {
                undo.push(GraphUndo::Replacement(inst, Some(previous)));
                self.set_replacement(inst, None);
            }
            if !self.dominator_trees.is_empty() {
                let code = if self.require(inst)?.op == IrOp::AttributedType
                    && self
                        .root
                        .is_some_and(|root| self.reaches_ancestor(inst, root))
                {
                    self.match_id_through_attributed_type(Some(inst), |op| {
                        op.is_in(
                            IrOp::FirstGlobalValueWithCode,
                            IrOp::LastGlobalValueWithCode,
                        )
                    })?
                } else {
                    Some(inst)
                };
                if let Some(code) = code
                    && let Some(tree) = self.dominator_trees.remove(&code)
                {
                    undo.push(GraphUndo::RemovedDominatorTree(code, tree));
                }
            }
        }
        for &inst in &contents {
            let count = self.require(inst)?.operand_count();
            let slots = std::iter::once(UseSlot::FullType).chain((0..count).map(UseSlot::Operand));
            for slot in slots {
                let edge = UseId { user: inst, slot };
                let previous = self.use_at(edge)?;
                if previous.value.is_some() {
                    undo.push(GraphUndo::Use(edge, previous));
                    self.clear_use(edge)?;
                }
            }
        }
        for inst in contents.into_iter().rev() {
            undo.push(GraphUndo::Placement(
                inst,
                self.require(inst)?.insertion_location(),
            ));
            self.detach(inst)?;
            // A different dead block can still refer to an instruction in this block.
            // Keep its slot addressable until the sweep releases the remaining edges.
            if let Some(pending) = &mut deferred
                && (preserve_ids || self.require(inst)?.first_use.is_some())
            {
                pending.push(inst);
                continue;
            }
            let retired = self.instructions[inst.index()]
                .take()
                .expect("subtree instruction exists");
            undo.push(GraphUndo::Retired(inst, Box::new(retired)));
        }
        Ok(())
    }

    pub fn build_mangled_name_map(&mut self) -> Result<(), IrError> {
        let mut symbols = HashMap::<Vec<u8>, Vec<InstId>>::new();
        for global in self.children(self.root())? {
            let linkage = self.decorations(global)?.find(|&id| {
                self.inst(id)
                    .unwrap()
                    .op
                    .is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
            });
            if let Some(linkage) = linkage {
                let reference = self.use_at(UseId {
                    user: linkage,
                    slot: UseSlot::Operand(0),
                })?;
                let text = self.string_value(reference.value.ok_or(IrError::InvalidPayload)?)?;
                symbols.entry(text.to_vec()).or_default().push(global);
            }
        }
        self.mangled_names = symbols;
        Ok(())
    }

    pub fn find_mangled_name(&self, name: &[u8]) -> &[InstId] {
        self.mangled_names.get(name).map_or(&[], Vec::as_slice)
    }
}

impl Default for IrModule {
    fn default() -> Self {
        Self::new()
    }
}

pub struct IrBuilder<'a> {
    module: &'a mut IrModule,
    context: IrBuildContext,
    undo: Vec<GraphUndo>,
    transaction_depth: usize,
}

struct BuilderScope<'a, 'module, F: FnOnce(&mut IrBuilder<'module>)> {
    builder: &'a mut IrBuilder<'module>,
    restore: Option<F>,
}

impl<'module, F: FnOnce(&mut IrBuilder<'module>)> Drop for BuilderScope<'_, 'module, F> {
    fn drop(&mut self) {
        if let Some(restore) = self.restore.take() {
            restore(self.builder);
        }
    }
}

impl<'a> IrBuilder<'a> {
    pub fn new(module: &'a mut IrModule) -> Self {
        Self {
            module,
            context: IrBuildContext::default(),
            undo: Vec::new(),
            transaction_depth: 0,
        }
    }

    /// Inner builder operations participate in the caller's transaction. A failed operation
    /// restores its own edits even when the caller can recover and continue building.
    pub(crate) fn transact<T>(
        &mut self,
        apply: impl FnOnce(&mut Self) -> Result<T, IrError>,
    ) -> Result<T, IrError> {
        self.transact_result(apply)
    }

    pub(crate) fn transact_result<T, E>(
        &mut self,
        apply: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let start = self.undo.len();
        let original_context = self.context;
        self.transaction_depth += 1;
        let result = apply(self);
        self.transaction_depth -= 1;
        if result.is_err() {
            self.module.undo_graph(self.undo.drain(start..).rev());
            self.context = original_context;
        } else if self.transaction_depth == 0 {
            self.undo.clear();
        }
        result
    }

    pub fn module(&self) -> &IrModule {
        self.module
    }

    pub fn module_mut(&mut self) -> &mut IrModule {
        self.module
    }

    pub fn insert_location(&self) -> InsertLocation {
        self.context.insert
    }

    pub fn set_insert_location(&mut self, location: InsertLocation) {
        self.context.insert = location;
    }

    /// Keeps subsequent insertions in emission order, even when they share an anchor.
    pub fn set_insert_after(&mut self, anchor: InstId) -> Result<(), IrError> {
        let inst = self.module.require(anchor)?;
        self.context.insert = if let Some(next) = inst.next {
            InsertLocation::Before(next)
        } else {
            InsertLocation::AtEnd(inst.parent.ok_or(IrError::DetachedNeighbor)?)
        };
        Ok(())
    }

    pub fn insertion_block(&self) -> Result<Option<InstId>, IrError> {
        let parent = self.context.insert.parent(self.module)?;
        self.module
            .match_id_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)
    }

    pub fn insertion_function(&self) -> Result<Option<InstId>, IrError> {
        let mut parent = self.context.insert.parent(self.module)?;
        if self
            .module
            .match_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)?
            .is_some()
        {
            parent = parent
                .and_then(|id| self.module.inst(id))
                .and_then(IrInst::parent);
        }
        let function = self.module.match_through_attributed_type(parent, |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            ) || op.main_op() == IrOp::Expand
        })?;
        Ok(function.and(parent))
    }

    pub fn with_source_loc<T>(&mut self, loc: SourceLoc, f: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.context.source_loc;
        if loc.is_valid() {
            self.context.source_loc = loc;
        }
        let scope = BuilderScope {
            builder: self,
            restore: Some(|builder: &mut Self| builder.context.source_loc = previous),
        };
        f(&mut *scope.builder)
    }

    pub fn with_insert_location<T>(
        &mut self,
        location: InsertLocation,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.context.insert, location);
        let scope = BuilderScope {
            builder: self,
            restore: Some(|builder: &mut Self| builder.context.insert = previous),
        };
        f(&mut *scope.builder)
    }

    pub(crate) fn with_fresh_context<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let previous = std::mem::take(&mut self.context);
        let scope = BuilderScope {
            builder: self,
            restore: Some(|builder: &mut Self| builder.context = previous),
        };
        f(&mut *scope.builder)
    }

    pub(crate) fn set_inst_source_loc(
        &mut self,
        id: InstId,
        loc: SourceLoc,
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            let previous = builder.module.require(id)?.source_loc;
            if previous != loc {
                builder.undo.push(GraphUndo::SourceLocation(id, previous));
                builder.module.set_source_loc(id, loc)?;
            }
            Ok(())
        })
    }

    /// Mirrors direct IRInst setters. The caller has already selected the exact target.
    pub(crate) fn set_use_exact(
        &mut self,
        edge: UseId,
        value: Option<InstId>,
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            if builder
                .module
                .rewrite_exact_use(edge, value, &mut builder.undo)?
            {
                builder
                    .module
                    .restore_numbered_identity(edge.user, &mut builder.undo)?;
            }
            Ok(())
        })
    }

    pub(crate) fn record_clone_mapping(
        &mut self,
        entries: &Arc<Mutex<IndexMap<InstId, Option<InstId>>>>,
        old: InstId,
        previous: Option<Option<InstId>>,
    ) {
        if self.transaction_depth == 0 {
            return;
        }
        self.undo.push(GraphUndo::CloneMapping(
            Arc::downgrade(entries),
            old,
            previous,
        ));
    }

    pub(crate) fn record_legal_type_cache<T: Send + 'static>(
        &mut self,
        cache: &Arc<Mutex<IndexMap<InstId, T>>>,
        len: usize,
    ) {
        if self.transaction_depth != 0 {
            let weak = Arc::downgrade(cache);
            self.undo.push(GraphUndo::LegalTypeCache(weak, len));
        }
    }

    pub(crate) fn record_local_numbering(
        &mut self,
        table: &Arc<Mutex<HashMap<u64, Vec<InstId>>>>,
        hash: u64,
    ) {
        self.undo
            .push(GraphUndo::LocalNumbering(Arc::downgrade(table), hash));
    }

    pub fn add_inst(&mut self, id: InstId) -> Result<(), IrError> {
        self.module.add_at_builder_location(id, self.context.insert)
    }

    pub fn create_inst(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        fixed: &[Option<InstId>],
        lists: &[&[Option<InstId>]],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder.module.create_builder_inst(
                op,
                ty,
                fixed,
                lists,
                builder.context,
                &mut builder.undo,
            )
        })
    }

    pub fn emit_inst(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(op, ty, args, &[])
    }

    fn emit_with_operand_lists(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        fixed: &[Option<InstId>],
        lists: &[&[Option<InstId>]],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let id = builder.create_inst(op, ty, fixed, lists)?;
            if builder.module.require(id)?.parent.is_none() {
                let previous = builder.module.require(id)?.insertion_location();
                builder
                    .module
                    .add_at_builder_location(id, builder.context.insert)?;
                builder.undo.push(GraphUndo::Placement(id, previous));
            }
            Ok(id)
        })
    }

    /// Visit the original use list. An earlier rewrite can redirect or retire another user.
    pub fn traverse_uses(
        &mut self,
        value: InstId,
        mut visit: impl FnMut(&mut Self, UseId) -> Result<(), IrError>,
    ) -> Result<(), IrError> {
        let snapshot = self.module.uses(value)?.collect::<Vec<_>>();
        for edge in snapshot {
            if self.module.used_value(edge) == Ok(Some(value)) {
                visit(self, edge)?;
            }
        }
        Ok(())
    }

    pub fn replace_operand(
        &mut self,
        use_id: UseId,
        value: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder
                .module
                .replace_builder_operand(use_id, value, &mut builder.undo)
        })
    }

    pub fn get_type(&mut self, op: IrOp, operands: &[Option<InstId>]) -> Result<InstId, IrError> {
        self.create_inst(op, None, operands, &[])
    }

    pub fn get_basic_type(&mut self, base: BaseType) -> Result<InstId, IrError> {
        if matches!(base, BaseType::CountOf | BaseType::CountOfPrimitives) {
            return Err(IrError::InvalidPayload);
        }
        self.get_type(
            IrOp::from_raw(IrOp::FirstBasicType.raw() + base as i32),
            &[],
        )
    }

    pub fn get_bool_value(&mut self, value: bool) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::BoolType, &[])?;
            builder.get_int_value(ty, i64::from(value))
        })
    }

    pub fn get_default_int_value(&mut self, value: i64) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::IntType, &[])?;
            builder.get_int_value(ty, value)
        })
    }

    pub fn get_int_value(&mut self, ty: InstId, value: i64) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder
                .module
                .builder_int_value(ty, value, builder.context, &mut builder.undo)
        })
    }

    pub fn get_float_value(&mut self, ty: InstId, value: f64) -> Result<InstId, IrError> {
        let bits = ir_float_literal_bits(self.module.require(ty)?.op, value);
        self.get_constant(IrOp::FloatLit, Some(ty), InstPayload::Float(bits))
    }

    pub fn get_string_value(&mut self, value: &[u8]) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::StringType, &[])?;
            builder.get_constant(
                IrOp::StringLit,
                Some(ty),
                InstPayload::Bytes(value.to_vec()),
            )
        })
    }

    pub fn get_blob_value(&mut self, value: &[u8]) -> Result<InstId, IrError> {
        self.get_constant(IrOp::BlobLit, None, InstPayload::Bytes(value.to_vec()))
    }

    pub fn get_ptr_value(&mut self, ty: InstId, value: usize) -> Result<InstId, IrError> {
        self.get_pointer_literal(Some(ty), value)
    }

    pub(crate) fn get_pointer_literal(
        &mut self,
        ty: Option<InstId>,
        value: usize,
    ) -> Result<InstId, IrError> {
        self.get_constant(IrOp::PtrLit, ty, InstPayload::Pointer(value))
    }

    pub fn get_null_pointer_value(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.get_pointer_literal(ty, 0)
    }

    pub fn get_void_value(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = match ty {
                Some(ty) => ty,
                None => builder.get_type(IrOp::VoidType, &[])?,
            };
            builder.get_constant(IrOp::VoidLit, Some(ty), InstPayload::None)
        })
    }

    fn get_constant(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        value: InstPayload,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder.module.intern_builder_constant(
                op,
                ty,
                value,
                builder.context,
                &mut builder.undo,
            )
        })
    }

    pub fn get_capability_value(&mut self, caps: &CapabilitySet) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let atom_ty = builder.get_type(IrOp::IntType, &[])?;
            let set_ty = builder.get_type(IrOp::CapabilitySetType, &[])?;
            let mut conjunctions = Vec::new();
            for atoms in caps.atom_sets() {
                let mut args = Vec::new();
                for atom in atoms.iter() {
                    args.push(Some(builder.get_int_value(atom_ty, atom as i64)?));
                }
                conjunctions.push(Some(builder.create_inst(
                    IrOp::CapabilityConjunction,
                    Some(set_ty),
                    &args,
                    &[],
                )?));
            }
            if let [Some(conjunction)] = conjunctions.as_slice() {
                return Ok(*conjunction);
            }
            builder.create_inst(
                IrOp::CapabilityDisjunction,
                Some(set_ty),
                &conjunctions,
                &[],
            )
        })
    }

    pub fn get_rate_qualified_type(
        &mut self,
        rate: InstId,
        ty: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.get_type(IrOp::RateQualifiedType, &[Some(rate), ty.into()])
    }

    pub fn ensure_spec_const_rate(&mut self, ty: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder
                .module
                .ensure_spec_const_rate(ty, builder.context, &mut builder.undo)
        })
    }

    /// Replace the entire type, including any rate, within the current transaction.
    pub fn set_full_type(&mut self, id: InstId, ty: InstId) -> Result<(), IrError> {
        self.transact(|builder| {
            let edge = UseId {
                user: id,
                slot: UseSlot::FullType,
            };
            builder
                .module
                .set_builder_full_type(edge, ty, &mut builder.undo)
        })
    }

    pub fn set_data_type(&mut self, id: InstId, ty: InstId) -> Result<(), IrError> {
        self.transact(|builder| {
            let full_type = match builder.module.rate(id)? {
                Some(rate) => builder.get_rate_qualified_type(rate, ty)?,
                None => ty,
            };
            builder.set_full_type(id, full_type)
        })
    }
}

impl IrModule {
    fn set_builder_full_type(
        &mut self,
        edge: UseId,
        ty: InstId,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let id = edge.user;
        self.require(ty)?;
        let previous = self.use_at(edge)?;
        let was_numbered = self.canonical_value(id)? == Some(id);
        if was_numbered {
            self.remove_numbering_entry(id)?;
            undo.push(GraphUndo::RemovedNumbering(id));
        }
        undo.push(GraphUndo::Use(edge, previous));
        self.init_use(edge, Some(ty))?;
        if was_numbered {
            self.restore_numbered_identity(id, undo)?;
        }
        Ok(())
    }

    fn restore_numbered_identity(
        &mut self,
        id: InstId,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let op = self.require(id)?.op;
        let eligible = get_ir_op_info(op).is_hoistable()
            || op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
            || self.has_spec_const_rate(id)?;
        if eligible && self.canonical_value(id)?.is_none() {
            self.restore_numbering_entry(id);
            undo.push(GraphUndo::AddedNumbering(id));
        }
        Ok(())
    }

    fn create_builder_inst(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        fixed: &[Option<InstId>],
        lists: &[&[Option<InstId>]],
        context: IrBuildContext,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let mut ty = self.resolve_replacement(ty);
        for &id in ty
            .iter()
            .chain(fixed.iter().flatten())
            .chain(lists.iter().flat_map(|args| args.iter().flatten()))
        {
            self.require(id)?;
        }
        let spec = if let Some(ty) = ty {
            self.should_have_spec_const_rate(op, ty, fixed)?
        } else {
            false
        };
        if spec {
            ty = Some(self.ensure_spec_const_rate(ty.unwrap(), context, undo)?);
        }
        let hoistable = spec || get_ir_op_info(op).is_hoistable();
        let mut operands = fixed.to_vec();
        if hoistable
            && op == IrOp::ArrayType
            && let Some(Some(count)) = operands.get(1).copied()
            && let Some(literal) =
                self.match_through_attributed_type(Some(count), |op| op == IrOp::IntLit)?
            && let InstPayload::Integer(value) = literal.payload
        {
            let count_type = self
                .without_rate(literal.full_type())?
                .ok_or(IrError::InvalidPayload)?;
            if self.require(count_type)?.op != IrOp::IntType {
                let int_type =
                    self.intern_hoistable_shape(IrOp::IntType, None, Vec::new(), context, undo)?;
                operands[1] =
                    Some(self.builder_int_value(int_type, value as i64, context, undo)?);
            }
        }
        operands.extend(lists.iter().flat_map(|args| args.iter().copied()));
        for value in &mut operands {
            *value = self.resolve_replacement(*value);
        }
        if hoistable {
            self.intern_hoistable_shape(op, ty, operands, context, undo)
        } else {
            let id = self.allocate_initialized_inst(op, ty, operands, context, true, undo)?;
            #[cfg(feature = "ir-break-alloc")]
            {
                self.inst_mut(id).debug_uid = next_ir_debug_id();
            }
            Ok(id)
        }
    }

    // Keep the numbering key coherent even for direct unsafeSetOperand changes that
    // preserve this instruction's identity instead of merging it with a numbered peer.
    fn rewrite_exact_use(
        &mut self,
        edge: UseId,
        value: Option<InstId>,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<bool, IrError> {
        let id = edge.user;
        if let Some(value) = value {
            self.require(value)?;
        }
        let previous = self.use_at(edge)?;
        if !previous.initialized && matches!(edge.slot, UseSlot::Operand(_)) {
            return Err(IrError::InvalidOperand);
        }
        let was_numbered = self.canonical_value(id)? == Some(id);
        if was_numbered {
            self.remove_numbering_entry(id)?;
            undo.push(GraphUndo::RemovedNumbering(id));
        }
        undo.push(GraphUndo::Use(edge, previous));
        self.init_use(edge, value)?;
        Ok(was_numbered)
    }

    // The builder can change a numbered instruction's operand because it removes the old key
    // and replaces the user's own uses if the new shape already has a representative.
    fn replace_builder_operand(
        &mut self,
        edge: UseId,
        value: Option<InstId>,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let id = edge.user;
        let hoistable = get_ir_op_info(self.require(id)?.op).is_hoistable();
        let attached = self
            .root
            .is_some_and(|root| self.reaches_ancestor(id, root));
        let value = if attached {
            self.resolve_replacement(value)
        } else {
            value
        };
        if hoistable && !attached {
            return Err(IrError::InvalidHoistScope);
        }
        let was_numbered = self.rewrite_exact_use(edge, value, undo)?;
        let existing = self.canonical_value(id)?;
        if hoistable {
            if let Some(existing) = existing {
                self.replace_uses_impl(id, existing, undo)?;
                return Ok(existing);
            }
            self.renumber_hoistable(id, undo)?;
        } else if was_numbered {
            self.restore_numbered_identity(id, undo)?;
        }
        Ok(id)
    }

    fn add_at_builder_location(
        &mut self,
        id: InstId,
        location: InsertLocation,
    ) -> Result<(), IrError> {
        let inst = self.require(id)?;
        if get_ir_op_info(inst.op).is_global() {
            self.place_hoistable(id)
        } else if inst.parent.is_none() {
            self.insert(id, location)
        } else {
            Ok(())
        }
    }

    fn builder_int_value(
        &mut self,
        ty: InstId,
        value: i64,
        context: IrBuildContext,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        let ty_op = self.require(ty)?.op;
        let narrow = match ty_op {
            IrOp::Int8Type => i64::from(value as i8),
            IrOp::Int16Type => i64::from(value as i16),
            IrOp::IntType => i64::from(value as i32),
            IrOp::UInt8Type => i64::from(value as u8),
            IrOp::UInt16Type => i64::from(value as u16),
            IrOp::UIntType => i64::from(value as u32),
            IrOp::BoolType => i64::from(value != 0),
            _ => value,
        };
        let op = if ty_op == IrOp::BoolType {
            IrOp::BoolLit
        } else {
            IrOp::IntLit
        };
        self.intern_builder_constant(
            op,
            Some(ty),
            InstPayload::Integer(narrow as u64),
            context,
            undo,
        )
    }

    fn intern_builder_constant(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        value: InstPayload,
        context: IrBuildContext,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        if let Some(existing) = self.numbered_constant(op, ty, &value) {
            return Ok(existing);
        }
        let actual_type = self.resolve_replacement(ty);
        if actual_type != ty
            && let Some(existing) = self.numbered_constant(op, actual_type, &value)
        {
            return Ok(existing);
        }
        let id =
            self.allocate_initialized_inst(op, actual_type, Vec::new(), context, true, undo)?;
        #[cfg(feature = "ir-break-alloc")]
        {
            self.inst_mut(id).debug_uid = next_ir_debug_id();
        }
        self.set_payload(id, value)?;
        self.place_hoistable(id)?;
        self.add_constant_entry(id)?;
        undo.push(GraphUndo::AddedNumbering(id));
        Ok(id)
    }

    fn ensure_spec_const_rate(
        &mut self,
        ty: InstId,
        context: IrBuildContext,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<InstId, IrError> {
        if self.is_spec_const_rate_type(Some(ty))? {
            return Ok(ty);
        }
        let value_type = self
            .without_rate(Some(ty))?
            .ok_or(IrError::InvalidPayload)?;
        let rate =
            self.intern_hoistable_shape(IrOp::SpecConstRate, None, Vec::new(), context, undo)?;
        self.intern_hoistable_shape(
            IrOp::RateQualifiedType,
            None,
            vec![Some(rate), Some(value_type)],
            context,
            undo,
        )
    }
}

// The literal builder uses these conversions from the inline helpers in core/slang-math.h.
// Float32 NaNs use a bitwise widening so their sign, payload, and signaling bit survive.
fn ir_float_literal_bits(op: IrOp, value: f64) -> u64 {
    match op {
        IrOp::FloatType => widen_f32_bits(narrow_f64_bits(value)),
        IrOp::HalfType => widen_quiet_f32_bits(half_to_f32_bits(f32_bits_to_half(quiet_f32_bits(
            narrow_f64_bits(value),
        )))),
        IrOp::FloatE4M3Type => widen_quiet_f32_bits(fp8_round_trip(
            quiet_f32_bits(narrow_f64_bits(value)),
            Fp8::E4M3,
        )),
        IrOp::FloatE5M2Type => widen_quiet_f32_bits(fp8_round_trip(
            quiet_f32_bits(narrow_f64_bits(value)),
            Fp8::E5M2,
        )),
        IrOp::BFloat16Type => {
            let bits = narrow_f64_bits(value);
            let truncated = if is_f32_nan(bits) {
                (bits | 0x0040_0000) & 0xffff_0000
            } else {
                bits.wrapping_add(0x7fff + ((bits >> 16) & 1)) & 0xffff_0000
            };
            widen_f32_bits(truncated)
        }
        _ => value.to_bits(),
    }
}

fn is_f32_nan(bits: u32) -> bool {
    bits & 0x7fff_ffff > 0x7f80_0000
}

pub(crate) fn narrow_f64_bits(value: f64) -> u32 {
    let bits = value.to_bits();
    if bits & 0x7fff_ffff_ffff_ffff > 0x7ff0_0000_0000_0000 {
        let sign = (bits >> 63) as u32;
        let fraction = ((bits >> 29) & 0x007f_ffff) as u32;
        let fraction = if fraction == 0 { 0x0040_0000 } else { fraction };
        (sign << 31) | 0x7f80_0000 | fraction
    } else {
        (value as f32).to_bits()
    }
}

pub(crate) fn widen_f32_bits(bits: u32) -> u64 {
    if is_f32_nan(bits) {
        let sign = u64::from(bits >> 31);
        let fraction = u64::from(bits & 0x007f_ffff);
        (sign << 63) | 0x7ff0_0000_0000_0000 | (fraction << 29)
    } else {
        f64::from(f32::from_bits(bits)).to_bits()
    }
}

/// Models the ordinary hardware conversion used for the reduced-precision formats.
fn quiet_f32_bits(bits: u32) -> u32 {
    if is_f32_nan(bits) {
        bits | 0x0040_0000
    } else {
        bits
    }
}

fn widen_quiet_f32_bits(bits: u32) -> u64 {
    widen_f32_bits(quiet_f32_bits(bits))
}

fn round_shift_even(bits: u32, shift: u32) -> u32 {
    let truncated = bits >> shift;
    let remainder = bits & ((1 << shift) - 1);
    let halfway = 1 << (shift - 1);
    truncated + u32::from(remainder > halfway || (remainder == halfway && truncated & 1 != 0))
}

fn f32_bits_to_half(bits: u32) -> u16 {
    let sign = (bits >> 16) & 0x8000;
    let exponent = (bits >> 23) & 0xff;
    let fraction = bits & 0x007f_ffff;
    if exponent == 255 {
        return (sign | 0x7c00 | u32::from(fraction != 0)) as u16;
    }
    if exponent > 142 {
        return (sign | 0x7c00) as u16;
    }
    if exponent < 102 {
        return sign as u16;
    }

    let significand = fraction | 0x0080_0000;
    let magnitude = if exponent < 113 {
        round_shift_even(significand, 126 - exponent)
    } else {
        ((exponent - 113) << 10) + round_shift_even(significand, 13)
    };
    (sign | magnitude) as u16
}

fn half_to_f32_bits(input: u16) -> u32 {
    let input = u32::from(input);
    let sign = (input & 0x8000) << 16;
    let shifted = f32::from_bits((input & 0x7fff) << 13);
    let adjusted = shifted * f32::from_bits((127 + (127 - 15)) << 23);
    let mut bits = adjusted.to_bits();
    if adjusted >= f32::from_bits((127 + 16) << 23) {
        bits |= 0x7f80_0000;
    }
    bits | sign
}

#[derive(Clone, Copy)]
enum Fp8 {
    E4M3,
    E5M2,
}

fn fp8_round_trip(bits: u32, format: Fp8) -> u32 {
    let sign = bits & 0x8000_0000;
    let magnitude = bits & 0x7fff_ffff;
    let (fraction_bits, bias, underflow, min_normal, denormal_shift) = match format {
        Fp8::E4M3 => {
            if magnitude > 0x43e0_0000 {
                return sign | 0x7fc0_0000;
            }
            (3, 7, 0x3a80_0000, 0x3c80_0000, 141)
        }
        Fp8::E5M2 => {
            if magnitude >= 0x7f80_0000 {
                return sign | 0x7f80_0000 | (u32::from(magnitude > 0x7f80_0000) << 21);
            }
            (2, 15, 0x3700_0000, 0x3880_0000, 134)
        }
    };
    if magnitude <= underflow {
        return sign;
    }

    let exponent = magnitude >> 23;
    let fraction = magnitude & 0x007f_ffff;
    let fp8 = if magnitude < min_normal {
        round_shift_even(fraction | 0x0080_0000, denormal_shift - exponent)
    } else {
        let rebased = (exponent + bias - 127) << fraction_bits;
        rebased + round_shift_even(fraction, 23 - fraction_bits)
    };
    let exponent = fp8 >> fraction_bits;
    let fraction = fp8 & ((1 << fraction_bits) - 1);
    if matches!(format, Fp8::E5M2) && exponent >= 31 {
        return sign | 0x7f80_0000;
    }
    if exponent == 0 {
        let value =
            f32::from_bits(sign | min_normal) * (fraction as f32 / (1 << fraction_bits) as f32);
        return value.to_bits();
    }
    sign | ((exponent + 127 - bias) << 23) | (fraction << (23 - fraction_bits))
}

impl IrBuilder<'_> {
    pub fn get_any_value_type(&mut self, size: i64) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let uint = builder.get_type(IrOp::UIntType, &[])?;
            let size = builder.get_int_value(uint, size)?;
            builder.get_type(IrOp::AnyValueType, &[Some(size)])
        })
    }

    pub fn get_tuple_type(&mut self, elements: &[InstId]) -> Result<InstId, IrError> {
        let elements: Vec<_> = elements.iter().copied().map(Some).collect();
        self.get_type(IrOp::TupleType, &elements)
    }

    pub fn get_expand_type_or_val(
        &mut self,
        ty: Option<InstId>,
        pattern: InstId,
        captures: &[InstId],
    ) -> Result<InstId, IrError> {
        let args: Vec<_> = std::iter::once(pattern)
            .chain(captures.iter().copied())
            .map(Some)
            .collect();
        self.emit_inst(IrOp::ExpandTypeOrVal, ty, &args)
    }

    pub fn get_ref_param_type(
        &mut self,
        value: impl Into<Option<InstId>>,
        access: AccessQualifier,
        address_space: AddressSpace,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let layout = builder.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            builder.get_pointer_type(
                IrOp::RefParamType,
                value,
                access,
                address_space,
                Some(layout),
            )
        })
    }

    pub fn get_borrow_in_param_type(
        &mut self,
        value: InstId,
        address_space: AddressSpace,
        by_value: bool,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let op = if by_value {
                IrOp::ByValueBorrowInParamType
            } else {
                IrOp::BorrowInParamType
            };
            let layout = builder.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            builder.get_pointer_type(
                op,
                value,
                AccessQualifier::Read,
                address_space,
                Some(layout),
            )
        })
    }

    pub fn get_glsl_output_parameter_group_type(
        &mut self,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.get_type(IrOp::GLSLOutputParameterGroupType, &[Some(element)])
    }

    pub fn get_pointer_type(
        &mut self,
        op: IrOp,
        value: impl Into<Option<InstId>>,
        access: AccessQualifier,
        address_space: AddressSpace,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.get_pointer_type_raw(op, value, access as u64, address_space as u64, layout)
    }

    pub(crate) fn get_pointer_type_raw(
        &mut self,
        op: IrOp,
        value: impl Into<Option<InstId>>,
        access: u64,
        address_space: u64,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let uint64 = builder.get_type(IrOp::UInt64Type, &[])?;
            // The pinned Linux getPtrType call evaluates the address-space
            // argument first. Keep that order for newly hoisted literals.
            let address_space = builder.get_int_value(uint64, address_space as i64)?;
            let access = builder.get_int_value(uint64, access as i64)?;
            builder.get_pointer_type_with_operands(
                op,
                value,
                Some(access),
                Some(address_space),
                layout,
            )
        })
    }

    pub fn get_pointer_type_with_operands(
        &mut self,
        op: IrOp,
        value: impl Into<Option<InstId>>,
        access: Option<InstId>,
        address_space: Option<InstId>,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let count = if address_space.is_none() {
                1
            } else if layout.is_none() {
                3
            } else {
                4
            };
            let layout = match layout {
                Some(layout) => layout,
                None => builder.get_type(IrOp::DefaultBufferLayoutType, &[])?,
            };
            let operands = [value.into(), access, address_space, Some(layout)];
            builder.get_type(op, &operands[..count])
        })
    }

    pub fn get_pointer_type_with_address_space(
        &mut self,
        value: impl Into<Option<InstId>>,
        template: InstId,
    ) -> Result<InstId, IrError> {
        let inst = self.module.require(template)?;
        let op = inst.op;
        let (address, layout) = self.module.pointer_type_address_and_layout(inst)?;
        if address != AddressSpace::Generic as u64 || layout.is_some() {
            let access =
                self.module
                    .integer_operand_or(inst, 1, AccessQualifier::ReadWrite as u64)?;
            self.get_pointer_type_raw(op, value, access, address, layout)
        } else {
            self.get_type(op, &[value.into()])
        }
    }

    /// The generated getArrayType passes lists to createIntrinsicInst.
    /// Only fixed operands (as used by getArrayTypeBase) canonicalize the
    /// count to an Int literal before interning.
    pub fn get_array_type(
        &mut self,
        element: impl Into<Option<InstId>>,
        count: Option<InstId>,
        stride: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let operands = [element.into(), count, stride];
        let len = 2 + usize::from(stride.is_some());
        self.create_inst(IrOp::ArrayType, None, &[], &[&operands[..len]])
    }

    pub fn get_array_type_base(
        &mut self,
        op: IrOp,
        element: impl Into<Option<InstId>>,
        count: Option<InstId>,
        stride: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let (args, count) = if op == IrOp::ArrayType {
            (
                [element.into(), count, stride],
                2 + usize::from(stride.is_some()),
            )
        } else {
            (
                [element.into(), stride, None],
                1 + usize::from(stride.is_some()),
            )
        };
        self.get_type(op, &args[..count])
    }

    pub fn get_vector_type(&mut self, element: InstId, count: i64) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let count = builder.get_default_int_value(count)?;
            builder.get_type(IrOp::VectorType, &[Some(element), Some(count)])
        })
    }

    pub fn get_torch_tensor_type(&mut self, element: InstId) -> Result<InstId, IrError> {
        self.get_type(IrOp::TorchTensorType, &[Some(element)])
    }

    pub fn get_backward_diff_intermediate_context_type(
        &mut self,
        function: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let function = match function {
                Some(function) => function,
                None => builder.get_void_value(None)?,
            };
            builder.get_type(IrOp::BackwardDiffIntermediateContextType, &[Some(function)])
        })
    }

    pub fn get_func_type(
        &mut self,
        result: impl Into<Option<InstId>>,
        params: &[InstId],
        attr: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let params: Vec<_> = params.iter().copied().map(Some).collect();
        self.func_type_from_operands(result.into(), &params, attr)
    }

    pub(crate) fn func_type_from_operands(
        &mut self,
        result: Option<InstId>,
        params: &[Option<InstId>],
        attr: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let result = [result];
        match attr {
            Some(attr) => {
                self.create_inst(IrOp::FuncType, None, &[], &[&result, params, &[Some(attr)]])
            }
            None => self.create_inst(IrOp::FuncType, None, &result, &[params]),
        }
    }

    pub fn get_bind_existentials_type(
        &mut self,
        base: impl Into<Option<InstId>>,
        slots: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let base = base.into();
        self.transact(|builder| {
            if slots.is_empty() {
                return base.ok_or(IrError::InvalidOperand);
            }
            if let Some(base) = base
                && matches!(slots, [_, _, ..])
                && builder
                    .module
                    .match_through_attributed_type(Some(base), |op| op == IrOp::InterfaceType)?
                    .is_some()
            {
                return builder.get_bound_interface_type(base, slots[0], slots[1]);
            }
            let type_kind = builder.get_type(IrOp::TypeKind, &[])?;
            builder.create_inst(
                IrOp::BindExistentialsType,
                Some(type_kind),
                &[base],
                &[slots],
            )
        })
    }

    pub fn get_bound_interface_type(
        &mut self,
        interface: InstId,
        concrete: Option<InstId>,
        witness: Option<InstId>,
    ) -> Result<InstId, IrError> {
        if self
            .module
            .match_through_attributed_type(concrete, |op| op == IrOp::DynamicType)?
            .is_some()
        {
            return Ok(interface);
        }
        self.get_type(
            IrOp::BoundInterfaceType,
            &[Some(interface), concrete, witness],
        )
    }

    pub fn get_conjunction_type(&mut self, types: &[InstId]) -> Result<InstId, IrError> {
        let types: Vec<_> = types.iter().copied().map(Some).collect();
        self.get_type(IrOp::ConjunctionType, &types)
    }

    pub fn get_attributed_type(
        &mut self,
        base: InstId,
        attributes: &[InstId],
    ) -> Result<InstId, IrError> {
        let attributes: Vec<_> = attributes.iter().copied().map(Some).collect();
        self.create_inst(IrOp::AttributedType, None, &[Some(base)], &[&attributes])
    }
}

impl IrModule {
    pub fn pointer_type_qualifiers(
        &self,
        id: InstId,
    ) -> Result<(u64, u64, Option<InstId>), IrError> {
        let inst = self.require(id)?;
        let (address, layout) = self.pointer_type_address_and_layout(inst)?;
        let access = self.pointer_type_access_qualifier(inst)?;
        Ok((access, address, layout))
    }

    pub(crate) fn pointer_type_access_qualifier(&self, inst: &IrInst) -> Result<u64, IrError> {
        self.integer_operand_or(inst, 1, AccessQualifier::ReadWrite as u64)
    }

    pub(crate) fn pointer_type_address_and_layout(
        &self,
        inst: &IrInst,
    ) -> Result<(u64, Option<InstId>), IrError> {
        if !inst.op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase) {
            return Err(IrError::InvalidInstruction);
        }
        let address = self.integer_operand_or(inst, 2, AddressSpace::Generic as u64)?;
        Ok((address, inst.operands().nth(3).flatten()))
    }

    fn integer_operand_or(&self, inst: &IrInst, index: u32, default: u64) -> Result<u64, IrError> {
        if inst.operand_count() > index {
            let operand = inst.operand(index).ok_or(IrError::InvalidOperand)?;
            match self.require(operand)?.payload {
                InstPayload::Integer(value) => Ok(value),
                _ => Err(IrError::InvalidPayload),
            }
        } else {
            Ok(default)
        }
    }

    pub fn function_type_attribute(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        let inst = self.require(id)?;
        if inst.op != IrOp::FuncType {
            return Err(IrError::InvalidInstruction);
        }
        let tail = inst.operands().last().flatten();
        let is_attr = |op: IrOp| op.is_in(IrOp::FirstAttr, IrOp::LastAttr);
        self.match_id_through_attributed_type(tail, is_attr)
    }

    pub fn function_type_params(
        &self,
        id: InstId,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + '_, IrError> {
        let inst = self.require(id)?;
        let len = inst.operands.len();
        let start = len.min(1);
        let attr = self.function_type_attribute(id)?;
        let end = len - usize::from(len > 1 && attr.is_some());
        Ok(inst.operands[start..end].iter().map(|arg| arg.value))
    }
}

impl IrModule {
    pub fn entry_params(
        &self,
        global: InstId,
    ) -> Result<impl Iterator<Item = InstId> + '_, IrError> {
        if !self.require(global)?.op.is_in(
            IrOp::FirstGlobalValueWithParams,
            IrOp::LastGlobalValueWithParams,
        ) {
            return Err(IrError::InvalidInstruction);
        }
        let params = self
            .children(global)?
            .next()
            .map(|block| self.block_params(block))
            .transpose()?;
        Ok(params.into_iter().flatten())
    }

    pub fn function_result_type(&self, function: InstId) -> Result<Option<InstId>, IrError> {
        let ty = self.data_type(function)?.ok_or(IrError::InvalidOperand)?;
        self.function_type_result(ty)
    }

    fn function_type_result(&self, ty: InstId) -> Result<Option<InstId>, IrError> {
        let inst = self.require(ty)?;
        if inst.op != IrOp::FuncType {
            return Err(IrError::InvalidInstruction);
        }
        inst.operands().next().ok_or(IrError::InvalidOperand)
    }

    pub fn function_params(
        &self,
        function: InstId,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + '_, IrError> {
        let ty = self.data_type(function)?.ok_or(IrError::InvalidOperand)?;
        self.function_type_params(ty)
    }
}

impl IrBuilder<'_> {
    pub fn fix_up_func_type(&mut self, function: InstId) -> Result<(), IrError> {
        self.fix_up_func_type_with_result(function, self.module.function_result_type(function)?)
    }

    pub fn fix_up_func_type_with_result(
        &mut self,
        function: InstId,
        result: Option<InstId>,
    ) -> Result<(), IrError> {
        if self.module.require(function)?.op.main_op() != IrOp::Func {
            return Err(IrError::InvalidInstruction);
        }
        let params = self
            .module
            .entry_params(function)?
            .map(|p| self.module.inst(p).unwrap().full_type())
            .collect::<Vec<_>>();
        self.with_fresh_context(|builder| {
            builder.set_insert_location(InsertLocation::Before(function));
            builder.transact(|builder| {
                let ty = builder.func_type_from_operands(result, &params, None)?;
                builder.set_data_type(function, ty)
            })
        })
    }

    pub fn fix_up_debug_func_type(&mut self, function: InstId) -> Result<(), IrError> {
        let module = self.module();
        let Some(decoration) = module.find_decoration(function, IrOp::DebugFuncDecoration)? else {
            return Ok(());
        };
        let ty = module.data_type(function)?;
        let old = module.require(decoration)?.required_operand(0)?;
        let debug = module.require(old)?;
        if debug.op.main_op() != IrOp::DebugFunction {
            return Err(IrError::InvalidInstruction);
        }
        let old_type = module.match_id_through_attributed_type(
            debug.operands().nth(4).ok_or(IrError::InvalidOperand)?,
            is_ir_type_op,
        )?;
        if module.is_type_equal(ty, old_type)? {
            return Ok(());
        }
        let args = [
            debug.operand(0),
            debug.operand(1),
            debug.operand(2),
            debug.operand(3),
        ];
        let parent = debug.operands().nth(5).flatten();
        let decorations = module.decorations(old)?.collect::<Vec<_>>();
        let root = module.root();
        self.with_fresh_context(|builder| {
            builder.set_insert_location(InsertLocation::AtEnd(root));
            builder.transact(|builder| {
                let [name, line, col, file] = args;
                let new = builder.emit_debug_function(name, line, col, file, ty, parent)?;
                for original in decorations {
                    crate::ir_clone::clone_decoration_from(None, None, builder, original, new)?;
                }
                builder.retire_siblings(&[decoration])?;
                builder.add_decoration(function, IrOp::DebugFuncDecoration, &[Some(new)])?;
                Ok(())
            })
        })
    }
    /// Expand a single layer of concrete packs. Symbolic packs remain parameters.
    pub fn maybe_expand_concrete_func_type_packs(
        &mut self,
        function: Option<InstId>,
        ty: InstId,
    ) -> Result<InstId, IrError> {
        let module = self.module();
        let mut params = Vec::new();
        let mut changed = false;
        for param in module.function_type_params(ty)? {
            if let Some(pack) =
                module.match_through_attributed_type(param, |op| op.main_op() == IrOp::TypePack)?
            {
                changed = true;
                params.extend(pack.operands());
            } else {
                params.push(param);
            }
        }
        if !changed {
            return Ok(ty);
        }
        let attr = module.function_type_attribute(ty)?;
        let result = module.function_type_result(ty)?;
        self.transact(|builder| {
            let expanded = builder.func_type_from_operands(result, &params, attr)?;
            if expanded != ty
                && let Some(user) = function
            {
                builder.replace_operand(
                    UseId {
                        user,
                        slot: UseSlot::FullType,
                    },
                    Some(expanded),
                )?;
            }
            Ok(expanded)
        })
    }
}

impl IrBuilder<'_> {
    fn emit_with_basic_result(
        &mut self,
        op: IrOp,
        result: BaseType,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_basic_type(result)?;
            builder.emit_inst(op, Some(ty), args)
        })
    }

    fn emit_void<const N: usize>(
        &mut self,
        op: IrOp,
        args: [InstId; N],
    ) -> Result<InstId, IrError> {
        self.emit_with_basic_result(op, BaseType::Void, &args.map(Some))
    }

    fn emit_void_with_optional_tail<const N: usize>(
        &mut self,
        op: IrOp,
        args: [Option<InstId>; N],
        tail: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let mut args = args.to_vec();
        args.extend(tail.map(Some));
        self.emit_with_basic_result(op, BaseType::Void, &args)
    }

    pub fn emit_get_current_stage(&mut self) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::GetCurrentStage, BaseType::Int, &[])
    }

    pub fn emit_get_value_from_bound_interface(
        &mut self,
        ty: InstId,
        bound_value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::GetValueFromBoundInterface,
            Some(ty),
            &[Some(bound_value)],
        )
    }

    pub fn emit_load_from_uninitialized_memory(
        &mut self,
        ty: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::LoadFromUninitializedMemory, ty.into(), &[])
    }

    pub fn get_poison(&mut self, ty: impl Into<Option<InstId>>) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Poison, ty.into(), &[])
    }

    pub fn emit_byte_address_buffer_store(
        &mut self,
        buffer: InstId,
        offset: InstId,
        alignment: Option<InstId>,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let alignment = match alignment {
                Some(alignment) => alignment,
                None => {
                    let uint = builder.get_basic_type(BaseType::UInt)?;
                    builder.get_int_value(uint, 0)?
                }
            };
            builder.emit_byte_address_buffer_store_with_alignment(
                buffer,
                offset,
                Some(alignment),
                value,
            )
        })
    }

    pub fn emit_byte_address_buffer_store_with_alignment(
        &mut self,
        buffer: InstId,
        offset: InstId,
        alignment: Option<InstId>,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_with_basic_result(
            IrOp::ByteAddressBufferStore,
            BaseType::Void,
            &[Some(buffer), Some(offset), alignment, Some(value)],
        )
    }

    pub fn emit_load_descriptor_from_heap(
        &mut self,
        ty: InstId,
        heap: InstId,
        index: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::SPIRVLoadDescriptorFromHeap,
            Some(ty),
            &[Some(heap), Some(index)],
        )
    }

    pub fn emit_spirv_load_texel_pointer_from_heap(
        &mut self,
        ty: InstId,
        heap: InstId,
        index: InstId,
        texture_type: InstId,
        coordinate: InstId,
        sample_index: InstId,
    ) -> Result<InstId, IrError> {
        let args = [heap, index, texture_type, coordinate, sample_index].map(Some);
        self.emit_inst(IrOp::SPIRVLoadTexelPointerFromHeap, Some(ty), &args)
    }

    pub fn emit_spirv_resource_descriptor_heap(&mut self) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::SPIRVResourceHeap, BaseType::UInt, &[])
    }

    pub fn emit_spirv_sampler_descriptor_heap(&mut self) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::SPIRVSamplerHeap, BaseType::UInt, &[])
    }

    pub fn emit_make_combined_texture_sampler(
        &mut self,
        ty: impl Into<Option<InstId>>,
        texture: impl Into<Option<InstId>>,
        sampler: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::MakeCombinedTextureSampler,
            ty.into(),
            &[texture.into(), sampler.into()],
        )
    }

    pub fn emit_reinterpret(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Reinterpret, Some(ty), &[Some(value)])
    }

    pub fn emit_in_out_implicit_cast(
        &mut self,
        ty: InstId,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::InOutImplicitCast, Some(ty), &[Some(value)])
    }

    pub fn emit_out_implicit_cast(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::OutImplicitCast, Some(ty), &[Some(value)])
    }

    pub fn emit_symbol_alias(&mut self, symbol: InstId) -> Result<InstId, IrError> {
        let full_type = self.module.require(symbol)?.full_type();
        self.emit_inst(IrOp::SymbolAlias, full_type, &[Some(symbol)])
    }

    pub fn fetch_compiler_dictionary_entry(
        &mut self,
        dictionary: InstId,
        translation: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let scope = builder.module.compiler_dictionary_scope(dictionary)?;
            let translation = builder.module.require(translation)?;
            let opcode = translation.op.raw() as u32;
            let mut args: Vec<_> = [Some(scope), None]
                .into_iter()
                .chain(translation.operands())
                .collect();
            let uint = builder.get_basic_type(BaseType::UInt)?;
            // The opcode is a strong operand so the translation remains discoverable after DCE.
            args[1] = Some(builder.get_int_value(uint, i64::from(opcode))?);
            builder.emit_with_basic_result(IrOp::CompilerDictionaryEntry, BaseType::Void, &args)
        })
    }

    pub fn set_compiler_dictionary_entry_value(
        &mut self,
        entry: InstId,
        value: Option<InstId>,
    ) -> Result<(), IrError> {
        if self
            .module
            .compiler_dictionary_entry_value(entry)?
            .is_some()
        {
            return Err(IrError::DuplicateValue);
        }
        self.with_insert_location(InsertLocation::AtEnd(entry), |builder| {
            builder.emit_with_basic_result(IrOp::CompilerDictionaryValue, BaseType::Void, &[value])
        })?;
        Ok(())
    }

    pub fn add_compiler_dictionary_entry(
        &mut self,
        dictionary: InstId,
        translation: InstId,
        result: Option<InstId>,
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            let entry = builder.fetch_compiler_dictionary_entry(dictionary, translation)?;
            builder.set_compiler_dictionary_entry_value(entry, result)
        })
    }

    pub fn try_lookup_compiler_dictionary_value(
        &mut self,
        dictionary: InstId,
        translation: InstId,
    ) -> Result<Option<InstId>, IrError> {
        self.transact(|builder| {
            let entry = builder.fetch_compiler_dictionary_entry(dictionary, translation)?;
            builder.module.compiler_dictionary_entry_value(entry)
        })
    }

    pub fn add_annotation(
        &mut self,
        target: InstId,
        kind: AnnotationKind,
        annotation: InstId,
    ) -> Result<(), IrError> {
        self.add_annotation_raw(target, kind as i32, annotation)
    }

    pub fn add_annotation_raw(
        &mut self,
        target: InstId,
        kind: i32,
        annotation: InstId,
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            let uint = builder.get_basic_type(BaseType::UInt)?;
            let id = builder.get_int_value(uint, i64::from(kind as u32))?;
            builder.emit_void(IrOp::Annotation, [target, id, annotation])?;
            builder.module.annotation_lookup.remove(&(target, kind));
            Ok(())
        })
    }

    pub fn try_lookup_annotation(
        &mut self,
        target: Option<InstId>,
        kind: AnnotationKind,
    ) -> Result<Option<InstId>, IrError> {
        self.try_lookup_annotation_raw(target, kind as i32)
    }

    pub fn try_lookup_annotation_raw(
        &mut self,
        target: Option<InstId>,
        kind: i32,
    ) -> Result<Option<InstId>, IrError> {
        let Some(target) = target else {
            return Ok(None);
        };
        let key = (target, kind);
        self.module.require(target)?;
        if let Some(&cached) = self.module.annotation_lookup.get(&key) {
            let Some(id) = cached else {
                return Ok(None);
            };
            if let Some(annotation) = self.module.inst(id)
                && annotation.parent.is_some()
            {
                return annotation.operands().nth(2).ok_or(IrError::InvalidOperand);
            }
            self.module.annotation_lookup.remove(&key);
        }

        // The use list is newest-first. Searching it preserves the precedence when several
        // annotations with the same kind coexist on an instruction.
        let mut entry = None;
        for edge in self.module.uses(target)? {
            let Some(id) = self
                .module
                .match_id_through_attributed_type(Some(edge.user), |op| op == IrOp::Annotation)?
            else {
                continue;
            };
            let inst = self.module.require(id)?;
            let key_literal = inst.operands().nth(1).flatten();
            let key = self
                .module
                .match_through_attributed_type(key_literal, |op| op == IrOp::IntLit)?;
            let Some(InstPayload::Integer(conformance)) = key.map(IrInst::payload) else {
                return Err(IrError::InvalidPayload);
            };
            if *conformance as i64 == i64::from(kind)
                && inst.operands().next().flatten() == Some(target)
            {
                entry = Some(id);
                break;
            }
        }
        self.module.annotation_lookup.insert(key, entry);
        match entry {
            Some(id) => self
                .module
                .require(id)?
                .operands()
                .nth(2)
                .ok_or(IrError::InvalidOperand),
            None => Ok(None),
        }
    }
}

impl IrModule {
    fn compiler_dictionary_scope(&self, dictionary: InstId) -> Result<InstId, IrError> {
        if self.require(dictionary)?.op != IrOp::CompilerDictionary {
            return Err(IrError::InvalidInstruction);
        }
        for child in self.decorations_and_children(dictionary)? {
            if let Some(scope) = self.match_id_through_attributed_type(Some(child), |op| {
                op == IrOp::CompilerDictionaryScope
            })? {
                return Ok(scope);
            }
        }
        Err(IrError::InvalidOperand)
    }

    pub fn compiler_dictionary_entry_value(
        &self,
        entry: InstId,
    ) -> Result<Option<InstId>, IrError> {
        if self.require(entry)?.op != IrOp::CompilerDictionaryEntry {
            return Err(IrError::InvalidInstruction);
        }
        for child in self.decorations_and_children(entry)? {
            if let Some(inst) = self.match_through_attributed_type(Some(child), |op| {
                op == IrOp::CompilerDictionaryValue
            })? {
                let value = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                // A weak cached value may have been collected and rewritten to poison by DCE.
                if value.is_some_and(|id| self.inst(id).unwrap().op == IrOp::Poison) {
                    continue;
                }
                return Ok(value);
            }
        }
        Ok(None)
    }
}

impl IrBuilder<'_> {
    pub fn emit_debug_source(
        &mut self,
        file_name: &[u8],
        source: &[u8],
        included: bool,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let file = builder.get_string_value(file_name)?;
            let text = builder.get_string_value(source)?;
            let included = builder.get_bool_value(included)?;
            builder.emit_void(IrOp::DebugSource, [file, text, included])
        })
    }

    pub fn emit_debug_build_identifier(
        &mut self,
        identifier: &[u8],
        flags: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let identifier = builder.get_string_value(identifier)?;
            let uint = builder.get_basic_type(BaseType::UInt)?;
            let flags = builder.get_int_value(uint, flags)?;
            builder.emit_void(IrOp::DebugBuildIdentifier, [identifier, flags])
        })
    }

    pub fn emit_debug_compilation_unit(&mut self, source: InstId) -> Result<InstId, IrError> {
        self.emit_void(IrOp::DebugCompilationUnit, [source])
    }

    pub fn emit_debug_line(
        &mut self,
        source: InstId,
        line_start: i64,
        line_end: i64,
        column_start: i64,
        column_end: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let uint = builder.get_basic_type(BaseType::UInt)?;
            let line_start = builder.get_int_value(uint, line_start)?;
            let line_end = builder.get_int_value(uint, line_end)?;
            let column_start = builder.get_int_value(uint, column_start)?;
            let column_end = builder.get_int_value(uint, column_end)?;
            builder.emit_void(
                IrOp::DebugLine,
                [source, line_start, line_end, column_start, column_end],
            )
        })
    }

    pub fn emit_increment_coverage_counter(&mut self) -> Result<InstId, IrError> {
        self.emit_void(IrOp::IncrementCoverageCounter, [])
    }

    pub fn emit_increment_function_coverage_counter(
        &mut self,
        name: &[u8],
        mangled_name: &[u8],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let name = builder.get_string_value(name)?;
            let mangled = builder.get_string_value(mangled_name)?;
            builder.emit_void(IrOp::IncrementFunctionCoverageCounter, [name, mangled])
        })
    }

    pub fn emit_increment_branch_coverage_counter(
        &mut self,
        site_id: i64,
        arm_id: i64,
        arm_kind: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let uint = builder.get_basic_type(BaseType::UInt)?;
            let site = builder.get_int_value(uint, site_id)?;
            let arm = builder.get_int_value(uint, arm_id)?;
            let kind = builder.get_int_value(uint, arm_kind)?;
            builder.emit_void(IrOp::IncrementBranchCoverageCounter, [site, arm, kind])
        })
    }

    pub fn emit_debug_var(
        &mut self,
        ty: InstId,
        source: impl Into<Option<InstId>>,
        line: impl Into<Option<InstId>>,
        column: impl Into<Option<InstId>>,
        scope: InstId,
        argument_index: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.module.require_debug_parent_scope(scope)?;
        self.transact(|builder| {
            let pointer = builder.get_type(IrOp::PtrType, &[Some(ty)])?;
            let args = [
                source.into(),
                line.into(),
                column.into(),
                Some(scope),
                argument_index,
            ];
            let count = 4 + usize::from(argument_index.is_some());
            builder.emit_inst(IrOp::DebugVar, Some(pointer), &args[..count])
        })
    }

    pub fn emit_debug_lexical_block(
        &mut self,
        source: InstId,
        line: InstId,
        column: InstId,
        parent_scope: InstId,
    ) -> Result<InstId, IrError> {
        self.module.require_debug_parent_scope(parent_scope)?;
        self.emit_void(
            IrOp::DebugLexicalBlock,
            [source, line, column, parent_scope],
        )
    }

    pub fn emit_debug_value(
        &mut self,
        variable: InstId,
        value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::DebugValue, BaseType::Void, &[Some(variable), value.into()])
    }

    pub fn emit_debug_declare(
        &mut self,
        variable: InstId,
        address: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::DebugDeclare, [variable, address])
    }

    pub fn emit_debug_inlined_at(
        &mut self,
        line: InstId,
        column: InstId,
        file: InstId,
        function: InstId,
        outer_inlined_at: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_void_with_optional_tail(
            IrOp::DebugInlinedAt,
            [line, column, file, function].map(Some),
            outer_inlined_at,
        )
    }

    pub fn emit_debug_function(
        &mut self,
        name: impl Into<Option<InstId>>,
        line: impl Into<Option<InstId>>,
        column: impl Into<Option<InstId>>,
        file: impl Into<Option<InstId>>,
        debug_type: impl Into<Option<InstId>>,
        parent_scope: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_void_with_optional_tail(
            IrOp::DebugFunction,
            [
                name.into(),
                line.into(),
                column.into(),
                file.into(),
                debug_type.into(),
            ],
            parent_scope,
        )
    }

    pub fn emit_debug_inlined_variable(
        &mut self,
        variable: InstId,
        inlined_at: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::DebugInlinedVariable, [variable, inlined_at])
    }

    pub fn emit_debug_scope(
        &mut self,
        scope: InstId,
        inlined_at: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_void_with_optional_tail(IrOp::DebugScope, [Some(scope)], inlined_at)
    }

    pub fn emit_debug_no_scope(&mut self) -> Result<InstId, IrError> {
        self.emit_void(IrOp::DebugNoScope, [])
    }
}

impl IrModule {
    fn require_debug_parent_scope(&self, id: InstId) -> Result<(), IrError> {
        self.match_through_attributed_type(Some(id), |op| {
            matches!(op, IrOp::DebugFunction | IrOp::DebugLexicalBlock)
        })?
        .ok_or(IrError::InvalidOperand)?;
        Ok(())
    }
}

impl IrBuilder<'_> {
    pub fn emit_live_range_start(&mut self, referenced: InstId) -> Result<InstId, IrError> {
        self.emit_void(IrOp::LiveRangeStart, [referenced])
    }

    pub fn emit_live_range_end(&mut self, referenced: InstId) -> Result<InstId, IrError> {
        self.emit_void(IrOp::LiveRangeEnd, [referenced])
    }

    pub fn emit_extract_existential_value(
        &mut self,
        ty: InstId,
        existential: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::ExtractExistentialValue,
            Some(ty),
            &[Some(existential)],
        )
    }

    pub fn emit_is_null_existential(&mut self, existential: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(
            IrOp::IsNullExistential,
            BaseType::Bool,
            &[Some(existential)],
        )
    }

    pub fn emit_extract_existential_type(
        &mut self,
        existential: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let kind = builder.get_type(IrOp::TypeKind, &[])?;
            builder.emit_inst(
                IrOp::ExtractExistentialType,
                Some(kind),
                &[Some(existential)],
            )
        })
    }

    pub fn emit_extract_existential_witness_table(
        &mut self,
        existential: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let value_type = builder.module.data_type(existential)?;
            let witness_type = builder.get_type(IrOp::WitnessTableType, &[value_type])?;
            builder.emit_inst(
                IrOp::ExtractExistentialWitnessTable,
                Some(witness_type),
                &[Some(existential)],
            )
        })
    }

    pub fn emit_forward_differentiate(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ForwardDifferentiate, ty, &[Some(function)])
    }

    pub fn emit_detach_derivative(
        &mut self,
        ty: Option<InstId>,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DetachDerivative, ty, &[Some(value)])
    }

    pub fn emit_backward_differentiate(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BackwardDifferentiate, ty, &[Some(function)])
    }

    pub fn emit_dispatch_kernel(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
        group_size: InstId,
        dispatch_size: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let mut args = [function, group_size, dispatch_size].map(Some).to_vec();
        args.extend_from_slice(arguments);
        self.emit_inst(IrOp::DispatchKernel, ty, &args)
    }

    pub fn emit_cuda_kernel_launch(
        &mut self,
        function: InstId,
        grid_dimensions: InstId,
        block_dimensions: InstId,
        arguments: InstId,
        stream: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let args = [
            Some(function),
            Some(grid_dimensions),
            Some(block_dimensions),
            Some(arguments),
            stream,
        ];
        self.emit_with_basic_result(IrOp::CudaKernelLaunch, BaseType::Void, &args)
    }

    pub fn emit_get_torch_cuda_stream(&mut self) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let void = builder.get_basic_type(BaseType::Void)?;
            let stream = builder.get_type(IrOp::PtrType, &[Some(void)])?;
            builder.emit_inst(IrOp::TorchGetCudaStream, Some(stream), &[])
        })
    }

    pub fn emit_backward_differentiate_primal(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BackwardDifferentiatePrimal, ty, &[Some(function)])
    }

    pub fn emit_backward_differentiate_propagate(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BackwardDifferentiatePropagate, ty, &[Some(function)])
    }

    pub fn emit_forward_differentiate_propagate(
        &mut self,
        ty: Option<InstId>,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ForwardDifferentiatePropagate, ty, &[Some(function)])
    }

    pub fn emit_make_differential_value_pair(
        &mut self,
        pair_type: InstId,
        primal: InstId,
        differential: InstId,
    ) -> Result<InstId, IrError> {
        let primal_loc = self.module.require(primal)?.source_loc;
        let pair = self.emit_inst(
            IrOp::MakeDifferentialPair,
            Some(pair_type),
            &[Some(primal), Some(differential)],
        )?;
        self.module.set_source_loc(pair, primal_loc)?;
        Ok(pair)
    }

    pub fn emit_make_differential_ptr_pair(
        &mut self,
        pair_type: InstId,
        primal: InstId,
        differential: InstId,
    ) -> Result<InstId, IrError> {
        let pair = self
            .module
            .match_through_attributed_type(Some(pair_type), |op| {
                op == IrOp::DifferentialPtrPairType
            })?
            .ok_or(IrError::InvalidPayload)?;
        if pair.operands().next().flatten().is_none() {
            return Err(IrError::InvalidOperand);
        }
        self.emit_inst(
            IrOp::MakeDifferentialPtrPair,
            Some(pair_type),
            &[Some(primal), Some(differential)],
        )
    }

    pub fn emit_make_differential_pair(
        &mut self,
        pair_type: InstId,
        primal: InstId,
        differential: InstId,
    ) -> Result<InstId, IrError> {
        match self.module.differential_pair_type(Some(pair_type))?.op {
            IrOp::DifferentialPairType => {
                self.emit_make_differential_value_pair(pair_type, primal, differential)
            }
            IrOp::DifferentialPtrPairType => {
                let primal_base = self
                    .module
                    .match_through_attributed_type(Some(primal), |op| {
                        op == IrOp::DifferentialPtrPairGetPrimal
                    })?
                    .and_then(|projection| projection.operands().next().flatten());
                if let Some(base) = primal_base
                    && let Some(projection) = self
                        .module
                        .match_through_attributed_type(Some(differential), |op| {
                            op == IrOp::DifferentialPtrPairGetDifferential
                        })?
                    && projection.operands().next().flatten() == Some(base)
                {
                    return Ok(base);
                }
                self.emit_make_differential_ptr_pair(pair_type, primal, differential)
            }
            _ => unreachable!("differential pair opcode was checked"),
        }
    }

    pub fn emit_differential_pair_get_differential(
        &mut self,
        result: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        let data_type = self.module.data_type(pair)?;
        let pair_type = self.module.differential_pair_type(data_type)?;
        let op = if pair_type.op == IrOp::DifferentialPairType {
            IrOp::DifferentialPairGetDifferential
        } else {
            IrOp::DifferentialPtrPairGetDifferential
        };
        self.emit_inst(op, result, &[Some(pair)])
    }

    pub fn emit_differential_pair_get_primal(
        &mut self,
        result: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        let data_type = self.module.data_type(pair)?;
        let pair_type = self.module.differential_pair_type(data_type)?;
        let op = if pair_type.op == IrOp::DifferentialPairType {
            IrOp::DifferentialPairGetPrimal
        } else {
            IrOp::DifferentialPtrPairGetPrimal
        };
        let result = match result {
            Some(result) => Some(result),
            None => self
                .module
                .require(data_type.expect("matched differential pair type"))?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?,
        };
        self.emit_inst(op, result, &[Some(pair)])
    }

    pub fn emit_specialize(
        &mut self,
        ty: Option<InstId>,
        generic: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let returned = self.module.innermost_generic_return_value(Some(generic))?;
        let args = [Some(generic)];
        if self
            .module
            .match_through_attributed_type(returned, |op| op == IrOp::WitnessTable)?
            .is_some()
        {
            self.create_inst(IrOp::Specialize, ty, &args, &[arguments])
        } else {
            self.emit_with_operand_lists(IrOp::Specialize, ty, &args, &[arguments])
        }
    }

    pub fn emit_expand(
        &mut self,
        ty: Option<InstId>,
        captured: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Expand, ty, captured)
    }

    pub fn emit_each(
        &mut self,
        ty: Option<InstId>,
        base: InstId,
        index: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let args = [Some(base), index];
        self.emit_inst(IrOp::Each, ty, &args[..1 + usize::from(index.is_some())])
    }

    pub fn emit_pack_branch(
        &mut self,
        ty: Option<InstId>,
        pack: InstId,
        if_empty: InstId,
        if_nonempty: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::PackBranch,
            ty,
            &[Some(pack), Some(if_empty), Some(if_nonempty)],
        )
    }

    pub fn emit_lookup_interface_method(
        &mut self,
        ty: Option<InstId>,
        witness: InstId,
        method: InstId,
    ) -> Result<InstId, IrError> {
        if self.module.require(witness)?.op == IrOp::StructKey {
            return Err(IrError::InvalidOperand);
        }
        self.create_inst(
            IrOp::LookupWitnessMethod,
            ty,
            &[Some(witness), Some(method)],
            &[],
        )
    }

    pub fn emit_get_sequential_id(&mut self, rtti_object: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::GetSequentialID, BaseType::UInt, &[Some(rtti_object)])
    }

    pub fn emit_bitfield_extract(
        &mut self,
        ty: InstId,
        value: InstId,
        offset: InstId,
        width: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::BitfieldExtract,
            Some(ty),
            &[Some(value), Some(offset), Some(width)],
        )
    }

    pub fn emit_bitfield_insert(
        &mut self,
        ty: InstId,
        base: InstId,
        value: InstId,
        offset: InstId,
        width: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::BitfieldInsert,
            Some(ty),
            &[Some(base), Some(value), Some(offset), Some(width)],
        )
    }

    pub fn emit_alloca(
        &mut self,
        ty: Option<InstId>,
        rtti_pointer: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Alloca, ty, &[Some(rtti_pointer)])
    }

    pub fn emit_global_value_ref(&mut self, global: InstId) -> Result<InstId, IrError> {
        let ty = self.module.require(global)?.full_type();
        self.emit_inst(IrOp::GlobalValueRef, ty, &[Some(global)])
    }

    pub fn emit_pack_any_value(
        &mut self,
        ty: InstId,
        value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::PackAnyValue, Some(ty), &[value.into()])
    }

    pub fn emit_unpack_any_value(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::UnpackAnyValue, Some(ty), &[Some(value)])
    }

    pub fn emit_call(
        &mut self,
        ty: Option<InstId>,
        callee: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(IrOp::Call, ty, &[Some(callee)], &[arguments])
    }

    pub fn emit_try_call(
        &mut self,
        ty: Option<InstId>,
        on_success: InstId,
        on_failure: InstId,
        callee: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let fixed = [on_success, on_failure, callee].map(Some);
        self.emit_with_operand_lists(IrOp::TryCall, ty, &fixed, &[arguments])
    }
}

impl IrModule {
    fn differential_pair_type(&self, id: Option<InstId>) -> Result<&IrInst, IrError> {
        self.match_through_attributed_type(id, |op| {
            matches!(
                op,
                IrOp::DifferentialPairType | IrOp::DifferentialPtrPairType
            )
        })?
        .ok_or(IrError::InvalidPayload)
    }

    /// Resolve a global function or the direct function result of a single
    /// generic. These passes do not descend through nested generic results.
    pub(crate) fn global_function_or_generic_result(
        &self,
        global: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let candidate = if let Some(generic) =
            self.match_id_through_attributed_type(Some(global), |op| op.main_op() == IrOp::Generic)?
        {
            self.generic_return_value(generic)?
        } else {
            Some(global)
        };
        self.match_id_through_attributed_type(candidate, |op| op.main_op() == IrOp::Func)
    }

    pub(crate) fn generic_return_inst(&self, generic: InstId) -> Result<Option<&IrInst>, IrError> {
        let inst = self
            .match_through_attributed_type(Some(generic), |op| op.main_op() == IrOp::Generic)?
            .ok_or(IrError::InvalidInstruction)?;
        let Some(block) = inst.last_child else {
            return Ok(None);
        };
        let block = self.require(block)?;
        if block.is_decoration() {
            return Ok(None);
        }
        if block.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidOperand);
        }
        self.match_through_attributed_type(block.last_child, |op| op.main_op() == IrOp::Return)
    }

    pub fn generic_return_value(&self, generic: InstId) -> Result<Option<InstId>, IrError> {
        let Some(ret) = self.generic_return_inst(generic)? else {
            return Ok(None);
        };
        ret.operands().next().ok_or(IrError::InvalidOperand)
    }

    pub fn innermost_generic_return_value(
        &self,
        mut value: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        if self
            .match_through_attributed_type(value, |op| op == IrOp::Generic)?
            .is_none()
        {
            return Ok(None);
        }
        let mut visited = HashSet::new();
        while let Some(id) = value {
            if self
                .match_through_attributed_type(Some(id), |op| op == IrOp::Generic)?
                .is_none()
            {
                break;
            }
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency);
            }
            value = self.generic_return_value(id)?;
        }
        Ok(value)
    }
}

impl IrBuilder<'_> {
    pub fn emit_default_construct_raw(&mut self, ty: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DefaultConstruct, Some(ty), &[])
    }

    pub fn emit_default_construct(
        &mut self,
        ty: InstId,
        allow_deferred: bool,
    ) -> Result<Option<InstId>, IrError> {
        self.transact(|builder| builder.default_construct(ty, allow_deferred, &mut HashSet::new()))
    }

    fn default_construct(
        &mut self,
        ty: InstId,
        allow_deferred: bool,
        active: &mut HashSet<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let actual = self.module.unqualified_data_type(ty)?;
        if !active.insert(actual) {
            return Err(IrError::CyclicDependency);
        }
        let result = self.default_construct_for_type(ty, actual, allow_deferred, active);
        active.remove(&actual);
        result
    }

    fn default_construct_for_type(
        &mut self,
        ty: InstId,
        actual: InstId,
        allow_deferred: bool,
        active: &mut HashSet<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let inst = self.module.require(actual)?;
        let value = match inst.op {
            IrOp::Int8Type
            | IrOp::Int16Type
            | IrOp::IntType
            | IrOp::IntPtrType
            | IrOp::Int64Type
            | IrOp::UInt8Type
            | IrOp::UInt16Type
            | IrOp::UIntType
            | IrOp::UIntPtrType
            | IrOp::UInt64Type
            | IrOp::CharType => self.get_int_value(ty, 0)?,
            IrOp::BoolType => self.get_bool_value(false)?,
            IrOp::FloatType
            | IrOp::HalfType
            | IrOp::DoubleType
            | IrOp::FloatE4M3Type
            | IrOp::FloatE5M2Type
            | IrOp::BFloat16Type => self.get_float_value(ty, 0.0)?,
            IrOp::VoidType => self.get_void_value(None)?,
            IrOp::StringType => self.get_string_value(&[])?,
            IrOp::PtrType
            | IrOp::BorrowInOutParamType
            | IrOp::OutParamType
            | IrOp::RawPointerType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::ByValueBorrowInParamType
            | IrOp::ComPtrType
            | IrOp::NativePtrType
            | IrOp::NativeStringType => self.get_ptr_value(ty, 0)?,
            IrOp::OptionalType => self.emit_make_optional_none(ty)?,
            IrOp::TupleType | IrOp::StructType => {
                let (constructor, types) = if inst.op == IrOp::TupleType {
                    let mut types = Vec::new();
                    for element in inst.operands() {
                        if self
                            .module
                            .match_through_attributed_type(element, |op| {
                                op.is_in(IrOp::FirstAttr, IrOp::LastAttr)
                            })?
                            .is_some()
                        {
                            break;
                        }
                        types.push(element.ok_or(IrError::InvalidOperand)?);
                    }
                    (IrOp::MakeTuple, types)
                } else {
                    let mut types = Vec::new();
                    for field in self.module.children(actual)? {
                        if let Some(field) = self
                            .module
                            .match_through_attributed_type(Some(field), |op| {
                                op == IrOp::StructField
                            })?
                        {
                            types.push(
                                field
                                    .operands()
                                    .nth(1)
                                    .flatten()
                                    .ok_or(IrError::InvalidOperand)?,
                            );
                        }
                    }
                    (IrOp::MakeStruct, types)
                };
                let mut elements = Vec::with_capacity(types.len());
                for ty in types {
                    let Some(element) = self.default_construct(ty, allow_deferred, active)? else {
                        return Ok(None);
                    };
                    elements.push(Some(element));
                }
                self.emit_inst(constructor, Some(ty), &elements)?
            }
            IrOp::ArrayType | IrOp::CoopVectorType => {
                let constructor = if inst.op == IrOp::ArrayType {
                    IrOp::MakeArray
                } else {
                    IrOp::MakeCoopVector
                };
                let count = inst.operands().nth(1).flatten();
                let Some(length) = self.module.int_literal_value(count)? else {
                    return self.defer_default_construction(ty, allow_deferred);
                };
                let element_type = inst
                    .operands()
                    .next()
                    .flatten()
                    .ok_or(IrError::InvalidOperand)?;
                let Some(element) = self.default_construct(element_type, allow_deferred, active)?
                else {
                    return Ok(None);
                };
                // Avoid materializing an enormous argument list in the IR.
                if length > 4096 {
                    return self.defer_default_construction(ty, allow_deferred);
                }
                self.emit_inst(
                    constructor,
                    Some(ty),
                    &vec![Some(element); length.max(0) as usize],
                )?
            }
            IrOp::VectorType | IrOp::MatrixType | IrOp::CoopMatrixType => {
                let constructor = match inst.op {
                    IrOp::VectorType => IrOp::MakeVectorFromScalar,
                    IrOp::MatrixType => IrOp::MakeMatrixFromScalar,
                    _ => IrOp::MakeCoopMatrixFromScalar,
                };
                let element_type = inst
                    .operands()
                    .next()
                    .flatten()
                    .ok_or(IrError::InvalidOperand)?;
                let element = self.default_construct(element_type, allow_deferred, active)?;
                if element.is_none() && constructor != IrOp::MakeCoopMatrixFromScalar {
                    return Ok(None);
                }
                self.emit_inst(constructor, Some(ty), &[element])?
            }
            _ => return self.defer_default_construction(ty, allow_deferred),
        };
        Ok(Some(value))
    }

    fn defer_default_construction(
        &mut self,
        ty: InstId,
        allow_deferred: bool,
    ) -> Result<Option<InstId>, IrError> {
        if allow_deferred {
            self.emit_default_construct_raw(ty).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn emit_embedded_downstream_ir(
        &mut self,
        target: i32,
        bytes: &[u8],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let target = builder.get_default_int_value(i64::from(target))?;
            let blob = builder.get_blob_value(bytes)?;
            builder.emit_void(IrOp::EmbeddedDownstreamIR, [target, blob])
        })
    }
}

impl IrModule {
    fn unqualified_data_type(&self, id: InstId) -> Result<InstId, IrError> {
        self.unwrap_attributed_type(Some(id))?
            .ok_or(IrError::InvalidOperand)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TypeCastStyle {
    Int,
    Float,
    Bool,
    Pointer,
    Enum,
    Void,
    Unknown,
}

const CAST_OPS: [[[IrOp; 2]; 5]; 5] = {
    use crate::ir_insts_info::IrOp as Op;
    [
        [
            [Op::IntCast, Op::Nop],
            [Op::CastIntToFloat, Op::Nop],
            [Op::IntCast, Op::Nop],
            [Op::CastIntToPtr, Op::Nop],
            [Op::CastIntToEnum, Op::Nop],
        ],
        [
            [Op::CastFloatToInt, Op::Nop],
            [Op::FloatCast, Op::Nop],
            [Op::Neq, Op::Nop],
            [Op::CastFloatToInt, Op::CastIntToPtr],
            [Op::CastFloatToInt, Op::CastIntToEnum],
        ],
        [
            [Op::IntCast, Op::Nop],
            [Op::CastIntToFloat, Op::Nop],
            [Op::Nop, Op::Nop],
            [Op::CastIntToPtr, Op::Nop],
            [Op::CastIntToEnum, Op::Nop],
        ],
        [
            [Op::CastPtrToInt, Op::Nop],
            [Op::CastPtrToInt, Op::CastIntToFloat],
            [Op::CastPtrToBool, Op::Nop],
            [Op::BitCast, Op::Nop],
            [Op::CastPtrToInt, Op::CastIntToEnum],
        ],
        [
            [Op::CastEnumToInt, Op::Nop],
            [Op::CastEnumToInt, Op::CastIntToFloat],
            [Op::CastEnumToInt, Op::IntCast],
            [Op::CastEnumToInt, Op::CastIntToPtr],
            [Op::EnumCast, Op::Nop],
        ],
    ]
};

fn constexpr_cast_op(op: IrOp) -> IrOp {
    match op {
        IrOp::Nop => IrOp::Nop,
        IrOp::IntCast => IrOp::ConstexprIntCast,
        IrOp::FloatCast => IrOp::ConstexprFloatCast,
        IrOp::CastIntToFloat => IrOp::ConstexprCastIntToFloat,
        IrOp::CastFloatToInt => IrOp::ConstexprCastFloatToInt,
        IrOp::Neq => IrOp::ConstexprNeq,
        IrOp::CastIntToEnum => IrOp::ConstexprCastIntToEnum,
        IrOp::CastEnumToInt => IrOp::ConstexprCastEnumToInt,
        IrOp::EnumCast => IrOp::ConstexprEnumCast,
        _ => unreachable!("only scalar value casts are supported in constexpr expressions"),
    }
}

pub fn is_nominal_op(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::StructType
            | IrOp::ClassType
            | IrOp::GLSLShaderStorageBufferType
            | IrOp::InterfaceType
            | IrOp::Generic
            | IrOp::Param
    )
}

impl IrModule {
    /// Compares structural types independently of placement and full type. Nominal definitions
    /// retain their identity even when their opcode and operands match.
    pub fn is_type_equal(&self, a: Option<InstId>, b: Option<InstId>) -> Result<bool, IrError> {
        enum Compare {
            Enter(Option<InstId>, Option<InstId>),
            Exit((InstId, InstId)),
        }
        let mut active = HashSet::new();
        let mut equal = HashSet::new();
        let mut work = vec![Compare::Enter(a, b)];
        while let Some(item) = work.pop() {
            let (left, right) = match item {
                Compare::Exit(pair) => {
                    active.remove(&pair);
                    equal.insert(pair);
                    continue;
                }
                Compare::Enter(left, right) => (left, right),
            };
            if left == right {
                continue;
            }
            let (Some(left), Some(right)) = (left, right) else {
                return Ok(false);
            };
            let pair = (left, right);
            if equal.contains(&pair) {
                continue;
            }
            let a = self.require(left)?;
            let b = self.require(right)?;
            let opcode = a.op.main_op();
            if opcode != b.op.main_op() || is_nominal_op(opcode) {
                return Ok(false);
            }
            if opcode.is_in(IrOp::FirstBasicType, IrOp::LastBasicType) {
                continue;
            }
            if !active.insert(pair) {
                return Err(IrError::CyclicDependency);
            }
            work.push(Compare::Exit(pair));
            if opcode.is_in(IrOp::FirstConstant, IrOp::LastConstant) {
                if !a.is_value_equal(b) {
                    return Ok(false);
                }
                work.push(Compare::Enter(a.full_type(), b.full_type()));
            } else if is_ir_type_op(opcode) || opcode == IrOp::LookupWitnessMethod {
                if a.operand_count() != b.operand_count() {
                    return Ok(false);
                }
                work.extend(
                    a.operands()
                        .zip(b.operands())
                        .rev()
                        .map(|(a, b)| Compare::Enter(a, b)),
                );
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn cast_style(&self, ty: InstId) -> Result<TypeCastStyle, IrError> {
        let mut current = ty;
        let mut visited = HashSet::new();
        loop {
            let actual = self.unqualified_data_type(current)?;
            let inst = self.require(actual)?;
            if matches!(inst.op.main_op(), IrOp::VectorType | IrOp::MatrixType) {
                if !visited.insert(actual) {
                    return Err(IrError::CyclicDependency);
                }
                current = inst
                    .operands()
                    .next()
                    .flatten()
                    .ok_or(IrError::InvalidOperand)?;
                continue;
            }
            let normalized = get_type_style(inst.op);
            let style = if normalized == IrOp::INVALID {
                inst.op
            } else {
                normalized
            };
            return Ok(match style {
                IrOp::IntType => TypeCastStyle::Int,
                IrOp::FloatType => TypeCastStyle::Float,
                IrOp::BoolType => TypeCastStyle::Bool,
                IrOp::PtrType
                | IrOp::BorrowInOutParamType
                | IrOp::OutParamType
                | IrOp::RawPointerType
                | IrOp::RefParamType
                | IrOp::BorrowInParamType
                | IrOp::ByValueBorrowInParamType => TypeCastStyle::Pointer,
                IrOp::EnumType => TypeCastStyle::Enum,
                IrOp::VoidType => TypeCastStyle::Void,
                _ => TypeCastStyle::Unknown,
            });
        }
    }
}

impl IrBuilder<'_> {
    pub fn emit_cast(
        &mut self,
        ty: InstId,
        value: InstId,
        permit_builtin_cast: bool,
    ) -> Result<Option<InstId>, IrError> {
        self.transact(|builder| builder.emit_numeric_cast(ty, value, permit_builtin_cast, false))
    }

    pub fn emit_constexpr_cast(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder
                .emit_numeric_cast(ty, value, true, true)?
                .ok_or(IrError::InvalidPayload)
        })
    }

    fn emit_numeric_cast(
        &mut self,
        ty: InstId,
        value: InstId,
        permit_builtin_cast: bool,
        prefer_constexpr: bool,
    ) -> Result<Option<InstId>, IrError> {
        let source_type = self
            .module
            .data_type(value)?
            .ok_or(IrError::InvalidPayload)?;
        if self.module.is_type_equal(Some(ty), Some(source_type))? {
            return Ok(Some(value));
        }
        let to = self.module.cast_style(ty)?;
        let from = self.module.cast_style(source_type)?;
        if from == TypeCastStyle::Void {
            return Err(IrError::InvalidPayload);
        }
        if to == TypeCastStyle::Void {
            return self.get_void_value(None).map(Some);
        }
        if to == TypeCastStyle::Unknown || from == TypeCastStyle::Unknown {
            return if permit_builtin_cast {
                self.emit_inst(IrOp::BuiltinCast, Some(ty), &[Some(value)])
                    .map(Some)
            } else {
                Ok(None)
            };
        }

        let constexpr =
            prefer_constexpr && from != TypeCastStyle::Pointer && to != TypeCastStyle::Pointer;
        let [first, second] = CAST_OPS[from as usize][to as usize];
        if first == IrOp::Nop {
            return Ok(Some(value));
        }
        let [first, second] = if constexpr {
            [constexpr_cast_op(first), constexpr_cast_op(second)]
        } else {
            [first, second]
        };
        if first == IrOp::Neq {
            let zero = self.emit_default_construct(source_type, true)?;
            return self
                .emit_inst(first, Some(ty), &[Some(value), zero])
                .map(Some);
        }
        if second == IrOp::Nop {
            return self.emit_inst(first, Some(ty), &[Some(value)]).map(Some);
        }

        let intermediate = self.cast_intermediate_type(ty, to)?;
        let result = self.emit_inst(first, Some(intermediate), &[Some(value)])?;
        self.emit_inst(second, Some(ty), &[Some(result)]).map(Some)
    }

    fn cast_intermediate_type(
        &mut self,
        ty: InstId,
        style: TypeCastStyle,
    ) -> Result<InstId, IrError> {
        let base = self.get_basic_type(if style == TypeCastStyle::Bool {
            BaseType::Int
        } else {
            BaseType::UInt64
        })?;
        let Some(composite) = self.module.match_through_attributed_type(Some(ty), |op| {
            matches!(op.main_op(), IrOp::VectorType | IrOp::MatrixType)
        })?
        else {
            return Ok(base);
        };
        let op = composite.op.main_op();
        let operands = std::iter::once(Some(base))
            .chain(composite.operands().skip(1))
            .collect::<Vec<_>>();
        self.get_type(op, &operands)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct VectorShape {
    ty: InstId,
    pub(crate) element: InstId,
    pub(crate) count: Option<InstId>,
}

impl IrModule {
    pub(crate) fn vector_shape(&self, ty: Option<InstId>) -> Result<Option<VectorShape>, IrError> {
        let Some(ty) =
            self.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::VectorType)?
        else {
            return Ok(None);
        };
        let inst = self.require(ty)?;
        let mut operands = inst.operands();
        let element = operands.next().flatten().ok_or(IrError::InvalidOperand)?;
        let count = operands.next().ok_or(IrError::InvalidOperand)?;
        Ok(Some(VectorShape { ty, element, count }))
    }

    /// Decode a literal or enum opcode, including a global value reference.
    /// The truncate pseudo-instruction has no opcode word.
    pub(crate) fn spirv_assembly_opcode_word(&self, id: InstId) -> Result<Option<u32>, IrError> {
        let mut opcode = self.require(id)?.checked_operand(0)?;
        if let Some(global) =
            self.match_through_attributed_type(opcode, |op| op.main_op() == IrOp::GlobalValueRef)?
        {
            opcode = global.checked_operand(0)?;
        }
        let operand = self
            .match_through_attributed_type(opcode, |op| {
                matches!(
                    op.main_op(),
                    IrOp::SPIRVAsmOperandEnum
                        | IrOp::SPIRVAsmOperandLiteral
                        | IrOp::SPIRVAsmOperandTruncate
                )
            })?
            .ok_or(IrError::InvalidOperand)?;
        if operand.op() == IrOp::SPIRVAsmOperandTruncate {
            return Ok(None);
        }
        let word = self
            .int_literal_value(operand.checked_operand(0)?)?
            .ok_or(IrError::InvalidOperand)? as u32;
        Ok(Some(word))
    }

    pub(crate) fn int_literal_value(&self, id: Option<InstId>) -> Result<Option<i64>, IrError> {
        let literal = self.match_through_attributed_type(id, |op| op.main_op() == IrOp::IntLit)?;
        match literal.map(IrInst::payload) {
            Some(InstPayload::Integer(value)) => Ok(Some(*value as i64)),
            Some(_) => Err(IrError::InvalidPayload),
            None => Ok(None),
        }
    }
}

impl IrBuilder<'_> {
    pub fn emit_swizzle(
        &mut self,
        ty: InstId,
        base: InstId,
        indices: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(IrOp::Swizzle, Some(ty), &[Some(base)], &[indices])
    }

    pub fn emit_swizzle_indices(
        &mut self,
        ty: InstId,
        base: InstId,
        indices: &[u64],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let indices = builder.swizzle_index_literals(indices.iter().copied())?;
            builder.emit_swizzle(ty, base, &indices)
        })
    }

    fn swizzle_index_literals(
        &mut self,
        indices: impl IntoIterator<Item = u64>,
    ) -> Result<Vec<Option<InstId>>, IrError> {
        let int = self.get_basic_type(BaseType::Int)?;
        indices
            .into_iter()
            .map(|index| self.get_int_value(int, index as i64).map(Some))
            .collect()
    }

    pub fn emit_vector_reshape(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| builder.vector_reshape(ty, value))
    }

    fn vector_reshape(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        let target = self.module.vector_shape(Some(ty))?;
        let source = self.module.vector_shape(self.module.data_type(value)?)?;
        let (target, source) = match (target, source) {
            (Some(target), Some(source)) => (target, source),
            (Some(target), None) => {
                let count = self.module.int_literal_value(target.count)?.unwrap_or(1);
                let count = usize::try_from(count).map_err(|_| IrError::InvalidOperand)?;
                let zero = self.emit_default_construct(target.element, true)?;
                let mut args = Vec::new();
                args.try_reserve_exact(count.max(1))
                    .map_err(|_| IrError::Capacity)?;
                args.push(Some(value));
                args.resize(count.max(1), zero);
                return self.emit_inst(IrOp::MakeVector, Some(target.ty), &args);
            }
            (None, Some(source)) => {
                let scalar = self.emit_swizzle_indices(source.element, value, &[0])?;
                return self
                    .emit_cast(ty, scalar, true)?
                    .ok_or(IrError::InvalidPayload);
            }
            (None, None) => return Err(IrError::InvalidPayload),
        };

        if target.count == source.count {
            return Ok(value);
        }
        let from = self.module.int_literal_value(source.count)?;
        let to = self.module.int_literal_value(target.count)?;
        if let (Some(from), Some(to)) = (from, to) {
            let from = usize::try_from(from).map_err(|_| IrError::InvalidOperand)?;
            let to = usize::try_from(to).map_err(|_| IrError::InvalidOperand)?;
            return match to.cmp(&from) {
                std::cmp::Ordering::Less => {
                    let mut indices = Vec::new();
                    indices
                        .try_reserve_exact(to)
                        .map_err(|_| IrError::Capacity)?;
                    indices.extend((0..to).map(|index| index as u64));
                    self.emit_swizzle_indices(target.ty, value, &indices)
                }
                std::cmp::Ordering::Equal => Ok(value),
                std::cmp::Ordering::Greater => {
                    let mut args = Vec::new();
                    args.try_reserve_exact(to).map_err(|_| IrError::Capacity)?;
                    for index in 0..from {
                        args.push(Some(self.emit_swizzle_indices(
                            source.element,
                            value,
                            &[index as u64],
                        )?));
                    }
                    for _ in from..to {
                        args.push(self.emit_default_construct(target.element, true)?);
                    }
                    self.emit_inst(IrOp::MakeVector, Some(target.ty), &args)
                }
            };
        }

        let intermediate =
            self.get_type(IrOp::VectorType, &[Some(source.element), target.count])?;
        let reshape = self.emit_inst(IrOp::VectorReshape, Some(intermediate), &[Some(value)])?;
        self.emit_cast(ty, reshape, true)?
            .ok_or(IrError::InvalidPayload)
    }
}

impl IrBuilder<'_> {
    pub fn emit_make_uint64(&mut self, low: InstId, high: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::MakeUInt64, BaseType::UInt64, &[Some(low), Some(high)])
    }

    pub fn emit_make_rtti_object(&mut self, referenced_type: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::RTTIType, &[])?;
            builder.emit_inst(IrOp::RTTIObject, Some(ty), &[Some(referenced_type)])
        })
    }

    pub fn emit_make_value_pack(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeValuePack, ty, elements)
    }

    pub fn emit_make_value_pack_inferred(&mut self, values: &[InstId]) -> Result<InstId, IrError> {
        self.emit_inferred_aggregate(IrOp::TypePack, IrOp::MakeValuePack, values)
    }

    pub fn emit_make_tuple(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeTuple, ty, elements)
    }

    pub fn emit_make_tuple_inferred(&mut self, values: &[InstId]) -> Result<InstId, IrError> {
        self.emit_inferred_aggregate(IrOp::TupleType, IrOp::MakeTuple, values)
    }

    fn emit_inferred_aggregate(
        &mut self,
        type_op: IrOp,
        construct_op: IrOp,
        values: &[InstId],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let types = values
                .iter()
                .map(|&value| builder.module.require(value).map(IrInst::full_type))
                .collect::<Result<Vec<_>, _>>()?;
            let ty = builder.get_type(type_op, &types)?;
            let operands = values.iter().copied().map(Some).collect::<Vec<_>>();
            builder.emit_inst(construct_op, Some(ty), &operands)
        })
    }

    pub fn emit_make_target_tuple(
        &mut self,
        ty: Option<InstId>,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeTargetTuple, ty, args)
    }

    pub fn emit_target_tuple_get_element(
        &mut self,
        ty: Option<InstId>,
        tuple: InstId,
        index: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::GetTargetTupleElement, ty, &[Some(tuple), Some(index)])
    }

    pub fn emit_make_string(&mut self, native: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let string = builder.get_type(IrOp::StringType, &[])?;
            builder.emit_inst(IrOp::MakeString, Some(string), &[Some(native)])
        })
    }

    pub fn emit_get_native_string(&mut self, string: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let native = builder.get_type(IrOp::NativeStringType, &[])?;
            builder.emit_inst(IrOp::GetNativeStr, Some(native), &[Some(string)])
        })
    }

    pub fn emit_get_element_constant_index(
        &mut self,
        ty: Option<InstId>,
        value: InstId,
        index: i64,
    ) -> Result<InstId, IrError> {
        self.emit_element_using_int_literal(IrOp::GetElement, ty, value, index)
    }

    pub fn emit_get_element_pointer_constant_index(
        &mut self,
        ty: Option<InstId>,
        value: InstId,
        index: i64,
    ) -> Result<InstId, IrError> {
        self.emit_element_using_int_literal(IrOp::GetElementPtr, ty, value, index)
    }

    fn emit_element_using_int_literal(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        value: InstId,
        index: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let index = builder.get_default_int_value(index)?;
            builder.emit_inst(op, ty, &[Some(value), Some(index)])
        })
    }

    pub fn emit_get_tuple_element(
        &mut self,
        ty: Option<InstId>,
        tuple: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::GetTupleElement, ty, &[Some(tuple), index.into()])
    }

    pub fn emit_get_tuple_element_constant_index(
        &mut self,
        ty: Option<InstId>,
        tuple: InstId,
        index: usize,
    ) -> Result<Option<InstId>, IrError> {
        let aggregate = self.module.require(tuple)?;
        if index < aggregate.operand_count() as usize
            && matches!(
                aggregate.op,
                IrOp::MakeTuple | IrOp::MakeValuePack | IrOp::MakeWitnessPack | IrOp::TypePack
            )
        {
            let mut nested = false;
            for operand in aggregate.operands() {
                if self
                    .module
                    .match_through_attributed_type(operand, |op| {
                        matches!(op.main_op(), IrOp::MakeValuePack | IrOp::Expand)
                    })?
                    .is_some()
                {
                    nested = true;
                    break;
                }
            }
            if !nested {
                return Ok(aggregate.operand(index as u32));
            }
        }
        self.emit_element_using_int_literal(IrOp::GetTupleElement, ty, tuple, index as i64)
            .map(Some)
    }

    pub fn emit_coop_mat_map_element_function(
        &mut self,
        ty: Option<InstId>,
        tuple: InstId,
        function: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::CoopMatMapElementIFunc,
            ty,
            &[Some(tuple), Some(function)],
        )
    }

    pub fn emit_make_result_error(
        &mut self,
        result_type: InstId,
        error: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeResultError, Some(result_type), &[error.into()])
    }

    pub fn emit_make_result_value(
        &mut self,
        result_type: InstId,
        value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeResultValue, Some(result_type), &[value.into()])
    }

    pub fn emit_is_result_error(&mut self, result: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::IsResultError, BaseType::Bool, &[Some(result)])
    }

    pub fn emit_get_result_error(&mut self, result: InstId) -> Result<InstId, IrError> {
        let ty = self
            .module
            .type_component(result, 1, |op| op.main_op() == IrOp::ResultType)?;
        self.emit_inst(IrOp::GetResultError, ty, &[Some(result)])
    }

    pub fn emit_get_result_value(&mut self, result: InstId) -> Result<InstId, IrError> {
        let ty = self
            .module
            .type_component(result, 0, |op| op.main_op() == IrOp::ResultType)?;
        self.emit_inst(IrOp::GetResultValue, ty, &[Some(result)])
    }

    pub fn emit_optional_has_value(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::OptionalHasValue, BaseType::Bool, &[Some(value)])
    }

    pub fn emit_get_optional_value(&mut self, value: InstId) -> Result<InstId, IrError> {
        let ty = self
            .module
            .type_component(value, 0, |op| op.main_op() == IrOp::OptionalType)?;
        self.emit_inst(IrOp::GetOptionalValue, ty, &[Some(value)])
    }

    pub fn emit_make_optional_value(
        &mut self,
        ty: InstId,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeOptionalValue, Some(ty), &[Some(value)])
    }

    pub fn emit_make_optional_none(&mut self, ty: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeOptionalNone, Some(ty), &[])
    }

    pub fn emit_make_vector_from_scalar(
        &mut self,
        ty: impl Into<Option<InstId>>,
        scalar: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeVectorFromScalar, ty.into(), &[Some(scalar)])
    }

    pub fn emit_make_composite_from_scalar(
        &mut self,
        ty: InstId,
        scalar: InstId,
    ) -> Result<InstId, IrError> {
        match self.module.require(ty)?.op {
            IrOp::VectorType => self.emit_make_vector_from_scalar(ty, scalar),
            IrOp::MatrixType => self.emit_make_matrix_from_scalar(ty, scalar),
            IrOp::ArrayType => self.emit_make_array_from_element(ty, scalar),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub fn emit_matrix_reshape(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MatrixReshape, Some(ty), &[Some(value)])
    }

    pub fn emit_make_vector(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeVector, ty, elements)
    }

    pub fn emit_differential_value_pair_get_differential(
        &mut self,
        ty: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DifferentialPairGetDifferential, ty, &[Some(pair)])
    }

    pub fn emit_differential_ptr_pair_get_differential(
        &mut self,
        ty: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        let data_type = self.module.data_type(pair)?;
        if self.module.differential_pair_type(data_type)?.op != IrOp::DifferentialPtrPairType {
            return Err(IrError::InvalidPayload);
        }
        self.emit_inst(IrOp::DifferentialPtrPairGetDifferential, ty, &[Some(pair)])
    }

    pub fn emit_differential_value_pair_get_primal(
        &mut self,
        ty: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DifferentialPairGetPrimal, ty, &[Some(pair)])
    }

    pub fn emit_differential_ptr_pair_get_primal(
        &mut self,
        ty: Option<InstId>,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DifferentialPtrPairGetPrimal, ty, &[Some(pair)])
    }

    pub fn emit_differential_value_pair_get_primal_inferred(
        &mut self,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        let ty = self.module.type_component(pair, 0, |op| {
            op.is_in(
                IrOp::FirstDifferentialPairTypeBase,
                IrOp::LastDifferentialPairTypeBase,
            )
        })?;
        self.emit_differential_value_pair_get_primal(ty, pair)
    }

    pub fn emit_differential_ptr_pair_get_primal_inferred(
        &mut self,
        pair: InstId,
    ) -> Result<InstId, IrError> {
        let ty = self.module.type_component(pair, 0, |op| {
            op.is_in(
                IrOp::FirstDifferentialPairTypeBase,
                IrOp::LastDifferentialPairTypeBase,
            )
        })?;
        self.emit_differential_ptr_pair_get_primal(ty, pair)
    }

    pub fn emit_make_matrix(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeMatrix, ty, elements)
    }

    pub fn emit_make_matrix_from_scalar(
        &mut self,
        ty: InstId,
        scalar: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeMatrixFromScalar, Some(ty), &[Some(scalar)])
    }

    pub fn emit_make_coop_matrix_from_scalar(
        &mut self,
        ty: InstId,
        scalar: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeCoopMatrixFromScalar, Some(ty), &[scalar])
    }

    pub fn emit_make_coop_vector(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeCoopVector, ty, elements)
    }

    pub fn emit_make_array(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeArray, ty, elements)
    }

    pub fn emit_make_array_list(
        &mut self,
        ty: Option<InstId>,
        elements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeArrayList, ty, elements)
    }

    pub fn emit_make_array_from_element(
        &mut self,
        ty: InstId,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeArrayFromElement, Some(ty), &[Some(element)])
    }

    pub fn emit_make_struct(
        &mut self,
        ty: Option<InstId>,
        fields: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeStruct, ty, fields)
    }

    pub fn emit_make_tensor_view(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeTensorView, Some(ty), &[Some(value)])
    }

    pub fn emit_make_existential(
        &mut self,
        ty: InstId,
        value: InstId,
        witness: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MakeExistential, Some(ty), &[Some(value), witness])
    }

    pub fn emit_make_existential_with_rtti(
        &mut self,
        ty: InstId,
        value: InstId,
        witness: Option<InstId>,
        rtti: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::MakeExistentialWithRTTI,
            Some(ty),
            &[Some(value), witness, rtti],
        )
    }

    pub fn emit_wrap_existential(
        &mut self,
        ty: impl Into<Option<InstId>>,
        value: InstId,
        slots: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let ty = ty.into();
        self.transact(|builder| {
            if slots.is_empty() {
                return Ok(value);
            }
            if let Some(ty) = ty
                && builder
                    .module
                    .match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::InterfaceType)?
                    .is_some()
                && let [concrete, witness, ..] = slots
            {
                let concrete = concrete.ok_or(IrError::InvalidOperand)?;
                if builder.module.require(concrete)?.op == IrOp::DynamicType {
                    return Ok(value);
                }
                let dereferenced = builder.emit_get_value_from_bound_interface(concrete, value)?;
                return builder.emit_make_existential(ty, dereferenced, *witness);
            }
            builder.emit_with_operand_lists(
                IrOp::WrapExistential,
                ty,
                &[Some(value)],
                &[slots],
            )
        })
    }
}

impl IrModule {
    fn type_component(
        &self,
        value: InstId,
        operand: usize,
        accepts: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        let ty = self.data_type(value)?.ok_or(IrError::InvalidPayload)?;
        self.match_through_attributed_type(Some(ty), accepts)?
            .ok_or(IrError::InvalidPayload)?;
        self.require(ty)?
            .operands()
            .nth(operand)
            .ok_or(IrError::InvalidOperand)
    }
}

#[derive(Debug, Default)]
pub struct ModuleLinkingInfo {
    annotations: HashMap<InstId, Vec<InstId>>,
    exports: Vec<InstId>,
    parameters: Vec<InstId>,
    builtins: Vec<InstId>,
    hashed_string_literals: Option<InstId>,
}

impl ModuleLinkingInfo {
    pub fn build(module: &IrModule) -> Result<Self, IrError> {
        let mut result = Self::default();
        let Some(root) = module.root else {
            return Ok(result);
        };
        for global in module.children(root)? {
            if let Some(id) = module.match_id_through_attributed_type(Some(global), |op| {
                op.main_op() == IrOp::Annotation
            })? {
                let annotation = module.require(id)?;
                if annotation.parent == Some(root)
                    && let Some(target) = annotation
                        .operands()
                        .next()
                        .ok_or(IrError::InvalidOperand)?
                {
                    result.annotations.entry(target).or_default().push(id);
                }
                continue;
            }

            if let Some(id) = module.match_id_through_attributed_type(Some(global), |op| {
                op.main_op() == IrOp::GlobalHashedStringLiterals
            })? {
                if result
                    .hashed_string_literals
                    .is_some_and(|previous| previous != id)
                {
                    return Err(IrError::DuplicateValue);
                }
                result.hashed_string_literals = Some(id);
            }

            if module
                .match_through_attributed_type(Some(global), |op| {
                    op.main_op() == IrOp::GlobalParam
                })?
                .is_some()
            {
                result.parameters.push(global);
            }

            let mut exported = false;
            let mut known = false;
            for id in module.decorations(global)? {
                match module.require(id)?.op {
                    IrOp::HLSLExportDecoration | IrOp::DownstreamModuleExportDecoration => {
                        exported = true
                    }
                    IrOp::KnownBuiltinDecoration => known = true,
                    _ => {}
                }
            }
            if exported {
                result.exports.push(global);
            }
            if known {
                result.builtins.push(global);
            }
        }
        Ok(result)
    }

    pub fn annotations_for_target(&self, target: Option<InstId>) -> &[InstId] {
        target
            .and_then(|id| self.annotations.get(&id))
            .map_or(&[], Vec::as_slice)
    }

    pub fn hlsl_exports(&self) -> &[InstId] {
        &self.exports
    }

    pub fn global_params(&self) -> &[InstId] {
        &self.parameters
    }

    pub fn known_builtins(&self) -> &[InstId] {
        &self.builtins
    }

    pub fn global_hashed_string_literals(&self) -> Option<InstId> {
        self.hashed_string_literals
    }
}

impl IrModule {
    pub fn ensure_linking_info(&self) -> Result<(), IrError> {
        self.get_or_create_linking_info().map(|_| ())
    }

    /// Linker metadata is a snapshot. Callers invalidate it after changing module-scope IR
    /// that contributes to linker decisions.
    pub fn get_or_create_linking_info(&self) -> Result<Arc<ModuleLinkingInfo>, IrError> {
        let mut slot = self
            .linking_info
            .lock()
            .expect("linking info lock poisoned");
        if let Some(info) = slot.as_ref() {
            return Ok(Arc::clone(info));
        }
        let info = Arc::new(ModuleLinkingInfo::build(self)?);
        *slot = Some(Arc::clone(&info));
        Ok(info)
    }

    pub fn linking_info(&self) -> Result<Arc<ModuleLinkingInfo>, IrError> {
        self.linking_info
            .lock()
            .expect("linking info lock poisoned")
            .as_ref()
            .cloned()
            .ok_or(IrError::LinkingInfoUnavailable)
    }

    pub fn invalidate_linking_info(&mut self) {
        *self
            .linking_info
            .get_mut()
            .expect("linking info lock poisoned") = None;
    }

    pub fn translation_dictionary(&self) -> Option<InstId> {
        self.translation_dictionary
    }

    pub fn set_translation_dictionary(
        &mut self,
        dictionary: Option<InstId>,
    ) -> Result<(), IrError> {
        if let Some(dictionary) = dictionary
            && self.require(dictionary)?.op != IrOp::CompilerDictionary
        {
            return Err(IrError::InvalidInstruction);
        }
        self.translation_dictionary = dictionary;
        Ok(())
    }
}

pub fn is_simple_decoration(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::EarlyDepthStencilDecoration
            | IrOp::PostDepthCoverageDecoration
            | IrOp::GLSLFragDepthGreaterDecoration
            | IrOp::GLSLFragDepthLessDecoration
            | IrOp::Shader64BitIndexingDecoration
            | IrOp::SynthesizedParameterGroupDecoration
            | IrOp::KeepAliveDecoration
            | IrOp::LineAdjInputPrimitiveTypeDecoration
            | IrOp::LineInputPrimitiveTypeDecoration
            | IrOp::NoInlineDecoration
            | IrOp::DerivativeGroupQuadDecoration
            | IrOp::DerivativeGroupLinearDecoration
            | IrOp::PointInputPrimitiveTypeDecoration
            | IrOp::PreciseDecoration
            | IrOp::PublicDecoration
            | IrOp::HLSLExportDecoration
            | IrOp::ReadNoneDecoration
            | IrOp::NoSideEffectDecoration
            | IrOp::RequiresNVAPIDecoration
            | IrOp::TriangleAdjInputPrimitiveTypeDecoration
            | IrOp::TriangleInputPrimitiveTypeDecoration
            | IrOp::UnsafeForceInlineEarlyDecoration
            | IrOp::VulkanCallablePayloadDecoration
            | IrOp::VulkanCallablePayloadInDecoration
            | IrOp::VulkanHitAttributesDecoration
            | IrOp::VulkanRayPayloadDecoration
            | IrOp::VulkanRayPayloadInDecoration
            | IrOp::VulkanHitObjectAttributesDecoration
    )
}

impl IrBuilder<'_> {
    /// InstPassBase::processAllInsts from slang-ir-inst-pass-base.h.
    /// Visit the current instruction before reading its possibly changed children.
    pub(crate) fn process_all_insts<E: From<IrError>>(
        &mut self,
        mut visit: impl FnMut(&mut Self, InstId) -> Result<(), E>,
    ) -> Result<(), E> {
        self.process_inst_worklist(|b, id, _| visit(b, id), false)
    }

    pub(crate) fn process_inst_worklist<E: From<IrError>>(
        &mut self,
        visit: impl FnMut(&mut Self, InstId, &mut indexmap::IndexSet<InstId>) -> Result<(), E>,
        skip_generic_bodies: bool,
    ) -> Result<(), E> {
        self.process_inst_worklist_from(self.module().root(), visit, skip_generic_bodies)
    }

    pub(crate) fn process_inst_worklist_from<E: From<IrError>>(
        &mut self,
        root: InstId,
        mut visit: impl FnMut(&mut Self, InstId, &mut indexmap::IndexSet<InstId>) -> Result<(), E>,
        skip_generic_bodies: bool,
    ) -> Result<(), E> {
        let mut work = indexmap::IndexSet::from([root]);
        while let Some(id) = work.pop() {
            // Replacing an earlier operand can merge and retire a queued annotation.
            if self.module().inst(id).is_none() {
                continue;
            }
            if skip_generic_bodies && self.module().find_outer_generic(Some(id))?.is_some() {
                continue;
            }
            visit(self, id, &mut work)?;
            if self.module().inst(id).is_none() {
                continue;
            }
            // A node with only decorations has no last child. Otherwise
            // the native previous-sibling chain includes the decorations.
            let m = self.module();
            let mut child = m.require(id)?.last_decoration_or_child();
            if m.match_through_attributed_type(child, |op| {
                op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
            })?
            .is_some()
            {
                continue;
            }
            while let Some(next) = child {
                work.insert(next);
                child = m.require(next)?.prev();
            }
        }
        Ok(())
    }

    pub(crate) fn replace_uses(&mut self, old: InstId, new: InstId) -> Result<(), IrError> {
        self.module.require(old)?;
        self.module.require(new)?;
        self.transact(|builder| {
            builder
                .module
                .replace_uses_impl(old, new, &mut builder.undo)
        })
    }

    pub(crate) fn remove_branch_argument_from(
        &mut self,
        branches: &[InstId],
        index: u32,
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            builder
                .module
                .remove_branch_argument_impl(branches, index, &mut builder.undo)
        })
    }

    pub(crate) fn set_scratch_data(&mut self, id: InstId, value: u64) -> Result<(), IrError> {
        let previous = self.module.require(id)?.scratch_data;
        if previous != value {
            if self.transaction_depth != 0 {
                self.undo.push(GraphUndo::ScratchData(id, previous));
            }
            self.module.set_scratch_data(id, value)?;
        }
        Ok(())
    }

    pub(crate) fn find_or_create_dominator_tree(
        &mut self,
        code: InstId,
    ) -> Result<Option<Arc<DominatorTree>>, IrError> {
        let record = self.transaction_depth != 0 && !self.module.dominator_trees.contains_key(&code);
        let tree = self.module.find_or_create_dominator_tree(code)?;
        if record {
            self.undo.push(GraphUndo::AddedDominatorTree(code));
        }
        Ok(tree)
    }

    /// Preserve the distinction between a cached empty result and a cache miss.
    pub(crate) fn remove_cached_dominator_tree(
        &mut self,
        code: InstId,
    ) -> Option<Option<Arc<DominatorTree>>> {
        let tree = self.module.dominator_trees.remove(&code)?;
        if self.transaction_depth != 0 {
            self.undo
                .push(GraphUndo::RemovedDominatorTree(code, tree.clone()));
        }
        Some(tree)
    }

    /// Consume the current tree before rewriting a function's control flow.
    pub(crate) fn take_dominator_tree(
        &mut self,
        code: InstId,
    ) -> Result<Option<Arc<DominatorTree>>, IrError> {
        if let Some(tree) = self.remove_cached_dominator_tree(code) {
            return Ok(tree);
        }
        Ok(compute_dominator_tree(self.module(), code)?.map(Arc::new))
    }

    pub(crate) fn invalidate_all_analysis(&mut self) {
        if self.transaction_depth == 0 {
            self.module.invalidate_all_analysis();
        } else {
            self.undo
                .push(GraphUndo::InvalidatedAnalysis(std::mem::take(
                    &mut self.module.dominator_trees,
                )));
        }
    }

    pub(crate) fn detach_dead_subtree(
        &mut self,
        id: InstId,
        deferred: &mut Vec<InstId>,
    ) -> Result<(), IrError> {
        self.module
            .detach_forest(&[id], &mut self.undo, Some(deferred), false)
    }

    // A clone map can redirect uses to a detached copy after folding.
    pub(crate) fn detach_mapped_subtree(
        &mut self,
        id: InstId,
        deferred: &mut Vec<InstId>,
    ) -> Result<(), IrError> {
        self.module
            .detach_forest(&[id], &mut self.undo, Some(deferred), true)
    }

    // A surviving edge can still reference a detached node in the native arena.
    // Release its slot only once all the subtrees have dropped their operands.
    pub(crate) fn retire_deferred(&mut self, mut deferred: Vec<InstId>) -> Result<(), IrError> {
        deferred.retain(|&id| {
            self.module()
                .inst(id)
                .is_some_and(|inst| inst.first_use().is_none())
        });
        if !deferred.is_empty() {
            self.retire_siblings(&deferred)?;
        }
        Ok(())
    }

    pub(crate) fn retire_siblings(&mut self, siblings: &[InstId]) -> Result<(), IrError> {
        self.transact(|builder| {
            builder
                .module
                .retire_forest_impl(siblings, &mut builder.undo)
        })
    }

    pub(crate) fn transfer_decorations(&mut self, from: InstId, to: InstId) -> Result<(), IrError> {
        self.module.require(to)?;
        if from == to {
            return Ok(());
        }
        let decorations = self.module.decorations(from)?.collect::<Vec<_>>();
        self.transact(|builder| {
            for decoration in decorations {
                builder.insert_with_undo(decoration, InsertLocation::AtStart(to))?;
            }
            Ok(())
        })
    }

    pub(crate) fn insert_with_undo(
        &mut self,
        id: InstId,
        location: InsertLocation,
    ) -> Result<(), IrError> {
        let previous = self.module.require(id)?.insertion_location();
        self.module.insert(id, location)?;
        self.undo.push(GraphUndo::Placement(id, previous));
        Ok(())
    }

    pub fn add_name_hint_decoration(
        &mut self,
        target: InstId,
        text: &[u8],
    ) -> Result<(), IrError> {
        self.transact(|builder| {
            let literal = builder.get_string_value(text)?;
            builder.add_decoration(target, IrOp::NameHintDecoration, &[Some(literal)])?;
            Ok(())
        })
    }

    pub fn add_decoration(
        &mut self,
        target: InstId,
        op: IrOp,
        operands: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            builder.module.require(target)?;
            if !op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration) {
                return Err(IrError::InvalidInstruction);
            }
            if operands.is_empty()
                && is_simple_decoration(op)
                && let Some(existing) = builder.module.find_decoration(target, op)?
            {
                return Ok(existing);
            }
            let void = builder.get_basic_type(BaseType::Void)?;
            let decoration = builder.create_inst(op, Some(void), operands, &[])?;
            builder.insert_with_undo(decoration, InsertLocation::AtStart(target))?;
            Ok(decoration)
        })
    }

    pub fn add_primal_value_struct_key_decoration(
        &mut self,
        target: InstId,
        first: InstId,
        second: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(
            target,
            IrOp::PrimalValueStructKeyDecoration,
            &[Some(first), Some(second)],
        )
    }

    pub fn add_primal_element_type_decoration(
        &mut self,
        target: InstId,
        ty: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::PrimalElementTypeDecoration, &[Some(ty)])
    }

    pub fn add_intermediate_context_field_differential_type_decoration(
        &mut self,
        target: InstId,
        witness: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(
            target,
            IrOp::IntermediateContextFieldDifferentialTypeDecoration,
            &[Some(witness)],
        )
    }

    pub fn add_differentiable_type_dictionary_decoration(
        &mut self,
        target: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::DifferentiableTypeDictionaryDecoration, &[])
    }

    pub fn add_differentiable_type_entry(
        &mut self,
        dictionary: InstId,
        ty: InstId,
        witness: InstId,
    ) -> Result<InstId, IrError> {
        self.with_insert_location(InsertLocation::AtEnd(dictionary), |builder| {
            builder.emit_inst(
                IrOp::DifferentiableTypeDictionaryItem,
                None,
                &[Some(ty), Some(witness)],
            )
        })
    }

    pub fn add_floating_mode_override_decoration(
        &mut self,
        target: InstId,
        mode: i32,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let mode = builder.get_default_int_value(i64::from(mode))?;
            builder.add_decoration(
                target,
                IrOp::FloatingPointModeOverrideDecoration,
                &[Some(mode)],
            )
        })
    }

    pub fn add_num_threads_decoration(
        &mut self,
        target: InstId,
        x: InstId,
        y: InstId,
        z: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(
            target,
            IrOp::NumThreadsDecoration,
            &[Some(x), Some(y), Some(z)],
        )
    }

    pub fn add_fp_denormal_preserve_decoration(
        &mut self,
        target: InstId,
        width: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::FpDenormalPreserveDecoration, &[Some(width)])
    }

    pub fn add_fp_denormal_flush_to_zero_decoration(
        &mut self,
        target: InstId,
        width: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(
            target,
            IrOp::FpDenormalFlushToZeroDecoration,
            &[Some(width)],
        )
    }

    pub fn add_wave_size_decoration(
        &mut self,
        target: InstId,
        lanes: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::WaveSizeDecoration, &[Some(lanes)])
    }

    fn create_global(
        &mut self,
        op: IrOp,
        ty: Option<InstId>,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let id = builder.create_inst(op, ty, args, &[])?;
            if builder.module.require(id)?.parent.is_none() {
                builder
                    .module
                    .place_global_value(id, builder.context.insert)?;
                builder
                    .undo
                    .push(GraphUndo::Placement(id, InsertLocation::Detached));
            }
            Ok(id)
        })
    }

    pub fn create_func(&mut self) -> Result<InstId, IrError> {
        self.create_global(IrOp::Func, None, &[])
    }

    fn pointer_type_for_variable(
        &mut self,
        ty: InstId,
        space: Option<AddressSpace>,
    ) -> Result<InstId, IrError> {
        if let Some(space) = space {
            let layout = self.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            self.get_pointer_type(
                IrOp::PtrType,
                ty,
                AccessQualifier::ReadWrite,
                space,
                Some(layout),
            )
        } else {
            self.get_type(IrOp::PtrType, &[Some(ty)])
        }
    }

    pub fn create_global_var(
        &mut self,
        ty: InstId,
        space: Option<AddressSpace>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let pointer = builder.pointer_type_for_variable(ty, space)?;
            builder.create_global(IrOp::GlobalVar, Some(pointer), &[])
        })
    }

    pub fn create_global_param(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.create_global(IrOp::GlobalParam, ty, &[])
    }

    pub fn create_witness_table(
        &mut self,
        base: InstId,
        subtype: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::WitnessTableType, &[Some(base)])?;
            builder.create_global(IrOp::WitnessTable, Some(ty), &[subtype])
        })
    }

    pub fn create_witness_table_entry(
        &mut self,
        table: Option<InstId>,
        requirement: InstId,
        value: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let id = builder.create_inst(
                IrOp::WitnessTableEntry,
                None,
                &[Some(requirement), value],
                &[],
            )?;
            if let Some(table) = table {
                builder.insert_with_undo(id, InsertLocation::AtEnd(table))?;
            }
            Ok(id)
        })
    }

    pub fn create_interface_requirement_entry(
        &mut self,
        key: InstId,
        value: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.create_global(IrOp::InterfaceRequirementEntry, None, &[Some(key), value])
    }

    pub fn create_this_type_witness(&mut self, interface: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::WitnessTableType, &[Some(interface)])?;
            builder.create_global(IrOp::ThisTypeWitness, Some(ty), &[])
        })
    }

    pub fn get_type_equality_witness(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.create_inst(
            IrOp::TypeEqualityWitness,
            Some(ty),
            &[Some(left), Some(right)],
            &[],
        )
    }

    fn create_global_type(&mut self, op: IrOp, args: &[Option<InstId>]) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let kind = builder.get_type(IrOp::TypeKind, &[])?;
            builder.create_global(op, Some(kind), args)
        })
    }

    pub fn create_struct_type(&mut self) -> Result<InstId, IrError> {
        self.create_global_type(IrOp::StructType, &[])
    }

    pub fn create_class_type(&mut self) -> Result<InstId, IrError> {
        self.create_global_type(IrOp::ClassType, &[])
    }

    pub fn create_enum_type(&mut self, tag: InstId) -> Result<InstId, IrError> {
        self.create_global_type(IrOp::EnumType, &[Some(tag)])
    }

    pub fn create_glsl_shader_storage_buffer_type(
        &mut self,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.create_global_type(IrOp::GLSLShaderStorageBufferType, args)
    }

    pub fn create_interface_type(
        &mut self,
        requirements: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.create_global_type(IrOp::InterfaceType, requirements)
    }

    pub fn create_struct_key(&mut self) -> Result<InstId, IrError> {
        self.create_global(IrOp::StructKey, None, &[])
    }

    pub fn create_struct_field(
        &mut self,
        parent: Option<InstId>,
        key: InstId,
        ty: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let args = [Some(key), ty.into()];
            let field = builder.create_inst(IrOp::StructField, None, &[], &[&args])?;
            if let Some(parent) = parent {
                builder.insert_with_undo(field, InsertLocation::AtEnd(parent))?;
            }
            Ok(field)
        })
    }

    pub fn create_generic(&mut self) -> Result<InstId, IrError> {
        self.create_inst(IrOp::Generic, None, &[], &[])
    }

    pub fn emit_generic(&mut self) -> Result<InstId, IrError> {
        self.create_global(IrOp::Generic, None, &[])
    }

    pub fn create_block(&mut self) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::BasicBlockType, &[])?;
            builder.create_inst(IrOp::Block, Some(ty), &[], &[])
        })
    }

    /// Appends the block to the function containing the insertion point.
    pub fn insert_block(&mut self, block: InstId) -> Result<(), IrError> {
        self.transact(|builder| {
            if builder.module.require(block)?.op != IrOp::Block {
                return Err(IrError::InvalidInstruction);
            }
            if let Some(function) = builder.insertion_function()? {
                builder.insert_with_undo(block, InsertLocation::AtEnd(function))?;
                builder.set_insert_location(InsertLocation::AtEnd(block));
            }
            Ok(())
        })
    }

    pub fn emit_block(&mut self) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let block = builder.create_block()?;
            builder.insert_block(block)?;
            Ok(block)
        })
    }

    pub fn create_param(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.create_inst(IrOp::Param, ty, &[], &[])
    }

    pub fn emit_param(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_block_parameter(ty, false)
    }

    pub fn emit_param_at_head(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_block_parameter(ty, true)
    }

    fn emit_block_parameter(
        &mut self,
        ty: Option<InstId>,
        at_head: bool,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let param = builder.create_param(ty)?;
            if let Some(block) = builder.insertion_block()? {
                let next = if at_head {
                    builder.module.children(block)?.next()
                } else {
                    builder.module.first_ordinary_inst(block)?
                };
                let location = next.map_or(InsertLocation::AtEnd(block), InsertLocation::Before);
                builder.insert_with_undo(param, location)?;
            }
            Ok(param)
        })
    }
}

impl IrBuilder<'_> {
    pub fn get_attr(&mut self, op: IrOp, operands: &[Option<InstId>]) -> Result<InstId, IrError> {
        if !op.is_in(IrOp::FirstAttr, IrOp::LastAttr) {
            return Err(IrError::InvalidInstruction);
        }
        self.transact(|builder| {
            let void = builder.get_basic_type(BaseType::Void)?;
            builder.create_inst(op, Some(void), operands, &[])
        })
    }

    pub fn try_get_pointed_to_type(
        &mut self,
        ty: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        self.transact(|builder| builder.pointed_to_type(ty))
    }

    fn pointed_to_type(&mut self, mut ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
        let mut bindings = Vec::new();
        let mut visited = HashSet::new();
        let mut element = loop {
            ty = self.module.without_rate(ty)?;
            let Some(id) = self.module.match_id_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                    || op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                    || op.main_op() == IrOp::BindExistentialsType
            })?
            else {
                return Ok(None);
            };
            let inst = self.module.require(id)?;
            let base = inst.operands().next().ok_or(IrError::InvalidOperand)?;
            if inst.op.main_op() != IrOp::BindExistentialsType {
                let Some(element) = base else {
                    return Ok(None);
                };
                break element;
            }
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency);
            }
            bindings.push(inst.operands().skip(1).collect::<Vec<_>>());
            ty = base;
        };
        for slots in bindings.into_iter().rev() {
            element = self.get_bind_existentials_type(element, &slots)?;
        }
        Ok(Some(element))
    }

    pub fn try_get_pointed_to_or_buffer_element_type(
        &mut self,
        ty: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        self.transact(|builder| {
            let ty = builder.module.without_rate(ty)?;
            if let Some(element) = builder.pointed_to_type(ty)? {
                return Ok(Some(element));
            }
            let buffer = builder.module.structured_buffer_type(ty)?;
            buffer.map_or(Ok(None), |buffer| {
                buffer.operands().next().ok_or(IrError::InvalidOperand)
            })
        })
    }

    pub fn emit_alloc_obj(&mut self, ty: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::AllocObj, Some(ty), &[])
    }

    pub fn emit_var(
        &mut self,
        ty: InstId,
        address_space: Option<AddressSpace>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let pointer = builder.pointer_type_for_variable(ty, address_space)?;
            builder.emit_inst(IrOp::Var, Some(pointer), &[])
        })
    }

    pub fn emit_load_reverse_gradient(
        &mut self,
        ty: Option<InstId>,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::LoadReverseGradient, ty, &[Some(value)])
    }

    pub fn emit_reverse_gradient_diff_pair_ref(
        &mut self,
        ty: Option<InstId>,
        primal: InstId,
        differential: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::ReverseGradientDiffPairRef,
            ty,
            &[Some(primal), Some(differential)],
        )
    }

    pub fn emit_primal_param_ref(&mut self, param: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.module.require(param)?.full_type();
            let pointer = builder.module.match_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
            })?;
            let pointer_op = pointer.map(IrInst::op);
            let value_type = pointer.map_or(Ok(ty), |ptr| {
                ptr.operands().next().ok_or(IrError::InvalidOperand)
            })?;
            let pair = builder
                .module
                .match_through_attributed_type(value_type, |op| {
                    op.main_op() == IrOp::DifferentialPairType
                })?
                .ok_or(IrError::InvalidPayload)?;
            let primal = pair.operands().next().ok_or(IrError::InvalidOperand)?;
            let result = if let Some(op) = pointer_op {
                Some(builder.get_type(op, &[primal])?)
            } else {
                primal
            };
            builder.emit_inst(IrOp::PrimalParamRef, result, &[Some(param)])
        })
    }

    pub fn emit_diff_param_ref(
        &mut self,
        ty: Option<InstId>,
        param: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::DiffParamRef, ty, &[Some(param)])
    }

    pub fn emit_load_as(
        &mut self,
        ty: Option<InstId>,
        ptr: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Load, ty, &[ptr.into()])
    }

    pub fn emit_load_with_alignment(
        &mut self,
        ty: Option<InstId>,
        ptr: InstId,
        alignment: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let align = builder.get_attr(IrOp::AlignedAttr, &[alignment])?;
            builder.emit_inst(IrOp::Load, ty, &[Some(ptr), Some(align)])
        })
    }

    pub fn emit_load_with_attributes(
        &mut self,
        ty: Option<InstId>,
        ptr: InstId,
        attributes: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let args = std::iter::once(Some(ptr))
            .chain(attributes.iter().copied())
            .collect::<Vec<_>>();
        self.emit_inst(IrOp::Load, ty, &args)
    }

    pub fn emit_load(&mut self, ptr: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ptr_ty = builder.module.require(ptr)?.full_type();
            let value_type = builder
                .pointed_to_type(ptr_ty)?
                .ok_or(IrError::InvalidPayload)?;
            let value_type = builder.module.without_rate(Some(value_type))?;
            builder.emit_load_as(value_type, ptr)
        })
    }

    pub fn emit_store(
        &mut self,
        dst: InstId,
        src: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Store, None, &[Some(dst), src.into()])
    }

    pub fn emit_store_with_alignment(
        &mut self,
        dst: InstId,
        src: InstId,
        align: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let align = builder.get_attr(IrOp::AlignedAttr, &[align])?;
            builder.emit_inst(IrOp::Store, None, &[Some(dst), Some(src), Some(align)])
        })
    }

    pub fn emit_store_with_memory_scope(
        &mut self,
        dst: InstId,
        src: InstId,
        align: Option<InstId>,
        scope: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let align = builder.get_attr(IrOp::AlignedAttr, &[align])?;
            let scope = builder.get_attr(IrOp::MemoryScopeAttr, &[scope])?;
            builder.emit_inst(
                IrOp::Store,
                None,
                &[Some(dst), Some(src), Some(align), Some(scope)],
            )
        })
    }

    pub fn emit_copy_logical(
        &mut self,
        dest: InstId,
        src: InstId,
        copy_attributes_from: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let mut args = vec![Some(dest), Some(src)];
        if let Some(from) = copy_attributes_from {
            args.extend(self.module.attributes(from)?);
        }
        self.emit_with_basic_result(IrOp::CopyLogical, BaseType::Void, &args)
    }

    pub fn emit_atomic_store(
        &mut self,
        dst: InstId,
        src: InstId,
        order: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::AtomicStore, [dst, src, order])
    }

    pub fn emit_image_load(
        &mut self,
        ty: Option<InstId>,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ImageLoad, ty, args)
    }

    pub fn emit_image_store(
        &mut self,
        ty: Option<InstId>,
        args: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ImageStore, ty, args)
    }

    pub fn emit_is_type(
        &mut self,
        value: InstId,
        witness: Option<InstId>,
        target_type: InstId,
        target_witness: Option<InstId>,
    ) -> Result<InstId, IrError> {
        let args = [Some(value), witness, Some(target_type), target_witness];
        self.emit_with_basic_result(IrOp::IsType, BaseType::Bool, &args)
    }
}

impl IrModule {
    pub fn attributes(
        &self,
        id: InstId,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + '_, IrError> {
        self.attributes_in(self.require(id)?)
    }

    fn attributes_in<'a>(
        &'a self,
        inst: &'a IrInst,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + 'a, IrError> {
        let mut start = inst.operands.len();
        for (index, operand) in inst.operands().enumerate() {
            if self
                .match_through_attributed_type(operand, |op| {
                    op.is_in(IrOp::FirstAttr, IrOp::LastAttr)
                })?
                .is_some()
            {
                start = index;
                break;
            }
        }
        Ok(inst.operands[start..].iter().map(|operand| operand.value))
    }
}

impl IrModule {
    fn struct_field_type(
        &self,
        aggregate: Option<InstId>,
        key: InstId,
        allow_class: bool,
    ) -> Result<InstId, IrError> {
        let aggregate = aggregate.ok_or(IrError::InvalidPayload)?;
        if self
            .match_through_attributed_type(Some(aggregate), |op| {
                op.main_op() == IrOp::StructType || (allow_class && op.main_op() == IrOp::ClassType)
            })?
            .is_none()
        {
            return Err(IrError::InvalidPayload);
        }
        for child in self.children(aggregate)? {
            if let Some(field) = self.match_through_attributed_type(Some(child), |op| {
                op.main_op() == IrOp::StructField
            })? {
                let key_operand = field.operands().next().flatten();
                if key_operand == Some(key)
                    && self
                        .match_through_attributed_type(key_operand, |op| {
                            op.main_op() == IrOp::StructKey
                        })?
                        .is_some()
                {
                    return field
                        .operands()
                        .nth(1)
                        .flatten()
                        .ok_or(IrError::InvalidOperand);
                }
            }
        }
        Err(IrError::InvalidOperand)
    }

    pub fn block_params(
        &self,
        block: InstId,
    ) -> Result<impl Iterator<Item = InstId> + '_, IrError> {
        if self.require(block)?.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        Ok(self
            .children(block)?
            .take_while(|&id| self.inst(id).unwrap().op.main_op() == IrOp::Param))
    }

    pub fn first_ordinary_inst(&self, block: InstId) -> Result<Option<InstId>, IrError> {
        if self.require(block)?.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        Ok(self
            .children(block)?
            .find(|&id| self.inst(id).unwrap().op.main_op() != IrOp::Param))
    }

    pub fn last_ordinary_inst(&self, block: InstId) -> Result<Option<InstId>, IrError> {
        let inst = self.require(block)?;
        if inst.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        Ok(inst.last_child.filter(|&id| {
            let last = self.inst(id).unwrap();
            !last.is_decoration() && last.op.main_op() != IrOp::Param
        }))
    }
}

impl IrBuilder<'_> {
    pub fn emit_field_extract(&mut self, base: InstId, key: InstId) -> Result<InstId, IrError> {
        let ty = self
            .module
            .struct_field_type(self.module.data_type(base)?, key, false)?;
        self.emit_field_extract_as(ty, base, key)
    }

    pub fn emit_field_extract_as(
        &mut self,
        ty: impl Into<Option<InstId>>,
        base: InstId,
        key: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        if self
            .module
            .match_through_attributed_type(self.module.data_type(base)?, |op| {
                op.main_op() == IrOp::ClassType
            })?
            .is_some()
        {
            return Err(IrError::InvalidPayload);
        }
        self.emit_inst(IrOp::FieldExtract, ty.into(), &[Some(base), key.into()])
    }

    pub fn maybe_propagate_address_space(
        &mut self,
        base: InstId,
        ty: InstId,
    ) -> Result<InstId, IrError> {
        let is_pointer = |op: IrOp| op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase);
        let base_ptr = self
            .module
            .match_id_through_attributed_type(self.module.data_type(base)?, is_pointer)?;
        let result_ptr = self
            .module
            .match_id_through_attributed_type(Some(ty), is_pointer)?;
        if let (Some(base_ptr), Some(result_ptr)) = (base_ptr, result_ptr) {
            let base_inst = self.module.require(base_ptr)?;
            let result_inst = self.module.require(result_ptr)?;
            let base_space = self.module.pointer_type_address_and_layout(base_inst)?.0;
            let result_space = self.module.pointer_type_address_and_layout(result_inst)?.0;
            if base_space != result_space {
                let (access, address, layout) = self.module.pointer_type_qualifiers(base_ptr)?;
                let pointee = result_inst.checked_operand(0)?;
                return self.get_pointer_type_raw(result_inst.op, pointee, access, address, layout);
            }
        }
        Ok(ty)
    }

    pub fn emit_field_address(&mut self, base: InstId, key: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let default_layout = builder.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            let base_ty = builder
                .module
                .data_type(base)?
                .ok_or(IrError::InvalidPayload)?;
            let base_ty = builder.module.unqualified_data_type(base_ty)?;
            let ptr = builder.module.require(base_ty)?;
            let mut access = AccessQualifier::ReadWrite as u64;
            let mut address = AddressSpace::Generic as u64;
            let mut layout = Some(default_layout);
            let aggregate = if ptr.op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase) {
                (access, address, layout) = builder.module.pointer_type_qualifiers(base_ty)?;
                ptr.operands().next().flatten()
            } else if ptr
                .op
                .is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
            {
                ptr.operands().next().flatten()
            } else if ptr.op.main_op() == IrOp::ClassType {
                Some(base_ty)
            } else {
                None
            };
            let field = builder.module.struct_field_type(aggregate, key, true)?;
            let result =
                builder.get_pointer_type_raw(IrOp::PtrType, field, access, address, layout)?;
            builder.emit_field_address_as(result, base, key)
        })
    }

    pub fn emit_field_address_as(
        &mut self,
        ty: InstId,
        base: InstId,
        key: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let is_pointer = |op: IrOp| op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase);
            if builder
                .module
                .match_through_attributed_type(Some(ty), is_pointer)?
                .is_none()
            {
                return Err(IrError::InvalidPayload);
            }
            let base_ty = builder.module.data_type(base)?;
            if let Some(ptr) = builder
                .module
                .match_through_attributed_type(base_ty, is_pointer)?
                && let Some(pointee) = ptr.operands().next().flatten()
                && builder.module.require(pointee)?.op == IrOp::ClassType
            {
                return Err(IrError::InvalidPayload);
            }
            let result = builder.maybe_propagate_address_space(base, ty)?;
            builder.emit_inst(IrOp::FieldAddress, Some(result), &[Some(base), key.into()])
        })
    }
}

#[derive(Clone, Copy)]
struct SuccessorSlots {
    start: u32,
    end: u32,
    stride: usize,
}

impl SuccessorSlots {
    const EMPTY: Self = Self {
        start: 0,
        end: 0,
        stride: 1,
    };

    fn contains(self, slot: u32) -> bool {
        (self.start..self.end).contains(&slot) && (slot - self.start) as usize % self.stride == 0
    }
}

impl IrModule {
    pub fn block_terminator(&self, block: InstId) -> Result<Option<InstId>, IrError> {
        let block = self.require(block)?;
        if block.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        self.match_id_through_attributed_type(block.last_child, |op| {
            op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
        })
    }

    fn successor_slots(&self, raw: InstId) -> Result<SuccessorSlots, IrError> {
        let inst = self.require(raw)?;
        if self
            .match_through_attributed_type(Some(raw), |op| {
                op.is_in(IrOp::FirstTerminatorInst, IrOp::LastTerminatorInst)
            })?
            .is_none()
        {
            return Ok(SuccessorSlots::EMPTY);
        }
        let count = inst.operand_count();
        let (start, end, stride) = match inst.op {
            IrOp::Return | IrOp::Unreachable | IrOp::MissingReturn | IrOp::GenericAsm => {
                return Ok(SuccessorSlots::EMPTY);
            }
            IrOp::UnconditionalBranch | IrOp::Loop | IrOp::Defer => (0, 1, 1),
            IrOp::ConditionalBranch | IrOp::IfElse => (1, 3, 1),
            IrOp::TryCall => (0, 2, 1),
            IrOp::Switch | IrOp::TargetSwitch => {
                let fixed = if inst.op == IrOp::Switch { 3 } else { 1 };
                if count < fixed || (count - fixed) % 2 != 0 {
                    return Err(IrError::InvalidOperand);
                }
                if count < 3 {
                    return Ok(SuccessorSlots::EMPTY);
                }
                (2, count, 2)
            }
            _ => return Err(IrError::UnhandledTerminator),
        };
        if end > count {
            return Err(IrError::InvalidOperand);
        }
        Ok(SuccessorSlots { start, end, stride })
    }

    /// Returns real CFG successor uses in terminator operand order. Structural labels such
    /// as loop breaks, continues, and if merges do not form edges unless an instruction branches to them.
    pub fn successor_edges(
        &self,
        block: InstId,
    ) -> Result<impl ExactSizeIterator<Item = UseId> + DoubleEndedIterator, IrError> {
        let inst = self.require(block)?;
        if inst.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        let terminator = inst
            .last_child
            .filter(|&id| !self.inst(id).unwrap().is_decoration());
        let slots = terminator.map_or(Ok(SuccessorSlots::EMPTY), |id| self.successor_slots(id))?;
        Ok((slots.start..slots.end)
            .step_by(slots.stride)
            .map(move |index| UseId {
                user: terminator.expect("nonempty successor range has a terminator"),
                slot: UseSlot::Operand(index),
            }))
    }

    pub fn block_successors(
        &self,
        block: InstId,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + DoubleEndedIterator + '_, IrError>
    {
        Ok(self
            .successor_edges(block)?
            .map(|edge| self.use_at(edge).expect("valid successor use").value))
    }

    /// Yields incoming uses in the block's intrusive use-list order, including repeated edges
    /// from the same predecessor.
    pub fn predecessor_edges(
        &self,
        block: InstId,
    ) -> Result<impl Iterator<Item = Result<UseId, IrError>> + '_, IrError> {
        if self.require(block)?.op.main_op() != IrOp::Block {
            return Err(IrError::InvalidInstruction);
        }
        Ok(self
            .uses(block)?
            .filter_map(|edge| match self.successor_slots(edge.user) {
                Ok(slots) => match edge.slot {
                    UseSlot::Operand(index) if slots.contains(index) => Some(Ok(edge)),
                    _ => None,
                },
                Err(error) => Some(Err(error)),
            }))
    }

    pub fn block_predecessors(
        &self,
        block: InstId,
    ) -> Result<impl Iterator<Item = Result<Option<InstId>, IrError>> + '_, IrError> {
        Ok(self
            .predecessor_edges(block)?
            .map(|edge| self.require(edge?.user).map(IrInst::parent)))
    }

    fn branch_argument_start(&self, branch: InstId) -> Result<u32, IrError> {
        match self.require(branch)?.op {
            IrOp::UnconditionalBranch => Ok(1),
            IrOp::Loop => Ok(3),
            _ => Err(IrError::InvalidInstruction),
        }
    }

    pub fn branch_arguments(
        &self,
        branch: InstId,
    ) -> Result<impl ExactSizeIterator<Item = Option<InstId>> + '_, IrError> {
        let start = self.branch_argument_start(branch)?;
        let inst = self.require(branch)?;
        if start > inst.operand_count() {
            return Err(IrError::InvalidOperand);
        }
        Ok(inst.operands().skip(start as usize))
    }

    pub fn remove_branch_argument(&mut self, branch: InstId, argument: u32) -> Result<(), IrError> {
        let slot = self
            .branch_argument_start(branch)?
            .checked_add(argument)
            .ok_or(IrError::InvalidOperand)?;
        self.remove_operand(branch, slot)
    }

    pub(crate) fn remove_branch_argument_from(
        &mut self,
        branches: &[InstId],
        argument: u32,
    ) -> Result<(), IrError> {
        self.with_graph_undo(|module, undo| {
            module.remove_branch_argument_impl(branches, argument, undo)
        })
    }

    fn remove_branch_argument_impl(
        &mut self,
        branches: &[InstId],
        argument: u32,
        undo: &mut Vec<GraphUndo>,
    ) -> Result<(), IrError> {
        let mut slots = Vec::with_capacity(branches.len());
        let mut distinct = HashSet::with_capacity(branches.len());
        for &branch in branches {
            if !distinct.insert(branch) {
                return Err(IrError::InvalidControlFlow);
            }
            let slot = self
                .branch_argument_start(branch)?
                .checked_add(argument)
                .ok_or(IrError::InvalidOperand)?;
            self.validate_operand_removal(branch, slot)?;
            slots.push(slot);
        }
        for (&branch, slot) in branches.iter().zip(slots) {
            self.remove_checked_operand(branch, slot, undo)?;
        }
        Ok(())
    }
}

impl IrBuilder<'_> {
    pub fn emit_return_value(&mut self, value: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Return, None, &[value])
    }

    pub fn emit_return(&mut self) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let value = builder.get_void_value(None)?;
            builder.emit_return_value(Some(value))
        })
    }

    pub fn emit_yield(&mut self, value: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Yield, None, &[value])
    }

    pub fn emit_defer(
        &mut self,
        defer: InstId,
        merge: InstId,
        scope_end: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::Defer,
            None,
            &[Some(defer), Some(merge), Some(scope_end)],
        )
    }

    pub fn emit_throw(&mut self, value: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Throw, None, &[value])
    }

    pub fn emit_unreachable(&mut self) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Unreachable, None, &[])
    }

    pub fn emit_missing_return(&mut self) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::MissingReturn, None, &[])
    }

    pub fn emit_discard(&mut self) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Discard, None, &[])
    }

    pub fn emit_checkpoint_object(&mut self, value: InstId) -> Result<InstId, IrError> {
        let ty = self.module.require(value)?.full_type();
        self.emit_inst(IrOp::CheckpointObject, ty, &[Some(value)])
    }

    pub fn emit_loop_exit_value(&mut self, value: InstId) -> Result<InstId, IrError> {
        let ty = self.module.require(value)?.full_type();
        self.emit_inst(IrOp::LoopExitValue, ty, &[Some(value)])
    }

    pub fn emit_report_checkpoint_store(
        &mut self,
        ty: InstId,
        original_function: InstId,
        store: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::ReportCheckpointStore, [ty, original_function, store])
    }

    pub fn emit_branch(
        &mut self,
        target: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let mut operands = vec![Some(target)];
        operands.extend_from_slice(arguments);
        self.emit_inst(IrOp::UnconditionalBranch, None, &operands)
    }

    pub fn emit_break(&mut self, target: InstId) -> Result<InstId, IrError> {
        self.emit_branch(target, &[])
    }

    pub fn emit_continue(&mut self, target: InstId) -> Result<InstId, IrError> {
        self.emit_branch(target, &[])
    }

    pub fn emit_loop(
        &mut self,
        target: InstId,
        on_break: InstId,
        on_continue: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        let mut operands = [Some(target), Some(on_break), Some(on_continue)].to_vec();
        operands.extend_from_slice(arguments);
        self.emit_inst(IrOp::Loop, None, &operands)
    }

    pub fn emit_conditional_branch(
        &mut self,
        condition: InstId,
        yes: InstId,
        no: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::ConditionalBranch,
            None,
            &[Some(condition), Some(yes), Some(no)],
        )
    }

    pub fn emit_if_else(
        &mut self,
        condition: impl Into<Option<InstId>>,
        yes: InstId,
        no: InstId,
        after: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::IfElse,
            None,
            &[condition.into(), Some(yes), Some(no), Some(after)],
        )
    }

    /// Returns the branch, true block, false block, and merge block. The function's block order
    /// is true, merge, false, matching the builder's allocation and append order.
    pub fn emit_if_else_with_blocks(
        &mut self,
        condition: impl Into<Option<InstId>>,
    ) -> Result<(InstId, InstId, InstId, InstId), IrError> {
        self.transact(|builder| {
            let yes = builder.create_block()?;
            let after = builder.create_block()?;
            let no = builder.create_block()?;
            let function = builder
                .insertion_function()?
                .ok_or(IrError::InvalidInstruction)?;
            for block in [yes, after, no] {
                builder.insert_with_undo(block, InsertLocation::AtEnd(function))?;
            }
            let branch = builder.emit_if_else(condition, yes, no, after)?;
            builder.set_insert_location(InsertLocation::AtEnd(yes));
            Ok((branch, yes, no, after))
        })
    }

    pub fn emit_if(
        &mut self,
        condition: InstId,
        yes: InstId,
        after: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_if_else(condition, yes, after, after)
    }

    /// Returns the branch, true block, and merge block. Emission continues in the true block.
    pub fn emit_if_with_blocks(
        &mut self,
        condition: InstId,
    ) -> Result<(InstId, InstId, InstId), IrError> {
        self.transact(|builder| {
            let yes = builder.create_block()?;
            let after = builder.create_block()?;
            let branch = builder.emit_if(condition, yes, after)?;
            builder.insert_block(yes)?;
            builder.insert_block(after)?;
            builder.set_insert_location(InsertLocation::AtEnd(yes));
            Ok((branch, yes, after))
        })
    }

    pub fn emit_loop_test(
        &mut self,
        condition: InstId,
        body: InstId,
        on_break: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_if_else(condition, body, on_break, body)
    }

    pub fn emit_switch(
        &mut self,
        condition: InstId,
        on_break: InstId,
        default: InstId,
        cases: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(
            IrOp::Switch,
            None,
            &[Some(condition), Some(on_break), Some(default)],
            &[cases],
        )
    }

    pub fn emit_global_generic_param(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.create_global(IrOp::GlobalGenericParam, ty, &[])
    }

    pub fn emit_bind_global_generic_param(
        &mut self,
        param: InstId,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::BindGlobalGenericParam,
            None,
            &[Some(param), Some(value)],
        )
    }

    pub fn add_bind_existential_slots_decoration(
        &mut self,
        value: InstId,
        arguments: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.get_basic_type(BaseType::Void)?;
            let decoration = builder.create_inst(
                IrOp::BindExistentialSlotsDecoration,
                Some(ty),
                &[],
                &[arguments],
            )?;
            builder.insert_with_undo(decoration, InsertLocation::AtStart(value))?;
            Ok(decoration)
        })
    }
}

/// kUnsizedArrayMagicLength from slang-syntax.h.
pub const UNSIZED_ARRAY_MAGIC_LENGTH: i64 = 0x7fff_ffff;

impl IrModule {
    pub fn int_value(&self, literal: InstId) -> Result<i64, IrError> {
        let inst = self.require(literal)?;
        if inst.op != IrOp::IntLit {
            return Err(IrError::InvalidPayload);
        }
        match inst.payload {
            InstPayload::Integer(bits) => Ok(bits as i64),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub fn array_size_value(&self, id: InstId) -> Result<i64, IrError> {
        if self.require(id)?.op != IrOp::IntLit && self.has_spec_const_rate(id)? {
            return Ok(UNSIZED_ARRAY_MAGIC_LENGTH);
        }
        self.int_value(id)
    }

    pub fn array_element_count(&self, ty: InstId) -> Result<Option<InstId>, IrError> {
        match self.require(ty)?.op.main_op() {
            IrOp::ArrayType => self
                .require(ty)?
                .operands()
                .nth(1)
                .ok_or(IrError::InvalidOperand),
            IrOp::UnsizedArrayType => Ok(None),
            _ => Err(IrError::InvalidInstruction),
        }
    }

    fn aggregate_type_at_index(
        &self,
        aggregate: &IrInst,
        index: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let index = self.int_value(index)? as usize;
        aggregate
            .operands()
            .nth(index)
            .ok_or(IrError::InvalidOperand)
    }
}

impl IrBuilder<'_> {
    pub fn emit_element_extract_as(
        &mut self,
        ty: Option<InstId>,
        base: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        if let Some(splat) = self
            .module
            .match_through_attributed_type(Some(base), |op| {
                op.main_op() == IrOp::MakeVectorFromScalar
            })?
        {
            return splat
                .operands()
                .next()
                .flatten()
                .ok_or(IrError::InvalidOperand);
        }
        let raw = self.module.require(base)?;
        if raw.op == IrOp::MakeArrayFromElement {
            return raw
                .operands()
                .next()
                .flatten()
                .ok_or(IrError::InvalidOperand);
        }
        if self
            .module
            .match_through_attributed_type(self.module.data_type(base)?, |op| {
                op.main_op() == IrOp::TupleType
            })?
            .is_some()
        {
            return self.emit_get_tuple_element(ty, base, index);
        }
        self.emit_inst(IrOp::GetElement, ty, &[Some(base), index.into()])
    }

    pub fn emit_element_extract(&mut self, base: InstId, index: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let source = builder.module.data_type(base)?;
            let composite = builder
                .module
                .match_through_attributed_type(source, |op| {
                    matches!(
                        op.main_op(),
                        IrOp::ArrayType
                            | IrOp::VectorType
                            | IrOp::CoopVectorType
                            | IrOp::MetalPackedVectorType
                            | IrOp::MatrixType
                            | IrOp::TupleType
                            | IrOp::TypePack
                    )
                })?
                .ok_or(IrError::InvalidPayload)?;
            let ty = match composite.op.main_op() {
                IrOp::TupleType | IrOp::TypePack => {
                    let element = builder.module.aggregate_type_at_index(composite, index)?;
                    return builder.emit_get_tuple_element(element, base, index);
                }
                IrOp::MatrixType => {
                    let row = [
                        composite.operands().next().flatten(),
                        composite.operands().nth(2).flatten(),
                    ];
                    Some(builder.get_type(IrOp::VectorType, &row)?)
                }
                _ => Some(
                    composite
                        .operands()
                        .next()
                        .flatten()
                        .ok_or(IrError::InvalidOperand)?,
                ),
            };
            builder.emit_element_extract_as(ty, base, index)
        })
    }

    pub fn emit_element_extract_at_index(
        &mut self,
        base: InstId,
        index: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let index = builder.get_default_int_value(index)?;
            builder.emit_element_extract(base, index)
        })
    }

    pub fn emit_element_extract_chain(
        &mut self,
        mut base: InstId,
        accesses: &[InstId],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            for &access in accesses {
                let key = builder
                    .module
                    .match_id_through_attributed_type(Some(access), |op| {
                        op.main_op() == IrOp::StructKey
                    })?;
                if let Some(key) = key {
                    // The access-chain form enumerates the matched struct's fields.
                    let ty = builder.module.match_id_through_attributed_type(
                        builder.module.data_type(base)?,
                        |op| op.main_op() == IrOp::StructType,
                    )?;
                    let ty = builder.module.struct_field_type(ty, key, false)?;
                    base = builder.emit_field_extract_as(ty, base, key)?;
                } else {
                    base = builder.emit_element_extract(base, access)?;
                }
            }
            Ok(base)
        })
    }

    pub fn emit_element_address_as(
        &mut self,
        ty: impl Into<Option<InstId>>,
        base: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = ty
                .into()
                .map(|ty| builder.maybe_propagate_address_space(base, ty))
                .transpose()?;
            builder.emit_inst(IrOp::GetElementPtr, ty, &[Some(base), index.into()])
        })
    }

    pub fn emit_element_address_at_index(
        &mut self,
        base: InstId,
        index: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let index = builder.get_default_int_value(index)?;
            builder.emit_element_address(base, index)
        })
    }

    pub fn emit_element_address(
        &mut self,
        base: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        let index = index.into();
        self.transact(|builder| {
            let default_layout = builder.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            let base_type = builder
                .module
                .data_type(base)?
                .ok_or(IrError::InvalidPayload)?;
            let base_type = builder.module.unqualified_data_type(base_type)?;
            let ptr = builder.module.require(base_type)?;
            let mut address = AddressSpace::Generic as u64;
            let mut access = AccessQualifier::ReadWrite as u64;
            let mut layout = Some(default_layout);
            let pointee = if ptr.op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase) {
                (access, address, layout) = builder.module.pointer_type_qualifiers(base_type)?;
                if address == AddressSpace::Generic as u64
                    && builder
                        .module
                        .match_through_attributed_type(builder.module.rate(base)?, |op| {
                            op.main_op() == IrOp::GroupSharedRate
                        })?
                        .is_some()
                {
                    address = AddressSpace::GroupShared as u64;
                }
                ptr.operands().next().flatten()
            } else if ptr
                .op
                .is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
            {
                ptr.operands().next().flatten()
            } else {
                None
            };
            let actual = builder
                .module
                .unqualified_data_type(pointee.ok_or(IrError::InvalidPayload)?)?;
            if builder
                .module
                .require(actual)?
                .op
                .is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
            {
                return Ok(base);
            }
            let element_type = match builder.element_type(Some(actual))? {
                Some(element) => element,
                None => {
                    let tuple = builder
                        .module
                        .match_through_attributed_type(Some(actual), |op| {
                            op.main_op() == IrOp::TupleType
                        })?
                        .ok_or(IrError::InvalidPayload)?;
                    builder
                        .module
                        .aggregate_type_at_index(tuple, index.ok_or(IrError::InvalidOperand)?)?
                        .ok_or(IrError::InvalidOperand)?
                }
            };
            let ty = builder.get_pointer_type_raw(
                IrOp::PtrType,
                element_type,
                access,
                address,
                layout,
            )?;
            builder.emit_inst(IrOp::GetElementPtr, Some(ty), &[Some(base), index])
        })
    }

    fn element_type(&mut self, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
        let Some(ty) = ty else {
            return Ok(None);
        };
        let ty = self.module.unqualified_data_type(ty)?;
        let inst = self.module.require(ty)?;
        let op = inst.op.main_op();
        if op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType) {
            return Ok(Some(ty));
        }
        if op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            || matches!(
                op,
                IrOp::VectorType
                    | IrOp::MetalPackedVectorType
                    | IrOp::CoopVectorType
                    | IrOp::CoopMatrixType
                    | IrOp::HLSLInputPatchType
            )
        {
            return inst.operands().next().ok_or(IrError::InvalidOperand);
        }
        if op == IrOp::MatrixType {
            let row = [
                inst.operands().next().flatten(),
                inst.operands().nth(2).flatten(),
            ];
            return self.get_type(IrOp::VectorType, &row).map(Some);
        }
        Ok(None)
    }

    pub fn emit_element_address_chain(
        &mut self,
        base: InstId,
        accesses: &[InstId],
        types: Option<&[InstId]>,
    ) -> Result<InstId, IrError> {
        self.emit_element_address_chain_impl(base, accesses, types)
    }

    pub(crate) fn emit_element_address_chain_impl<T: Copy + Into<Option<InstId>>>(
        &mut self,
        mut base: InstId,
        accesses: &[T],
        types: Option<&[T]>,
    ) -> Result<InstId, IrError> {
        if types.is_some_and(|types| types.len() < accesses.len()) {
            return Err(IrError::InvalidOperand);
        }
        self.transact(|builder| {
            for (index, &access) in accesses.iter().enumerate() {
                let access = access.into();
                let key = builder
                    .module
                    .match_id_through_attributed_type(access, |op| {
                        op.main_op() == IrOp::StructKey
                    })?;
                base = match (types.map(|types| types[index].into()), key) {
                    (Some(ty), Some(key)) => builder.emit_field_address_as(
                        ty.ok_or(IrError::InvalidOperand)?,
                        base,
                        key,
                    )?,
                    (Some(ty), None) => builder.emit_element_address_as(ty, base, access)?,
                    (None, Some(key)) => builder.emit_field_address(base, key)?,
                    (None, None) => builder.emit_element_address(base, access)?,
                };
            }
            Ok(base)
        })
    }

    pub fn emit_update_element(
        &mut self,
        base: InstId,
        index: InstId,
        new_value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_update_element_chain(base, &[Some(index)], new_value)
    }

    pub fn emit_update_element_at_index(
        &mut self,
        base: InstId,
        index: i64,
        new_value: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let index = builder.get_default_int_value(index)?;
            builder.emit_update_element(base, index, new_value)
        })
    }

    pub fn emit_update_element_chain(
        &mut self,
        base: InstId,
        accesses: &[Option<InstId>],
        new_value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        let ty = self.module.require(base)?.full_type();
        let mut args = vec![Some(base), new_value.into()];
        args.extend_from_slice(accesses);
        self.emit_inst(IrOp::UpdateElement, ty, &args)
    }

    pub fn emit_get_offset_ptr(
        &mut self,
        base: InstId,
        offset: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        let ty = self.module.data_type(base)?;
        self.emit_inst(IrOp::GetOffsetPtr, ty, &[Some(base), offset.into()])
    }

    pub fn emit_get_address(
        &mut self,
        ty: Option<InstId>,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::GetAddress, ty, &[Some(value)])
    }
}

impl IrBuilder<'_> {
    pub fn emit_metal_set_vertex(
        &mut self,
        index: InstId,
        vertex: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::MetalSetVertex, [index, vertex])
    }

    pub fn emit_metal_set_primitive(
        &mut self,
        index: InstId,
        primitive: InstId,
    ) -> Result<InstId, IrError> {
        // The pinned builder uses MetalSetVertex for this constructor as well.
        self.emit_void(IrOp::MetalSetVertex, [index, primitive])
    }

    pub fn emit_metal_set_indices(
        &mut self,
        index: InstId,
        indices: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::MetalSetVertex, [index, indices])
    }

    pub fn emit_swizzle_set(
        &mut self,
        ty: Option<InstId>,
        base: InstId,
        source: impl Into<Option<InstId>>,
        indices: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(
            IrOp::SwizzleSet,
            ty,
            &[Some(base), source.into()],
            &[indices],
        )
    }

    pub fn emit_swizzle_set_indices(
        &mut self,
        ty: Option<InstId>,
        base: InstId,
        source: InstId,
        indices: &[u64],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let indices = builder.swizzle_index_literals(indices.iter().copied())?;
            builder.emit_swizzle_set(ty, base, source, &indices)
        })
    }

    pub fn emit_swizzled_store(
        &mut self,
        dest: InstId,
        source: InstId,
        indices: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.emit_with_operand_lists(
            IrOp::SwizzledStore,
            None,
            &[Some(dest), Some(source)],
            &[indices],
        )
    }

    pub fn emit_swizzled_store_indices(
        &mut self,
        dest: InstId,
        source: InstId,
        indices: &[u64],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let indices = builder.swizzle_index_literals(indices.iter().copied())?;
            builder.emit_swizzled_store(dest, source, &indices)
        })
    }

    pub fn emit_matrix_swizzle_store(
        &mut self,
        dest: InstId,
        source: InstId,
        indices: &[(u32, u32)],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let indices = builder.swizzle_index_literals(
                indices
                    .iter()
                    .flat_map(|&(row, column)| [u64::from(row), u64::from(column)]),
            )?;
            let args = [Some(dest), Some(source)]
                .into_iter()
                .chain(indices)
                .collect::<Vec<_>>();
            builder.emit_inst(IrOp::MatrixSwizzleStore, None, &args)
        })
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypeLayoutRuleName {
    Natural = 0,
    Std430 = 1,
    Std140 = 2,
    D3DConstantBuffer = 3,
    MetalParameterBlock = 4,
    C = 5,
    CUDA = 6,
    LLVM = 7,
    Count = 8,
}

impl TypeLayoutRuleName {
    pub const SCALAR: Self = Self::Natural;
}

impl IrBuilder<'_> {
    pub fn emit_extract_tagged_union_tag(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::ExtractTaggedUnionTag, BaseType::UInt, &[Some(value)])
    }

    pub fn emit_extract_tagged_union_payload(
        &mut self,
        ty: InstId,
        value: InstId,
        tag: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::ExtractTaggedUnionPayload,
            Some(ty),
            &[Some(value), Some(tag)],
        )
    }

    pub fn emit_size_of(&mut self, ty: InstId, layout: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::SizeOf, BaseType::Int, &[Some(ty), layout])
    }

    pub fn emit_align_of(&mut self, ty: InstId, layout: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::AlignOf, BaseType::Int, &[Some(ty), layout])
    }

    pub fn emit_count_of(&mut self, ty: InstId, sized_type: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::CountOf, Some(ty), &[Some(sized_type)])
    }

    pub fn emit_cast_ptr_to_bool(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::CastPtrToBool, BaseType::Bool, &[Some(value)])
    }

    pub fn emit_cast_ptr_to_int(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::CastPtrToInt, BaseType::UInt64, &[Some(value)])
    }

    pub fn emit_make_storage_type_lowering_config(
        &mut self,
        address_space: AddressSpace,
        rule: TypeLayoutRuleName,
        lower_to_physical_type: bool,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let uint = builder.get_basic_type(BaseType::UInt64)?;
            let address_space = builder.get_int_value(uint, address_space as u64 as i64)?;
            let rule = builder.get_int_value(uint, rule as i64)?;
            let lower = builder.get_int_value(uint, i64::from(lower_to_physical_type))?;
            builder.emit_void(
                IrOp::MakeStorageTypeLoweringConfig,
                [address_space, rule, lower],
            )
        })
    }

    pub fn emit_cast_storage_to_logical(
        &mut self,
        ty: InstId,
        value: InstId,
        config: InstId,
    ) -> Result<InstId, IrError> {
        if self.module.data_type(value)? == Some(ty) {
            return Ok(value);
        }
        self.emit_inst(
            IrOp::CastStorageToLogical,
            Some(ty),
            &[Some(value), Some(config)],
        )
    }

    pub fn emit_cast_storage_to_logical_deref(
        &mut self,
        ty: InstId,
        value: InstId,
        config: InstId,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let source_type = builder.module.data_type(value)?;
            if builder.pointed_to_type(source_type)? == Some(ty) {
                return builder.emit_load_as(Some(ty), value);
            }
            builder.emit_inst(
                IrOp::CastStorageToLogicalDeref,
                Some(ty),
                &[Some(value), Some(config)],
            )
        })
    }

    pub fn emit_global_constant(&mut self, ty: InstId) -> Result<InstId, IrError> {
        self.create_global(IrOp::GlobalConstant, Some(ty), &[])
    }

    pub fn emit_global_constant_with_value(
        &mut self,
        ty: InstId,
        initializer: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.create_global(IrOp::GlobalConstant, Some(ty), &[initializer])
    }

    pub fn emit_wave_mask_ballot(
        &mut self,
        ty: InstId,
        mask: InstId,
        condition: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::WaveMaskBallot,
            Some(ty),
            &[Some(mask), condition.into()],
        )
    }

    pub fn emit_wave_mask_match(
        &mut self,
        ty: InstId,
        mask: InstId,
        value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::WaveMaskMatch, Some(ty), &[Some(mask), value.into()])
    }

    pub fn emit_constexpr_select(
        &mut self,
        ty: InstId,
        condition: InstId,
        on_true: InstId,
        on_false: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(
            IrOp::ConstexprSelect,
            Some(ty),
            &[Some(condition), Some(on_true), Some(on_false)],
        )
    }

    pub fn emit_bit_cast(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BitCast, Some(ty), &[Some(value)])
    }

    pub fn emit_cast_int_to_ptr(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::CastIntToPtr, Some(ty), &[Some(value)])
    }

    pub fn emit_bit_not(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BitNot, Some(ty), &[Some(value)])
    }

    pub fn emit_neg(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Neg, Some(ty), &[Some(value)])
    }

    pub fn emit_not(
        &mut self,
        ty: InstId,
        value: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Not, Some(ty), &[value.into()])
    }

    pub fn emit_constexpr_neg(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprNeg, Some(ty), &[Some(value)])
    }

    pub fn emit_constexpr_bit_not(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprBitNot, Some(ty), &[Some(value)])
    }

    pub fn emit_constexpr_not(&mut self, ty: InstId, value: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprNot, Some(ty), &[Some(value)])
    }

    pub fn emit_bit_and(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BitAnd, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_bit_or(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::BitOr, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_add(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Add, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_sub(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Sub, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_mul(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Mul, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_div(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Div, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_add(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprAdd, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_sub(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprSub, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_mul(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprMul, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_div(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprDiv, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_i_rem(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprIRem, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_shl(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprShl, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_shr(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprShr, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_bit_and(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprBitAnd, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_bit_or(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprBitOr, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_bit_xor(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprBitXor, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_eql(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprEql, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_neq(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprNeq, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_greater(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprGreater, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_less(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprLess, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_geq(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprGeq, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_leq(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprLeq, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_and(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprAnd, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_constexpr_or(
        &mut self,
        ty: InstId,
        left: InstId,
        right: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ConstexprOr, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_shr(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Rsh, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_shl(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Lsh, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_and(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::And, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_or(&mut self, ty: InstId, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::Or, Some(ty), &[Some(left), Some(right)])
    }

    pub fn emit_eql(&mut self, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::Eql, BaseType::Bool, &[Some(left), Some(right)])
    }

    pub fn emit_neq(&mut self, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::Neq, BaseType::Bool, &[Some(left), Some(right)])
    }

    pub fn emit_less(&mut self, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::Less, BaseType::Bool, &[Some(left), Some(right)])
    }

    pub fn emit_geq(&mut self, left: InstId, right: InstId) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::Geq, BaseType::Bool, &[Some(left), Some(right)])
    }
}

impl IrBuilder<'_> {
    pub(crate) fn native_pointee_for_managed_type(&self, ty: InstId) -> Result<InstId, IrError> {
        let inst = self.module.require(ty)?;
        match inst.op() {
            IrOp::InterfaceType => Ok(ty),
            IrOp::ComPtrType => inst
                .operands()
                .next()
                .flatten()
                .ok_or(IrError::InvalidOperand),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub fn emit_get_native_ptr(&mut self, mut value: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let mut visited = HashSet::new();
            let ty = loop {
                let ty = builder
                    .module
                    .data_type(value)?
                    .ok_or(IrError::InvalidPayload)?;
                if builder.module.require(ty)?.op() != IrOp::ExtractExistentialType {
                    break ty;
                }
                if !visited.insert(value) {
                    return Err(IrError::CyclicDependency);
                }
                value = builder
                    .module
                    .require(value)?
                    .operands()
                    .next()
                    .flatten()
                    .ok_or(IrError::InvalidOperand)?;
            };
            let pointee = builder.native_pointee_for_managed_type(ty)?;
            let native_ptr = builder.get_type(IrOp::NativePtrType, &[Some(pointee)])?;
            builder.emit_inst(IrOp::GetNativePtr, Some(native_ptr), &[Some(value)])
        })
    }

    pub fn emit_managed_ptr_attach(
        &mut self,
        ptr: InstId,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_void(IrOp::ManagedPtrAttach, [ptr, value])
    }

    pub fn emit_managed_ptr_detach(
        &mut self,
        ty: InstId,
        managed: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::ManagedPtrDetach, Some(ty), &[Some(managed)])
    }

    pub fn emit_get_managed_ptr_write_ref(&mut self, ptr: InstId) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder.module.data_type(ptr)?;
            let pointer = builder
                .module
                .match_through_attributed_type(ty, |op| {
                    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                })?
                .ok_or(IrError::InvalidPayload)?;
            let managed = pointer
                .operands()
                .next()
                .flatten()
                .ok_or(IrError::InvalidOperand)?;
            let pointee = builder.native_pointee_for_managed_type(managed)?;
            let native = builder.get_type(IrOp::NativePtrType, &[Some(pointee)])?;
            let address = builder.get_type(IrOp::PtrType, &[Some(native)])?;
            builder.emit_inst(IrOp::GetManagedPtrWriteRef, Some(address), &[Some(ptr)])
        })
    }

    pub fn emit_gpu_foreach(&mut self, operands: &[Option<InstId>]) -> Result<InstId, IrError> {
        self.emit_with_basic_result(IrOp::GpuForeach, BaseType::Void, operands)
    }

    pub fn emit_generic_asm(&mut self, text: &[u8]) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let text = builder.get_string_value(text)?;
            builder.emit_inst(IrOp::GenericAsm, None, &[Some(text)])
        })
    }

    pub fn emit_rw_structured_buffer_get_element_ptr(
        &mut self,
        buffer: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let ty = builder
                .module
                .data_type(buffer)?
                .ok_or(IrError::InvalidPayload)?;
            builder
                .module
                .structured_buffer_type(Some(ty))?
                .ok_or(IrError::InvalidPayload)?;
            let elem = builder.module.require(ty)?.checked_operand(0)?;
            let pointer = builder.get_type(IrOp::PtrType, &[elem])?;
            builder.emit_inst(
                IrOp::RWStructuredBufferGetElementPtr,
                Some(pointer),
                &[Some(buffer), index.into()],
            )
        })
    }

    pub fn emit_rw_structured_buffer_get_element_ptr_as(
        &mut self,
        ty: InstId,
        buffer: InstId,
        index: impl Into<Option<InstId>>,
    ) -> Result<InstId, IrError> {
        let buffer_type = self.module.data_type(buffer)?;
        self.module
            .structured_buffer_type(buffer_type)?
            .ok_or(IrError::InvalidPayload)?;
        self.emit_inst(
            IrOp::RWStructuredBufferGetElementPtr,
            Some(ty),
            &[Some(buffer), index.into()],
        )
    }

    /// IR constants are interned. Marking one index would also mark every
    /// unrelated access that uses the same dynamically uniform constant.
    pub fn add_spirv_non_uniform_resource_decoration(
        &mut self,
        value: InstId,
    ) -> Result<(), IrError> {
        if self
            .module
            .match_through_attributed_type(Some(value), |op| {
                op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
            })?
            .is_none()
        {
            self.add_decoration(value, IrOp::SPIRVNonUniformResourceDecoration, &[])?;
        }
        Ok(())
    }

    pub fn emit_non_uniform_resource_index_inst(
        &mut self,
        value: InstId,
    ) -> Result<InstId, IrError> {
        let ty = self.module.require(value)?.full_type();
        self.emit_inst(IrOp::NonUniformResourceIndex, ty, &[Some(value)])
    }
}

impl IrBuilder<'_> {
    pub fn emit_spirv_asm(&mut self, ty: Option<InstId>) -> Result<InstId, IrError> {
        self.emit_inst(IrOp::SPIRVAsm, ty, &[])
    }

    fn require_spirv_asm_parent(&self) -> Result<(), IrError> {
        let parent = self.context.insert.parent(self.module)?;
        if self
            .module
            .match_through_attributed_type(parent, |op| op.main_op() == IrOp::SPIRVAsm)?
            .is_none()
        {
            return Err(IrError::InvalidInstruction);
        }
        Ok(())
    }

    fn emit_spirv_asm_operand_with_full_type(
        &mut self,
        op: IrOp,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        let ty = self.module.require(value)?.full_type();
        self.emit_inst(op, ty, &[Some(value)])
    }

    fn emit_spirv_asm_type_operand(
        &mut self,
        op: IrOp,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.transact(|builder| {
            let ty = builder.get_type(IrOp::TypeType, &[])?;
            builder.emit_inst(op, Some(ty), &[Some(element)])
        })
    }

    pub fn create_spirv_asm_operand_inst(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        let ty = self.module.require(value)?.full_type();
        self.create_inst(IrOp::SPIRVAsmOperandInst, ty, &[Some(value)], &[])
    }

    pub fn emit_spirv_asm_operand_enum_with_type(
        &mut self,
        value: InstId,
        constant_type: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        let ty = self.module.require(value)?.full_type();
        self.emit_inst(IrOp::SPIRVAsmOperandEnum, ty, &[Some(value), constant_type])
    }

    pub fn emit_spirv_asm_operand_builtin_var(
        &mut self,
        ty: Option<InstId>,
        builtin: InstId,
    ) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_inst(IrOp::SPIRVAsmOperandBuiltinVar, ty, &[Some(builtin)])
    }

    pub fn emit_spirv_asm_inst(
        &mut self,
        opcode: InstId,
        operands: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.transact(|builder| {
            let ty = builder.get_basic_type(BaseType::Void)?;
            builder.emit_with_operand_lists(
                IrOp::SPIRVAsmInst,
                Some(ty),
                &[Some(opcode)],
                &[operands],
            )
        })
    }

    pub fn emit_spirv_asm_operand_literal(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(IrOp::SPIRVAsmOperandLiteral, value)
    }

    pub fn emit_spirv_asm_operand_inst(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(IrOp::SPIRVAsmOperandInst, value)
    }

    pub fn emit_spirv_asm_operand_convert_texel(
        &mut self,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(IrOp::SPIRVAsmOperandConvertTexel, value)
    }

    pub fn emit_spirv_asm_operand_ray_payload_from_location(
        &mut self,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(
            IrOp::SPIRVAsmOperandRayPayloadFromLocation,
            value,
        )
    }

    pub fn emit_spirv_asm_operand_ray_attribute_from_location(
        &mut self,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(
            IrOp::SPIRVAsmOperandRayAttributeFromLocation,
            value,
        )
    }

    pub fn emit_spirv_asm_operand_ray_callable_from_location(
        &mut self,
        value: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(
            IrOp::SPIRVAsmOperandRayCallableFromLocation,
            value,
        )
    }

    pub fn emit_spirv_asm_operand_id(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(IrOp::SPIRVAsmOperandId, value)
    }

    pub fn emit_spirv_asm_operand_enum(&mut self, value: InstId) -> Result<InstId, IrError> {
        self.emit_spirv_asm_operand_with_full_type(IrOp::SPIRVAsmOperandEnum, value)
    }

    pub fn emit_spirv_asm_operand_result(&mut self) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_void(IrOp::SPIRVAsmOperandResult, [])
    }

    pub fn emit_spirv_asm_operand_glsl_450_set(&mut self) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_void(IrOp::SPIRVAsmOperandGLSL450Set, [])
    }

    pub fn emit_spirv_asm_operand_debug_printf_set(&mut self) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_void(IrOp::SPIRVAsmOperandDebugPrintfSet, [])
    }

    pub fn emit_spirv_asm_operand_truncate(&mut self) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_void(IrOp::SPIRVAsmOperandTruncate, [])
    }

    pub fn emit_spirv_asm_operand_entry_point(&mut self) -> Result<InstId, IrError> {
        self.require_spirv_asm_parent()?;
        self.emit_void(IrOp::SPIRVAsmOperandEntryPoint, [])
    }

    pub fn emit_spirv_asm_operand_sampled_type(
        &mut self,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_type_operand(IrOp::SPIRVAsmOperandSampledType, element)
    }

    pub fn emit_spirv_asm_operand_image_type(
        &mut self,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_type_operand(IrOp::SPIRVAsmOperandImageType, element)
    }

    pub fn emit_spirv_asm_operand_sampled_image_type(
        &mut self,
        element: InstId,
    ) -> Result<InstId, IrError> {
        self.emit_spirv_asm_type_operand(IrOp::SPIRVAsmOperandSampledImageType, element)
    }
}

/* Parameter category values come from include/slang.h. */
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct ParameterCategory(u32);

#[allow(non_upper_case_globals)]
impl ParameterCategory {
    pub const None: Self = Self(0);
    pub const Mixed: Self = Self(1);
    pub const ConstantBuffer: Self = Self(2);
    pub const ShaderResource: Self = Self(3);
    pub const UnorderedAccess: Self = Self(4);
    pub const VaryingInput: Self = Self(5);
    pub const VaryingOutput: Self = Self(6);
    pub const SamplerState: Self = Self(7);
    pub const Uniform: Self = Self(8);
    pub const DescriptorTableSlot: Self = Self(9);
    pub const SpecializationConstant: Self = Self(10);
    pub const PushConstantBuffer: Self = Self(11);
    pub const RegisterSpace: Self = Self(12);
    pub const GenericResource: Self = Self(13);
    pub const RayPayload: Self = Self(14);
    pub const HitAttributes: Self = Self(15);
    pub const CallablePayload: Self = Self(16);
    pub const ShaderRecord: Self = Self(17);
    pub const ExistentialTypeParam: Self = Self(18);
    pub const ExistentialObjectParam: Self = Self(19);
    pub const SubElementRegisterSpace: Self = Self(20);
    pub const InputAttachmentIndex: Self = Self(21);
    pub const MetalArgumentBufferElement: Self = Self(22);
    pub const MetalAttribute: Self = Self(23);
    pub const MetalPayload: Self = Self(24);
    pub const MetalBuffer: Self = Self::ConstantBuffer;
    pub const MetalTexture: Self = Self::ShaderResource;
    pub const MetalSampler: Self = Self::SamplerState;
    pub const VertexInput: Self = Self::VaryingInput;
    pub const FragmentOutput: Self = Self::VaryingOutput;
    pub const COUNT: usize = 25;
    pub const COUNT_V1: Self = Self::InputAttachmentIndex;

    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    fn layout_index(self) -> Result<usize, IrError> {
        let index = self.0 as usize;
        if index >= Self::COUNT {
            return Err(IrError::InvalidPayload);
        }
        Ok(index)
    }

    pub fn flag(self) -> Result<u32, IrError> {
        1u32.checked_shl(self.0).ok_or(IrError::InvalidPayload)
    }
}

pub type LayoutResourceKind = ParameterCategory;

/// Layout size encoding from source/slang/layout-and-binding/slang-type-layout.h.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct LayoutSize(usize);

impl LayoutSize {
    pub const ZERO: Self = Self(0);
    pub const INFINITE: Self = Self(usize::MAX);
    pub const INVALID: Self = Self(usize::MAX - 1);
    pub const MAX_FINITE: usize = usize::MAX - 2;

    pub const fn from_raw(raw: usize) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> usize {
        self.0
    }

    pub const fn is_infinite(self) -> bool {
        self.0 == Self::INFINITE.0
    }

    pub const fn is_invalid(self) -> bool {
        self.0 == Self::INVALID.0
    }

    pub const fn finite_value(self) -> Option<usize> {
        if self.0 <= Self::MAX_FINITE {
            Some(self.0)
        } else {
            None
        }
    }

    fn stride_in_bytes(self, alignment: i64) -> Self {
        let Some(size) = self.finite_value() else {
            return self;
        };
        if size == 0 {
            return Self::ZERO;
        }
        let mask = i64::from((alignment as i32).wrapping_sub(1));
        Self(((size as i64).wrapping_add(mask) & !mask) as usize)
    }
}

impl std::ops::Mul for LayoutSize {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        if self.is_invalid() || rhs.is_invalid() {
            Self::INVALID
        } else if self == Self::ZERO || rhs == Self::ZERO {
            Self::ZERO
        } else if self.is_infinite() || rhs.is_infinite() {
            Self::INFINITE
        } else {
            self.raw()
                .checked_mul(rhs.raw())
                .filter(|&n| n <= Self::MAX_FINITE)
                .map_or(Self::INVALID, Self::from_raw)
        }
    }
}

impl std::ops::AddAssign for LayoutSize {
    fn add_assign(&mut self, rhs: Self) {
        *self = match (self.finite_value(), rhs.finite_value()) {
            (Some(left), Some(right)) => match left.checked_add(right) {
                Some(sum) if sum <= Self::MAX_FINITE => Self(sum),
                _ => Self::INVALID,
            },
            _ if self.is_invalid() || rhs.is_invalid() => Self::INVALID,
            _ => Self::INFINITE,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct LayoutOffset(usize);

impl LayoutOffset {
    pub const INVALID: Self = Self(LayoutSize::INVALID.raw());

    pub const fn from_raw(raw: usize) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> usize {
        self.0
    }

    pub const fn is_invalid(self) -> bool {
        self.0 == Self::INVALID.0
    }
}

impl IrBuilder<'_> {
    pub fn add_high_level_decl_decoration(
        &mut self,
        target: InstId,
        decl_address: usize,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let void = builder.get_basic_type(BaseType::Void)?;
            let pointer = builder.get_type(IrOp::PtrType, &[Some(void)])?;
            let decl = builder.get_ptr_value(pointer, decl_address)?;
            builder.add_decoration(target, IrOp::HighLevelDeclDecoration, &[Some(decl)])
        })
    }

    pub fn add_layout_decoration(
        &mut self,
        target: InstId,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::LayoutDecoration, &[layout])
    }

    pub fn get_type_size_attr(
        &mut self,
        kind: LayoutResourceKind,
        size: LayoutSize,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let kind = builder.get_default_int_value(i64::from(kind.raw()))?;
            let size = builder.get_default_int_value(size.raw() as i64)?;
            builder.get_attr(IrOp::TypeSizeAttr, &[Some(kind), Some(size)])
        })
    }

    pub fn get_type_alignment_attr(
        &mut self,
        alignment: i64,
        kind: LayoutResourceKind,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let alignment = builder.get_default_int_value(alignment)?;
            if kind == LayoutResourceKind::Uniform {
                return builder.get_attr(IrOp::TypeAlignmentAttr, &[Some(alignment)]);
            }
            let kind = builder.get_default_int_value(i64::from(kind.raw()))?;
            builder.get_attr(IrOp::TypeAlignmentAttr, &[Some(alignment), Some(kind)])
        })
    }

    pub fn get_var_offset_attr(
        &mut self,
        kind: LayoutResourceKind,
        offset: usize,
        space: usize,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let kind = builder.get_default_int_value(i64::from(kind.raw()))?;
            let offset = builder.get_default_int_value(offset as i64)?;
            let mut operands = vec![Some(kind), Some(offset)];
            if space != 0 {
                operands.push(Some(builder.get_default_int_value(space as i64)?));
            }
            builder.get_attr(IrOp::VarOffsetAttr, &operands)
        })
    }

    pub fn get_field_layout_attr(
        &mut self,
        key: InstId,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.get_attr(IrOp::StructFieldLayoutAttr, &[Some(key), layout])
    }

    pub fn get_tuple_field_layout_attr(
        &mut self,
        layout: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.get_attr(IrOp::TupleFieldLayoutAttr, &[layout])
    }

    pub fn get_case_type_layout_attr(&mut self, layout: Option<InstId>) -> Result<InstId, IrError> {
        self.get_attr(IrOp::CaseTypeLayoutAttr, &[layout])
    }

    pub fn get_semantic_attr(
        &mut self,
        op: IrOp,
        name: &[u8],
        index: usize,
    ) -> Result<InstId, IrError> {
        if !op.is_in(IrOp::FirstSemanticAttr, IrOp::LastSemanticAttr) {
            return Err(IrError::InvalidInstruction);
        }
        self.transact(|builder| {
            let name = builder.get_string_value(name)?;
            let index = builder.get_default_int_value(index as i64)?;
            builder.get_attr(op, &[Some(name), Some(index)])
        })
    }

    pub fn get_stage_attr(&mut self, stage: Stage) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let stage = builder.get_default_int_value(i64::from(stage.raw()))?;
            builder.get_attr(IrOp::StageAttr, &[Some(stage)])
        })
    }

    pub fn get_type_layout(
        &mut self,
        op: IrOp,
        operands: &[Option<InstId>],
    ) -> Result<InstId, IrError> {
        if !op.is_in(IrOp::FirstTypeLayout, IrOp::LastTypeLayout) {
            return Err(IrError::InvalidInstruction);
        }
        self.get_layout(op, operands)
    }

    pub fn get_var_layout(&mut self, operands: &[Option<InstId>]) -> Result<InstId, IrError> {
        self.get_layout(IrOp::VarLayout, operands)
    }

    pub fn get_entry_point_layout(
        &mut self,
        params: Option<InstId>,
        result: Option<InstId>,
    ) -> Result<InstId, IrError> {
        self.get_layout(IrOp::EntryPointLayout, &[params, result])
    }

    fn get_layout(&mut self, op: IrOp, operands: &[Option<InstId>]) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let void = builder.get_basic_type(BaseType::Void)?;
            builder.create_inst(op, Some(void), operands, &[])
        })
    }
}

impl IrInst {
    pub(crate) fn checked_operand(&self, index: usize) -> Result<Option<InstId>, IrError> {
        self.operands().nth(index).ok_or(IrError::InvalidOperand)
    }

    pub(crate) fn required_operand(&self, index: usize) -> Result<InstId, IrError> {
        self.checked_operand(index)?.ok_or(IrError::InvalidOperand)
    }
}

impl IrModule {
    fn required_layout_inst(
        &self,
        id: InstId,
        accepts: impl Fn(IrOp) -> bool,
    ) -> Result<&IrInst, IrError> {
        self.match_through_attributed_type(Some(id), accepts)?
            .ok_or(IrError::InvalidInstruction)?;
        self.require(id)
    }

    fn required_layout_attr(
        &self,
        id: InstId,
        accepts: impl Fn(IrOp) -> bool,
    ) -> Result<&IrInst, IrError> {
        let attr = self.require(id)?;
        if !accepts(attr.op()) {
            return Err(IrError::InvalidInstruction);
        }
        Ok(attr)
    }

    fn required_int_operand(&self, inst: &IrInst, index: usize) -> Result<i64, IrError> {
        self.int_value(inst.required_operand(index)?)
    }

    fn type_layout_id(&self, id: InstId) -> Result<InstId, IrError> {
        self.match_id_through_attributed_type(Some(id), |op| {
            op.is_in(IrOp::FirstTypeLayout, IrOp::LastTypeLayout)
        })?
        .ok_or(IrError::InvalidInstruction)
    }

    fn type_layout(&self, id: InstId) -> Result<&IrInst, IrError> {
        self.type_layout_id(id)?;
        self.require(id)
    }

    /// Returns the first contiguous run of operands with the requested attribute type.
    pub fn attribute_run(&self, id: InstId, kind: IrOp) -> Result<Vec<InstId>, IrError> {
        self.attribute_run_in(self.require(id)?, kind)
    }

    fn attribute_run_in(&self, inst: &IrInst, kind: IrOp) -> Result<Vec<InstId>, IrError> {
        let mut run = Vec::new();
        for operand in self.attributes_in(inst)? {
            if self
                .match_through_attributed_type(operand, |op| op.main_op() == kind)?
                .is_some()
            {
                run.push(operand.expect("matching attribute operand"));
            } else if !run.is_empty() {
                break;
            }
        }
        Ok(run)
    }

    pub fn find_attr(&self, id: InstId, kind: IrOp) -> Result<Option<InstId>, IrError> {
        self.find_attr_in(self.require(id)?, kind)
    }

    fn find_attr_in(&self, inst: &IrInst, kind: IrOp) -> Result<Option<InstId>, IrError> {
        for operand in self.attributes_in(inst)? {
            if let Some(attr) =
                self.match_id_through_attributed_type(operand, |op| op.main_op() == kind)?
            {
                return Ok(Some(attr));
            }
        }
        Ok(None)
    }

    pub fn layout_attr_kind(&self, attr: InstId) -> Result<LayoutResourceKind, IrError> {
        let attr = self.required_layout_attr(attr, |op| {
            op.is_in(
                IrOp::FirstLayoutResourceInfoAttr,
                IrOp::LastLayoutResourceInfoAttr,
            ) || op.main_op() == IrOp::TypeAlignmentAttr
        })?;
        let kind = if attr.op().main_op() == IrOp::TypeAlignmentAttr {
            let Some(kind) = attr.operands().nth(1).flatten() else {
                return Ok(LayoutResourceKind::Uniform);
            };
            self.int_value(kind)?
        } else {
            self.required_int_operand(attr, 0)?
        };
        Ok(LayoutResourceKind::from_raw(kind as u32))
    }

    pub fn type_size_attr_size(&self, attr: InstId) -> Result<LayoutSize, IrError> {
        let attr = self.required_layout_attr(attr, |op| op.main_op() == IrOp::TypeSizeAttr)?;
        Ok(LayoutSize::from_raw(
            self.required_int_operand(attr, 1)? as usize
        ))
    }

    pub fn type_alignment_attr_alignment(&self, attr: InstId) -> Result<i64, IrError> {
        let attr = self.required_layout_attr(attr, |op| op.main_op() == IrOp::TypeAlignmentAttr)?;
        self.required_int_operand(attr, 0)
    }

    pub fn var_offset_attr_values(&self, attr: InstId) -> Result<(usize, usize), IrError> {
        let attr = self.required_layout_attr(attr, |op| op.main_op() == IrOp::VarOffsetAttr)?;
        let offset = self.required_int_operand(attr, 1)? as usize;
        let space = match attr.operands().nth(2).flatten() {
            Some(space) => self.int_value(space)? as usize,
            None => 0,
        };
        Ok((offset, space))
    }

    pub fn semantic_attr_value(&self, attr: InstId) -> Result<(&[u8], usize), IrError> {
        let attr = self.required_layout_attr(attr, |op| {
            op.is_in(IrOp::FirstSemanticAttr, IrOp::LastSemanticAttr)
        })?;
        let name = self.require(attr.required_operand(0)?)?;
        if name.op().main_op() != IrOp::StringLit {
            return Err(IrError::InvalidPayload);
        }
        let InstPayload::Bytes(name) = name.payload() else {
            return Err(IrError::InvalidPayload);
        };
        Ok((name, self.required_int_operand(attr, 1)? as usize))
    }

    fn find_layout_resource_attr(
        &self,
        layout: &IrInst,
        attr_kind: IrOp,
        resource_kind: LayoutResourceKind,
    ) -> Result<Option<InstId>, IrError> {
        for attr in self.attribute_run_in(layout, attr_kind)? {
            if self.layout_attr_kind(attr)? == resource_kind {
                return Ok(Some(attr));
            }
        }
        Ok(None)
    }

    pub fn type_layout_size_attrs(&self, layout: InstId) -> Result<Vec<InstId>, IrError> {
        self.attribute_run_in(self.type_layout(layout)?, IrOp::TypeSizeAttr)
    }

    pub fn type_layout_alignment_attrs(&self, layout: InstId) -> Result<Vec<InstId>, IrError> {
        self.attribute_run_in(self.type_layout(layout)?, IrOp::TypeAlignmentAttr)
    }

    pub fn type_layout_find_size_attr(
        &self,
        layout: InstId,
        kind: LayoutResourceKind,
    ) -> Result<Option<InstId>, IrError> {
        self.find_layout_resource_attr(self.type_layout(layout)?, IrOp::TypeSizeAttr, kind)
    }

    pub fn type_layout_find_alignment_attr(
        &self,
        layout: InstId,
        kind: LayoutResourceKind,
    ) -> Result<Option<InstId>, IrError> {
        self.find_layout_resource_attr(self.type_layout(layout)?, IrOp::TypeAlignmentAttr, kind)
    }

    pub fn type_layout_alignment(
        &self,
        layout: InstId,
        kind: LayoutResourceKind,
    ) -> Result<i64, IrError> {
        self.type_layout_find_alignment_attr(layout, kind)?
            .map_or(Ok(1), |attr| self.type_alignment_attr_alignment(attr))
    }

    pub fn type_layout_size_in_bytes(&self, layout: InstId) -> Result<LayoutSize, IrError> {
        self.type_layout_find_size_attr(layout, LayoutResourceKind::Uniform)?
            .map_or(Ok(LayoutSize::ZERO), |attr| self.type_size_attr_size(attr))
    }

    pub fn type_layout_alignment_in_bytes(&self, layout: InstId) -> Result<i64, IrError> {
        self.type_layout_alignment(layout, LayoutResourceKind::Uniform)
    }

    pub fn type_layout_stride_in_bytes(&self, layout: InstId) -> Result<LayoutSize, IrError> {
        Ok(self
            .type_layout_size_in_bytes(layout)?
            .stride_in_bytes(self.type_layout_alignment_in_bytes(layout)?))
    }

    pub fn array_type_layout_element_stride_in_bytes(
        &self,
        layout: InstId,
    ) -> Result<LayoutSize, IrError> {
        let array =
            self.required_layout_inst(layout, |op| op.main_op() == IrOp::ArrayTypeLayout)?;
        let element = array.required_operand(0)?;
        Ok(self
            .type_layout_size_in_bytes(element)?
            .stride_in_bytes(self.type_layout_alignment_in_bytes(layout)?))
    }

    pub fn type_layout_unwrap_array(&self, mut layout: InstId) -> Result<InstId, IrError> {
        let mut visited = HashSet::new();
        loop {
            let inst = self.require(self.type_layout_id(layout)?)?;
            if inst.op().main_op() != IrOp::ArrayTypeLayout {
                return Ok(layout);
            }
            if !visited.insert(layout) {
                return Err(IrError::CyclicDependency);
            }
            layout = inst.required_operand(0)?;
        }
    }

    pub fn var_layout_type(&self, layout: InstId) -> Result<InstId, IrError> {
        let var = self.var_layout(layout)?;
        let raw_type = var.required_operand(0)?;
        self.type_layout_id(raw_type)?;
        Ok(raw_type)
    }

    fn var_layout(&self, layout: InstId) -> Result<&IrInst, IrError> {
        self.required_layout_inst(layout, |op| op.main_op() == IrOp::VarLayout)
    }

    pub fn var_layout_offset_attrs(&self, layout: InstId) -> Result<Vec<InstId>, IrError> {
        self.attribute_run_in(self.var_layout(layout)?, IrOp::VarOffsetAttr)
    }

    pub fn var_layout_find_offset_attr(
        &self,
        layout: InstId,
        kind: LayoutResourceKind,
    ) -> Result<Option<InstId>, IrError> {
        self.find_layout_resource_attr(self.var_layout(layout)?, IrOp::VarOffsetAttr, kind)
    }

    pub fn var_layout_uses_resource_kind(
        &self,
        layout: InstId,
        kind: LayoutResourceKind,
    ) -> Result<bool, IrError> {
        Ok(self.var_layout_find_offset_attr(layout, kind)?.is_some())
    }

    pub fn var_layout_uses_resource_from_kinds(
        &self,
        layout: InstId,
        kinds: u32,
    ) -> Result<bool, IrError> {
        if kinds != 0 {
            for attr in self.var_layout_offset_attrs(layout)? {
                if self.layout_attr_kind(attr)?.flag()? & kinds != 0 {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn var_layout_find_system_value_semantic_attr(
        &self,
        layout: InstId,
    ) -> Result<Option<InstId>, IrError> {
        self.find_attr_in(self.var_layout(layout)?, IrOp::SystemValueSemanticAttr)
    }

    pub fn var_layout_stage(&self, layout: InstId) -> Result<Stage, IrError> {
        let Some(attr) = self.find_attr_in(self.var_layout(layout)?, IrOp::StageAttr)? else {
            return Ok(Stage::Unknown);
        };
        Ok(Stage::from_raw(
            self.required_int_operand(self.require(attr)?, 0)? as u32,
        ))
    }

    pub fn scope_struct_layout(&self, scope: InstId) -> Result<InstId, IrError> {
        let scope =
            self.required_layout_inst(scope, |op| op.main_op() == IrOp::EntryPointLayout)?;
        let mut layout = self.var_layout_type(scope.required_operand(0)?)?;
        let wrapper = self.require(self.type_layout_id(layout)?)?;
        if wrapper.op().main_op() == IrOp::ParameterGroupTypeLayout {
            layout = wrapper.required_operand(2)?;
        }
        self.match_id_through_attributed_type(Some(layout), |op| {
            op.main_op() == IrOp::StructTypeLayout
        })?
        .ok_or(IrError::InvalidInstruction)
    }
}

#[derive(Clone, Copy, Debug)]
struct TypeLayoutResourceInfo {
    kind: LayoutResourceKind,
    size: LayoutSize,
    alignment: i64,
}

impl Default for TypeLayoutResourceInfo {
    fn default() -> Self {
        Self {
            kind: LayoutResourceKind::None,
            size: LayoutSize::ZERO,
            alignment: 1,
        }
    }
}

#[derive(Debug)]
pub enum TypeLayoutShape {
    Plain,
    ParameterGroup {
        container: Option<InstId>,
        element: Option<InstId>,
        offset_element: Option<InstId>,
    },
    Array(InstId),
    StructuredBuffer(InstId),
    Pointer,
    StreamOutput(InstId),
    Matrix {
        mode_literal: InstId,
    },
    Struct(Vec<(InstId, InstId)>),
    Tuple(Vec<InstId>),
    Existential,
}

#[derive(Debug)]
pub struct TypeLayoutBuilder {
    shape: TypeLayoutShape,
    resources: [TypeLayoutResourceInfo; LayoutResourceKind::COUNT],
}

impl TypeLayoutBuilder {
    pub fn new(shape: TypeLayoutShape) -> Self {
        Self {
            shape,
            resources: [TypeLayoutResourceInfo::default(); LayoutResourceKind::COUNT],
        }
    }

    pub fn matrix(builder: &mut IrBuilder<'_>, mode: i32) -> Result<Self, IrError> {
        let mode_literal = builder.get_default_int_value(i64::from(mode))?;
        Ok(Self::new(TypeLayoutShape::Matrix { mode_literal }))
    }

    pub fn add_resource_usage(
        &mut self,
        kind: LayoutResourceKind,
        size: LayoutSize,
    ) -> Result<(), IrError> {
        let entry = &mut self.resources[kind.layout_index()?];
        entry.kind = kind;
        entry.size += size;
        Ok(())
    }

    pub fn add_resource_usage_attr(
        &mut self,
        module: &IrModule,
        attr: InstId,
    ) -> Result<(), IrError> {
        self.add_resource_usage(
            module.layout_attr_kind(attr)?,
            module.type_size_attr_size(attr)?,
        )
    }

    pub fn add_alignment(
        &mut self,
        kind: LayoutResourceKind,
        alignment: i64,
    ) -> Result<(), IrError> {
        let entry = &mut self.resources[kind.layout_index()?];
        entry.kind = kind;
        entry.alignment = alignment;
        Ok(())
    }

    pub fn add_alignment_attr(&mut self, module: &IrModule, attr: InstId) -> Result<(), IrError> {
        self.add_alignment(
            module.layout_attr_kind(attr)?,
            module.type_alignment_attr_alignment(attr)?,
        )
    }

    pub fn add_resource_usage_from(
        &mut self,
        module: &IrModule,
        layout: InstId,
    ) -> Result<(), IrError> {
        let previous = self.resources;
        let result = (|| {
            for attr in module.type_layout_size_attrs(layout)? {
                self.add_resource_usage_attr(module, attr)?;
            }
            for attr in module.type_layout_alignment_attrs(layout)? {
                self.add_alignment_attr(module, attr)?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.resources = previous;
        }
        result
    }

    pub fn build(&self, builder: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        builder.transact(|builder| {
            let (op, mut operands) = match &self.shape {
                TypeLayoutShape::Plain => (IrOp::TypeLayoutBase, vec![]),
                TypeLayoutShape::ParameterGroup {
                    container,
                    element,
                    offset_element,
                } => (
                    IrOp::ParameterGroupTypeLayout,
                    vec![*container, *element, *offset_element],
                ),
                TypeLayoutShape::Array(element) => (IrOp::ArrayTypeLayout, vec![Some(*element)]),
                TypeLayoutShape::StructuredBuffer(element) => {
                    (IrOp::StructuredBufferTypeLayout, vec![Some(*element)])
                }
                // Only the pointer's own layout is stored. Its pointee may recursively refer to it.
                TypeLayoutShape::Pointer => (IrOp::PointerTypeLayout, vec![]),
                TypeLayoutShape::StreamOutput(element) => {
                    (IrOp::StreamOutputTypeLayout, vec![Some(*element)])
                }
                TypeLayoutShape::Matrix { mode_literal } => {
                    (IrOp::MatrixTypeLayout, vec![Some(*mode_literal)])
                }
                TypeLayoutShape::Struct(_) => (IrOp::StructTypeLayout, vec![]),
                TypeLayoutShape::Tuple(_) => (IrOp::TupleTypeLayout, vec![]),
                TypeLayoutShape::Existential => (IrOp::ExistentialTypeLayout, vec![]),
            };

            // Queries read layout attributes in contiguous runs. Keep all size entries
            // together, then all alignment entries, then any specialized field entries.
            for entry in &self.resources {
                if entry.kind != LayoutResourceKind::None {
                    operands.push(Some(builder.get_type_size_attr(entry.kind, entry.size)?));
                }
            }
            for entry in &self.resources {
                if entry.kind != LayoutResourceKind::None
                    && entry.alignment > 1
                    && entry.size != LayoutSize::ZERO
                {
                    operands.push(Some(
                        builder.get_type_alignment_attr(entry.alignment, entry.kind)?,
                    ));
                }
            }
            match &self.shape {
                TypeLayoutShape::Struct(fields) => {
                    for &(key, layout) in fields {
                        operands.push(Some(builder.get_field_layout_attr(key, Some(layout))?));
                    }
                }
                TypeLayoutShape::Tuple(fields) => {
                    for &layout in fields {
                        operands.push(Some(builder.get_tuple_field_layout_attr(Some(layout))?));
                    }
                }
                _ => {}
            }
            builder.get_type_layout(op, &operands)
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VarLayoutResourceInfo {
    pub kind: LayoutResourceKind,
    pub offset: LayoutOffset,
    pub space: usize,
}

#[derive(Debug)]
pub struct VarLayoutBuilder {
    type_layout: InstId,
    resources: [VarLayoutResourceInfo; LayoutResourceKind::COUNT],
    user_semantic: Option<InstId>,
    system_value_semantic: Option<InstId>,
    stage: Option<InstId>,
}

impl VarLayoutBuilder {
    pub fn new(type_layout: InstId) -> Self {
        Self {
            type_layout,
            resources: [VarLayoutResourceInfo::default(); LayoutResourceKind::COUNT],
            user_semantic: None,
            system_value_semantic: None,
            stage: None,
        }
    }

    pub fn uses_resource_kind(&self, kind: LayoutResourceKind) -> Result<bool, IrError> {
        Ok(self.resources[kind.layout_index()?].kind != LayoutResourceKind::None)
    }

    pub fn find_or_add_resource_info(
        &mut self,
        kind: LayoutResourceKind,
    ) -> Result<&mut VarLayoutResourceInfo, IrError> {
        let entry = &mut self.resources[kind.layout_index()?];
        entry.kind = kind;
        Ok(entry)
    }

    pub fn set_system_value_semantic(
        &mut self,
        builder: &mut IrBuilder<'_>,
        name: &[u8],
        index: usize,
    ) -> Result<(), IrError> {
        self.system_value_semantic =
            Some(builder.get_semantic_attr(IrOp::SystemValueSemanticAttr, name, index)?);
        Ok(())
    }

    pub fn set_user_semantic(
        &mut self,
        builder: &mut IrBuilder<'_>,
        name: &[u8],
        index: usize,
    ) -> Result<(), IrError> {
        self.user_semantic =
            Some(builder.get_semantic_attr(IrOp::UserSemanticAttr, name, index)?);
        Ok(())
    }

    pub fn set_stage(&mut self, builder: &mut IrBuilder<'_>, stage: Stage) -> Result<(), IrError> {
        self.stage = Some(builder.get_stage_attr(stage)?);
        Ok(())
    }

    pub fn clone_everything_but_offsets_from(
        &mut self,
        module: &IrModule,
        layout: InstId,
    ) -> Result<(), IrError> {
        let layout = module.var_layout(layout)?;
        let system = module.find_attr_in(layout, IrOp::SystemValueSemanticAttr)?;
        let user = module.find_attr_in(layout, IrOp::UserSemanticAttr)?;
        let stage = module.find_attr_in(layout, IrOp::StageAttr)?;
        self.system_value_semantic = system.or(self.system_value_semantic);
        self.user_semantic = user.or(self.user_semantic);
        self.stage = stage.or(self.stage);
        Ok(())
    }

    pub fn build(&self, builder: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        builder.transact(|builder| {
            builder.module.type_layout(self.type_layout)?;
            let mut operands = vec![Some(self.type_layout)];
            for entry in &self.resources {
                if entry.kind != LayoutResourceKind::None && !entry.offset.is_invalid() {
                    operands.push(Some(builder.get_var_offset_attr(
                        entry.kind,
                        entry.offset.raw(),
                        entry.space,
                    )?));
                }
            }
            operands.extend(
                [self.user_semantic, self.system_value_semantic, self.stage]
                    .into_iter()
                    .flatten()
                    .map(Some),
            );
            builder.get_var_layout(&operands)
        })
    }
}

#[cfg(feature = "ir-break-alloc")]
static IR_ALLOC_BREAK: AtomicU32 = AtomicU32::new(u32::MAX);
#[cfg(feature = "ir-break-alloc")]
static IR_PRINT_STACK_AT_BREAK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "ir-break-alloc")]
thread_local! {
    static IR_CLONE_ORIGIN: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
}

#[cfg(feature = "ir-break-alloc")]
pub fn set_ir_allocation_break(id: Option<u32>, print_stack: bool) {
    IR_PRINT_STACK_AT_BREAK.store(print_stack, Ordering::Relaxed);
    IR_ALLOC_BREAK.store(id.unwrap_or(u32::MAX), Ordering::Relaxed);
}

#[cfg(feature = "ir-break-alloc")]
pub fn ir_allocation_counter() -> &'static AtomicU32 {
    static NEXT_DEBUG_ID: AtomicU32 = AtomicU32::new(0);
    &NEXT_DEBUG_ID
}

#[cfg(feature = "ir-break-alloc")]
fn next_ir_debug_id() -> u32 {
    let id = ir_allocation_counter().fetch_add(1, Ordering::Relaxed);
    if id != u32::MAX && IR_ALLOC_BREAK.load(Ordering::Relaxed) == id {
        #[cfg(all(windows, target_env = "msvc"))]
        // Set explicitly by the debugger or the caller requesting an allocation break.
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::DebugBreak();
        }
        if IR_PRINT_STACK_AT_BREAK.load(Ordering::Relaxed) {
            println!("BEGIN IR Trace\nInstruction #{id} created at:");
            println!("{}", std::backtrace::Backtrace::force_capture());
            let origin = IR_CLONE_ORIGIN.with(std::cell::Cell::get);
            if origin != u32::MAX {
                println!("Inst #{id} is a clone of Inst #{origin}.");
            }
            println!("END IR Trace");
        }
    }
    id
}

impl IrBuilder<'_> {
    pub(crate) fn with_ir_clone_origin<T>(
        &mut self,
        _source: Option<&IrModule>,
        _inst: InstId,
        f: impl FnOnce(&mut Self) -> Result<T, IrError>,
    ) -> Result<T, IrError> {
        #[cfg(feature = "ir-break-alloc")]
        let _scope = {
            struct CloneOrigin(u32);
            impl Drop for CloneOrigin {
                fn drop(&mut self) {
                    IR_CLONE_ORIGIN.with(|origin| origin.set(self.0));
                }
            }
            let uid = _source.unwrap_or(&*self.module).require(_inst)?.debug_uid;
            CloneOrigin(IR_CLONE_ORIGIN.with(|origin| origin.replace(uid)))
        };
        f(self)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IrDumpMode {
    #[default]
    Simplified,
    Detailed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct IrDumpOptions {
    pub mode: IrDumpMode,
    pub flags: u32,
}

impl IrDumpOptions {
    pub const SOURCE_LOCATIONS: u32 = 1;
    pub const DUMP_DEBUG_IDS: u32 = 2;
}

/// The session supplies its loaded SPIR-V disassembler when available.
/// A loaded disassembler returns None if the binary cannot be disassembled.
pub type SpirvDisassemble<'a> = dyn Fn(&[u32]) -> Option<Vec<u8>> + 'a;

#[derive(Clone, Copy, Default)]
pub struct IrDumpInputs<'a> {
    pub source_manager: Option<&'a SourceManager>,
    pub disassemble_spirv: Option<&'a SpirvDisassemble<'a>>,
}

#[derive(Debug)]
pub enum IrDumpError {
    Ir(IrError),
    Io(io::Error),
}

impl From<IrError> for IrDumpError {
    fn from(value: IrError) -> Self {
        Self::Ir(value)
    }
}

impl From<io::Error> for IrDumpError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl IrModule {
    pub fn op_has_result(&self, id: InstId) -> Result<bool, IrError> {
        self.data_type(id)?
            .map_or(Ok(false), |ty| Ok(self.require(ty)?.op() != IrOp::VoidType))
    }

    pub fn inst_has_uses(&self, id: InstId) -> Result<bool, IrError> {
        Ok(self.require(id)?.first_use().is_some())
    }

    pub fn print_slang_ir_assembly(
        &self,
        output: &mut Vec<u8>,
        options: IrDumpOptions,
        inputs: IrDumpInputs<'_>,
    ) -> Result<(), IrError> {
        IrDumpContext::new(self, output, options, inputs).module()
    }

    pub fn get_slang_ir_assembly(
        &self,
        options: IrDumpOptions,
        inputs: IrDumpInputs<'_>,
    ) -> Result<Vec<u8>, IrError> {
        let mut output = Vec::new();
        self.print_slang_ir_assembly(&mut output, options, inputs)?;
        Ok(output)
    }

    pub fn dump_ir(
        &self,
        options: IrDumpOptions,
        label: Option<&[u8]>,
        inputs: IrDumpInputs<'_>,
        writer: &mut impl Write,
    ) -> Result<(), IrDumpError> {
        if let Some(label) = label {
            writer.write_all(b"### ")?;
            writer.write_all(c_string_prefix(label))?;
            writer.write_all(b":\n")?;
        }
        writer.write_all(&self.get_slang_ir_assembly(options, inputs)?)?;
        writer.flush()?;
        if label.is_some() {
            writer.write_all(b"###\n")?;
        }
        Ok(())
    }

    pub fn dump_ir_inst(
        &self,
        id: InstId,
        options: IrDumpOptions,
        inputs: IrDumpInputs<'_>,
        writer: &mut impl Write,
    ) -> Result<(), IrDumpError> {
        let mut output = Vec::new();
        let mut context = IrDumpContext::new(self, &mut output, options, inputs);
        if self.require(id)?.op() == IrOp::ModuleInst {
            context.module()?;
        } else {
            context.inst(id)?;
        }
        writer.write_all(&output)?;
        writer.flush()?;
        Ok(())
    }

    pub fn dump_inst_to_string(&self, id: InstId) -> Result<Vec<u8>, IrDumpError> {
        if let Some(int) =
            self.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::IntLit)?
        {
            return Ok(self.int_value(int)?.to_string().into_bytes());
        }
        if let Some(string) =
            self.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::StringLit)?
        {
            let InstPayload::Bytes(text) = string.payload() else {
                return Err(IrError::InvalidPayload.into());
            };
            return Ok(text.clone());
        }
        let mut output = Vec::new();
        self.dump_ir_inst(
            id,
            IrDumpOptions::default(),
            IrDumpInputs::default(),
            &mut output,
        )?;
        Ok(output)
    }

    pub fn dump_inst_to_writer(
        &self,
        id: InstId,
        writer: &mut impl Write,
    ) -> Result<(), IrDumpError> {
        let output = self.dump_inst_to_string(id)?;
        writer.write_all(c_string_prefix(&output))?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        Ok(())
    }

    pub fn dump_inst(&self, id: InstId) -> Result<(), IrDumpError> {
        self.dump_inst_to_writer(id, &mut io::stdout().lock())
    }

    pub fn dump_ir_generic(
        &self,
        id: InstId,
        options: IrDumpOptions,
        inputs: IrDumpInputs<'_>,
        output: &mut Vec<u8>,
    ) -> Result<(), IrError> {
        IrDumpContext::new(self, output, options, inputs).generic(id)
    }
}

struct IrDumpContext<'a, 'out> {
    module: &'a IrModule,
    output: &'out mut Vec<u8>,
    options: IrDumpOptions,
    inputs: IrDumpInputs<'a>,
    indent: usize,
    last_path: PathInfo,
    names: HashMap<InstId, Vec<u8>>,
    name_counters: HashMap<Vec<u8>, usize>,
    next_unnamed: usize,
    active_expressions: HashSet<InstId>,
}

impl<'a, 'out> IrDumpContext<'a, 'out> {
    fn new(
        module: &'a IrModule,
        output: &'out mut Vec<u8>,
        options: IrDumpOptions,
        inputs: IrDumpInputs<'a>,
    ) -> Self {
        Self {
            module,
            output,
            options,
            inputs,
            indent: 0,
            last_path: PathInfo::default(),
            names: HashMap::new(),
            name_counters: HashMap::new(),
            next_unnamed: 1,
            active_expressions: HashSet::new(),
        }
    }

    fn text(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
    }

    fn indentation(&mut self) {
        self.output.resize(self.output.len() + self.indent, b'\t');
    }

    fn create_name(&mut self, id: InstId) -> Result<Vec<u8>, IrError> {
        let Some(name) = self.module.name_hint(id)? else {
            let name = self.next_unnamed.to_string().into_bytes();
            self.next_unnamed += 1;
            return Ok(name);
        };
        let mut scrubbed = scrub_ir_dump_name(name);
        let occurrence = self.name_counters.entry(scrubbed.clone()).or_default();
        if *occurrence != 0 {
            write!(&mut scrubbed, "{}", *occurrence).expect("writing to a byte buffer");
        }
        *occurrence += 1;
        Ok(scrubbed)
    }

    fn named(&self, id: InstId) -> Result<bool, IrError> {
        Ok(self.module.op_has_result(id)? || self.module.inst_has_uses(id)?)
    }

    fn id(&mut self, value: Option<InstId>) -> Result<(), IrError> {
        let Some(value) = value else {
            self.text(b"<null>");
            return Ok(());
        };
        if !self.named(value)? {
            self.text(b"_");
            return Ok(());
        }
        if !self.names.contains_key(&value) {
            let name = self.create_name(value)?;
            self.names.insert(value, name);
        }
        self.output.push(b'%');
        self.output.extend_from_slice(&self.names[&value]);
        Ok(())
    }

    fn debug_id(&mut self, _id: InstId) -> Result<(), IrError> {
        #[cfg(feature = "ir-break-alloc")]
        if self.options.flags & IrDumpOptions::DUMP_DEBUG_IDS != 0 {
            let uid = self.module.require(_id)?.debug_uid;
            write!(self.output, "{{{uid}}}\t").expect("writing to a byte buffer");
        }
        Ok(())
    }

    fn folds(&self, id: InstId) -> Result<bool, IrError> {
        if self.options.mode == IrDumpMode::Detailed {
            return Ok(false);
        }
        if matches!(
            self.module.require(id)?.op(),
            IrOp::StructType
                | IrOp::ClassType
                | IrOp::GLSLShaderStorageBufferType
                | IrOp::InterfaceType
        ) {
            return Ok(false);
        }
        Ok(self
            .module
            .match_through_attributed_type(Some(id), |op| {
                op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
                    || is_ir_type_op(op)
                    || op.is_in(IrOp::FirstSPIRVAsmOperand, IrOp::LastSPIRVAsmOperand)
            })?
            .is_some())
    }

    fn operand(&mut self, id: Option<InstId>) -> Result<(), IrError> {
        if let Some(id) = id
            && self.folds(id)?
        {
            self.expression(Some(id))
        } else {
            self.id(id)
        }
    }

    fn ty(&mut self, id: Option<InstId>) -> Result<(), IrError> {
        if id.is_some() {
            return self.operand(id);
        }
        self.text(b"_");
        Ok(())
    }

    fn type_clause(&mut self, id: Option<InstId>) -> Result<(), IrError> {
        self.text(b"\t: ");
        self.ty(id)
    }

    fn decorations(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        for decoration in module.decorations(id)? {
            self.text(b"[");
            self.body(decoration)?;
            self.text(b"]\n");
            self.indentation();
        }
        Ok(())
    }

    fn block(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        self.indent -= 1;
        self.debug_id(id)?;
        self.text(b"block ");
        self.id(Some(id))?;
        let mut children = module.children(id)?.peekable();
        if children.peek().is_some_and(|&child| {
            module
                .inst(child)
                .is_some_and(|inst| inst.op().main_op() == IrOp::Param)
        }) {
            self.text(b"(\n");
            self.indent += 2;
            let mut first = true;
            while let Some(&param) = children.peek() {
                let inst = module.require(param)?;
                if inst.op().main_op() != IrOp::Param {
                    break;
                }
                if !first {
                    self.text(b",\n");
                }
                first = false;
                children.next();
                self.indentation();
                self.decorations(param)?;
                self.text(b"param ");
                self.id(Some(param))?;
                self.type_clause(inst.full_type())?;
            }
            self.indent -= 2;
            self.text(b")");
        }
        self.text(b":\n");
        self.indent += 1;
        for child in children {
            self.inst(child)?;
        }
        Ok(())
    }

    fn global_with_code(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let inst = module.require(id)?;
        self.indentation();
        self.text(get_ir_op_info(inst.op()).name);
        self.text(b" ");
        self.id(Some(id))?;
        self.type_clause(inst.full_type())?;
        let mut blocks = module.children(id)?;
        let Some(first) = blocks.next() else {
            self.text(b";\n");
            return Ok(());
        };
        self.text(b"\n");
        self.indentation();
        self.text(b"{\n");
        self.indent += 1;
        self.block(first)?;
        for block in blocks {
            self.text(b"\n");
            self.block(block)?;
        }
        self.indent -= 1;
        self.text(b"}");
        Ok(())
    }

    fn operand_list(&mut self, inst: &IrInst) -> Result<(), IrError> {
        let mut operands = inst.operands();
        if operands.len() == 0 {
            return Ok(());
        }
        if inst.op() == IrOp::Call {
            self.text(b" ");
            self.operand(operands.next().expect("the call has operands"))?;
        }
        self.text(b"(");
        for (index, operand) in operands.enumerate() {
            if index != 0 {
                self.text(b", ");
            }
            self.operand(operand)?;
        }
        self.text(b")");
        Ok(())
    }

    fn witness_table_entry(&mut self, inst: &IrInst) -> Result<(), IrError> {
        let mut operands = inst.operands();
        self.text(b"witness_table_entry(");
        self.operand(operands.next().ok_or(IrError::InvalidOperand)?)?;
        self.text(b",");
        self.operand(operands.next().ok_or(IrError::InvalidOperand)?)?;
        self.text(b")\n");
        Ok(())
    }

    fn parent_inst(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let inst = module.require(id)?;
        self.text(get_ir_op_info(inst.op()).name);
        self.text(b" ");
        self.id(Some(id))?;
        self.type_clause(inst.full_type())?;
        self.operand_list(inst)?;
        let mut children = module.children(id)?.peekable();
        if children.peek().is_none() {
            self.text(b";\n");
            return Ok(());
        }
        self.text(b"\n");
        self.indentation();
        self.text(b"{\n");
        self.indent += 1;
        for child in children {
            self.inst(child)?;
        }
        self.indent -= 1;
        self.indentation();
        self.text(b"}\n");
        Ok(())
    }

    fn generic(&mut self, id: InstId) -> Result<(), IrError> {
        self.text(b"\n");
        self.indentation();
        self.text(b"ir_witness_table ");
        self.id(Some(id))?;
        self.text(b"\n{\n");
        self.indent += 1;
        let module = self.module;
        for child in module.children(id)? {
            self.inst(child)?;
        }
        self.indent -= 1;
        self.text(b"}\n");
        Ok(())
    }

    fn embedded_downstream(&mut self, inst: &IrInst) -> Result<(), IrError> {
        let module = self.module;
        let mut operands = inst.operands();
        let target = operands.next().ok_or(IrError::InvalidOperand)?;
        let blob = operands.next().ok_or(IrError::InvalidOperand)?;
        let Some(target) =
            module.match_id_through_attributed_type(target, |op| op.main_op() == IrOp::IntLit)?
        else {
            self.text(b"EmbeddedDownstreamIR(invalid target)");
            return Ok(());
        };
        let Some(blob) =
            module.match_through_attributed_type(blob, |op| op.main_op() == IrOp::BlobLit)?
        else {
            self.text(b"EmbeddedDownstreamIR(invalid blob)");
            return Ok(());
        };
        let InstPayload::Bytes(blob) = blob.payload() else {
            return Err(IrError::InvalidPayload);
        };
        let target = module.int_value(target)?;
        write!(self.output, "EmbeddedDownstreamIR({target} : Int, ")
            .expect("writing to a byte buffer");
        if target != i64::from(compile_target::SPIRV) {
            self.text(b"<binary blob>");
        } else if let Some(disassemble) = self.inputs.disassemble_spirv {
            let words = blob
                .chunks_exact(4)
                .map(|word| u32::from_ne_bytes(word.try_into().expect("four-byte SPIR-V word")))
                .collect::<Vec<_>>();
            if let Some(disassembly) = disassemble(&words) {
                self.text(b"\n");
                self.indentation();
                self.text(&disassembly);
            } else {
                self.text(b"<disassembly failed>");
            }
        } else {
            self.text(b"<unavailable disassembler>");
        }
        self.text(b")");
        Ok(())
    }

    fn expression(&mut self, id: Option<InstId>) -> Result<(), IrError> {
        let Some(id) = id else {
            self.text(b"<null>");
            return Ok(());
        };
        if !self.active_expressions.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        let result = self.expression_impl(id);
        self.active_expressions.remove(&id);
        result
    }

    fn expression_impl(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let inst = module.require(id)?;
        match (inst.op(), inst.payload()) {
            (IrOp::IntLit, InstPayload::Integer(value)) => {
                write!(self.output, "{} : ", *value as i64).expect("writing to a byte buffer");
                return self.ty(inst.full_type());
            }
            (IrOp::FloatLit, InstPayload::Float(bits)) => {
                append_general_float(self.output, f64::from_bits(*bits));
                self.text(b" : ");
                return self.ty(inst.full_type());
            }
            (IrOp::BoolLit, InstPayload::Integer(value)) => {
                self.text(if *value == 0 { b"false" } else { b"true" });
                return Ok(());
            }
            (IrOp::StringLit, InstPayload::Bytes(bytes)) => {
                let handler = EscapeStyle::Slang.handler().expect("Slang escape style");
                append_quoted(handler, bytes, self.output)
                    .expect("Slang escaping accepts every byte");
                return Ok(());
            }
            (IrOp::IntLit | IrOp::FloatLit | IrOp::BoolLit | IrOp::StringLit, _) => {
                return Err(IrError::InvalidPayload);
            }
            (IrOp::PtrLit, _) => {
                self.text(b"<ptr>");
                return Ok(());
            }
            (IrOp::BlobLit, _) => {
                self.text(b"<binary blob>");
                return Ok(());
            }
            _ => {}
        }
        match inst.op() {
            IrOp::EmbeddedDownstreamIR => self.embedded_downstream(inst),
            IrOp::SPIRVAsmOperandEnum
            | IrOp::SPIRVAsmOperandLiteral
            | IrOp::SPIRVAsmOperandInst => {
                self.expression(inst.operands().next().ok_or(IrError::InvalidOperand)?)
            }
            IrOp::SPIRVAsmOperandId => {
                self.text(b"%");
                self.expression(inst.operands().next().ok_or(IrError::InvalidOperand)?)
            }
            IrOp::SPIRVAsmOperandResult => {
                self.text(b"result");
                Ok(())
            }
            IrOp::SPIRVAsmOperandTruncate => {
                self.text(b"__truncate");
                Ok(())
            }
            IrOp::SPIRVAsmOperandRayPayloadFromLocation => {
                self.asm_operand_expr(b"__rayPayloadFromLocation", inst)
            }
            IrOp::SPIRVAsmOperandRayAttributeFromLocation => {
                self.asm_operand_expr(b"__rayAttributeFromLocation", inst)
            }
            IrOp::SPIRVAsmOperandRayCallableFromLocation => {
                self.asm_operand_expr(b"__rayCallableFromLocation", inst)
            }
            IrOp::SPIRVAsmOperandSampledType => self.asm_operand_expr(b"__sampledType", inst),
            IrOp::SPIRVAsmOperandImageType => self.asm_operand_expr(b"__imageType", inst),
            IrOp::SPIRVAsmOperandSampledImageType => {
                self.asm_operand_expr(b"__sampledImageType", inst)
            }
            op => {
                self.text(get_ir_op_info(op).name);
                self.operand_list(inst)
            }
        }
    }

    fn asm_operand_expr(&mut self, name: &[u8], inst: &IrInst) -> Result<(), IrError> {
        self.text(name);
        self.text(b"(");
        self.expression(inst.operands().next().ok_or(IrError::InvalidOperand)?)?;
        self.text(b")");
        Ok(())
    }

    fn body(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let inst = module.require(id)?;
        self.decorations(id)?;
        self.debug_id(id)?;
        match inst.op() {
            IrOp::Func | IrOp::GlobalVar | IrOp::Generic | IrOp::Expand => {
                self.global_with_code(id)
            }
            IrOp::WitnessTable
            | IrOp::StructType
            | IrOp::ClassType
            | IrOp::GLSLShaderStorageBufferType
            | IrOp::SPIRVAsm => self.parent_inst(id),
            IrOp::WitnessTableEntry => self.witness_table_entry(inst),
            _ => {
                if let Some(rate) = module.rate(id)? {
                    self.text(b"@");
                    self.operand(Some(rate))?;
                    self.text(b" ");
                }
                if self.named(id)? {
                    self.text(b"let  ");
                    self.id(Some(id))?;
                    self.type_clause(module.data_type(id)?)?;
                    self.text(b"\t= ");
                }
                self.expression(Some(id))
            }
        }
    }

    fn inst(&mut self, id: InstId) -> Result<(), IrError> {
        if self.folds(id)? {
            return Ok(());
        }
        self.indentation();
        self.body(id)?;
        if let Some(manager) = self.inputs.source_manager
            && self.options.flags & IrDumpOptions::SOURCE_LOCATIONS != 0
        {
            let pos = self.module.require(id)?.source_loc;
            self.text(b" loc: ");
            if pos.is_valid() {
                let location = manager.humane_loc(pos, SourceLocType::Nominal);
                if location.line >= 0 {
                    write!(self.output, "{},{}", location.line, location.column)
                        .expect("writing to a byte buffer");
                    if location.path != self.last_path {
                        self.text(b" ");
                        location.path.append_display_name(self.output);
                        self.last_path = location.path;
                    }
                } else {
                    self.text(b"not found");
                }
            } else {
                self.text(b"na");
            }
        }
        self.text(b"\n");
        Ok(())
    }

    fn module(&mut self) -> Result<(), IrError> {
        let module = self.module;
        for id in module.children(module.root())? {
            self.inst(id)?;
        }
        Ok(())
    }
}

fn scrub_ir_dump_name(name: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    let mut previous = -1;
    if name.is_empty() {
        result.push(b'_');
    }
    for &byte in name {
        let byte = if byte == b'.' { b'_' } else { byte };
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' => result.push(byte),
            b'0'..=b'9' => {
                if previous == -1 {
                    result.push(b'_');
                }
                result.push(byte);
            }
            _ => write!(&mut result, "x{byte:X}").expect("writing to a byte buffer"),
        }
        previous = i32::from(byte as libc::c_char);
    }
    if (i32::from(b'0')..=i32::from(b'9')).contains(&previous) {
        result.push(b'_');
    }
    result
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum SideEffectAnalysisOptions {
    #[default]
    None,
    UseDominanceTree,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IntInfo {
    pub width: u32,
    pub is_signed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FloatInfo {
    pub width: u32,
}

pub fn int_type_op_from_info(info: IntInfo) -> Result<IrOp, IrError> {
    match (info.width, info.is_signed) {
        (8, true) => Ok(IrOp::Int8Type),
        (8, false) => Ok(IrOp::UInt8Type),
        (16, true) => Ok(IrOp::Int16Type),
        (16, false) => Ok(IrOp::UInt16Type),
        (32, true) => Ok(IrOp::IntType),
        (32, false) => Ok(IrOp::UIntType),
        (64, true) => Ok(IrOp::Int64Type),
        (64, false) => Ok(IrOp::UInt64Type),
        _ => Err(IrError::InvalidPayload),
    }
}

pub fn opposite_sign_int_type_op(op: IrOp) -> Result<IrOp, IrError> {
    match op {
        IrOp::Int8Type => Ok(IrOp::UInt8Type),
        IrOp::Int16Type => Ok(IrOp::UInt16Type),
        IrOp::IntType => Ok(IrOp::UIntType),
        IrOp::Int64Type => Ok(IrOp::UInt64Type),
        IrOp::IntPtrType => Ok(IrOp::UIntPtrType),
        IrOp::UInt8Type => Ok(IrOp::Int8Type),
        IrOp::UInt16Type => Ok(IrOp::Int16Type),
        IrOp::UIntType => Ok(IrOp::IntType),
        IrOp::UInt64Type => Ok(IrOp::Int64Type),
        IrOp::UIntPtrType => Ok(IrOp::IntPtrType),
        _ => Err(IrError::InvalidPayload),
    }
}

impl IrModule {
    pub fn is_integral_type(&self, ty: Option<InstId>) -> Result<bool, IrError> {
        Ok(self
            .match_through_attributed_type(ty, |op| {
                matches!(
                    op,
                    IrOp::Int8Type
                        | IrOp::Int16Type
                        | IrOp::IntType
                        | IrOp::Int64Type
                        | IrOp::IntPtrType
                        | IrOp::UInt8Type
                        | IrOp::UInt16Type
                        | IrOp::UIntType
                        | IrOp::UInt64Type
                        | IrOp::UIntPtrType
                )
            })?
            .is_some())
    }

    pub fn is_packed_float_type(&self, ty: Option<InstId>) -> Result<bool, IrError> {
        Ok(self
            .match_through_attributed_type(ty, |op| {
                op.is_in(IrOp::FirstPackedFloatType, IrOp::LastPackedFloatType)
            })?
            .is_some())
    }

    pub fn maybe_int_type_width(&self, ty: InstId) -> Result<Option<u32>, IrError> {
        let width = match self.require(ty)?.op() {
            IrOp::Int8Type | IrOp::UInt8Type => 8,
            IrOp::Int16Type | IrOp::UInt16Type => 16,
            IrOp::IntType | IrOp::UIntType => 32,
            IrOp::Int64Type | IrOp::UInt64Type => 64,
            IrOp::IntPtrType | IrOp::UIntPtrType => return Ok(None),
            _ => return Err(IrError::InvalidPayload),
        };
        Ok(Some(width))
    }

    pub fn int_type_width(&self, ty: InstId, target_pointer_size: u32) -> Result<u32, IrError> {
        match self.maybe_int_type_width(ty)? {
            Some(width) => Ok(width),
            None => target_pointer_size
                .checked_mul(8)
                .ok_or(IrError::InvalidPayload),
        }
    }

    pub fn int_type_signed(&self, ty: InstId) -> Result<bool, IrError> {
        match self.require(ty)?.op() {
            IrOp::Int8Type
            | IrOp::Int16Type
            | IrOp::IntType
            | IrOp::Int64Type
            | IrOp::IntPtrType => Ok(true),
            IrOp::UInt8Type
            | IrOp::UInt16Type
            | IrOp::UIntType
            | IrOp::UInt64Type
            | IrOp::UIntPtrType => Ok(false),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub fn int_type_info(&self, ty: InstId, target_pointer_size: u32) -> Result<IntInfo, IrError> {
        Ok(IntInfo {
            width: self.int_type_width(ty, target_pointer_size)?,
            is_signed: self.int_type_signed(ty)?,
        })
    }

    pub fn floating_type_info(&self, ty: InstId) -> Result<FloatInfo, IrError> {
        let width = match self.require(ty)?.op() {
            IrOp::HalfType | IrOp::BFloat16Type => 16,
            IrOp::FloatType => 32,
            IrOp::DoubleType => 64,
            IrOp::FloatE4M3Type | IrOp::FloatE5M2Type => 8,
            _ => return Err(IrError::InvalidPayload),
        };
        Ok(FloatInfo { width })
    }

    pub fn is_integral_scalar_or_composite_type(
        &self,
        mut ty: Option<InstId>,
    ) -> Result<bool, IrError> {
        let mut visited = HashSet::new();
        while let Some(id) = ty {
            let inst = self.require(id)?;
            match inst.op() {
                IrOp::VectorType | IrOp::MatrixType | IrOp::ArrayType | IrOp::UnsizedArrayType => {
                    if !visited.insert(id) {
                        return Err(IrError::CyclicDependency);
                    }
                    ty = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                }
                _ => return self.is_integral_type(ty),
            }
        }
        Ok(false)
    }

    pub fn find_struct_field(&self, ty: InstId, key: InstId) -> Result<Option<InstId>, IrError> {
        self.require(key)?;
        let structure = if let Some(structure) =
            self.match_id_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::StructType)?
        {
            structure
        } else {
            let Some(specialize) = self
                .match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::Specialize)?
            else {
                return Ok(None);
            };
            let generic = self
                .match_id_through_attributed_type(specialize.operands().next().flatten(), |op| {
                    op.main_op() == IrOp::Generic
                })?;
            let resolved = self.innermost_generic_return_value(generic)?;
            let Some(structure) = self.match_id_through_attributed_type(resolved, |op| {
                op.main_op() == IrOp::StructType
            })?
            else {
                return Ok(None);
            };
            structure
        };
        for child in self.children(structure)? {
            if self
                .match_through_attributed_type(Some(child), |op| op.main_op() == IrOp::StructField)?
                .is_some()
                && self.require(child)?.operands().next().flatten() == Some(key)
            {
                return Ok(Some(child));
            }
        }
        Ok(None)
    }

    pub fn find_all_insts_breadth_first(
        &self,
        root: InstId,
        out: &mut Vec<InstId>,
    ) -> Result<(), IrError> {
        self.require(root)?;
        let mut index = out.len();
        out.push(root);
        while index < out.len() {
            out.extend(self.decorations_and_children(out[index])?);
            index += 1;
        }
        Ok(())
    }

    pub fn parent_func(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        let mut parent = self.require(id)?.parent();
        while let Some(id) = parent {
            if let Some(func) =
                self.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            {
                return Ok(Some(func));
            }
            parent = self.require(id)?.parent();
        }
        Ok(None)
    }

    pub fn owning_module_inst(&self, id: InstId) -> Result<Option<InstId>, IrError> {
        let mut cursor = Some(id);
        while let Some(id) = cursor {
            if let Some(root) = self
                .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::ModuleInst)?
            {
                return Ok(self.root.filter(|&known| known == root));
            }
            cursor = self.require(id)?.parent();
        }
        Ok(None)
    }

    pub fn has_descendant(&self, owner: InstId, child: InstId) -> Result<bool, IrError> {
        self.require(owner)?;
        Ok(self
            .require(child)?
            .parent()
            .is_some_and(|parent| self.reaches_ancestor(parent, owner)))
    }

    pub fn unwrap_attributed_type(
        &self,
        mut ty: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let mut visited = HashSet::new();
        while let Some(id) = ty {
            let inst = self.require(id)?;
            let operand = match inst.op().main_op() {
                IrOp::AttributedType => 0,
                IrOp::RateQualifiedType => 1,
                _ => break,
            };
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency);
            }
            ty = inst
                .operands()
                .nth(operand)
                .ok_or(IrError::InvalidOperand)?;
        }
        Ok(ty)
    }

    pub fn unwrap_array(&self, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
        self.unwrap_composite_type(ty, false)
    }

    pub fn unwrap_array_and_pointers(&self, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
        self.unwrap_composite_type(ty, true)
    }

    fn unwrap_composite_type(
        &self,
        mut ty: Option<InstId>,
        pointers: bool,
    ) -> Result<Option<InstId>, IrError> {
        let mut visited = HashSet::new();
        while let Some(id) = ty {
            let Some(composite) = self.match_through_attributed_type(Some(id), |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
                    || (pointers && op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase))
            })?
            else {
                break;
            };
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency);
            }
            ty = composite.operands().next().ok_or(IrError::InvalidOperand)?;
        }
        Ok(ty)
    }

    pub fn get_resolved_inst_for_decorations(
        &self,
        mut candidate: Option<InstId>,
        resolve_through_differentiation: bool,
    ) -> Result<Option<InstId>, IrError> {
        let mut visited = HashSet::new();
        while let Some(id) = candidate {
            if !visited.insert(id) {
                return Err(IrError::CyclicDependency);
            }
            if let Some(spec) =
                self.match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Specialize)?
            {
                candidate = spec.operands().next().ok_or(IrError::InvalidOperand)?;
                continue;
            }
            let inst = self.require(id)?;
            if resolve_through_differentiation
                && matches!(
                    inst.op(),
                    IrOp::ForwardDifferentiate
                        | IrOp::BackwardDifferentiate
                        | IrOp::BackwardDifferentiatePrimal
                        | IrOp::BackwardDifferentiatePropagate
                        | IrOp::BackwardPrimalFromLegacyBwdDiffFunc
                        | IrOp::BackwardRemat
                )
            {
                candidate = inst.operands().next().ok_or(IrError::InvalidOperand)?;
                continue;
            }
            if let Some(generic) =
                self.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
                && let Some(result) = self.generic_return_value(generic)?
            {
                candidate = Some(result);
                continue;
            }
            break;
        }
        Ok(candidate)
    }

    pub fn is_definition(&self, id: InstId) -> Result<bool, IrError> {
        let id = self
            .get_resolved_inst_for_decorations(Some(id), false)?
            .ok_or(IrError::InvalidInstruction)?;
        let inst = self.require(id)?;
        match inst.op() {
            IrOp::Func => Ok(self.children(id)?.next().is_some()),
            IrOp::GlobalConstant => Ok(inst.operands().next().flatten().is_some()),
            _ => Ok(true),
        }
    }

    pub fn is_builtin(&self, id: InstId) -> Result<bool, IrError> {
        Ok(self.find_decoration(id, IrOp::BuiltinDecoration)?.is_some())
    }

    pub fn find_outer_generic(&self, inst: Option<InstId>) -> Result<Option<InstId>, IrError> {
        let mut parent = inst
            .map(|id| self.require(id).map(IrInst::parent))
            .transpose()?
            .flatten();
        while let Some(id) = parent {
            if self
                .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Generic)?
                .is_some()
            {
                return Ok(Some(id));
            }
            parent = self.require(id)?.parent();
        }
        Ok(None)
    }

    pub fn maybe_find_outer_generic(
        &self,
        inst: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        Ok(self.find_outer_generic(inst)?.or(inst))
    }

    pub fn find_outermost_generic(
        &self,
        mut inst: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        while let Some(parent) = self.find_outer_generic(inst)? {
            inst = Some(parent);
        }
        Ok(inst)
    }

    pub fn find_specialized_generic(&self, specialize: InstId) -> Result<Option<InstId>, IrError> {
        let base = self
            .require(specialize)?
            .operands()
            .next()
            .ok_or(IrError::InvalidOperand)?;
        self.match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Generic)
    }

    pub fn find_specialize_return_value(
        &self,
        specialize: InstId,
    ) -> Result<Option<InstId>, IrError> {
        self.find_specialize_return_value_impl(specialize, &mut HashSet::new())
    }

    fn find_specialize_return_value_impl(
        &self,
        specialize: InstId,
        active: &mut HashSet<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        if !active.insert(specialize) {
            return Err(IrError::CyclicDependency);
        }
        let mut base = self
            .require(specialize)?
            .operands()
            .next()
            .ok_or(IrError::InvalidOperand)?;
        let mut resolved = HashSet::new();
        while let Some(spec) =
            self.match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Specialize)?
        {
            if !resolved.insert(spec) {
                return Err(IrError::CyclicDependency);
            }
            let Some(result) = self.find_specialize_return_value_impl(spec, active)? else {
                break;
            };
            base = Some(result);
        }
        active.remove(&specialize);
        self.match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Generic)?
            .map_or(Ok(None), |generic| self.generic_return_value(generic))
    }

    pub fn get_generic_return_value(
        &self,
        inst: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        self.match_id_through_attributed_type(inst, |op| op.main_op() == IrOp::Generic)?
            .map_or(Ok(inst), |generic| self.generic_return_value(generic))
    }
}

impl IrBuilder<'_> {
    pub fn mark_const_expr(&mut self, id: InstId) -> Result<(), IrError> {
        self.transact(|builder| {
            let ty = builder.module.data_type(id)?;
            let rate = builder.get_type(IrOp::ConstExprRate, &[])?;
            let qualified = builder.get_type(IrOp::RateQualifiedType, &[Some(rate), ty])?;
            builder.set_full_type(id, qualified)
        })
    }
}

impl IrModule {
    pub fn might_have_side_effects(
        &mut self,
        id: InstId,
        options: SideEffectAnalysisOptions,
        callee_cache: Option<&mut CalleeSideEffectCache>,
    ) -> Result<bool, IrError> {
        if self
            .match_through_attributed_type(Some(id), |op| {
                is_ir_type_op(op)
                    || op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
                    || op.is_in(IrOp::FirstLayout, IrOp::LastLayout)
                    || op.is_in(IrOp::FirstAttr, IrOp::LastAttr)
                    || op.is_in(IrOp::FirstSPIRVAsmOperand, IrOp::LastSPIRVAsmOperand)
                    || op.is_in(IrOp::FirstSetBase, IrOp::LastSetBase)
                    || op.is_in(IrOp::FirstTranslateBase, IrOp::LastTranslateBase)
            })?
            .is_some()
        {
            return Ok(false);
        }

        match self.require(id)?.op() {
            IrOp::Call => {
                Ok(
                    !(is_side_effect_free_functional_call(self, id, options, callee_cache)?
                        || self
                            .find_decoration(id, IrOp::IgnoreSideEffectsDecoration)?
                            .is_some()),
                )
            }
            IrOp::StructType
            | IrOp::StructField
            | IrOp::GLSLShaderStorageBufferType
            | IrOp::RTTIPointerType
            | IrOp::RTTIObject
            | IrOp::RTTIType
            | IrOp::Func
            | IrOp::DebugFunction
            | IrOp::DebugLexicalBlock
            | IrOp::Generic
            | IrOp::Var
            | IrOp::Param
            | IrOp::GlobalVar
            | IrOp::GlobalConstant
            | IrOp::GlobalParam
            | IrOp::StructKey
            | IrOp::GlobalGenericParam
            | IrOp::ThisTypeWitness
            | IrOp::WitnessTable
            | IrOp::WitnessTableEntry
            | IrOp::InterfaceRequirementEntry
            | IrOp::Block
            | IrOp::Each
            | IrOp::TypeEqualityWitness
            | IrOp::SPIRVResourceHeap
            | IrOp::SPIRVSamplerHeap
            | IrOp::LiveRangeStart
            | IrOp::LiveRangeEnd
            | IrOp::LoadFromUninitializedMemory
            | IrOp::Poison
            | IrOp::Nop
            | IrOp::DefaultConstruct
            | IrOp::Specialize
            | IrOp::LookupWitnessMethod
            | IrOp::GetSequentialID
            | IrOp::GetAddress
            | IrOp::SizedBufferToUnsizedBuffer
            | IrOp::GetValueFromBoundInterface
            | IrOp::MakeUInt64
            | IrOp::MakeCoopVector
            | IrOp::MakeVector
            | IrOp::MakeMatrix
            | IrOp::MakeMatrixFromScalar
            | IrOp::MakeCoopMatrixFromScalar
            | IrOp::MatrixReshape
            | IrOp::VectorReshape
            | IrOp::ExtractFirstFromPack
            | IrOp::ExtractLastFromPack
            | IrOp::TrimFirstOfPack
            | IrOp::TrimLastOfPack
            | IrOp::ShapeConcat
            | IrOp::ShapePermute
            | IrOp::ShapeSwap
            | IrOp::ShapeReduce
            | IrOp::PackBranch
            | IrOp::MakeWitnessPack
            | IrOp::NonEmptyPackWitness
            | IrOp::MakeArray
            | IrOp::MakeArrayFromElement
            | IrOp::MakeStruct
            | IrOp::MakeString
            | IrOp::GetNativeStr
            | IrOp::MakeResultError
            | IrOp::MakeResultValue
            | IrOp::GetResultError
            | IrOp::GetResultValue
            | IrOp::IsResultError
            | IrOp::MakeOptionalValue
            | IrOp::MakeOptionalNone
            | IrOp::OptionalHasValue
            | IrOp::GetOptionalValue
            | IrOp::MakeConditionalValue
            | IrOp::GetConditionalValue
            | IrOp::DifferentialPairGetPrimal
            | IrOp::DifferentialPairGetDifferential
            | IrOp::MakeDifferentialPair
            | IrOp::MakeTuple
            | IrOp::MakeValuePack
            | IrOp::GetTupleElement
            | IrOp::StructuredBufferLoad
            | IrOp::RWStructuredBufferLoad
            | IrOp::ByteAddressBufferLoad
            | IrOp::RWStructuredBufferGetElementPtr
            | IrOp::CombinedTextureSamplerGetSampler
            | IrOp::CombinedTextureSamplerGetTexture
            | IrOp::MakeCombinedTextureSampler
            | IrOp::MakeCombinedTextureSamplerFromHandle
            | IrOp::LoadSamplerDescriptorFromHeap
            | IrOp::LoadResourceDescriptorFromHeap
            | IrOp::SPIRVLoadDescriptorFromHeap
            | IrOp::Load
            | IrOp::LoadReverseGradient
            | IrOp::ReverseGradientDiffPairRef
            | IrOp::ImageSubscript
            | IrOp::FieldExtract
            | IrOp::FieldAddress
            | IrOp::GetElement
            | IrOp::GetElementPtr
            | IrOp::GetOffsetPtr
            | IrOp::GetOptiXRayPayloadPtr
            | IrOp::UpdateElement
            | IrOp::MeshOutputRef
            | IrOp::NodeOutputRecordGetElementPtr
            | IrOp::MakeVectorFromScalar
            | IrOp::Swizzle
            | IrOp::SwizzleSet
            | IrOp::Add
            | IrOp::Sub
            | IrOp::Mul
            | IrOp::ConstexprAdd
            | IrOp::ConstexprSub
            | IrOp::ConstexprMul
            | IrOp::ConstexprNeg
            | IrOp::ConstexprShl
            | IrOp::ConstexprShr
            | IrOp::ConstexprBitAnd
            | IrOp::ConstexprBitOr
            | IrOp::ConstexprBitXor
            | IrOp::ConstexprBitNot
            | IrOp::ConstexprNot
            | IrOp::ConstexprEql
            | IrOp::ConstexprNeq
            | IrOp::ConstexprGreater
            | IrOp::ConstexprLess
            | IrOp::ConstexprGeq
            | IrOp::ConstexprLeq
            | IrOp::ConstexprAnd
            | IrOp::ConstexprOr
            | IrOp::ConstexprSelect
            | IrOp::CoopMatMulAdd
            | IrOp::CoopVecMatMulAdd
            | IrOp::Lsh
            | IrOp::Rsh
            | IrOp::Eql
            | IrOp::Neq
            | IrOp::Greater
            | IrOp::Less
            | IrOp::Geq
            | IrOp::Leq
            | IrOp::BitAnd
            | IrOp::BitXor
            | IrOp::BitOr
            | IrOp::And
            | IrOp::Or
            | IrOp::Neg
            | IrOp::Not
            | IrOp::BitNot
            | IrOp::Select
            | IrOp::MakeExistential
            | IrOp::ExtractExistentialType
            | IrOp::ExtractExistentialValue
            | IrOp::ExtractExistentialWitnessTable
            | IrOp::IsNullExistential
            | IrOp::WrapExistential
            | IrOp::BuiltinCast
            | IrOp::BitCast
            | IrOp::CastFloatToInt
            | IrOp::CastIntToFloat
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::CastPtrToInt
            | IrOp::CastIntToPtr
            | IrOp::PtrCast
            | IrOp::CastEnumToInt
            | IrOp::CastIntToEnum
            | IrOp::EnumCast
            | IrOp::ConstexprIntCast
            | IrOp::ConstexprCastIntToFloat
            | IrOp::ConstexprCastFloatToInt
            | IrOp::ConstexprFloatCast
            | IrOp::ConstexprCastIntToEnum
            | IrOp::ConstexprCastEnumToInt
            | IrOp::ConstexprEnumCast
            | IrOp::CastUInt2ToDescriptorHandle
            | IrOp::CastDescriptorHandleToUInt2
            | IrOp::CastUInt64ToDescriptorHandle
            | IrOp::CastDescriptorHandleToUInt64
            | IrOp::CastDescriptorHandleToResource
            | IrOp::CastResourceToDescriptorHandle
            | IrOp::CastUIntToUntypedResourceHandle
            | IrOp::CastUntypedResourceHandleToUInt
            | IrOp::CastUIntToUntypedSamplerHandle
            | IrOp::CastUntypedSamplerHandleToUInt
            | IrOp::GetDynamicResourceHeap
            | IrOp::CastDynamicResource
            | IrOp::AllocObj
            | IrOp::BitfieldExtract
            | IrOp::BitfieldInsert
            | IrOp::PackAnyValue
            | IrOp::UnpackAnyValue
            | IrOp::Reinterpret
            | IrOp::GetNativePtr
            | IrOp::BackwardDiffIntermediateContextType
            | IrOp::MakeTargetTuple
            | IrOp::GetTargetTupleElement
            | IrOp::TorchGetCudaStream
            | IrOp::MakeTensorView
            | IrOp::TorchTensorGetView
            | IrOp::GetStringHash
            | IrOp::AllocateOpaqueHandle
            | IrOp::GetArrayLength
            | IrOp::ResolveVaryingInputRef
            | IrOp::GetPerVertexInputArray
            | IrOp::MetalCastToDepthTexture
            | IrOp::GetCurrentStage
            | IrOp::GetDispatcher
            | IrOp::GetSpecializedDispatcher
            | IrOp::GetTagForMappedSet
            | IrOp::GetTagForSpecializedSet
            | IrOp::GetTagForSuperSet
            | IrOp::GetTagForSubSet
            | IrOp::GetTagFromSequentialID
            | IrOp::GetSequentialIDFromTag
            | IrOp::CastInterfaceToTaggedUnionPtr
            | IrOp::GetElementFromTag
            | IrOp::GetTagFromTaggedUnion
            | IrOp::GetTypeTagFromTaggedUnion
            | IrOp::GetValueFromTaggedUnion
            | IrOp::MakeTaggedUnion
            | IrOp::GetTagOfElementInSet
            | IrOp::MakeDifferentialPtrPair
            | IrOp::MakeStorageTypeLoweringConfig
            | IrOp::WeakUse
            | IrOp::SPIRVLoadTexelPointerFromHeap
            | IrOp::UnboundedFuncElement
            | IrOp::UnboundedTypeElement
            | IrOp::UnboundedWitnessTableElement
            | IrOp::UnboundedGenericElement
            | IrOp::UninitializedTypeElement
            | IrOp::UninitializedWitnessTableElement
            | IrOp::NoneTypeElement
            | IrOp::NoneWitnessTableElement
            | IrOp::DetachDerivative
            | IrOp::FuncTypeOf
            | IrOp::MakeIDifferentiableWitness
            | IrOp::SpecializeExistentialsInFunc
            | IrOp::SpecializeExistentialsInType
            | IrOp::FRem
            | IrOp::IsBool
            | IrOp::IsFloat
            | IrOp::IsCoopFloat
            | IrOp::IsInt
            | IrOp::IsSignedInt
            | IrOp::IsUnsignedInt
            | IrOp::IsHalf
            | IrOp::IsBindlessTextureNVEncodable
            | IrOp::IsType => Ok(false),
            IrOp::Div | IrOp::ConstexprDiv | IrOp::IRem | IrOp::ConstexprIRem => {
                let inst = self.require(id)?;
                if !self.is_integral_scalar_or_composite_type(inst.full_type())? {
                    return Ok(false);
                }
                let divisor = inst.operands().nth(1).ok_or(IrError::InvalidOperand)?;
                let Some(divisor) = self
                    .match_id_through_attributed_type(divisor, |op| op.main_op() == IrOp::IntLit)?
                else {
                    return Ok(true);
                };
                Ok(self.int_value(divisor)? == 0)
            }
            IrOp::Annotation => {
                let target = self.require(id)?.required_operand(0)?;
                Ok(self.require(target)?.op() != IrOp::Poison)
            }
            _ => Ok(true),
        }
    }

    pub fn is_movable_inst(&mut self, id: InstId) -> Result<bool, IrError> {
        let op = self.require(id)?.op();
        if get_ir_op_info(op).is_hoistable() {
            return Ok(false);
        }
        match op {
            IrOp::MakeCoopVector
            | IrOp::Add
            | IrOp::Sub
            | IrOp::Mul
            | IrOp::FRem
            | IrOp::IRem
            | IrOp::Lsh
            | IrOp::Rsh
            | IrOp::And
            | IrOp::Or
            | IrOp::Not
            | IrOp::Neg
            | IrOp::FieldExtract
            | IrOp::FieldAddress
            | IrOp::GetElement
            | IrOp::GetElementPtr
            | IrOp::NodeOutputRecordGetElementPtr
            | IrOp::GetOffsetPtr
            | IrOp::UpdateElement
            | IrOp::Specialize
            | IrOp::LookupWitnessMethod
            | IrOp::OptionalHasValue
            | IrOp::GetOptionalValue
            | IrOp::MakeOptionalValue
            | IrOp::MakeConditionalValue
            | IrOp::GetConditionalValue
            | IrOp::MakeTuple
            | IrOp::GetTupleElement
            | IrOp::MakeStruct
            | IrOp::MakeArray
            | IrOp::MakeArrayFromElement
            | IrOp::MakeVector
            | IrOp::MakeMatrix
            | IrOp::MakeMatrixFromScalar
            | IrOp::MakeVectorFromScalar
            | IrOp::Swizzle
            | IrOp::SwizzleSet
            | IrOp::MatrixReshape
            | IrOp::MakeString
            | IrOp::MakeResultError
            | IrOp::MakeResultValue
            | IrOp::GetResultError
            | IrOp::GetResultValue
            | IrOp::CastFloatToInt
            | IrOp::CastIntToFloat
            | IrOp::CastIntToPtr
            | IrOp::CastPtrToBool
            | IrOp::CastPtrToInt
            | IrOp::PtrCast
            | IrOp::CastEnumToInt
            | IrOp::CastIntToEnum
            | IrOp::EnumCast
            | IrOp::CastDynamicResource
            | IrOp::BitAnd
            | IrOp::BitNot
            | IrOp::BitOr
            | IrOp::BitXor
            | IrOp::BitCast
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::Reinterpret
            | IrOp::Greater
            | IrOp::Less
            | IrOp::Geq
            | IrOp::Leq
            | IrOp::Neq
            | IrOp::Eql
            | IrOp::ExtractExistentialType
            | IrOp::ExtractExistentialValue
            | IrOp::ExtractExistentialWitnessTable => Ok(true),
            IrOp::Call => is_pure_functional_call(self, id, SideEffectAnalysisOptions::None),
            IrOp::Load => {
                let address = self.require(id)?.required_operand(0)?;
                let ty = self.data_type(address)?.ok_or(IrError::InvalidPayload)?;
                if matches!(
                    self.require(ty)?.op(),
                    IrOp::ConstantBufferType | IrOp::ParameterBlockType
                ) {
                    return Ok(true);
                }
                if let Some(pointer) = self.match_through_attributed_type(Some(ty), |op| {
                    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                })? {
                    let (space, _) = self.pointer_type_address_and_layout(pointer)?;
                    return Ok(space == AddressSpace::UniformConstant as u64
                        && self.require(address)?.op() == IrOp::GetElementPtr);
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetIntrinsicDefinition<'a> {
    pub inst: InstId,
    pub definition: &'a [u8],
}

impl IrModule {
    pub fn name_hint(&self, id: InstId) -> Result<Option<&[u8]>, IrError> {
        for decoration in self.decorations(id)? {
            if let Some(hint) = self.match_through_attributed_type(Some(decoration), |op| {
                op.main_op() == IrOp::NameHintDecoration
            })? {
                return Ok(Some(self.string_value(hint.required_operand(0)?)?));
            }
        }
        Ok(None)
    }

    pub fn string_value(&self, id: InstId) -> Result<&[u8], IrError> {
        let inst = self.require(id)?;
        match (inst.op(), inst.payload()) {
            (IrOp::StringLit, InstPayload::Bytes(bytes)) => Ok(bytes),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub(crate) fn matched_string_value(&self, id: InstId) -> Result<&[u8], IrError> {
        let id = self
            .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::StringLit)?
            .ok_or(IrError::InvalidPayload)?;
        self.string_value(id)
    }

    pub(crate) fn capability_name_from_literal(
        &self,
        id: InstId,
    ) -> Result<CapabilityName, IrError> {
        // Slang's generated CapabilityName enum has a 32-bit signed underlying type.
        let raw = u16::try_from(self.int_value(id)? as i32).map_err(|_| IrError::InvalidPayload)?;
        CapabilityName::from_raw(raw).ok_or(IrError::InvalidPayload)
    }

    pub fn capability_value(&self, id: InstId) -> Result<CapabilitySet, IrError> {
        let accepts = |op: IrOp| op.is_in(IrOp::FirstCapabilitySet, IrOp::LastCapabilitySet);
        let mut pending = vec![(id, false)];
        let mut active = HashSet::new();
        let mut decoded = HashMap::<InstId, CapabilitySet>::new();

        while let Some((current, children_ready)) = pending.pop() {
            if decoded.contains_key(&current) {
                continue;
            }
            let inst = self.require(current)?;
            if !children_ready
                && self
                    .match_through_attributed_type(Some(current), accepts)?
                    .is_none()
            {
                return Err(IrError::InvalidPayload);
            }
            let caps = match inst.op() {
                IrOp::CapabilityConjunction => {
                    let mut caps = CapabilitySet::default();
                    for value in inst.operands() {
                        let name = self
                            .capability_name_from_literal(value.ok_or(IrError::InvalidOperand)?)?;
                        caps.add_capability(name);
                    }
                    caps
                }
                IrOp::CapabilityDisjunction if !children_ready => {
                    if !active.insert(current) {
                        return Err(IrError::CyclicDependency);
                    }
                    pending.push((current, true));
                    for child in inst.operands().rev() {
                        pending.push((child.ok_or(IrError::InvalidOperand)?, false));
                    }
                    continue;
                }
                IrOp::CapabilityDisjunction => {
                    active.remove(&current);
                    let mut caps = CapabilitySet::default();
                    for child in inst.operands().flatten() {
                        caps.union_with(&decoded[&child]);
                    }
                    caps
                }
                _ => CapabilitySet::default(),
            };
            decoded.insert(current, caps);
        }
        decoded.remove(&id).ok_or(IrError::InvalidPayload)
    }

    pub fn find_any_target_intrinsic_decoration(
        &self,
        value: InstId,
    ) -> Result<Option<InstId>, IrError> {
        let Some(value) = self.get_resolved_inst_for_decorations(Some(value), false)? else {
            return Ok(None);
        };
        for decoration in self.decorations(value)? {
            if let Some(id) = self.match_id_through_attributed_type(Some(decoration), |op| {
                op.main_op() == IrOp::TargetIntrinsicDecoration
            })? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub fn find_best_target_decoration(
        &self,
        value: InstId,
        target: &CapabilitySet,
        accepts: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        let Some(value) = self.get_resolved_inst_for_decorations(Some(value), false)? else {
            return Ok(None);
        };
        let mut best: Option<(InstId, CapabilitySet)> = None;
        for id in self.decorations(value)? {
            let Some(id) = self.match_id_through_attributed_type(Some(id), |op| {
                op.is_in(
                    IrOp::FirstTargetSpecificDecoration,
                    IrOp::LastTargetSpecificDecoration,
                )
            })?
            else {
                continue;
            };
            let decoration = self.require(id)?;
            if !accepts(decoration.op()) {
                continue;
            }
            let caps = self.capability_value(decoration.required_operand(0)?)?;
            if caps.is_incompatible_with(target) {
                continue;
            }
            if decoration.operand_count() >= 4
                && !self.target_decoration_predicate_matches(decoration)?
            {
                continue;
            }

            let mut equal = false;
            if best.as_ref().is_none_or(|(_, best_caps)| {
                caps.is_better_for_target(best_caps, target, &mut equal)
            }) {
                best = Some((id, caps));
            }
        }
        Ok(best.map(|(id, _)| id))
    }

    fn target_decoration_predicate_matches(&self, decoration: &IrInst) -> Result<bool, IrError> {
        let predicate = self.matched_string_value(decoration.required_operand(2)?)?;
        let scrutinee = decoration.required_operand(3)?;
        match predicate {
            b"boolean" => Ok(self.require(scrutinee)?.op() == IrOp::BoolType),
            b"integral" => self.is_integral_type(Some(scrutinee)),
            b"floating" => self.is_floating_type(Some(scrutinee)),
            _ => Err(IrError::InvalidPayload),
        }
    }

    pub fn find_best_target_decoration_for_capability(
        &self,
        value: InstId,
        target: CapabilityName,
        accepts: impl Fn(IrOp) -> bool,
    ) -> Result<Option<InstId>, IrError> {
        self.find_best_target_decoration(value, &CapabilitySet::from_capability(target), accepts)
    }

    pub fn find_best_target_intrinsic_decoration(
        &self,
        value: InstId,
        target: &CapabilitySet,
    ) -> Result<Option<InstId>, IrError> {
        let winner = self.find_best_target_decoration(value, target, |op| {
            op.is_in(
                IrOp::FirstTargetSpecificDefinitionDecoration,
                IrOp::LastTargetSpecificDefinitionDecoration,
            )
        })?;
        self.match_id_through_attributed_type(winner, |op| {
            op.main_op() == IrOp::TargetIntrinsicDecoration
        })
    }

    pub fn target_intrinsic_definition(&self, id: InstId) -> Result<&[u8], IrError> {
        let inst = self.require(id)?;
        if inst.op().main_op() != IrOp::TargetIntrinsicDecoration {
            return Err(IrError::InvalidInstruction);
        }
        self.string_value(inst.required_operand(1)?)
    }

    pub fn require_prelude_text(&self, id: InstId) -> Result<&[u8], IrError> {
        let inst = self.require(id)?;
        let operand = match inst.op() {
            IrOp::RequirePreludeDecoration => 1,
            IrOp::RequirePrelude => 0,
            _ => return Err(IrError::InvalidInstruction),
        };
        self.matched_string_value(inst.required_operand(operand)?)
    }

    pub fn generic_asm_text(&self, id: InstId) -> Result<&[u8], IrError> {
        let inst = self.require(id)?;
        if inst.op().main_op() != IrOp::GenericAsm {
            return Err(IrError::InvalidInstruction);
        }
        self.matched_string_value(inst.required_operand(0)?)
    }

    pub fn find_target_intrinsic_definition(
        &self,
        callee: InstId,
        target: &CapabilitySet,
    ) -> Result<Option<TargetIntrinsicDefinition<'_>>, IrError> {
        if let Some(inst) = self.find_best_target_intrinsic_decoration(callee, target)? {
            return Ok(Some(TargetIntrinsicDefinition {
                inst,
                definition: self.target_intrinsic_definition(inst)?,
            }));
        }
        let Some(original) = self.match_id_through_attributed_type(Some(callee), |op| {
            op.is_in(
                IrOp::FirstGlobalValueWithCode,
                IrOp::LastGlobalValueWithCode,
            )
        })?
        else {
            return Ok(None);
        };
        for block in self.children(original)? {
            if let Some(inst) = self
                .match_id_through_attributed_type(self.block_terminator(block)?, |op| {
                    op.main_op() == IrOp::GenericAsm
                })?
            {
                return Ok(Some(TargetIntrinsicDefinition {
                    inst,
                    definition: self.generic_asm_text(inst)?,
                }));
            }
        }
        Ok(None)
    }
}

impl IrBuilder<'_> {
    pub fn add_target_intrinsic_decoration_with_value(
        &mut self,
        target: InstId,
        caps: InstId,
        definition: &[u8],
        predicate: Option<(&[u8], InstId)>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let definition = builder.get_string_value(definition)?;
            let mut operands = vec![Some(caps), Some(definition)];
            if let Some((predicate, scrutinee)) = predicate {
                let predicate = builder.get_string_value(predicate)?;
                operands.extend([Some(predicate), Some(scrutinee)]);
            }
            builder.add_decoration(target, IrOp::TargetIntrinsicDecoration, &operands)
        })
    }

    pub fn add_target_intrinsic_decoration(
        &mut self,
        target: InstId,
        caps: &CapabilitySet,
        definition: &[u8],
        predicate: Option<(&[u8], InstId)>,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let caps = builder.get_capability_value(caps)?;
            builder.add_target_intrinsic_decoration_with_value(target, caps, definition, predicate)
        })
    }

    pub fn add_target_decoration_with_value(
        &mut self,
        target: InstId,
        caps: InstId,
    ) -> Result<InstId, IrError> {
        self.add_decoration(target, IrOp::TargetDecoration, &[Some(caps)])
    }

    pub fn add_target_decoration(
        &mut self,
        target: InstId,
        caps: &CapabilitySet,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let caps = builder.get_capability_value(caps)?;
            builder.add_target_decoration_with_value(target, caps)
        })
    }

    pub fn add_require_prelude_decoration(
        &mut self,
        target: InstId,
        caps: Option<&CapabilitySetVal>,
        prelude: &[u8],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let caps = builder.get_capability_value(&CapabilitySet::from_val(caps))?;
            let prelude = builder.get_string_value(prelude)?;
            builder.add_decoration(
                target,
                IrOp::RequirePreludeDecoration,
                &[Some(caps), Some(prelude)],
            )
        })
    }

    pub fn add_require_glsl_extension_decoration(
        &mut self,
        target: InstId,
        extension: &[u8],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let extension = builder.get_string_value(extension)?;
            builder.add_decoration(
                target,
                IrOp::RequireGLSLExtensionDecoration,
                &[Some(extension)],
            )
        })
    }

    pub fn add_require_glsl_version_decoration(
        &mut self,
        target: InstId,
        version: i64,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let version = builder.get_default_int_value(version)?;
            builder.add_decoration(target, IrOp::RequireGLSLVersionDecoration, &[Some(version)])
        })
    }

    pub fn add_require_wgsl_extension_decoration(
        &mut self,
        target: InstId,
        extension: &[u8],
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let extension = builder.get_string_value(extension)?;
            builder.add_decoration(
                target,
                IrOp::RequireWGSLExtensionDecoration,
                &[Some(extension)],
            )
        })
    }
}

impl std::ops::AddAssign<isize> for LayoutOffset {
    fn add_assign(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        if self.is_invalid() || (delta < 0 && (self.raw() as isize) < delta.wrapping_neg()) {
            *self = Self::INVALID;
            return;
        }
        *self = match self.raw().checked_add_signed(delta) {
            Some(raw) if raw <= LayoutSize::MAX_FINITE => Self::from_raw(raw),
            _ => Self::INVALID,
        };
    }
}
