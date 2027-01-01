// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-legalize-types.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use indexmap::IndexMap;

use crate::{
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, VarLayoutBuilder, is_ir_type_op,
    },
    ir_insts_info::IrOp,
    ir_util::{
        copy_name_hint_and_debug_with_builder, is_work_graph_record_type, struct_field_types,
    },
    rich_diagnostics::{DiagnosticValue, emit_generated},
    type_system_shared::AddressSpace,
    type_text_util::compile_target,
};

pub fn is_resource_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let ty = module.unwrap_array(ty)?;
    Ok(module
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                || op.is_in(IrOp::FirstBuiltinGenericType, IrOp::LastBuiltinGenericType)
                || op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
                || op.main_op() == IrOp::SubpassInputType
                || op.is_in(
                    IrOp::FirstUntypedBufferResourceType,
                    IrOp::LastUntypedBufferResourceType,
                )
        })?
        .is_some())
}

pub use crate::ir_util::find_first_use_loc as find_best_source_loc_from_uses;

#[derive(Clone, Debug, Default)]
pub enum LegalType {
    #[default]
    None,
    Simple(Option<InstId>),
    ImplicitDeref(Arc<LegalType>),
    Tuple(Arc<[(InstId, LegalType)]>),
    Pair(Arc<LegalPair>),
    WrappedBuffer {
        simple_type: InstId,
        element_info: Arc<LegalElementWrapping>,
    },
}

#[derive(Clone, Debug)]
pub struct LegalPair {
    pub ordinary: LegalType,
    pub special: LegalType,
    pub info: Option<Arc<PairInfo>>,
}

#[derive(Clone, Debug, Default)]
pub enum LegalElementWrapping {
    #[default]
    None,
    Simple {
        key: InstId,
        ty: Option<InstId>,
    },
    ImplicitDeref(Arc<LegalElementWrapping>),
    Tuple(Arc<[(InstId, LegalElementWrapping)]>),
    Pair {
        ordinary: Arc<LegalElementWrapping>,
        special: Arc<LegalElementWrapping>,
        info: Option<Arc<PairInfo>>,
    },
}

#[derive(Clone, Debug)]
pub struct PairElement {
    pub key: InstId,
    pub ty: LegalType,
    pub flags: u32,
    pub field_pair_info: Option<Arc<PairInfo>>,
}

#[derive(Clone, Debug, Default)]
pub struct PairInfo {
    pub elements: Vec<PairElement>,
}

impl PairInfo {
    pub const HAS_ORDINARY: u32 = 1;
    pub const HAS_SPECIAL: u32 = 2;

    pub fn find_element(&self, key: InstId) -> Option<&PairElement> {
        self.elements.iter().find(|element| element.key == key)
    }
}

impl LegalType {
    pub fn implicit_deref(value: Self) -> Self {
        Self::ImplicitDeref(Arc::new(value))
    }

    pub fn tuple(elements: Vec<(InstId, Self)>) -> Self {
        assert!(!elements.is_empty());
        Self::Tuple(elements.into())
    }

