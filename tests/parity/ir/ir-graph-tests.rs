// IR graph regressions for Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{ir::*, ir_insts_info::IrOp};

#[test]
fn immutable_address_space_is_checked_before_the_access_qualifier() {
    use crate::{ir_util::is_pointer_to_immutable_location, type_system_shared::AddressSpace};

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let unsigned = builder.get_type(IrOp::UInt64Type, &[]).unwrap();
    let uniform = builder
        .get_int_value(unsigned, AddressSpace::Uniform as i64)
        .unwrap();

    let partial_pointer = module.allocate_inst(IrOp::PtrType, 3).unwrap();
    for (index, value) in [Some(integer), None, Some(uniform)].into_iter().enumerate() {
        module
            .init_use(
                UseId {
                    user: partial_pointer,
                    slot: UseSlot::Operand(index as u32),
                },
                value,
            )
            .unwrap();
    }
    let pointer = module.allocate_inst(IrOp::Poison, 0).unwrap();
    module
        .init_use(
            UseId {
                user: pointer,
                slot: UseSlot::FullType,
            },
            Some(partial_pointer),
        )
        .unwrap();
    assert_eq!(is_pointer_to_immutable_location(&module, pointer), Ok(true));
}

#[test]
fn empty_struct_with_a_cleared_field_type_is_not_empty_during_dce() {
    use crate::ir_util::{is_empty_type, is_struct_empty};

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let structure = builder.create_struct_type().unwrap();
    let key = builder.create_struct_key().unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let field = builder
        .create_struct_field(Some(structure), key, void)
        .unwrap();
    assert_eq!(is_struct_empty(&module, Some(structure)), Ok(true));
    module.set_operand(field, 1, None).unwrap();
    assert_eq!(is_struct_empty(&module, Some(structure)), Ok(false));
    assert_eq!(
        is_empty_type(&module, structure),
        Err(IrError::InvalidPayload)
    );
}

#[test]
fn interface_requirement_dictionary_replaces_the_value_in_its_original_slot() {
    use crate::ir_util::build_interface_requirement_dict;

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let first_key = builder.create_struct_key().unwrap();
    let second_key = builder.create_struct_key().unwrap();
    let [zero, one, two] = [0, 1, 2].map(|value| builder.get_default_int_value(value).unwrap());
    let first = builder
        .create_interface_requirement_entry(first_key, Some(zero))
        .unwrap();
    let second = builder
        .create_interface_requirement_entry(second_key, Some(one))
        .unwrap();
    let replacement = builder
        .create_interface_requirement_entry(first_key, Some(two))
        .unwrap();
    let interface = builder
        .create_interface_type(&[first, second, replacement].map(Some))
        .unwrap();
    let entries = build_interface_requirement_dict(&module, interface).unwrap();
    assert_eq!(
        entries.into_iter().collect::<Vec<_>>(),
        [(Some(first_key), Some(two)), (Some(second_key), Some(one))]
    );
}

#[test]
fn wrapped_function_attribute_is_matched_and_excluded_from_parameter_slots() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let four = builder.get_default_int_value(4).unwrap();
    let attr = builder.get_attr(IrOp::AlignedAttr, &[Some(four)]).unwrap();
    let wrapped = builder.get_attributed_type(attr, &[]).unwrap();
    let signature = builder
        .get_func_type(void, &[integer], Some(wrapped))
        .unwrap();
    assert_eq!(module.function_type_attribute(signature), Ok(Some(attr)));
    assert_eq!(
        module
            .function_type_params(signature)
            .unwrap()
            .collect::<Vec<_>>(),
        [Some(integer)]
    );
}

#[test]
fn batch_phi_argument_removal_leaves_earlier_branches_intact_on_error() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let caller = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = builder.emit_block().unwrap();
    let late = builder.emit_block().unwrap();
    let merge = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let value = builder.get_default_int_value(2).unwrap();
    let branch = builder.emit_branch(merge, &[Some(value)]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(late));
    let malformed = builder.emit_branch(merge, &[]).unwrap();
    assert_eq!(
        module.remove_branch_argument_from(&[branch, branch], 0),
        Err(IrError::InvalidControlFlow)
    );
    assert_eq!(
        module.remove_branch_argument_from(&[branch, malformed], 0),
        Err(IrError::InvalidOperand)
    );
    assert_eq!(
        module.branch_arguments(branch).unwrap().collect::<Vec<_>>(),
        [Some(value)]
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_address_aliasing_and_chain_order() {
    let probe = std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = std::process::Command::new(probe)
        .arg("address-aliasing")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, b"alias\t0\t1\t1\nchain\t1\t1\t1\n");
    root_address_collects_keys_and_full_types_in_root_first_order();
}

#[test]
fn root_address_collects_keys_and_full_types_in_root_first_order() {
    use crate::ir_util::{
        can_addresses_potentially_alias, get_root_addr, get_root_addr_with_access_chain,
    };

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let caller = builder.create_func().unwrap();
    let key = builder.create_struct_key().unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let zero = builder.get_default_int_value(0).unwrap();
    let one = builder.get_default_int_value(1).unwrap();
    let two = builder.get_default_int_value(2).unwrap();
    let inner = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(two), None)
        .unwrap();
    let outer = builder
        .get_array_type_base(IrOp::ArrayType, inner, Some(two), None)
        .unwrap();
    let structure = builder.create_struct_type().unwrap();
    builder
        .create_struct_field(Some(structure), key, outer)
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let variable = builder.emit_var(structure, None).unwrap();
    let field = builder.emit_field_address(variable, key).unwrap();
    let element = builder.emit_element_address(field, zero).unwrap();
    let other_element = builder.emit_element_address(field, one).unwrap();
    let last = builder.emit_element_address(element, one).unwrap();
    let same_prefix = builder.emit_element_address(element, zero).unwrap();
    let other_prefix = builder.emit_element_address(other_element, one).unwrap();
    let field_ptr = builder
        .module()
        .require(field)
        .unwrap()
        .full_type()
        .unwrap();
    let element_ptr = builder
        .module()
        .require(element)
        .unwrap()
        .full_type()
        .unwrap();
    let last_ptr = builder.module().require(last).unwrap().full_type().unwrap();
    let rate = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let qualified_ptr = builder.get_rate_qualified_type(rate, last_ptr).unwrap();
    builder
        .module_mut()
        .set_full_type(last, Some(qualified_ptr))
        .unwrap();

    assert_eq!(
        can_addresses_potentially_alias(&module, None, caller, last, other_prefix),
        Ok(false)
    );
    assert_eq!(
        can_addresses_potentially_alias(&module, None, caller, last, same_prefix),
        Ok(true)
    );
    assert_eq!(
        can_addresses_potentially_alias(&module, None, caller, last, field),
        Ok(true)
    );

    assert_eq!(get_root_addr(&module, last), Ok(variable));
    let mut keys = vec![Some(variable), None];
    let mut types = vec![None, Some(integer)];
    assert_eq!(
        get_root_addr_with_access_chain(&module, last, &mut keys, Some(&mut types)),
        Ok(variable)
    );
    assert_eq!(
        keys,
        [Some(key), Some(zero), Some(one), None, Some(variable)]
    );
    assert_eq!(
        types,
        [
            Some(field_ptr),
            Some(element_ptr),
            Some(qualified_ptr),
            Some(integer),
            None
        ]
    );

    module.set_operand(field, 0, Some(last)).unwrap();
    let original_keys = keys.clone();
    let original_types = types.clone();
    assert_eq!(
        get_root_addr_with_access_chain(&module, last, &mut keys, Some(&mut types)),
        Err(IrError::CyclicDependency)
    );
    assert_eq!(keys, original_keys);
    assert_eq!(types, original_types);
}

#[test]
fn address_aliasing_distinguishes_cpu_user_pointers_and_loaded_buffer_roots() {
    use crate::{
        ir_util::{can_addresses_potentially_alias, get_root_addr, get_root_buffer_or_addr},
        type_system_shared::{AccessQualifier, AddressSpace},
        type_text_util::compile_target,
    };

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let caller = builder.create_func().unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let buffer_type = builder
        .get_type(IrOp::HLSLRWStructuredBufferType, &[Some(integer)])
        .unwrap();
    let buffer_ptr = builder
        .get_pointer_type(
            IrOp::PtrType,
            buffer_type,
            AccessQualifier::ReadWrite,
            AddressSpace::Generic,
            None,
        )
        .unwrap();
    let global = builder.create_global_param(Some(buffer_ptr)).unwrap();
    let user_ptr = builder
        .get_pointer_type(
            IrOp::PtrType,
            integer,
            AccessQualifier::ReadWrite,
            AddressSpace::UserPointer,
            None,
        )
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let variable = builder.emit_var(integer, None).unwrap();
    let pointer_val = builder.get_poison(user_ptr).unwrap();
    let handle = builder.emit_load(global).unwrap();
    let zero = builder.get_default_int_value(0).unwrap();
    let one = builder.get_default_int_value(1).unwrap();
    let first = builder
        .emit_rw_structured_buffer_get_element_ptr(handle, zero)
        .unwrap();
    let second = builder
        .emit_rw_structured_buffer_get_element_ptr(handle, one)
        .unwrap();

    assert_eq!(get_root_addr(&module, first), Ok(first));
    assert_eq!(get_root_buffer_or_addr(&module, first), Ok(global));
    assert_eq!(get_root_buffer_or_addr(&module, second), Ok(global));
    assert_eq!(
        can_addresses_potentially_alias(&module, None, caller, first, second),
        Ok(true)
    );
    assert_eq!(
        can_addresses_potentially_alias(&module, None, caller, variable, pointer_val),
        Ok(true)
    );
    assert_eq!(
        can_addresses_potentially_alias(
            &module,
            Some(compile_target::CPP_SOURCE),
            caller,
            variable,
            pointer_val
        ),
        Ok(true)
    );
    assert_eq!(
        can_addresses_potentially_alias(
            &module,
            Some(compile_target::SPIRV),
            caller,
            pointer_val,
            variable
        ),
        Ok(false)
    );
}

#[test]
fn constexpr_retyping_keeps_numbering_and_value_type_peels_interleaved_wrappers() {
    use crate::ir_util::is_value_type;

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let ty = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_default_int_value(1).unwrap();
    let two = builder.get_default_int_value(2).unwrap();
    let add = builder.emit_constexpr_add(ty, one, two).unwrap();
    assert_eq!(builder.module().canonical_value(add), Ok(Some(add)));
    builder.mark_const_expr(add).unwrap();
    assert_eq!(builder.module().canonical_value(add), Ok(Some(add)));
    assert_ne!(builder.emit_constexpr_add(ty, one, two).unwrap(), add);

    let qualified = builder.module().inst(add).unwrap().full_type().unwrap();
    let attributed = builder.get_attributed_type(qualified, &[]).unwrap();
    let rate = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let wrapped = builder.get_rate_qualified_type(rate, attributed).unwrap();
    assert_eq!(
        builder.module().unwrap_attributed_type(Some(wrapped)),
        Ok(Some(ty))
    );
    assert_eq!(is_value_type(builder.module(), Some(wrapped)), Ok(true));
}

#[test]
fn callee_effect_cache_is_per_pass_and_checks_associated_derivatives() {
    use crate::{
        ir_util::{
            CalleeSideEffectCache, does_callee_have_side_effect,
            is_read_none_callee_and_all_derivatives,
        },
        type_system_shared::AnnotationKind,
    };

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let primary = builder.create_func().unwrap();
    let associated = builder.create_func().unwrap();
    builder
        .add_decoration(primary, IrOp::ReadNoneDecoration, &[])
        .unwrap();
    builder
        .add_annotation(primary, AnnotationKind::ForwardDerivative, associated)
        .unwrap();
    let mut cache = CalleeSideEffectCache::new();
    assert_eq!(
        does_callee_have_side_effect(builder.module(), Some(primary), Some(&mut cache)),
        Ok(true)
    );
    assert_eq!(
        is_read_none_callee_and_all_derivatives(builder.module_mut(), Some(primary)),
        Ok(false)
    );
    builder
        .add_decoration(associated, IrOp::ReadNoneDecoration, &[])
        .unwrap();
    assert_eq!(
        does_callee_have_side_effect(builder.module(), Some(primary), Some(&mut cache)),
        Ok(true)
    );
    cache.clear();
    assert_eq!(
        does_callee_have_side_effect(builder.module(), Some(primary), Some(&mut cache)),
        Ok(false)
    );
    assert_eq!(
        is_read_none_callee_and_all_derivatives(builder.module_mut(), Some(primary)),
        Ok(true)
    );
}

#[test]
fn ir_dump_uses_native_spirv_words_and_distinguishes_downstream_results() {
    use crate::type_text_util::compile_target;

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let word = 0x0723_0203u32;
    let mut binary = word.to_ne_bytes().to_vec();
    binary.push(0x7f);
    builder
        .emit_embedded_downstream_ir(compile_target::SPIRV, &binary)
        .unwrap();
    builder
        .emit_embedded_downstream_ir(compile_target::DXBC, &[])
        .unwrap();
    let raw = builder.get_string_value(b"a\0b").unwrap();

    let format = |inputs: IrDumpInputs<'_>| {
        module
            .get_slang_ir_assembly(IrDumpOptions::default(), inputs)
            .unwrap()
    };
    assert_eq!(format(IrDumpInputs::default()), b"EmbeddedDownstreamIR(6 : Int, <unavailable disassembler>)\nEmbeddedDownstreamIR(8 : Int, <binary blob>)\n");
    let failed = |words: &[u32]| {
        assert_eq!(words, &[word]);
        None
    };
    assert_eq!(format(IrDumpInputs { disassemble_spirv: Some(&failed), ..IrDumpInputs::default() }),
        b"EmbeddedDownstreamIR(6 : Int, <disassembly failed>)\nEmbeddedDownstreamIR(8 : Int, <binary blob>)\n");
    let disassemble = |words: &[u32]| {
        assert_eq!(words, &[word]);
        Some(b"OpNop\n".to_vec())
    };
    assert_eq!(
        format(IrDumpInputs {
            disassemble_spirv: Some(&disassemble),
            ..IrDumpInputs::default()
        }),
        b"EmbeddedDownstreamIR(6 : Int, \nOpNop\n)\nEmbeddedDownstreamIR(8 : Int, <binary blob>)\n"
    );
    assert_eq!(module.dump_inst_to_string(raw).unwrap(), b"a\0b");
    let mut output = Vec::new();
    module.dump_inst_to_writer(raw, &mut output).unwrap();
    assert_eq!(output, b"a\n");
}

#[test]
fn layout_import_rolls_back_and_array_unwrap_preserves_raw_operand_identity() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut ir = IrBuilder::new(&mut module);
    ir.set_insert_location(InsertLocation::AtEnd(root));
    let uniform = ir
        .get_type_size_attr(LayoutResourceKind::Uniform, LayoutSize::from_raw(4))
        .unwrap();
    let invalid = ir
        .get_type_size_attr(LayoutResourceKind::from_raw(25), LayoutSize::ZERO)
        .unwrap();
    let malformed = ir
        .get_type_layout(IrOp::TypeLayoutBase, &[Some(uniform), Some(invalid)])
        .unwrap();
    let mut builder = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    assert_eq!(
        builder.add_resource_usage_from(ir.module(), malformed),
        Err(IrError::InvalidPayload)
    );
    builder
        .add_resource_usage(LayoutResourceKind::Uniform, LayoutSize::from_raw(1))
        .unwrap();
    let clean = builder.build(&mut ir).unwrap();
    assert_eq!(
        ir.module().type_layout_size_in_bytes(clean),
        Ok(LayoutSize::from_raw(1))
    );

    let wrapped = ir.get_attributed_type(clean, &[]).unwrap();
    let array = TypeLayoutBuilder::new(TypeLayoutShape::Array(wrapped))
        .build(&mut ir)
        .unwrap();
    let var = VarLayoutBuilder::new(wrapped).build(&mut ir).unwrap();
    assert_eq!(ir.module().type_layout_unwrap_array(array), Ok(wrapped));
    assert_eq!(ir.module().var_layout_type(var), Ok(wrapped));
    assert_eq!(
        ir.module().array_type_layout_element_stride_in_bytes(array),
        Ok(LayoutSize::ZERO)
    );
}

#[test]
fn inline_assembly_and_managed_pointer_builders_check_input_shape() {
    let mut module = IrModule::new();
    let root = module.root();
    let empty_com = create(&mut module, root, IrOp::ComPtrType, None, &[]);
    let empty_buffer = create(
        &mut module,
        root,
        IrOp::HLSLRWStructuredBufferType,
        None,
        &[],
    );
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let instance = builder.create_global_param(Some(empty_com)).unwrap();
    let buffer = builder.create_global_param(Some(empty_buffer)).unwrap();
    let index = builder.get_default_int_value(0).unwrap();
    assert_eq!(
        builder.emit_get_native_ptr(instance),
        Err(IrError::InvalidOperand)
    );
    assert_eq!(
        builder.emit_rw_structured_buffer_get_element_ptr(buffer, index),
        Err(IrError::InvalidOperand)
    );
    assert_eq!(
        builder.emit_spirv_asm_operand_literal(index),
        Err(IrError::InvalidInstruction)
    );
    assert_eq!(
        builder.create_spirv_asm_operand_inst(index),
        Err(IrError::InvalidInstruction)
    );
}

