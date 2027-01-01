// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-util.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    sync::{Arc, Mutex},
};

use indexmap::IndexMap;

use crate::{
    artifact_desc_util::ArtifactDesc,
    diagnostic_sink::append_general_float,
    ir::{
        InsertLocation, InstId, InstPayload, IrBuilder, IrDumpError, IrDumpInputs, IrDumpOptions,
        IrError, IrModule, SideEffectAnalysisOptions, UseId, UseSlot, is_ir_type_op,
    },
    ir_clone::{IrCloneEnv, clone_decoration_from, clone_inst},
    ir_deduplicate::InstKey,
    ir_dominators::{DominatorTree, compute_dominator_tree, get_reverse_mirrored_postorder},
    ir_insts_info::{IrOp, get_ir_op_info},
    legalize_types::is_resource_type,
    source_loc::SourceLoc,
    type_system_shared::{
        AccessQualifier, AddressSpace, AnnotationKind, BaseType, RESOURCE_ACCESS_FEEDBACK,
        RESOURCE_ACCESS_RASTERIZER_ORDERED, RESOURCE_ACCESS_READ_ONLY, RESOURCE_ACCESS_WRITE_ONLY,
        TEXTURE_ACCESS_PARAMETER_INDEX, TEXTURE_IS_ARRAY_PARAMETER_INDEX,
        TEXTURE_IS_COMBINED_PARAMETER_INDEX, TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX,
        TEXTURE_IS_SHADOW_PARAMETER_INDEX, TEXTURE_SHAPE_PARAMETER_INDEX,
    },
};

/// A cache belongs to one analysis pass. Mutating callee decorations or associations can stale it.
pub type CalleeSideEffectCache = HashMap<Option<InstId>, bool>;

pub fn is_unsized_buffer_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(ty)?.op(),
        IrOp::HLSLUnsizedStructuredBufferType
            | IrOp::HLSLUnsizedRWStructuredBufferType
            | IrOp::HLSLUnsizedByteAddressBufferType
            | IrOp::HLSLUnsizedRWByteAddressBufferType
    ))
}

pub fn is_struct_empty(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let Some(ty) =
        module.match_id_through_attributed_type(ty, |op| op.main_op() == IrOp::StructType)?
    else {
        return Ok(false);
    };
    is_empty_aggregate(module, ty, false)
}

pub fn is_empty_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    is_empty_aggregate(module, ty, true)
}

fn is_empty_aggregate(module: &IrModule, ty: InstId, payload: bool) -> Result<bool, IrError> {
    let mut active = HashSet::new();
    let mut finished = HashSet::new();
    let mut pending = vec![(Some(ty), false)];
    while let Some((ty, exit)) = pending.pop() {
        let Some(ty) = ty else {
            return if payload {
                Err(IrError::InvalidPayload)
            } else {
                Ok(false)
            };
        };
        if exit {
            active.remove(&ty);
            finished.insert(ty);
            continue;
        }
        if finished.contains(&ty) {
            continue;
        }
        if !active.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
        pending.push((Some(ty), true));
        if payload
            && module
                .find_decoration_matching(ty, |op| op.main_op() == IrOp::TargetIntrinsicDecoration)?
                .is_some()
        {
            return Ok(false);
        }
        if module
            .match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::VoidType)?
            .is_some()
        {
            continue;
        }
        if payload
            && let Some(array) = module.match_through_attributed_type(Some(ty), |op| {
                op.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
            })?
        {
            pending.push((
                array.operands().next().ok_or(IrError::InvalidOperand)?,
                false,
            ));
            continue;
        }
        let Some(structure) = module
            .match_id_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::StructType)?
        else {
            return Ok(false);
        };
        let field_start = pending.len();
        for field in struct_field_types(module, structure)? {
            pending.push((field?, false));
        }
        pending[field_start..].reverse();
    }
    Ok(true)
}

pub(crate) fn struct_field_types(
    module: &IrModule,
    structure: InstId,
) -> Result<impl Iterator<Item = Result<Option<InstId>, IrError>> + '_, IrError> {
    Ok(struct_fields(module, structure)?.map(|result| result.map(|(_, ty)| ty)))
}

/// IRFilteredInstList tests through attributed types, then accesses the original child.
pub(crate) fn struct_field_ids(
    module: &IrModule,
    structure: InstId,
) -> Result<impl Iterator<Item = Result<InstId, IrError>> + '_, IrError> {
    Ok(module.children(structure)?.filter_map(|child| {
        module
            .match_through_attributed_type(Some(child), |op| op.main_op() == IrOp::StructField)
            .map(|field| field.map(|_| child))
            .transpose()
    }))
}

pub(crate) fn struct_fields(
    module: &IrModule,
    structure: InstId,
) -> Result<impl Iterator<Item = Result<(InstId, Option<InstId>), IrError>> + '_, IrError> {
    Ok(struct_field_ids(module, structure)?.map(|child| {
        let child = child?;
        let ty = module
            .require(child)?
            .operands()
            .nth(1)
            .ok_or(IrError::InvalidOperand)?;
        Ok((child, ty))
    }))
}

pub fn does_inst_only_depend_on_operand_types(
    module: &IrModule,
    inst: InstId,
) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(inst)?.op(),
        IrOp::IsBool
            | IrOp::IsInt
            | IrOp::IsUnsignedInt
            | IrOp::IsSignedInt
            | IrOp::IsHalf
            | IrOp::IsFloat
            | IrOp::IsCoopFloat
            | IrOp::IsVector
            | IrOp::IsBindlessTextureNVEncodable
            | IrOp::GetNaturalStride
            | IrOp::GetNaturalAlignment
            | IrOp::TypeEquals
    ))
}

pub fn is_single_resource_value_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<bool, IrError> {
    let ty = module.unwrap_attributed_type(ty)?;
    Ok(module
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
                || op.is_in(
                    IrOp::FirstHLSLStructuredBufferTypeBase,
                    IrOp::LastHLSLStructuredBufferTypeBase,
                )
                || op.is_in(
                    IrOp::FirstByteAddressBufferTypeBase,
                    IrOp::LastByteAddressBufferTypeBase,
                )
        })?
        .is_some())
}

pub fn is_resource_value_or_array_type_supported_for_per_invocation_replacement(
    module: &IrModule,
    mut ty: Option<InstId>,
) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    loop {
        let Some(id) = module.unwrap_attributed_type(ty)? else {
            return Ok(false);
        };
        let inst = module.require(id)?;
        match inst.op().main_op() {
            IrOp::UnsizedArrayType => return Ok(false),
            IrOp::ArrayType => {
                if !visited.insert(id) {
                    return Err(IrError::CyclicDependency);
                }
                ty = inst.operands().next().ok_or(IrError::InvalidOperand)?;
            }
            _ => {
                if !is_single_resource_value_type(module, Some(id))? {
                    return Ok(false);
                }
                if inst
                    .op()
                    .is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                {
                    let combined =
                        inst.required_operand(TEXTURE_IS_COMBINED_PARAMETER_INDEX as usize)?;
                    return Ok(module.int_value(combined)? == 0);
                }
                return Ok(!matches!(
                    inst.op(),
                    IrOp::HLSLAppendStructuredBufferType | IrOp::HLSLConsumeStructuredBufferType
                ));
            }
        }
    }
}

pub fn get_global_var_value_type(module: &IrModule, global: InstId) -> Result<InstId, IrError> {
    let ty = module.unwrap_attributed_type(module.data_type(global)?)?;
    let pointer = module
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .ok_or(IrError::InvalidPayload)?;
    module
        .match_id_through_attributed_type(Some(pointer.required_operand(0)?), is_ir_type_op)?
        .ok_or(IrError::InvalidPayload)
}

pub fn is_resource_global_candidate_for_per_invocation_replacement(
    module: &IrModule,
    global: InstId,
) -> Result<bool, IrError> {
    if module.rate(global)?.is_some()
        || module
            .find_decoration_matching(global, |op| {
                op.main_op() == IrOp::FileOrNamespaceScopeMutableVarDecoration
            })?
            .is_none()
    {
        return Ok(false);
    }
    let ty = get_global_var_value_type(module, global)?;
    is_resource_value_or_array_type_supported_for_per_invocation_replacement(module, Some(ty))
}

pub fn is_shader_or_cuda_kernel_entry_point(
    module: &IrModule,
    function: InstId,
) -> Result<bool, IrError> {
    Ok(module
        .find_decoration_matching(function, |op| {
            matches!(
                op.main_op(),
                IrOp::EntryPointDecoration | IrOp::CudaKernelDecoration
            )
        })?
        .is_some())
}

pub fn has_generic_assembly_implementation(
    module: &IrModule,
    function: InstId,
) -> Result<bool, IrError> {
    for block in module.children(function)? {
        if module
            .match_through_attributed_type(module.block_terminator(block)?, |op| {
                op.main_op() == IrOp::GenericAsm
            })?
            .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn match_pointer_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<Option<&crate::ir::IrInst>, IrError> {
    module.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })
}

fn pointer_value_type(module: &IrModule, ty: Option<InstId>) -> Result<Option<InstId>, IrError> {
    match match_pointer_type(module, ty)? {
        Some(pointer) => pointer.operands().next().ok_or(IrError::InvalidOperand),
        None => Ok(None),
    }
}

pub fn is_pointer_of_type(
    module: &IrModule,
    ty: Option<InstId>,
    op: IrOp,
) -> Result<bool, IrError> {
    match pointer_value_type(module, ty)? {
        Some(pointee) => Ok(module.require(pointee)?.op() == op),
        None => Ok(false),
    }
}

pub fn is_pointer_of_equal_type(
    module: &IrModule,
    ty: Option<InstId>,
    element: Option<InstId>,
) -> Result<bool, IrError> {
    match pointer_value_type(module, ty)? {
        Some(pointee) => module.is_type_equal(Some(pointee), element),
        None => Ok(false),
    }
}

pub fn is_address_inst(module: &IrModule, inst: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(inst)?.op(),
        IrOp::FieldAddress
            | IrOp::GetElementPtr
            | IrOp::GetOffsetPtr
            | IrOp::RWStructuredBufferGetElementPtr
            | IrOp::NodeOutputRecordGetElementPtr
    ))
}

pub fn does_user_result_transfer_storage_access_from_use(
    module: &IrModule,
    edge: UseId,
) -> Result<bool, IrError> {
    let user = module.require(edge.user)?;
    if !is_use_base_addr_operand(edge, edge.user) || user.operand_count() == 0 {
        return Ok(false);
    }
    if is_address_inst(module, edge.user)? {
        return Ok(true);
    }
    match user.op() {
        IrOp::GetAddress | IrOp::AssumeAddress => Ok(true),
        IrOp::BitCast
        | IrOp::Reinterpret
        | IrOp::PtrCast
        | IrOp::OutImplicitCast
        | IrOp::InOutImplicitCast => {
            let source = user.required_operand(0)?;
            let source = module.unwrap_attributed_type(module.data_type(source)?)?;
            let result = module.unwrap_attributed_type(module.data_type(edge.user)?)?;
            Ok(match_pointer_type(module, source)?.is_some()
                && match_pointer_type(module, result)?.is_some())
        }
        _ => Ok(false),
    }
}

pub fn find_call_argument_parameter_type(
    module: &IrModule,
    call: InstId,
    edge: UseId,
) -> Result<Option<InstId>, IrError> {
    let call_inst = module.require(call)?;
    let UseSlot::Operand(slot) = edge.slot else {
        return Ok(None);
    };
    if edge.user != call || slot == 0 || slot >= call_inst.operand_count() {
        return Ok(None);
    }
    let callee = call_inst.required_operand(0)?;
    let Some(signature) = module
        .match_id_through_attributed_type(module.data_type(callee)?, |op| {
            op.main_op() == IrOp::FuncType
        })?
    else {
        return Ok(None);
    };
    let ty = module
        .function_type_params(signature)?
        .nth(slot as usize - 1)
        .flatten();
    module.unwrap_attributed_type(ty)
}

pub fn build_interface_requirement_dict(
    module: &IrModule,
    interface: InstId,
) -> Result<IndexMap<Option<InstId>, Option<InstId>>, IrError> {
    let mut entries = IndexMap::new();
    for operand in module.require(interface)?.operands() {
        if let Some(entry) = module.match_through_attributed_type(operand, |op| {
            op.main_op() == IrOp::InterfaceRequirementEntry
        })? {
            let mut operands = entry.operands();
            let key = operands.next().ok_or(IrError::InvalidOperand)?;
            let value = operands.next().ok_or(IrError::InvalidOperand)?;
            entries.insert(key, value);
        }
    }
    Ok(entries)
}

pub fn is_annotation(module: &IrModule, value: Option<InstId>) -> Result<bool, IrError> {
    Ok(module
        .match_through_attributed_type(value, |op| op.main_op() == IrOp::Annotation)?
        .is_some())
}

pub fn is_ptr_to_class_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    is_pointer_of_type(module, ty, IrOp::ClassType)
}

pub fn is_ptr_to_array_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let Some(pointee) = pointer_value_type(module, ty)? else {
        return Ok(false);
    };
    Ok(matches!(
        module.require(pointee)?.op(),
        IrOp::ArrayType | IrOp::UnsizedArrayType
    ))
}

pub fn is_com_interface_type(module: &IrModule, mut ty: Option<InstId>) -> Result<bool, IrError> {
    let mut seen = HashSet::new();
    let is_com = |op: IrOp| op.main_op() == IrOp::ComInterfaceDecoration;
    while let Some(id) = ty {
        if !seen.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        if module.find_decoration_matching(id, is_com)?.is_some()
            || module.require(id)?.op() == IrOp::ComPtrType
        {
            return Ok(true);
        }
        if let Some(witness) = module.match_through_attributed_type(Some(id), |op| {
            op.is_in(
                IrOp::FirstWitnessTableTypeBase,
                IrOp::LastWitnessTableTypeBase,
            )
        })? {
            ty = witness.operands().next().ok_or(IrError::InvalidOperand)?;
            continue;
        }
        if let Some(pointer) = module
            .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::NativePtrType)?
        {
            return Ok(module
                .find_decoration_matching(pointer.required_operand(0)?, is_com)?
                .is_some());
        }
        break;
    }
    Ok(false)
}

pub fn get_type_style(op: IrOp) -> IrOp {
    match op {
        IrOp::VoidType | IrOp::BoolType | IrOp::EnumType => op,
        IrOp::Int8Type
        | IrOp::Int16Type
        | IrOp::IntType
        | IrOp::UInt8Type
        | IrOp::UInt16Type
        | IrOp::UIntType
        | IrOp::Int64Type
        | IrOp::UInt64Type
        | IrOp::IntPtrType
        | IrOp::UIntPtrType => IrOp::IntType,
        IrOp::HalfType
        | IrOp::FloatType
        | IrOp::DoubleType
        | IrOp::FloatE4M3Type
        | IrOp::FloatE5M2Type
        | IrOp::BFloat16Type => IrOp::FloatType,
        _ => IrOp::INVALID,
    }
}

pub fn get_base_type_style(base: BaseType) -> IrOp {
    match base {
        BaseType::Void => IrOp::VoidType,
        BaseType::Bool => IrOp::BoolType,
        BaseType::Char
        | BaseType::Int8
        | BaseType::Int16
        | BaseType::Int
        | BaseType::Int64
        | BaseType::IntPtr
        | BaseType::UInt8
        | BaseType::UInt16
        | BaseType::UInt
        | BaseType::UInt64
        | BaseType::UIntPtr => IrOp::IntType,
        BaseType::Half | BaseType::Float | BaseType::Double => IrOp::FloatType,
        _ => IrOp::INVALID,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u32)]