    pub fn pair(ordinary: Self, special: Self, info: Option<Arc<PairInfo>>) -> Self {
        match (ordinary, special) {
            (Self::None, other) | (other, Self::None) => other,
            (ordinary, special) => Self::Pair(Arc::new(LegalPair {
                ordinary,
                special,
                info,
            })),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainedTypeProperty {
    Opaque,
    Unsized,
}

fn find_contained_type_with_property(
    module: &IrModule,
    ty: InstId,
    property: ContainedTypeProperty,
) -> Result<Option<InstId>, IrError> {
    let mut active = HashSet::new();
    let mut pending = vec![(ty, false)];
    while let Some((ty, exit)) = pending.pop() {
        if exit {
            active.remove(&ty);
            continue;
        }
        if active.contains(&ty) {
            // An impossible by-value cycle is opaque, but later siblings may still be unsized.
            if property == ContainedTypeProperty::Opaque {
                return Ok(Some(ty));
            }
            continue;
        }
        let matched = match property {
            ContainedTypeProperty::Opaque => is_resource_type(module, Some(ty))?,
            ContainedTypeProperty::Unsized => module
                .match_through_attributed_type(Some(ty), |op| {
                    op.main_op() == IrOp::UnsizedArrayType
                })?
                .is_some(),
        };
        if matched {
            return Ok(Some(ty));
        }
        if let Some(structure) = module
            .match_id_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::StructType)?
        {
            active.insert(ty);
            pending.push((ty, true));
            let start = pending.len();
            for field in struct_field_types(module, structure)? {
                if let Some(value) = field? {
                    pending.push((value, false));
                }
            }
            pending[start..].reverse();
        } else if let Some(array) = module.match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        })? {
            if let Some(value) = array.operands().next().ok_or(IrError::InvalidOperand)? {
                pending.push((value, false));
            }
        } else if let Some(tuple) = module.match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstTupleTypeBase, IrOp::LastTupleTypeBase)
        })? {
            for operand in tuple.operands().rev() {
                if let Some(element) =
                    module.match_id_through_attributed_type(operand, is_ir_type_op)?
                {
                    pending.push((element, false));
                }
            }
        }
    }
    Ok(None)
}

/// Return the first matching type in storage order. An array of resources is
/// itself an opaque leaf, so its array dimensions are preserved in the result.
pub fn is_opaque_type(module: &IrModule, ty: InstId) -> Result<Option<InstId>, IrError> {
    find_contained_type_with_property(module, ty, ContainedTypeProperty::Opaque)
}

pub fn is_unsized_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(find_contained_type_with_property(module, ty, ContainedTypeProperty::Unsized)?.is_some())
}

pub fn is_pointer_to_resource_type(module: &IrModule, mut ty: InstId) -> Result<bool, IrError> {
    let mut seen = HashSet::new();
    while let Some(pointer) = module.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? {
        if !seen.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
        let (space, _) = module.pointer_type_address_and_layout(pointer)?;
        if space == AddressSpace::StorageBuffer as u64 || space == AddressSpace::UserPointer as u64
        {
            return Ok(true);
        }
        let Some(value) = pointer.operands().next().ok_or(IrError::InvalidOperand)? else {
            return Ok(false);
        };
        ty = value;
    }
    is_resource_type(module, Some(ty))
}

/// The nearest variable appears first. A missing link contributes no offsets.
#[derive(Clone, Debug, Default)]
pub struct LegalVarChain {
    primary: Option<Arc<SimpleLegalVarChain>>,
}

#[derive(Debug)]
pub struct SimpleLegalVarChain {
    pub var_layout: InstId,
    pub next: Option<Arc<Self>>,
}

impl LegalVarChain {
    pub fn with_layout(&self, layout: Option<InstId>) -> Self {
        let Some(var_layout) = layout else {
            return self.clone();
        };
        Self {
            primary: Some(Arc::new(SimpleLegalVarChain {
                var_layout,
                next: self.primary.clone(),
            })),
        }
    }

    pub fn primary(&self) -> Option<&SimpleLegalVarChain> {
        self.primary.as_deref()
    }
}

fn var_layouts(chain: Option<&SimpleLegalVarChain>) -> impl Iterator<Item = InstId> {
    std::iter::successors(chain, |entry| entry.next.as_deref()).map(|entry| entry.var_layout)
}

pub fn get_deref_type_layout(
    module: &IrModule,
    layout: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    if let Some(group) = module.match_through_attributed_type(layout, |op| {
        op.main_op() == IrOp::ParameterGroupTypeLayout
    })? {
        return Ok(group.operand(2));
    }
    Ok(layout)
}