#[test]
fn dominator_cache_handles_empty_functions_and_invalidates_retired_code() {
    use std::sync::Arc;

    let mut module = IrModule::new();
    let root = module.root();
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    assert!(
        module
            .find_or_create_dominator_tree(function)
            .unwrap()
            .is_none()
    );
    let entry = {
        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(function));
        let entry = builder.emit_block().unwrap();
        builder.emit_return().unwrap();
        entry
    };
    assert!(
        module
            .find_or_create_dominator_tree(function)
            .unwrap()
            .is_none()
    );
    module.invalidate_analysis_for_inst(function);

    let original = module
        .find_or_create_dominator_tree(function)
        .unwrap()
        .unwrap();
    assert_eq!(original.code(), function);
    assert!(!original.is_unreachable(entry));
    let cached = module.find_dominator_tree(function).unwrap();
    assert!(Arc::ptr_eq(&original, &cached));

    let wrapper = create(&mut module, root, IrOp::AttributedType, None, &[function]);
    assert_eq!(module.retire_subtree(function), Err(IrError::LiveUse));
    assert!(Arc::ptr_eq(
        &original,
        &module.find_dominator_tree(function).unwrap()
    ));
    module.retire_subtree(wrapper).unwrap();
    assert!(module.find_dominator_tree(function).is_none());
    let rebuilt = module
        .find_or_create_dominator_tree(function)
        .unwrap()
        .unwrap();
    assert!(!Arc::ptr_eq(&original, &rebuilt));

    module.invalidate_all_analysis();
    assert!(module.find_dominator_tree(function).is_none());
    module.find_or_create_dominator_tree(function).unwrap();
    module.retire_subtree(function).unwrap();
    assert!(module.find_dominator_tree(function).is_none());
    assert_eq!(
        module.find_or_create_dominator_tree(function).unwrap_err(),
        IrError::InvalidInstruction
    );
}

fn create(
    module: &mut IrModule,
    parent: InstId,
    op: IrOp,
    ty: Option<InstId>,
    operands: &[InstId],
) -> InstId {
    let id = module.allocate_inst(op, operands.len() as u32).unwrap();
    module.insert(id, InsertLocation::AtEnd(parent)).unwrap();
    module.set_full_type(id, ty).unwrap();
    for (index, &value) in operands.iter().enumerate() {
        module
            .init_use(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(index as u32),
                },
                Some(value),
            )
            .unwrap();
    }
    id
}

#[test]
fn replacement_prepends_a_whole_use_chain_and_follows_both_numbering_maps() {
    let mut module = IrModule::new();
    let root = module.root();
    let original = create(&mut module, root, IrOp::IntType, None, &[]);
    let replacement = create(&mut module, root, IrOp::UIntType, None, &[]);
    let original_ptr = create(&mut module, root, IrOp::NativePtrType, None, &[original]);
    let canonical_ptr = create(&mut module, root, IrOp::NativePtrType, None, &[replacement]);
    module.add_global_numbering_entry(original_ptr).unwrap();
    module.add_global_numbering_entry(canonical_ptr).unwrap();
    let original_lit = create(&mut module, root, IrOp::IntLit, Some(original), &[]);
    let canonical_lit = create(&mut module, root, IrOp::IntLit, Some(replacement), &[]);
    for literal in [original_lit, canonical_lit] {
        module
            .set_payload(literal, InstPayload::Integer(19))
            .unwrap();
        module.add_constant_entry(literal).unwrap();
    }
    let global = create(
        &mut module,
        root,
        IrOp::GlobalConstant,
        Some(original),
        &[original_lit],
    );
    let parameter = create(
        &mut module,
        root,
        IrOp::GlobalParam,
        Some(original_ptr),
        &[],
    );
    create(&mut module, root, IrOp::GlobalParam, Some(replacement), &[]);
    let expected_use_order = module
        .uses(original)
        .unwrap()
        .chain(module.uses(replacement).unwrap())
        .collect::<Vec<_>>();

    module.replace_uses(original, replacement).unwrap();

    assert_eq!(module.uses(original).unwrap().count(), 0);
    assert_eq!(
        module.uses(replacement).unwrap().collect::<Vec<_>>(),
        expected_use_order
    );
    assert_eq!(
        module.inst(parameter).unwrap().full_type(),
        Some(canonical_ptr)
    );
    assert_eq!(module.inst(global).unwrap().full_type(), Some(replacement));
    assert_eq!(module.inst(global).unwrap().operand(0), Some(canonical_lit));
    assert_eq!(
        module.deduplication.replacement(original_ptr),
        Some(canonical_ptr)
    );
    assert_eq!(
        module.canonical_value(original_ptr),
        Ok(Some(canonical_ptr))
    );
    assert_eq!(
        module.canonical_value(original_lit),
        Ok(Some(canonical_lit))
    );
    assert_eq!(
        module.set_payload(canonical_lit, InstPayload::Integer(20)),
        Err(IrError::RegisteredValue)
    );
    assert_eq!(
        module.set_full_type(canonical_ptr, Some(replacement)),
        Err(IrError::RegisteredValue)
    );
}

#[test]
fn replacement_rebuilds_a_set_whose_elements_collapse_to_one() {
    let mut module = IrModule::new();
    let root = module.root();
    let first = create(&mut module, root, IrOp::IntType, None, &[]);
    let second = create(&mut module, root, IrOp::UIntType, None, &[]);
    module.unique_id(second).unwrap();
    module.unique_id(first).unwrap();
    let set = module.get_set(IrOp::TypeSet, [first, second]).unwrap();
    assert_eq!(
        module.inst(set).unwrap().operands().collect::<Vec<_>>(),
        [Some(second), Some(first)]
    );
    assert_eq!(
        module.get_set_from_sorted_elements(IrOp::TypeSet, &[second, first]),
        Ok(set)
    );
    let singleton = module.get_set(IrOp::TypeSet, [second]).unwrap();
    let tag = create(&mut module, root, IrOp::SetTagType, None, &[set]);
    module.add_global_numbering_entry(tag).unwrap();
    module.replace_uses(first, second).unwrap();
    assert!(module.inst(set).is_none());
    assert_eq!(module.inst(tag).unwrap().operand(0), Some(singleton));
    assert_eq!(module.canonical_value(tag), Ok(Some(tag)));
}

#[test]
fn replacement_preserves_the_leading_parameter_of_a_generic_block() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let block = create(&mut module, generic, IrOp::Block, None, &[]);
    let original = create(&mut module, root, IrOp::IntType, None, &[]);
    let param = create(&mut module, block, IrOp::Param, Some(original), &[]);
    let local = create(&mut module, block, IrOp::UIntType, None, &[]);
    let ret = create(&mut module, block, IrOp::Return, None, &[original]);
    module.replace_uses(original, local).unwrap();
    assert_eq!(module.data_type(param), Ok(Some(local)));
    assert_eq!(module.inst(ret).unwrap().operand(0), Some(local));
    assert_eq!(
        module.children(block).unwrap().collect::<Vec<_>>(),
        [param, local, ret]
    );
}

#[test]
fn failed_rekey_restores_its_use_and_numbering_entry() {
    let mut module = IrModule::new();
    let root = module.root();
    let left = create(&mut module, root, IrOp::Generic, None, &[]);
    let right = create(&mut module, root, IrOp::Generic, None, &[]);
    // A generic holds blocks. Only values inside those blocks have distinct local scopes.
    let left_block = create(&mut module, left, IrOp::Block, None, &[]);
    let right_block = create(&mut module, right, IrOp::Block, None, &[]);
    let old = create(&mut module, root, IrOp::IntType, None, &[]);
    let replacement = create(&mut module, right_block, IrOp::Param, None, &[]);
    let local = create(&mut module, left_block, IrOp::Param, None, &[]);
    let function = create(&mut module, left_block, IrOp::Func, None, &[]);
    let body = create(&mut module, function, IrOp::Block, None, &[]);
    let user = create(&mut module, body, IrOp::TupleType, None, &[local, old]);
    module.restore_numbering_entry(user);
    let newest = create(&mut module, root, IrOp::GlobalParam, Some(old), &[]);
    let before = module.children(root).unwrap().collect::<Vec<_>>();

    assert_eq!(
        module.replace_uses(old, replacement),
        Err(IrError::InvalidHoistScope)
    );
    assert_eq!(module.inst(user).unwrap().parent(), Some(body));
    assert_eq!(module.inst(user).unwrap().operand(1), Some(old));
    assert_eq!(module.canonical_value(user), Ok(Some(user)));
    assert_eq!(module.deduplication.replacement(old), None);
    assert_eq!(module.inst(newest).unwrap().full_type(), Some(old));
    assert_eq!(module.uses(replacement).unwrap().count(), 0);
    assert_eq!(
        module
            .uses(old)
            .unwrap()
            .map(|edge| edge.user)
            .collect::<Vec<_>>(),
        [newest, user]
    );
    assert_eq!(module.children(root).unwrap().collect::<Vec<_>>(), before);
}

#[test]
fn failed_set_rewrite_restores_entries_edges_and_block_placement() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let block = create(&mut module, generic, IrOp::Block, None, &[]);
    let local = create(&mut module, block, IrOp::UIntType, None, &[]);
    let global = create(&mut module, root, IrOp::IntType, None, &[]);
    let set = module.get_set(IrOp::TypeSet, [global]).unwrap();
    let ordinary_user = create(&mut module, root, IrOp::GlobalParam, Some(global), &[]);
    let globals = module.children(root).unwrap().collect::<Vec<_>>();

    assert_eq!(module.replace_uses(global, local), Err(IrError::InvalidSet));
    assert_eq!(module.children(root).unwrap().collect::<Vec<_>>(), globals);
    assert_eq!(module.children(block).unwrap().collect::<Vec<_>>(), [local]);
    assert_eq!(module.uses(local).unwrap().count(), 0);
    assert_eq!(module.inst(set).unwrap().operand(0), Some(global));
    assert_eq!(
        module.inst(ordinary_user).unwrap().full_type(),
        Some(global)
    );
    assert_eq!(module.canonical_value(set), Ok(Some(set)));
    assert_eq!(module.deduplication.replacement(global), None);
}

#[test]
fn rewrite_updates_a_numbered_witness_shape_without_merging_its_identity() {
    let mut module = IrModule::new();
    let root = module.root();
    let source = create(&mut module, root, IrOp::InterfaceType, None, &[]);
    let target = create(&mut module, root, IrOp::InterfaceType, None, &[]);
    let source_table = create(&mut module, root, IrOp::WitnessTable, Some(source), &[]);
    let target_table = create(&mut module, root, IrOp::WitnessTable, Some(target), &[]);
    module.add_global_numbering_entry(source_table).unwrap();
    module.add_global_numbering_entry(target_table).unwrap();
    module.replace_uses(source, target).unwrap();

    assert_eq!(module.inst(source_table).unwrap().full_type(), Some(target));
    assert_eq!(module.inst(source_table).unwrap().parent(), Some(root));
    assert_eq!(module.canonical_value(source_table), Ok(Some(target_table)));
    assert_eq!(module.deduplication.replacement(source_table), None);
    // A newly proposed table for the previous type must not find the rewritten table's old key.
    let old_shape = create(&mut module, root, IrOp::WitnessTable, Some(source), &[]);
    assert_eq!(module.canonical_value(old_shape), Ok(None));
}

#[test]
fn a_late_set_failure_restores_a_previously_retired_set_and_its_users() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let block = create(&mut module, generic, IrOp::Block, None, &[]);
    let local = create(&mut module, block, IrOp::UIntType, None, &[]);
    let old = create(&mut module, root, IrOp::IntType, None, &[]);
    let target = create(&mut module, root, IrOp::UIntType, None, &[]);
    let member = create(&mut module, root, IrOp::BoolType, None, &[]);
    let invalid = create(&mut module, root, IrOp::TypeSet, None, &[old, local]);
    module.restore_numbering_entry(invalid);
    let valid = module.get_set(IrOp::TypeSet, [old, member]).unwrap();
    let user = create(&mut module, root, IrOp::SetTagType, None, &[valid]);
    module.add_global_numbering_entry(user).unwrap();
    let source_uses = module.uses(old).unwrap().collect::<Vec<_>>();
    let target_uses = module.uses(target).unwrap().collect::<Vec<_>>();
    let children = module.children(root).unwrap().collect::<Vec<_>>();

    assert_eq!(module.replace_uses(old, target), Err(IrError::InvalidSet));

    assert_eq!(module.children(root).unwrap().collect::<Vec<_>>(), children);
    assert_eq!(module.uses(old).unwrap().collect::<Vec<_>>(), source_uses);
    assert_eq!(
        module.uses(target).unwrap().collect::<Vec<_>>(),
        target_uses
    );
    assert_eq!(module.inst(user).unwrap().operand(0), Some(valid));
    for id in [invalid, valid, user] {
        assert_eq!(module.canonical_value(id), Ok(Some(id)));
        assert_eq!(module.deduplication.replacement(id), None);
    }
    let independent = create(&mut module, root, IrOp::FloatType, None, &[]);
    assert_eq!(module.unique_id(independent), Ok(3));
    assert_eq!(module.unique_id(target), Ok(4));
}

#[test]
fn cyclic_local_hoisting_returns_an_error_and_rolls_back_each_move() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let block = create(&mut module, generic, IrOp::Block, None, &[]);
    let original = create(&mut module, root, IrOp::NativePtrType, None, &[]);
    let var = create(&mut module, block, IrOp::Var, Some(original), &[]);
    let left = module.allocate_inst(IrOp::NativePtrType, 1).unwrap();
    module.insert(left, InsertLocation::AtEnd(block)).unwrap();
    let right = create(&mut module, block, IrOp::NativePtrType, None, &[left]);
    module
        .init_use(
            UseId {
                user: left,
                slot: UseSlot::Operand(0),
            },
            Some(right),
        )
        .unwrap();

    assert_eq!(
        module.replace_uses(original, left),
        Err(IrError::CyclicDependency)
    );
    assert_eq!(
        module.children(block).unwrap().collect::<Vec<_>>(),
        [var, left, right]
    );
    assert_eq!(module.inst(var).unwrap().full_type(), Some(original));
    assert_eq!(module.inst(left).unwrap().operand(0), Some(right));
    assert_eq!(module.inst(right).unwrap().operand(0), Some(left));
}

#[test]
fn builder_canonicalizes_array_lengths_and_preserves_their_element_type() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let element = builder
        .get_basic_type(crate::type_system_shared::BaseType::Float)
        .unwrap();
    let unsigned = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let unsigned_count = builder.get_int_value(unsigned, 8).unwrap();
    let signed_count = builder.get_default_int_value(8).unwrap();

    let first = builder
        .get_array_type_base(IrOp::ArrayType, element, Some(unsigned_count), None)
        .unwrap();
    let second = builder
        .get_array_type_base(IrOp::ArrayType, element, Some(signed_count), None)
        .unwrap();

    assert_eq!(first, second);
    let inst = builder.module().inst(first).unwrap();
    assert_eq!(
        inst.operands().collect::<Vec<_>>(),
        [Some(element), Some(signed_count)]
    );
}

#[test]
fn builder_preserves_float_signaling_payload_and_rounds_reduced_precision_ties() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let signalling_nan = f64::from_bits(0xfff0_0000_0000_0000 | (0x42_u64 << 29));
    let cases = [
        (IrOp::FloatType, signalling_nan, signalling_nan.to_bits()),
        (IrOp::FloatType, -0.0, (-0.0f64).to_bits()),
        (
            IrOp::HalfType,
            1023.5 / (1 << 24) as f64,
            2f64.powi(-14).to_bits(),
        ),
        (IrOp::FloatE4M3Type, 15.0 / 1024.0, 2f64.powi(-6).to_bits()),
        (
            IrOp::FloatE5M2Type,
            7.0 / (1 << 17) as f64,
            2f64.powi(-14).to_bits(),
        ),
        (IrOp::BFloat16Type, 1.0 + 1.0 / 256.0, 1.0f64.to_bits()),
    ];
    for (op, input, expected) in cases {
        let ty = builder.get_type(op, &[]).unwrap();
        let literal = builder.get_float_value(ty, input).unwrap();
        assert_eq!(
            builder.module().inst(literal).unwrap().payload(),
            &InstPayload::Float(expected),
            "{op:?}"
        );
        assert_eq!(builder.get_float_value(ty, input), Ok(literal));
    }
}

#[test]
fn builder_moves_a_cached_local_type_before_the_current_insertion_point() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let block = create(&mut module, generic, IrOp::Block, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let param = create(builder.module_mut(), block, IrOp::Param, Some(integer), &[]);
    let anchor = create(builder.module_mut(), block, IrOp::Var, None, &[]);
    let args = [Some(integer), Some(param)];
    let array = builder.get_type(IrOp::ArrayType, &args).unwrap();
    builder
        .module_mut()
        .insert(array, InsertLocation::AtEnd(block))
        .unwrap();
    builder.set_insert_location(InsertLocation::Before(anchor));

    assert_eq!(builder.get_type(IrOp::ArrayType, &args), Ok(array));
    assert_eq!(
        builder
            .module()
            .children(block)
            .unwrap()
            .collect::<Vec<_>>(),
        [param, array, anchor]
    );
}