pub enum ParameterDirection {
    #[default]
    In,
    BorrowIn,
    Out,
    BorrowInOut,
    Ref,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ParameterDirectionInfo {
    pub kind: ParameterDirection,
    pub address_space: u64,
    pub access_qualifier: u64,
}

pub fn split_parameter_direction_and_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<(ParameterDirectionInfo, Option<InstId>), IrError> {
    let mut info = ParameterDirectionInfo::default();
    let Some(wrapper) = module.match_id_through_attributed_type(ty, |op| {
        matches!(
            op.main_op(),
            IrOp::OutParamType | IrOp::BorrowInOutParamType | IrOp::RefParamType
        ) || op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
    })?
    else {
        return Ok((info, ty));
    };
    let inst = module.require(wrapper)?;
    info.kind = match inst.op().main_op() {
        IrOp::OutParamType => ParameterDirection::Out,
        IrOp::BorrowInOutParamType => ParameterDirection::BorrowInOut,
        IrOp::RefParamType => {
            let (access, space, _) = module.pointer_type_qualifiers(wrapper)?;
            info.access_qualifier = access;
            info.address_space = space;
            ParameterDirection::Ref
        }
        _ => {
            info.address_space = module.pointer_type_address_and_layout(inst)?.0;
            ParameterDirection::BorrowIn
        }
    };
    Ok((info, inst.operands().next().ok_or(IrError::InvalidOperand)?))
}

pub fn from_direction_and_type(
    builder: &mut IrBuilder<'_>,
    info: ParameterDirectionInfo,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let (op, access) = match info.kind {
        ParameterDirection::In => return Ok(ty),
        ParameterDirection::Out => return builder.get_type(IrOp::OutParamType, &[ty]).map(Some),
        ParameterDirection::BorrowInOut => {
            return builder
                .get_type(IrOp::BorrowInOutParamType, &[ty])
                .map(Some);
        }
        ParameterDirection::BorrowIn => (IrOp::BorrowInParamType, AccessQualifier::Read as u64),
        ParameterDirection::Ref => (IrOp::RefParamType, info.access_qualifier),
    };
    let ty = ty.ok_or(IrError::InvalidOperand)?;
    builder.transact(|builder| {
        let layout = builder.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        builder
            .get_pointer_type_raw(op, ty, access, info.address_space, Some(layout))
            .map(Some)
    })
}

pub fn specialize_with_generic(
    builder: &mut IrBuilder<'_>,
    value: InstId,
    user_generic: InstId,
) -> Result<InstId, IrError> {
    let entry = builder
        .module()
        .children(user_generic)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    let args: Vec<_> = builder.module().block_params(entry)?.map(Some).collect();
    builder.transact(|builder| {
        let kind = builder.get_type(IrOp::TypeKind, &[])?;
        let mut specialized_type = kind;
        if let Some(data_type) = builder.module().data_type(value)? {
            match builder.module().require(data_type)?.op() {
                IrOp::TypeKind | IrOp::GenericKind => specialized_type = data_type,
                IrOp::Generic => {
                    specialized_type = builder.emit_specialize(Some(kind), data_type, &args)?
                }
                _ => {}
            }
        }
        builder.emit_specialize(Some(specialized_type), value, &args)
    })
}

pub fn maybe_specialize_with_generic(
    builder: &mut IrBuilder<'_>,
    value: InstId,
    user_generic: Option<InstId>,
) -> Result<InstId, IrError> {
    let module = builder.module();
    let generic_op = |op: IrOp| op.main_op() == IrOp::Generic;
    if let Some(user_generic) = module.match_id_through_attributed_type(user_generic, generic_op)?
        && let Some(value) = module.match_id_through_attributed_type(Some(value), generic_op)?
    {
        return specialize_with_generic(builder, value, user_generic);
    }
    Ok(value)
}

pub fn is_scalar_or_vector_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(module.require(ty)?.op() == IrOp::VectorType
        || module
            .match_through_attributed_type(Some(ty), |op| {
                op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
            })?
            .is_some())
}

pub fn is_simple_data_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let mut active = HashSet::new();
    let mut finished = HashSet::new();
    let mut pending = vec![(ty, false)];
    while let Some((ty, exit)) = pending.pop() {
        if exit {
            active.remove(&ty);
            finished.insert(ty);
            continue;
        }
        let ty = module
            .unwrap_attributed_type(Some(ty))?
            .ok_or(IrError::InvalidPayload)?;
        if finished.contains(&ty) {
            continue;
        }
        if !active.insert(ty) {
            return Err(IrError::CyclicDependency);
        }
        pending.push((ty, true));
        let inst = module.require(ty)?;
        if inst.op().is_in(IrOp::FirstBasicType, IrOp::LastBasicType) {
            continue;
        }
        match inst.op() {
            IrOp::StructType => {
                let field_start = pending.len();
                for field in struct_field_types(module, ty)? {
                    pending.push((field?.ok_or(IrError::InvalidPayload)?, false));
                }
                pending[field_start..].reverse();
            }
            IrOp::Param
            | IrOp::VectorType
            | IrOp::MatrixType
            | IrOp::InterfaceType
            | IrOp::AnyValueType
            | IrOp::PtrType => {}
            IrOp::ArrayType | IrOp::UnsizedArrayType | IrOp::EnumType => {
                pending.push((inst.required_operand(0)?, false))
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
}

pub fn is_simple_hlsl_data_type(_inst: InstId) -> bool {
    true
}

pub fn is_wrapper_type(module: &IrModule, inst: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(inst)?.op(),
        IrOp::ArrayType
            | IrOp::TextureType
            | IrOp::VectorType
            | IrOp::MatrixType
            | IrOp::PtrType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::ByValueBorrowInParamType
            | IrOp::HLSLStructuredBufferType
            | IrOp::HLSLRWStructuredBufferType
            | IrOp::HLSLUnsizedStructuredBufferType
            | IrOp::HLSLUnsizedRWStructuredBufferType
            | IrOp::HLSLRasterizerOrderedStructuredBufferType
            | IrOp::HLSLAppendStructuredBufferType
            | IrOp::HLSLConsumeStructuredBufferType
            | IrOp::TupleType
            | IrOp::OptionalType
            | IrOp::ConditionalType
            | IrOp::TypePack
    ))
}

pub fn find_first_use_loc(module: &IrModule, inst: InstId) -> Result<SourceLoc, IrError> {
    for edge in module.uses(inst)? {
        let loc = module.require(edge.user)?.source_loc;
        if loc.is_valid() {
            return Ok(loc);
        }
    }
    Ok(module.require(inst)?.source_loc)
}

pub fn get_diagnostic_source_loc(module: &IrModule, inst: InstId) -> Result<SourceLoc, IrError> {
    let loc = module.require(inst)?.source_loc;
    if loc.is_valid() {
        Ok(loc)
    } else {
        find_first_use_loc(module, inst)
    }
}

pub fn is_value_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let ty = module.unwrap_attributed_type(ty)?;
    let Some(ty) = module.get_resolved_inst_for_decorations(ty, false)? else {
        return Ok(false);
    };

    let raw = module.require(ty)?.op();
    if matches!(
        raw,
        IrOp::StructType
            | IrOp::InterfaceType
            | IrOp::VectorType
            | IrOp::MatrixType
            | IrOp::TupleType
            | IrOp::ResultType
            | IrOp::OptionalType
            | IrOp::ConditionalType
            | IrOp::DifferentialPairType
            | IrOp::DynamicType
            | IrOp::AnyValueType
            | IrOp::ArrayType
            | IrOp::FuncType
            | IrOp::RaytracingAccelerationStructureType
            | IrOp::GLSLAtomicUintType
            | IrOp::EnumType
            | IrOp::DispatchNodeInputRecordType
            | IrOp::ThreadNodeInputRecordType
            | IrOp::GroupNodeInputRecordsType
            | IrOp::EmptyNodeInputType
    ) {
        return Ok(true);
    }

    if let Some(resource) = module.match_through_attributed_type(Some(ty), |op| {
        op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
    })? {
        let access = resource
            .operands()
            .nth(TEXTURE_ACCESS_PARAMETER_INDEX as usize)
            .ok_or(IrError::InvalidOperand)?;
        let access =
            module.match_id_through_attributed_type(access, |op| op.main_op() == IrOp::IntLit)?;
        return access.map_or(Ok(false), |id| {
            Ok(module.int_value(id)? == i64::from(RESOURCE_ACCESS_READ_ONLY))
        });
    }
    Ok(module
        .match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
                || matches!(
                    op,
                    IrOp::HLSLByteAddressBufferType
                        | IrOp::HLSLUnsizedByteAddressBufferType
                        | IrOp::HLSLStructuredBufferType
                        | IrOp::HLSLUnsizedStructuredBufferType
                )
        })?
        .is_some())
}

pub fn try_find_base_ptr(
    module: &IrModule,
    inst: InstId,
    parent_func: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let root = get_root_addr(module, inst)?;
    match module.require(root)?.op() {
        IrOp::Var | IrOp::Param => Ok((module.parent_func(root)? == parent_func).then_some(root)),
        _ => Ok(None),
    }
}

pub fn is_read_none_callee(module: &IrModule, callee: Option<InstId>) -> Result<bool, IrError> {
    callee_has_effect_contract(module, callee, false)
}

pub fn is_no_side_effect_callee(
    module: &IrModule,
    callee: Option<InstId>,
) -> Result<bool, IrError> {
    callee_has_effect_contract(module, callee, true)
}

fn callee_has_effect_contract(
    module: &IrModule,
    mut callee: Option<InstId>,
    accept_no_side_effect: bool,
) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    while let Some(id) = callee {
        if !visited.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        if let Some(func) =
            module.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Func)?
            && (module
                .find_decoration(func, IrOp::ReadNoneDecoration)?
                .is_some()
                || (accept_no_side_effect
                    && module
                        .find_decoration(func, IrOp::NoSideEffectDecoration)?
                        .is_some()))
        {
            return Ok(true);
        }
        let raw = module.require(id)?;
        if module
            .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Specialize)?
            .is_some()
        {
            let base = raw.operands().next().ok_or(IrError::InvalidOperand)?;
            if let Some(spec) = module
                .match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Specialize)?
            {
                callee = Some(spec);
                continue;
            }
            if let Some(generic) =
                module.match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Generic)?
            {
                callee = module.innermost_generic_return_value(Some(generic))?;
                continue;
            }
        }

        let operand = match raw.op() {
            IrOp::BackwardDifferentiatePrimal
            | IrOp::BackwardPrimalFromLegacyBwdDiffFunc
            | IrOp::ForwardDifferentiate
            | IrOp::TrivialForwardDifferentiate
            | IrOp::TrivialBackwardDifferentiatePrimal
            | IrOp::FunctionCopy => 0,
            IrOp::BackwardPropagateFromLegacyBwdDiffFunc => 1,
            IrOp::BackwardRemat
            | IrOp::BackwardRematFromLegacyBwdDiffFunc
            | IrOp::TrivialBackwardDifferentiatePropagate
            | IrOp::TrivialBackwardRemat => return Ok(true),
            _ => return Ok(false),
        };
        if !raw
            .op()
            .is_in(IrOp::FirstTranslateBase, IrOp::LastTranslateBase)
        {
            return Ok(false);
        }
        callee = raw.operands().nth(operand).ok_or(IrError::InvalidOperand)?;
    }
    Ok(false)
}