pub fn get_field_layout(
    module: &IrModule,
    mut layout: Option<InstId>,
    key: InstId,
) -> Result<Option<InstId>, IrError> {
    let mut visited = HashSet::new();
    while let Some(id) = layout {
        if !visited.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        if let Some(array) = module
            .match_through_attributed_type(layout, |op| op.main_op() == IrOp::ArrayTypeLayout)?
        {
            layout = array.operand(0);
        } else if let Some(group) = module.match_through_attributed_type(layout, |op| {
            op.main_op() == IrOp::ParameterGroupTypeLayout
        })? {
            layout = group.operand(2);
        } else {
            if let Some(structure) = module.match_id_through_attributed_type(layout, |op| {
                op.main_op() == IrOp::StructTypeLayout
            })? {
                for attr in module.attribute_run(structure, IrOp::StructFieldLayoutAttr)? {
                    let field = module.require(attr)?;
                    if field.operand(0) == Some(key) {
                        return Ok(field.operand(1));
                    }
                }
            }
            break;
        }
    }
    Ok(None)
}

fn offset(
    module: &IrModule,
    layout: InstId,
    kind: Kind,
) -> Result<Option<(usize, usize)>, IrError> {
    module
        .var_layout_find_offset_attr(layout, kind)?
        .map(|attr| module.var_offset_attr_values(attr))
        .transpose()
}

pub fn find_register_space_resource_info(
    module: &IrModule,
    layout: InstId,
) -> Result<isize, IrError> {
    let ty = module.var_layout_type(layout)?;
    if let Some(group) = module.match_through_attributed_type(Some(ty), |op| {
        op.main_op() == IrOp::ParameterGroupTypeLayout
    })? && let Some((space, _)) =
        offset(module, group.required_operand(0)?, Kind::RegisterSpace)?
    {
        let sub = offset(module, layout, Kind::SubElementRegisterSpace)?
            .unwrap_or_default()
            .0;
        return Ok(space.wrapping_add(sub) as isize);
    }
    Ok(offset(module, layout, Kind::RegisterSpace)?.map_or(-1, |(value, _)| value as isize))
}

pub fn build_simple_var_layout(
    module: &IrModule,
    builder: &mut VarLayoutBuilder,
    chain: Option<&SimpleLegalVarChain>,
    ty: InstId,
) -> Result<(), IrError> {
    for attr in module.type_layout_size_attrs(ty)? {
        let kind = module.layout_attr_kind(attr)?;
        let resource = builder.find_or_add_resource_info(kind)?;
        for layout in var_layouts(chain) {
            if let Some((index, space)) = offset(module, layout, kind)? {
                resource.offset += index as isize;
                resource.space = resource.space.wrapping_add(space);
            }
        }
    }
    if !builder.uses_resource_kind(Kind::RegisterSpace)? {
        let mut space = None;
        for layout in var_layouts(chain) {
            if let Some(current) = space {
                if let Some((sub, _)) = offset(module, layout, Kind::SubElementRegisterSpace)? {
                    space = Some(usize::wrapping_add(current, sub));
                }
            } else {
                let register = find_register_space_resource_info(module, layout)?;
                if register != -1 {
                    space = Some(register as usize);
                }
            }
        }
        if let Some(value) = space.filter(|&value| value != 0) {
            builder
                .find_or_add_resource_info(Kind::RegisterSpace)?
                .offset = LayoutOffset::from_raw(value);
        }
    }
    Ok(())
}

pub fn create_simple_var_layout(
    builder: &mut IrBuilder<'_>,
    chain: Option<&SimpleLegalVarChain>,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let Some(ty) = ty else { return Ok(None) };
    let mut layout = VarLayoutBuilder::new(ty);
    build_simple_var_layout(builder.module(), &mut layout, chain, ty)?;
    layout.build(builder).map(Some)
}

pub fn create_var_layout(
    builder: &mut IrBuilder<'_>,
    chain: &LegalVarChain,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    create_simple_var_layout(builder, chain.primary(), ty)
}

/// The AST owns declarations, so the lookup borrows each parent directly.
pub trait Declaration {
    fn parent_decl(&self) -> Option<&Self>;
    fn is_module_decl(&self) -> bool;
}

pub fn find_module_for_decl<D: Declaration>(decl: Option<&D>) -> Option<&D> {
    std::iter::successors(decl, |d| d.parent_decl()).find(|d| d.is_module_decl())
}