#[test]
fn builder_hoists_integral_specialization_constants_without_promoting_runtime_or_float_ops() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let spec_rate = builder.get_type(IrOp::SpecConstRate, &[]).unwrap();
    let const_expr = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let spec_integer = builder.get_rate_qualified_type(spec_rate, integer).unwrap();
    let const_integer = builder
        .get_rate_qualified_type(const_expr, integer)
        .unwrap();
    let spec_float = builder.get_rate_qualified_type(spec_rate, float).unwrap();
    let special = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(spec_integer),
        &[],
    );
    let runtime = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(integer),
        &[],
    );
    let floating = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(spec_float),
        &[],
    );
    let three = builder.get_int_value(integer, 3).unwrap();
    let half = builder.get_float_value(float, 0.5).unwrap();

    let operands = [Some(special), Some(three)];
    let sum = builder
        .create_inst(IrOp::Add, Some(const_integer), &operands, &[])
        .unwrap();
    assert_eq!(
        builder.module().inst(sum).unwrap().full_type(),
        Some(spec_integer)
    );
    assert_eq!(builder.module().inst(sum).unwrap().parent(), Some(root));
    assert_eq!(
        builder.create_inst(IrOp::Add, Some(integer), &operands, &[]),
        Ok(sum)
    );

    let mixed = builder
        .create_inst(
            IrOp::Add,
            Some(integer),
            &[Some(special), Some(runtime)],
            &[],
        )
        .unwrap();
    assert_eq!(
        builder.module().inst(mixed).unwrap().full_type(),
        Some(integer)
    );
    assert_eq!(builder.module().inst(mixed).unwrap().parent(), None);

    let float_sum = builder
        .create_inst(IrOp::Add, Some(float), &[Some(floating), Some(half)], &[])
        .unwrap();
    assert_eq!(
        builder.module().inst(float_sum).unwrap().full_type(),
        Some(float)
    );
    assert_eq!(builder.module().inst(float_sum).unwrap().parent(), None);
}

#[test]
fn builder_emission_keeps_source_location_scope_and_insertion_order() {
    use crate::source_loc::SourceLoc;
    let mut module = IrModule::new();
    let root = module.root();
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    let block = create(&mut module, function, IrOp::Block, None, &[]);
    let start = create(&mut module, block, IrOp::Var, None, &[]);
    let next = create(&mut module, block, IrOp::Var, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_after(start).unwrap();
    assert_eq!(builder.insertion_block(), Ok(Some(block)));
    assert_eq!(builder.insertion_function(), Ok(Some(function)));

    let outer = SourceLoc::from_raw(7);
    let (first, second) = builder.with_source_loc(outer, |builder| {
        let first = builder.with_source_loc(SourceLoc::default(), |builder| {
            builder.emit_inst(IrOp::Var, None, &[]).unwrap()
        });
        let second = builder.emit_inst(IrOp::Var, None, &[]).unwrap();
        (first, second)
    });
    assert_eq!(builder.module().inst(first).unwrap().source_loc, outer);
    assert_eq!(builder.module().inst(second).unwrap().source_loc, outer);
    assert_eq!(
        builder
            .module()
            .children(block)
            .unwrap()
            .collect::<Vec<_>>(),
        [start, first, second, next]
    );
}

#[test]
fn builder_operand_replacement_merges_numbered_types_and_rewrites_their_users() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let original = builder.get_type(IrOp::IntType, &[]).unwrap();
    let changed = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let original_ptr = builder
        .get_type(IrOp::NativePtrType, &[Some(original)])
        .unwrap();
    let canonical_ptr = builder
        .get_type(IrOp::NativePtrType, &[Some(changed)])
        .unwrap();
    let old_edge = UseId {
        user: original_ptr,
        slot: UseSlot::Operand(0),
    };
    let global = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(original_ptr),
        &[],
    );
    assert_eq!(
        builder.replace_operand(old_edge, Some(changed)),
        Ok(canonical_ptr)
    );
    assert_eq!(
        builder.module().inst(original_ptr).unwrap().operand(0),
        Some(changed)
    );
    assert_eq!(
        builder.module().inst(global).unwrap().full_type(),
        Some(canonical_ptr)
    );
    assert_eq!(
        builder.module().canonical_value(original_ptr),
        Ok(Some(canonical_ptr))
    );
}

#[test]
fn builder_uses_only_fixed_operands_for_array_and_specialization_rules() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let unsigned = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let count = builder.get_int_value(unsigned, 8).unwrap();
    let operands = [Some(integer), Some(count)];
    let trailing_array = builder
        .create_inst(IrOp::ArrayType, None, &[], &[&operands])
        .unwrap();
    assert_eq!(
        builder.module().inst(trailing_array).unwrap().operand(1),
        Some(count)
    );

    let rate = builder.get_type(IrOp::SpecConstRate, &[]).unwrap();
    let qualified = builder.get_rate_qualified_type(rate, integer).unwrap();
    let param = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(qualified),
        &[],
    );
    let literal = builder.get_int_value(integer, 8).unwrap();
    let operands = [Some(param), Some(literal)];
    let trailing_only = builder
        .create_inst(IrOp::Add, Some(integer), &[], &[&operands])
        .unwrap();
    assert_eq!(
        builder.module().inst(trailing_only).unwrap().full_type(),
        Some(integer)
    );
    assert_eq!(builder.module().inst(trailing_only).unwrap().parent(), None);
    let mixed = builder
        .create_inst(IrOp::Add, Some(integer), &operands[..1], &[&operands[1..]])
        .unwrap();
    assert_eq!(
        builder.module().inst(mixed).unwrap().full_type(),
        Some(qualified)
    );
    assert_eq!(builder.module().inst(mixed).unwrap().parent(), Some(root));
}

#[test]
fn builder_rolls_back_intermediate_types_when_a_composed_operation_fails() {
    let mut foreign = IrModule::new();
    let foreign_type = IrBuilder::new(&mut foreign)
        .get_type(IrOp::IntType, &[])
        .unwrap();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    assert_eq!(
        builder.get_vector_type(foreign_type, 4),
        Err(IrError::InvalidInstruction)
    );
    assert_eq!(builder.module().children(root).unwrap().count(), 0);
}

#[test]
fn builder_preserves_rate_and_identity_when_changing_a_numbered_data_type() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let uint = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let rate = builder.get_type(IrOp::SpecConstRate, &[]).unwrap();
    let qualified = builder.get_rate_qualified_type(rate, int).unwrap();
    let node = builder
        .create_inst(IrOp::NativePtrType, Some(qualified), &[Some(int)], &[])
        .unwrap();
    builder.set_data_type(node, uint).unwrap();
    let new_type = builder.get_rate_qualified_type(rate, uint).unwrap();
    assert_eq!(
        builder.module().inst(node).unwrap().full_type(),
        Some(new_type)
    );
    assert_eq!(builder.module().canonical_value(node), Ok(Some(node)));
    let old_shape = builder
        .create_inst(IrOp::NativePtrType, Some(qualified), &[Some(int)], &[])
        .unwrap();
    assert_ne!(old_shape, node);
    assert_eq!(
        builder.module().canonical_value(old_shape),
        Ok(Some(old_shape))
    );
}

#[test]
fn pointer_copy_elides_generic_space_before_reading_the_access_operand() {
    use crate::type_system_shared::AddressSpace;
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let value = builder.get_type(IrOp::IntType, &[]).unwrap();
    let uint64 = builder.get_type(IrOp::UInt64Type, &[]).unwrap();
    let address = builder
        .get_int_value(uint64, AddressSpace::Generic as i64)
        .unwrap();
    let template = builder
        .get_pointer_type_with_operands(IrOp::PtrType, value, None, Some(address), None)
        .unwrap();
    let copy = builder
        .get_pointer_type_with_address_space(value, template)
        .unwrap();
    assert_eq!(
        builder
            .module()
            .inst(copy)
            .unwrap()
            .operands()
            .collect::<Vec<_>>(),
        [Some(value)]
    );
}

#[test]
fn existential_binding_sees_through_interface_and_dynamic_type_attributes() {
    let mut module = IrModule::new();
    let root = module.root();
    let interface = create(&mut module, root, IrOp::InterfaceType, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    let attributed_interface = builder.get_attributed_type(interface, &[]).unwrap();
    let concrete = builder.get_type(IrOp::IntType, &[]).unwrap();
    let dynamic = builder.get_type(IrOp::DynamicType, &[]).unwrap();
    let attributed_dynamic = builder.get_attributed_type(dynamic, &[]).unwrap();
    let bound = builder
        .get_bind_existentials_type(attributed_interface, &[Some(concrete), None])
        .unwrap();
    assert_eq!(
        builder.module().inst(bound).unwrap().op(),
        IrOp::BoundInterfaceType
    );
    assert_eq!(
        builder.module().inst(bound).unwrap().operand(0),
        Some(attributed_interface)
    );
    assert_eq!(
        builder.get_bind_existentials_type(attributed_interface, &[Some(attributed_dynamic), None]),
        Ok(attributed_interface)
    );
    let null_concrete = builder
        .get_bind_existentials_type(attributed_interface, &[None, None])
        .unwrap();
    assert_eq!(
        builder.module().inst(null_concrete).unwrap().op(),
        IrOp::BoundInterfaceType
    );
    assert_eq!(
        builder.module().inst(null_concrete).unwrap().operand(1),
        None
    );
}

#[test]
fn builder_resolves_replacement_values_only_for_attached_operand_users() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let original = builder.get_type(IrOp::IntType, &[]).unwrap();
    let replacement = builder.get_type(IrOp::UIntType, &[]).unwrap();
    builder
        .module_mut()
        .replace_uses(original, replacement)
        .unwrap();
    let detached = builder
        .create_inst(IrOp::Return, None, &[None], &[])
        .unwrap();
    let attached = create(
        builder.module_mut(),
        root,
        IrOp::Return,
        None,
        &[replacement],
    );
    for user in [detached, attached] {
        builder
            .replace_operand(
                UseId {
                    user,
                    slot: UseSlot::Operand(0),
                },
                Some(original),
            )
            .unwrap();
    }
    assert_eq!(
        builder.module().inst(detached).unwrap().operand(0),
        Some(original)
    );
    assert_eq!(
        builder.module().inst(attached).unwrap().operand(0),
        Some(replacement)
    );
}

#[test]
fn constant_lookup_preserves_the_existing_identity_after_its_type_is_replaced() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let obsolete = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let constant = builder.get_int_value(int, 8).unwrap();
    builder.module_mut().replace_uses(obsolete, int).unwrap();
    let before = builder.module().children(root).unwrap().collect::<Vec<_>>();
    assert_eq!(builder.get_int_value(obsolete, 8), Ok(constant));
    assert_eq!(
        builder.module().children(root).unwrap().collect::<Vec<_>>(),
        before
    );
}

#[test]
fn compiler_dictionary_keys_include_opcode_and_poisoned_weak_rows_can_be_refreshed() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let dictionary = builder
        .emit_inst(IrOp::CompilerDictionary, Some(void), &[])
        .unwrap();
    let scope = builder.with_insert_location(InsertLocation::AtEnd(dictionary), |builder| {
        builder
            .emit_inst(IrOp::CompilerDictionaryScope, Some(void), &[])
            .unwrap()
    });
    let left = builder.get_int_value(integer, 5).unwrap();
    let right = builder.get_int_value(integer, 3).unwrap();
    let args = [Some(left), Some(right)];
    let add = builder
        .emit_inst(IrOp::ConstexprAdd, Some(integer), &args)
        .unwrap();
    let sub = builder
        .emit_inst(IrOp::ConstexprSub, Some(integer), &args)
        .unwrap();
    let add_entry = builder
        .fetch_compiler_dictionary_entry(dictionary, add)
        .unwrap();
    let sub_entry = builder
        .fetch_compiler_dictionary_entry(dictionary, sub)
        .unwrap();
    assert_ne!(add_entry, sub_entry);
    assert_eq!(
        builder.fetch_compiler_dictionary_entry(dictionary, add),
        Ok(add_entry)
    );
    let entry = builder.module().inst(add_entry).unwrap();
    assert_eq!(entry.parent(), Some(dictionary));
    assert_eq!(entry.operand(0), Some(scope));
    let discriminator = builder.module().inst(entry.operand(1).unwrap()).unwrap();
    assert_eq!(
        discriminator.payload(),
        &InstPayload::Integer(IrOp::ConstexprAdd.raw() as u64)
    );
    assert_eq!(entry.operands().skip(2).collect::<Vec<_>>(), args);

    let poison = builder.get_poison(integer).unwrap();
    builder
        .set_compiler_dictionary_entry_value(add_entry, Some(poison))
        .unwrap();
    assert_eq!(
        builder.try_lookup_compiler_dictionary_value(dictionary, add),
        Ok(None)
    );
    builder
        .add_compiler_dictionary_entry(dictionary, add, Some(right))
        .unwrap();
    assert_eq!(
        builder.try_lookup_compiler_dictionary_value(dictionary, add),
        Ok(Some(right))
    );
    assert_eq!(
        builder.try_lookup_compiler_dictionary_value(dictionary, sub),
        Ok(None)
    );
    assert_eq!(
        builder.set_compiler_dictionary_entry_value(add_entry, Some(left)),
        Err(IrError::DuplicateValue)
    );
    assert_eq!(builder.insert_location(), InsertLocation::AtEnd(root));
}

#[test]
fn annotations_invalidate_cached_misses_and_ignore_retired_cache_entries() {
    use crate::type_system_shared::AnnotationKind;

    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let target = builder.get_type(IrOp::IntType, &[]).unwrap();
    let first = builder.get_default_int_value(5).unwrap();
    let last = builder.get_default_int_value(8).unwrap();
    let kind = AnnotationKind::ForwardDerivative;

    assert_eq!(builder.try_lookup_annotation(Some(target), kind), Ok(None));
    builder.add_annotation(target, kind, first).unwrap();
    assert_eq!(
        builder.try_lookup_annotation(Some(target), kind),
        Ok(Some(first))
    );
    builder.add_annotation(target, kind, last).unwrap();
    assert_eq!(
        builder.try_lookup_annotation(Some(target), kind),
        Ok(Some(last))
    );

    let module = builder.module();
    let newest = module
        .uses(target)
        .unwrap()
        .find(|edge| {
            let user = module.inst(edge.user).unwrap();
            user.op() == IrOp::Annotation && user.operand(2) == Some(last)
        })
        .unwrap()
        .user;
    builder.module_mut().retire_subtree(newest).unwrap();
    assert_eq!(
        builder.try_lookup_annotation(Some(target), kind),
        Ok(Some(first))
    );
    builder.add_annotation_raw(target, 8, last).unwrap();
    assert_eq!(
        builder.try_lookup_annotation_raw(Some(target), 8),
        Ok(Some(last))
    );
    builder.add_annotation_raw(target, -1, last).unwrap();
    assert_eq!(
        builder.try_lookup_annotation_raw(Some(target), -1),
        Ok(None)
    );
}

#[test]
fn debug_builder_omits_missing_trailing_operands_and_checks_scope_kind() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let source = builder
        .emit_debug_source(b"debug.slang", b"int f() {}", true)
        .unwrap();
    let compilation = builder.emit_debug_compilation_unit(source).unwrap();
    let name = builder.get_string_value(b"f").unwrap();
    let line = builder.get_default_int_value(7).unwrap();
    let column = builder.get_default_int_value(1).unwrap();
    let ty = builder.get_type(IrOp::IntType, &[]).unwrap();

    let function = builder
        .emit_debug_function(name, line, column, source, ty, None)
        .unwrap();
    let with_parent = builder
        .emit_debug_function(name, line, column, source, ty, Some(compilation))
        .unwrap();
    assert_eq!(builder.module().inst(function).unwrap().operand_count(), 5);
    assert_eq!(
        builder.module().inst(with_parent).unwrap().operand(5),
        Some(compilation)
    );

    let scope = builder
        .emit_debug_lexical_block(source, line, column, function)
        .unwrap();
    let var = builder
        .emit_debug_var(ty, source, line, column, scope, None)
        .unwrap();
    let parameter = builder
        .emit_debug_var(ty, source, line, column, scope, Some(column))
        .unwrap();
    let module = builder.module();
    assert_eq!(module.inst(var).unwrap().operand_count(), 4);
    assert_eq!(module.inst(parameter).unwrap().operand(4), Some(column));
    let pointer = module.inst(var).unwrap().full_type().unwrap();
    assert_eq!(module.inst(pointer).unwrap().op(), IrOp::PtrType);
    assert_eq!(module.inst(pointer).unwrap().operand(0), Some(ty));

    assert_eq!(
        builder.emit_debug_var(ty, source, line, column, compilation, None),
        Err(IrError::InvalidOperand)
    );
    let inline = builder
        .emit_debug_inlined_at(line, column, source, function, None)
        .unwrap();
    let nested = builder
        .emit_debug_inlined_at(line, column, source, function, Some(inline))
        .unwrap();
    let no_inline = builder.emit_debug_scope(scope, None).unwrap();
    let with_inline = builder.emit_debug_scope(scope, Some(inline)).unwrap();
    assert_eq!(builder.module().inst(inline).unwrap().operand_count(), 4);
    assert_eq!(
        builder.module().inst(nested).unwrap().operand(4),
        Some(inline)
    );
    assert_eq!(builder.module().inst(no_inline).unwrap().operand_count(), 1);
    assert_eq!(
        builder.module().inst(with_inline).unwrap().operand(1),
        Some(inline)
    );
}