pub fn is_read_none_callee_and_all_derivatives(
    module: &mut IrModule,
    callee: Option<InstId>,
) -> Result<bool, IrError> {
    if !is_read_none_callee(module, callee)? {
        return Ok(false);
    }
    let annotated = module.get_resolved_inst_for_decorations(callee, false)?;
    if annotated.is_none() {
        return Ok(true);
    }
    for kind in [
        AnnotationKind::ForwardDerivative,
        AnnotationKind::BackwardDerivativePropagate,
    ] {
        let derivative = IrBuilder::new(module).try_lookup_annotation(annotated, kind)?;
        if derivative.is_some() && !is_read_none_callee(module, derivative)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn for_each_associated_callee(
    module: &IrModule,
    callee: InstId,
    mut visit: impl FnMut(Option<InstId>) -> Result<(), IrError>,
) -> Result<(), IrError> {
    for edge in module.uses(callee)? {
        let annotation = module.match_through_attributed_type(Some(edge.user), |op| {
            op.main_op() == IrOp::Annotation
        })?;
        if let Some(annotation) = annotation
            && annotation.operands().next().flatten() == Some(callee)
        {
            visit(
                annotation
                    .operands()
                    .nth(2)
                    .ok_or(IrError::InvalidOperand)?,
            )?;
        }
    }
    Ok(())
}

pub fn does_callee_have_side_effect(
    module: &IrModule,
    callee: Option<InstId>,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    if let Some(value) = cache.as_ref().and_then(|cache| cache.get(&callee)) {
        return Ok(*value);
    }
    let mut side_effect = !is_no_side_effect_callee(module, callee)?;
    if let Some(callee) = callee
        && !side_effect
    {
        for_each_associated_callee(module, callee, |associated| {
            side_effect |= !is_no_side_effect_callee(module, associated)?;
            Ok(())
        })?;
    }
    if let Some(cache) = cache {
        cache.insert(callee, side_effect);
    }
    Ok(side_effect)
}

pub fn are_call_arguments_side_effect_free(
    module: &mut IrModule,
    call: InstId,
    options: SideEffectAnalysisOptions,
) -> Result<bool, IrError> {
    let inst = module.require(call)?;
    let callee = inst.required_operand(0)?;
    let args = inst.operands().skip(1).collect::<Vec<_>>();
    let mut params = Vec::new();
    if let Some(resolved) = module.get_resolved_inst_for_decorations(Some(callee), false)?
        && let Some(entry) = module.children(resolved)?.next()
    {
        params.extend(module.children(entry)?.take_while(|&id| {
            module
                .inst(id)
                .is_some_and(|param| param.op().main_op() == IrOp::Param)
        }));
    }
    let mut known_parent = None;
    for (index, arg) in args.into_iter().enumerate() {
        let arg = arg.ok_or(IrError::InvalidOperand)?;
        if is_value_type(module, module.data_type(arg)?)? {
            continue;
        }
        let parent = match known_parent {
            Some(parent) => parent,
            None => {
                let Some(parent) = module.parent_func(call)? else {
                    return Ok(false);
                };
                if module.owning_module_inst(parent)?.is_none() {
                    return Ok(false);
                }
                known_parent = Some(parent);
                parent
            }
        };
        if module.require(arg)?.op() == IrOp::Var && module.parent_func(arg)? == Some(parent) {
            let dom = if options == SideEffectAnalysisOptions::UseDominanceTree {
                module.find_or_create_dominator_tree(parent)?
            } else {
                None
            };
            if !local_call_argument_is_side_effect_free(
                module,
                call,
                callee,
                index,
                arg,
                dom.as_deref(),
            )? {
                return Ok(false);
            }
        } else {
            let Some(&param) = params.get(index) else {
                return Ok(false);
            };
            let out = module
                .match_through_attributed_type(module.data_type(param)?, |op| {
                    op.main_op() == IrOp::OutParamType
                })?
                .is_some();
            if out
                || module
                    .find_decoration(param, IrOp::IgnoreSideEffectsDecoration)?
                    .is_none()
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn local_call_argument_is_side_effect_free(
    module: &IrModule,
    call: InstId,
    callee: InstId,
    parameter_index: usize,
    variable: InstId,
    dom: Option<&DominatorTree>,
) -> Result<bool, IrError> {
    for edge in module.uses(variable)? {
        let user = module.require(edge.user)?;
        if module
            .match_through_attributed_type(Some(edge.user), |op| {
                op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
            })?
            .is_some()
            || matches!(user.op(), IrOp::Store | IrOp::SwizzledStore)
        {
            continue;
        }
        if edge.user != call {
            return Ok(false);
        }

        let Some(func_type) = module
            .match_id_through_attributed_type(module.data_type(callee)?, |op| {
                op.main_op() == IrOp::FuncType
            })?
        else {
            return Ok(false);
        };
        let param_type = module
            .function_type_params(func_type)?
            .nth(parameter_index)
            .flatten();
        if module
            .match_through_attributed_type(param_type, |op| op.main_op() == IrOp::OutParamType)?
            .is_some()
        {
            continue;
        }

        // An inout temporary can be observed on a subsequent iteration that does not
        // reinitialize it. Check the loop headers between the call and its local variable.
        let Some(dom) = dom else {
            return Ok(false);
        };
        let as_block = |op: IrOp| op.main_op() == IrOp::Block;
        let call_block = module.match_id_through_attributed_type(user.parent(), as_block)?;
        let var_block = module
            .match_id_through_attributed_type(module.require(variable)?.parent(), as_block)?;
        let (Some(call_block), Some(var_block)) = (call_block, var_block) else {
            return Ok(false);
        };
        let mut idom = call_block;
        while idom != var_block {
            let Some(next) = dom.immediate_dominator(idom) else {
                return Ok(false);
            };
            idom = next;
            if let Some(header) = module
                .match_through_attributed_type(module.block_terminator(idom)?, |op| {
                    op.main_op() == IrOp::Loop
                })?
                && !dom.dominates(header.required_operand(1)?, call_block)
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub fn is_pure_functional_call(
    module: &mut IrModule,
    call: InstId,
    options: SideEffectAnalysisOptions,
) -> Result<bool, IrError> {
    let callee = module.require(call)?.required_operand(0)?;
    let Some(resolved) = module.get_resolved_inst_for_decorations(Some(callee), false)? else {
        return Ok(false);
    };
    if module
        .find_decoration(resolved, IrOp::ReadNoneDecoration)?
        .is_some()
    {
        return are_call_arguments_side_effect_free(module, call, options);
    }
    Ok(false)
}

pub fn is_side_effect_free_functional_call(
    module: &mut IrModule,
    call: InstId,
    options: SideEffectAnalysisOptions,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let callee = module
        .require(call)?
        .operands()
        .next()
        .ok_or(IrError::InvalidOperand)?;
    if !does_callee_have_side_effect(module, callee, cache)? {
        return are_call_arguments_side_effect_free(module, call, options);
    }
    Ok(false)
}

pub fn get_type_name_hint(
    module: &IrModule,
    id: Option<InstId>,
    output: &mut Vec<u8>,
) -> Result<(), IrError> {
    TypeNameHint {
        module,
        output,
        active: HashSet::new(),
    }
    .append(id)
}

struct TypeNameHint<'a, 'out> {
    module: &'a IrModule,
    output: &'out mut Vec<u8>,
    active: HashSet<InstId>,
}

impl TypeNameHint<'_, '_> {
    fn append(&mut self, id: Option<InstId>) -> Result<(), IrError> {
        let Some(id) = id else {
            return Ok(());
        };
        if !self.active.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        let result = self.append_inst(id);
        self.active.remove(&id);
        result
    }

    fn append_template(
        &mut self,
        name: &[u8],
        operands: impl IntoIterator<Item = Option<InstId>>,
    ) -> Result<(), IrError> {
        self.output.extend_from_slice(name);
        self.output.push(b'<');
        for (index, operand) in operands.into_iter().enumerate() {
            if index != 0 {
                self.output.push(b',');
            }
            self.append(operand)?;
        }
        self.output.push(b'>');
        Ok(())
    }

    fn append_inst(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let inst = module.require(id)?;
        if let Some(simple) = simple_type_name(inst.op()) {
            self.output.extend_from_slice(simple);
            return Ok(());
        }
        if let Some((name, count)) = template_type_name(inst.op()) {
            if inst.operand_count() < count {
                return Err(IrError::InvalidOperand);
            }
            let take = if inst.op() == IrOp::TensorAddressingTensorViewType {
                inst.operand_count()
            } else {
                count
            };
            return self.append_template(name, inst.operands().take(take as usize));
        }

        match inst.op() {
            IrOp::SubpassInputType => {
                self.output.extend_from_slice(b"SubpassInput");
                let multisample = inst.operands().nth(1).ok_or(IrError::InvalidOperand)?;
                match matched_int_value(module, multisample)? {
                    Some(value) if value != 0 => self.output.extend_from_slice(b"MS"),
                    Some(_) => {}
                    None => self.append_template(b"", [multisample])?,
                }
            }
            IrOp::TextureType | IrOp::GLSLImageType => self.append_texture(id)?,
            IrOp::Specialize => {
                self.append(inst.operands().next().ok_or(IrError::InvalidOperand)?)?;
                let mut params = Vec::new();
                for arg in inst.operands().skip(1) {
                    let id = arg.ok_or(IrError::InvalidOperand)?;
                    let Some(ty) = module.data_type(id)? else {
                        continue;
                    };
                    if module.require(ty)?.op() != IrOp::WitnessTableType {
                        params.push(arg);
                    }
                }
                self.append_template(b"", params)?;
            }
            IrOp::AttributedType => {
                self.append(inst.operands().next().ok_or(IrError::InvalidOperand)?)?
            }
            IrOp::RateQualifiedType => {
                self.append(inst.operands().nth(1).ok_or(IrError::InvalidOperand)?)?
            }
            IrOp::IntLit => {
                write!(self.output, "{}", module.int_value(id)?).expect("writing to a byte buffer")
            }
            IrOp::BoolLit => {
                let InstPayload::Integer(value) = inst.payload() else {
                    return Err(IrError::InvalidPayload);
                };
                self.output
                    .extend_from_slice(if *value != 0 { b"true" } else { b"false" });
            }
            IrOp::FloatLit => {
                let InstPayload::Float(value) = inst.payload() else {
                    return Err(IrError::InvalidPayload);
                };
                append_general_float(self.output, f64::from_bits(*value));
            }
            IrOp::StringLit => {
                self.output.push(b'"');
                self.output.extend_from_slice(module.string_value(id)?);
                self.output.push(b'"');
            }
            IrOp::VoidLit => self.output.extend_from_slice(b"void"),
            IrOp::PtrLit => {
                let InstPayload::Pointer(value) = inst.payload() else {
                    return Err(IrError::InvalidPayload);
                };
                write!(self.output, "ptr_{}", *value as u64).expect("writing to a byte buffer");
            }
            _ => {
                if let Some(name) = module.name_hint(id)? {
                    self.output.extend_from_slice(name);
                }
            }
        }
        Ok(())
    }

    fn append_texture(&mut self, id: InstId) -> Result<(), IrError> {
        let module = self.module;
        let texture = module.require(id)?;
        let mut generic = Vec::new();
        let mut flags = [None; 5];
        for (position, operand_index) in [
            TEXTURE_ACCESS_PARAMETER_INDEX,
            TEXTURE_IS_COMBINED_PARAMETER_INDEX,
            TEXTURE_IS_MULTISAMPLE_PARAMETER_INDEX,
            TEXTURE_IS_ARRAY_PARAMETER_INDEX,
            TEXTURE_IS_SHADOW_PARAMETER_INDEX,
        ]
        .into_iter()
        .enumerate()
        {
            let operand = texture
                .operands()
                .nth(operand_index as usize)
                .ok_or(IrError::InvalidOperand)?;
            flags[position] = matched_int_value(module, operand)?;
            if flags[position].is_none() {
                generic.push(operand);
            }
        }

        match flags[0] {
            Some(value) if value == i64::from(RESOURCE_ACCESS_RASTERIZER_ORDERED) => {
                self.output.extend_from_slice(b"RasterizerOrdered")
            }
            Some(value) if value == i64::from(RESOURCE_ACCESS_WRITE_ONLY) => {
                self.output.extend_from_slice(b"RW")
            }
            Some(value) if value == i64::from(RESOURCE_ACCESS_FEEDBACK) => {
                self.output.extend_from_slice(b"Feedback")
            }
            _ => {}
        }
        if let Some(combined) = flags[1] {
            let shape = module
                .require(texture.required_operand(TEXTURE_SHAPE_PARAMETER_INDEX as usize)?)?
                .op();
            let stem: &[u8] = match (combined != 0, shape) {
                (true, IrOp::TextureShape1DType) => b"Sampler1D",
                (true, IrOp::TextureShape2DType) => b"Sampler2D",
                (true, IrOp::TextureShape3DType) => b"Sampler3D",
                (true, IrOp::TextureShapeCubeType) => b"SamplerCube",
                (true, IrOp::TextureShapeBufferType) => b"SamplerBuffer",
                (false, IrOp::TextureShape1DType) => b"Texture1D",
                (false, IrOp::TextureShape2DType) => b"Texture2D",
                (false, IrOp::TextureShape3DType) => b"Texture3D",
                (false, IrOp::TextureShapeCubeType) => b"TextureCube",
                (false, IrOp::TextureShapeBufferType) => b"Buffer",
                _ => b"",
            };
            self.output.extend_from_slice(stem);
        }
        for (value, suffix) in flags[2..]
            .iter()
            .zip([b"MS".as_slice(), b"Array", b"Shadow"])
        {
            if value.is_some_and(|value| value != 0) {
                self.output.extend_from_slice(suffix);
            }
        }
        if !generic.is_empty() {
            self.append_template(b"", generic)?;
        }
        Ok(())
    }
}

fn matched_int_value(module: &IrModule, value: Option<InstId>) -> Result<Option<i64>, IrError> {
    module
        .match_id_through_attributed_type(value, |op| op.main_op() == IrOp::IntLit)?
        .map(|id| module.int_value(id))
        .transpose()
}

fn simple_type_name(op: IrOp) -> Option<&'static [u8]> {
    Some(match op {
        IrOp::BoolType => b"bool",
        IrOp::FloatType => b"float",
        IrOp::HalfType => b"half",
        IrOp::DoubleType => b"double",
        IrOp::IntType => b"int",
        IrOp::Int8Type => b"int8_t",
        IrOp::Int16Type => b"int16_t",
        IrOp::Int64Type => b"int64_t",
        IrOp::IntPtrType => b"intptr_t",
        IrOp::UIntType => b"uint",
        IrOp::UInt8Type => b"uint8_t",
        IrOp::UInt16Type => b"uint16_t",
        IrOp::UInt64Type => b"uint64_t",
        IrOp::UIntPtrType => b"uintptr_t",
        IrOp::CharType => b"char",
        IrOp::StringType => b"string",
        IrOp::HLSLByteAddressBufferType => b"ByteAddressBuffer",
        IrOp::HLSLRWByteAddressBufferType => b"RWByteAddressBuffer",
        IrOp::HLSLRasterizerOrderedByteAddressBufferType => b"RasterizerOrderedByteAddressBuffer",
        IrOp::GLSLAtomicUintType => b"AtomicCounter",
        IrOp::RaytracingAccelerationStructureType => b"RaytracingAccelerationStructure",
        IrOp::HitObjectType => b"HitObject",
        IrOp::SamplerStateType => b"SamplerState",
        IrOp::SamplerComparisonStateType => b"SamplerComparisonState",
        IrOp::TextureFootprintType => b"TextureFootprint",
        IrOp::FloatE4M3Type => b"FloatE4M3",
        IrOp::FloatE5M2Type => b"FloatE5M2",
        IrOp::BFloat16Type => b"BFloat16",
        _ => return None,
    })
}

fn template_type_name(op: IrOp) -> Option<(&'static [u8], u32)> {
    Some(match op {
        IrOp::ArrayType => (b"array", 2),
        IrOp::UnsizedArrayType => (b"runtime_array", 1),
        IrOp::OptionalType => (b"Optional", 1),
        IrOp::ParameterBlockType => (b"ParameterBlock", 1),
        IrOp::ConstantBufferType => (b"cbuffer", 1),
        IrOp::TextureBufferType => (b"tbuffer", 1),
        IrOp::GLSLShaderStorageBufferType => (b"StorageBuffer", 1),
        IrOp::HLSLStructuredBufferType => (b"StructuredBuffer", 1),
        IrOp::HLSLRWStructuredBufferType => (b"RWStructuredBuffer", 1),
        IrOp::HLSLAppendStructuredBufferType => (b"AppendStructuredBuffer", 1),
        IrOp::HLSLConsumeStructuredBufferType => (b"ConsumeStructuredBuffer", 1),
        IrOp::HLSLRasterizerOrderedStructuredBufferType => {
            (b"RasterizerOrderedStructuredBuffer", 1)
        }
        IrOp::DescriptorHandleType => (b"DescriptorHandle", 1),
        IrOp::RayQueryType => (b"RayQuery", 1),
        IrOp::CoopVectorType => (b"CoopVec", 2),
        IrOp::CoopMatrixType => (b"CoopMat", 5),
        IrOp::TensorAddressingTensorLayoutType => (b"TensorLayout", 2),
        IrOp::TensorAddressingTensorViewType => (b"TensorView", 2),
        IrOp::VectorType => (b"vector", 2),
        IrOp::MatrixType => (b"matrix", 3),
        _ => return None,
    })
}

fn address_base(module: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    let inst = module.require(id)?;
    if matches!(
        inst.op(),
        IrOp::GetElementPtr | IrOp::FieldAddress | IrOp::NodeOutputRecordGetElementPtr
    ) {
        Ok(Some(inst.required_operand(0)?))
    } else {
        Ok(None)
    }
}

fn walk_access_chain(
    module: &IrModule,
    mut address: InstId,
    mut visit: impl FnMut(InstId) -> Result<(), IrError>,
) -> Result<(InstId, usize), IrError> {
    let mut slow = address;
    let mut depth = 0;
    while let Some(base) = address_base(module, address)? {
        visit(address)?;
        address = base;
        depth += 1;
        if depth % 2 == 0 {
            slow = address_base(module, slow)?.ok_or(IrError::InvalidOperand)?;
            if address == slow {
                return Err(IrError::CyclicDependency);
            }
        }
    }
    Ok((address, depth))
}

pub fn get_root_addr(module: &IrModule, addr: InstId) -> Result<InstId, IrError> {
    Ok(walk_access_chain(module, addr, |_| Ok(()))?.0)
}

pub fn get_root_addr_with_access_chain(
    module: &IrModule,
    address: InstId,
    keys: &mut Vec<Option<InstId>>,
    mut types: Option<&mut Vec<Option<InstId>>>,
) -> Result<InstId, IrError> {
    let key_count = keys.len();
    let type_count = types.as_ref().map_or(0, |values| values.len());
    let root = walk_access_chain(module, address, |id| {
        let inst = module.require(id)?;
        keys.push(inst.operands().nth(1).ok_or(IrError::InvalidOperand)?);
        if let Some(types) = &mut types {
            types.push(inst.full_type());
        }
        Ok(())
    });
    match root {
        Ok((root, _)) => {
            keys.reverse();
            if let Some(types) = types {
                types.reverse();
            }
            Ok(root)
        }
        Err(error) => {
            keys.truncate(key_count);
            if let Some(types) = types {
                types.truncate(type_count);
            }
            Err(error)
        }
    }
}

pub fn get_atomic_image_subscript(
    module: &IrModule,
    atomic: InstId,
) -> Result<Option<InstId>, IrError> {
    let root = get_root_addr(module, module.require(atomic)?.required_operand(0)?)?;
    module.match_id_through_attributed_type(Some(root), |op| op.main_op() == IrOp::ImageSubscript)
}

pub fn get_image_subscript_resource_type(
    module: &IrModule,
    subscript: InstId,
) -> Result<Option<InstId>, IrError> {
    let image = module.require(subscript)?.required_operand(0)?;
    let mut ty = module.data_type(image)?;
    if let Some(pointer) = module.match_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? {
        ty = pointer.operands().next().ok_or(IrError::InvalidOperand)?;
    }
    module.match_id_through_attributed_type(ty, |op| {
        op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
    })
}

pub fn get_root_buffer_or_addr(module: &IrModule, address: InstId) -> Result<InstId, IrError> {
    get_buffer_root(module, get_root_addr(module, address)?)
}

fn get_buffer_root(module: &IrModule, root: InstId) -> Result<InstId, IrError> {
    if module
        .match_through_attributed_type(Some(root), |op| {
            op.main_op() == IrOp::RWStructuredBufferGetElementPtr
        })?
        .is_some()
    {
        // Slang finds the structure through a typed cast and reads the handle from the raw root.
        let handle = module
            .require(root)?
            .operands()
            .next()
            .ok_or(IrError::InvalidOperand)?;
        if let Some(load) =
            module.match_through_attributed_type(handle, |op| op.main_op() == IrOp::Load)?
        {
            let new_root = get_root_addr(module, load.required_operand(0)?)?;
            if module.require(new_root)?.op() == IrOp::GlobalParam {
                return Ok(new_root);
            }
        }
    }
    Ok(root)
}

pub fn is_user_pointer_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let Some(pointer) =
        module.match_through_attributed_type(ty, |op| op.main_op() == IrOp::PtrType)?
    else {
        return Ok(false);
    };
    Ok(module.pointer_type_address_and_layout(pointer)?.0 == AddressSpace::UserPointer as u64)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AddressAliasingClass {
    Unknown,
    UserPointer,
    Var,
    ConstantBuffer,
    BoundBuffer,
    BoundTexture,
    DescriptorHandle,
}

fn get_aliasing_class(module: &IrModule, addr: InstId) -> Result<AddressAliasingClass, IrError> {
    use AddressAliasingClass::*;

    if let Some(global) = module
        .match_id_through_attributed_type(Some(addr), |op| op.main_op() == IrOp::GlobalParam)?
    {
        let Some(ty) = module.unwrap_array(module.data_type(global)?)? else {
            return Ok(Unknown);
        };
        return Ok(match module.require(ty)?.op() {
            IrOp::TextureType => BoundTexture,
            IrOp::HLSLStructuredBufferType
            | IrOp::HLSLUnsizedStructuredBufferType
            | IrOp::HLSLRWStructuredBufferType
            | IrOp::HLSLUnsizedRWStructuredBufferType
            | IrOp::HLSLAppendStructuredBufferType
            | IrOp::HLSLConsumeStructuredBufferType
            | IrOp::HLSLRasterizerOrderedStructuredBufferType
            | IrOp::HLSLByteAddressBufferType
            | IrOp::HLSLUnsizedByteAddressBufferType
            | IrOp::HLSLRWByteAddressBufferType
            | IrOp::HLSLUnsizedRWByteAddressBufferType
            | IrOp::HLSLRasterizerOrderedByteAddressBufferType
            | IrOp::GLSLShaderStorageBufferType => BoundBuffer,
            IrOp::ConstantBufferType | IrOp::ParameterBlockType => ConstantBuffer,
            IrOp::PtrType if is_user_pointer_type(module, Some(ty))? => UserPointer,
            IrOp::DynamicResourceType => DescriptorHandle,
            _ => Unknown,
        });
    }
    if module
        .match_through_attributed_type(Some(addr), |op| {
            matches!(op.main_op(), IrOp::Var | IrOp::GlobalVar)
        })?
        .is_some()
    {
        return Ok(Var);
    }
    if module
        .match_through_attributed_type(Some(addr), |op| {
            matches!(
                op.main_op(),
                IrOp::RWStructuredBufferGetElementPtr | IrOp::CastDescriptorHandleToResource
            )
        })?
        .is_some()
    {
        return Ok(DescriptorHandle);
    }
    Ok(if is_user_pointer_type(module, module.data_type(addr)?)? {
        UserPointer
    } else {
        Unknown
    })
}

fn can_addr_classes_alias(a: AddressAliasingClass, b: AddressAliasingClass) -> bool {
    use AddressAliasingClass::*;

    if a == Unknown || b == Unknown {
        return true;
    }
    match a {
        Unknown => true,
        UserPointer | Var => matches!(b, UserPointer | Var),
        BoundBuffer | BoundTexture => b == a || b == DescriptorHandle,
        DescriptorHandle => matches!(b, BoundBuffer | BoundTexture | DescriptorHandle),
        ConstantBuffer => false,
    }
}

pub fn can_addresses_potentially_alias(
    module: &IrModule,
    target: Option<i32>,
    function: InstId,
    first: InstId,
    second: InstId,
) -> Result<bool, IrError> {
    use AddressAliasingClass::*;

    if first == second {
        return Ok(true);
    }
    let (first_raw_root, first_depth) = walk_access_chain(module, first, |_| Ok(()))?;
    let (second_raw_root, second_depth) = walk_access_chain(module, second, |_| Ok(()))?;
    let first_root = get_buffer_root(module, first_raw_root)?;
    let second_root = get_buffer_root(module, second_raw_root)?;
    let first_class = get_aliasing_class(module, first_root)?;
    let second_class = get_aliasing_class(module, second_root)?;
    if !can_addr_classes_alias(first_class, second_class) {
        return Ok(false);
    }
    if first_class == second_class
        && matches!(
            first_class,
            Var | BoundBuffer | BoundTexture | ConstantBuffer
        )
        && first_root != second_root
    {
        return Ok(false);
    }

    let first_inst = module.require(first_root)?;
    let second_inst = module.require(second_root)?;
    let parameter = match (first_inst.op(), second_inst.op()) {
        (IrOp::Param, IrOp::Var) => Some(first_inst),
        (IrOp::Var, IrOp::Param) => Some(second_inst),
        _ => None,
    };
    if let Some(parameter) = parameter
        && parameter.parent() == module.children(function)?.next()
    {
        return Ok(false);
    }
    if matches!(
        (first_class, second_class),
        (Var, UserPointer) | (UserPointer, Var)
    ) {
        return Ok(target
            .is_none_or(|target| ArtifactDesc::for_compile_target(target).is_cpu_like_target()));
    }
    if first_root != second_root || first_raw_root != second_raw_root {
        return Ok(true);
    }

    compare_access_chains(module, (first, first_depth), (second, second_depth))
}

fn compare_access_chains(
    module: &IrModule,
    (mut first, first_depth): (InstId, usize),
    (mut second, second_depth): (InstId, usize),
) -> Result<bool, IrError> {
    for _ in second_depth..first_depth {
        first = module.require(first)?.required_operand(0)?;
    }
    for _ in first_depth..second_depth {
        second = module.require(second)?.required_operand(0)?;
    }

    // Slang stops at the first pair other than identical field keys. Walking leaf-first lets
    // each earlier decision replace the later one, with no temporary access-chain buffers.
    let mut aliases = true;
    let is_field_key = |op: IrOp| op.main_op() == IrOp::StructKey;
    for _ in 0..first_depth.min(second_depth) {
        let first_inst = module.require(first)?;
        let second_inst = module.require(second)?;
        let first_key = first_inst
            .operands()
            .nth(1)
            .ok_or(IrError::InvalidOperand)?;
        let second_key = second_inst
            .operands()
            .nth(1)
            .ok_or(IrError::InvalidOperand)?;
        if module
            .match_through_attributed_type(first_key, is_field_key)?
            .is_some()
            && module
                .match_through_attributed_type(second_key, is_field_key)?
                .is_some()
        {
            if first_key != second_key {
                aliases = false;
            }
        } else {
            let first_index = matched_int_value(module, first_key)?;
            let second_index = matched_int_value(module, second_key)?;
            aliases = !matches!((first_index, second_index), (Some(a), Some(b)) if a != b);
        }
        first = first_inst.required_operand(0)?;
        second = second_inst.required_operand(0)?;
    }
    Ok(aliases)
}

pub fn is_ptr_like_or_handle_type(module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
    let Some(ty) = ty else {
        return Ok(false);
    };
    if module
        .match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstPointerLikeType, IrOp::LastPointerLikeType)
                || op.main_op() == IrOp::PseudoPtrType
                || op.is_in(
                    IrOp::FirstHLSLStructuredBufferTypeBase,
                    IrOp::LastHLSLStructuredBufferTypeBase,
                )
        })?
        .is_some()
    {
        return Ok(true);
    }
    Ok(matches!(
        module.require(ty)?.op(),
        IrOp::ComPtrType
            | IrOp::RawPointerType
            | IrOp::RTTIPointerType
            | IrOp::OutParamType
            | IrOp::BorrowInOutParamType
            | IrOp::PtrType
            | IrOp::RefParamType
            | IrOp::BorrowInParamType
            | IrOp::ByValueBorrowInParamType
            | IrOp::GLSLShaderStorageBufferType
            | IrOp::ClassType
            | IrOp::ThreadNodeOutputRecordsType
            | IrOp::GroupNodeOutputRecordsType
            | IrOp::NodeOutputType
            | IrOp::NodeOutputArrayType
            | IrOp::EmptyNodeOutputType
            | IrOp::EmptyNodeOutputArrayType
    ))
}

pub fn is_child_inst_of(module: &IrModule, inst: InstId, parent: InstId) -> Result<bool, IrError> {
    module.require(inst)?;
    Ok(module.reaches_ancestor(inst, parent))
}

fn is_caller_exclusive_root(
    module: &IrModule,
    function: InstId,
    root: InstId,
) -> Result<bool, IrError> {
    if module
        .match_through_attributed_type(Some(root), |op| op.main_op() == IrOp::Var)?
        .is_some()
    {
        return is_child_inst_of(module, root, function);
    }
    let Some(parameter) =
        module.match_id_through_attributed_type(Some(root), |op| op.main_op() == IrOp::Param)?
    else {
        return Ok(false);
    };
    if module.require(parameter)?.parent() != module.children(function)?.next() {
        return Ok(false);
    }
    let Some(ty) = module.data_type(parameter)? else {
        return Ok(false);
    };
    Ok(matches!(
        module.require(ty)?.op(),
        IrOp::OutParamType
            | IrOp::BorrowInOutParamType
            | IrOp::BorrowInParamType
            | IrOp::ByValueBorrowInParamType
    ))
}

fn arguments_may_access_address(
    module: &IrModule,
    function: InstId,
    arguments: impl IntoIterator<Item = Option<InstId>>,
    addr: InstId,
) -> Result<bool, IrError> {
    for arg in arguments {
        let arg = arg.ok_or(IrError::InvalidOperand)?;
        let ty = module.data_type(arg)?.ok_or(IrError::InvalidPayload)?;
        if is_ptr_like_or_handle_type(module, Some(ty))? {
            if can_addresses_potentially_alias(module, None, function, arg, addr)? {
                return Ok(true);
            }
        } else if !is_value_type(module, Some(ty))? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn can_inst_have_side_effect_at_address(
    module: &mut IrModule,
    function: InstId,
    inst: InstId,
    addr: InstId,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    let pointee = match module.match_through_attributed_type(module.data_type(addr)?, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })? {
        Some(ptr) => ptr.operands().next().ok_or(IrError::InvalidOperand)?,
        None => None,
    };
    let op = module.require(inst)?.op();
    if pointee.is_some()
        && let Some(atomic) = module.match_id_through_attributed_type(Some(inst), |op| {
            op.is_in(IrOp::FirstAtomicOperation, IrOp::LastAtomicOperation)
        })?
        && get_atomic_image_subscript(module, atomic)?.is_some()
        && is_resource_type(module, pointee)?
    {
        return Ok(false);
    }
    match op {
        IrOp::ImageStore | IrOp::MetalTextureFence => {
            if is_resource_type(module, pointee)? {
                return Ok(false);
            }
            module.might_have_side_effects(inst, SideEffectAnalysisOptions::None, None)
        }
        IrOp::Store | IrOp::SwizzledStore => {
            let dest = module.require(inst)?.required_operand(0)?;
            can_addresses_potentially_alias(module, None, function, dest, addr)
        }
        IrOp::Call => {
            let mut operands = module.require(inst)?.operands();
            let callee = operands.next().ok_or(IrError::InvalidOperand)?;
            if !is_caller_exclusive_root(module, function, get_root_addr(module, addr)?)?
                && (callee.is_none() || does_callee_have_side_effect(module, callee, cache)?)
            {
                return Ok(true);
            }
            arguments_may_access_address(module, function, operands, addr)
        }
        IrOp::UnconditionalBranch | IrOp::Loop => {
            arguments_may_access_address(module, function, module.branch_arguments(inst)?, addr)
        }
        IrOp::CastPtrToInt | IrOp::Reinterpret | IrOp::BitCast => {
            let source = module.require(inst)?.required_operand(0)?;
            let ty = module.data_type(source)?;
            if is_ptr_like_or_handle_type(module, ty)?
                && can_addresses_potentially_alias(module, None, function, source, addr)?
            {
                return Ok(true);
            }
            Ok(!is_value_type(module, ty)?)
        }
        IrOp::RequireTargetExtension => Ok(false),
        _ => module.might_have_side_effects(inst, SideEffectAnalysisOptions::None, None),
    }
}

pub fn can_call_access_address(
    module: &mut IrModule,
    function: InstId,
    call: InstId,
    addr: InstId,
    cache: Option<&mut CalleeSideEffectCache>,
) -> Result<bool, IrError> {
    if !is_caller_exclusive_root(module, function, get_root_addr(module, addr)?)? {
        let callee = module
            .require(call)?
            .operands()
            .next()
            .ok_or(IrError::InvalidOperand)?;
        if callee.is_none() || !is_read_none_callee(module, callee)? {
            return Ok(true);
        }
    }
    can_inst_have_side_effect_at_address(module, function, call, addr, cache)
}

pub fn get_unit_poison_val(builder: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
    builder.set_insert_location(InsertLocation::AtEnd(builder.module().root()));
    builder.transact(|builder| {
        let void = builder.get_type(IrOp::VoidType, &[])?;
        builder.get_poison(void)
    })
}

pub fn get_swap_side_comparison_op(op: IrOp) -> IrOp {
    match op {
        IrOp::Eql | IrOp::Neq => op,
        IrOp::Leq => IrOp::Geq,
        IrOp::Geq => IrOp::Leq,
        IrOp::Less => IrOp::Greater,
        IrOp::Greater => IrOp::Less,
        _ => IrOp::Nop,
    }
}

/// Returns the loop parameter, body block, and break block.
pub fn emit_loop_blocks(
    builder: &mut IrBuilder<'_>,
    init: InstId,
    limit: InstId,
) -> Result<(InstId, InstId, InstId), IrError> {
    let location = builder.insert_location();
    builder.with_insert_location(location, |builder| {
        builder.transact(|builder| {
            let head = builder.emit_block()?;
            let body = builder.emit_block()?;
            let if_break = builder.emit_block()?;
            let on_break = builder.emit_block()?;
            let on_continue = builder.emit_block()?;
            builder.set_insert_location(location);
            builder.emit_loop(head, on_break, on_continue, &[Some(init)])?;

            builder.set_insert_location(InsertLocation::AtEnd(head));
            let full_type = builder.module().require(init)?.full_type();
            let parameter = builder.emit_param(full_type)?;
            let compare = builder.emit_less(parameter, limit)?;
            builder.emit_if_else(compare, body, if_break, if_break)?;

            builder.set_insert_location(InsertLocation::AtEnd(body));
            builder.emit_branch(on_continue, &[])?;
            builder.set_insert_location(InsertLocation::AtEnd(on_continue));
            let integer = builder.get_type(IrOp::IntType, &[])?;
            let one = builder.get_int_value(integer, 1)?;
            let next =
                builder.emit_add(full_type.ok_or(IrError::InvalidPayload)?, parameter, one)?;
            builder.emit_branch(head, &[Some(next)])?;
            builder.set_insert_location(InsertLocation::AtEnd(if_break));
            builder.emit_branch(on_break, &[])?;
            Ok((parameter, body, on_break))
        })
    })
}

pub fn sort_blocks_in_func(module: &mut IrModule, function: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| sort_blocks_in_builder(b, function))
}

pub(crate) fn sort_blocks_in_builder(
    b: &mut IrBuilder<'_>,
    function: InstId,
) -> Result<(), IrError> {
    for id in get_reverse_mirrored_postorder(b.module(), function)? {
        b.insert_with_undo(id, InsertLocation::AtEnd(function))?;
    }
    Ok(())
}

pub fn remove_linkage_decorations(
    module: &mut IrModule,
    id: Option<InstId>,
) -> Result<(), IrError> {
    let Some(id) = id else {
        return Ok(());
    };
    remove_linkage_decorations_with_builder(&mut IrBuilder::new(module), id)
}

pub(crate) fn remove_linkage_decorations_with_builder(
    builder: &mut IrBuilder<'_>,
    id: InstId,
) -> Result<(), IrError> {
    let module = builder.module();
    let decorations: Vec<_> = module
        .decorations(id)?
        .filter(|&id| {
            matches!(
                module.inst(id).unwrap().op(),
                IrOp::ImportDecoration
                    | IrOp::ExportDecoration
                    | IrOp::ExternCppDecoration
                    | IrOp::PublicDecoration
                    | IrOp::KeepAliveDecoration
                    | IrOp::DllImportDecoration
                    | IrOp::CudaDeviceExportDecoration
                    | IrOp::DllExportDecoration
                    | IrOp::HLSLExportDecoration
            )
        })
        .collect();
    builder.retire_siblings(&decorations)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum IrInterpolationMode {
    Linear,
    NoPerspective,
    NoInterpolation,
    Centroid,
    Sample,
    PerVertex,
}

pub fn has_interpolation_mode(
    module: &IrModule,
    id: InstId,
    mode: IrInterpolationMode,
) -> Result<bool, IrError> {
    for decoration in module.decorations(id)? {
        if let Some(interpolation) = module
            .match_through_attributed_type(Some(decoration), |op| {
                op.main_op() == IrOp::InterpolationModeDecoration
            })?
            && module.int_value(interpolation.required_operand(0)?)? as i32 == mode as i32
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn last_parameter_anchor(module: &IrModule, parameter: InstId) -> Result<InstId, IrError> {
    let parent = module.require(parameter)?.parent();
    let block = module
        .match_id_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)?
        .ok_or(IrError::InvalidInstruction)?;
    module
        .block_params(block)?
        .last()
        .ok_or(IrError::InvalidInstruction)
}

pub fn set_insert_before_ordinary_inst(
    builder: &mut IrBuilder<'_>,
    id: InstId,
) -> Result<(), IrError> {
    if builder.module().require(id)?.op().main_op() == IrOp::Param {
        return builder.set_insert_after(last_parameter_anchor(builder.module(), id)?);
    }
    builder.set_insert_location(InsertLocation::Before(id));
    Ok(())
}

pub fn set_insert_after_ordinary_inst(
    builder: &mut IrBuilder<'_>,
    id: InstId,
) -> Result<(), IrError> {
    let anchor = if builder.module().require(id)?.op().main_op() == IrOp::Param {
        last_parameter_anchor(builder.module(), id)?
    } else {
        id
    };
    builder.set_insert_after(anchor)
}

pub fn find_interface_requirement(
    module: &IrModule,
    interface: InstId,
    key: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    find_interface_requirement_matching(module, interface, key, |_| Ok(true))
}

pub(crate) fn find_interface_requirement_matching(
    module: &IrModule,
    interface: InstId,
    key: Option<InstId>,
    matches: impl Fn(Option<InstId>) -> Result<bool, IrError>,
) -> Result<Option<InstId>, IrError> {
    for operand in module.require(interface)?.operands() {
        if let Some(requirement) = module.match_through_attributed_type(operand, |op| {
            op.main_op() == IrOp::InterfaceRequirementEntry
        })? {
            let mut operands = requirement.operands();
            if operands.next().ok_or(IrError::InvalidOperand)? == key {
                let value = operands.next().ok_or(IrError::InvalidOperand)?;
                if matches(value)? {
                    return Ok(value);
                }
            }
        }
    }
    Ok(None)
}

pub fn find_witness_table_entry(
    module: &mut IrModule,
    witness_table: InstId,
    key: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let witness_type = module
        .data_type(witness_table)?
        .ok_or(IrError::InvalidPayload)?;
    let conformance = module.require(witness_type)?.required_operand(0)?;
    if module.require(conformance)?.op() == IrOp::VoidType {
        return IrBuilder::new(module).get_void_value(None).map(Some);
    }
    for entry in module.children(witness_table)? {
        let mut operands = module.require(entry)?.operands();
        if operands.next().ok_or(IrError::InvalidOperand)? == key {
            return operands.next().ok_or(IrError::InvalidOperand);
        }
    }
    Ok(None)
}

pub fn get_vulkan_payload_location(
    module: &IrModule,
    payload: InstId,
) -> Result<Option<InstId>, IrError> {
    for decoration in module.decorations(payload)? {
        let inst = module.require(decoration)?;
        if matches!(
            inst.op(),
            IrOp::VulkanRayPayloadDecoration
                | IrOp::VulkanRayPayloadInDecoration
                | IrOp::VulkanCallablePayloadDecoration
                | IrOp::VulkanCallablePayloadInDecoration
                | IrOp::VulkanHitObjectAttributesDecoration
        ) {
            return inst.operands().next().ok_or(IrError::InvalidOperand);
        }
    }
    Ok(None)
}

pub fn get_inst_in_block(module: &IrModule, mut id: InstId) -> Result<InstId, IrError> {
    loop {
        let parent = module.require(id)?.parent();
        if module
            .match_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)?
            .is_some()
        {
            return Ok(id);
        }
        id = parent.ok_or(IrError::InvalidControlFlow)?;
    }
}

pub fn get_param_index_in_block(module: &IrModule, param: InstId) -> Result<i32, IrError> {
    let parent = module.require(param)?.parent();
    let Some(block) =
        module.match_id_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)?
    else {
        return Ok(-1);
    };
    match module.block_params(block)?.position(|id| id == param) {
        Some(index) => i32::try_from(index).map_err(|_| IrError::Capacity),
        None => Ok(-1),
    }
}

pub(crate) fn phi_incoming_branches(
    module: &IrModule,
    parameter: InstId,
) -> Result<(u32, Vec<InstId>), IrError> {
    let block = module
        .require(parameter)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    let index = u32::try_from(get_param_index_in_block(module, parameter)?)
        .map_err(|_| IrError::InvalidOperand)?;
    let branches = module
        .block_predecessors(block)?
        .map(|predecessor| {
            let predecessor = predecessor?.ok_or(IrError::InvalidControlFlow)?;
            let term = module.block_terminator(predecessor)?;
            module
                .match_id_through_attributed_type(term, |op| {
                    op.is_in(
                        IrOp::FirstUnconditionalBranch,
                        IrOp::LastUnconditionalBranch,
                    )
                })?
                .ok_or(IrError::InvalidControlFlow)
        })
        .collect::<Result<_, _>>()?;
    Ok((index, branches))
}

pub fn get_phi_args(module: &IrModule, parameter: InstId) -> Result<Vec<Option<InstId>>, IrError> {
    let (index, branches) = phi_incoming_branches(module, parameter)?;
    branches
        .iter()
        .map(|&branch| {
            module
                .branch_arguments(branch)?
                .nth(index as usize)
                .ok_or(IrError::InvalidOperand)
        })
        .collect()
}

pub fn remove_phi_args(module: &mut IrModule, parameter: InstId) -> Result<(), IrError> {
    let (index, branches) = phi_incoming_branches(module, parameter)?;
    module.remove_branch_argument_from(&branches, index)
}

pub fn is_global_or_unknown_mutable_address(
    module: &IrModule,
    parent_func: Option<InstId>,
    id: InstId,
) -> Result<bool, IrError> {
    let root = get_root_addr(module, id)?;
    if !is_ptr_like_or_handle_type(
        module,
        module.unwrap_attributed_type(module.data_type(id)?)?,
    )? {
        return Ok(false);
    }
    let ty = module.data_type(root)?;
    if module
        .match_through_attributed_type(ty, |op| op.main_op() == IrOp::GLSLShaderStorageBufferType)?
        .is_some()
    {
        return Ok(true);
    }
    if module
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType)
                || op.main_op() == IrOp::HLSLStructuredBufferType
        })?
        .is_some()
    {
        return Ok(false);
    }
    Ok(match module.require(root)?.op() {
        IrOp::GlobalVar | IrOp::GlobalParam | IrOp::GlobalConstant | IrOp::Var | IrOp::Param => {
            module.parent_func(root)? != parent_func
        }
        _ => true,
    })
}

pub fn is_zero(module: &IrModule, id: InstId) -> Result<bool, IrError> {
    is_numeric_value(module, id, 0)
}

pub fn is_one(module: &IrModule, id: InstId) -> Result<bool, IrError> {
    is_numeric_value(module, id, 1)
}

fn is_numeric_value(module: &IrModule, id: InstId, number: u8) -> Result<bool, IrError> {
    let mut active = HashSet::new();
    let mut verified = HashSet::new();
    let mut pending = vec![(Some(id), false)];
    while let Some((id, done)) = pending.pop() {
        let id = id.ok_or(IrError::InvalidOperand)?;
        if done {
            active.remove(&id);
            verified.insert(id);
            continue;
        }
        if verified.contains(&id) {
            continue;
        }
        let inst = module.require(id)?;
        let count = match (inst.op(), inst.payload()) {
            (IrOp::IntLit, InstPayload::Integer(bits)) if *bits == u64::from(number) => continue,
            (IrOp::FloatLit, InstPayload::Float(bits))
                if f64::from_bits(*bits) == f64::from(number) =>
            {
                continue;
            }
            (IrOp::BoolLit, InstPayload::Integer(bits)) if (*bits != 0) == (number != 0) => {
                continue;
            }
            (IrOp::IntLit | IrOp::BoolLit, InstPayload::Integer(_))
            | (IrOp::FloatLit, InstPayload::Float(_)) => return Ok(false),
            (IrOp::IntLit | IrOp::FloatLit | IrOp::BoolLit, _) => {
                return Err(IrError::InvalidPayload);
            }
            (
                IrOp::MakeCoopVector
                | IrOp::MakeVector
                | IrOp::MakeVectorFromScalar
                | IrOp::MakeMatrix
                | IrOp::MakeMatrixFromScalar
                | IrOp::MatrixReshape
                | IrOp::VectorReshape,
                _,
            ) => inst.operand_count(),
            (IrOp::CastIntToFloat | IrOp::CastFloatToInt, _) if inst.operand_count() > 0 => 1,
            (IrOp::CastIntToFloat | IrOp::CastFloatToInt, _) => {
                return Err(IrError::InvalidOperand);
            }
            _ => return Ok(false),
        };
        if !active.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        pending.push((Some(id), true));
        pending.extend(
            inst.operands()
                .take(count as usize)
                .rev()
                .map(|operand| (operand, false)),
        );
    }
    Ok(true)
}

pub fn as_relevant_ptr_type(
    module: &IrModule,
    inst: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let Some(ptr) = module.match_id_through_attributed_type(inst, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })?
    else {
        return Ok(None);
    };
    let space = module
        .pointer_type_address_and_layout(module.require(ptr)?)?
        .0;
    Ok((space != AddressSpace::UserPointer as u64).then_some(ptr))
}