fn builtin_generic(
    builder: &mut IrBuilder<'_>,
    op: IrOp,
    element: Option<InstId>,
    layout: Option<InstId>,
) -> Result<InstId, IrError> {
    let operands = [element, layout];
    builder.get_type(op, &operands[..1 + usize::from(layout.is_some())])
}

fn declare_struct_fields(
    builder: &mut IrBuilder<'_>,
    structure: InstId,
    field: &LegalType,
) -> Result<LegalElementWrapping, IrError> {
    use LegalElementWrapping as Wrap;
    Ok(match field {
        LegalType::None => Wrap::None,
        LegalType::Simple(ty) => {
            let key = builder.create_struct_key()?;
            builder.create_struct_field(Some(structure), key, *ty)?;
            Wrap::Simple { key, ty: *ty }
        }
        LegalType::ImplicitDeref(inner) => {
            Wrap::ImplicitDeref(Arc::new(declare_struct_fields(builder, structure, inner)?))
        }
        LegalType::Pair(pair) => Wrap::Pair {
            ordinary: Arc::new(declare_struct_fields(builder, structure, &pair.ordinary)?),
            special: Arc::new(declare_struct_fields(builder, structure, &pair.special)?),
            info: pair.info.clone(),
        },
        LegalType::Tuple(elements) => {
            let mut fields = Vec::with_capacity(elements.len());
            for (key, element) in elements.iter() {
                fields.push((*key, declare_struct_fields(builder, structure, element)?));
            }
            Wrap::Tuple(fields.into())
        }
        _ => return Err(IrError::InvalidPayload),
    })
}

pub fn create_legal_uniform_buffer_type_for_existentials(
    builder: &mut IrBuilder<'_>,
    op: IrOp,
    element: &LegalType,
    layout: Option<InstId>,
) -> Result<LegalType, IrError> {
    builder.transact(|builder| {
        let structure = builder.create_struct_type()?;
        let element_info = declare_struct_fields(builder, structure, element)?;
        let simple_type = builtin_generic(builder, op, Some(structure), layout)?;
        Ok(LegalType::WrappedBuffer {
            simple_type,
            element_info: Arc::new(element_info),
        })
    })
}