#[test]
fn differential_pair_builder_reuses_pointer_pairs_and_copies_primal_location_for_values() {
    use crate::source_loc::SourceLoc;

    let mut module = IrModule::new();
    let root = module.root();
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    let block = create(&mut module, function, IrOp::Block, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(block));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let pointer = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();
    let ptr_pair = builder
        .get_type(IrOp::DifferentialPtrPairType, &[Some(pointer), None])
        .unwrap();
    let val_pair = builder
        .get_type(IrOp::DifferentialPairType, &[Some(integer), None])
        .unwrap();
    let base = builder.emit_inst(IrOp::Var, Some(ptr_pair), &[]).unwrap();
    let primal = builder
        .emit_differential_pair_get_primal(None, base)
        .unwrap();
    let differential = builder
        .emit_differential_pair_get_differential(Some(pointer), base)
        .unwrap();
    assert_eq!(
        builder.module().inst(primal).unwrap().op(),
        IrOp::DifferentialPtrPairGetPrimal
    );
    assert_eq!(
        builder.emit_make_differential_pair(ptr_pair, primal, differential),
        Ok(base)
    );

    let value = builder.with_source_loc(SourceLoc::from_raw(71), |builder| {
        builder
            .emit_inst(IrOp::LoadFromUninitializedMemory, Some(integer), &[])
            .unwrap()
    });
    let pair = builder.with_source_loc(SourceLoc::from_raw(93), |builder| {
        builder
            .emit_make_differential_pair(val_pair, value, value)
            .unwrap()
    });
    assert_eq!(
        builder.module().inst(pair).unwrap().source_loc,
        SourceLoc::from_raw(71)
    );
    assert_eq!(
        builder.module().inst(pair).unwrap().op(),
        IrOp::MakeDifferentialPair
    );
}

#[test]
fn default_builder_respects_array_operand_limit_and_optional_none_representation() {
    let mut module = IrModule::new();
    let root = module.root();
    let interface = create(&mut module, root, IrOp::InterfaceType, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let short_len = builder.get_default_int_value(2).unwrap();
    let long_len = builder.get_default_int_value(4097).unwrap();
    let short = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(short_len), None)
        .unwrap();
    let long = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(long_len), None)
        .unwrap();

    let array = builder
        .emit_default_construct(short, false)
        .unwrap()
        .unwrap();
    let array = builder.module().inst(array).unwrap();
    assert_eq!(array.op(), IrOp::MakeArray);
    assert_eq!(array.operand_count(), 2);
    assert_eq!(array.operand(0), array.operand(1));
    assert_eq!(builder.emit_default_construct(long, false), Ok(None));
    let deferred = builder.emit_default_construct(long, true).unwrap().unwrap();
    assert_eq!(
        builder.module().inst(deferred).unwrap().op(),
        IrOp::DefaultConstruct
    );

    let optional = builder
        .get_type(IrOp::OptionalType, &[Some(interface)])
        .unwrap();
    let empty = builder
        .emit_default_construct(optional, false)
        .unwrap()
        .unwrap();
    assert_eq!(
        builder.module().inst(empty).unwrap().op(),
        IrOp::MakeOptionalNone
    );
    assert_eq!(builder.module().inst(empty).unwrap().operand_count(), 0);
}

#[test]
fn resource_emission_preserves_explicit_and_default_alignment_slots() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let buffer = builder.emit_spirv_resource_descriptor_heap().unwrap();
    let offset = builder.get_default_int_value(32).unwrap();
    let alignment = builder.get_default_int_value(16).unwrap();
    let value = builder.get_default_int_value(50).unwrap();
    let with_default = builder
        .emit_byte_address_buffer_store(buffer, offset, None, value)
        .unwrap();
    let with_explicit = builder
        .emit_byte_address_buffer_store(buffer, offset, Some(alignment), value)
        .unwrap();
    let with_null = builder
        .emit_byte_address_buffer_store_with_alignment(buffer, offset, None, value)
        .unwrap();
    let module = builder.module();
    let inst = module.inst(with_default).unwrap();
    let default_alignment = inst.operand(2).unwrap();
    assert_eq!(
        module.inst(default_alignment).unwrap().payload(),
        &InstPayload::Integer(0)
    );
    assert_eq!(
        module
            .inst(module.data_type(default_alignment).unwrap().unwrap())
            .unwrap()
            .op(),
        IrOp::UIntType
    );
    assert_eq!(
        inst.operands().collect::<Vec<_>>(),
        [
            Some(buffer),
            Some(offset),
            Some(default_alignment),
            Some(value)
        ]
    );
    assert_eq!(
        module.inst(with_explicit).unwrap().operand(2),
        Some(alignment)
    );
    assert_eq!(module.inst(with_null).unwrap().operand_count(), 4);
    assert_eq!(module.inst(with_null).unwrap().operand(2), None);
}

#[test]
fn ir_cast_type_comparison_is_structural_except_for_nominal_definitions() {
    let mut module = IrModule::new();
    let root = module.root();
    let int_a = create(&mut module, root, IrOp::IntType, None, &[]);
    let int_b = create(&mut module, root, IrOp::IntType, None, &[]);
    let len_a = create(&mut module, root, IrOp::IntLit, Some(int_a), &[]);
    let len_b = create(&mut module, root, IrOp::IntLit, Some(int_b), &[]);
    for len in [len_a, len_b] {
        module.set_payload(len, InstPayload::Integer(3)).unwrap();
    }
    let a = create(&mut module, root, IrOp::VectorType, None, &[int_a, len_a]);
    let b = create(&mut module, root, IrOp::VectorType, None, &[int_b, len_b]);
    let struct_a = create(&mut module, root, IrOp::StructType, None, &[]);
    let struct_b = create(&mut module, root, IrOp::StructType, None, &[]);
    assert_eq!(module.is_type_equal(Some(a), Some(b)), Ok(true));
    assert_eq!(
        module.is_type_equal(Some(struct_a), Some(struct_b)),
        Ok(false)
    );
    assert_eq!(
        module.is_type_equal(Some(struct_a), Some(struct_a)),
        Ok(true)
    );
    let value = create(&mut module, root, IrOp::GlobalParam, Some(a), &[]);
    assert_eq!(
        IrBuilder::new(&mut module).emit_cast(b, value, true),
        Ok(Some(value))
    );
    module.set_payload(len_b, InstPayload::Integer(4)).unwrap();
    assert_eq!(module.is_type_equal(Some(a), Some(b)), Ok(false));
}

#[test]
fn runtime_and_constexpr_float_to_bool_have_distinct_native_operand_shapes() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let f32_ty = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let bool_ty = builder.get_type(IrOp::BoolType, &[]).unwrap();
    let value = builder.get_float_value(f32_ty, -2.75).unwrap();
    let runtime = builder.emit_cast(bool_ty, value, true).unwrap().unwrap();
    let constexpr = builder.emit_constexpr_cast(bool_ty, value).unwrap();
    let module = builder.module();
    let runtime = module.inst(runtime).unwrap();
    assert_eq!(runtime.op(), IrOp::Neq);
    assert_eq!(runtime.operand_count(), 2);
    assert_eq!(runtime.operand(0), Some(value));
    let zero = module.inst(runtime.operand(1).unwrap()).unwrap();
    assert_eq!(zero.payload(), &InstPayload::Float(0));
    assert_eq!(zero.full_type(), Some(f32_ty));
    let constexpr = module.inst(constexpr).unwrap();
    assert_eq!(constexpr.op(), IrOp::ConstexprNeq);
    assert_eq!(constexpr.operand_count(), 1);
    assert_eq!(constexpr.operand(0), Some(value));
}

#[test]
fn two_step_matrix_cast_keeps_target_shape_and_cast_to_void_uses_the_literal() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let enum_ty = create(builder.module_mut(), root, IrOp::EnumType, None, &[integer]);
    let rows = builder.get_default_int_value(2).unwrap();
    let columns = builder.get_default_int_value(3).unwrap();
    let layout = builder.get_default_int_value(1).unwrap();
    let src = builder
        .get_type(
            IrOp::MatrixType,
            &[Some(enum_ty), Some(rows), Some(columns), Some(layout)],
        )
        .unwrap();
    let dst = builder
        .get_type(
            IrOp::MatrixType,
            &[Some(float), Some(rows), Some(columns), Some(layout)],
        )
        .unwrap();
    let value = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(src),
        &[],
    );
    let cast = builder.emit_cast(dst, value, true).unwrap().unwrap();
    let module = builder.module();
    let outer = module.inst(cast).unwrap();
    assert_eq!(outer.op(), IrOp::CastIntToFloat);
    assert_eq!(outer.full_type(), Some(dst));
    let inner = module.inst(outer.operand(0).unwrap()).unwrap();
    assert_eq!(inner.op(), IrOp::CastEnumToInt);
    let intermediate = module.inst(inner.full_type().unwrap()).unwrap();
    assert_eq!(intermediate.op(), IrOp::MatrixType);
    assert_eq!(
        module.inst(intermediate.operand(0).unwrap()).unwrap().op(),
        IrOp::UInt64Type
    );
    assert_eq!(
        intermediate.operands().skip(1).collect::<Vec<_>>(),
        [Some(rows), Some(columns), Some(layout)]
    );

    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let lowered = builder.emit_cast(void, value, true).unwrap().unwrap();
    assert_eq!(builder.get_void_value(None), Ok(lowered));
    assert_eq!(builder.module().inst(lowered).unwrap().op(), IrOp::VoidLit);
    assert_eq!(
        builder.emit_cast(float, lowered, true),
        Err(IrError::InvalidPayload)
    );
}

#[test]
fn vector_reshape_emits_swizzles_zero_fill_and_symbolic_reshape_before_cast() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let vec2 = builder.get_vector_type(integer, 2).unwrap();
    let vec3 = builder.get_vector_type(integer, 3).unwrap();
    let vec4 = builder.get_vector_type(integer, 4).unwrap();
    let value = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(vec3),
        &[],
    );
    let reduced = builder.emit_vector_reshape(vec2, value).unwrap();
    let expanded = builder.emit_vector_reshape(vec4, value).unwrap();
    let scalar = builder.emit_vector_reshape(integer, value).unwrap();
    let init = builder.get_int_value(integer, 11).unwrap();
    let widened_scalar = builder.emit_vector_reshape(vec3, init).unwrap();

    let module = builder.module();
    let swizzle = module.inst(reduced).unwrap();
    assert_eq!(swizzle.op(), IrOp::Swizzle);
    assert_eq!(swizzle.operands().next(), Some(Some(value)));
    assert_eq!(swizzle.operand_count(), 3);
    for (index, element) in swizzle.operands().skip(1).enumerate() {
        assert_eq!(
            module.inst(element.unwrap()).unwrap().payload(),
            &InstPayload::Integer(index as u64)
        );
    }
    assert_eq!(module.inst(scalar).unwrap().op(), IrOp::Swizzle);
    assert_eq!(module.inst(scalar).unwrap().operand_count(), 2);
    let expanded = module.inst(expanded).unwrap();
    assert_eq!(expanded.op(), IrOp::MakeVector);
    assert_eq!(expanded.operand_count(), 4);
    assert_eq!(
        module.inst(expanded.operand(3).unwrap()).unwrap().payload(),
        &InstPayload::Integer(0)
    );
    let widened_scalar = module.inst(widened_scalar).unwrap();
    assert_eq!(widened_scalar.operand(0), Some(init));
    assert_eq!(widened_scalar.operand(1), widened_scalar.operand(2));

    let count = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(integer),
        &[],
    );
    let symbolic = builder
        .get_type(IrOp::VectorType, &[Some(float), Some(count)])
        .unwrap();
    let result = builder.emit_vector_reshape(symbolic, value).unwrap();
    let module = builder.module();
    let cast = module.inst(result).unwrap();
    assert_eq!(cast.op(), IrOp::CastIntToFloat);
    assert_eq!(cast.full_type(), Some(symbolic));
    let reshape = module.inst(cast.operand(0).unwrap()).unwrap();
    assert_eq!(reshape.op(), IrOp::VectorReshape);
    assert_eq!(reshape.operand(0), Some(value));
    let intermediate = module.inst(reshape.full_type().unwrap()).unwrap();
    assert_eq!(
        intermediate.operands().collect::<Vec<_>>(),
        [Some(integer), Some(count)]
    );
}

#[test]
fn tuple_projection_only_folds_packs_without_expansions_or_nested_value_packs() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let a = builder.get_int_value(integer, 7).unwrap();
    let b = builder.get_int_value(integer, 9).unwrap();
    let tuple = builder.emit_make_tuple_inferred(&[a, b]).unwrap();
    assert_eq!(
        builder.emit_get_tuple_element_constant_index(Some(integer), tuple, 1),
        Ok(Some(b))
    );
    let nested = builder.emit_make_value_pack_inferred(&[a]).unwrap();
    let enclosing = builder.emit_make_tuple_inferred(&[nested, b]).unwrap();
    let access = builder
        .emit_get_tuple_element_constant_index(Some(integer), enclosing, 1)
        .unwrap()
        .unwrap();
    let access = builder.module().inst(access).unwrap();
    assert_eq!(access.op(), IrOp::GetTupleElement);
    assert_eq!(access.operand(0), Some(enclosing));
    let index = builder.module().inst(access.operand(1).unwrap()).unwrap();
    assert_eq!(index.full_type(), Some(integer));
    assert_eq!(index.payload(), &InstPayload::Integer(1));

    if let Ok(wide_index) = usize::try_from(1u64 << 32) {
        let access = builder
            .emit_get_tuple_element_constant_index(Some(integer), tuple, wide_index)
            .unwrap()
            .unwrap();
        let access = builder.module().inst(access).unwrap();
        assert_eq!(access.op(), IrOp::GetTupleElement);
        assert_eq!(access.operand(0), Some(tuple));
        let literal = builder.module().inst(access.operand(1).unwrap()).unwrap();
        assert_eq!(literal.payload(), &InstPayload::Integer(0));
    }
}