pub fn is_mutable_pointer_type(module: &IrModule, inst: InstId) -> Result<Option<InstId>, IrError> {
    match module.require(inst)?.op() {
        IrOp::BorrowInParamType | IrOp::ByValueBorrowInParamType => Ok(None),
        _ => as_relevant_ptr_type(module, Some(inst)),
    }
}

pub fn initialize_scratch_data(module: &mut IrModule, inst: InstId) -> Result<(), IrError> {
    initialize_scratch_data_in(&mut IrBuilder::new(module), inst)
}

pub(crate) fn initialize_scratch_data_in(
    builder: &mut IrBuilder<'_>,
    inst: InstId,
) -> Result<(), IrError> {
    let mut pending = vec![inst];
    while let Some(id) = pending.pop() {
        builder.set_scratch_data(id, 0)?;
        let mut child = builder.module().require(id)?.last_decoration_or_child();
        while let Some(id) = child {
            pending.push(id);
            child = builder.module().require(id)?.prev();
        }
    }
    Ok(())
}

pub fn move_params(module: &mut IrModule, dest: InstId, src: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| move_params_in_builder(b, dest, src))
}

pub(crate) fn move_params_in_builder(
    b: &mut IrBuilder<'_>,
    dest: InstId,
    src: InstId,
) -> Result<(), IrError> {
    let module = b.module();
    if dest == src {
        return Ok(());
    }
    let mut to_move = Vec::new();
    for id in module.children(src)? {
        if module.require(id)?.op().main_op() != IrOp::Param
            && module
                .match_through_attributed_type(Some(id), |op| {
                    op.is_in(IrOp::FirstDecoration, IrOp::LastDecoration)
                })?
                .is_none()
        {
            break;
        }
        to_move.push(id);
    }
    for id in to_move {
        b.insert_with_undo(id, InsertLocation::AtEnd(dest))?;
    }
    Ok(())
}