/// Customization points supplied by the IR legalization pass.
pub trait TypeLegalizationPolicy {
    fn is_special_type(&self, module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError>;
    fn is_simple_type(&self, module: &IrModule, ty: InstId) -> Result<bool, IrError>;
    fn create_legal_uniform_buffer_type(
        &self,
        builder: &mut IrBuilder<'_>,
        op: IrOp,
        element: &LegalType,
        layout: Option<InstId>,
    ) -> Result<LegalType, IrError>;
    fn should_legalize_parameter_block_element_type(&self) -> bool {
        false
    }
}

fn uniform_buffer(
    policy: &dyn TypeLegalizationPolicy,
    builder: &mut IrBuilder<'_>,
    op: IrOp,
    element: &LegalType,
    layout: Option<InstId>,
) -> Result<LegalType, IrError> {
    match element {
        LegalType::None => Ok(LegalType::None),
        LegalType::Simple(ty) => Ok(LegalType::Simple(Some(builtin_generic(
            builder, op, *ty, layout,
        )?))),
        LegalType::ImplicitDeref(inner) => Ok(LegalType::implicit_deref(uniform_buffer(
            policy, builder, op, inner, layout,
        )?)),
        _ => policy.create_legal_uniform_buffer_type(builder, op, element, layout),
    }
}

pub fn create_legal_uniform_buffer_type_for_resources(
    policy: &dyn TypeLegalizationPolicy,
    builder: &mut IrBuilder<'_>,
    op: IrOp,
    element: &LegalType,
    layout: Option<InstId>,
) -> Result<LegalType, IrError> {
    builder.transact(|builder| match element {
        LegalType::Simple(_) => Ok(LegalType::implicit_deref(element.clone())),
        LegalType::Pair(pair) => Ok(LegalType::pair(
            uniform_buffer(policy, builder, op, &pair.ordinary, layout)?,
            LegalType::implicit_deref(pair.special.clone()),
            pair.info.clone(),
        )),
        LegalType::Tuple(elements) => Ok(LegalType::tuple(
            elements
                .iter()
                .map(|(key, ty)| (*key, LegalType::implicit_deref(ty.clone())))
                .collect(),
        )),
        _ => Err(IrError::InvalidPayload),
    })
}

#[derive(Clone, Copy)]
enum TypeWrapper {
    Pointer(InstId),
    Array { op: IrOp, count: Option<InstId> },
}

impl TypeWrapper {
    fn wrap(self, builder: &mut IrBuilder<'_>, ty: &LegalType) -> Result<LegalType, IrError> {
        match ty {
            LegalType::None => {
                if let Self::Pointer(id) = self {
                    let pointer = builder.module().require(id)?;
                    if pointer.op().main_op() == IrOp::PtrType {
                        let space = builder.module().pointer_type_address_and_layout(pointer)?.0;
                        if space == AddressSpace::UserPointer as u64
                            || space == AddressSpace::Global as u64
                        {
                            let void = builder.get_type(IrOp::VoidType, &[])?;
                            return Ok(LegalType::Simple(Some(
                                builder.get_pointer_type_with_address_space(void, id)?,
                            )));
                        }
                    }
                }
                Ok(LegalType::None)
            }
            LegalType::Simple(element) => {
                let ty = match self {
                    Self::Array { op, count } => {
                        builder.get_array_type_base(op, *element, count, None)?
                    }
                    Self::Pointer(id) => {
                        let pointer = builder.module().require(id)?;
                        let op = pointer.op();
                        if builder.module().pointer_type_address_and_layout(pointer)?.0
                            != AddressSpace::Generic as u64
                        {
                            builder.get_pointer_type_with_address_space(*element, id)?
                        } else {
                            builtin_generic(builder, op, *element, None)?
                        }
                    }
                };
                Ok(LegalType::Simple(Some(ty)))
            }
            LegalType::ImplicitDeref(value) => {
                Ok(LegalType::implicit_deref(self.wrap(builder, value)?))
            }
            LegalType::Pair(pair) => Ok(LegalType::pair(
                self.wrap(builder, &pair.ordinary)?,
                self.wrap(builder, &pair.special)?,
                pair.info.clone(),
            )),
            LegalType::Tuple(elements) => {
                let mut wrapped = Vec::with_capacity(elements.len());
                for (key, element) in elements.iter() {
                    wrapped.push((*key, self.wrap(builder, element)?));
                }
                Ok(LegalType::tuple(wrapped))
            }
            _ => Err(IrError::InvalidPayload),
        }
    }
}

#[derive(Default)]
struct TupleTypeBuilder {
    ordinary: Vec<(InstId, Option<InstId>)>,
    special: Vec<(InstId, LegalType)>,
    pairs: PairInfo,
    any_ordinary: bool,
    complex: bool,
}

impl TupleTypeBuilder {
    fn add_field(
        &mut self,
        key: InstId,
        field: LegalType,
        is_special: bool,
        original: Option<InstId>,
    ) -> Result<(), IrError> {
        let mut leaf = &field;
        while let LegalType::ImplicitDeref(inner) = leaf {
            self.complex = true;
            leaf = inner;
        }
        let (ordinary, special, info) = match leaf {
            LegalType::None => {
                self.complex = true;
                (LegalType::None, LegalType::None, None)
            }
            LegalType::Simple(_) if !is_special => (leaf.clone(), LegalType::None, None),
            LegalType::Pair(pair) if !is_special => (
                pair.ordinary.clone(),
                pair.special.clone(),
                pair.info.clone(),
            ),
            LegalType::Simple(_) | LegalType::Tuple(_) | LegalType::Pair(_) => {
                (LegalType::None, field.clone(), None)
            }
            _ => return Err(IrError::InvalidPayload),
        };
        let mut flags = 0;
        let ordinary_ty = match &ordinary {
            LegalType::None => None,
            LegalType::Simple(ty) => {
                self.any_ordinary = true;
                self.complex |= *ty != original;
                flags |= PairInfo::HAS_ORDINARY;
                *ty
            }
            _ => return Err(IrError::InvalidPayload),
        };
        self.ordinary.push((key, ordinary_ty));
        if !matches!(special, LegalType::None) {
            self.complex = true;
            flags |= PairInfo::HAS_SPECIAL;
            self.special.push((key, special.clone()));
        }
        self.pairs.elements.push(PairElement {
            key,
            ty: LegalType::pair(ordinary, special, info.clone()),
            flags,
            field_pair_info: info,
        });
        Ok(())
    }