#[test]
fn existential_wrap_uses_concrete_payload_projection_and_keeps_dynamic_values() {
    let mut module = IrModule::new();
    let root = module.root();
    let interface = create(&mut module, root, IrOp::InterfaceType, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let dynamic = builder.get_type(IrOp::DynamicType, &[]).unwrap();
    let witness_type = builder
        .get_type(IrOp::WitnessTableType, &[Some(interface)])
        .unwrap();
    let witness = builder
        .emit_inst(IrOp::WitnessTable, Some(witness_type), &[])
        .unwrap();
    let bound = builder
        .get_bound_interface_type(interface, Some(integer), Some(witness))
        .unwrap();
    let value = create(
        builder.module_mut(),
        root,
        IrOp::GlobalParam,
        Some(bound),
        &[],
    );
    assert_eq!(
        builder.emit_wrap_existential(interface, value, &[]),
        Ok(value)
    );
    assert_eq!(
        builder.emit_wrap_existential(interface, value, &[Some(dynamic), Some(witness)]),
        Ok(value)
    );
    let wrapped = builder
        .emit_wrap_existential(interface, value, &[Some(integer), Some(witness)])
        .unwrap();
    let module = builder.module();
    let wrapped = module.inst(wrapped).unwrap();
    assert_eq!(wrapped.op(), IrOp::MakeExistential);
    assert_eq!(wrapped.full_type(), Some(interface));
    assert_eq!(wrapped.operand(1), Some(witness));
    let original = module.inst(wrapped.operand(0).unwrap()).unwrap();
    assert_eq!(original.op(), IrOp::GetValueFromBoundInterface);
    assert_eq!(original.full_type(), Some(integer));
    assert_eq!(original.operand(0), Some(value));
}

#[test]
fn declaration_builder_places_parameters_before_ordinary_instructions_and_hoists_to_generic_scope()
{
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let detached = builder.create_generic().unwrap();
    assert_eq!(builder.module().inst(detached).unwrap().parent(), None);
    let generic = builder.emit_generic().unwrap();
    assert_eq!(builder.module().inst(generic).unwrap().parent(), Some(root));
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    let first = builder.emit_block().unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let marker = builder
        .add_decoration(first, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    assert_eq!(
        builder.add_decoration(first, IrOp::KeepAliveDecoration, &[]),
        Ok(marker)
    );
    let ordinary = builder.emit_var(integer, None).unwrap();
    let tail = builder.emit_param(Some(integer)).unwrap();
    let head = builder.emit_param_at_head(Some(integer)).unwrap();
    let extra = builder.emit_param(Some(integer)).unwrap();
    assert_eq!(
        builder
            .module()
            .block_params(first)
            .unwrap()
            .collect::<Vec<_>>(),
        [head, tail, extra]
    );
    assert_eq!(
        builder.module().first_ordinary_inst(first),
        Ok(Some(ordinary))
    );
    assert_eq!(
        builder.module().last_ordinary_inst(first),
        Ok(Some(ordinary))
    );
    assert_eq!(
        builder
            .module()
            .decorations_and_children(first)
            .unwrap()
            .collect::<Vec<_>>(),
        [marker, head, tail, extra, ordinary]
    );

    let second = builder.emit_block().unwrap();
    assert_eq!(
        builder
            .module()
            .children(generic)
            .unwrap()
            .collect::<Vec<_>>(),
        [first, second]
    );
    assert_eq!(builder.insert_location(), InsertLocation::AtEnd(second));
    let nested = builder.create_func().unwrap();
    assert_eq!(
        builder.module().inst(nested).unwrap().parent(),
        Some(second)
    );
    builder.set_insert_location(InsertLocation::AtEnd(nested));
    let nested_body = builder.emit_block().unwrap();
    let hoisted = builder.create_global_param(Some(integer)).unwrap();
    assert_eq!(
        builder.module().inst(hoisted).unwrap().parent(),
        Some(second)
    );
    assert_eq!(
        builder.insert_location(),
        InsertLocation::AtEnd(nested_body)
    );
}

#[test]
fn linking_cache_keeps_global_encounter_order_and_rebuilds_after_invalidation() {
    use crate::type_system_shared::AnnotationKind;
    use std::sync::Arc;

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let a = builder.create_global_param(Some(integer)).unwrap();
    let b = builder.create_func().unwrap();
    let spelling = builder.get_string_value(b"builtin-name").unwrap();
    builder
        .add_decoration(a, IrOp::ExportDecoration, &[Some(spelling)])
        .unwrap();
    builder
        .add_decoration(a, IrOp::HLSLExportDecoration, &[])
        .unwrap();
    builder
        .add_decoration(a, IrOp::DownstreamModuleExportDecoration, &[])
        .unwrap();
    builder
        .add_decoration(b, IrOp::DownstreamModuleExportDecoration, &[])
        .unwrap();
    builder
        .add_known_builtin_decoration(a, crate::ir_util::KnownBuiltinDeclName::NullDifferential)
        .unwrap();
    builder
        .add_annotation(a, AnnotationKind::ForwardDerivative, b)
        .unwrap();
    let annotation = builder
        .module()
        .uses(a)
        .unwrap()
        .find(|edge| builder.module().inst(edge.user).unwrap().op() == IrOp::Annotation)
        .unwrap()
        .user;
    let hashes = builder
        .emit_inst(IrOp::GlobalHashedStringLiterals, None, &[])
        .unwrap();

    assert!(matches!(
        builder.module().linking_info(),
        Err(IrError::LinkingInfoUnavailable)
    ));
    let previous = builder.module().get_or_create_linking_info().unwrap();
    assert!(Arc::ptr_eq(
        &previous,
        &builder.module().linking_info().unwrap()
    ));
    assert_eq!(previous.global_params(), &[a]);
    assert_eq!(previous.hlsl_exports(), &[a, b]);
    assert_eq!(previous.known_builtins(), &[a]);
    assert_eq!(previous.annotations_for_target(Some(a)), &[annotation]);
    assert_eq!(previous.annotations_for_target(None), &[]);
    assert_eq!(previous.global_hashed_string_literals(), Some(hashes));
    builder.module_mut().build_mangled_name_map().unwrap();
    assert_eq!(builder.module().find_mangled_name(b"builtin-name"), &[a]);
    let attributed_spelling = builder.get_attributed_type(spelling, &[]).unwrap();
    let invalid = builder
        .add_decoration(b, IrOp::ExportDecoration, &[Some(attributed_spelling)])
        .unwrap();
    assert_eq!(
        builder.module_mut().build_mangled_name_map(),
        Err(IrError::InvalidPayload)
    );
    assert_eq!(builder.module().find_mangled_name(b"builtin-name"), &[a]);
    builder.module_mut().retire_subtree(invalid).unwrap();

    let c = builder.create_global_param(Some(integer)).unwrap();
    assert_eq!(
        builder.module().linking_info().unwrap().global_params(),
        &[a]
    );
    builder.module_mut().invalidate_linking_info();
    let current = builder.module().get_or_create_linking_info().unwrap();
    assert_eq!(current.global_params(), &[a, c]);
    assert_eq!(previous.global_params(), &[a]);
    assert!(!Arc::ptr_eq(&previous, &current));

    builder
        .emit_inst(IrOp::GlobalHashedStringLiterals, None, &[])
        .unwrap();
    builder.module_mut().invalidate_linking_info();
    assert_eq!(
        builder.module().ensure_linking_info(),
        Err(IrError::DuplicateValue)
    );
    assert!(matches!(
        builder.module().linking_info(),
        Err(IrError::LinkingInfoUnavailable)
    ));
}

#[test]
fn witness_table_creation_reuses_a_numbered_definition_but_entries_follow_each_key() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let interface = builder.create_interface_type(&[]).unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let witness = builder
        .create_witness_table(interface, Some(integer))
        .unwrap();
    let first = builder.create_struct_key().unwrap();
    let second = builder.create_struct_key().unwrap();
    let entry = builder
        .create_witness_table_entry(Some(witness), second, Some(integer))
        .unwrap();
    let detached = builder
        .create_witness_table_entry(None, first, Some(interface))
        .unwrap();
    assert_eq!(
        builder.create_witness_table(interface, Some(integer)),
        Ok(witness)
    );
    let module = builder.module();
    assert_eq!(module.inst(witness).unwrap().parent(), Some(root));
    assert_eq!(
        module.children(witness).unwrap().collect::<Vec<_>>(),
        [entry]
    );
    assert_eq!(
        module.inst(entry).unwrap().operands().collect::<Vec<_>>(),
        [Some(second), Some(integer)]
    );
    assert_eq!(module.inst(detached).unwrap().parent(), None);
}

#[test]
fn loads_unwrap_rate_qualification_and_stores_keep_ordered_memory_attributes() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let group_rate = builder.get_type(IrOp::GroupSharedRate, &[]).unwrap();
    let constexpr = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let qualified_value = builder.get_rate_qualified_type(constexpr, integer).unwrap();
    let ptr = builder
        .get_type(IrOp::PtrType, &[Some(qualified_value)])
        .unwrap();
    let qualified_pointer = builder.get_rate_qualified_type(group_rate, ptr).unwrap();
    let pointer = builder
        .create_global_param(Some(qualified_pointer))
        .unwrap();
    let inferred = builder.emit_load(pointer).unwrap();
    assert_eq!(
        builder.module().inst(inferred).unwrap().full_type(),
        Some(integer)
    );
    let align = builder.get_default_int_value(16).unwrap();
    let scope = builder.get_default_int_value(2).unwrap();
    let aligned = builder
        .emit_load_with_alignment(Some(integer), pointer, Some(align))
        .unwrap();
    let store = builder
        .emit_store_with_memory_scope(pointer, inferred, Some(align), Some(scope))
        .unwrap();
    let copied = builder
        .emit_copy_logical(pointer, pointer, Some(aligned))
        .unwrap();
    let module = builder.module();
    let alignment_attr = module.inst(aligned).unwrap().operand(1).unwrap();
    let store = module.inst(store).unwrap();
    assert_eq!(store.full_type(), None);
    assert_eq!(
        store.operands().take(3).collect::<Vec<_>>(),
        [Some(pointer), Some(inferred), Some(alignment_attr)]
    );
    let memory_scope = module.inst(store.operand(3).unwrap()).unwrap();
    assert_eq!(memory_scope.op(), IrOp::MemoryScopeAttr);
    assert_eq!(memory_scope.operand(0), Some(scope));
    assert_eq!(
        module.inst(copied).unwrap().operands().collect::<Vec<_>>(),
        [Some(pointer), Some(pointer), Some(alignment_attr)]
    );
}

#[test]
fn pointed_to_type_rebuilds_existential_bindings_at_the_pointee() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let interface = builder.create_interface_type(&[]).unwrap();
    let concrete = builder.get_type(IrOp::IntType, &[]).unwrap();
    let witness = builder
        .create_witness_table(interface, Some(concrete))
        .unwrap();
    let pointer = builder.get_type(IrOp::PtrType, &[Some(interface)]).unwrap();
    let bound_ptr = builder
        .get_bind_existentials_type(pointer, &[Some(concrete), Some(witness)])
        .unwrap();
    let actual = builder
        .try_get_pointed_to_type(Some(bound_ptr))
        .unwrap()
        .unwrap();
    let expected = builder
        .get_bound_interface_type(interface, Some(concrete), Some(witness))
        .unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn field_builders_resolve_the_key_and_copy_pointer_qualifiers() {
    use crate::type_system_shared::{AccessQualifier, AddressSpace};
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let aggregate = builder.create_struct_type().unwrap();
    let first = builder.create_struct_key().unwrap();
    let second = builder.create_struct_key().unwrap();
    builder
        .create_struct_field(Some(aggregate), second, float)
        .unwrap();
    builder
        .create_struct_field(Some(aggregate), first, integer)
        .unwrap();
    let value = builder.create_global_param(Some(aggregate)).unwrap();
    let extracted = builder.emit_field_extract(value, first).unwrap();
    assert_eq!(
        builder.module().inst(extracted).unwrap().full_type(),
        Some(integer)
    );
    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let pointer = builder
        .get_pointer_type(
            IrOp::PtrType,
            aggregate,
            AccessQualifier::Read,
            AddressSpace::Uniform,
            Some(layout),
        )
        .unwrap();
    let base = builder.create_global_param(Some(pointer)).unwrap();
    let address = builder.emit_field_address(base, second).unwrap();
    let result = builder.module().inst(address).unwrap().full_type().unwrap();
    assert_eq!(
        builder.module().inst(result).unwrap().operand(0),
        Some(float)
    );
    assert_eq!(
        builder.module().pointer_type_qualifiers(result),
        Ok((
            AccessQualifier::Read as u64,
            AddressSpace::Uniform as u64,
            Some(layout)
        ))
    );

    let class = builder.create_class_type().unwrap();
    builder
        .create_struct_field(Some(class), first, integer)
        .unwrap();
    let instance = builder.create_global_param(Some(class)).unwrap();
    assert!(builder.emit_field_address(instance, first).is_ok());
    assert_eq!(
        builder.emit_field_extract(instance, first),
        Err(IrError::InvalidPayload)
    );

    let attributed = builder.get_attributed_type(aggregate, &[]).unwrap();
    let attributed_value = builder.create_global_param(Some(attributed)).unwrap();
    assert_eq!(
        builder.emit_field_extract(attributed_value, second),
        Err(IrError::InvalidOperand)
    );
    builder
        .create_struct_field(Some(attributed), second, integer)
        .unwrap();
    let projected = builder
        .emit_field_extract(attributed_value, second)
        .unwrap();
    assert_eq!(
        builder.module().inst(projected).unwrap().full_type(),
        Some(integer)
    );
}

#[test]
fn attributed_insertion_parents_preserve_each_native_identity_rule() {
    let mut module = IrModule::new();
    let root = module.root();
    let generic = create(&mut module, root, IrOp::Generic, None, &[]);
    let actual_block = create(&mut module, generic, IrOp::Block, None, &[]);
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    let wrapper = create(
        &mut module,
        function,
        IrOp::AttributedType,
        None,
        &[actual_block],
    );
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(wrapper));
    assert_eq!(builder.insertion_block(), Ok(Some(actual_block)));
    assert_eq!(builder.insertion_function(), Ok(Some(function)));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let local = builder.emit_param(Some(integer)).unwrap();
    let global = builder.create_global_param(Some(integer)).unwrap();
    assert_eq!(
        builder.module().inst(local).unwrap().parent(),
        Some(actual_block)
    );
    assert_eq!(
        builder.module().inst(global).unwrap().parent(),
        Some(wrapper)
    );
}

#[test]
fn explicit_field_address_keeps_pointer_kind_and_propagates_full_width_address_space() {
    use crate::type_system_shared::{AccessQualifier, AddressSpace};

    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let member = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let aggregate = builder.create_struct_type().unwrap();
    let key = builder.create_struct_key().unwrap();
    builder
        .create_struct_field(Some(aggregate), key, member)
        .unwrap();
    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let source_type = builder
        .get_pointer_type(
            IrOp::PtrType,
            aggregate,
            AccessQualifier::Read,
            AddressSpace::UserPointer,
            Some(layout),
        )
        .unwrap();
    let source = builder.create_global_param(Some(source_type)).unwrap();
    let generic = builder
        .get_pointer_type(
            IrOp::RefParamType,
            member,
            AccessQualifier::ReadWrite,
            AddressSpace::Generic,
            None,
        )
        .unwrap();
    let address = builder.emit_field_address_as(generic, source, key).unwrap();
    let actual = builder.module().inst(address).unwrap().full_type().unwrap();
    assert_eq!(
        builder.module().inst(actual).unwrap().op(),
        IrOp::RefParamType
    );
    assert_eq!(
        builder.module().inst(actual).unwrap().operand(0),
        Some(member)
    );
    assert_eq!(
        builder.module().pointer_type_qualifiers(actual),
        Ok((AccessQualifier::Read as u64, 0x1_0000_0001, Some(layout)))
    );

    let explicit = builder
        .get_pointer_type(
            IrOp::RefParamType,
            member,
            AccessQualifier::WriteOnly,
            AddressSpace::UserPointer,
            None,
        )
        .unwrap();
    let same_space = builder
        .emit_field_address_as(explicit, source, key)
        .unwrap();
    assert_eq!(
        builder.module().inst(same_space).unwrap().full_type(),
        Some(explicit)
    );
}

#[test]
fn if_else_builder_preserves_structured_block_order_and_excludes_the_merge_use() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    let condition = builder.get_bool_value(true).unwrap();
    let (branch, yes, no, after) = builder.emit_if_else_with_blocks(condition).unwrap();
    let graph = builder.module();
    assert_eq!(
        graph.children(function).unwrap().collect::<Vec<_>>(),
        [entry, yes, after, no]
    );
    assert_eq!(graph.block_terminator(entry), Ok(Some(branch)));
    assert_eq!(
        graph.inst(branch).unwrap().operands().collect::<Vec<_>>(),
        [Some(condition), Some(yes), Some(no), Some(after)]
    );
    assert_eq!(
        graph.block_successors(entry).unwrap().collect::<Vec<_>>(),
        [Some(yes), Some(no)]
    );
    assert_eq!(graph.predecessor_edges(after).unwrap().count(), 0);
    assert_eq!(builder.insertion_block(), Ok(Some(yes)));

    builder.emit_branch(after, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(no));
    builder.emit_branch(after, &[]).unwrap();
    let incoming = builder
        .module()
        .block_predecessors(after)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(incoming, [Some(no), Some(yes)]);
}