#[derive(Debug, Eq, PartialEq)]
pub struct RegionBlocks {
    pub blocks: Vec<InstId>,
    pub has_multi_level_breaks: bool,
}

pub fn collect_blocks_in_loop_region(
    module: &IrModule,
    dom: &DominatorTree,
    loop_inst: InstId,
) -> Result<RegionBlocks, IrError> {
    let inst = module.require(loop_inst)?;
    collect_blocks_in_region(
        module,
        dom,
        inst.required_operand(1)?,
        inst.required_operand(0)?,
        true,
    )
}

pub fn collect_blocks_in_switch_region(
    module: &IrModule,
    dom: &DominatorTree,
    switch_inst: InstId,
) -> Result<RegionBlocks, IrError> {
    let inst = module.require(switch_inst)?;
    let parent = module
        .match_id_through_attributed_type(inst.parent(), |op| op.main_op() == IrOp::Block)?
        .ok_or(IrError::InvalidControlFlow)?;
    collect_blocks_in_region(module, dom, inst.required_operand(1)?, parent, false)
}

pub fn collect_blocks_in_function_loop_region(
    module: &IrModule,
    function: InstId,
    loop_inst: InstId,
) -> Result<RegionBlocks, IrError> {
    let dom = compute_dominator_tree(module, function)?.ok_or(IrError::InvalidControlFlow)?;
    collect_blocks_in_loop_region(module, &dom, loop_inst)
}

pub fn get_parent_break_block_set(
    module: &IrModule,
    dom: &DominatorTree,
    block: InstId,
) -> Result<HashSet<InstId>, IrError> {
    let mut parent_breaks = HashSet::new();
    let mut ancestor = dom.immediate_dominator(block);
    while let Some(parent) = ancestor {
        let terminator = module.block_terminator(parent)?;
        if let Some(scope) = module.match_through_attributed_type(terminator, |op| {
            matches!(op.main_op(), IrOp::Loop | IrOp::Switch)
        })? {
            let break_label = scope.required_operand(1)?;
            if !dom.dominates(break_label, block) {
                parent_breaks.insert(break_label);
            }
        }
        ancestor = dom.immediate_dominator(parent);
    }
    Ok(parent_breaks)
}

pub fn collect_blocks_in_region(
    module: &IrModule,
    dom: &DominatorTree,
    break_block: InstId,
    first_block: InstId,
    include_first_block: bool,
) -> Result<RegionBlocks, IrError> {
    let mut blocks = vec![first_block];
    let mut visited = HashSet::from([first_block]);
    let parent_breaks = get_parent_break_block_set(module, dom, first_block)?;
    let does_break_reach_code = module
        .match_through_attributed_type(module.block_terminator(break_block)?, |op| {
            op.is_in(IrOp::FirstUnreachableBase, IrOp::LastUnreachableBase)
        })?
        .is_none();
    let mut has_multi_level_breaks = false;
    let mut index = 0;
    while index < blocks.len() {
        for successor in module.block_successors(blocks[index])? {
            let successor = successor.ok_or(IrError::InvalidControlFlow)?;
            if successor == break_block {
                continue;
            }
            if parent_breaks.contains(&successor) {
                has_multi_level_breaks = true;
                continue;
            }
            if dom.dominates(first_block, successor)
                && (!does_break_reach_code || !dom.dominates(break_block, successor))
                && visited.insert(successor)
            {
                blocks.push(successor);
            }
        }
        index += 1;
    }
    if !include_first_block {
        blocks.remove(0);
    }
    Ok(RegionBlocks {
        blocks,
        has_multi_level_breaks,
    })
}

pub fn get_block(module: &IrModule, mut inst: Option<InstId>) -> Result<Option<InstId>, IrError> {
    while let Some(id) = inst {
        if let Some(block) =
            module.match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::Block)?
        {
            return Ok(Some(block));
        }
        inst = module.require(id)?.parent();
    }
    Ok(None)
}

pub fn find_var_layout(module: &IrModule, value: InstId) -> Result<Option<InstId>, IrError> {
    for decoration in module.decorations(value)? {
        if let Some(inst) = module.match_through_attributed_type(Some(decoration), |op| {
            op.main_op() == IrOp::LayoutDecoration
        })? {
            let layout = inst.operands().next().ok_or(IrError::InvalidOperand)?;
            return module
                .match_id_through_attributed_type(layout, |op| op.main_op() == IrOp::VarLayout);
        }
    }
    Ok(None)
}

pub fn hoist_inst_out_of_asm_blocks(module: &mut IrModule, block: InstId) -> Result<(), IrError> {
    IrBuilder::new(module).transact(|b| hoist_asm_in_builder(b, block))
}

pub(crate) fn hoist_asm_in_builder(b: &mut IrBuilder<'_>, block: InstId) -> Result<(), IrError> {
    let module = b.module();
    let mut moves = Vec::new();
    for id in module.children(block)? {
        if let Some(asm) = module
            .match_id_through_attributed_type(Some(id), |op| op.main_op() == IrOp::SPIRVAsm)?
        {
            for child in module.children(asm)? {
                if module
                    .match_through_attributed_type(Some(child), |op| {
                        op.main_op() == IrOp::SPIRVAsmInst
                            || op.is_in(IrOp::FirstSPIRVAsmOperand, IrOp::LastSPIRVAsmOperand)
                    })?
                    .is_none()
                {
                    moves.push((child, InsertLocation::Before(asm)));
                }
            }
        }
    }
    for (id, location) in moves {
        b.insert_with_undo(id, location)?;
    }
    Ok(())
}

pub fn get_vector_element_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    match module.match_through_attributed_type(ty, |op| {
        matches!(
            op.main_op(),
            IrOp::VectorType | IrOp::CoopVectorType | IrOp::CoopMatrixType
        )
    })? {
        Some(element) => element.operands().next().ok_or(IrError::InvalidOperand),
        None => Ok(ty),
    }
}

pub fn get_vector_or_coop_matrix_element_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    get_vector_element_type(module, ty)
}

pub fn get_matrix_element_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    match module.match_through_attributed_type(ty, |op| op.main_op() == IrOp::MatrixType)? {
        Some(matrix) => matrix.operands().next().ok_or(IrError::InvalidOperand),
        None => Ok(ty),
    }
}

pub fn get_spirv_sampled_element_type(
    module: &mut IrModule,
    sampled_type: InstId,
) -> Result<InstId, IrError> {
    let element =
        get_vector_element_type(module, Some(sampled_type))?.ok_or(IrError::InvalidPayload)?;
    let op = match module.require(element)?.op() {
        IrOp::HalfType => IrOp::FloatType,
        IrOp::UInt16Type | IrOp::UInt8Type | IrOp::CharType => IrOp::UIntType,
        IrOp::Int8Type | IrOp::Int16Type => IrOp::IntType,
        _ => return Ok(element),
    };
    IrBuilder::new(module).get_type(op, &[])
}

pub fn replace_vector_element_type(
    module: &mut IrModule,
    original: Option<InstId>,
    element: InstId,
) -> Result<InstId, IrError> {
    let Some(vector) =
        module.match_through_attributed_type(original, |op| op.main_op() == IrOp::VectorType)?
    else {
        return Ok(element);
    };
    let count = vector.operands().nth(1).ok_or(IrError::InvalidOperand)?;
    IrBuilder::new(module).get_type(IrOp::VectorType, &[Some(element), count])
}

pub fn get_param_at(module: &IrModule, block: InstId, index: usize) -> Result<InstId, IrError> {
    module
        .block_params(block)?
        .nth(index)
        .ok_or(IrError::InvalidOperand)
}

pub fn get_basic_type_name_hint(op: IrOp) -> &'static [u8] {
    if op == IrOp::VoidType {
        b"void"
    } else if op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType) {
        simple_type_name(op).unwrap_or_default()
    } else {
        b""
    }
}

pub fn drop_norm_attributes(
    module: &IrModule,
    mut ty: Option<InstId>,
) -> Result<Option<InstId>, IrError> {
    let mut seen = HashSet::new();
    while let Some(id) = ty {
        let Some(wrapper) = module
            .match_through_attributed_type(Some(id), |op| op.main_op() == IrOp::AttributedType)?
        else {
            break;
        };
        if !matches!(
            module.require(wrapper.required_operand(1)?)?.op(),
            IrOp::UNormAttr | IrOp::SNormAttr
        ) {
            break;
        }
        if !seen.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        ty = wrapper.operands().next().ok_or(IrError::InvalidOperand)?;
    }
    Ok(ty)
}

pub fn is_ir_opaque_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(ty)?.op(),
        IrOp::TextureType
            | IrOp::GLSLImageType
            | IrOp::SamplerStateType
            | IrOp::SamplerComparisonStateType
            | IrOp::SubpassInputType
            | IrOp::RaytracingAccelerationStructureType
            | IrOp::RayQueryType
            | IrOp::HitObjectType
    ))
}

pub fn peel_address_forwarding_ops(module: &IrModule, mut addr: InstId) -> Result<InstId, IrError> {
    let mut seen = HashSet::new();
    loop {
        let inst = module.require(addr)?;
        if !matches!(
            inst.op(),
            IrOp::FieldAddress
                | IrOp::GetElementPtr
                | IrOp::GetOffsetPtr
                | IrOp::BitCast
                | IrOp::Reinterpret
                | IrOp::PtrCast
        ) {
            return Ok(addr);
        }
        if !seen.insert(addr) {
            return Err(IrError::CyclicDependency);
        }
        addr = inst.required_operand(0)?;
    }
}