    fn finish(
        self,
        builder: &mut IrBuilder<'_>,
        ty: InstId,
        original: InstId,
    ) -> Result<LegalType, IrError> {
        if !self.complex {
            return Ok(if self.any_ordinary {
                LegalType::Simple(Some(ty))
            } else {
                LegalType::None
            });
        }
        let ordinary = if self.any_ordinary {
            let result = builder.create_struct_type()?;
            let location = builder.module().require(original)?.source_loc;
            builder.set_inst_source_loc(result, location)?;
            builder.transfer_decorations(original, result)?;
            copy_name_hint_and_debug_with_builder(builder, original, result)?;
            if builder
                .module()
                .find_decoration(result, IrOp::SynthesizedParameterGroupDecoration)?
                .is_some()
            {
                builder.add_decoration(original, IrOp::SynthesizedParameterGroupDecoration, &[])?;
            }
            builder.insert_with_undo(result, InsertLocation::After(original))?;
            let optimizable = builder
                .module()
                .find_decoration(result, IrOp::OptimizableTypeDecoration)?
                .is_some();
            for (key, field_ty) in self.ordinary {
                let field_ty = match field_ty {
                    Some(ty) => ty,
                    None if optimizable => continue,
                    None => builder.get_type(IrOp::VoidType, &[])?,
                };
                let original_field = builder
                    .module()
                    .find_struct_field(original, key)?
                    .ok_or(IrError::InvalidInstruction)?;
                let field = builder.create_struct_field(Some(result), key, field_ty)?;
                builder.transfer_decorations(original_field, field)?;
            }
            LegalType::Simple(Some(result))
        } else {
            LegalType::None
        };
        if self.special.is_empty() {
            return Ok(ordinary);
        }
        let info = self.any_ordinary.then(|| Arc::new(self.pairs));
        Ok(LegalType::pair(
            ordinary,
            LegalType::tuple(self.special),
            info,
        ))
    }
}

/// A pass owns one cache per module, target and legalization policy.
pub struct TypeLegalizationContext<'a> {
    pub policy: &'a dyn TypeLegalizationPolicy,
    pub target: i32,
    pub sink: &'a mut DiagnosticSink,
    cache: Arc<Mutex<IndexMap<InstId, LegalType>>>,
    active_pointer_values: Vec<(Option<InstId>, usize)>,
    active_types: HashSet<(InstId, usize)>,
}

type LegalResult = Result<LegalType, IrDiagnosticError>;

impl<'a> TypeLegalizationContext<'a> {
    pub fn new(
        policy: &'a dyn TypeLegalizationPolicy,
        target: i32,
        sink: &'a mut DiagnosticSink,
    ) -> Self {
        Self {
            policy,
            target,
            sink,
            cache: Arc::default(),
            active_pointer_values: Vec::new(),
            active_types: HashSet::new(),
        }
    }

    pub fn legalize_type(
        &mut self,
        builder: &mut IrBuilder<'_>,
        ty: Option<InstId>,
    ) -> LegalResult {
        let saved = self.cache.lock().unwrap().len();
        let result = builder.transact_result(|builder| self.legalize(builder, ty));
        if result.is_err() {
            self.cache.lock().unwrap().truncate(saved);
        } else if self.cache.lock().unwrap().len() != saved {
            builder.record_legal_type_cache(&self.cache, saved);
        }
        result
    }