#[test]
fn switch_successors_walk_case_labels_and_predecessors_preserve_duplicate_uses() {
    let mut module = IrModule::new();
    let root = module.root();
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    let entry = create(&mut module, function, IrOp::Block, None, &[]);
    let dest = create(&mut module, function, IrOp::Block, None, &[]);
    let merge = create(&mut module, function, IrOp::Block, None, &[]);
    let target_entry = create(&mut module, function, IrOp::Block, None, &[]);
    let empty_target_entry = create(&mut module, function, IrOp::Block, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    let first = builder.get_default_int_value(1).unwrap();
    let second = builder.get_default_int_value(2).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let branch = builder
        .emit_switch(
            first,
            merge,
            dest,
            &[Some(first), Some(dest), Some(second), Some(dest)],
        )
        .unwrap();
    let graph = builder.module();
    assert_eq!(
        graph.block_successors(entry).unwrap().collect::<Vec<_>>(),
        [Some(dest); 3]
    );
    assert_eq!(
        graph
            .successor_edges(entry)
            .unwrap()
            .map(|edge| edge.slot)
            .collect::<Vec<_>>(),
        [
            UseSlot::Operand(2),
            UseSlot::Operand(4),
            UseSlot::Operand(6)
        ]
    );
    let incoming = graph
        .predecessor_edges(dest)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        incoming
            .iter()
            .map(|edge| (edge.user, edge.slot))
            .collect::<Vec<_>>(),
        [
            (branch, UseSlot::Operand(6)),
            (branch, UseSlot::Operand(4)),
            (branch, UseSlot::Operand(2))
        ]
    );
    assert_eq!(graph.predecessor_edges(merge).unwrap().count(), 0);

    builder.set_insert_location(InsertLocation::AtEnd(target_entry));
    builder
        .emit_inst(
            IrOp::TargetSwitch,
            None,
            &[Some(merge), Some(first), Some(dest)],
        )
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(empty_target_entry));
    builder
        .emit_inst(IrOp::TargetSwitch, None, &[Some(merge)])
        .unwrap();
    assert_eq!(
        builder
            .module()
            .block_successors(target_entry)
            .unwrap()
            .collect::<Vec<_>>(),
        [Some(dest)]
    );
    assert_eq!(
        builder
            .module()
            .block_successors(empty_target_entry)
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn loop_arguments_begin_after_control_labels_and_removing_an_argument_updates_its_use() {
    let mut module = IrModule::new();
    let root = module.root();
    let function = create(&mut module, root, IrOp::Func, None, &[]);
    let entry = create(&mut module, function, IrOp::Block, None, &[]);
    let body = create(&mut module, function, IrOp::Block, None, &[]);
    let exit = create(&mut module, function, IrOp::Block, None, &[]);
    let next = create(&mut module, function, IrOp::Block, None, &[]);
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let first = builder.get_default_int_value(7).unwrap();
    let second = builder.get_default_int_value(12).unwrap();
    let branch = builder
        .emit_loop(body, exit, next, &[Some(first), Some(second)])
        .unwrap();
    let graph = builder.module_mut();
    assert_eq!(
        graph.block_successors(entry).unwrap().collect::<Vec<_>>(),
        [Some(body)]
    );
    assert_eq!(graph.predecessor_edges(exit).unwrap().count(), 0);
    assert_eq!(graph.predecessor_edges(next).unwrap().count(), 0);
    assert_eq!(
        graph.branch_arguments(branch).unwrap().collect::<Vec<_>>(),
        [Some(first), Some(second)]
    );
    graph.remove_branch_argument(branch, 0).unwrap();
    assert_eq!(
        graph.branch_arguments(branch).unwrap().collect::<Vec<_>>(),
        [Some(second)]
    );
    assert_eq!(graph.uses(first).unwrap().count(), 0);
    assert_eq!(
        graph.uses(second).unwrap().collect::<Vec<_>>(),
        [UseId {
            user: branch,
            slot: UseSlot::Operand(3)
        }]
    );
}

#[test]
fn element_address_inherits_groupshared_rate_only_without_an_explicit_space() {
    use crate::type_system_shared::{AccessQualifier, AddressSpace};

    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let extent = builder.get_default_int_value(8).unwrap();
    let index = builder.get_default_int_value(0).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(extent), None)
        .unwrap();
    let group = builder.get_type(IrOp::GroupSharedRate, &[]).unwrap();
    let ptr = builder.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let implicit = builder.get_rate_qualified_type(group, ptr).unwrap();
    let variable = builder.create_global_param(Some(implicit)).unwrap();
    let access = builder.emit_element_address(variable, index).unwrap();
    let ty = builder.module().inst(access).unwrap().full_type().unwrap();
    assert_eq!(builder.module().inst(ty).unwrap().operand(0), Some(integer));
    assert_eq!(
        builder.module().pointer_type_qualifiers(ty),
        Ok((
            AccessQualifier::ReadWrite as u64,
            AddressSpace::GroupShared as u64,
            None
        ))
    );

    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let generic_with_layout = builder
        .get_pointer_type(
            IrOp::PtrType,
            array,
            AccessQualifier::Read,
            AddressSpace::Generic,
            Some(layout),
        )
        .unwrap();
    let qualified = builder
        .get_rate_qualified_type(group, generic_with_layout)
        .unwrap();
    let with_layout = builder.create_global_param(Some(qualified)).unwrap();
    let access = builder.emit_element_address(with_layout, index).unwrap();
    let ty = builder.module().inst(access).unwrap().full_type().unwrap();
    assert_eq!(
        builder.module().pointer_type_qualifiers(ty),
        Ok((
            AccessQualifier::Read as u64,
            AddressSpace::GroupShared as u64,
            Some(layout)
        ))
    );
    let explicit_ptr = builder
        .get_pointer_type(
            IrOp::PtrType,
            array,
            AccessQualifier::Read,
            AddressSpace::Uniform,
            Some(layout),
        )
        .unwrap();
    let explicitly_qualified = builder
        .get_rate_qualified_type(group, explicit_ptr)
        .unwrap();
    let adjusted = builder
        .create_global_param(Some(explicitly_qualified))
        .unwrap();
    let access = builder.emit_element_address(adjusted, index).unwrap();
    let ty = builder.module().inst(access).unwrap().full_type().unwrap();
    assert_eq!(
        builder.module().pointer_type_qualifiers(ty),
        Ok((
            AccessQualifier::Read as u64,
            AddressSpace::Uniform as u64,
            Some(layout)
        ))
    );

    let scalar_ptr = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();
    let scalar = builder.create_global_param(Some(scalar_ptr)).unwrap();
    assert_eq!(builder.emit_element_address(scalar, index), Ok(scalar));
}

#[test]
fn element_extraction_uses_matrix_columns_concrete_pack_index_and_splat_identity() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let f32 = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let rows = builder.get_default_int_value(2).unwrap();
    let columns = builder.get_default_int_value(3).unwrap();
    let index = builder.get_default_int_value(0).unwrap();
    let layout = builder.get_default_int_value(1).unwrap();
    let matrix = builder
        .get_type(IrOp::MatrixType, &[f32, rows, columns, layout].map(Some))
        .unwrap();
    let matrix = builder.create_global_param(Some(matrix)).unwrap();
    let result = builder.emit_element_extract(matrix, index).unwrap();
    let ty = builder.module().inst(result).unwrap().full_type().unwrap();
    assert_eq!(
        builder
            .module()
            .inst(ty)
            .unwrap()
            .operands()
            .collect::<Vec<_>>(),
        [Some(f32), Some(columns)]
    );

    let scalar = builder.get_float_value(f32, 2.0).unwrap();
    let vector = builder.get_vector_type(f32, 3).unwrap();
    let splat = builder
        .emit_make_vector_from_scalar(vector, scalar)
        .unwrap();
    assert_eq!(builder.emit_element_extract_at_index(splat, 1), Ok(scalar));

    let pack = builder
        .emit_make_value_pack_inferred(&[rows, scalar])
        .unwrap();
    let result = builder.emit_element_extract_at_index(pack, 1).unwrap();
    let result = builder.module().inst(result).unwrap();
    assert_eq!(result.op(), IrOp::GetTupleElement);
    assert_eq!(result.full_type(), Some(f32));
}

#[test]
fn swizzle_store_interleaves_matrix_indices_and_does_not_produce_a_value() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let four = builder.get_default_int_value(4).unwrap();
    let layout = builder.get_default_int_value(0).unwrap();
    let matrix = builder
        .get_type(IrOp::MatrixType, &[integer, four, four, layout].map(Some))
        .unwrap();
    let destination = builder.emit_var(matrix, None).unwrap();
    let vector = builder.get_vector_type(integer, 2).unwrap();
    let first = builder.get_default_int_value(50).unwrap();
    let second = builder.get_default_int_value(25).unwrap();
    let source = builder
        .emit_make_vector(Some(vector), &[Some(first), Some(second)])
        .unwrap();
    let store = builder
        .emit_matrix_swizzle_store(destination, source, &[(2, 0), (1, 3)])
        .unwrap();
    let graph = builder.module();
    let inst = graph.inst(store).unwrap();
    assert_eq!(inst.op(), IrOp::MatrixSwizzleStore);
    assert_eq!(inst.full_type(), None);
    assert_eq!(
        inst.operands().take(2).collect::<Vec<_>>(),
        [Some(destination), Some(source)]
    );
    assert_eq!(
        inst.operands()
            .skip(2)
            .map(|id| graph.int_value(id.unwrap()).unwrap())
            .collect::<Vec<_>>(),
        [2, 0, 1, 3]
    );
}

#[test]
fn dynamic_tuple_type_lookup_narrows_index_to_native_width_before_bounds_check() {
    let mut module = IrModule::new();
    let mut builder = IrBuilder::new(&mut module);
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let scalar = builder.get_int_value(integer, 5).unwrap();
    let tuple = builder.emit_make_tuple_inferred(&[scalar]).unwrap();
    let i64_ty = builder.get_type(IrOp::Int64Type, &[]).unwrap();
    let index = builder.get_int_value(i64_ty, 1i64 << 32).unwrap();
    let result = builder.emit_element_extract(tuple, index);
    if usize::BITS == 32 {
        let inst = builder.module().inst(result.unwrap()).unwrap();
        assert_eq!(inst.full_type(), Some(integer));
        assert_eq!(inst.operand(1), Some(index));
    } else {
        assert_eq!(result, Err(IrError::InvalidOperand));
    }
}

#[test]
fn outer_rollback_restores_clone_bindings_and_reused_locations() {
    use crate::ir_clone::{IrCloneEnv, clone_inst, look_up};
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let vector = builder.get_vector_type(int, 3).unwrap();
    let canonical = builder.get_vector_type(float, 3).unwrap();
    builder
        .module_mut()
        .set_source_loc(vector, SourceLoc::from_raw(71))
        .unwrap();
    builder
        .module_mut()
        .set_source_loc(canonical, SourceLoc::from_raw(72))
        .unwrap();
    let function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let block = builder.emit_block().unwrap();
    let ret = builder.emit_return().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let globals: Vec<_> = builder.module().children(root).unwrap().collect();
    let mut env = IrCloneEnv::default();
    env.squash_children_mapping = true;
    env.set_replacement(int, Some(float));
    let failed: Result<(), IrError> = builder.transact(|builder| {
        let copy = clone_inst(&mut env, builder, function)?.unwrap();
        assert_ne!(function, copy);
        assert_eq!(
            look_up(Some(&env), block),
            builder.module().children(copy)?.next()
        );
        assert!(look_up(Some(&env), ret).is_some());
        assert_eq!(clone_inst(&mut env, builder, vector)?, Some(canonical));
        assert_eq!(builder.module().require(canonical)?.source_loc.raw(), 71);
        Err(IrError::InvalidOperand)
    });
    assert_eq!(failed, Err(IrError::InvalidOperand));
    for old in [function, block, ret, vector] {
        assert_eq!(look_up(Some(&env), old), None);
    }
    assert_eq!(look_up(Some(&env), int), Some(float));
    assert_eq!(
        builder
            .module()
            .require(canonical)
            .unwrap()
            .source_loc
            .raw(),
        72
    );
    assert_eq!(
        builder.module().children(root).unwrap().collect::<Vec<_>>(),
        globals
    );
    let fresh = clone_inst(&mut env, &mut builder, function)
        .unwrap()
        .unwrap();
    assert_eq!(
        builder.module().require(fresh).unwrap().parent(),
        Some(root)
    );
}

#[test]
fn deferred_param_type_is_the_explicit_clone_binding() {
    use crate::ir_clone::{IrCloneEnv, clone_inst, look_up};
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let half = builder.get_type(IrOp::HalfType, &[]).unwrap();
    let function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    builder.emit_block().unwrap();
    let param = builder.emit_param(Some(int)).unwrap();
    builder.emit_return().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    builder.module_mut().replace_uses(float, half).unwrap();
    assert_eq!(
        builder.module().resolve_replacement(Some(float)),
        Some(half)
    );
    let mut env = IrCloneEnv::default();
    env.squash_children_mapping = true;
    env.set_replacement(int, Some(float));
    clone_inst(&mut env, &mut builder, function)
        .unwrap()
        .unwrap();
    let copy = look_up(Some(&env), param).unwrap();
    assert_eq!(
        builder.module().require(copy).unwrap().full_type(),
        Some(float)
    );
}

#[test]
fn cross_module_cloning_requires_mapped_edges_and_interns_pointer_payloads() {
    use crate::ir_clone::{IrCloneEnv, clone_inst_from, look_up};
    let mut source = IrModule::new();
    let root = source.root();
    let mut builder = IrBuilder::new(&mut source);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(int, 1).unwrap();
    let sum = builder
        .emit_inst(IrOp::Add, Some(int), &[Some(one), Some(one)])
        .unwrap();
    let ptr = builder.get_type(IrOp::PtrType, &[Some(int)]).unwrap();
    let literal = builder.get_ptr_value(ptr, 0x1234).unwrap();
    builder
        .module_mut()
        .set_source_loc(literal, SourceLoc::from_raw(71))
        .unwrap();

    let mut destination = IrModule::new();
    let root = destination.root();
    let mut builder = IrBuilder::new(&mut destination);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let new_int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let mut env = IrCloneEnv::default();
    env.set_replacement(int, Some(new_int));
    assert_eq!(
        clone_inst_from(Some(&source), &mut env, &mut builder, sum),
        Err(IrError::InvalidInstruction)
    );
    assert_eq!(look_up(Some(&env), sum), None);
    let new_one = builder.get_int_value(new_int, 1).unwrap();
    env.set_replacement(one, Some(new_one));
    let copy = clone_inst_from(Some(&source), &mut env, &mut builder, sum)
        .unwrap()
        .unwrap();
    let inst = builder.module().require(copy).unwrap();
    assert_eq!(inst.full_type(), Some(new_int));
    assert!(inst.operands().eq([Some(new_one), Some(new_one)]));
    let new_ptr = builder.get_type(IrOp::PtrType, &[Some(new_int)]).unwrap();
    let existing = builder.get_ptr_value(new_ptr, 0x1234).unwrap();
    builder
        .module_mut()
        .set_source_loc(existing, SourceLoc::from_raw(72))
        .unwrap();
    env.set_replacement(ptr, Some(new_ptr));
    assert_eq!(
        clone_inst_from(Some(&source), &mut env, &mut builder, literal),
        Ok(Some(existing))
    );
    assert_eq!(
        builder.module().require(existing).unwrap().source_loc.raw(),
        72
    );
}

#[test]
fn clone_scope_distinguishes_missing_and_null_bindings_in_local_order() {
    use crate::ir_clone::{IrCloneEnv, clone_inst, find_clone_for_operand, look_up};

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let a = builder.get_type(IrOp::IntType, &[]).unwrap();
    let b = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let mut parent = IrCloneEnv::default();
    parent.set_replacement(a, Some(b));
    let mut local = IrCloneEnv::default();
    local.parent = Some(&parent);
    assert_eq!(local.local_mapping(a), None);
    assert_eq!(look_up(Some(&local), a), Some(b));
    local.set_replacement(a, None);
    local.set_replacement(b, Some(a));
    assert_eq!(look_up(Some(&local), a), None);
    assert_eq!(find_clone_for_operand(Some(&local), Some(a)), Some(a));
    assert_eq!(clone_inst(&mut local, &mut builder, a), Ok(None));
    let failed: Result<(), IrError> = builder.transact(|builder| {
        let new = builder.create_func()?;
        local.set_replacement_in(builder, a, Some(new));
        local.set_replacement_in(builder, new, None);
        assert_eq!(
            local.local_bindings(),
            [(a, Some(new)), (b, Some(a)), (new, None)]
        );
        Err(IrError::InvalidOperand)
    });
    assert_eq!(failed, Err(IrError::InvalidOperand));
    assert_eq!(local.local_bindings(), [(a, None), (b, Some(a))]);
    let c = builder.get_type(IrOp::HalfType, &[]).unwrap();
    local.set_replacement(c, Some(c));
    assert_eq!(local.remove_local_mapping(a), Some(None));
    assert_eq!(local.local_bindings(), [(c, Some(c)), (b, Some(a))]);
    assert_eq!(look_up(Some(&local), a), Some(b));
}

#[test]
fn migration_failure_restores_seeded_bindings_and_discards_local_numbering() {
    use crate::ir_util::GenericChildrenMigrationContext;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(int, 1).unwrap();
    let src = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(src));
    builder.emit_block().unwrap();
    let a = builder.emit_param(Some(int)).unwrap();
    let sum = builder.emit_add(int, a, one).unwrap();
    let diff = builder.emit_sub(int, sum, one).unwrap();
    builder.emit_return_value(Some(diff)).unwrap();

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let dst = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(dst));
    let dst_block = builder.emit_block().unwrap();
    let b = builder.emit_param(Some(int)).unwrap();
    let first = builder.emit_add(int, b, one).unwrap();
    let stop = builder.emit_return_value(Some(first)).unwrap();
    builder.set_insert_location(InsertLocation::Before(stop));
    let mut migration = GenericChildrenMigrationContext::default();
    migration
        .init(builder.module(), Some(src), Some(dst), Some(stop))
        .unwrap();
    let bindings = migration.clone_env.local_bindings();
    let failed: Result<(), IrError> = builder.transact(|builder| {
        assert_eq!(migration.clone_inst(builder, sum)?, Some(first));
        let copy = migration.clone_inst(builder, diff)?.unwrap();
        assert_eq!(builder.module().require(copy)?.operand(0), Some(first));
        Err(IrError::InvalidOperand)
    });
    assert_eq!(failed, Err(IrError::InvalidOperand));
    assert_eq!(migration.clone_env.local_bindings(), bindings);
    assert_eq!(
        builder
            .module()
            .children(dst_block)
            .unwrap()
            .collect::<Vec<_>>(),
        [b, first, stop]
    );
    assert_eq!(migration.clone_inst(&mut builder, sum), Ok(Some(first)));
    let separate = builder.emit_sub(int, first, one).unwrap();
    assert_eq!(
        migration.deduplicate(&mut builder, Some(separate)),
        Ok(Some(separate))
    );
    assert_eq!(migration.clone_inst(&mut builder, diff), Ok(Some(separate)));
}