pub fn is_artificial_inst(module: &IrModule, inst: Option<InstId>) -> Result<bool, IrError> {
    match inst {
        Some(id) => Ok(module
            .find_decoration_matching(id, |op| op.main_op() == IrOp::ArtificialDecoration)?
            .is_some()),
        None => Ok(false),
    }
}

pub fn is_debug_info_inst(module: &IrModule, inst: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(inst)?.op(),
        IrOp::DebugValue
            | IrOp::DebugDeclare
            | IrOp::DebugVar
            | IrOp::DebugLine
            | IrOp::DebugLocationDecoration
            | IrOp::DebugFuncDecoration
            | IrOp::DebugSource
            | IrOp::DebugInlinedAt
            | IrOp::DebugInlinedVariable
            | IrOp::DebugScope
            | IrOp::DebugNoScope
            | IrOp::DebugFunction
            | IrOp::DebugLexicalBlock
            | IrOp::DebugBuildIdentifier
            | IrOp::DebugCompilationUnit
    ))
}

pub fn does_op_read_resource_contents(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::ImageGatherOffset
            | IrOp::ImageLoad
            | IrOp::Sample
            | IrOp::SampleGrad
            | IrOp::StructuredBufferLoad
            | IrOp::ByteAddressBufferLoad
            | IrOp::StructuredBufferLoadStatus
            | IrOp::RWStructuredBufferLoad
            | IrOp::RWStructuredBufferLoadStatus
            | IrOp::StructuredBufferConsume
            | IrOp::SubpassLoad
    )
}

pub fn does_op_produce_resource_content_address(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::GetStructuredBufferPtr
            | IrOp::GetUntypedBufferPtr
            | IrOp::SizedBufferToUnsizedBuffer
            | IrOp::RWStructuredBufferGetElementPtr
            | IrOp::ImageSubscript
            | IrOp::ImageTexelPointer
            | IrOp::SPIRVLoadTexelPointerFromHeap
    )
}

pub fn is_pointer_to_immutable_location(
    module: &IrModule,
    mut address: InstId,
) -> Result<bool, IrError> {
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(address) {
            return Err(IrError::CyclicDependency);
        }
        // The OptiX host can update the shader binding table between dispatches.
        if module
            .require(peel_address_forwarding_ops(module, address)?)?
            .op()
            == IrOp::GetOptiXSbtDataPtr
        {
            return Ok(false);
        }
        let loc = module.require(address)?;
        if matches!(
            loc.op(),
            IrOp::GetStructuredBufferPtr
                | IrOp::SizedBufferToUnsizedBuffer
                | IrOp::RWStructuredBufferGetElementPtr
                | IrOp::ImageSubscript
        ) {
            address = loc.required_operand(0)?;
        } else {
            break;
        }
    }
    let Some(ty) = module.data_type(address)? else {
        return Ok(false);
    };
    if matches!(
        module.require(ty)?.op(),
        IrOp::HLSLStructuredBufferType
            | IrOp::HLSLByteAddressBufferType
            | IrOp::HLSLUnsizedStructuredBufferType
            | IrOp::HLSLUnsizedByteAddressBufferType
            | IrOp::ConstantBufferType
            | IrOp::ParameterBlockType
    ) {
        return Ok(true);
    }
    if let Some(texture) =
        module.match_through_attributed_type(Some(ty), |op| op.main_op() == IrOp::TextureType)?
    {
        let access = texture
            .operands()
            .nth(TEXTURE_ACCESS_PARAMETER_INDEX as usize)
            .ok_or(IrError::InvalidOperand)?;
        return Ok(matched_int_value(module, access)? == Some(i64::from(RESOURCE_ACCESS_READ_ONLY)));
    }
    let Some(pointer) = match_pointer_type(module, Some(ty))? else {
        return Ok(false);
    };
    let address_space = module.pointer_type_address_and_layout(pointer)?.0;
    let read_only_spaces = [
        AddressSpace::BuiltinInput,
        AddressSpace::Input,
        AddressSpace::MetalObjectData,
        AddressSpace::Uniform,
        AddressSpace::UniformConstant,
    ];
    if read_only_spaces
        .into_iter()
        .any(|space| address_space == space as u64)
    {
        return Ok(true);
    }
    Ok(module.pointer_type_access_qualifier(pointer)? == AccessQualifier::Immutable as u64)
}

pub fn is_generic_parameter(module: &IrModule, parameter: InstId) -> Result<bool, IrError> {
    let inst = module.require(parameter)?;
    if inst.op() != IrOp::Param {
        return Ok(false);
    }
    let Some(block) =
        module.match_through_attributed_type(inst.parent(), |op| op.main_op() == IrOp::Block)?
    else {
        return Ok(false);
    };
    Ok(module
        .match_through_attributed_type(block.parent(), |op| op.main_op() == IrOp::Generic)?
        .is_some())
}

pub fn can_relax_inst_order_rule(
    module: &IrModule,
    inst: InstId,
    user: InstId,
) -> Result<bool, IrError> {
    Ok(
        module.require(inst)?.parent() == module.require(user)?.parent()
            && is_generic_parameter(module, user)?
            && module.data_type(user)? == Some(inst),
    )
}

pub const INVALID_ANY_VALUE_SIZE: i64 = 0xffff_ffff;
pub const DEFAULT_ANY_VALUE_SIZE: i64 = 16;
pub const RTTI_HEADER_SIZE: isize = 16;
pub const RTTI_HANDLE_SIZE: isize = 8;

pub fn get_interface_any_value_size(module: &IrModule, ty: InstId) -> Result<i64, IrError> {
    let Some(decoration) =
        module.find_decoration_matching(ty, |op| op.main_op() == IrOp::AnyValueSizeDecoration)?
    else {
        return Ok(DEFAULT_ANY_VALUE_SIZE);
    };
    module.int_value(module.require(decoration)?.required_operand(0)?)
}

pub fn try_get_constant_int_lit(
    module: &IrModule,
    inst: Option<InstId>,
) -> Result<Option<i64>, IrError> {
    matched_int_value(module, inst)
}

pub fn are_known_equal_shape_elements(
    module: &IrModule,
    left: Option<InstId>,
    right: Option<InstId>,
) -> Result<bool, IrError> {
    if left == right {
        return Ok(true);
    }
    let left = try_get_constant_int_lit(module, left)?;
    let right = try_get_constant_int_lit(module, right)?;
    Ok(left.is_some() && left == right)
}

fn is_work_graph_record_with_element(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::DispatchNodeInputRecordType
            | IrOp::ThreadNodeInputRecordType
            | IrOp::GroupNodeInputRecordsType
            | IrOp::ThreadNodeOutputRecordsType
            | IrOp::GroupNodeOutputRecordsType
            | IrOp::NodeOutputType
            | IrOp::NodeOutputArrayType
    )
}

pub fn is_work_graph_record_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    let op = module.require(ty)?.op();
    Ok(is_work_graph_record_with_element(op)
        || matches!(
            op,
            IrOp::EmptyNodeInputType | IrOp::EmptyNodeOutputType | IrOp::EmptyNodeOutputArrayType
        ))
}

pub fn get_work_graph_record_element_type(
    module: &IrModule,
    ty: InstId,
) -> Result<Option<InstId>, IrError> {
    let inst = module.require(ty)?;
    if !is_work_graph_record_with_element(inst.op()) {
        return Ok(None);
    }
    let element = inst.operands().next().ok_or(IrError::InvalidOperand)?;
    module.match_id_through_attributed_type(element, is_ir_type_op)
}

pub fn is_bindless_texture_nv_encodable_resource_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<bool, IrError> {
    Ok(module
        .match_through_attributed_type(module.unwrap_attributed_type(ty)?, |op| {
            op.main_op() == IrOp::TextureType
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
        })?
        .is_some())
}

pub fn is_descriptor_handle_represented_as_uint64(
    module: &IrModule,
    ty: Option<InstId>,
    has_bindless_texture_nv: bool,
) -> Result<bool, IrError> {
    if !has_bindless_texture_nv {
        return Ok(false);
    }
    let Some(handle) = module
        .match_through_attributed_type(ty, |op| op.main_op() == IrOp::DescriptorHandleType)?
    else {
        return Ok(false);
    };
    is_bindless_texture_nv_encodable_resource_type(
        module,
        handle.operands().next().ok_or(IrError::InvalidOperand)?,
    )
}

pub fn is_image_sampler_or_acceleration_structure_type(
    module: &IrModule,
    ty: Option<InstId>,
) -> Result<bool, IrError> {
    Ok(module
        .match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstResourceTypeBase, IrOp::LastResourceTypeBase)
                || op.is_in(
                    IrOp::FirstSamplerStateTypeBase,
                    IrOp::LastSamplerStateTypeBase,
                )
                || matches!(
                    op.main_op(),
                    IrOp::SubpassInputType
                        | IrOp::GLSLInputAttachmentType
                        | IrOp::RaytracingAccelerationStructureType
                )
        })?
        .is_some())
}

pub fn move_inst_children(module: &mut IrModule, dest: InstId, src: InstId) -> Result<(), IrError> {
    let removed: Vec<_> = module.decorations_and_children(dest)?.collect();
    IrBuilder::new(module).transact(|builder| {
        builder.retire_siblings(&removed)?;
        let moved: Vec<_> = builder.module().decorations_and_children(src)?.collect();
        for child in moved {
            builder.insert_with_undo(child, InsertLocation::AtEnd(dest))?;
        }
        Ok(())
    })
}

pub fn dump_ir_to_string(
    module: &IrModule,
    root: InstId,
    options: IrDumpOptions,
    inputs: IrDumpInputs<'_>,
) -> Result<Vec<u8>, IrDumpError> {
    let mut bytes = Vec::new();
    module.dump_ir_inst(root, options, inputs, &mut bytes)?;
    Ok(bytes)
}

pub fn copy_name_hint_and_debug_decorations(
    module: &mut IrModule,
    dest: InstId,
    src: InstId,
) -> Result<(), IrError> {
    copy_name_hint_and_debug_with_builder(&mut IrBuilder::new(module), dest, src)
}

pub(crate) fn copy_name_hint_and_debug_with_builder(
    builder: &mut IrBuilder<'_>,
    dest: InstId,
    src: InstId,
) -> Result<(), IrError> {
    let module = builder.module();
    let mut name = None;
    let mut linkage = None;
    let mut debug = None;
    for decoration in module.decorations(src)? {
        match module.require(decoration)?.op() {
            IrOp::NameHintDecoration => name = Some(decoration),
            IrOp::ImportDecoration | IrOp::ExportDecoration => linkage = Some(decoration),
            IrOp::DebugLocationDecoration => debug = Some(decoration),
            _ => {}
        }
    }
    builder.transact(|builder| {
        for decoration in [name, linkage, debug].into_iter().flatten() {
            clone_decoration_from(None, None, builder, decoration, dest)?;
        }
        Ok(())
    })
}

#[derive(Default)]
pub struct DeduplicateContext {
    // IRInstKey snapshots its hash before operand rewrites but compares the live operands.
    buckets: Arc<Mutex<HashMap<u64, Vec<InstId>>>>,
}

// Each immediately dominated block gets its own copy of the parent's table.
impl Clone for DeduplicateContext {
    fn clone(&self) -> Self {
        Self {
            buckets: Arc::new(Mutex::new(self.buckets.lock().unwrap().clone())),
        }
    }
}

impl DeduplicateContext {
    fn hash(module: &IrModule, id: InstId) -> Result<u64, IrError> {
        let mut hasher = DefaultHasher::new();
        InstKey::from(module.require(id)?).hash(&mut hasher);
        Ok(hasher.finish())
    }

    fn lookup(&self, module: &IrModule, hash: u64, id: InstId) -> Result<Option<InstId>, IrError> {
        let buckets = self.buckets.lock().unwrap();
        if let Some(values) = buckets.get(&hash) {
            let key = InstKey::from(module.require(id)?);
            for &candidate in values {
                if InstKey::from(module.require(candidate)?) == key {
                    return Ok(Some(candidate));
                }
            }
        }
        Ok(None)
    }

    fn seed(&mut self, module: &IrModule, id: InstId) -> Result<(), IrError> {
        let hash = Self::hash(module, id)?;
        if self.lookup(module, hash, id)?.is_none() {
            self.buckets
                .lock()
                .unwrap()
                .entry(hash)
                .or_default()
                .push(id);
        }
        Ok(())
    }

    pub fn deduplicate(
        &mut self,
        builder: &mut IrBuilder<'_>,
        value: Option<InstId>,
        mut should_deduplicate: impl FnMut(&IrModule, InstId) -> Result<bool, IrError>,
    ) -> Result<Option<InstId>, IrError> {
        self.deduplicate_with_module(builder, value, |module, id| should_deduplicate(module, id))
    }

    pub(crate) fn deduplicate_with_module(
        &mut self,
        builder: &mut IrBuilder<'_>,
        value: Option<InstId>,
        mut should_deduplicate: impl FnMut(&mut IrModule, InstId) -> Result<bool, IrError>,
    ) -> Result<Option<InstId>, IrError> {
        let Some(root) = value else {
            return Ok(None);
        };
        enum Step {
            Visit(InstId),
            SetOperand(UseId, InstId),
            Finish(InstId, u64),
        }
        builder.transact(|builder| {
            let mut pending = vec![Step::Visit(root)];
            let mut active = HashSet::new();
            let mut result = root;
            while let Some(step) = pending.pop() {
                match step {
                    Step::Visit(id) => {
                        result = id;
                        if !should_deduplicate(builder.module_mut(), id)? {
                            continue;
                        }
                        let module = builder.module();
                        let hash = Self::hash(module, id)?;
                        if let Some(existing) = self.lookup(module, hash, id)? {
                            result = existing;
                            continue;
                        }
                        if !active.insert(id) {
                            return Err(IrError::CyclicDependency);
                        }
                        pending.push(Step::Finish(id, hash));
                        let inst = module.require(id)?;
                        for i in (0..inst.operand_count()).rev() {
                            if let Some(operand) = inst.operand(i) {
                                let edge = UseId {
                                    user: id,
                                    slot: UseSlot::Operand(i),
                                };
                                pending.push(Step::SetOperand(edge, operand));
                                pending.push(Step::Visit(operand));
                            }
                        }
                    }
                    Step::SetOperand(edge, original) => {
                        if original != result {
                            builder.set_use_exact(edge, Some(result))?;
                        }
                    }
                    Step::Finish(id, hash) => {
                        active.remove(&id);
                        if let Some(existing) = self.lookup(builder.module(), hash, id)? {
                            result = existing;
                        } else {
                            self.buckets
                                .lock()
                                .unwrap()
                                .entry(hash)
                                .or_default()
                                .push(id);
                            builder.record_local_numbering(&self.buckets, hash);
                            result = id;
                        }
                    }
                }
            }
            Ok(Some(result))
        })
    }
}

#[derive(Default)]
pub struct GenericChildrenMigrationContext<'a> {
    pub clone_env: IrCloneEnv<'a>,
    source: Option<InstId>,
    destination: Option<InstId>,
    numbering: DeduplicateContext,
}

impl GenericChildrenMigrationContext<'_> {
    pub fn init(
        &mut self,
        module: &IrModule,
        source: Option<InstId>,
        destination: Option<InstId>,
        insert_before: Option<InstId>,
    ) -> Result<(), IrError> {
        if let Some(src) = source {
            let dst = destination.ok_or(IrError::InvalidInstruction)?;
            let src_block = module
                .children(src)?
                .next()
                .ok_or(IrError::InvalidControlFlow)?;
            let dst_block = module
                .children(dst)?
                .next()
                .ok_or(IrError::InvalidControlFlow)?;
            let parameters = module
                .block_params(src_block)?
                .zip(module.block_params(dst_block)?);
            if let Some(stop) = insert_before {
                let start = module.first_ordinary_inst(dst_block)?;
                for id in module
                    .children(dst_block)?
                    .skip_while(|&id| Some(id) != start)
                    .take_while(|&id| id != stop)
                {
                    self.numbering.seed(module, id)?;
                }
            }
            for (from, to) in parameters {
                self.clone_env.set_replacement(from, Some(to));
            }
            self.clone_env.set_replacement(src, Some(dst));
            self.clone_env.set_replacement(src_block, Some(dst_block));
        }
        self.source = source;
        self.destination = destination;
        Ok(())
    }

    pub fn deduplicate(
        &mut self,
        builder: &mut IrBuilder<'_>,
        value: Option<InstId>,
    ) -> Result<Option<InstId>, IrError> {
        let destination = self.destination;
        self.numbering.deduplicate(builder, value, |module, id| {
            let dst = destination.ok_or(IrError::InvalidInstruction)?;
            let block = module
                .children(dst)?
                .next()
                .ok_or(IrError::InvalidControlFlow)?;
            let inst = module.require(id)?;
            if inst.parent() != Some(block)
                || matches!(
                    inst.op(),
                    IrOp::Param
                        | IrOp::StructType
                        | IrOp::StructKey
                        | IrOp::InterfaceType
                        | IrOp::ClassType
                        | IrOp::Func
                        | IrOp::Generic
                        | IrOp::Expand
                )
            {
                return Ok(false);
            }
            let constant = module.match_through_attributed_type(Some(id), |op| {
                op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
            })?;
            Ok(constant.is_none() && !get_ir_op_info(inst.op()).is_hoistable())
        })
    }

    pub fn clone_inst(
        &mut self,
        builder: &mut IrBuilder<'_>,
        src: InstId,
    ) -> Result<Option<InstId>, IrError> {
        if self.source.is_none() || builder.module().find_outer_generic(Some(src))? != self.source {
            return Ok(Some(src));
        }
        builder.transact(|builder| {
            let cloned = clone_inst(&mut self.clone_env, builder, src)?;
            let result = self.deduplicate(builder, cloned)?;
            if let Some(new) = result
                && cloned != result
            {
                self.clone_env.set_replacement_in(builder, src, Some(new));
            }
            Ok(result)
        })
    }
}