    fn legalize(&mut self, builder: &mut IrBuilder<'_>, ty: Option<InstId>) -> LegalResult {
        let Some(ty) = ty else {
            return Ok(LegalType::Simple(None));
        };
        if let Some(result) = self.cache.lock().unwrap().get(&ty) {
            return Ok(result.clone());
        }
        // Pointer recursion is legal. The same by-value type at the same
        // indirection depth would recurse without consuming a pointer.
        let active = (ty, self.active_pointer_values.len());
        if !self.active_types.insert(active) {
            return Err(IrError::CyclicDependency.into());
        }
        let result = self.legalize_impl(builder, ty);
        self.active_types.remove(&active);
        let result = result?;
        self.cache.lock().unwrap().insert(ty, result.clone());
        Ok(result)
    }

    fn legalize_impl(&mut self, builder: &mut IrBuilder<'_>, ty: InstId) -> LegalResult {
        let module = builder.module();
        let simple = LegalType::Simple(Some(ty));
        if module
            .find_decoration_matching(ty, |op| op.main_op() == IrOp::TargetIntrinsicDecoration)?
            .is_some()
            || is_work_graph_record_type(module, ty)?
            || self.policy.is_simple_type(module, ty)?
        {
            return Ok(simple);
        }
        builder.set_insert_location(InsertLocation::Before(ty));
        let module = builder.module();
        if let Some(group) = module.match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(
                IrOp::FirstUniformParameterGroupType,
                IrOp::LastUniformParameterGroupType,
            )
        })? {
            return self.legalize_group(builder, ty, group);
        }
        if let Some(buffer) = module.match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(
                IrOp::FirstHLSLStructuredBufferTypeBase,
                IrOp::LastHLSLStructuredBufferTypeBase,
            )
        })? {
            let element = module
                .require(buffer)?
                .operands()
                .next()
                .ok_or(IrError::InvalidOperand)?;
            let changed = match self.legalize(builder, element)? {
                LegalType::Simple(ty) if ty != element => ty,
                LegalType::None => Some(builder.get_type(IrOp::IntType, &[])?),
                _ => return Ok(LegalType::Simple(Some(buffer))),
            };
            let buffer = builder.module().require(buffer)?;
            let op = buffer.op();
            let mut args = buffer.operands().collect::<Vec<_>>();
            args[0] = changed;
            return Ok(LegalType::Simple(Some(builder.get_type(op, &args)?)));
        }
        if is_resource_type(module, Some(ty))? {
            // Arrays of parameter groups can contain elements split by the policy.
            let Some(group) =
                module.match_id_through_attributed_type(module.unwrap_array(Some(ty))?, |op| {
                    op.is_in(
                        IrOp::FirstUniformParameterGroupType,
                        IrOp::LastUniformParameterGroupType,
                    )
                })?
            else {
                return Ok(simple);
            };
            if matches!(self.legalize(builder, Some(group))?, LegalType::Simple(_)) {
                return Ok(simple);
            }
        }
        let module = builder.module();
        if let Some(pseudo) = module
            .match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::PseudoPtrType)?
        {
            let element = pseudo.operands().next().ok_or(IrError::InvalidOperand)?;
            return self.legalize(builder, element);
        }
        if let Some(pointer) = module.match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })? {
            return self.legalize_pointer(builder, pointer);
        }
        if let Some(structure) = module
            .match_id_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::StructType)?
        {
            let fields = module.children(structure)?.collect::<Vec<_>>();
            let mut result = TupleTypeBuilder::default();
            for field in fields {
                let module = builder.module();
                if module
                    .match_through_attributed_type(Some(field), |op| {
                        op.main_op() == IrOp::StructField
                    })?
                    .is_none()
                {
                    continue;
                }
                let field = module.require(field)?;
                let key = field.required_operand(0)?;
                let field_ty = field.operands().nth(1).ok_or(IrError::InvalidOperand)?;
                let special = self.policy.is_special_type(module, field_ty)?;
                let legal = self.legalize(builder, field_ty)?;
                result.add_field(key, legal, special, field_ty)?;
            }
            return Ok(result.finish(builder, ty, structure)?);
        }
        if let Some(array) = module.match_id_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        })? {
            let inst = module.require(array)?;
            let op = inst.op();
            let element = inst.required_operand(0)?;
            let count = if op == IrOp::ArrayType {
                inst.operand(1)
            } else {
                None
            };
            let legal = self.legalize(builder, Some(element))?;
            if let LegalType::Simple(result) = &legal {
                let result = result.ok_or(IrError::InvalidOperand)?;
                if builder.module().require(result)?.op() == IrOp::VoidType {
                    return Ok(LegalType::None);
                }
                if result == element {
                    return Ok(LegalType::Simple(Some(array)));
                }
            }
            return Ok(TypeWrapper::Array { op, count }.wrap(builder, &legal)?);
        }
        Ok(simple)
    }

    fn legalize_pointer(&mut self, builder: &mut IrBuilder<'_>, pointer: InstId) -> LegalResult {
        let original = builder
            .module()
            .require(pointer)?
            .operands()
            .next()
            .ok_or(IrError::InvalidOperand)?;
        if let Some((_, used)) = self
            .active_pointer_values
            .iter_mut()
            .find(|(ty, _)| *ty == original)
        {
            *used += 1;
            return Ok(LegalType::Simple(Some(pointer)));
        }
        self.active_pointer_values.push((original, 0));
        let value = self.legalize(builder, original);
        let (_, used) = self
            .active_pointer_values
            .pop()
            .expect("balanced pointer stack");
        let value = value?;
        if matches!(&value,LegalType::Simple(ty) if *ty==original) {
            return Ok(LegalType::Simple(Some(pointer)));
        }
        if used != 0 {
            return Err(IrError::CyclicDependency.into());
        }
        Ok(TypeWrapper::Pointer(pointer).wrap(builder, &value)?)
    }

    fn legalize_group(
        &mut self,
        builder: &mut IrBuilder<'_>,
        ty: InstId,
        group: InstId,
    ) -> LegalResult {
        let module = builder.module();
        let inst = module.require(group)?;
        let op = inst.op();
        let original = inst.required_operand(0)?;
        let layout = inst.operands().nth(1).flatten();
        let metal = matches!(
            self.target,
            compile_target::METAL | compile_target::METAL_LIB | compile_target::METAL_LIB_ASM
        );
        let legal = if metal
            && op.main_op() == IrOp::ParameterBlockType
            && !self.policy.should_legalize_parameter_block_element_type()
        {
            LegalType::Simple(Some(original))
        } else {
            let synthesized = module
                .find_decoration_matching(original, |op| {
                    op.main_op() == IrOp::SynthesizedParameterGroupDecoration
                })?
                .is_some();
            let legal = self.legalize(builder, Some(original))?;
            if let LegalType::Pair(pair) = &legal
                && op.main_op() == IrOp::ConstantBufferType
                && !synthesized
            {
                self.diagnose_leaking_fields(builder.module(), ty, &pair.special)?;
            }
            if self
                .policy
                .is_special_type(builder.module(), Some(original))?
            {
                return Ok(self
                    .policy
                    .create_legal_uniform_buffer_type(builder, op, &legal, layout)?);
            }
            legal
        };
        Ok(uniform_buffer(self.policy, builder, op, &legal, layout)?)
    }

    fn diagnose_leaking_fields(
        &mut self,
        module: &IrModule,
        group: InstId,
        special: &LegalType,
    ) -> Result<(), IrDiagnosticError> {
        let location = find_best_source_loc_from_uses(module, group)?;
        emit_generated(
            self.sink,
            b"specialTypeLeaksFromParameterGroup",
            &[("location", DiagnosticValue::Location(location))],
        )?;
        if let LegalType::Tuple(elements) = special {
            for (key, _) in elements.iter() {
                let member = module.require(*key)?.source_loc;
                let member = if member.is_valid() { member } else { location };
                emit_generated(
                    self.sink,
                    b"specialTypeMemberLeaksFromParameterGroup",
                    &[("location", DiagnosticValue::Location(member))],
                )?;
            }
        }
        Ok(())
    }
}