#[test]
fn local_deduplication_can_rewrite_a_numbered_pointer_without_merging_its_users() {
    use crate::ir_util::DeduplicateContext;
    let mut module = IrModule::new();
    let root = module.root();
    let first = module.allocate_inst(IrOp::IntType, 0).unwrap();
    module.insert(first, InsertLocation::AtEnd(root)).unwrap();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let second = builder.get_type(IrOp::IntType, &[]).unwrap();
    assert_ne!(first, second);
    let pointer = builder.get_type(IrOp::PtrType, &[Some(second)]).unwrap();
    let mut context = DeduplicateContext::default();
    assert_eq!(
        context.deduplicate(&mut builder, Some(first), |_, _| Ok(true)),
        Ok(Some(first))
    );
    assert_eq!(
        context.deduplicate(&mut builder, Some(pointer), |_, _| Ok(true)),
        Ok(Some(pointer))
    );
    assert_eq!(
        builder.module().require(pointer).unwrap().operand(0),
        Some(first)
    );
    assert_eq!(builder.get_type(IrOp::PtrType, &[Some(first)]), Ok(pointer));
    let other = builder.get_type(IrOp::PtrType, &[Some(second)]).unwrap();
    assert_ne!(other, pointer);
    let user = builder.create_global_param(Some(other)).unwrap();
    // A fresh local context can rewrite the second pointer even though a canonical
    // representative for its new shape already exists in the module.
    let mut occupied = DeduplicateContext::default();
    occupied
        .deduplicate(&mut builder, Some(first), |_, _| Ok(true))
        .unwrap();
    assert_eq!(
        occupied.deduplicate(&mut builder, Some(other), |_, _| Ok(true)),
        Ok(Some(other))
    );
    assert_eq!(
        builder.module().require(other).unwrap().operand(0),
        Some(first)
    );
    assert_eq!(
        builder.module().require(user).unwrap().full_type(),
        Some(other)
    );
    assert_eq!(builder.get_type(IrOp::PtrType, &[Some(first)]), Ok(pointer));
}

#[test]
fn dead_code_rollback_restores_phi_edges_epochs_and_cached_dominance() {
    use crate::ir_dce::eliminate_dead_code_from;
    use std::sync::Arc;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let f = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(f));
    let entry = builder.emit_block().unwrap();
    let merge = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let param = builder.emit_param(Some(int)).unwrap();
    let add = builder.emit_add(int, param, param).unwrap();
    let branch = builder
        .emit_branch(merge, &[Some(add), Some(param), Some(param)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(merge));
    let unused = builder.emit_param(Some(int)).unwrap();
    let second = builder.emit_param(Some(int)).unwrap();
    let third = builder.emit_param(Some(int)).unwrap();
    let result = builder.emit_add(int, second, third).unwrap();
    builder.emit_return_value(Some(result)).unwrap();
    builder.module_mut().set_scratch_data(add, 12345).unwrap();
    let order: Vec<_> = builder.module().uses(param).unwrap().collect();
    let tree = builder
        .module_mut()
        .find_or_create_dominator_tree(f)
        .unwrap()
        .unwrap();
    let failed: Result<(), IrError> = builder.transact(|builder| {
        assert!(eliminate_dead_code_from(builder, f, Default::default())?);
        assert!(builder.module().inst(add).is_none());
        assert!(builder.module().inst(unused).is_none());
        assert!(
            builder
                .module()
                .branch_arguments(branch)?
                .eq([Some(param), Some(param)])
        );
        assert!(builder.module().find_dominator_tree(f).is_none());
        Err(IrError::InvalidOperand)
    });
    assert_eq!(failed, Err(IrError::InvalidOperand));
    let graph = builder.module();
    assert_eq!(graph.require(add).unwrap().scratch_data, 12345);
    assert!(
        graph
            .block_params(merge)
            .unwrap()
            .eq([unused, second, third])
    );
    assert!(
        graph
            .branch_arguments(branch)
            .unwrap()
            .eq([Some(add), Some(param), Some(param)])
    );
    assert!(graph.uses(param).unwrap().eq(order));
    assert!(Arc::ptr_eq(&tree, &graph.find_dominator_tree(f).unwrap()));
    assert_eq!(
        eliminate_dead_code_from(&mut builder, f, Default::default()),
        Ok(true)
    );
    assert_eq!(
        eliminate_dead_code_from(&mut builder, f, Default::default()),
        Ok(false)
    );
}

#[test]
fn dead_code_weak_slots_and_layout_policy() {
    use crate::ir_dce::{
        IrDeadCodeEliminationOptions, is_weak_reference_operand,
        should_inst_be_live_if_parent_is_live,
    };
    for (op, expected) in [
        (IrOp::WeakUse, [true, true, true]),
        (IrOp::ReportCheckpointStore, [false, false, true]),
        (IrOp::Annotation, [true, false, false]),
        (IrOp::CompilerDictionaryEntry, [true, false, true]),
        (IrOp::CompilerDictionaryValue, [true, true, true]),
        (IrOp::BoundInterfaceType, [false, false, false]),
    ] {
        assert_eq!(
            [0, 1, 2].map(|index| is_weak_reference_operand(op, index)),
            expected
        );
    }
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let ty = builder.create_struct_type().unwrap();
    let layout = builder
        .get_type_layout(IrOp::StructTypeLayout, &[])
        .unwrap();
    builder
        .add_decoration(ty, IrOp::LayoutDecoration, &[Some(layout)])
        .unwrap();
    let global = builder.create_global_param(Some(ty)).unwrap();
    let mut opts = IrDeadCodeEliminationOptions::default();
    assert_eq!(
        should_inst_be_live_if_parent_is_live(&mut module, ty, &mut opts),
        Ok(false)
    );
    assert_eq!(
        should_inst_be_live_if_parent_is_live(&mut module, global, &mut opts),
        Ok(true)
    );
    opts.keep_layouts_alive = true;
    opts.keep_global_params_alive = false;
    opts.use_fast_analysis = true;
    assert_eq!(
        should_inst_be_live_if_parent_is_live(&mut module, ty, &mut opts),
        Ok(true)
    );
    assert_eq!(
        should_inst_be_live_if_parent_is_live(&mut module, global, &mut opts),
        Ok(false)
    );
}

#[test]
fn hoisting_a_generic_function_splits_the_type_generic_and_preserves_the_original() {
    use crate::ir_util::hoist_value_from_generic;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let kind = builder.get_type(IrOp::TypeKind, &[]).unwrap();
    let outer = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(outer));
    let block = builder.emit_block().unwrap();
    let t = builder.emit_param(Some(kind)).unwrap();
    let func_type = builder.get_func_type(t, &[t], None).unwrap();
    let f = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(f, Some(func_type))
        .unwrap();
    builder.emit_return_value(Some(f)).unwrap();
    let (lifted, replacement) = hoist_value_from_generic(&mut builder, f, false).unwrap();
    assert_eq!(replacement, None);
    assert_eq!(builder.insert_location(), InsertLocation::AtEnd(block));
    let graph = builder.module();
    assert_eq!(graph.generic_return_value(outer), Ok(Some(f)));
    let type_generic = graph.require(lifted).unwrap().full_type().unwrap();
    assert_eq!(graph.require(type_generic).unwrap().op(), IrOp::Generic);
    assert_eq!(graph.require(type_generic).unwrap().full_type(), Some(kind));
    let type_result = graph.generic_return_value(type_generic).unwrap().unwrap();
    let func_result = graph.generic_return_value(lifted).unwrap().unwrap();
    assert_eq!(graph.require(type_result).unwrap().op(), IrOp::FuncType);
    assert_eq!(graph.require(func_result).unwrap().op(), IrOp::Func);
    let copy_type = graph.require(func_result).unwrap().full_type().unwrap();
    assert_ne!(copy_type, type_result);
    assert_eq!(graph.find_outer_generic(Some(copy_type)), Ok(Some(lifted)));
    assert_eq!(
        graph.find_outer_generic(Some(type_result)),
        Ok(Some(type_generic))
    );
    assert_eq!(
        hoist_value_from_generic(&mut builder, kind, true),
        Ok((kind, None))
    );
}

#[test]
fn def_use_rejects_a_clone_still_bound_to_a_local_type_and_reverts_prior_repairs() {
    use crate::ir_util::legalize_def_use;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let interface = builder.create_interface_type(&[]).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let flag = builder.get_bool_value(true).unwrap();
    let func = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(func));
    let entry = builder.emit_block().unwrap();
    let (_, yes, no, merge) = builder.emit_if_else_with_blocks(flag).unwrap();
    let first = builder.emit_add(integer, one, one).unwrap();
    // A block-local type producer fixes its optional type's earliest legal position.
    let temp = builder.emit_var(interface, None).unwrap();
    let existential = builder.emit_load(temp).unwrap();
    let local = builder.emit_extract_existential_type(existential).unwrap();
    let wrapped = builder
        .get_type(IrOp::OptionalType, &[Some(local)])
        .unwrap();
    assert_eq!(
        builder.module().require(wrapped).unwrap().parent(),
        Some(yes)
    );
    builder.emit_branch(merge, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(no));
    builder.emit_branch(merge, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(merge));
    let use_first = builder.emit_add(integer, first, one).unwrap();
    let ret = builder.emit_return_value(Some(wrapped)).unwrap();
    let snapshot = |module: &IrModule| {
        [root, entry, yes, no, merge].map(|id| module.children(id).unwrap().collect::<Vec<_>>())
    };
    let before = snapshot(&module);
    let uses = module.uses(first).unwrap().collect::<Vec<_>>();
    assert_eq!(
        legalize_def_use(&mut module, func, compile_target::SPIRV, false),
        Err(IrError::InvalidHoistScope)
    );
    assert_eq!(snapshot(&module), before);
    assert_eq!(module.uses(first).unwrap().collect::<Vec<_>>(), uses);
    assert_eq!(module.require(use_first).unwrap().operand(0), Some(first));
    assert_eq!(module.require(ret).unwrap().operand(0), Some(wrapped));
}