pub fn is_first_block(module: &IrModule, inst: Option<InstId>) -> Result<bool, IrError> {
    let Some(block) =
        module.match_id_through_attributed_type(inst, |op| op.main_op() == IrOp::Block)?
    else {
        return Ok(false);
    };
    let Some(parent) = module.require(block)?.parent() else {
        return Ok(false);
    };
    Ok(module.children(parent)?.next() == Some(block))
}

/// Returns the hoisted generic and, when requested, the specialization that now
/// replaces the original value in the surrounding generic.
pub fn hoist_value_from_generic(
    builder: &mut IrBuilder<'_>,
    value: InstId,
    replace_existing_value: bool,
) -> Result<(InstId, Option<InstId>), IrError> {
    let module = builder.module();
    let Some(outer) = module
        .match_id_through_attributed_type(module.find_outer_generic(Some(value))?, |op| {
            op.main_op() == IrOp::Generic
        })?
    else {
        return Ok((value, None));
    };
    let block = module
        .children(outer)?
        .next()
        .ok_or(IrError::InvalidControlFlow)?;
    let mut prefix = Vec::new();
    for id in module.children(block)? {
        prefix.push(id);
        if id == value {
            break;
        }
    }
    if prefix.last() != Some(&value) {
        return Err(IrError::InvalidInstruction);
    }
    builder.transact(|builder| {
        builder.with_insert_location(InsertLocation::Before(outer), |builder| {
            let generic = builder.emit_generic()?;
            builder.set_insert_location(InsertLocation::AtEnd(generic));
            builder.emit_block()?;
            let mut env = IrCloneEnv::default();
            let mut result = None;
            for id in prefix {
                result = clone_inst(&mut env, builder, id)?;
            }
            let result = result.ok_or(IrError::InvalidInstruction)?;
            builder.emit_return_value(Some(result))?;
            let inst = builder.module().require(result)?;
            let ty = match inst.op() {
                IrOp::Func | IrOp::WitnessTable => match inst.full_type() {
                    Some(full_type) => Some(hoist_value_from_generic(builder, full_type, false)?.0),
                    None => None,
                },
                _ => Some(builder.get_type(IrOp::TypeKind, &[])?),
            };
            builder.set_use_exact(
                UseId {
                    user: generic,
                    slot: UseSlot::FullType,
                },
                ty,
            )?;
            let specialized = if replace_existing_value {
                builder.set_insert_location(InsertLocation::Before(value));
                let specialized = specialize_with_generic(builder, generic, outer)?;
                builder.replace_uses(value, specialized)?;
                builder.retire_siblings(&[value])?;
                Some(specialized)
            } else {
                None
            };
            crate::ir_dce::eliminate_dead_code_from(builder, generic, Default::default())?;
            Ok((generic, specialized))
        })
    })
}

/// The order is part of the IR header's DerivativeGroupMode definition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum DerivativeGroupMode {
    Quad,
    Linear,
}

pub fn infer_derivative_group_mode(
    module: &IrModule,
    entry: InstId,
) -> Result<DerivativeGroupMode, IrError> {
    if let Some(mode) = module.find_decoration_matching(entry, |op| {
        op.is_in(
            IrOp::FirstDerivativeGroupDecoration,
            IrOp::LastDerivativeGroupDecoration,
        )
    })? {
        return match module.require(mode)?.op() {
            IrOp::DerivativeGroupQuadDecoration => Ok(DerivativeGroupMode::Quad),
            IrOp::DerivativeGroupLinearDecoration => Ok(DerivativeGroupMode::Linear),
            _ => Err(IrError::InvalidInstruction),
        };
    }
    // A specialization default can change at pipeline creation.
    if let Some(threads) =
        module.find_decoration_matching(entry, |op| op.main_op() == IrOp::NumThreadsDecoration)?
        && matched_int_value(module, module.require(threads)?.operand(1))? == Some(1)
    {
        return Ok(DerivativeGroupMode::Linear);
    }
    Ok(DerivativeGroupMode::Quad)
}

fn default_thread_count(builder: &mut IrBuilder<'_>, count: InstId) -> Result<i64, IrError> {
    let module = builder.module();
    if let Some(value) = matched_int_value(module, Some(count))? {
        return Ok(value);
    }
    let one = if let Some(param) = module
        .match_id_through_attributed_type(Some(count), |op| op.main_op() == IrOp::GlobalParam)?
    {
        if let Some(decor) = module
            .find_decoration_matching(param, |op| op.main_op() == IrOp::DefaultValueDecoration)?
            && let Some(value) = matched_int_value(module, module.require(decor)?.operand(0))?
        {
            return Ok(value);
        }
        let ty = module.data_type(param)?.ok_or(IrError::InvalidPayload)?;
        builder.get_int_value(ty, 1)?
    } else {
        builder.get_default_int_value(1)?
    };
    builder.module().int_value(one)
}

pub fn verify_compute_derivative_group_modifiers(
    module: &mut IrModule,
    sink: &mut crate::diagnostic_sink::DiagnosticSink,
    error_loc: SourceLoc,
    quad: bool,
    linear: bool,
    threads: Option<InstId>,
) -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::rich_diagnostics::{DiagnosticValue, emit_generated};
    let Some(threads) = threads else {
        return Ok(());
    };
    let location = [("location", DiagnosticValue::Location(error_loc))];
    if quad && linear {
        emit_generated(
            sink,
            b"onlyOneOfDerivativeGroupLinearOrQuadCanBeSet",
            &location,
        )?;
    }
    let [x, y, z] = IrBuilder::new(module).transact(|builder| {
        let mut counts = [0; 3];
        for (axis, count) in counts.iter_mut().enumerate() {
            let operand = builder.module().require(threads)?.required_operand(axis)?;
            *count = default_thread_count(builder, operand)?;
        }
        Ok(counts)
    })?;
    if quad {
        if x % 2 != 0 || y % 2 != 0 {
            emit_generated(
                sink,
                b"derivativeGroupQuadMustBeMultiple2ForXyThreads",
                &location,
            )?;
        }
    } else if linear && x.wrapping_mul(y).wrapping_mul(z) % 4 != 0 {
        emit_generated(
            sink,
            b"derivativeGroupLinearMustBeMultiple4ForTotalThreadCount",
            &location,
        )?;
    }
    Ok(())
}

pub fn get_ir_vector_element_size(module: &IrModule, ty: InstId) -> Result<i32, IrError> {
    let ty = module.require(ty)?;
    if ty.op() != IrOp::VectorType {
        return Ok(1);
    }
    Ok(matched_int_value(module, ty.operand(1))?.ok_or(IrError::InvalidPayload)? as i32)
}

pub fn get_ir_vector_base_type(module: &IrModule, ty: InstId) -> Result<InstId, IrError> {
    let inst = module.require(ty)?;
    if inst.op() == IrOp::VectorType {
        inst.required_operand(0)
    } else {
        Ok(ty)
    }
}

pub fn get_element_type(
    builder: &mut IrBuilder<'_>,
    ty: InstId,
) -> Result<Option<InstId>, IrError> {
    let Some(ty) = builder.module().unwrap_attributed_type(Some(ty))? else {
        return Ok(None);
    };
    let inst = builder.module().require(ty)?;
    let op = inst.op().main_op();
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
        return Ok(inst.operand(0));
    }
    if op.is_in(IrOp::FirstBasicType, IrOp::LastBasicType) {
        return Ok(Some(ty));
    }
    if op == IrOp::MatrixType {
        // Keep the original column operand, which may be symbolic.
        let args = [inst.operand(0), inst.operand(2)];
        return builder.get_type(IrOp::VectorType, &args).map(Some);
    }
    Ok(None)
}

pub fn get_field_type(
    module: &IrModule,
    ty: InstId,
    key: InstId,
) -> Result<Option<InstId>, IrError> {
    let Some(ty) = module.unwrap_attributed_type(Some(ty))? else {
        return Ok(None);
    };
    if module.require(ty)?.op().main_op() == IrOp::StructType
        && let Some(field) = module.find_struct_field(ty, key)?
    {
        return Ok(module.require(field)?.operand(1));
    }
    Ok(None)
}

pub fn get_specialization_constant_id(module: &IrModule, param: InstId) -> Result<isize, IrError> {
    if let Some(layout) = find_var_layout(module, param)?
        && let Some(offset) = module.var_layout_find_offset_attr(
            layout,
            crate::ir::LayoutResourceKind::SpecializationConstant,
        )?
    {
        return Ok(module.var_offset_attr_values(offset)?.0 as isize);
    }
    Ok(0)
}

impl IrModule {
    pub fn is_spec_const_rate_type(&self, full_type: Option<InstId>) -> Result<bool, IrError> {
        let Some(qualified) = self.rate_qualified_type(full_type)? else {
            return Ok(false);
        };
        let rate = qualified.operands().next().ok_or(IrError::InvalidOperand)?;
        Ok(self
            .match_through_attributed_type(rate, |op| op.main_op() == IrOp::SpecConstRate)?
            .is_some())
    }

    /// Accept either fixed builder arguments or the values in an instruction's use list.
    pub fn can_operation_be_spec_const(
        &self,
        op: IrOp,
        result_type: Option<InstId>,
        mut operands: impl Iterator<Item = Option<InstId>>,
    ) -> Result<bool, IrError> {
        Ok(match op {
            IrOp::Add | IrOp::Sub | IrOp::Mul | IrOp::Div | IrOp::Neg => {
                !self.is_floating_type(result_type)?
            }
            IrOp::Eql
            | IrOp::Neq
            | IrOp::Leq
            | IrOp::Geq
            | IrOp::Less
            | IrOp::Greater
            | IrOp::And
            | IrOp::Or => {
                let (Some(Some(left)), Some(Some(right))) = (operands.next(), operands.next())
                else {
                    return Ok(false);
                };
                !self.is_floating_type(self.data_type(left)?)?
                    && !self.is_floating_type(self.data_type(right)?)?
            }
            IrOp::Not
            | IrOp::IRem
            | IrOp::Lsh
            | IrOp::Rsh
            | IrOp::BitAnd
            | IrOp::BitOr
            | IrOp::BitXor
            | IrOp::BitNot
            | IrOp::IntCast
            | IrOp::FloatCast
            | IrOp::Select => true,
            _ => false,
        })
    }

    pub fn should_have_spec_const_rate(
        &self,
        op: IrOp,
        result_type: InstId,
        operands: &[Option<InstId>],
    ) -> Result<bool, IrError> {
        if operands.is_empty() {
            return Ok(false);
        }
        let value_type = self.without_rate(Some(result_type))?;
        if !self.can_operation_be_spec_const(op, value_type, operands.iter().copied())? {
            return Ok(false);
        }
        let mut has_specialization_operand = false;
        for operand in operands {
            let Some(operand) = operand else {
                return Ok(false);
            };
            if self.has_spec_const_rate(*operand)? {
                has_specialization_operand = true;
            } else if self
                .match_through_attributed_type(Some(*operand), |op| {
                    op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
                })?
                .is_none()
            {
                return Ok(false);
            }
        }
        Ok(has_specialization_operand)
    }
}

pub fn maybe_add_rate_type(
    builder: &mut IrBuilder<'_>,
    qualified: Option<InstId>,
    old: InstId,
) -> Result<InstId, IrError> {
    if builder.module().rate_qualified_type(Some(old))?.is_some()
        || !builder.module().is_spec_const_rate_type(qualified)?
    {
        return Ok(old);
    }
    builder.ensure_spec_const_rate(old)
}

pub fn is_inst_hoistable(op: IrOp) -> bool {
    get_ir_op_info(op).is_hoistable()
}

pub fn is_signed_type(module: &IrModule, mut ty: InstId) -> Result<bool, IrError> {
    let mut visited = HashSet::new();
    loop {
        let inst = module.require(ty)?;
        match inst.op() {
            IrOp::VectorType | IrOp::MatrixType => {
                if !visited.insert(ty) {
                    return Err(IrError::CyclicDependency);
                }
                ty = inst.required_operand(0)?;
            }
            IrOp::FloatType
            | IrOp::DoubleType
            | IrOp::FloatE4M3Type
            | IrOp::FloatE5M2Type
            | IrOp::BFloat16Type
            | IrOp::IntType
            | IrOp::Int16Type
            | IrOp::Int64Type
            | IrOp::Int8Type => return Ok(true),
            _ => return Ok(false),
        }
    }
}

pub fn get_unsigned_type_from_signed_type(
    builder: &mut IrBuilder<'_>,
    ty: InstId,
) -> Result<InstId, IrError> {
    let module = builder.module();
    if !is_signed_type(module, ty)? {
        return Err(IrError::InvalidPayload);
    }
    let inst = module.require(ty)?;
    let op = inst.op();
    let mut operands = match op {
        IrOp::MatrixType => vec![None, inst.operand(1), inst.operand(2), inst.operand(3)],
        IrOp::VectorType => vec![None, inst.operand(1)],
        IrOp::IntType | IrOp::Int16Type | IrOp::Int64Type | IrOp::Int8Type => Vec::new(),
        _ => return Ok(ty),
    };
    let element =
        get_vector_or_coop_matrix_element_type(module, Some(ty))?.ok_or(IrError::InvalidPayload)?;
    let unsigned_op = crate::ir::opposite_sign_int_type_op(module.require(element)?.op())?;
    builder.transact(|builder| {
        let unsigned = builder.get_type(unsigned_op, &[])?;
        if operands.is_empty() {
            return Ok(unsigned);
        }
        operands[0] = Some(unsigned);
        builder.get_type(op, &operands)
    })
}

fn parent_block(module: &IrModule, inst: InstId) -> Result<Option<InstId>, IrError> {
    module.match_id_through_attributed_type(module.require(inst)?.parent(), |op| {
        op.main_op() == IrOp::Block
    })
}

pub fn get_loop_header_for_condition_block(
    module: &IrModule,
    block: InstId,
) -> Result<Option<InstId>, IrError> {
    for edge in module.uses(block)? {
        if let Some(id) = module
            .match_id_through_attributed_type(Some(edge.user), |op| op.main_op() == IrOp::Loop)?
            && module.require(id)?.operand(0) == Some(block)
        {
            return parent_block(module, id);
        }
    }
    Ok(None)
}

pub fn is_inst_available_at_block(
    module: &IrModule,
    dom: &DominatorTree,
    inst: InstId,
    block: InstId,
) -> Result<bool, IrError> {
    let Some(def) = parent_block(module, inst)? else {
        return Ok(true);
    };
    Ok(dom.dominates(def, block) || is_child_inst_of(module, block, def)?)
}

pub(crate) fn is_cpu_target_via_llvm(target: i32, emit_cpu_via_llvm: bool) -> bool {
    use crate::type_text_util::compile_target as t;
    matches!(target, t::HOST_LLVM_IR | t::SHADER_LLVM_IR | t::HOST_OBJECT_CODE)
        || (emit_cpu_via_llvm
            && matches!(
                target,
                t::OBJECT_CODE | t::HOST_HOST_CALLABLE | t::SHADER_HOST_CALLABLE
            ))
}

pub fn does_target_support_unrestricted_pointers(target: i32, emit_cpu_via_llvm: bool) -> bool {
    use crate::type_text_util::compile_target as t;
    ArtifactDesc::for_compile_target(target).is_cpu_like_target()
        || matches!(target, t::CUDA_SOURCE | t::CUDA_HEADER | t::PTX)
        || is_cpu_target_via_llvm(target, emit_cpu_via_llvm)
}

pub fn can_inst_be_stored(module: &IrModule, inst: InstId) -> Result<bool, IrError> {
    let Some(ty) = module.data_type(inst)? else {
        return Ok(false);
    };
    Ok(module
        .match_through_attributed_type(Some(ty), |op| {
            matches!(
                op.main_op(),
                IrOp::TypeType
                    | IrOp::WitnessTableType
                    | IrOp::TypeKind
                    | IrOp::GenericKind
                    | IrOp::FuncType
            )
        })?
        .is_none())
}