#[test]
fn use_traversal_skips_retargeted_and_retired_users_and_excludes_new_edges() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(int, 1).unwrap();
    let two = builder.get_int_value(int, 2).unwrap();
    let func = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(func));
    builder.emit_block().unwrap();
    let value = builder.emit_add(int, one, two).unwrap();
    let retired = builder.emit_add(int, value, one).unwrap();
    let redirected = builder.emit_sub(int, value, two).unwrap();
    let first = builder.emit_add(int, value, two).unwrap();
    let mut visited = Vec::new();
    builder
        .traverse_uses(value, |builder, edge| {
            visited.push(edge.user);
            builder.retire_siblings(&[retired])?;
            builder.replace_operand(
                UseId {
                    user: redirected,
                    slot: UseSlot::Operand(0),
                },
                Some(one),
            )?;
            builder.emit_sub(int, value, one)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(visited, [first]);
    assert_eq!(module.uses(value).unwrap().count(), 2);
    assert!(module.inst(retired).is_none());
    assert_eq!(module.require(redirected).unwrap().operand(0), Some(one));
}

#[test]
fn block_visitor_edits_in_place_and_observes_new_successors_in_list_order() {
    use crate::ir_util::over_all_blocks;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let first = builder.create_func().unwrap();
    let second = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(first));
    let entry = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(second));
    let last = builder.emit_block().unwrap();
    let mut added = None;
    let mut seen = Vec::new();
    over_all_blocks(&mut builder, |builder, block| {
        seen.push(block);
        builder.set_insert_location(InsertLocation::AtEnd(block));
        if block == entry {
            let successor = builder.create_block()?;
            builder.emit_branch(successor, &[])?;
            builder.insert_block(successor)?;
            added = Some(successor);
        } else {
            builder.emit_return()?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, [entry, added.unwrap(), last]);
    for block in seen {
        assert!(module.block_terminator(block).unwrap().is_some());
    }
}

#[test]
fn variadic_arguments_unpack_only_a_single_struct_at_the_tail() {
    use crate::ir_util::collect_flattened_variadic_operands;
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let first = builder.get_default_int_value(1).unwrap();
    let second = builder.get_default_int_value(2).unwrap();
    let inner = builder.emit_make_struct(None, &[Some(first)]).unwrap();
    let outer = builder
        .emit_make_struct(None, &[Some(inner), Some(second)])
        .unwrap();
    let call = builder
        .emit_inst(IrOp::Call, None, &[Some(first), Some(outer)])
        .unwrap();
    let mut out = vec![Some(first)];
    collect_flattened_variadic_operands(
        &module,
        module.require(call).unwrap().operands(),
        1,
        &mut out,
    )
    .unwrap();
    assert_eq!(out, [Some(first), Some(inner), Some(second)]);
    collect_flattened_variadic_operands(&module, [Some(outer), None].into_iter(), 0, &mut out)
        .unwrap();
    assert_eq!(&out[3..], &[Some(outer), None]);
    assert_eq!(
        collect_flattened_variadic_operands(&module, [].into_iter(), 1, &mut out),
        Err(IrError::InvalidOperand)
    );
}

#[test]
fn layout_offset_signed_addition_preserves_zero_and_rejects_underflow() {
    for (initial, delta, expected) in [
        (usize::MAX, 0isize, usize::MAX),
        (3, -3, 0),
        (3, -4, LayoutOffset::INVALID.raw()),
        (LayoutSize::MAX_FINITE, 1, LayoutOffset::INVALID.raw()),
        (LayoutOffset::INVALID.raw(), -1, LayoutOffset::INVALID.raw()),
    ] {
        let mut offset = LayoutOffset::from_raw(initial);
        offset += delta;
        assert_eq!(offset.raw(), expected);
    }
}

#[test]
fn signature_and_debug_repairs_roll_back_with_the_enclosing_specialization() {
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let original = builder.get_func_type(integer, &[], None).unwrap();
    let function = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(function, Some(original))
        .unwrap();
    let debug = builder
        .emit_debug_function(None, None, None, None, original, None)
        .unwrap();
    let decoration = builder
        .add_decoration(function, IrOp::DebugFuncDecoration, &[Some(debug)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    builder.emit_param(Some(integer)).unwrap();
    let globals = builder.module().children(root).unwrap().collect::<Vec<_>>();
    let failed: Result<(), IrError> = builder.transact(|builder| {
        builder.fix_up_func_type(function)?;
        builder.fix_up_debug_func_type(function)?;
        assert_eq!(builder.insertion_block()?, Some(entry));
        let m = builder.module();
        assert_eq!(m.function_params(function)?.len(), 1);
        assert!(m.inst(decoration).is_none());
        let replacement = m
            .find_decoration(function, IrOp::DebugFuncDecoration)?
            .unwrap();
        let new = m.require(replacement)?.required_operand(0)?;
        assert_ne!(new, debug);
        assert_eq!(
            m.require(new)?.operands().collect::<Vec<_>>(),
            [None, None, None, None, m.data_type(function)?]
        );
        Err(IrError::InvalidOperand)
    });
    assert_eq!(failed, Err(IrError::InvalidOperand));
    let m = builder.module();
    assert_eq!(m.children(root).unwrap().collect::<Vec<_>>(), globals);
    assert_eq!(m.data_type(function).unwrap(), Some(original));
    assert_eq!(
        m.find_decoration(function, IrOp::DebugFuncDecoration)
            .unwrap(),
        Some(decoration)
    );
    assert_eq!(m.require(decoration).unwrap().operand(0), Some(debug));
    builder.fix_up_func_type(function).unwrap();
    builder.fix_up_debug_func_type(function).unwrap();
    assert_eq!(builder.module().function_params(function).unwrap().len(), 1);
}

#[test]
fn strip_failure_keeps_source_locations_and_referenced_decorations() {
    use crate::ir_strip::{IrStripOptions, strip_front_end_only_instructions};
    let mut module = IrModule::new();
    let root = module.root();
    let ty = create(&mut module, root, IrOp::IntType, None, &[]);
    let hint = create(&mut module, ty, IrOp::NameHintDecoration, None, &[ty]);
    let user = create(&mut module, root, IrOp::GlobalParam, Some(ty), &[hint]);
    let location = SourceLoc::from_raw(41);
    module.set_source_loc(root, location).unwrap();
    module.set_source_loc(ty, location).unwrap();
    let options = IrStripOptions {
        should_strip_name_hints: true,
        strip_source_locs: true,
    };
    assert_eq!(
        strip_front_end_only_instructions(&mut module, options),
        Err(IrError::LiveUse)
    );
    assert_eq!(module.require(root).unwrap().source_loc, location);
    assert_eq!(module.require(ty).unwrap().source_loc, location);
    assert_eq!(module.require(user).unwrap().operand(0), Some(hint));
    module.retire_subtree(user).unwrap();
    strip_front_end_only_instructions(&mut module, options).unwrap();
    assert!(!module.require(root).unwrap().source_loc.is_valid());
    assert!(module.inst(hint).is_none());
}

#[test]
fn bounds_check_rejects_missing_index_slots() {
    use crate::check_out_of_bound_access::check_for_out_of_bound_access;
    for op in [IrOp::GetElement, IrOp::GetElementPtr] {
        let mut module = IrModule::new();
        let root = module.root();
        let func = create(&mut module, root, IrOp::Func, None, &[]);
        let block = create(&mut module, func, IrOp::Block, None, &[]);
        let base = create(&mut module, block, IrOp::Param, None, &[]);
        create(&mut module, block, op, None, &[base]);
        let mut sink = DiagnosticSink::default();
        assert!(matches!(
            check_for_out_of_bound_access(&module, &mut sink),
            Err(IrDiagnosticError::Ir(IrError::InvalidOperand))
        ));
        assert_eq!(sink.error_count(), 0);
    }
}

#[test]
fn validation_checks_dominance_before_and_after_rewriting_a_diamond() {
    use crate::{
        compiler_options::{CompilerOptionName, CompilerOptionSet},
        ir_validate::*,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let ty = create(&mut m, root, IrOp::IntType, None, &[]);
    let func = create(&mut m, root, IrOp::Func, None, &[]);
    let [entry, left, right, merge] =
        std::array::from_fn(|_| create(&mut m, func, IrOp::Block, None, &[]));
    let condition = create(&mut m, entry, IrOp::Param, Some(ty), &[]);
    create(
        &mut m,
        entry,
        IrOp::ConditionalBranch,
        None,
        &[condition, left, right],
    );
    let value = create(&mut m, left, IrOp::Neg, Some(ty), &[condition]);
    create(&mut m, left, IrOp::UnconditionalBranch, None, &[merge]);
    let branch = create(&mut m, right, IrOp::UnconditionalBranch, None, &[merge]);
    let ret = create(&mut m, merge, IrOp::Return, None, &[value]);
    let mut options = CompilerOptionSet::default();
    let mut sink = DiagnosticSink::default();
    validate_ir_module_for_request(&options, &m, &mut sink).unwrap();
    assert_eq!(sink.error_count(), 0);
    options.set(CompilerOptionName::ValidateIr, true);
    assert!(matches!(
        validate_ir_module_for_request(&options, &m, &mut sink),
        Err(IrDiagnosticError::Emission(_))
    ));
    assert_eq!(sink.error_count(), 1);
    m.set_operand(ret, 0, Some(condition)).unwrap();
    validate_ir_module_for_request(&options, &m, &mut sink).unwrap();
    validate_ir_inst(&m, func).unwrap();
    let other = create(&mut m, root, IrOp::Func, None, &[]);
    let foreign = create(&mut m, other, IrOp::Block, None, &[]);
    create(&mut m, foreign, IrOp::Return, None, &[]);
    m.set_operand(branch, 0, Some(foreign)).unwrap();
    assert!(matches!(
        validate_ir_module(&m, &mut sink),
        Err(IrDiagnosticError::Emission(_))
    ));
    assert_eq!(sink.error_count(), 2);
}

#[test]
fn ir_validation_distinguishes_null_from_uninitialized_and_rejects_lexical_cycles() {
    use crate::ir_validate::validate_ir_module;
    let mut m = IrModule::new();
    let root = m.root();
    let raw = m.allocate_inst(IrOp::GlobalConstant, 1).unwrap();
    m.insert(raw, InsertLocation::AtEnd(root)).unwrap();
    let mut sink = DiagnosticSink::default();
    assert!(matches!(
        validate_ir_module(&m, &mut sink),
        Err(IrDiagnosticError::Emission(_))
    ));
    m.init_use(
        UseId {
            user: raw,
            slot: UseSlot::Operand(0),
        },
        None,
    )
    .unwrap();
    validate_ir_module(&m, &mut sink).unwrap();
    let source = create(&mut m, root, IrOp::DebugSource, None, &[]);
    let line = create(&mut m, root, IrOp::IntLit, None, &[]);
    let scope = create(&mut m, root, IrOp::DebugFunction, None, &[]);
    let first = create(
        &mut m,
        root,
        IrOp::DebugLexicalBlock,
        None,
        &[source, line, line, scope],
    );
    let nested = create(
        &mut m,
        root,
        IrOp::DebugLexicalBlock,
        None,
        &[source, line, line, first],
    );
    create(&mut m, root, IrOp::DebugScope, None, &[nested]);
    validate_ir_module(&m, &mut sink).unwrap();
    m.set_operand(first, 3, Some(nested)).unwrap();
    assert!(matches!(
        validate_ir_module(&m, &mut sink),
        Err(IrDiagnosticError::Emission(_))
    ));
    assert_eq!(sink.error_count(), 2);
}

#[cfg(debug_assertions)]
#[test]
fn insertion_validation_restores_the_outer_policy_after_unwinding() {
    use crate::ir_validate::{disable_ir_validation_scope, enable_ir_validation_scope};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut m = IrModule::new();
    let root = m.root();
    let raw = m.allocate_inst(IrOp::GlobalConstant, 1).unwrap();
    let insert = |module: &mut IrModule| module.insert(raw, InsertLocation::AtEnd(root)).unwrap();
    let failed = catch_unwind(AssertUnwindSafe(|| {
        let _enabled = enable_ir_validation_scope();
        {
            let _disabled = disable_ir_validation_scope();
            insert(&mut m);
        }
        insert(&mut m);
    }));
    assert!(failed.is_err());
    insert(&mut m);
}

#[test]
fn reachability_propagates_loop_origins_across_bitset_words() {
    use crate::ir_reachability::ReachabilityContext;
    let mut m = IrModule::new();
    let root = m.root();
    let func = create(&mut m, root, IrOp::Func, None, &[]);
    let empty = ReachabilityContext::new(&m, func).unwrap();
    let blocks: [InstId; 130] =
        std::array::from_fn(|_| create(&mut m, func, IrOp::Block, None, &[]));
    for pair in blocks.windows(2) {
        create(&mut m, pair[0], IrOp::UnconditionalBranch, None, &[pair[1]]);
    }
    create(
        &mut m,
        blocks[129],
        IrOp::UnconditionalBranch,
        None,
        &[blocks[63]],
    );
    assert!(empty.is_block_reachable(Some(blocks[129]), Some(blocks[0])));
    let reach = ReachabilityContext::new(&m, func).unwrap();
    for (src, &from) in blocks.iter().enumerate() {
        for (dst, &to) in blocks.iter().enumerate() {
            assert_eq!(
                reach.is_block_reachable(Some(from), Some(to)),
                src < dst || dst >= 63,
                "{src} -> {dst}"
            );
        }
    }
}

#[test]
fn recursion_stops_each_frame_before_a_malformed_tail() {
    use crate::{ir_check_recursion::*, type_text_util::compile_target};
    let mut m = IrModule::new();
    let root = m.root();
    let structure = create(&mut m, root, IrOp::StructType, None, &[]);
    let key = create(&mut m, root, IrOp::StructKey, None, &[]);
    create(
        &mut m,
        structure,
        IrOp::StructField,
        None,
        &[key, structure],
    );
    create(&mut m, structure, IrOp::StructField, None, &[key]);
    assert_eq!(is_type_recursive(&m, structure), Ok(true));
    let func = create(&mut m, root, IrOp::Func, None, &[]);
    let block = create(&mut m, func, IrOp::Block, None, &[]);
    create(&mut m, block, IrOp::Call, None, &[func]);
    create(&mut m, block, IrOp::Call, None, &[]);
    let mut sink = DiagnosticSink::default();
    check_for_recursive_types(&m, &mut sink).unwrap();
    check_for_recursive_functions(&m, compile_target::SPIRV, &mut sink).unwrap();
    assert_eq!(sink.error_count(), 2);
}

#[test]
fn only_rich_diagnostics_render_a_null_instruction_as_unknown() {
    let mut m = IrModule::new();
    let root = m.root();
    let unnamed = create(&mut m, root, IrOp::Func, None, &[]);
    let mut raw = Vec::new();
    m.append_diagnostic_arg(None, &mut raw).unwrap();
    assert!(raw.is_empty());
    let missing = m.diagnostic_subject(None).unwrap();
    assert!(!missing.diagnostic_location().is_valid());
    missing.append_diagnostic_text(&mut raw);
    assert_eq!(raw, b"<unknown>");
    raw.clear();
    m.diagnostic_subject(unnamed)
        .unwrap()
        .append_diagnostic_text(&mut raw);
    assert!(raw.is_empty());
}

#[test]
fn uniform_load_legalization_rolls_back_prior_field_loads_on_malformed_layout() {
    use crate::ir_legalize_uniform_buffer_load::legalize_uniform_buffer_load;
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let integer = b.get_type(IrOp::IntType, &[]).unwrap();
    let [good, bad] = std::array::from_fn(|_| b.create_struct_type().unwrap());
    let key = b.create_struct_key().unwrap();
    b.create_struct_field(Some(good), key, integer).unwrap();
    create(b.module_mut(), bad, IrOp::StructField, None, &[key]);
    let [one, two] = [good, bad].map(|ty| {
        let buffer = b.get_type(IrOp::ConstantBufferType, &[Some(ty)]).unwrap();
        b.create_global_param(Some(buffer)).unwrap()
    });
    let func = b.create_func().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(func));
    let block = b.emit_block().unwrap();
    let first = b.emit_load_as(Some(good), one).unwrap();
    let second = b.emit_load_as(Some(bad), two).unwrap();
    let ret = b.emit_return_value(Some(first)).unwrap();
    let original = m.children(root).unwrap().collect::<Vec<_>>();
    assert_eq!(
        legalize_uniform_buffer_load(&mut m),
        Err(IrError::InvalidOperand)
    );
    assert!(m.children(root).unwrap().eq(original));
    assert!(m.children(block).unwrap().eq([first, second, ret]));
    assert_eq!(m.require(ret).unwrap().operand(0), Some(first));
}

#[test]
fn ir_layout_preserves_cached_target_results_and_failed_field_offsets() {
    use crate::ir_layout::*;
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let string = b.get_type(IrOp::StringType, &[]).unwrap();
    let ptr = b.get_type(IrOp::IntPtrType, &[]).unwrap();
    let ty = b.create_struct_type().unwrap();
    let key = b.create_struct_key().unwrap();
    let first = b.create_struct_field(Some(ty), key, ptr).unwrap();
    let key = b.create_struct_key().unwrap();
    let second = b.create_struct_field(Some(ty), key, string).unwrap();
    let mut target = LayoutTarget {
        target: compile_target::CPP_SOURCE,
        pointer_size: 4,
        string_layout: None,
        bindless_texture_nv: false,
    };
    assert_eq!(
        get_natural_size_and_alignment(&mut m, None, ptr),
        Err(LayoutError::Unavailable)
    );
    assert_eq!(
        get_natural_offset(&mut m, Some(target), second),
        Err(LayoutError::Unavailable)
    );
    assert_eq!(get_natural_offset(&mut m, None, first), Ok(0));
    assert!(
        find_size_and_alignment_decoration_for_layout(&m, ty, TypeLayoutRuleName::Natural)
            .unwrap()
            .is_none()
    );
    target.pointer_size = 8;
    target.string_layout = Some(SizeAndAlignment::new(12, 4));
    assert_eq!(
        get_natural_size_and_alignment(&mut m, Some(target), ptr),
        Ok(SizeAndAlignment::new(4, 4))
    );
    assert_eq!(
        get_std430_size_and_alignment(&mut m, Some(target), ptr),
        Ok(SizeAndAlignment::new(8, 8))
    );
    assert_eq!(get_natural_offset(&mut m, Some(target), second), Ok(4));
    assert_eq!(get_std430_offset(&mut m, Some(target), second), Ok(8));
    assert_eq!(
        get_natural_size_and_alignment(&mut m, None, ty),
        Ok(SizeAndAlignment::new(16, 4))
    );
}

#[test]
fn atomic_layout_retains_offsets_before_a_missing_field_slot() {
    use crate::ir_layout::*;
    let mut m = IrModule::new();
    let root = m.root();
    let ty = create(&mut m, root, IrOp::StructType, None, &[]);
    let key = create(&mut m, root, IrOp::StructKey, None, &[]);
    let int = create(&mut m, root, IrOp::IntType, None, &[]);
    let first = create(&mut m, ty, IrOp::StructField, None, &[key, int]);
    create(&mut m, ty, IrOp::StructField, None, &[key]);
    // Atomic layout calculates its element directly, so the recursion
    // precheck on the wrapper does not visit the malformed field.
    let atomic = create(&mut m, root, IrOp::AtomicType, None, &[ty]);
    assert_eq!(
        get_natural_size_and_alignment(&mut m, None, atomic),
        Err(LayoutError::Ir(IrError::InvalidOperand))
    );
    assert_eq!(get_natural_offset(&mut m, None, first), Ok(0));
}

#[test]
fn varying_resolution_rolls_back_earlier_replacements_on_missing_reference_operand() {
    use crate::ir_resolve_varying_input_ref::resolve_varying_input_ref_in_func;
    let mut m = IrModule::new();
    let root = m.root();
    let f = create(&mut m, root, IrOp::Func, None, &[]);
    let block = create(&mut m, f, IrOp::Block, None, &[]);
    let param = create(&mut m, block, IrOp::Param, None, &[]);
    let reference = create(&mut m, block, IrOp::ResolveVaryingInputRef, None, &[param]);
    let load = create(&mut m, block, IrOp::Load, None, &[reference]);
    create(&mut m, block, IrOp::ResolveVaryingInputRef, None, &[]);
    assert_eq!(
        resolve_varying_input_ref_in_func(&mut m, f),
        Err(IrError::InvalidOperand)
    );
    assert_eq!(m.require(load).unwrap().operand(0), Some(reference));
    assert_eq!(m.require(reference).unwrap().parent(), Some(block));
    assert_eq!(m.uses(reference).unwrap().count(), 1);
}

#[test]
fn raw_entry_pointer_conversion_restores_signature_and_uses_when_fixup_fails() {
    use crate::ir_entry_point_raw_ptr_params::convert_entry_point_ptr_params_to_raw_ptrs;
    let mut m = IrModule::new();
    let root = m.root();
    let i = create(&mut m, root, IrOp::IntType, None, &[]);
    let ptr = create(&mut m, root, IrOp::PtrType, None, &[i]);
    let f = create(&mut m, root, IrOp::Func, None, &[]);
    create(&mut m, f, IrOp::EntryPointDecoration, None, &[]);
    let block = create(&mut m, f, IrOp::Block, None, &[]);
    let param = create(&mut m, block, IrOp::Param, Some(ptr), &[]);
    let load = create(&mut m, block, IrOp::Load, Some(i), &[param]);
    let before = m.children(root).unwrap().collect::<Vec<_>>();
    assert_eq!(
        convert_entry_point_ptr_params_to_raw_ptrs(&mut m),
        Err(IrError::InvalidOperand)
    );
    assert!(m.children(root).unwrap().eq(before));
    assert!(m.children(block).unwrap().eq([param, load]));
    assert_eq!(m.require(f).unwrap().full_type(), None);
    assert_eq!(m.require(param).unwrap().full_type(), Some(ptr));
    assert_eq!(m.require(load).unwrap().operand(0), Some(param));
    assert_eq!(m.uses(param).unwrap().count(), 1);
}

#[test]
fn texture_format_failure_keeps_dependent_types_retryable() -> Result<(), IrError> {
    use crate::ir_resolve_texture_format::resolve_texture_format;
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let zero = b.get_int_value(i, 0)?;
    let one = b.get_int_value(i, 1)?;
    let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
    let texture = b.get_type(
        IrOp::TextureType,
        &[i, shape, zero, zero, zero, one, zero, zero, zero].map(Some),
    )?;
    let param = b.create_global_param(Some(texture))?;
    b.add_decoration(param, IrOp::FormatDecoration, &[Some(one)])?;
    let load = create(&mut m, root, IrOp::Load, None, &[param]);
    let before = m.children(root)?.collect::<Vec<_>>();
    assert_eq!(resolve_texture_format(&mut m), Err(IrError::InvalidOperand));
    assert!(m.children(root)?.eq(before));
    assert_eq!(m.require(param)?.full_type(), Some(texture));
    m.set_full_type(load, Some(texture))?;
    resolve_texture_format(&mut m)?;
    assert_ne!(m.require(param)?.full_type(), Some(texture));
    assert_eq!(m.require(param)?.full_type(), m.require(load)?.full_type());
    Ok(())
}

#[test]
fn buffer_wrapping_reverts_earlier_groups_on_policy_error() -> Result<(), IrError> {
    use crate::ir_wrap_cbuffer_element::wrap_cbuffer_elements;
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let int = b.get_type(IrOp::IntType, &[])?;
    let float = b.get_type(IrOp::FloatType, &[])?;
    let a = b.get_type(IrOp::ParameterBlockType, &[Some(int)])?;
    let x = b.create_global_param(Some(a))?;
    let c = b.get_type(IrOp::ParameterBlockType, &[Some(float)])?;
    let y = b.create_global_param(Some(c))?;
    let before = m.children(root)?.collect::<Vec<_>>();
    let mut visited = 0;
    let result = wrap_cbuffer_elements(&mut m, |_, _| {
        visited += 1;
        if visited == 1 {
            Ok(true)
        } else {
            Err(IrError::InvalidOperand)
        }
    });
    assert_eq!(visited, 2);
    assert_eq!(result, Err(IrError::InvalidOperand));
    assert!(m.children(root)?.eq(before));
    assert_eq!(m.require(x)?.full_type(), Some(a));
    assert_eq!(m.require(y)?.full_type(), Some(c));
    Ok(())
}