pub fn should_duplicate_inst_at_use_site(
    module: &IrModule,
    inst: InstId,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<bool, IrError> {
    if matches!(
        module.require(inst)?.op(),
        IrOp::CastDescriptorHandleToResource | IrOp::CastDynamicResource
    ) || !can_inst_be_stored(module, inst)?
    {
        return Ok(true);
    }
    let ty = module.data_type(inst)?;
    if !is_ptr_like_or_handle_type(module, ty)?
        || does_target_support_unrestricted_pointers(target, emit_cpu_via_llvm)
    {
        return Ok(false);
    }
    if let Some(pointer) = match_pointer_type(module, ty)?
        && module.pointer_type_address_and_layout(pointer)?.0 == AddressSpace::UserPointer as u64
    {
        return Ok(false);
    }
    Ok(true)
}

fn placement_for_uses(
    module: &IrModule,
    dom: &DominatorTree,
    loop_headers: &HashMap<InstId, InstId>,
    block: InstId,
    inst: InstId,
    is_var: bool,
) -> Result<InstId, IrError> {
    let mut common = block;
    for edge in module.uses(inst)? {
        let Some(user_block) = parent_block(module, edge.user)? else {
            continue;
        };
        while !dom.dominates(common, user_block) {
            common = dom
                .immediate_dominator(common)
                .ok_or(IrError::InvalidControlFlow)?;
        }
    }
    if common == block && !is_var {
        return Ok(common);
    }
    // A variable used after a normalized do-while loop must live before the loop.
    if let Some(&header) = loop_headers.get(&common) {
        let term = module.block_terminator(header)?;
        let on_break = module
            .match_through_attributed_type(term, |op| op.main_op() == IrOp::Loop)?
            .ok_or(IrError::InvalidControlFlow)?
            .required_operand(1)?;
        for edge in module.uses(inst)? {
            if let Some(parent) = module.require(edge.user)?.parent()
                && dom.dominates_inst(module, on_break, parent)?
            {
                return Ok(header);
            }
        }
    }
    Ok(common)
}

fn repair_def_use(
    builder: &mut IrBuilder<'_>,
    dom: &DominatorTree,
    block: InstId,
    inst: InstId,
    common: InstId,
    duplicate: bool,
) -> Result<bool, IrError> {
    let mut rerun = false;
    let temp = if duplicate {
        None
    } else {
        let terminator = builder
            .module()
            .block_terminator(common)?
            .ok_or(IrError::InvalidControlFlow)?;
        builder.set_insert_location(InsertLocation::Before(terminator));
        let ty = builder
            .module()
            .require(inst)?
            .full_type()
            .ok_or(IrError::InvalidPayload)?;
        Some(builder.emit_var(ty, None)?)
    };
    builder.traverse_uses(inst, |builder, edge| {
        let Some(user_block) = parent_block(builder.module(), edge.user)? else {
            return Ok(());
        };
        if dom.dominates(block, user_block) {
            return Ok(());
        }
        builder.set_insert_location(InsertLocation::Before(edge.user));
        if let Some(temp) = temp {
            let load = builder.emit_load(temp)?;
            builder.replace_operand(edge, Some(load))?;
        } else {
            let copy = clone_inst(&mut IrCloneEnv::default(), builder, inst)?
                .ok_or(IrError::InvalidInstruction)?;
            // A hoistable clone may be placed beside its operands. Repeating cannot fix that.
            if !is_inst_available_at_block(builder.module(), dom, copy, user_block)? {
                return Err(IrError::InvalidHoistScope);
            }
            builder.replace_operand(edge, Some(copy))?;
            for operand in builder.module().require(inst)?.operands() {
                if !is_inst_available_at_block(
                    builder.module(),
                    dom,
                    operand.ok_or(IrError::InvalidOperand)?,
                    user_block,
                )? {
                    rerun = true;
                    break;
                }
            }
        }
        Ok(())
    })?;
    if let Some(temp) = temp {
        builder.set_insert_location(InsertLocation::After(inst));
        builder.emit_store(temp, inst)?;
    }
    Ok(rerun)
}

/// Restore dominance after multi-level break lowering. The CFG itself stays fixed.
pub fn legalize_def_use(
    module: &mut IrModule,
    func: InstId,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    legalize_def_use_in_builder(&mut IrBuilder::new(module), func, target, emit_cpu_via_llvm)
}

pub(crate) fn legalize_def_use_in_builder(
    builder: &mut IrBuilder<'_>,
    func: InstId,
    target: i32,
    emit_cpu_via_llvm: bool,
) -> Result<(), IrError> {
    let module = builder.module();
    let Some(dom) = compute_dominator_tree(module, func)? else {
        return Ok(());
    };
    let blocks = module.children(func)?.collect::<Vec<_>>();
    let mut loop_headers = HashMap::new();
    for &block in &blocks {
        if let Some(header) = get_loop_header_for_condition_block(module, block)? {
            loop_headers.insert(block, header);
        }
    }
    builder.transact(|builder| {
        loop {
            let mut rerun = false;
            for &block in &blocks {
                let children = builder.module().children(block)?.collect::<Vec<_>>();
                for inst in children {
                    let module = builder.module();
                    if module.inst(inst).and_then(|node| node.parent()) != Some(block) {
                        continue;
                    }
                    let var = module.match_id_through_attributed_type(Some(inst), |op| {
                        op.main_op() == IrOp::Var
                    })?;
                    let common = placement_for_uses(
                        module,
                        &dom,
                        &loop_headers,
                        block,
                        inst,
                        var.is_some(),
                    )?;
                    if common == block {
                        continue;
                    }
                    if let Some(var) = var {
                        let term = module
                            .block_terminator(common)?
                            .ok_or(IrError::InvalidControlFlow)?;
                        builder.insert_with_undo(var, InsertLocation::Before(term))?;
                    } else {
                        let duplicate = should_duplicate_inst_at_use_site(
                            module,
                            inst,
                            target,
                            emit_cpu_via_llvm,
                        )?;
                        rerun |= repair_def_use(builder, &dom, block, inst, common, duplicate)?;
                    }
                }
            }
            if !rerun {
                return Ok(());
            }
        }
    })
}

pub(crate) fn linkage_decoration(module: &IrModule, id: InstId) -> Result<Option<InstId>, IrError> {
    module.find_decoration_matching(id, |op| {
        op.is_in(IrOp::FirstLinkageDecoration, IrOp::LastLinkageDecoration)
    })
}

pub(crate) fn linkage_name(module: &IrModule, decoration: InstId) -> Result<&[u8], IrError> {
    module.string_value(module.require(decoration)?.required_operand(0)?)
}

pub fn get_mangled_name(module: &IrModule, inst: InstId) -> Result<&[u8], IrError> {
    match linkage_decoration(module, inst)? {
        Some(decor) => linkage_name(module, decor),
        None => Ok(&[]),
    }
}

fn texture_base(module: &IrModule, ty: InstId) -> Result<&crate::ir::IrInst, IrError> {
    module
        .match_through_attributed_type(Some(ty), |op| {
            op.is_in(IrOp::FirstTextureTypeBase, IrOp::LastTextureTypeBase)
        })?
        .ok_or(IrError::InvalidPayload)
}

pub fn get_texture_type_from_combined_texture_sampler(
    module: &mut IrModule,
    ty: InstId,
) -> Result<InstId, IrError> {
    texture_from_combined_with_builder(&mut IrBuilder::new(module), ty)
}

pub(crate) fn texture_from_combined_with_builder(
    builder: &mut IrBuilder<'_>,
    ty: InstId,
) -> Result<InstId, IrError> {
    let module = builder.module();
    let source = texture_base(module, ty)?;
    let mut args = [None; crate::type_system_shared::TEXTURE_FORMAT_PARAMETER_INDEX as usize + 1];
    if source.operands().len() < args.len() {
        return Err(IrError::InvalidOperand);
    }
    for (dst, value) in args.iter_mut().zip(source.operands()) {
        *dst = value;
    }
    builder.with_insert_location(InsertLocation::Before(ty), |builder| {
        builder.transact(|builder| {
            args[TEXTURE_IS_COMBINED_PARAMETER_INDEX as usize] =
                Some(builder.get_default_int_value(0)?);
            builder.get_type(IrOp::TextureType, &args)
        })
    })
}

pub fn get_sampler_type_from_combined_texture_sampler(
    module: &mut IrModule,
    ty: InstId,
) -> Result<InstId, IrError> {
    sampler_from_combined_with_builder(&mut IrBuilder::new(module), ty)
}

pub(crate) fn sampler_from_combined_with_builder(
    builder: &mut IrBuilder<'_>,
    ty: InstId,
) -> Result<InstId, IrError> {
    let module = builder.module();
    let source = texture_base(module, ty)?;
    let shadow = source.required_operand(TEXTURE_IS_SHADOW_PARAMETER_INDEX as usize)?;
    let op = if module.int_value(shadow)? != 0 {
        IrOp::SamplerComparisonStateType
    } else {
        IrOp::SamplerStateType
    };
    builder.with_insert_location(InsertLocation::Before(ty), |builder| {
        builder.get_type(op, &[])
    })
}

pub fn emit_pack_like(
    module: &mut IrModule,
    old: InstId,
    elements: &[Option<InstId>],
) -> Result<Option<InstId>, IrError> {
    emit_pack_like_in_builder(&mut IrBuilder::new(module), old, elements)
}

pub(crate) fn emit_pack_like_in_builder(
    builder: &mut IrBuilder<'_>,
    old: InstId,
    elements: &[Option<InstId>],
) -> Result<Option<InstId>, IrError> {
    let module = builder.module();
    let Some(ty) =
        module.match_id_through_attributed_type(module.data_type(old)?, is_ir_type_op)?
    else {
        return Ok(None);
    };
    let location = module.require(old)?.source_loc;
    let tuple = module.require(ty)?.op() == IrOp::TupleType;
    builder.with_insert_location(InsertLocation::Before(old), |builder| {
        builder.with_source_loc(location, |builder| {
            if tuple {
                builder.emit_make_tuple(Some(ty), elements).map(Some)
            } else {
                builder.emit_make_value_pack(Some(ty), elements).map(Some)
            }
        })
    })
}

/// Wire values from ast/slang-ast-support-types.h. Preserve unrecognized u32 values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KnownBuiltinDeclName(pub u32);

#[allow(non_upper_case_globals)]
impl KnownBuiltinDeclName {
    pub const GeometryStreamAppend: Self = Self(0);
    pub const GeometryStreamRestart: Self = Self(1);
    pub const GetAttributeAtVertex: Self = Self(2);
    pub const DispatchMesh: Self = Self(3);
    pub const saturated_cooperation: Self = Self(4);
    pub const saturated_cooperation_using: Self = Self(5);
    pub const IDifferentiable: Self = Self(6);
    pub const IDifferentiablePtr: Self = Self(7);
    pub const IForwardDifferentiable: Self = Self(8);
    pub const IBackwardDifferentiable: Self = Self(9);
    pub const IBwdCallable: Self = Self(10);
    pub const NullDifferential: Self = Self(11);
    pub const OperatorAddressOf: Self = Self(12);
    pub const WaveIsFirstLane: Self = Self(13);
    pub const WaveReadLaneFirst: Self = Self(14);
    pub const CallShader: Self = Self(15);
    pub const ReportHit: Self = Self(16);
    pub const RayTracingClosestHitInput: Self = Self(17);
    pub const RayTracingAnyHitInput: Self = Self(18);
    pub const RayTracingIntersectionInput: Self = Self(19);
    pub const RayTracingMissInput: Self = Self(20);
    pub const RayTracingCallableInput: Self = Self(21);
    pub const RayTracingProgramHitGroups: Self = Self(22);
    pub const RayTracingProgramMissShaders: Self = Self(23);
    pub const RayTracingProgramCallableShaders: Self = Self(24);
    pub const COUNT: Self = Self(25);
}

impl IrBuilder<'_> {
    pub fn add_known_builtin_decoration(
        &mut self,
        target: InstId,
        name: KnownBuiltinDeclName,
    ) -> Result<InstId, IrError> {
        self.transact(|builder| {
            let operand = builder.get_default_int_value(i64::from(name.0))?;
            builder.add_decoration(target, IrOp::KnownBuiltinDecoration, &[Some(operand)])
        })
    }
}

pub fn get_builtin_func_enum(
    module: &IrModule,
    callee: InstId,
) -> Result<KnownBuiltinDeclName, IrError> {
    let resolved = module
        .get_resolved_inst_for_decorations(Some(callee), false)?
        .ok_or(IrError::InvalidInstruction)?;
    let Some(decor) = module
        .find_decoration_matching(resolved, |op| op.main_op() == IrOp::KnownBuiltinDecoration)?
    else {
        return Ok(KnownBuiltinDeclName::COUNT);
    };
    Ok(KnownBuiltinDeclName(
        module.int_value(module.require(decor)?.required_operand(0)?)? as u32,
    ))
}

/// The legacy string API exposes only the names through WaveReadLaneFirst.
pub fn get_builtin_func_name(module: &IrModule, callee: InstId) -> Result<&'static [u8], IrError> {
    use KnownBuiltinDeclName as Name;
    Ok(match get_builtin_func_enum(module, callee)? {
        Name::GeometryStreamAppend => b"GeometryStreamAppend",
        Name::GeometryStreamRestart => b"GeometryStreamRestart",
        Name::GetAttributeAtVertex => b"GetAttributeAtVertex",
        Name::DispatchMesh => b"DispatchMesh",
        Name::saturated_cooperation => b"saturated_cooperation",
        Name::saturated_cooperation_using => b"saturated_cooperation_using",
        Name::IDifferentiable => b"IDifferentiable",
        Name::IDifferentiablePtr => b"IDifferentiablePtr",
        Name::IForwardDifferentiable => b"IForwardDifferentiable",
        Name::IBackwardDifferentiable => b"IBackwardDifferentiable",
        Name::IBwdCallable => b"IBwdCallable",
        Name::NullDifferential => b"NullDifferential",
        Name::OperatorAddressOf => b"OperatorAddressOf",
        Name::WaveIsFirstLane => b"WaveIsFirstLane",
        Name::WaveReadLaneFirst => b"WaveReadLaneFirst",
        _ => b"",
    })
}

/// Accept a builder argument slice or an existing instruction's operands. Only
/// unpack a struct if it is the entire variadic tail, and only unpack one layer.
pub fn collect_flattened_variadic_operands(
    module: &IrModule,
    operands: impl ExactSizeIterator<Item = Option<InstId>>,
    first: usize,
    out: &mut impl Extend<Option<InstId>>,
) -> Result<(), IrError> {
    if first > operands.len() {
        return Err(IrError::InvalidOperand);
    }
    let mut tail = operands.skip(first);
    if tail.len() == 1 {
        let arg = tail.next().unwrap();
        if let Some(structure) =
            module.match_through_attributed_type(arg, |op| op.main_op() == IrOp::MakeStruct)?
        {
            out.extend(structure.operands());
        } else {
            out.extend([arg]);
        }
    } else {
        out.extend(tail);
    }
    Ok(())
}

pub fn is_scalar_integer_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(get_type_style(module.require(ty)?.op()) == IrOp::IntType)
}

/// The caller must already have established that this is an integer index.
pub fn is_non_uniform_index_arithmetic_op(op: IrOp) -> bool {
    matches!(
        op,
        IrOp::Add
            | IrOp::Sub
            | IrOp::Mul
            | IrOp::Div
            | IrOp::IRem
            | IrOp::Lsh
            | IrOp::Rsh
            | IrOp::BitAnd
            | IrOp::BitOr
            | IrOp::BitXor
            | IrOp::BitNot
            | IrOp::Neg
    )
}

pub fn is_generic_param(module: &IrModule, param: InstId) -> Result<bool, IrError> {
    let mut parent = module.require(param)?.parent();
    if let Some(block) =
        module.match_through_attributed_type(parent, |op| op.main_op() == IrOp::Block)?
    {
        parent = block.parent();
    }
    Ok(module
        .match_through_attributed_type(parent, |op| op.main_op() == IrOp::Generic)?
        .is_some())
}

/// Follow each live next link after the visitor has finished editing the block.
pub fn over_all_blocks<'a>(
    builder: &mut IrBuilder<'a>,
    mut visit: impl FnMut(&mut IrBuilder<'a>, InstId) -> Result<(), IrError>,
) -> Result<(), IrError> {
    let mut global = builder.module().children(builder.module().root())?.next();
    while let Some(id) = global {
        if let Some(code) = builder
            .module()
            .match_id_through_attributed_type(Some(id), |op| {
                op.is_in(
                    IrOp::FirstGlobalValueWithCode,
                    IrOp::LastGlobalValueWithCode,
                )
            })?
        {
            let mut current = builder.module().children(code)?.next();
            while let Some(block) = current {
                visit(builder, block)?;
                current = builder.module().require(block)?.next();
            }
        }
        global = builder.module().require(id)?.next();
    }
    Ok(())
}

pub fn is_composite_type(module: &IrModule, ty: InstId) -> Result<bool, IrError> {
    Ok(matches!(
        module.require(ty)?.op(),
        IrOp::StructType | IrOp::ArrayType | IrOp::UnsizedArrayType
    ))
}

pub fn is_use_base_addr_operand(edge: UseId, user: InstId) -> bool {
    edge.user == user && edge.slot == UseSlot::Operand(0)
}
