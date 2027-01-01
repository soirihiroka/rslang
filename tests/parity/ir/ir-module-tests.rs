// IR module parity fixture for Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{collections::HashMap, fmt::Write};

use crate::{
    fossil::{Scalar, get_root_value},
    ir::{InsertLocation, InstId, InstPayload, IrModule, UseId, UseSlot},
    ir_insts_info::IrOp,
    ir_insts_stable_names::get_opcode_stable_name,
    name::NamePool,
    riff::{BuildCursor, Builder, RootChunk},
    serialize_source_loc::{SerialSourceLocData, SerialSourceLocReader, SerialSourceLocWriter},
    serialize_types::{IrModulePropertyKeys, SerialBinary},
    source_loc::{PathInfo, SourceLoc, SourceLocType, SourceManager},
};

use super::{
    MetadataError, ModuleError, PINNED_COMPILER_VERSION, read_serialized_module_info,
    read_serialized_module_ir, write_serialized_module_ir,
};

const SYMBOL: &[u8] = b"ir_fixture_symbol";
const FLOAT_BITS: u64 = 0x7ff8_0000_0000_0042;
const POINTER_BITS: usize = 0x0000_1234_fedc_ba98u64 as usize;

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_cloning() {
    use std::{env, process::Command};

    use crate::{
        ir::IrBuilder,
        ir_clone::{IrCloneEnv, clone_inst, look_up},
        ir_util::find_witness_table_entry,
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("ir-cloning").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let floating = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let zero = builder.get_int_value(integer, 0).unwrap();
    let name = builder.get_string_value(b"cloneFixture").unwrap();
    let source = builder
        .emit_debug_source(b"clone.slang", b"// fixture", false)
        .unwrap();
    let debug_type = builder.get_func_type(void, &[], None).unwrap();
    let debug_function = builder
        .emit_debug_function(name, one, zero, source, debug_type, None)
        .unwrap();
    let lexical = builder
        .emit_debug_lexical_block(source, one, zero, debug_function)
        .unwrap();
    let nested = builder
        .emit_debug_lexical_block(source, one, one, lexical)
        .unwrap();
    let function = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(function, Some(debug_type))
        .unwrap();
    builder
        .add_decoration(function, IrOp::DebugFuncDecoration, &[Some(debug_function)])
        .unwrap();
    builder
        .add_decoration(function, IrOp::NameHintDecoration, &[Some(name)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    let exit = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let extent = builder.emit_param(Some(integer)).unwrap();
    let parameter = builder.emit_param(None).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(extent), None)
        .unwrap();
    builder
        .module_mut()
        .set_full_type(parameter, Some(array))
        .unwrap();
    builder
        .module_mut()
        .set_source_loc(parameter, SourceLoc::from_raw(71))
        .unwrap();
    builder.emit_debug_scope(nested, None).unwrap();
    let branch = builder.emit_branch(exit, &[Some(parameter)]).unwrap();
    builder
        .module_mut()
        .set_source_loc(branch, SourceLoc::from_raw(72))
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(exit));
    builder.emit_param(Some(array)).unwrap();
    builder.emit_return().unwrap();

    let mut output = String::new();
    fn row(output: &mut String, label: &str, fields: &[bool]) {
        output.push_str(label);
        for &field in fields {
            write!(output, "\t{}", u8::from(field)).unwrap();
        }
        output.push('\n');
    }
    let operand =
        |module: &IrModule, id, index| module.require(id).unwrap().required_operand(index).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let mut local = IrCloneEnv::default();
    let first_clone = clone_inst(&mut local, &mut builder, function)
        .unwrap()
        .unwrap();
    let repeated = clone_inst(&mut local, &mut builder, function).unwrap();
    let module = builder.module();
    let blocks: Vec<_> = module.children(first_clone).unwrap().collect();
    let new_entry = blocks[0];
    let new_exit = blocks[1];
    let parameters: Vec<_> = module.block_params(new_entry).unwrap().collect();
    let new_extent = parameters[0];
    let new_param = parameters[1];
    let new_array = module.require(new_param).unwrap().full_type().unwrap();
    let new_branch = module.block_terminator(new_entry).unwrap().unwrap();
    row(
        &mut output,
        "flow",
        &[
            first_clone != function && look_up(Some(&local), function) == Some(first_clone),
            look_up(Some(&local), entry).is_none() && look_up(Some(&local), extent).is_none(),
            new_array != array && operand(module, new_array, 1) == new_extent,
            operand(module, new_branch, 0) == new_exit
                && operand(module, new_branch, 1) == new_param,
            module.require(new_param).unwrap().source_loc.raw() == 71
                && module.require(new_branch).unwrap().source_loc.raw() == 72,
            repeated == Some(first_clone),
        ],
    );
    let debug_decoration = module
        .find_decoration(first_clone, IrOp::DebugFuncDecoration)
        .unwrap()
        .unwrap();
    let new_debug = operand(module, debug_decoration, 0);
    let scope_marker = module
        .children(new_entry)
        .unwrap()
        .find(|&id| module.require(id).unwrap().op() == IrOp::DebugScope)
        .unwrap();
    let new_nested = operand(module, scope_marker, 0);
    let new_lexical = operand(module, new_nested, 3);
    row(
        &mut output,
        "debug",
        &[
            new_debug != debug_function
                && module.require(new_debug).unwrap().parent() == Some(root),
            new_nested != nested && new_lexical != lexical,
            operand(module, new_lexical, 3) == new_debug,
            look_up(Some(&local), nested).is_none(),
        ],
    );

    let mut shared = IrCloneEnv::default();
    shared.squash_children_mapping = true;
    shared.set_replacement(extent, Some(one));
    let second_clone = clone_inst(&mut shared, &mut builder, function)
        .unwrap()
        .unwrap();
    let module = builder.module();
    let second_entry = module.children(second_clone).unwrap().next().unwrap();
    let remaining_params: Vec<_> = module.block_params(second_entry).unwrap().collect();
    let kept_param = remaining_params[0];
    let remapped_array = module.require(kept_param).unwrap().full_type().unwrap();
    row(
        &mut output,
        "squash",
        &[
            remaining_params.len() == 1,
            look_up(Some(&shared), entry) == Some(second_entry),
            look_up(Some(&shared), parameter) == Some(kept_param)
                && look_up(Some(&shared), extent) == Some(one),
            operand(module, remapped_array, 1) == one,
            look_up(Some(&shared), lexical).is_some_and(|id| id != lexical),
        ],
    );

    let generic = builder.emit_generic().unwrap();
    let generic_name = builder.get_string_value(b"_SLgeneric").unwrap();
    builder
        .add_decoration(generic, IrOp::ExportDecoration, &[Some(generic_name)])
        .unwrap();
    let kind = builder.get_type(IrOp::TypeKind, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    builder.emit_block().unwrap();
    let type_param = builder.emit_param(Some(kind)).unwrap();
    builder.emit_return_value(Some(type_param)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let specialization = builder
        .emit_specialize(Some(kind), generic, &[Some(integer), Some(one)])
        .unwrap();
    let old_name = builder.get_string_value(b"old-name").unwrap();
    builder
        .add_decoration(specialization, IrOp::ImportDecoration, &[Some(old_name)])
        .unwrap();
    let mut specialized_env = IrCloneEnv::default();
    specialized_env.set_replacement(integer, Some(floating));
    let spec_clone = clone_inst(&mut specialized_env, &mut builder, specialization)
        .unwrap()
        .unwrap();
    let module = builder.module();
    let spec_linkage = module
        .find_decoration(spec_clone, IrOp::ImportDecoration)
        .unwrap()
        .unwrap();
    let symbol = module
        .string_value(operand(module, spec_linkage, 0))
        .unwrap();
    assert_eq!(
        symbol,
        b"_SLgenericGbbb437e5232e90efd727805b9f5d2fc73a8df783"
    );
    writeln!(
        output,
        "specialized\t1\t{}",
        std::str::from_utf8(symbol).unwrap()
    )
    .unwrap();

    let interface = builder.create_interface_type(&[]).unwrap();
    let old_table = builder
        .create_witness_table(interface, Some(integer))
        .unwrap();
    let canonical = builder
        .create_witness_table(interface, Some(floating))
        .unwrap();
    let old_key = builder.create_struct_key().unwrap();
    let new_key = builder.create_struct_key().unwrap();
    builder
        .create_witness_table_entry(Some(old_table), old_key, Some(integer))
        .unwrap();
    builder
        .create_witness_table_entry(Some(canonical), new_key, Some(floating))
        .unwrap();
    let mut dedup = IrCloneEnv::default();
    dedup.set_replacement(integer, Some(floating));
    let returned = clone_inst(&mut dedup, &mut builder, old_table).unwrap();
    row(
        &mut output,
        "canonical",
        &[
            returned == Some(canonical),
            find_witness_table_entry(builder.module_mut(), canonical, Some(old_key))
                .unwrap()
                .is_none(),
            find_witness_table_entry(builder.module_mut(), canonical, Some(new_key)).unwrap()
                == Some(floating),
        ],
    );
    let original_ptr = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();
    let mapped_ptr = builder.get_type(IrOp::PtrType, &[Some(floating)]).unwrap();
    let original_literal = builder.get_ptr_value(original_ptr, 0x1234).unwrap();
    let existing_literal = builder.get_ptr_value(mapped_ptr, 0x1234).unwrap();
    builder
        .module_mut()
        .set_source_loc(original_literal, SourceLoc::from_raw(71))
        .unwrap();
    builder
        .module_mut()
        .set_source_loc(existing_literal, SourceLoc::from_raw(72))
        .unwrap();
    let mut ptr_env = IrCloneEnv::default();
    ptr_env.set_replacement(original_ptr, Some(mapped_ptr));
    let ptr_clone = clone_inst(&mut ptr_env, &mut builder, original_literal)
        .unwrap()
        .unwrap();
    let literal = builder.module().require(ptr_clone).unwrap();
    row(
        &mut output,
        "pointer",
        &[
            ptr_clone == existing_literal,
            literal.full_type() == Some(mapped_ptr),
            literal.source_loc.raw() == 72,
        ],
    );

    let argument = builder.create_struct_type().unwrap();
    let arg_name = builder.get_string_value(b"_SLargument").unwrap();
    builder
        .add_decoration(argument, IrOp::ExportDecoration, &[Some(arg_name)])
        .unwrap();
    let unlinked = builder
        .emit_specialize(Some(kind), generic, &[Some(integer)])
        .unwrap();
    let mut linked_env = IrCloneEnv::default();
    linked_env.set_replacement(integer, Some(argument));
    let linked = clone_inst(&mut linked_env, &mut builder, unlinked)
        .unwrap()
        .unwrap();
    let module = builder.module();
    let exported = module
        .find_decoration(linked, IrOp::ExportDecoration)
        .unwrap()
        .unwrap();
    let export_name = module.string_value(operand(module, exported, 0)).unwrap();
    assert_eq!(
        export_name,
        b"_SLgenericG7ce5f733fb5a20df04957904ec00a93c0b0fe0a6"
    );
    writeln!(
        output,
        "export\t{}",
        std::str::from_utf8(export_name).unwrap()
    )
    .unwrap();
    let mut ordered = IrCloneEnv::default();
    ordered.set_replacement(integer, None);
    ordered.set_replacement(floating, Some(integer));
    ordered.set_replacement(argument, Some(argument));
    ordered.remove_local_mapping(integer);
    let bindings = ordered.local_bindings();
    row(
        &mut output,
        "binding-order",
        &[bindings[0].0 == argument, bindings[1].0 == floating],
    );
    assert!(output.contains("binding-order\t1\t1\n"), "{output}");
    assert!(output.contains("pointer\t1\t1\t1\n"), "{output}");
    assert!(
        output.contains("flow\t1\t1\t1\t1\t1\t1\ndebug\t1\t1\t1\t1\nsquash\t1\t1\t1\t1\t1\n"),
        "{output}"
    );
    assert!(output.contains("canonical\t1\t1\t1\n"), "{output}");
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_resource_type_and_storage_classifiers() {
    use std::{env, process::Command};

    use crate::{
        capability::CapabilitySet,
        ir::IrBuilder,
        ir_util::{
            ParameterDirection, does_inst_only_depend_on_operand_types,
            does_op_produce_resource_content_address, does_op_read_resource_contents,
            does_user_result_transfer_storage_access_from_use, find_call_argument_parameter_type,
            from_direction_and_type, get_base_type_style, get_global_var_value_type,
            get_type_style, get_work_graph_record_element_type,
            has_generic_assembly_implementation, is_address_inst,
            is_descriptor_handle_represented_as_uint64, is_empty_type,
            is_image_sampler_or_acceleration_structure_type, is_pointer_to_immutable_location,
            is_resource_global_candidate_for_per_invocation_replacement,
            is_resource_value_or_array_type_supported_for_per_invocation_replacement,
            is_shader_or_cuda_kernel_entry_point, is_single_resource_value_type, is_struct_empty,
            is_unsized_buffer_type, is_work_graph_record_type, peel_address_forwarding_ops,
            split_parameter_direction_and_type,
        },
        type_system_shared::{AccessQualifier, AddressSpace, BaseType},
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("resource-types").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let [zero, one, two] = [0, 1, 2].map(|value| builder.get_int_value(integer, value).unwrap());
    let empty = builder.create_struct_type().unwrap();
    let opaque = builder.create_struct_type().unwrap();
    builder
        .add_target_intrinsic_decoration(opaque, &CapabilitySet::default(), b"NativeOpaque", None)
        .unwrap();
    let array_empty = builder
        .get_array_type_base(IrOp::ArrayType, empty, Some(two), None)
        .unwrap();
    let packed = builder.create_struct_type().unwrap();
    let key = builder.create_struct_key().unwrap();
    builder
        .create_struct_field(Some(packed), key, array_empty)
        .unwrap();
    let empty_ptr = builder.get_type(IrOp::PtrType, &[Some(empty)]).unwrap();

    let mut output = String::new();
    let mut row = |label: &str, fields: &[bool]| {
        output.push_str(label);
        for &field in fields {
            write!(&mut output, "\t{}", u8::from(field)).unwrap();
        }
        output.push('\n');
    };
    let module = builder.module();
    row(
        "empty",
        &[
            is_struct_empty(module, Some(empty)).unwrap(),
            is_empty_type(module, empty).unwrap(),
            is_struct_empty(module, Some(opaque)).unwrap(),
            is_empty_type(module, opaque).unwrap(),
            is_struct_empty(module, Some(packed)).unwrap(),
            is_empty_type(module, packed).unwrap(),
            is_empty_type(module, empty_ptr).unwrap(),
        ],
    );

    let shape = builder.get_type(IrOp::TextureShape2DType, &[]).unwrap();
    let texture = builder
        .get_type(
            IrOp::TextureType,
            &[integer, shape, zero, zero, zero, one, zero, zero, zero].map(Some),
        )
        .unwrap();
    let combined = builder
        .get_type(
            IrOp::TextureType,
            &[integer, shape, zero, zero, zero, one, zero, one, zero].map(Some),
        )
        .unwrap();
    let wrapped_texture = builder.get_attributed_type(texture, &[]).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, wrapped_texture, Some(two), None)
        .unwrap();
    let rate = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let wrapped_array = builder.get_rate_qualified_type(rate, array).unwrap();
    let unbounded = builder
        .get_array_type_base(IrOp::UnsizedArrayType, texture, None, None)
        .unwrap();
    let append = builder
        .get_type(IrOp::HLSLAppendStructuredBufferType, &[Some(integer)])
        .unwrap();
    let unsized_buffer = builder
        .get_type(IrOp::HLSLUnsizedRWByteAddressBufferType, &[])
        .unwrap();
    let module = builder.module();
    let supported = |ty| {
        is_resource_value_or_array_type_supported_for_per_invocation_replacement(module, Some(ty))
            .unwrap()
    };
    row(
        "resources",
        &[
            is_single_resource_value_type(module, Some(wrapped_texture)).unwrap(),
            is_single_resource_value_type(module, Some(wrapped_array)).unwrap(),
            supported(wrapped_array),
            supported(combined),
            supported(unbounded),
            supported(append),
            is_unsized_buffer_type(module, unsized_buffer).unwrap(),
            supported(unsized_buffer),
        ],
    );

    let global = builder.create_global_var(wrapped_texture, None).unwrap();
    let global_ptr = builder
        .module()
        .require(global)
        .unwrap()
        .full_type()
        .unwrap();
    let attribute_ptr = builder.get_attributed_type(global_ptr, &[]).unwrap();
    builder
        .module_mut()
        .set_full_type(global, Some(attribute_ptr))
        .unwrap();
    let unmarked =
        is_resource_global_candidate_for_per_invocation_replacement(builder.module(), global)
            .unwrap();
    builder
        .add_decoration(global, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])
        .unwrap();
    let marked =
        is_resource_global_candidate_for_per_invocation_replacement(builder.module(), global)
            .unwrap();
    let keeps_pointee =
        get_global_var_value_type(builder.module(), global).unwrap() == wrapped_texture;
    let global_rate = builder
        .get_rate_qualified_type(rate, attribute_ptr)
        .unwrap();
    builder
        .module_mut()
        .set_full_type(global, Some(global_rate))
        .unwrap();
    row(
        "global",
        &[
            unmarked,
            marked,
            keeps_pointee,
            is_resource_global_candidate_for_per_invocation_replacement(builder.module(), global)
                .unwrap(),
        ],
    );

    let function = builder.create_func().unwrap();
    let unmarked_function =
        is_shader_or_cuda_kernel_entry_point(builder.module(), function).unwrap();
    builder
        .add_decoration(function, IrOp::CudaKernelDecoration, &[])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    builder.emit_block().unwrap();
    let ptr = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();
    let out_type = builder
        .get_type(IrOp::OutParamType, &[Some(integer)])
        .unwrap();
    let ref_type = builder
        .get_ref_param_type(integer, AccessQualifier::Read, AddressSpace::GroupShared)
        .unwrap();
    let wrapped_ref_type = builder.get_attributed_type(ref_type, &[]).unwrap();
    let signature = builder
        .get_func_type(void, &[out_type, wrapped_ref_type], None)
        .unwrap();
    let indirect = builder.emit_param(Some(signature)).unwrap();
    let variable = builder.emit_var(integer, None).unwrap();
    let call = builder
        .emit_call(Some(void), indirect, &[Some(variable), Some(variable)])
        .unwrap();
    let (info, value_type) =
        split_parameter_direction_and_type(builder.module(), Some(wrapped_ref_type)).unwrap();
    let rejoined = from_direction_and_type(&mut builder, info, value_type).unwrap();
    let operand = |user, slot| UseId {
        user,
        slot: UseSlot::Operand(slot),
    };
    row(
        "call",
        &[
            find_call_argument_parameter_type(builder.module(), call, operand(call, 0))
                .unwrap()
                .is_none(),
            find_call_argument_parameter_type(builder.module(), call, operand(call, 1)).unwrap()
                == Some(out_type),
            find_call_argument_parameter_type(builder.module(), call, operand(call, 2)).unwrap()
                == Some(ref_type),
            info.kind == ParameterDirection::Ref && value_type == Some(integer),
            rejoined == Some(ref_type),
        ],
    );

    let projection = builder
        .emit_inst(IrOp::GetOffsetPtr, Some(ptr), &[Some(variable), Some(zero)])
        .unwrap();
    let pointer_cast = builder
        .emit_inst(IrOp::PtrCast, Some(ptr), &[Some(projection)])
        .unwrap();
    let value_cast = builder
        .emit_inst(IrOp::BitCast, Some(integer), &[Some(projection)])
        .unwrap();
    let boolean = builder.get_type(IrOp::BoolType, &[]).unwrap();
    let query = builder
        .emit_inst(IrOp::IsInt, Some(boolean), &[Some(variable)])
        .unwrap();
    let store = builder.emit_store(variable, one).unwrap();
    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let constant_buffer = builder
        .get_type(IrOp::ConstantBufferType, &[Some(integer), Some(layout)])
        .unwrap();
    let ordinary_buffer = builder.create_global_param(Some(constant_buffer)).unwrap();
    let sbt = builder
        .emit_inst(IrOp::GetOptiXSbtDataPtr, Some(constant_buffer), &[])
        .unwrap();
    let forwarded_sbt = builder
        .emit_inst(IrOp::BitCast, Some(constant_buffer), &[Some(sbt)])
        .unwrap();
    let [read, immutable, uniform] = [
        (AccessQualifier::Read, AddressSpace::Generic),
        (AccessQualifier::Immutable, AddressSpace::Generic),
        (AccessQualifier::ReadWrite, AddressSpace::Uniform),
    ]
    .map(|(access, space)| {
        let ty = builder
            .get_pointer_type(IrOp::PtrType, integer, access, space, Some(layout))
            .unwrap();
        builder.get_poison(ty).unwrap()
    });
    let texture_handle = builder
        .get_type(IrOp::DescriptorHandleType, &[Some(wrapped_texture)])
        .unwrap();
    let buffer_handle = builder
        .get_type(IrOp::DescriptorHandleType, &[Some(unsized_buffer)])
        .unwrap();
    let node = builder
        .get_type(IrOp::NodeOutputType, &[Some(packed)])
        .unwrap();
    let empty_node = builder.get_type(IrOp::EmptyNodeOutputType, &[]).unwrap();
    builder.emit_generic_asm(b"target text").unwrap();
    let module = builder.module();
    let transfers = |user, slot| {
        does_user_result_transfer_storage_access_from_use(module, operand(user, slot)).unwrap()
    };
    row(
        "storage",
        &[
            is_address_inst(module, projection).unwrap(),
            transfers(projection, 0),
            transfers(projection, 1),
            transfers(pointer_cast, 0),
            transfers(value_cast, 0),
            transfers(store, 0),
        ],
    );
    row(
        "classifiers",
        &[
            does_inst_only_depend_on_operand_types(module, query).unwrap(),
            does_inst_only_depend_on_operand_types(module, store).unwrap(),
            unmarked_function,
            is_shader_or_cuda_kernel_entry_point(module, function).unwrap(),
            has_generic_assembly_implementation(module, function).unwrap(),
            get_type_style(IrOp::CharType) == IrOp::INVALID,
            get_base_type_style(BaseType::Char) == IrOp::IntType,
        ],
    );
    row(
        "immutability",
        &[
            is_pointer_to_immutable_location(module, ordinary_buffer).unwrap(),
            is_pointer_to_immutable_location(module, forwarded_sbt).unwrap(),
            peel_address_forwarding_ops(module, forwarded_sbt).unwrap() == sbt,
            is_pointer_to_immutable_location(module, read).unwrap(),
            is_pointer_to_immutable_location(module, immutable).unwrap(),
            is_pointer_to_immutable_location(module, uniform).unwrap(),
        ],
    );
    row(
        "target-classes",
        &[
            is_descriptor_handle_represented_as_uint64(module, Some(texture_handle), false)
                .unwrap(),
            is_descriptor_handle_represented_as_uint64(module, Some(texture_handle), true).unwrap(),
            is_descriptor_handle_represented_as_uint64(module, Some(buffer_handle), true).unwrap(),
            is_work_graph_record_type(module, node).unwrap(),
            get_work_graph_record_element_type(module, node).unwrap() == Some(packed),
            is_work_graph_record_type(module, empty_node).unwrap(),
            get_work_graph_record_element_type(module, empty_node)
                .unwrap()
                .is_none(),
            is_image_sampler_or_acceleration_structure_type(module, Some(texture)).unwrap(),
            does_op_read_resource_contents(IrOp::ImageGatherOffset),
            does_op_produce_resource_content_address(IrOp::ImageSubscript),
        ],
    );
    assert!(output.contains("empty\t1\t1\t1\t0\t0\t1\t0\n"), "{output}");
    assert!(
        output.contains("immutability\t1\t0\t1\t0\t1\t1\n"),
        "{output}"
    );
    assert!(
        output.contains("call\t1\t1\t1\t1\t1\nstorage\t1\t1\t0\t1\t0\t0\n"),
        "{output}"
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_utilities() {
    use std::{env, process::Command};

    use crate::{
        ir::IrBuilder,
        ir_util::{
            collect_blocks_in_function_loop_region, emit_loop_blocks, find_interface_requirement,
            find_witness_table_entry, get_phi_args, get_spirv_sampled_element_type,
            get_swap_side_comparison_op, hoist_inst_out_of_asm_blocks, is_one, is_zero,
            remove_linkage_decorations, remove_phi_args, replace_vector_element_type,
        },
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("ir-utilities").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let [zero, one, two] = [0, 1, 2].map(|value| builder.get_int_value(integer, value).unwrap());
    let [first_key, second_key, absent_key] =
        std::array::from_fn(|_| builder.create_struct_key().unwrap());
    let second = builder
        .create_interface_requirement_entry(second_key, Some(two))
        .unwrap();
    let first = builder
        .create_interface_requirement_entry(first_key, Some(one))
        .unwrap();
    let interface = builder
        .create_interface_type(&[Some(second), Some(first)])
        .unwrap();
    let witness = builder
        .create_witness_table(interface, Some(integer))
        .unwrap();
    builder
        .create_witness_table_entry(Some(witness), first_key, Some(two))
        .unwrap();
    builder
        .create_witness_table_entry(Some(witness), second_key, Some(zero))
        .unwrap();
    let void_type = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let unit_witness = builder
        .create_witness_table(void_type, Some(integer))
        .unwrap();
    let void = builder.get_void_value(None).unwrap();

    let mut rows = String::new();
    let mut row = |label: &str, fields: &[bool]| {
        rows.push_str(label);
        for &field in fields {
            write!(rows, "\t{}", u8::from(field)).unwrap();
        }
        rows.push('\n');
    };
    row(
        "witness",
        &[
            find_interface_requirement(builder.module(), interface, Some(first_key)).unwrap()
                == Some(one),
            find_interface_requirement(builder.module(), interface, Some(second_key)).unwrap()
                == Some(two),
            find_interface_requirement(builder.module(), interface, Some(absent_key))
                .unwrap()
                .is_none(),
            find_witness_table_entry(builder.module_mut(), witness, Some(second_key)).unwrap()
                == Some(zero),
            find_witness_table_entry(builder.module_mut(), witness, Some(absent_key))
                .unwrap()
                .is_none(),
            find_witness_table_entry(builder.module_mut(), unit_witness, Some(absent_key)).unwrap()
                == Some(void),
        ],
    );

    let function = builder.create_func().unwrap();
    let exported = builder.get_string_value(b"exported").unwrap();
    let hint = builder.get_string_value(b"hint").unwrap();
    builder
        .add_decoration(function, IrOp::ExportDecoration, &[Some(exported)])
        .unwrap();
    let hint_decoration = builder
        .add_decoration(function, IrOp::NameHintDecoration, &[Some(hint)])
        .unwrap();
    builder
        .add_decoration(function, IrOp::PublicDecoration, &[])
        .unwrap();
    builder
        .add_decoration(function, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    remove_linkage_decorations(builder.module_mut(), Some(function)).unwrap();
    let decorations: Vec<_> = builder.module().decorations(function).unwrap().collect();
    row(
        "linkage",
        &[
            decorations.first() == Some(&hint_decoration),
            decorations.len() == 1,
        ],
    );

    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    let vector = builder.get_vector_type(integer, 2).unwrap();
    let all_zero = builder
        .emit_inst(IrOp::MakeVector, Some(vector), &[Some(zero), Some(zero)])
        .unwrap();
    let mixed = builder
        .emit_inst(IrOp::MakeVector, Some(vector), &[Some(one), Some(zero)])
        .unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let negative_zero = builder.get_float_value(float, -0.0).unwrap();
    row(
        "numeric",
        &[
            is_zero(builder.module(), all_zero).unwrap(),
            is_zero(builder.module(), mixed).unwrap(),
            is_one(builder.module(), one).unwrap(),
            is_zero(builder.module(), negative_zero).unwrap(),
            get_swap_side_comparison_op(IrOp::Leq) == IrOp::Geq,
            get_swap_side_comparison_op(IrOp::Add) == IrOp::Nop,
        ],
    );

    let (parameter, body, on_break) = emit_loop_blocks(&mut builder, zero, two).unwrap();
    let preserved_insertion = builder.insertion_block().unwrap() == Some(entry);
    let loop_inst = builder.module().block_terminator(entry).unwrap().unwrap();
    let [head, break_target, continue_target] = std::array::from_fn(|index| {
        builder
            .module()
            .require(loop_inst)
            .unwrap()
            .required_operand(index)
            .unwrap()
    });
    let step = builder
        .module()
        .block_terminator(continue_target)
        .unwrap()
        .unwrap();
    let comparison = builder.module().block_terminator(head).unwrap().unwrap();
    let true_target = builder
        .module()
        .require(comparison)
        .unwrap()
        .required_operand(1)
        .unwrap();
    let step_value = builder
        .module()
        .branch_arguments(step)
        .unwrap()
        .next()
        .unwrap();
    let incoming = get_phi_args(builder.module(), parameter).unwrap();
    row(
        "loop",
        &[
            preserved_insertion,
            builder.module().block_params(head).unwrap().next() == Some(parameter)
                && body == true_target,
            on_break == break_target,
            incoming == [step_value, Some(zero)],
        ],
    );
    remove_phi_args(builder.module_mut(), parameter).unwrap();
    row(
        "phi",
        &[
            builder.module().branch_arguments(loop_inst).unwrap().len() == 0
                && builder.module().branch_arguments(step).unwrap().len() == 0,
        ],
    );

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let nested_function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(nested_function));
    let [
        nested_entry,
        outer_head,
        inner_head,
        inner_break,
        outer_break,
    ] = std::array::from_fn(|_| builder.emit_block().unwrap());
    builder.set_insert_location(InsertLocation::AtEnd(nested_entry));
    let outer_loop = builder
        .emit_loop(outer_head, outer_break, outer_head, &[])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(outer_head));
    let inner_loop = builder
        .emit_loop(inner_head, inner_break, inner_head, &[])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(inner_head));
    builder.emit_branch(outer_break, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(inner_break));
    builder.emit_unreachable().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(outer_break));
    builder.emit_return().unwrap();
    let inner_region =
        collect_blocks_in_function_loop_region(builder.module(), nested_function, inner_loop)
            .unwrap();
    let outer_region =
        collect_blocks_in_function_loop_region(builder.module(), nested_function, outer_loop)
            .unwrap();
    row(
        "regions",
        &[
            inner_region.has_multi_level_breaks,
            inner_region.blocks == [inner_head],
            outer_region.has_multi_level_breaks,
            outer_region.blocks == [outer_head, inner_head],
        ],
    );

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let asm_function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(asm_function));
    let asm_block = builder.emit_block().unwrap();
    let var = builder.emit_var(integer, None).unwrap();
    let asm = builder.emit_spirv_asm(Some(void_type)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(asm));
    let first_load = builder.emit_load(var).unwrap();
    let operand = builder.emit_spirv_asm_operand_inst(first_load).unwrap();
    let second_load = builder.emit_load(var).unwrap();
    let instruction = builder.emit_spirv_asm_inst(zero, &[Some(operand)]).unwrap();
    hoist_inst_out_of_asm_blocks(builder.module_mut(), asm_block).unwrap();
    let block_children: Vec<_> = builder.module().children(asm_block).unwrap().collect();
    let asm_children: Vec<_> = builder.module().children(asm).unwrap().collect();
    row(
        "asm",
        &[
            block_children.get(..3) == Some([var, first_load, second_load].as_slice()),
            block_children.get(3) == Some(&asm),
            asm_children == [operand, instruction],
        ],
    );

    let half = builder.get_type(IrOp::HalfType, &[]).unwrap();
    let byte = builder.get_type(IrOp::UInt8Type, &[]).unwrap();
    let uint = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let original = builder.get_vector_type(half, 2).unwrap();
    let replaced =
        replace_vector_element_type(builder.module_mut(), Some(original), integer).unwrap();
    row(
        "sampled",
        &[
            get_spirv_sampled_element_type(builder.module_mut(), original).unwrap() == float,
            get_spirv_sampled_element_type(builder.module_mut(), byte).unwrap() == uint,
            builder
                .module()
                .require(replaced)
                .unwrap()
                .operands()
                .collect::<Vec<_>>()
                == [Some(integer), Some(two)],
        ],
    );
    assert!(rows.contains("loop\t1\t1\t1\t1\nphi\t1\n"), "{rows}");
    assert!(rows.contains("regions\t1\t1\t0\t1\n"), "{rows}");
    assert!(rows.contains("asm\t1\t1\t1\nsampled\t1\t1\t1\n"), "{rows}");
    assert_eq!(rows, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_address_effects() {
    use std::{env, process::Command};

    use crate::{
        ir::IrBuilder,
        ir_util::{can_call_access_address, can_inst_have_side_effect_at_address},
        type_system_shared::{AccessQualifier, AddressSpace},
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("address-effects").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let ptr = builder
        .get_pointer_type(
            IrOp::PtrType,
            integer,
            AccessQualifier::ReadWrite,
            AddressSpace::Generic,
            None,
        )
        .unwrap();
    let borrow = builder
        .get_borrow_in_param_type(integer, AddressSpace::Generic, false)
        .unwrap();
    let global = builder.create_global_var(integer, None).unwrap();
    let [opaque, observer, read_none, consumer, caller] =
        std::array::from_fn(|_| builder.create_func().unwrap());
    builder
        .add_decoration(observer, IrOp::NoSideEffectDecoration, &[])
        .unwrap();
    builder
        .add_decoration(read_none, IrOp::ReadNoneDecoration, &[])
        .unwrap();
    builder
        .add_decoration(consumer, IrOp::ReadNoneDecoration, &[])
        .unwrap();
    let shape = builder.get_type(IrOp::TextureShape2DType, &[]).unwrap();
    let zero = builder.get_int_value(integer, 0).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let texture_type = builder
        .get_type(
            IrOp::TextureType,
            &[integer, shape, zero, zero, zero, one, zero, zero, zero].map(Some),
        )
        .unwrap();
    let texture = builder.create_global_param(Some(texture_type)).unwrap();
    let coord_type = builder.get_vector_type(integer, 2).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let merge = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let ordinary_param = builder.emit_param(Some(ptr)).unwrap();
    let borrow_param = builder.emit_param(Some(borrow)).unwrap();
    let local = builder.emit_var(integer, None).unwrap();
    let other = builder.emit_var(integer, None).unwrap();
    let handles = builder.emit_var(texture_type, None).unwrap();
    let unknown_call = builder.emit_call(Some(void), opaque, &[]).unwrap();
    let observe_call = builder.emit_call(Some(void), observer, &[]).unwrap();
    let no_read_call = builder.emit_call(Some(void), read_none, &[]).unwrap();
    let pass_address = builder
        .emit_call(Some(void), consumer, &[Some(local)])
        .unwrap();
    let store = builder.emit_store(local, one).unwrap();
    let coord = builder
        .emit_inst(
            IrOp::MakeVector,
            Some(coord_type),
            &[Some(zero), Some(zero)],
        )
        .unwrap();
    let image_subscript = builder
        .emit_inst(
            IrOp::ImageSubscript,
            Some(ptr),
            &[Some(texture), Some(coord), None],
        )
        .unwrap();
    let image_store = builder
        .emit_image_store(Some(void), &[Some(texture), Some(coord), Some(one)])
        .unwrap();
    let image_atomic = builder
        .emit_inst(
            IrOp::AtomicAdd,
            Some(integer),
            &[Some(image_subscript), Some(one)],
        )
        .unwrap();
    let fence = builder
        .emit_inst(IrOp::MetalTextureFence, Some(void), &[Some(texture)])
        .unwrap();
    let extension_name = builder.get_string_value(b"test").unwrap();
    let extension = builder
        .emit_inst(
            IrOp::RequireTargetExtension,
            Some(void),
            &[Some(extension_name)],
        )
        .unwrap();
    let branch = builder.emit_branch(merge, &[Some(borrow_param)]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(merge));
    let phi = builder.emit_param(Some(borrow)).unwrap();
    let phi_call = builder.emit_call(Some(void), opaque, &[]).unwrap();
    builder.emit_return().unwrap();

    let mut rows = String::new();
    for (label, call, address) in [
        ("local", unknown_call, local),
        ("plain-param", unknown_call, ordinary_param),
        ("borrow-param", unknown_call, borrow_param),
        ("phi", phi_call, phi),
        ("global-read", observe_call, global),
        ("global-read-none", no_read_call, global),
        ("passed-local", pass_address, local),
        ("distinct-local", pass_address, other),
    ] {
        let side_effect =
            can_inst_have_side_effect_at_address(&mut module, caller, call, address, None).unwrap();
        let access = can_call_access_address(&mut module, caller, call, address, None).unwrap();
        writeln!(
            rows,
            "{label}\t{}\t{}",
            u8::from(side_effect),
            u8::from(access)
        )
        .unwrap();
    }
    for (label, inst, address) in [
        ("store-same", store, local),
        ("store-distinct", store, other),
        ("branch", branch, borrow_param),
        ("store-resource", image_store, handles),
        ("store-texel", image_store, image_subscript),
        ("atomic-resource", image_atomic, handles),
        ("atomic-texel", image_atomic, image_subscript),
        ("fence-resource", fence, handles),
        ("fence-texel", fence, image_subscript),
        ("require-target", extension, local),
    ] {
        let side_effect =
            can_inst_have_side_effect_at_address(&mut module, caller, inst, address, None).unwrap();
        writeln!(rows, "{label}\t{}", u8::from(side_effect)).unwrap();
    }
    assert!(rows.contains("global-read\t0\t1\n"), "{rows}");
    assert!(rows.contains("borrow-param\t0\t0\nphi\t1\t1\n"), "{rows}");
    assert!(
        rows.contains("atomic-resource\t0\natomic-texel\t1\n"),
        "{rows}"
    );
    assert_eq!(rows, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_diagnostics() {
    use std::{env, process::Command};

    use crate::{diagnostic_sink::DiagnosticSink, ir::IrBuilder};

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("ir-diagnostics").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"callers.slang".to_vec()),
        b"a\nb\nc\nd\ne\nf\ng\nh\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let location = |index: u32| view.read().unwrap().range().loc_at(index * 2).unwrap();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let int_type = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float_type = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let type_kind = builder.get_type(IrOp::TypeKind, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let [zero, one, two, eight, padding] =
        [0, 1, 2, 8, 255].map(|value| builder.get_int_value(int_type, value).unwrap());
    let vector = builder
        .get_type(IrOp::VectorType, &[Some(float_type), Some(two)])
        .unwrap();
    let optional = builder
        .get_type(IrOp::OptionalType, &[Some(vector)])
        .unwrap();
    let wrapped = builder.get_attributed_type(optional, &[]).unwrap();
    let coop = builder
        .get_type(
            IrOp::CoopMatrixType,
            &[float_type, two, eight, eight, one].map(Some),
        )
        .unwrap();
    let tensor = builder
        .get_type(
            IrOp::TensorAddressingTensorViewType,
            &[two, one, one, zero, padding].map(Some),
        )
        .unwrap();
    let multisample = builder
        .get_type(IrOp::SubpassInputType, &[float_type, one].map(Some))
        .unwrap();
    let shape = builder.get_type(IrOp::TextureShape2DType, &[]).unwrap();
    let texture = builder
        .get_type(
            IrOp::TextureType,
            &[float_type, shape, one, one, eight, two, zero, one, zero].map(Some),
        )
        .unwrap();
    let interface = builder.create_interface_type(&[]).unwrap();
    let witness = builder
        .create_witness_table(interface, Some(int_type))
        .unwrap();
    let witness_name = builder.get_string_value(b"Witness").unwrap();
    builder
        .add_decoration(witness, IrOp::NameHintDecoration, &[Some(witness_name)])
        .unwrap();
    let witness_type = builder.module().data_type(witness).unwrap().unwrap();

    let generic = builder.emit_generic().unwrap();
    let base = builder.get_string_value(b"Base").unwrap();
    builder
        .add_decoration(generic, IrOp::NameHintDecoration, &[Some(base)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    let entry = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    builder.emit_param(Some(type_kind)).unwrap();
    let parameter = builder.emit_param(Some(int_type)).unwrap();
    builder.emit_param(Some(witness_type)).unwrap();
    let name = builder.get_string_value(b"MS").unwrap();
    builder
        .add_decoration(parameter, IrOp::NameHintDecoration, &[Some(name)])
        .unwrap();
    let generic_subpass = builder
        .get_type(IrOp::SubpassInputType, &[float_type, parameter].map(Some))
        .unwrap();
    let generic_texture = builder
        .get_type(
            IrOp::TextureType,
            &[
                float_type, shape, parameter, one, eight, one, zero, zero, zero,
            ]
            .map(Some),
        )
        .unwrap();
    builder.emit_return_value(Some(generic_subpass)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let specialize = builder
        .emit_specialize(
            Some(type_kind),
            generic,
            &[int_type, one, witness].map(Some),
        )
        .unwrap();
    let unnamed = builder.create_param(Some(int_type)).unwrap();
    let linked = builder.create_func().unwrap();
    let symbol = builder.get_string_value(b"_SLlinked").unwrap();
    builder
        .add_decoration(linked, IrOp::ExportDecoration, &[Some(symbol)])
        .unwrap();
    let print = |module: &IrModule, output: &mut Vec<u8>, label: &[u8], id| {
        output.extend_from_slice(label);
        output.push(b'\t');
        module.append_diagnostic_arg(id, output).unwrap();
        output.push(b'\n');
    };
    let mut output = Vec::new();
    print(builder.module(), &mut output, b"linked", Some(linked));
    let name = builder.get_string_value(b"linked").unwrap();
    builder
        .add_decoration(linked, IrOp::NameHintDecoration, &[Some(name)])
        .unwrap();
    for (label, value) in [
        (b"named".as_slice(), Some(linked)),
        (b"wrapped", Some(wrapped)),
        (b"coop", Some(coop)),
        (b"tensor", Some(tensor)),
        (b"subpass", Some(multisample)),
        (b"generic-subpass", Some(generic_subpass)),
        (b"texture", Some(texture)),
        (b"generic-texture", Some(generic_texture)),
        (b"specialization", Some(specialize)),
        (b"unnamed", Some(unnamed)),
        (b"none", None),
    ] {
        print(builder.module(), &mut output, label, value);
    }

    let functions_and_blocks: Vec<_> = (0..7)
        .map(|index| {
            builder.set_insert_location(InsertLocation::AtEnd(root));
            let func = builder.create_func().unwrap();
            let text = builder
                .get_string_value(format!("func{index}").as_bytes())
                .unwrap();
            builder
                .add_decoration(func, IrOp::NameHintDecoration, &[Some(text)])
                .unwrap();
            builder.set_insert_location(InsertLocation::AtEnd(func));
            (func, builder.emit_block().unwrap())
        })
        .collect();
    let (first_func, first_block) = functions_and_blocks[0];
    builder
        .module_mut()
        .set_source_loc(first_block, location(0))
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(first_block));
    let start = builder.emit_return().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(functions_and_blocks[6].1));
    let oldest_call = builder.emit_call(Some(void), first_func, &[]).unwrap();
    builder
        .module_mut()
        .set_source_loc(oldest_call, location(7))
        .unwrap();
    for (index, pair) in functions_and_blocks.windows(2).enumerate() {
        builder.set_insert_location(InsertLocation::AtEnd(pair[1].1));
        let call = builder.emit_call(Some(void), pair[0].0, &[]).unwrap();
        builder
            .module_mut()
            .set_source_loc(call, location(index as u32 + 1))
            .unwrap();
        builder.emit_return().unwrap();
    }
    let inherited = module.get_diagnostic_pos(Some(start)).unwrap() == location(0);
    let absent = module.get_diagnostic_pos(None).unwrap().is_valid();
    output.extend_from_slice(
        format!("position\t{}\t{}\n", u8::from(inherited), u8::from(absent)).as_bytes(),
    );
    let mut sink = DiagnosticSink::new(Some(sources), None);
    module.diagnose_call_stack(start, &mut sink).unwrap();
    output.extend_from_slice(sink.output());
    let text = String::from_utf8(output).unwrap();
    assert!(
        text.contains("wrapped\tOptional<vector<float,2>>\n"),
        "{text}"
    );
    assert!(text.contains("tensor\tTensorView<2,1,1,0,255>\n"), "{text}");
    assert!(text.contains("specialization\tBase<1>\n"), "{text}");
    assert!(text.contains("position\t1\t0\n"), "{text}");
    assert_eq!(text.matches("see call to").count(), 5, "{text}");
    assert!(text.contains("see call to 'func4'"), "{text}");
    assert!(!text.contains("see call to 'func5'"), "{text}");
    assert_eq!(text, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_dominator_traversal_and_tree_queries() {
    use std::{env, process::Command, sync::Arc};

    use indexmap::IndexSet;

    use crate::{
        ir::IrBuilder,
        ir_dominators::{
            compute_postorder_with_reachability, get_postorder_on_reverse_cfg,
            get_reverse_mirrored_postorder,
        },
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("dominators").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let function = builder.create_func().unwrap();
    let mut blocks = Vec::new();
    for _ in 0..9 {
        builder.set_insert_location(InsertLocation::AtEnd(function));
        blocks.push(builder.emit_block().unwrap());
    }
    let condition = builder.get_bool_value(true).unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[0]));
    let first = builder.emit_var(integer, None).unwrap();
    let second = builder.emit_var(integer, None).unwrap();
    builder
        .emit_conditional_branch(condition, blocks[1], blocks[2])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[1]));
    builder.emit_branch(blocks[3], &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[2]));
    builder
        .emit_conditional_branch(condition, blocks[3], blocks[8])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[3]));
    builder
        .emit_conditional_branch(condition, blocks[4], blocks[5])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[4]));
    builder.emit_return().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[5]));
    builder.emit_missing_return().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[6]));
    builder.emit_branch(blocks[3], &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[7]));
    builder.emit_branch(blocks[7], &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(blocks[8]));
    builder.emit_branch(blocks[2], &[]).unwrap();

    let tree = builder
        .module_mut()
        .find_or_create_dominator_tree(function)
        .unwrap()
        .unwrap();
    let module = builder.module();
    let block_number = |block| {
        blocks
            .iter()
            .copied()
            .position(|id| Some(id) == block)
            .map_or(-1, |index| index as i32)
    };
    let print_order = |out: &mut String, label, order: &[InstId]| {
        out.push_str(label);
        for &block in order {
            write!(out, "\t{}", block_number(Some(block))).unwrap();
        }
        out.push('\n');
    };
    let mut output = String::new();
    let mut forward = vec![blocks[7]];
    let mut reachable = IndexSet::new();
    compute_postorder_with_reachability(module, function, &mut forward, &mut reachable, false)
        .unwrap();
    print_order(&mut output, "forward", &forward);
    print_order(
        &mut output,
        "mirrored",
        &get_reverse_mirrored_postorder(module, function).unwrap(),
    );
    print_order(
        &mut output,
        "reverse-cfg",
        &get_postorder_on_reverse_cfg(module, function).unwrap(),
    );
    output.push_str("reachable");
    for block in &blocks {
        write!(output, "\t{}", u8::from(reachable.contains(block))).unwrap();
    }
    output.push('\n');
    print_order(
        &mut output,
        "discovery",
        &reachable.into_iter().collect::<Vec<_>>(),
    );
    writeln!(
        output,
        "cache\t{}",
        u8::from(Arc::ptr_eq(
            &tree,
            &module.find_dominator_tree(function).unwrap()
        ))
    )
    .unwrap();
    output.push_str("idom");
    for &block in &blocks {
        write!(
            output,
            "\t{}",
            block_number(tree.immediate_dominator(block))
        )
        .unwrap();
    }
    output.push('\n');
    print_order(
        &mut output,
        "entry-children",
        &tree
            .immediately_dominated_blocks(blocks[0])
            .collect::<Vec<_>>(),
    );
    print_order(
        &mut output,
        "entry-descendants",
        &tree
            .properly_dominated_blocks(blocks[0])
            .collect::<Vec<_>>(),
    );
    print_order(
        &mut output,
        "join-children",
        &tree
            .immediately_dominated_blocks(blocks[3])
            .collect::<Vec<_>>(),
    );
    print_order(
        &mut output,
        "dead-descendants",
        &tree
            .properly_dominated_blocks(blocks[6])
            .collect::<Vec<_>>(),
    );
    write!(output, "dominates").unwrap();
    for result in [
        tree.properly_dominates(blocks[6], blocks[6]),
        tree.dominates(blocks[6], blocks[4]),
        tree.immediately_dominates(blocks[2], blocks[8]),
        tree.dominates_inst(module, first, second).unwrap(),
        tree.dominates_inst(module, second, first).unwrap(),
    ] {
        write!(output, "\t{}", u8::from(result)).unwrap();
    }
    output.push('\n');
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

fn fixture_module() -> (IrModule, SourceManager) {
    let mut names = NamePool::default();
    let mut module = IrModule::new();
    let root = module.root();
    module.set_name(Some(names.intern(b"ir_fixture")));
    let ty = module.allocate_inst(IrOp::IntType, 0).unwrap();
    let literal = module.allocate_inst(IrOp::IntLit, 0).unwrap();
    module
        .set_payload(literal, InstPayload::Integer((-903i64) as u64))
        .unwrap();
    let flag = module.allocate_inst(IrOp::BoolLit, 0).unwrap();
    module.set_payload(flag, InstPayload::Integer(1)).unwrap();
    let floating = module.allocate_inst(IrOp::FloatLit, 0).unwrap();
    module
        .set_payload(floating, InstPayload::Float(FLOAT_BITS))
        .unwrap();
    let pointer = module.allocate_inst(IrOp::PtrLit, 0).unwrap();
    module
        .set_payload(pointer, InstPayload::Pointer(POINTER_BITS))
        .unwrap();
    let void_literal = module.allocate_inst(IrOp::VoidLit, 0).unwrap();
    let string = module.allocate_inst(IrOp::StringLit, 0).unwrap();
    module
        .set_payload(string, InstPayload::Bytes(SYMBOL.to_vec()))
        .unwrap();
    let blob = module.allocate_inst(IrOp::BlobLit, 0).unwrap();
    module
        .set_payload(blob, InstPayload::Bytes(b"a\0\xff".to_vec()))
        .unwrap();
    let first = module.allocate_inst(IrOp::GlobalConstant, 1).unwrap();
    let second = module.allocate_inst(IrOp::GlobalConstant, 1).unwrap();
    let export_a = module.allocate_inst(IrOp::ExportDecoration, 1).unwrap();
    let export_b = module.allocate_inst(IrOp::ExportDecoration, 1).unwrap();

    for id in [
        literal,
        string,
        ty,
        first,
        blob,
        flag,
        floating,
        pointer,
        void_literal,
        second,
    ] {
        module.insert(id, InsertLocation::AtEnd(root)).unwrap();
    }
    module
        .insert(export_a, InsertLocation::AtStart(first))
        .unwrap();
    module
        .insert(export_b, InsertLocation::AtStart(second))
        .unwrap();
    for id in [literal, first, second] {
        module.set_full_type(id, Some(ty)).unwrap();
    }
    for (id, operand) in [
        (first, literal),
        (second, literal),
        (export_a, string),
        (export_b, string),
    ] {
        module
            .init_use(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(0),
                },
                Some(operand),
            )
            .unwrap();
    }

    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"ir.slang".to_vec()), b"ab\ncd\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(4).unwrap();
    module.set_source_loc(first, loc).unwrap();
    module.set_source_loc(second, loc).unwrap();

    (module, sources)
}

fn fixture() -> Vec<u8> {
    let (module, sources) = fixture_module();
    let mut builder = Builder::default();
    let mut cursor = BuildCursor::new(&mut builder);
    cursor.begin_list(SerialBinary::CONTAINER);
    let mut locations = SerialSourceLocWriter::new(sources);
    write_serialized_module_ir(&mut cursor, &module, Some(&mut locations)).unwrap();
    let mut data = SerialSourceLocData::default();
    locations.write(&mut data).unwrap();
    assert_eq!(data.write_to(&mut cursor), 0);
    cursor.end();
    builder.write_to_blob().unwrap().buffer().unwrap().to_vec()
}

fn restore(image: &[u8]) -> (IrModule, SourceManager, String) {
    let root = RootChunk::from_bytes(image).unwrap().list();
    let ir = root
        .find_data(IrModulePropertyKeys::IR_MODULE)
        .unwrap()
        .unwrap();
    let mut compiler = Vec::new();
    let mut name = Vec::new();
    let mut version = 0;
    let mut wire_version = 0;
    read_serialized_module_info(
        ir.chunk(),
        Some(&mut compiler),
        &mut version,
        Some(&mut name),
        Some(&mut wire_version),
    )
    .unwrap();
    assert_eq!(compiler, PINNED_COMPILER_VERSION);
    assert_eq!(name, b"ir_fixture");
    let metadata = format!(
        "{version}\t{wire_version}\t{}\t{}\n",
        String::from_utf8_lossy(&compiler),
        String::from_utf8_lossy(&name)
    );

    let debug = root.find_list(SerialSourceLocData::DEBUG).unwrap().unwrap();
    let mut data = SerialSourceLocData::default();
    data.read_from(debug).unwrap();
    let destination = SourceManager::default();
    let mut locs = SerialSourceLocReader::default();
    locs.read(&data, Some(&destination)).unwrap();
    let mut names = NamePool::default();
    let mut module = None;
    read_serialized_module_ir(ir.chunk(), &mut names, Some(&mut locs), &mut module).unwrap();
    let module = module.unwrap();
    assert_eq!(module.name(), names.lookup(b"ir_fixture").as_ref());
    (module, destination, metadata)
}

fn snapshot(image: &[u8]) -> String {
    let (module, sources, mut snapshot) = restore(image);
    writeln!(
        snapshot,
        "symbols\t{}",
        module.find_mangled_name(SYMBOL).len()
    )
    .unwrap();

    let mut instructions = Vec::new();
    let mut stack = vec![module.root()];
    while let Some(id) = stack.pop() {
        instructions.push(id);
        let children: Vec<_> = module.decorations_and_children(id).unwrap().collect();
        stack.extend(children.into_iter().rev());
    }
    let indices: HashMap<_, _> = instructions
        .iter()
        .enumerate()
        .map(|(index, &id)| (id, index as isize))
        .collect();
    let index_of = |id: Option<InstId>| id.map_or(-1, |id| indices[&id]);
    for id in instructions {
        let inst = module.inst(id).unwrap();
        write!(
            snapshot,
            "{}\t{}\t{}",
            inst.op().raw(),
            index_of(inst.parent()),
            index_of(inst.full_type())
        )
        .unwrap();
        for target in inst.operands() {
            write!(snapshot, "\t{}", index_of(target)).unwrap();
        }
        if inst.source_loc.is_valid() {
            let loc = sources.humane_loc(inst.source_loc, SourceLocType::Nominal);
            write!(
                snapshot,
                "\t{}:{}:{}",
                String::from_utf8_lossy(&loc.path.found_path),
                loc.line,
                loc.column
            )
            .unwrap();
        }
        match inst.payload() {
            InstPayload::Integer(bits) => write!(snapshot, "\t{}", *bits as i64).unwrap(),
            InstPayload::Float(bits) => write!(snapshot, "\t{bits}").unwrap(),
            InstPayload::Pointer(bits) => write!(snapshot, "\t{bits}").unwrap(),
            InstPayload::Bytes(bytes) => {
                write!(snapshot, "\t{}", bytes.len()).unwrap();
                for byte in bytes {
                    write!(snapshot, ":{byte}").unwrap();
                }
            }
            InstPayload::None => {}
        }
        snapshot.push_str("\tuses");
        for edge in module.uses(id).unwrap() {
            write!(snapshot, ":{}:", indices[&edge.user]).unwrap();
            match edge.slot {
                UseSlot::FullType => snapshot.push('t'),
                UseSlot::Operand(index) => write!(snapshot, "{index}").unwrap(),
            }
        }
        snapshot.push('\n');
    }
    snapshot
}

#[test]
fn ir_round_trip_builds_forward_refs_use_order_and_mangled_names() {
    let image = fixture();
    let (module, source_mgr, _) = restore(&image);
    let globals = module.find_mangled_name(SYMBOL);
    assert_eq!(globals.len(), 2);
    let first = module.inst(globals[0]).unwrap();
    let second = module.inst(globals[1]).unwrap();
    assert_eq!(first.operand(0), second.operand(0));
    assert_eq!(first.full_type(), second.full_type());
    let literal = first.operand(0).unwrap();
    assert_eq!(
        module
            .uses(literal)
            .unwrap()
            .map(|edge| edge.user)
            .collect::<Vec<_>>(),
        [globals[1], globals[0]]
    );
    assert_eq!(
        module.inst(literal).unwrap().payload(),
        &InstPayload::Integer((-903i64) as u64)
    );
    let children = module.children(module.root()).unwrap().collect::<Vec<_>>();
    assert_eq!(
        children
            .iter()
            .map(|&id| module.inst(id).unwrap().op())
            .collect::<Vec<_>>(),
        [
            IrOp::IntType,
            IrOp::GlobalConstant,
            IrOp::GlobalConstant,
            IrOp::IntLit,
            IrOp::BoolLit,
            IrOp::FloatLit,
            IrOp::PtrLit,
            IrOp::VoidLit,
            IrOp::StringLit,
            IrOp::BlobLit,
        ]
    );
    assert_eq!(
        module.inst(children[5]).unwrap().payload(),
        &InstPayload::Float(FLOAT_BITS)
    );
    assert_eq!(
        module.inst(children[6]).unwrap().payload(),
        &InstPayload::Pointer(POINTER_BITS)
    );
    assert_eq!(
        module.inst(children[7]).unwrap().payload(),
        &InstPayload::None
    );
    let loc = source_mgr.humane_loc(first.source_loc, SourceLocType::Nominal);
    assert_eq!(loc.path.found_path, b"ir.slang");
    assert_eq!((loc.line, loc.column), (2, 2));
}

#[test]
fn unsupported_serialization_version_is_reported_before_loading_the_graph() {
    let mut bytes = fixture();
    let ir = RootChunk::from_bytes(&bytes)
        .unwrap()
        .list()
        .find_data(IrModulePropertyKeys::IR_MODULE)
        .unwrap()
        .unwrap();
    let payload_at = ir.payload().as_ptr().addr() - bytes.as_ptr().addr();
    let root = crate::fossil::get_root_value(ir.payload()).unwrap();
    let version_at = payload_at + root.field(0).unwrap().data_offset().unwrap();
    bytes[version_at..version_at + 8].copy_from_slice(&17u64.to_ne_bytes());
    let ir = RootChunk::from_bytes(&bytes)
        .unwrap()
        .list()
        .find_data(IrModulePropertyKeys::IR_MODULE)
        .unwrap()
        .unwrap();
    let mut serialization_version = 0;
    let mut module_version = u64::MAX;
    assert_eq!(
        read_serialized_module_info(
            ir.chunk(),
            None,
            &mut module_version,
            None,
            Some(&mut serialization_version)
        ),
        Err(MetadataError::UnsupportedVersion)
    );
    assert_eq!(serialization_version, 17);
    assert_eq!(module_version, u64::MAX);
    let mut output = None;
    assert_eq!(
        read_serialized_module_ir(ir.chunk(), &mut NamePool::default(), None, &mut output),
        Err(ModuleError::Metadata(MetadataError::UnsupportedVersion))
    );
    assert!(output.is_none());
}

#[test]
fn unknown_stable_opcode_publishes_the_partial_module_and_reports_failure() {
    let mut bytes = fixture();
    let ir = RootChunk::from_bytes(&bytes)
        .unwrap()
        .list()
        .find_data(IrModulePropertyKeys::IR_MODULE)
        .unwrap()
        .unwrap();
    let payload_at = ir.payload().as_ptr().addr() - bytes.as_ptr().addr();
    let table = get_root_value(ir.payload())
        .unwrap()
        .field(2)
        .unwrap()
        .ptr_target()
        .unwrap()
        .unwrap()
        .field(2)
        .unwrap()
        .field(0)
        .unwrap()
        .ptr_target()
        .unwrap()
        .unwrap();
    let known = Scalar::Int32(get_opcode_stable_name(IrOp::VoidLit) as i32);
    let opcode = (0..table.element_count().unwrap())
        .map(|index| table.element(index).unwrap().field(0).unwrap())
        .find(|field| field.scalar() == Ok(known))
        .unwrap();
    let opcode_at = payload_at + opcode.data_offset().unwrap();
    bytes[opcode_at..opcode_at + 4].copy_from_slice(&(-1i32).to_ne_bytes());
    let ir = RootChunk::from_bytes(&bytes)
        .unwrap()
        .list()
        .find_data(IrModulePropertyKeys::IR_MODULE)
        .unwrap()
        .unwrap();

    let mut output = None;
    let mut names = NamePool::default();
    assert_eq!(
        read_serialized_module_ir(ir.chunk(), &mut names, None, &mut output),
        Err(ModuleError::UnrecognizedInstructions)
    );
    let module = output.unwrap();
    assert!(
        module
            .children(module.root())
            .unwrap()
            .any(|id| module.inst(id).unwrap().op() == IrOp::Unrecognized)
    );
    assert_eq!(module.name(), names.lookup(b"ir_fixture").as_ref());
    assert!(module.find_mangled_name(SYMBOL).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_ir_modules_match_bytes_and_cross_read() {
    use std::{
        env,
        io::Write as _,
        process::{Command, Stdio},
    };
    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(&probe).arg("write").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let wrapped = fixture();
    let mut reader = Command::new(probe)
        .arg("read")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    reader.stdin.take().unwrap().write_all(&wrapped).unwrap();
    let native_read = reader.wait_with_output().unwrap();
    assert!(
        native_read.status.success(),
        "{}",
        String::from_utf8_lossy(&native_read.stderr)
    );
    assert_eq!(
        snapshot(&native.stdout),
        String::from_utf8(native_read.stdout).unwrap()
    );
    assert_eq!(wrapped, native.stdout);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_builders_match_literal_bits_array_identity_and_specialization_rate() {
    use std::{env, process::Command};

    use crate::ir::IrBuilder;

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("builder").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    let cases = [
        (IrOp::FloatType, f64::from_bits(0xfff0_0008_4000_0000)),
        (IrOp::FloatType, -0.0),
        (IrOp::HalfType, 1023.5 / (1u32 << 24) as f64),
        (IrOp::FloatE4M3Type, 15.0 / 1024.0),
        (IrOp::FloatE5M2Type, 7.0 / (1u32 << 17) as f64),
        (IrOp::BFloat16Type, 1.0 + 1.0 / 256.0),
    ];
    let mut output = String::new();
    for (op, input) in cases {
        let ty = builder.get_type(op, &[]).unwrap();
        let first = builder.get_float_value(ty, input).unwrap();
        let second = builder.get_float_value(ty, input).unwrap();
        let InstPayload::Float(bits) = builder.module().inst(first).unwrap().payload() else {
            panic!("the builder returned a non-float payload");
        };
        writeln!(
            output,
            "{}\t{}\t{}",
            op.raw(),
            bits,
            u8::from(first == second)
        )
        .unwrap();
    }

    let int_type = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float_type = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let uint_type = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let unsigned_length = builder.get_int_value(uint_type, 8).unwrap();
    let signed_length = builder.get_int_value(int_type, 8).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, float_type, Some(unsigned_length), None)
        .unwrap();
    let equivalent = builder
        .get_array_type_base(IrOp::ArrayType, float_type, Some(signed_length), None)
        .unwrap();
    writeln!(
        output,
        "array\t{}\t{}",
        u8::from(array == equivalent),
        u8::from(builder.module().inst(array).unwrap().operand(1) == Some(signed_length))
    )
    .unwrap();

    let generated = builder
        .get_array_type(float_type, Some(unsigned_length), None)
        .unwrap();
    let strided = builder
        .get_array_type(float_type, Some(unsigned_length), Some(signed_length))
        .unwrap();
    writeln!(
        output,
        "generated-array\t{}\t{}\t{}\t{}",
        u8::from(generated == equivalent),
        u8::from(builder.module().inst(generated).unwrap().operand(1) == Some(unsigned_length)),
        u8::from(builder.module().inst(strided).unwrap().operand(1) == Some(unsigned_length)),
        u8::from(builder.module().inst(strided).unwrap().operand(2) == Some(signed_length))
    )
    .unwrap();

    let spec_rate = builder.get_type(IrOp::SpecConstRate, &[]).unwrap();
    let const_expr = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let spec_int = builder
        .get_rate_qualified_type(spec_rate, int_type)
        .unwrap();
    let const_int = builder
        .get_rate_qualified_type(const_expr, int_type)
        .unwrap();
    let spec_float = builder
        .get_rate_qualified_type(spec_rate, float_type)
        .unwrap();
    let mut global_param = |ty| {
        let module = builder.module_mut();
        let id = module.allocate_inst(IrOp::GlobalParam, 0).unwrap();
        module.set_full_type(id, Some(ty)).unwrap();
        module.insert(id, InsertLocation::AtEnd(root)).unwrap();
        id
    };
    let specialization = global_param(spec_int);
    let runtime = global_param(int_type);
    let float_specialization = global_param(spec_float);
    let half = builder.get_float_value(float_type, 0.5).unwrap();
    let constant_args = [Some(specialization), Some(signed_length)];
    let mixed_args = [Some(specialization), Some(runtime)];
    let floating_args = [Some(float_specialization), Some(half)];
    let sum = builder
        .create_inst(IrOp::Add, Some(const_int), &constant_args, &[])
        .unwrap();
    let same_sum = builder
        .create_inst(IrOp::Add, Some(int_type), &constant_args, &[])
        .unwrap();
    let mixed = builder
        .create_inst(IrOp::Add, Some(int_type), &mixed_args, &[])
        .unwrap();
    let floating = builder
        .create_inst(IrOp::Add, Some(float_type), &floating_args, &[])
        .unwrap();
    let module = builder.module();
    let facts = [
        sum == same_sum,
        module.inst(sum).unwrap().full_type() == Some(spec_int),
        module.inst(sum).unwrap().parent() == Some(root),
        module.inst(mixed).unwrap().parent().is_none(),
        module.inst(floating).unwrap().parent().is_none(),
    ];
    output.push_str("spec");
    for fact in facts {
        write!(output, "\t{}", u8::from(fact)).unwrap();
    }
    output.push('\n');
    assert_eq!(output.as_bytes(), native.stdout.as_slice());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_builders_match_debug_defaults_and_resource_operand_lists() {
    use std::{env, process::Command};

    use crate::ir::IrBuilder;

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe)
        .arg("structured-builder")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let source = builder
        .emit_debug_source(b"debug.slang", b"int f() {}", true)
        .unwrap();
    let compilation = builder.emit_debug_compilation_unit(source).unwrap();
    let name = builder.get_string_value(b"f").unwrap();
    let line = builder.get_default_int_value(7).unwrap();
    let column = builder.get_default_int_value(1).unwrap();
    let function = builder
        .emit_debug_function(name, line, column, source, integer, None)
        .unwrap();
    let with_parent = builder
        .emit_debug_function(name, line, column, source, integer, Some(compilation))
        .unwrap();
    let scope = builder
        .emit_debug_lexical_block(source, line, column, function)
        .unwrap();
    let var = builder
        .emit_debug_var(integer, source, line, column, scope, None)
        .unwrap();
    let parameter = builder
        .emit_debug_var(integer, source, line, column, scope, Some(column))
        .unwrap();
    let inline_site = builder
        .emit_debug_inlined_at(line, column, source, function, None)
        .unwrap();
    let nested = builder
        .emit_debug_inlined_at(line, column, source, function, Some(inline_site))
        .unwrap();
    let mut output = String::from("debug");
    for id in [function, with_parent, var, parameter, inline_site, nested] {
        write!(
            output,
            "\t{}",
            builder.module().inst(id).unwrap().operand_count()
        )
        .unwrap();
    }
    let outer = builder.module().inst(nested).unwrap().operand(4);
    writeln!(output, "\t{}", u8::from(outer == Some(inline_site))).unwrap();

    let short_length = builder.get_default_int_value(2).unwrap();
    let boundary_length = builder.get_default_int_value(4096).unwrap();
    let long_length = builder.get_default_int_value(4097).unwrap();
    let short = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(short_length), None)
        .unwrap();
    let long = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(long_length), None)
        .unwrap();
    let boundary_type = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(boundary_length), None)
        .unwrap();
    let array = builder
        .emit_default_construct(short, false)
        .unwrap()
        .unwrap();
    let deferred = builder.emit_default_construct(long, true).unwrap().unwrap();
    let boundary = builder
        .emit_default_construct(boundary_type, false)
        .unwrap()
        .unwrap();
    let has_no_expanded_long_default = builder
        .emit_default_construct(long, false)
        .unwrap()
        .is_none();
    let array = builder.module().inst(array).unwrap();
    writeln!(
        output,
        "default\t{}\t{}\t{}\t{}\t{}\t{}",
        array.op().raw(),
        array.operand_count(),
        u8::from(array.operand(0) == array.operand(1)),
        u8::from(has_no_expanded_long_default),
        builder.module().inst(deferred).unwrap().op().raw(),
        builder.module().inst(boundary).unwrap().operand_count()
    )
    .unwrap();

    let interface = builder
        .module_mut()
        .allocate_inst(IrOp::InterfaceType, 0)
        .unwrap();
    builder
        .module_mut()
        .insert(interface, InsertLocation::AtEnd(root))
        .unwrap();
    let matrix_ty = builder
        .get_type(
            IrOp::CoopMatrixType,
            &[interface, column, line, line, column].map(Some),
        )
        .unwrap();
    let matrix = builder
        .emit_default_construct(matrix_ty, false)
        .unwrap()
        .unwrap();
    let matrix = builder.module().inst(matrix).unwrap();
    writeln!(
        output,
        "coop\t{}\t{}\t{}",
        matrix.op().raw(),
        matrix.operand_count(),
        u8::from(matrix.operand(0).is_none())
    )
    .unwrap();

    let heap = builder.emit_spirv_resource_descriptor_heap().unwrap();
    let value = builder.get_default_int_value(50).unwrap();
    let alignment = builder.get_default_int_value(16).unwrap();
    let default_store = builder
        .emit_byte_address_buffer_store(heap, column, None, value)
        .unwrap();
    let aligned_store = builder
        .emit_byte_address_buffer_store(heap, column, Some(alignment), value)
        .unwrap();
    let null_alignment = builder
        .emit_byte_address_buffer_store_with_alignment(heap, column, None, value)
        .unwrap();
    let module = builder.module();
    let default_store = module.inst(default_store).unwrap();
    let default_alignment = default_store.operand(2).unwrap();
    let alignment_ty = module
        .inst(module.data_type(default_alignment).unwrap().unwrap())
        .unwrap()
        .op();
    let InstPayload::Integer(bits) = module.inst(default_alignment).unwrap().payload() else {
        panic!("the default alignment must be an integer");
    };
    writeln!(
        output,
        "resource\t{}\t{}\t{}\t{}\t{}\t{}",
        default_store.operand_count(),
        alignment_ty.raw(),
        *bits as i64,
        u8::from(module.inst(aligned_store).unwrap().operand(2) == Some(alignment)),
        module.inst(null_alignment).unwrap().operand_count(),
        u8::from(module.inst(null_alignment).unwrap().operand(2).is_none())
    )
    .unwrap();
    assert_eq!(output.as_bytes(), native.stdout.as_slice());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_casts_match_opcode_sequences_shape_and_pointer_width_indices() {
    use std::{env, process::Command};

    use crate::ir::IrBuilder;

    fn global_param(builder: &mut IrBuilder<'_>, ty: InstId) -> InstId {
        let module = builder.module_mut();
        let id = module.allocate_inst(IrOp::GlobalParam, 0).unwrap();
        module.set_full_type(id, Some(ty)).unwrap();
        module
            .insert(id, InsertLocation::AtEnd(module.root()))
            .unwrap();
        id
    }

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("casts").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let f32 = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let i32 = builder.get_type(IrOp::IntType, &[]).unwrap();
    let boolean = builder.get_type(IrOp::BoolType, &[]).unwrap();
    let floating = builder.get_float_value(f32, -2.75).unwrap();
    let compared = builder.emit_cast(boolean, floating, true).unwrap().unwrap();
    let constexpr_compare = builder.emit_constexpr_cast(boolean, floating).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let discarded = builder.emit_cast(void, floating, true).unwrap().unwrap();
    let rate = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let const_ty = builder.get_rate_qualified_type(rate, i32).unwrap();
    let qualified = builder
        .emit_cast(const_ty, floating, false)
        .unwrap()
        .unwrap();
    let string = builder.get_string_value(b"x").unwrap();
    let rejects_other = builder.emit_cast(i32, string, false).unwrap().is_none();
    let builtin = builder.emit_cast(i32, string, true).unwrap().unwrap();
    let graph = builder.module();
    let compared = graph.inst(compared).unwrap();
    let constexpr_compare = graph.inst(constexpr_compare).unwrap();
    let qualified = graph.inst(qualified).unwrap();
    let mut output = String::new();
    writeln!(
        output,
        "cast\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        compared.op().raw(),
        compared.operand_count(),
        constexpr_compare.op().raw(),
        constexpr_compare.operand_count(),
        graph.inst(discarded).unwrap().op().raw(),
        qualified.op().raw(),
        u8::from(qualified.full_type() == Some(const_ty)),
        u8::from(rejects_other),
        graph.inst(builtin).unwrap().op().raw(),
    )
    .unwrap();

    let enum_ty = builder
        .module_mut()
        .allocate_inst(IrOp::EnumType, 1)
        .unwrap();
    builder
        .module_mut()
        .init_use(
            UseId {
                user: enum_ty,
                slot: UseSlot::Operand(0),
            },
            Some(i32),
        )
        .unwrap();
    builder
        .module_mut()
        .insert(enum_ty, InsertLocation::AtEnd(root))
        .unwrap();
    let rows = builder.get_int_value(i32, 2).unwrap();
    let columns = builder.get_int_value(i32, 3).unwrap();
    let layout = builder.get_int_value(i32, 1).unwrap();
    let from = builder
        .get_type(
            IrOp::MatrixType,
            &[enum_ty, rows, columns, layout].map(Some),
        )
        .unwrap();
    let to = builder
        .get_type(IrOp::MatrixType, &[f32, rows, columns, layout].map(Some))
        .unwrap();
    let from = global_param(&mut builder, from);
    let converted = builder.emit_cast(to, from, true).unwrap().unwrap();
    let graph = builder.module();
    let converted = graph.inst(converted).unwrap();
    let middle = graph.inst(converted.operand(0).unwrap()).unwrap();
    let middle_ty = graph.inst(middle.full_type().unwrap()).unwrap();
    writeln!(
        output,
        "chain\t{}\t{}\t{}\t{}",
        middle.op().raw(),
        converted.op().raw(),
        graph
            .inst(middle_ty.operand(0).unwrap())
            .unwrap()
            .op()
            .raw(),
        u8::from(
            middle_ty
                .operands()
                .skip(1)
                .eq([Some(rows), Some(columns), Some(layout)])
        ),
    )
    .unwrap();

    let vec2_ty = builder.get_vector_type(i32, 2).unwrap();
    let vec3_ty = builder.get_vector_type(i32, 3).unwrap();
    let vec4_ty = builder.get_vector_type(i32, 4).unwrap();
    let vec3 = global_param(&mut builder, vec3_ty);
    let shrink = builder.emit_vector_reshape(vec2_ty, vec3).unwrap();
    let grow = builder.emit_vector_reshape(vec4_ty, vec3).unwrap();
    let graph = builder.module();
    let shrink = graph.inst(shrink).unwrap();
    let grow = graph.inst(grow).unwrap();
    let InstPayload::Integer(zero) = graph.inst(grow.operand(3).unwrap()).unwrap().payload() else {
        panic!("vector tail must be the integer zero");
    };
    writeln!(
        output,
        "reshape\t{}\t{}\t{}\t{}\t{}",
        shrink.op().raw(),
        shrink.operand_count(),
        grow.op().raw(),
        grow.operand_count(),
        *zero as i64,
    )
    .unwrap();

    let tuple = builder.emit_make_tuple_inferred(&[rows, columns]).unwrap();
    let second = builder
        .emit_get_tuple_element_constant_index(Some(i32), tuple, 1)
        .unwrap();
    write!(output, "tuple\t{}", u8::from(second == Some(columns))).unwrap();
    if let Ok(wide) = usize::try_from(1u64 << 32) {
        let wide = builder
            .emit_get_tuple_element_constant_index(Some(i32), tuple, wide)
            .unwrap()
            .unwrap();
        let graph = builder.module();
        let wide = graph.inst(wide).unwrap();
        let InstPayload::Integer(bits) = graph.inst(wide.operand(1).unwrap()).unwrap().payload()
        else {
            panic!("the narrowed tuple index must be an integer");
        };
        write!(output, "\t{}\t{}", wide.op().raw(), *bits as i64).unwrap();
    }
    output.push('\n');
    assert_eq!(output.as_bytes(), native.stdout.as_slice());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_global_placement_linking_order_and_memory_attributes() {
    use std::{env, process::Command};

    use crate::{ir::IrBuilder, type_system_shared::AnnotationKind};

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("declarations").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let detached = builder.create_generic().unwrap();
    let generic = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    let first = builder.emit_block().unwrap();
    let marker = builder
        .add_decoration(first, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    let same_marker = builder
        .add_decoration(first, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    let ordinary = builder.emit_var(integer, None).unwrap();
    let tail = builder.emit_param(Some(integer)).unwrap();
    let head = builder.emit_param_at_head(Some(integer)).unwrap();
    let second = builder.emit_block().unwrap();
    let module = builder.module();
    let facts = [
        module.inst(detached).unwrap().parent().is_none(),
        module.inst(generic).unwrap().parent() == Some(root),
        marker == same_marker,
        module.block_params(first).unwrap().eq([head, tail])
            && module.first_ordinary_inst(first).unwrap() == Some(ordinary),
        module.inst(first).unwrap().next() == Some(second)
            && module.inst(second).unwrap().parent() == Some(generic),
        builder.insertion_block().unwrap() == Some(second),
    ];
    let mut output = String::from("declarations");
    for fact in facts {
        write!(output, "\t{}", u8::from(fact)).unwrap();
    }
    output.push('\n');

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let a = builder.create_global_param(Some(integer)).unwrap();
    let b = builder.create_func().unwrap();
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
    let linking = builder.module().get_or_create_linking_info().unwrap();
    let exports = linking.hlsl_exports();
    writeln!(
        output,
        "link\t{}\t{}\t{}\t{}\t{}",
        linking.global_params().len(),
        exports.len(),
        u8::from(exports == [a, b]),
        linking.known_builtins().len(),
        linking.annotations_for_target(Some(a)).len(),
    )
    .unwrap();

    let constexpr = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let inner = builder.get_rate_qualified_type(constexpr, integer).unwrap();
    let ptr = builder.get_type(IrOp::PtrType, &[Some(inner)]).unwrap();
    let group_shared = builder.get_type(IrOp::GroupSharedRate, &[]).unwrap();
    let outer = builder.get_rate_qualified_type(group_shared, ptr).unwrap();
    let address = builder.create_global_param(Some(outer)).unwrap();
    let loaded = builder.emit_load(address).unwrap();
    let align = builder.get_default_int_value(16).unwrap();
    let scope = builder.get_default_int_value(2).unwrap();
    let aligned = builder
        .emit_load_with_alignment(Some(integer), address, Some(align))
        .unwrap();
    let stored = builder
        .emit_store_with_memory_scope(address, loaded, Some(align), Some(scope))
        .unwrap();
    let copy = builder
        .emit_copy_logical(address, address, Some(aligned))
        .unwrap();
    let module = builder.module();
    let aligned = module.inst(aligned).unwrap();
    let stored = module.inst(stored).unwrap();
    let copy = module.inst(copy).unwrap();
    writeln!(
        output,
        "memory\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(module.inst(loaded).unwrap().full_type() == Some(integer)),
        u8::from(stored.full_type().is_none()),
        stored.operand_count(),
        u8::from(stored.operand(2) == aligned.operand(1)),
        module.inst(stored.operand(3).unwrap()).unwrap().op().raw(),
        copy.operand_count(),
        u8::from(copy.operand(2) == aligned.operand(1)),
    )
    .unwrap();
    assert_eq!(output.as_bytes(), native.stdout.as_slice());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_cfg_edges_and_element_address_operands() {
    use std::{env, process::Command};

    use crate::ir::IrBuilder;

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("control-flow").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    let condition = builder.get_bool_value(true).unwrap();
    let (conditional, yes, no, after) = builder.emit_if_else_with_blocks(condition).unwrap();
    let graph = builder.module();
    let mut output = String::new();
    let successors = graph.block_successors(entry).unwrap();
    writeln!(
        output,
        "if\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(graph.block_terminator(entry).unwrap() == Some(conditional)),
        u8::from(
            graph
                .children(function)
                .unwrap()
                .eq([entry, yes, after, no])
        ),
        successors.len(),
        u8::from(successors.eq([Some(yes), Some(no)])),
        graph.predecessor_edges(after).unwrap().count(),
        u8::from(builder.insertion_block().unwrap() == Some(yes)),
    )
    .unwrap();

    builder.emit_branch(after, &[]).unwrap();
    let switch_break = builder.create_block().unwrap();
    builder
        .module_mut()
        .insert(switch_break, InsertLocation::AtEnd(function))
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(no));
    let one = builder.get_default_int_value(1).unwrap();
    let two = builder.get_default_int_value(2).unwrap();
    builder
        .emit_switch(
            one,
            switch_break,
            after,
            &[Some(one), Some(after), Some(two), Some(after)],
        )
        .unwrap();
    let graph = builder.module();
    write!(
        output,
        "switch\t{}\t{}",
        graph.block_successors(no).unwrap().len(),
        graph.predecessor_edges(switch_break).unwrap().count(),
    )
    .unwrap();
    for edge in graph.predecessor_edges(after).unwrap() {
        let edge = edge.unwrap();
        let predecessor = graph.inst(edge.user).unwrap().parent();
        let UseSlot::Operand(slot) = edge.slot else {
            panic!("an edge must be an operand")
        };
        write!(
            output,
            "\t{}:{slot}",
            if predecessor == Some(no) { 'f' } else { 't' }
        )
        .unwrap();
    }
    output.push('\n');

    output.push_str("reverse-switch");
    for edge in graph.successor_edges(no).unwrap().rev() {
        let UseSlot::Operand(slot) = edge.slot else {
            panic!("a successor must be an operand");
        };
        write!(output, "\t{slot}").unwrap();
    }
    output.push('\n');

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let i32 = builder.get_type(IrOp::IntType, &[]).unwrap();
    let count = builder.get_default_int_value(8).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, i32, Some(count), None)
        .unwrap();
    let pointer = builder.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let group = builder.get_type(IrOp::GroupSharedRate, &[]).unwrap();
    let rate = builder.get_rate_qualified_type(group, pointer).unwrap();
    let storage = builder.create_global_param(Some(rate)).unwrap();
    let element = builder.emit_element_address(storage, one).unwrap();
    let graph = builder.module();
    let element = graph.inst(element).unwrap();
    let element_type = element.full_type().unwrap();
    let (_, address, layout) = graph.pointer_type_qualifiers(element_type).unwrap();
    writeln!(
        output,
        "element\t{}\t{}\t{}\t{}",
        element.op().raw(),
        u8::from(graph.inst(element_type).unwrap().operand(0) == Some(i32)),
        address,
        u8::from(layout.is_none()),
    )
    .unwrap();

    let four = builder.get_default_int_value(4).unwrap();
    let layout = builder.get_default_int_value(0).unwrap();
    let matrix = builder
        .get_type(IrOp::MatrixType, &[i32, four, four, layout].map(Some))
        .unwrap();
    let dest = builder.emit_var(matrix, None).unwrap();
    let vector = builder.get_vector_type(i32, 2).unwrap();
    let source = builder
        .emit_make_vector(Some(vector), &[Some(one), Some(two)])
        .unwrap();
    let store = builder
        .emit_matrix_swizzle_store(dest, source, &[(2, 0), (1, 3)])
        .unwrap();
    let graph = builder.module();
    let store = graph.inst(store).unwrap();
    write!(
        output,
        "matrix-store\t{}",
        u8::from(store.full_type().is_none())
    )
    .unwrap();
    for index in store.operands().skip(2) {
        write!(output, "\t{}", graph.int_value(index.unwrap()).unwrap()).unwrap();
    }
    output.push('\n');
    assert_eq!(output.as_bytes(), native.stdout.as_slice());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_storage_arithmetic_managed_pointers_and_spirv_asm() {
    use std::{env, process::Command};

    use crate::{
        ir::{IrBuilder, TypeLayoutRuleName},
        type_system_shared::AddressSpace,
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("storage-and-asm").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let unsigned = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let one = builder.get_default_int_value(1).unwrap();
    let two = builder.get_default_int_value(2).unwrap();
    let iface = builder.create_interface_type(&[]).unwrap();
    let com_type = builder.get_type(IrOp::ComPtrType, &[Some(iface)]).unwrap();
    let com = builder.create_global_param(Some(com_type)).unwrap();
    let iface_value = builder.create_global_param(Some(iface)).unwrap();
    let buffer_type = builder
        .get_type(IrOp::HLSLRWStructuredBufferType, &[Some(integer)])
        .unwrap();
    let buffer = builder.create_global_param(Some(buffer_type)).unwrap();
    let wrapped_buffer_type = builder.get_attributed_type(buffer_type, &[]).unwrap();
    let wrapped_buffer = builder
        .create_global_param(Some(wrapped_buffer_type))
        .unwrap();
    let function = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function));
    let entry = builder.emit_block().unwrap();
    let config = builder
        .emit_make_storage_type_lowering_config(
            AddressSpace::UserPointer,
            TypeLayoutRuleName::Std140,
            true,
        )
        .unwrap();

    let external = builder.emit_global_constant(integer).unwrap();
    let null = builder
        .emit_global_constant_with_value(integer, None)
        .unwrap();
    let definition = builder
        .emit_global_constant_with_value(integer, Some(one))
        .unwrap();
    let local = builder.emit_var(integer, None).unwrap();
    let load = builder
        .emit_cast_storage_to_logical_deref(integer, local, config)
        .unwrap();
    let deref = builder
        .emit_cast_storage_to_logical_deref(unsigned, local, config)
        .unwrap();
    let cast_value = builder
        .emit_cast_storage_to_logical(unsigned, one, config)
        .unwrap();
    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let size = builder.emit_size_of(integer, Some(layout)).unwrap();
    let shift = builder.emit_shr(integer, two, one).unwrap();
    let const_shift = builder.emit_constexpr_shr(unsigned, two, one).unwrap();
    let comparison = builder.emit_less(one, two).unwrap();
    let mask = builder.emit_wave_mask_match(unsigned, two, one).unwrap();
    let identity = builder
        .emit_cast_storage_to_logical(integer, one, config)
        .unwrap();

    let native_ptr = builder.emit_get_native_ptr(iface_value).unwrap();
    let from_com = builder.emit_get_native_ptr(com).unwrap();
    let extract_type = builder.emit_extract_existential_type(iface_value).unwrap();
    let extract_value = builder
        .emit_extract_existential_value(extract_type, iface_value)
        .unwrap();
    let from_extract = builder.emit_get_native_ptr(extract_value).unwrap();
    let managed = builder.emit_var(com_type, None).unwrap();
    let write_ref = builder.emit_get_managed_ptr_write_ref(managed).unwrap();

    let element_ptr = builder
        .emit_rw_structured_buffer_get_element_ptr(buffer, one)
        .unwrap();
    let explicit_ptr_type = builder.get_type(IrOp::PtrType, &[Some(unsigned)]).unwrap();
    let explicit_element_ptr = builder
        .emit_rw_structured_buffer_get_element_ptr_as(explicit_ptr_type, buffer, two)
        .unwrap();
    let marker = builder.emit_non_uniform_resource_index_inst(one).unwrap();
    let wrapped_element = builder
        .emit_rw_structured_buffer_get_element_ptr(wrapped_buffer, one)
        .unwrap();
    let inferred_ptr_type = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();

    let asm = builder.emit_spirv_asm(Some(integer)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(asm));
    let opcode = builder.emit_spirv_asm_operand_literal(two).unwrap();
    let detached = builder.create_spirv_asm_operand_inst(local).unwrap();
    let attached = builder.emit_spirv_asm_operand_inst(local).unwrap();
    let bare_enum = builder.emit_spirv_asm_operand_enum(one).unwrap();
    let typed_enum = builder
        .emit_spirv_asm_operand_enum_with_type(one, Some(unsigned))
        .unwrap();
    let sampled = builder
        .emit_spirv_asm_operand_sampled_type(integer)
        .unwrap();
    let image = builder.emit_spirv_asm_operand_image_type(integer).unwrap();
    let sampled_image = builder
        .emit_spirv_asm_operand_sampled_image_type(integer)
        .unwrap();
    let result = builder.emit_spirv_asm_operand_result().unwrap();
    let asm_inst = builder
        .emit_spirv_asm_inst(opcode, &[Some(typed_enum), Some(result)])
        .unwrap();

    let graph = builder.module();
    let inst = |id| graph.inst(id).unwrap();
    let ty = |id| inst(id).full_type().unwrap();
    let ty_op = |id| inst(ty(id)).op().raw();
    let mut output = String::new();
    write!(output, "config\t{}", ty_op(config)).unwrap();
    for operand in inst(config).operands().flatten() {
        let InstPayload::Integer(value) = inst(operand).payload() else {
            panic!("integer operand expected in storage config")
        };
        write!(output, "\t{}:{}", ty_op(operand), *value as i64).unwrap();
    }
    output.push('\n');
    writeln!(
        output,
        "global\t{}\t{}\t{}",
        inst(external).operand_count(),
        u8::from(inst(null).operand_count() == 1 && inst(null).operand(0).is_none()),
        u8::from(
            inst(definition).operand(0) == Some(one) && inst(definition).parent() == Some(root)
        ),
    )
    .unwrap();
    writeln!(
        output,
        "storage\t{}\t{}\t{}",
        u8::from(identity == one),
        u8::from(inst(load).operand(0) == Some(local)),
        u8::from(
            inst(deref).operand(1) == Some(config) && inst(cast_value).operand(1) == Some(config)
        ),
    )
    .unwrap();
    output.push_str("typed");
    for value in [
        load,
        deref,
        cast_value,
        size,
        shift,
        const_shift,
        comparison,
        mask,
    ] {
        write!(output, "\t{}:{}", inst(value).op().raw(), ty_op(value)).unwrap();
    }
    output.push('\n');
    writeln!(
        output,
        "native\t{}\t{}\t{}\t{}\t{}",
        ty_op(native_ptr),
        u8::from(inst(ty(native_ptr)).operand(0) == Some(iface)),
        u8::from(ty(from_com) == ty(native_ptr)),
        u8::from(inst(from_extract).operand(0) == Some(iface_value)),
        u8::from(inst(ty(write_ref)).operand(0) == Some(ty(native_ptr))),
    )
    .unwrap();
    writeln!(
        output,
        "buffer\t{}\t{}\t{}\t{}\t{}",
        u8::from(ty(element_ptr) == inferred_ptr_type),
        u8::from(ty(explicit_element_ptr) == explicit_ptr_type),
        u8::from(
            inst(explicit_element_ptr)
                .operands()
                .eq([Some(buffer), Some(two)])
        ),
        u8::from(ty(marker) == ty(one)),
        u8::from(inst(ty(wrapped_element)).operand(0) == Some(buffer_type)),
    )
    .unwrap();
    writeln!(
        output,
        "asm\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(inst(asm).parent() == Some(entry)),
        u8::from(inst(detached).parent().is_none()),
        u8::from(inst(attached).parent() == Some(asm)),
        u8::from(ty(attached) == ty(local)),
        inst(bare_enum).operand_count(),
        inst(typed_enum).operand_count(),
        u8::from(inst(typed_enum).operand(1) == Some(unsigned)),
        ty_op(sampled),
        ty_op(image),
        ty_op(sampled_image),
        inst(result).operand_count(),
        u8::from(
            inst(asm_inst).parent() == Some(asm)
                && inst(asm_inst)
                    .operands()
                    .eq([Some(opcode), Some(typed_enum), Some(result)])
        ),
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_layout_attributes_and_queries() {
    use std::{env, process::Command};

    use crate::{
        ir::{
            IrBuilder, LayoutOffset, LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder,
            TypeLayoutShape, VarLayoutBuilder,
        },
        profile::Stage,
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("layouts").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let mut scalar_builder = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    for (category, size) in [
        (Kind::Uniform, LayoutSize::from_raw(1)),
        (Kind::ShaderResource, LayoutSize::from_raw(2)),
        (Kind::Uniform, LayoutSize::from_raw(3)),
        (Kind::DescriptorTableSlot, LayoutSize::ZERO),
        (Kind::MetalPayload, LayoutSize::INVALID),
        (Kind::MetalPayload, LayoutSize::from_raw(4)),
    ] {
        scalar_builder.add_resource_usage(category, size).unwrap();
    }
    for (category, alignment) in [
        (Kind::Uniform, 4),
        (Kind::ShaderResource, 8),
        (Kind::DescriptorTableSlot, 16),
        (Kind::MetalPayload, 2),
        (Kind::PushConstantBuffer, 32),
    ] {
        scalar_builder.add_alignment(category, alignment).unwrap();
    }
    let scalar = scalar_builder.build(&mut builder).unwrap();

    let mut scalar_clone = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    scalar_clone
        .add_resource_usage_from(builder.module(), scalar)
        .unwrap();
    let scalar_clone = scalar_clone.build(&mut builder).unwrap();
    let mut array_builder = TypeLayoutBuilder::new(TypeLayoutShape::Array(scalar));
    array_builder
        .add_resource_usage(Kind::Uniform, LayoutSize::from_raw(20))
        .unwrap();
    array_builder.add_alignment(Kind::Uniform, 16).unwrap();
    let array = array_builder.build(&mut builder).unwrap();
    let mut unbounded_builder = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    unbounded_builder
        .add_resource_usage(Kind::Uniform, LayoutSize::INFINITE)
        .unwrap();
    unbounded_builder.add_alignment(Kind::Uniform, 32).unwrap();
    let unbounded = unbounded_builder.build(&mut builder).unwrap();
    let four = builder.get_default_int_value(4).unwrap();
    let explicit_null_alignment = builder
        .get_attr(IrOp::TypeAlignmentAttr, &[Some(four), None])
        .unwrap();

    let wide = 0x1_8000_0001u64 as usize;
    let wide_size = builder
        .get_type_size_attr(Kind::Uniform, LayoutSize::from_raw(wide))
        .unwrap();
    let wide_offset = builder.get_var_offset_attr(Kind::Uniform, wide, 0).unwrap();

    let mut var_builder = VarLayoutBuilder::new(scalar);
    var_builder
        .find_or_add_resource_info(Kind::Uniform)
        .unwrap()
        .offset = LayoutOffset::from_raw(0);
    let srv = var_builder
        .find_or_add_resource_info(Kind::ShaderResource)
        .unwrap();
    srv.offset = LayoutOffset::from_raw(3);
    srv.space = 2;
    var_builder
        .find_or_add_resource_info(Kind::MetalAttribute)
        .unwrap()
        .offset = LayoutOffset::INVALID;
    var_builder
        .set_system_value_semantic(&mut builder, b"SV_Position", 0)
        .unwrap();
    var_builder
        .set_user_semantic(&mut builder, b"TEXCOORD", 3)
        .unwrap();
    var_builder.set_stage(&mut builder, Stage::Vertex).unwrap();
    let var = var_builder.build(&mut builder).unwrap();
    let mut var_clone = VarLayoutBuilder::new(scalar);
    var_clone
        .clone_everything_but_offsets_from(builder.module(), var)
        .unwrap();
    let copy = var_clone.build(&mut builder).unwrap();

    let key = builder.create_struct_key().unwrap();
    let struct_builder = TypeLayoutBuilder::new(TypeLayoutShape::Struct(vec![(key, var)]));
    let structure = struct_builder.build(&mut builder).unwrap();
    let struct_var = VarLayoutBuilder::new(structure)
        .build(&mut builder)
        .unwrap();
    let group_builder = TypeLayoutBuilder::new(TypeLayoutShape::ParameterGroup {
        container: Some(copy),
        element: Some(var),
        offset_element: Some(structure),
    });
    let group = group_builder.build(&mut builder).unwrap();
    let group_var = VarLayoutBuilder::new(group).build(&mut builder).unwrap();
    let direct_scope = builder
        .get_entry_point_layout(Some(struct_var), Some(copy))
        .unwrap();
    let group_scope = builder
        .get_entry_point_layout(Some(group_var), Some(copy))
        .unwrap();
    let function = builder.create_func().unwrap();
    let decoration = builder
        .add_layout_decoration(function, Some(direct_scope))
        .unwrap();
    builder.add_high_level_decl_decoration(function, 0).unwrap();

    let module = builder.module();
    let mut output = String::from("sizes");
    for size in module.type_layout_size_attrs(scalar).unwrap() {
        write!(
            output,
            "\t{}:{}",
            module.layout_attr_kind(size).unwrap().raw(),
            module.type_size_attr_size(size).unwrap().raw()
        )
        .unwrap();
    }
    output.push_str("\nalignments");
    for alignment in module.type_layout_alignment_attrs(scalar).unwrap() {
        write!(
            output,
            "\t{}:{}:{}",
            module.layout_attr_kind(alignment).unwrap().raw(),
            module.type_alignment_attr_alignment(alignment).unwrap(),
            module.inst(alignment).unwrap().operand_count()
        )
        .unwrap();
    }
    output.push('\n');
    writeln!(
        output,
        "strides\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(scalar_clone == scalar),
        module.type_layout_stride_in_bytes(scalar).unwrap().raw(),
        module.type_layout_stride_in_bytes(array).unwrap().raw(),
        module
            .array_type_layout_element_stride_in_bytes(array)
            .unwrap()
            .raw(),
        u8::from(module.type_layout_unwrap_array(array).unwrap() == scalar),
        u8::from(
            module
                .type_layout_stride_in_bytes(unbounded)
                .unwrap()
                .is_infinite()
        ),
        module
            .type_layout_alignment(scalar, Kind::DescriptorTableSlot)
            .unwrap(),
        module
            .layout_attr_kind(explicit_null_alignment)
            .unwrap()
            .raw(),
    )
    .unwrap();
    writeln!(
        output,
        "wide\t{}\t{}",
        module.type_size_attr_size(wide_size).unwrap().raw(),
        module.var_offset_attr_values(wide_offset).unwrap().0
    )
    .unwrap();
    output.push_str("offsets");
    for offset in module.var_layout_offset_attrs(var).unwrap() {
        let (address, space) = module.var_offset_attr_values(offset).unwrap();
        write!(
            output,
            "\t{}:{address}:{space}:{}",
            module.layout_attr_kind(offset).unwrap().raw(),
            module.inst(offset).unwrap().operand_count()
        )
        .unwrap();
    }
    output.push('\n');
    let semantic = module
        .var_layout_find_system_value_semantic_attr(copy)
        .unwrap()
        .unwrap();
    let (semantic_name, semantic_index) = module.semantic_attr_value(semantic).unwrap();
    let var_layout = module.inst(var).unwrap();
    let op = |id| module.inst(id).unwrap().op().raw();
    writeln!(
        output,
        "var\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(
            module
                .var_layout_uses_resource_kind(var, Kind::Uniform)
                .unwrap()
        ),
        u8::from(
            module
                .var_layout_uses_resource_from_kinds(var, Kind::ShaderResource.flag().unwrap())
                .unwrap()
        ),
        u8::from(
            module
                .var_layout_uses_resource_kind(var, Kind::MetalAttribute)
                .unwrap()
        ),
        module.var_layout_offset_attrs(copy).unwrap().len(),
        module.var_layout_stage(copy).unwrap().raw(),
        semantic_name.len(),
        semantic_index,
        op(var_layout.operand(3).unwrap()),
        op(var_layout.operand(4).unwrap()),
        op(var_layout.operand(5).unwrap()),
    )
    .unwrap();
    let field = module
        .attribute_run(structure, IrOp::StructFieldLayoutAttr)
        .unwrap()[0];
    writeln!(
        output,
        "scope\t{}\t{}\t{}\t{}\t{}",
        u8::from(module.scope_struct_layout(direct_scope).unwrap() == structure),
        u8::from(module.scope_struct_layout(group_scope).unwrap() == structure),
        u8::from(module.inst(field).unwrap().operand(1) == Some(var)),
        u8::from(module.inst(decoration).unwrap().operand(0) == Some(direct_scope)),
        op(module.decorations(function).unwrap().next().unwrap()),
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_textual_ir_byte_for_byte() {
    use std::{env, process::Command};

    use crate::ir::{IrBuilder, IrDumpInputs, IrDumpMode, IrDumpOptions};

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("ir-dump").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let (mut module, sources) = fixture_module();
    let root = module.root();
    let int_literal = module.children(root).unwrap().next().unwrap();
    let blob = module
        .children(root)
        .unwrap()
        .find(|&id| module.inst(id).unwrap().op() == IrOp::BlobLit)
        .unwrap();
    let main_location = module
        .children(root)
        .unwrap()
        .find_map(|id| {
            let loc = module.inst(id).unwrap().source_loc;
            loc.is_valid().then_some(loc)
        })
        .unwrap();
    let int_type = module.inst(int_literal).unwrap().full_type();
    let included_file = sources.create_source_file_with_string(
        PathInfo::from_string(b"included.slang".to_vec()),
        b"example\nlast",
    );
    let included_view = sources.create_source_view(included_file, None, SourceLoc::default());
    let included_location = included_view.read().unwrap().range().loc_at(3).unwrap();
    let hint = {
        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(root));
        builder.get_string_value(b"9.foo_\xff5").unwrap()
    };
    let emit = |module: &mut IrModule, parent, op, ty, operands: &[Option<InstId>]| {
        let id = module.allocate_inst(op, operands.len() as u32).unwrap();
        module.insert(id, InsertLocation::AtEnd(parent)).unwrap();
        module.set_full_type(id, ty).unwrap();
        for (index, &operand) in operands.iter().enumerate() {
            module
                .init_use(
                    UseId {
                        user: id,
                        slot: UseSlot::Operand(index as u32),
                    },
                    operand,
                )
                .unwrap();
        }
        id
    };
    let rate = emit(&mut module, root, IrOp::ConstExprRate, None, &[]);
    let qualified = emit(
        &mut module,
        root,
        IrOp::RateQualifiedType,
        None,
        &[Some(rate), int_type],
    );
    let declaration = emit(&mut module, root, IrOp::Func, int_type, &[]);
    emit(
        &mut module,
        declaration,
        IrOp::NameHintDecoration,
        None,
        &[Some(hint)],
    );
    let generic = emit(&mut module, root, IrOp::Generic, None, &[]);
    let generic_block = emit(&mut module, generic, IrOp::Block, None, &[]);
    let nested = emit(&mut module, generic_block, IrOp::Func, int_type, &[]);
    emit(
        &mut module,
        nested,
        IrOp::NameHintDecoration,
        None,
        &[Some(hint)],
    );
    let first = emit(&mut module, nested, IrOp::Block, None, &[]);
    let second = emit(&mut module, nested, IrOp::Block, None, &[]);
    let parameter = emit(&mut module, first, IrOp::Param, int_type, &[]);
    emit(
        &mut module,
        parameter,
        IrOp::NameHintDecoration,
        None,
        &[Some(hint)],
    );
    emit(&mut module, first, IrOp::Param, int_type, &[]);
    let call = emit(
        &mut module,
        first,
        IrOp::Call,
        int_type,
        &[Some(declaration), Some(parameter), None],
    );
    module.set_source_loc(call, included_location).unwrap();
    emit(
        &mut module,
        first,
        IrOp::Add,
        Some(qualified),
        &[Some(parameter), Some(int_literal)],
    );
    let branch = emit(
        &mut module,
        first,
        IrOp::UnconditionalBranch,
        None,
        &[Some(second)],
    );
    module.set_source_loc(branch, included_location).unwrap();

    let asm = emit(&mut module, second, IrOp::SPIRVAsm, int_type, &[]);
    let opcode = emit(
        &mut module,
        asm,
        IrOp::SPIRVAsmOperandLiteral,
        int_type,
        &[Some(int_literal)],
    );
    let result = emit(&mut module, asm, IrOp::SPIRVAsmOperandResult, None, &[]);
    emit(
        &mut module,
        asm,
        IrOp::SPIRVAsmInst,
        None,
        &[Some(opcode), Some(result)],
    );
    emit(
        &mut module,
        second,
        IrOp::EmbeddedDownstreamIR,
        None,
        &[Some(int_literal), Some(blob)],
    );
    let return_inst = emit(&mut module, second, IrOp::Return, None, &[Some(call)]);
    module.set_source_loc(return_inst, main_location).unwrap();
    emit(
        &mut module,
        generic_block,
        IrOp::Return,
        None,
        &[Some(nested)],
    );

    let inputs = IrDumpInputs {
        source_manager: Some(&sources),
        disassemble_spirv: None,
    };
    let mut options = IrDumpOptions {
        mode: IrDumpMode::Simplified,
        flags: IrDumpOptions::SOURCE_LOCATIONS,
    };
    let mut output = b"simplified\n".to_vec();
    module
        .print_slang_ir_assembly(&mut output, options, inputs)
        .unwrap();
    output.extend_from_slice(b"detailed\n");
    options.mode = IrDumpMode::Detailed;
    module
        .print_slang_ir_assembly(&mut output, options, inputs)
        .unwrap();
    module
        .dump_ir_inst(nested, options, inputs, &mut output)
        .unwrap();
    module
        .dump_ir(
            options,
            Some(b"labeled"),
            IrDumpInputs::default(),
            &mut output,
        )
        .unwrap();
    output.extend_from_slice(b"literal=");
    output.extend_from_slice(&module.dump_inst_to_string(int_literal).unwrap());
    output.push(b'\n');
    module
        .dump_inst_to_writer(int_literal, &mut output)
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output),
        String::from_utf8_lossy(&native.stdout),
    );
    assert_eq!(output, native.stdout);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_side_effects_and_movability() {
    use std::{env, process::Command};

    use crate::{
        ir::{IrBuilder, SideEffectAnalysisOptions},
        ir_util::CalleeSideEffectCache,
        type_system_shared::{AddressSpace, AnnotationKind},
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe).arg("side-effects").output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
    let zero = builder.get_default_int_value(0).unwrap();
    let one = builder.get_default_int_value(1).unwrap();
    let float_zero = builder.get_float_value(float, 0.0).unwrap();
    let out_type = builder
        .get_type(IrOp::OutParamType, &[Some(integer)])
        .unwrap();
    let inout_type = builder
        .get_type(IrOp::RefParamType, &[Some(integer)])
        .unwrap();

    let make_callee = |builder: &mut IrBuilder<'_>, param: Option<InstId>, decoration| {
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let callee = builder.create_func().unwrap();
        let signature = builder.get_func_type(void, param.as_slice(), None).unwrap();
        builder
            .module_mut()
            .set_full_type(callee, Some(signature))
            .unwrap();
        if decoration != IrOp::Nop {
            builder.add_decoration(callee, decoration, &[]).unwrap();
        }
        callee
    };
    let out = make_callee(&mut builder, Some(out_type), IrOp::ReadNoneDecoration);
    let inout = make_callee(&mut builder, Some(inout_type), IrOp::ReadNoneDecoration);
    let pure = make_callee(&mut builder, None, IrOp::ReadNoneDecoration);
    let associated = make_callee(&mut builder, None, IrOp::ReadNoneDecoration);
    let unknown = make_callee(&mut builder, None, IrOp::Nop);
    let effect_free = make_callee(&mut builder, None, IrOp::NoSideEffectDecoration);
    builder
        .add_annotation(associated, AnnotationKind::ForwardDerivative, unknown)
        .unwrap();
    let make_ignored_param = |builder: &mut IrBuilder<'_>, param_type| {
        let callee = make_callee(builder, Some(param_type), IrOp::ReadNoneDecoration);
        builder.set_insert_location(InsertLocation::AtEnd(callee));
        builder.emit_block().unwrap();
        let param = builder.emit_param(Some(param_type)).unwrap();
        builder
            .add_decoration(param, IrOp::IgnoreSideEffectsDecoration, &[])
            .unwrap();
        builder.emit_return().unwrap();
        callee
    };
    let ignore_ref = make_ignored_param(&mut builder, inout_type);
    let ignore_out = make_ignored_param(&mut builder, out_type);

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let caller = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = builder.emit_block().unwrap();
    let output_var = builder.emit_var(integer, None).unwrap();
    builder.emit_store(output_var, one).unwrap();
    let write_out = builder
        .emit_call(Some(void), out, &[Some(output_var)])
        .unwrap();
    let inout_var = builder.emit_var(integer, None).unwrap();
    let write_inout = builder
        .emit_call(Some(void), inout, &[Some(inout_var)])
        .unwrap();
    let observed_var = builder.emit_var(integer, None).unwrap();
    let write_observed = builder
        .emit_call(Some(void), out, &[Some(observed_var)])
        .unwrap();
    let ordinary_load = builder.emit_load(observed_var).unwrap();
    let call_pure = builder.emit_call(Some(void), pure, &[]).unwrap();
    let call_associated = builder.emit_call(Some(void), associated, &[]).unwrap();
    let call_effect_free = builder.emit_call(Some(void), effect_free, &[]).unwrap();
    let call_ignored = builder.emit_call(Some(void), unknown, &[]).unwrap();
    builder
        .add_decoration(call_ignored, IrOp::IgnoreSideEffectsDecoration, &[])
        .unwrap();

    let divide_zero = builder.emit_div(integer, one, zero).unwrap();
    let divide_nonzero = builder.emit_div(integer, one, one).unwrap();
    let divide_runtime = builder.emit_div(integer, one, ordinary_load).unwrap();
    let divide_float = builder.emit_div(float, float_zero, float_zero).unwrap();
    let buffer_type = builder
        .get_type(IrOp::ConstantBufferType, &[Some(integer)])
        .unwrap();
    let buffer = builder.create_global_param(Some(buffer_type)).unwrap();
    let buffer_load = builder.emit_load_as(Some(integer), buffer).unwrap();
    let layout = builder
        .get_type(IrOp::DefaultBufferLayoutType, &[])
        .unwrap();
    let pointer_type = builder
        .get_pointer_type(
            IrOp::PtrType,
            integer,
            crate::type_system_shared::AccessQualifier::ReadWrite,
            AddressSpace::UniformConstant,
            Some(layout),
        )
        .unwrap();
    let memory = builder.create_global_param(Some(pointer_type)).unwrap();
    let direct_load = builder.emit_load_as(Some(integer), memory).unwrap();
    let shared_variable = builder.create_global_var(integer, None).unwrap();
    let call_ignore_ref = builder
        .emit_call(Some(void), ignore_ref, &[Some(shared_variable)])
        .unwrap();
    let call_ignore_out = builder
        .emit_call(Some(void), ignore_out, &[Some(shared_variable)])
        .unwrap();
    let four = builder.get_default_int_value(4).unwrap();
    let array = builder
        .get_type(IrOp::ArrayType, &[Some(integer), Some(four)])
        .unwrap();
    let array_pointer = builder
        .get_pointer_type(
            IrOp::PtrType,
            array,
            crate::type_system_shared::AccessQualifier::ReadWrite,
            AddressSpace::UniformConstant,
            Some(layout),
        )
        .unwrap();
    let array_memory = builder.create_global_param(Some(array_pointer)).unwrap();
    let element = builder
        .emit_inst(
            IrOp::GetElementPtr,
            Some(pointer_type),
            &[Some(array_memory), Some(zero)],
        )
        .unwrap();
    let element_load = builder.emit_load_as(Some(integer), element).unwrap();
    let null_call = builder.emit_inst(IrOp::Call, Some(void), &[None]).unwrap();
    builder.emit_return().unwrap();

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let loop_caller = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(loop_caller));
    let loop_entry = builder.emit_block().unwrap();
    let body = builder.emit_block().unwrap();
    let exit = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(loop_entry));
    let carried_var = builder.emit_var(integer, None).unwrap();
    builder.emit_loop(body, exit, body, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(body));
    let carried_call = builder
        .emit_call(Some(void), inout, &[Some(carried_var)])
        .unwrap();
    builder.emit_branch(body, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(exit));
    builder.emit_return().unwrap();

    let mut output = String::new();
    for (label, values) in [
        (
            "calls",
            [
                write_out,
                write_inout,
                write_observed,
                call_pure,
                call_associated,
                call_effect_free,
                call_ignored,
                carried_call,
                call_ignore_ref,
                call_ignore_out,
            ]
            .as_slice(),
        ),
        (
            "operations",
            [
                divide_zero,
                divide_nonzero,
                divide_runtime,
                divide_float,
                ordinary_load,
                buffer_load,
                direct_load,
                element_load,
                entry,
            ]
            .as_slice(),
        ),
    ] {
        output.push_str(label);
        let mut cache = CalleeSideEffectCache::new();
        for &value in values {
            let module = builder.module_mut();
            let direct = module
                .might_have_side_effects(value, SideEffectAnalysisOptions::None, Some(&mut cache))
                .unwrap();
            let precise = module
                .might_have_side_effects(
                    value,
                    SideEffectAnalysisOptions::UseDominanceTree,
                    Some(&mut cache),
                )
                .unwrap();
            let movable = module.is_movable_inst(value).unwrap();
            write!(
                output,
                "\t{}:{}:{}",
                u8::from(direct),
                u8::from(precise),
                u8::from(movable)
            )
            .unwrap();
        }
        output.push('\n');
    }
    let mut null_cache = CalleeSideEffectCache::new();
    let null_effect = builder
        .module_mut()
        .might_have_side_effects(
            null_call,
            SideEffectAnalysisOptions::None,
            Some(&mut null_cache),
        )
        .unwrap();
    assert_eq!(null_cache.get(&None), Some(&true));
    writeln!(
        output,
        "null\t{}\t{}",
        u8::from(null_effect),
        null_cache.len()
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_target_specific_intrinsic_selection() {
    use std::{env, process::Command};

    use crate::{
        capability::{CapabilityName, CapabilitySet},
        ir::IrBuilder,
    };

    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe)
        .arg("target-intrinsics")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let hlsl_name = CapabilityName::lookup(b"hlsl");
    let empty = CapabilitySet::default();
    let hlsl = CapabilitySet::from_capability(hlsl_name);
    let glsl = CapabilitySet::from_capability(CapabilityName::lookup(b"glsl"));
    let metal = CapabilitySet::from_capability(CapabilityName::lookup(b"metal"));
    let mut hlsl_fragment = hlsl.clone();
    hlsl_fragment.join(&CapabilitySet::from_capability(CapabilityName::lookup(
        b"fragment",
    )));
    let mut mixed = hlsl.clone();
    mixed.union_with(&glsl);

    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let mixed_value = builder.get_capability_value(&mixed).unwrap();
    let decoded = builder.module().capability_value(mixed_value).unwrap();
    let uint64 = builder.get_type(IrOp::UInt64Type, &[]).unwrap();
    let wide_atom = builder
        .get_int_value(uint64, 0x1_0000_0000 + i64::from(hlsl_name.raw()))
        .unwrap();
    let set_type = builder.get_type(IrOp::CapabilitySetType, &[]).unwrap();
    let wide_conjunction = builder
        .create_inst(
            IrOp::CapabilityConjunction,
            Some(set_type),
            &[Some(wide_atom)],
            &[],
        )
        .unwrap();
    let narrowed = builder.module().capability_value(wide_conjunction).unwrap();
    let mut output = String::new();
    writeln!(
        output,
        "caps\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(builder.module().inst(mixed_value).unwrap().op() == IrOp::CapabilityDisjunction),
        u8::from(decoded.is_incompatible_with(&hlsl)),
        u8::from(decoded.is_incompatible_with(&glsl)),
        u8::from(decoded.is_incompatible_with(&metal)),
        u8::from(narrowed.is_incompatible_with(&hlsl)),
        u8::from(narrowed.is_incompatible_with(&glsl)),
    )
    .unwrap();

    let ranked = builder.create_func().unwrap();
    builder
        .add_target_intrinsic_decoration(ranked, &hlsl, b"hlsl", None)
        .unwrap();
    builder
        .add_target_intrinsic_decoration(ranked, &hlsl_fragment, b"fragment-old", None)
        .unwrap();
    builder
        .add_target_intrinsic_decoration(ranked, &hlsl_fragment, b"fragment-new", None)
        .unwrap();
    builder
        .add_target_intrinsic_decoration(ranked, &glsl, b"glsl", None)
        .unwrap();
    let prelude = builder.get_string_value(b"include-hlsl").unwrap();
    let prelude_caps = builder.get_capability_value(&hlsl).unwrap();
    builder
        .add_decoration(
            ranked,
            IrOp::RequirePreludeDecoration,
            &[Some(prelude_caps), Some(prelude)],
        )
        .unwrap();
    let graph = builder.module();
    let any = graph
        .find_any_target_intrinsic_decoration(ranked)
        .unwrap()
        .unwrap();
    let best_prelude = graph
        .find_best_target_decoration_for_capability(ranked, hlsl_name, |op| {
            op.main_op() == IrOp::RequirePreludeDecoration
        })
        .unwrap()
        .unwrap();
    writeln!(
        output,
        "decoration\t{}\t{}",
        u8::from(graph.target_intrinsic_definition(any).unwrap() == b"glsl"),
        u8::from(graph.require_prelude_text(best_prelude).unwrap() == b"include-hlsl"),
    )
    .unwrap();

    let filter = builder.create_func().unwrap();
    builder
        .add_target_intrinsic_decoration(filter, &empty, b"default", None)
        .unwrap();
    let boolean = builder.get_type(IrOp::BoolType, &[]).unwrap();
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let wrapped_boolean = builder.get_attributed_type(boolean, &[]).unwrap();
    let wrapped_integer = builder.get_attributed_type(integer, &[]).unwrap();
    let packed = builder.get_type(IrOp::BFloat16Type, &[]).unwrap();
    builder
        .add_target_intrinsic_decoration(
            filter,
            &hlsl,
            b"wrapped-bool",
            Some((b"boolean", wrapped_boolean)),
        )
        .unwrap();
    builder
        .add_target_intrinsic_decoration(
            filter,
            &hlsl,
            b"integral",
            Some((b"integral", wrapped_integer)),
        )
        .unwrap();
    builder
        .add_target_intrinsic_decoration(filter, &hlsl, b"packed", Some((b"floating", packed)))
        .unwrap();

    let boolean_filter = builder.create_func().unwrap();
    builder
        .add_target_intrinsic_decoration(
            boolean_filter,
            &hlsl,
            b"plain-bool",
            Some((b"boolean", boolean)),
        )
        .unwrap();
    let float_filter = builder.create_func().unwrap();
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let wrapped_float = builder.get_attributed_type(float, &[]).unwrap();
    builder
        .add_target_intrinsic_decoration(
            float_filter,
            &hlsl,
            b"floating",
            Some((b"floating", wrapped_float)),
        )
        .unwrap();

    let body = builder.create_func().unwrap();
    builder
        .add_target_intrinsic_decoration(body, &empty, b"generic-definition", None)
        .unwrap();
    builder.add_target_decoration(body, &hlsl).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(body));
    builder.emit_block().unwrap();
    builder.emit_return().unwrap();
    builder.emit_block().unwrap();
    builder.emit_generic_asm(b"first body").unwrap();
    builder.emit_block().unwrap();
    builder.emit_generic_asm(b"second body").unwrap();

    let specialize = |builder: &mut IrBuilder<'_>, returned| {
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let generic = builder.emit_generic().unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(generic));
        builder.emit_block().unwrap();
        builder.emit_return_value(Some(returned)).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let void = builder.get_type(IrOp::VoidType, &[]).unwrap();
        builder.emit_specialize(Some(void), generic, &[]).unwrap()
    };
    let specialized_definition = specialize(&mut builder, ranked);
    let specialized_marker = specialize(&mut builder, body);

    let graph = builder.module();
    for (label, callee, caps) in [
        ("rank-hlsl", ranked, &hlsl),
        ("rank-fragment", ranked, &hlsl_fragment),
        ("rank-glsl", ranked, &glsl),
        ("rank-metal", ranked, &metal),
        ("predicates", filter, &hlsl),
        ("default", filter, &glsl),
        ("boolean", boolean_filter, &hlsl),
        ("floating", float_filter, &hlsl),
        ("marker", body, &hlsl),
        ("unmarked", body, &glsl),
        (
            "specialized-definition",
            specialized_definition,
            &hlsl_fragment,
        ),
        ("specialized-marker", specialized_marker, &hlsl),
    ] {
        output.push_str(label);
        if let Some(definition) = graph
            .find_target_intrinsic_definition(callee, caps)
            .unwrap()
        {
            write!(
                output,
                "\t{}\t{}",
                graph.inst(definition.inst).unwrap().op().raw(),
                std::str::from_utf8(definition.definition).unwrap()
            )
            .unwrap();
        }
        output.push('\n');
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_generic_migration() {
    use crate::{
        ir::IrBuilder,
        ir_clone::look_up,
        ir_util::{
            GenericChildrenMigrationContext, copy_name_hint_and_debug_decorations,
            move_inst_children,
        },
    };
    use std::{env, process::Command};
    let probe = env::var_os("RSLANG_IR_MODULE_PROBE").unwrap();
    let native = Command::new(probe)
        .arg("generic-migration")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut row = |label: &str, fields: &[bool]| {
        output.push_str(label);
        for &field in fields {
            write!(&mut output, "\t{}", u8::from(field)).unwrap();
        }
        output.push('\n');
        assert!(fields.iter().all(|&value| value), "{output}");
    };
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let src = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(src));
    let first = builder.emit_block().unwrap();
    let a = builder.emit_param(Some(integer)).unwrap();
    let sum = builder.emit_add(integer, a, one).unwrap();
    let diff = builder.emit_sub(integer, sum, one).unwrap();
    builder.emit_return_value(Some(diff)).unwrap();

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let dst = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(dst));
    let second = builder.emit_block().unwrap();
    let b = builder.emit_param(Some(integer)).unwrap();
    let earlier = builder.emit_add(integer, b, one).unwrap();
    let duplicate = builder.emit_add(integer, b, one).unwrap();
    let stop = builder.emit_sub(integer, earlier, one).unwrap();
    builder.emit_return_value(Some(stop)).unwrap();
    builder.set_insert_location(InsertLocation::Before(stop));

    let mut migration = GenericChildrenMigrationContext::default();
    migration
        .init(builder.module(), Some(src), Some(dst), Some(stop))
        .unwrap();
    row(
        "seed",
        &[
            look_up(Some(&migration.clone_env), src) == Some(dst),
            look_up(Some(&migration.clone_env), first) == Some(second),
            migration.clone_inst(&mut builder, a).unwrap() == Some(b),
            migration.clone_inst(&mut builder, one).unwrap() == Some(one),
        ],
    );
    let copied_sum = migration.clone_inst(&mut builder, sum).unwrap().unwrap();
    let copied_diff = migration.clone_inst(&mut builder, diff).unwrap().unwrap();
    row(
        "migrate",
        &[
            copied_sum == earlier,
            look_up(Some(&migration.clone_env), sum) == Some(earlier),
            copied_diff != stop
                && builder.module().require(copied_diff).unwrap().next() == Some(stop),
            builder.module().require(copied_diff).unwrap().operand(0) == Some(earlier),
            migration.clone_inst(&mut builder, diff).unwrap() == Some(copied_diff),
        ],
    );
    let indirect = builder.emit_sub(integer, duplicate, one).unwrap();
    let initial = migration.deduplicate(&mut builder, Some(indirect)).unwrap();
    let repeated = migration.deduplicate(&mut builder, Some(indirect)).unwrap();
    row(
        "recursive",
        &[
            initial == Some(indirect),
            builder.module().require(indirect).unwrap().operand(0) == Some(earlier),
            repeated == Some(copied_diff),
            migration.deduplicate(&mut builder, None).unwrap().is_none(),
        ],
    );

    builder.set_insert_location(InsertLocation::AtEnd(root));
    let source = builder
        .emit_debug_source(b"migration.slang", b"// fixture", false)
        .unwrap();
    let original = builder.create_func().unwrap();
    let target = builder.create_func().unwrap();
    let name = builder.get_string_value(b"original").unwrap();
    let later = builder.get_string_value(b"later").unwrap();
    let symbol = builder.get_string_value(b"_SLoriginal").unwrap();
    builder
        .add_decoration(original, IrOp::NameHintDecoration, &[Some(name)])
        .unwrap();
    builder
        .add_decoration(original, IrOp::NameHintDecoration, &[Some(later)])
        .unwrap();
    builder
        .add_decoration(original, IrOp::ImportDecoration, &[Some(symbol)])
        .unwrap();
    let uint = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let line = builder.get_int_value(uint, 7).unwrap();
    let column = builder.get_int_value(uint, 3).unwrap();
    let original_debug = builder
        .add_decoration(
            original,
            IrOp::DebugLocationDecoration,
            &[Some(source), Some(line), Some(column)],
        )
        .unwrap();
    let head = builder
        .add_decoration(original, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    copy_name_hint_and_debug_decorations(builder.module_mut(), target, original).unwrap();
    let graph = builder.module();
    let decorations: Vec<_> = graph.decorations(target).unwrap().collect();
    let debug = graph.require(decorations[0]).unwrap();
    let linkage = graph.require(decorations[1]).unwrap();
    let hint = graph.require(decorations[2]).unwrap();
    row(
        "decorations",
        &[
            debug.op() == IrOp::DebugLocationDecoration && debug.operand(0) == Some(source),
            linkage.op() == IrOp::ImportDecoration,
            hint.op() == IrOp::NameHintDecoration && hint.operand(0) == Some(name),
            decorations.len() == 3 && decorations[0] != original_debug,
        ],
    );
    builder.set_insert_location(InsertLocation::AtEnd(original));
    let body = builder.emit_block().unwrap();
    builder.emit_return().unwrap();
    move_inst_children(&mut module, target, original).unwrap();
    row(
        "move",
        &[
            module
                .require(original)
                .unwrap()
                .first_decoration_or_child()
                .is_none(),
            module.decorations(target).unwrap().next() == Some(head),
            module.children(target).unwrap().next() == Some(body)
                && module.require(body).unwrap().parent() == Some(target),
        ],
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_dead_code_and_hoisting() {
    use crate::{
        ir::IrBuilder,
        ir_dce::{IrDeadCodeEliminationOptions, eliminate_dead_code, trim_optimizable_types},
        ir_util::{get_unit_poison_val, hoist_value_from_generic},
        type_system_shared::AnnotationKind,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("dead-code")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut row = |label: &str, fields: &[bool]| {
        output.push_str(label);
        for &field in fields {
            write!(&mut output, "\t{}", u8::from(field)).unwrap();
        }
        output.push('\n');
        assert!(fields.iter().all(|&value| value), "{output}");
    };
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let f = builder.create_func().unwrap();
    builder
        .add_decoration(f, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    let dead = builder.create_func().unwrap();
    let weak = builder
        .emit_inst(IrOp::WeakUse, None, &[Some(dead)])
        .unwrap();
    builder
        .add_decoration(weak, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    builder
        .add_annotation(dead, AnnotationKind::ForwardDerivative, f)
        .unwrap();
    let exported = builder.create_func().unwrap();
    let export_name = builder.get_string_value(b"_SLexported").unwrap();
    builder
        .add_decoration(exported, IrOp::ExportDecoration, &[Some(export_name)])
        .unwrap();
    let imported = builder.create_func().unwrap();
    let import_name = builder.get_string_value(b"_SLimported").unwrap();
    builder
        .add_decoration(imported, IrOp::ImportDecoration, &[Some(import_name)])
        .unwrap();
    let global = builder.create_global_param(Some(integer)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(f));
    let entry = builder.emit_block().unwrap();
    let merge = builder.emit_block().unwrap();
    let other = builder.emit_block().unwrap();
    let unreachable_exit = builder.emit_block().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(other));
    let carried = builder.emit_add(integer, one, one).unwrap();
    let unused_address = builder.emit_var(integer, None).unwrap();
    builder.emit_branch(unreachable_exit, &[]).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(unreachable_exit));
    builder.emit_return_value(Some(carried)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(entry));
    let a = builder.emit_param(Some(integer)).unwrap();
    let unused = builder.emit_add(integer, a, one).unwrap();
    let checkpoint = builder
        .emit_report_checkpoint_store(integer, f, unused_address)
        .unwrap();
    let branch = builder
        .emit_branch(merge, &[Some(unused), Some(a)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(merge));
    let ignored = builder.emit_param(Some(integer)).unwrap();
    let kept = builder.emit_param(Some(integer)).unwrap();
    builder.emit_return_value(Some(kept)).unwrap();
    module.set_scratch_data(unused, 2).unwrap();
    module.set_scratch_data(other, 1).unwrap();
    let options = || IrDeadCodeEliminationOptions {
        keep_exports_alive: true,
        keep_global_params_alive: false,
        ..Default::default()
    };
    let changed = eliminate_dead_code(&mut module, options()).unwrap();
    row(
        "phi",
        &[
            changed,
            module.inst(unused).is_none() && module.inst(ignored).is_none(),
            module.branch_arguments(branch).unwrap().eq([Some(a)]),
            module.block_params(entry).unwrap().next() == Some(a)
                && module.block_params(merge).unwrap().next() == Some(kept),
            module.inst(other).is_none()
                && module.inst(unreachable_exit).is_none()
                && module.inst(carried).is_none()
                && module.require(f).unwrap().scratch_data == 2,
        ],
    );
    let detached = module.require(unused_address).unwrap();
    row(
        "detached",
        &[
            module.require(checkpoint).unwrap().operand(2) == Some(unused_address),
            detached.parent().is_none() && detached.full_type().is_none(),
        ],
    );
    let annotation = module
        .children(root)
        .unwrap()
        .any(|id| module.require(id).unwrap().op() == IrOp::Annotation);
    let poison = get_unit_poison_val(&mut IrBuilder::new(&mut module)).unwrap();
    row(
        "roots",
        &[
            module.require(exported).unwrap().parent() == Some(root)
                && module.inst(imported).is_none(),
            module.inst(global).is_none(),
            module.inst(dead).is_none() && !annotation,
            module.require(weak).unwrap().operand(0) == Some(poison),
            !eliminate_dead_code(&mut module, options()).unwrap(),
        ],
    );
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let ty = builder.create_struct_type().unwrap();
    builder
        .add_decoration(ty, IrOp::OptimizableTypeDecoration, &[])
        .unwrap();
    let keys: [InstId; 4] = std::array::from_fn(|_| builder.create_struct_key().unwrap());
    let [field0, field1, field2, field3] =
        keys.map(|key| builder.create_struct_field(Some(ty), key, integer).unwrap());
    let body = builder.create_func().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(body));
    builder.emit_block().unwrap();
    let left = builder.emit_param(Some(integer)).unwrap();
    let right = builder.emit_param(Some(integer)).unwrap();
    let variable = builder.emit_var(ty, None).unwrap();
    let write_ptr = builder.emit_field_address(variable, keys[0]).unwrap();
    let store = builder.emit_store(write_ptr, left).unwrap();
    let read_ptr = builder.emit_field_address(variable, keys[3]).unwrap();
    let load = builder.emit_load(read_ptr).unwrap();
    let initial = builder
        .emit_make_struct(Some(ty), &[Some(left), Some(right), Some(left), Some(load)])
        .unwrap();
    let extract = builder.emit_field_extract(initial, keys[1]).unwrap();
    builder.emit_return_value(Some(extract)).unwrap();
    let trimmed = trim_optimizable_types(&mut module).unwrap();
    let reduced = module
        .require(extract)
        .unwrap()
        .required_operand(0)
        .unwrap();
    row(
        "trim",
        &[
            trimmed && !trim_optimizable_types(&mut module).unwrap(),
            module.inst(field0).is_none()
                && module.inst(field2).is_none()
                && module.inst(store).is_none(),
            module.children(ty).unwrap().eq([field1, field3]),
            reduced != initial && module.require(reduced).unwrap().operand_count() == 2,
            module
                .require(reduced)
                .unwrap()
                .operands()
                .eq([Some(right), Some(load)]),
        ],
    );

    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let generic = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    let block = builder.emit_block().unwrap();
    let param = builder.emit_param(Some(integer)).unwrap();
    let literal = builder.get_int_value(integer, 42).unwrap();
    let before = builder.emit_mul(integer, param, literal).unwrap();
    let value = builder.emit_add(integer, param, literal).unwrap();
    let after = builder.emit_sub(integer, value, literal).unwrap();
    builder.emit_return_value(Some(after)).unwrap();
    let (hoisted, specialized) = hoist_value_from_generic(&mut builder, value, true).unwrap();
    let specialized = specialized.unwrap();
    let kind = builder.get_type(IrOp::TypeKind, &[]).unwrap();
    let ret = module.generic_return_value(hoisted).unwrap().unwrap();
    let new_block = module.children(hoisted).unwrap().next().unwrap();
    let new_param = module.block_params(new_block).unwrap().next().unwrap();
    row(
        "hoist",
        &[
            module.require(hoisted).unwrap().next() == Some(generic)
                && module.require(hoisted).unwrap().full_type() == Some(kind),
            module.require(ret).unwrap().op() == IrOp::Add
                && module.require(ret).unwrap().operand(0) == Some(new_param)
                && new_param != param,
            module.require(new_param).unwrap().next() == Some(ret)
                && module.require(before).unwrap().parent() == Some(block),
            module
                .require(specialized)
                .unwrap()
                .operands()
                .eq([Some(hoisted), Some(param)]),
            module.require(after).unwrap().operand(0) == Some(specialized)
                && module.inst(value).is_none(),
        ],
    );
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let function_generic = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(function_generic));
    let generic_entry = builder.emit_block().unwrap();
    let type_param = builder.emit_param(Some(kind)).unwrap();
    let signature = builder
        .get_func_type(type_param, &[type_param], None)
        .unwrap();
    let nested = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(nested, Some(signature))
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(nested));
    builder.emit_block().unwrap();
    let argument = builder.emit_param(Some(type_param)).unwrap();
    builder.emit_return_value(Some(argument)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic_entry));
    builder.emit_return_value(Some(nested)).unwrap();
    let (lifted, untouched) = hoist_value_from_generic(&mut builder, nested, false).unwrap();
    let graph = builder.module();
    let signature_generic = graph.require(lifted).unwrap().full_type().unwrap();
    let lifted_function = graph.generic_return_value(lifted).unwrap().unwrap();
    let signature_result = graph
        .generic_return_value(signature_generic)
        .unwrap()
        .unwrap();
    let lifted_type = graph.require(lifted_function).unwrap().full_type();
    row(
        "signature",
        &[
            untouched.is_none()
                && graph.generic_return_value(function_generic).unwrap() == Some(nested),
            graph.require(signature_result).unwrap().op() == IrOp::FuncType
                && lifted_type != Some(signature_result),
            graph.find_outer_generic(lifted_type).unwrap() == Some(lifted)
                && graph.find_outer_generic(Some(signature_result)).unwrap()
                    == Some(signature_generic),
        ],
    );
    let copied_entry = graph.children(lifted_function).unwrap().next().unwrap();
    let copied_arg = graph.block_params(copied_entry).unwrap().next().unwrap();
    let lifted_entry = graph.children(lifted).unwrap().next().unwrap();
    let lifted_param = graph.block_params(lifted_entry).unwrap().next().unwrap();
    let copied_return = graph.block_terminator(copied_entry).unwrap().unwrap();
    row(
        "identity",
        &[
            copied_arg != argument
                && graph.require(copied_arg).unwrap().full_type() == Some(lifted_param),
            graph.require(copied_return).unwrap().operand(0) == Some(copied_arg),
        ],
    );
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let untyped_generic = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(untyped_generic));
    builder.emit_block().unwrap();
    let untyped = builder.create_func().unwrap();
    builder.emit_return_value(Some(untyped)).unwrap();
    let (new_generic, _) = hoist_value_from_generic(&mut builder, untyped, false).unwrap();
    row(
        "untyped",
        &[new_generic != untyped
            && builder
                .module()
                .require(new_generic)
                .unwrap()
                .full_type()
                .is_none()],
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_thread_groups_and_specialization() {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{
            IrBuilder, LayoutOffset, LayoutResourceKind, TypeLayoutBuilder, TypeLayoutShape,
            VarLayoutBuilder,
        },
        ir_util::{
            get_element_type, get_field_type, get_ir_vector_base_type, get_ir_vector_element_size,
            get_specialization_constant_id, get_unsigned_type_from_signed_type,
            infer_derivative_group_mode, maybe_add_rate_type,
            verify_compute_derivative_group_modifiers,
        },
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("thread-groups")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );

    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"groups.slang".to_vec()),
        b"a\nb\nc\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let location = |index: u32| view.read().unwrap().range().loc_at(index * 2).unwrap();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let [one, two] = [1, 2].map(|v| builder.get_int_value(integer, v).unwrap());
    let spec = builder.ensure_spec_const_rate(integer).unwrap();
    let param = builder.create_global_param(Some(spec)).unwrap();
    let missing = builder.create_global_param(Some(spec)).unwrap();
    builder
        .add_decoration(param, IrOp::DefaultValueDecoration, &[Some(one)])
        .unwrap();
    let even = builder.create_global_param(Some(spec)).unwrap();
    builder
        .add_decoration(even, IrOp::DefaultValueDecoration, &[Some(two)])
        .unwrap();
    let plain = builder.create_func().unwrap();
    let literal = builder.create_func().unwrap();
    builder
        .add_num_threads_decoration(literal, two, one, one)
        .unwrap();
    let specialized = builder.create_func().unwrap();
    let threads = builder
        .add_num_threads_decoration(specialized, even, param, missing)
        .unwrap();
    let valid = builder
        .add_num_threads_decoration(plain, even, even, missing)
        .unwrap();
    let mut output = String::from("modes");
    for entry in [builder.create_func().unwrap(), literal, specialized] {
        write!(
            output,
            "\t{}",
            infer_derivative_group_mode(builder.module(), entry).unwrap() as i32
        )
        .unwrap();
    }
    builder
        .add_decoration(literal, IrOp::DerivativeGroupQuadDecoration, &[])
        .unwrap();
    builder
        .add_decoration(specialized, IrOp::DerivativeGroupLinearDecoration, &[])
        .unwrap();
    for entry in [literal, specialized] {
        write!(
            output,
            "\t{}",
            infer_derivative_group_mode(builder.module(), entry).unwrap() as i32
        )
        .unwrap();
    }
    assert_eq!(output, "modes\t0\t1\t0\t0\t1");
    let rate = builder.get_type(IrOp::ConstExprRate, &[]).unwrap();
    let const_type = builder.get_rate_qualified_type(rate, integer).unwrap();
    let runtime = builder.create_global_param(Some(integer)).unwrap();
    let sum = builder.emit_add(integer, param, two).unwrap();
    let boolean = builder.get_type(IrOp::BoolType, &[]).unwrap();
    output.push_str("\nrates");
    for result in [
        maybe_add_rate_type(&mut builder, Some(spec), const_type).unwrap() == const_type,
        maybe_add_rate_type(&mut builder, Some(spec), integer).unwrap() == spec,
        builder.ensure_spec_const_rate(const_type).unwrap() == spec,
        builder
            .module()
            .should_have_spec_const_rate(IrOp::Add, integer, &[Some(param), Some(runtime)])
            .unwrap(),
        builder
            .module()
            .should_have_spec_const_rate(IrOp::Add, integer, &[Some(param), Some(two)])
            .unwrap(),
        builder
            .module()
            .can_operation_be_spec_const(
                IrOp::Eql,
                Some(boolean),
                builder.module().require(sum).unwrap().operands(),
            )
            .unwrap(),
        builder
            .module()
            .is_spec_const_rate_type(builder.module().require(sum).unwrap().full_type())
            .unwrap(),
    ] {
        write!(output, "\t{}", u8::from(result)).unwrap();
    }
    assert!(output.ends_with("rates\t1\t1\t1\t0\t1\t1\t1"));
    let scalar = TypeLayoutBuilder::new(TypeLayoutShape::Plain)
        .build(&mut builder)
        .unwrap();
    let mut layout = VarLayoutBuilder::new(scalar);
    layout
        .find_or_add_resource_info(LayoutResourceKind::SpecializationConstant)
        .unwrap()
        .offset = LayoutOffset::from_raw(17);
    let layout = layout.build(&mut builder).unwrap();
    builder.add_layout_decoration(param, Some(layout)).unwrap();
    writeln!(
        output,
        "\nids\t{}\t{}",
        get_specialization_constant_id(builder.module(), param).unwrap(),
        get_specialization_constant_id(builder.module(), missing).unwrap()
    )
    .unwrap();
    let vector = builder
        .get_type(IrOp::VectorType, &[Some(integer), Some(two)])
        .unwrap();
    let matrix = builder
        .get_type(
            IrOp::MatrixType,
            &[Some(integer), Some(one), Some(two), Some(one)],
        )
        .unwrap();
    let structure = builder.create_struct_type().unwrap();
    let key = builder.create_struct_key().unwrap();
    builder
        .create_struct_field(Some(structure), key, matrix)
        .unwrap();
    let unknown = builder.create_struct_key().unwrap();
    let unsigned = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let unsigned_vector = builder
        .get_type(IrOp::VectorType, &[Some(unsigned), Some(two)])
        .unwrap();
    write!(
        output,
        "shape\t{}\t{}",
        get_ir_vector_element_size(builder.module(), vector).unwrap(),
        get_ir_vector_element_size(builder.module(), matrix).unwrap()
    )
    .unwrap();
    for result in [
        get_ir_vector_base_type(builder.module(), vector).unwrap() == integer,
        get_element_type(&mut builder, matrix).unwrap() == Some(vector),
        get_field_type(builder.module(), structure, key).unwrap() == Some(matrix),
        get_field_type(builder.module(), structure, unknown)
            .unwrap()
            .is_none(),
        get_unsigned_type_from_signed_type(&mut builder, vector).unwrap() == unsigned_vector,
    ] {
        write!(output, "\t{}", u8::from(result)).unwrap();
    }
    let mut sink = DiagnosticSink::new(Some(sources), None);
    for (line, quad, linear, decoration) in [
        (0, true, true, None),
        (0, true, false, Some(valid)),
        (0, false, true, Some(valid)),
        (1, true, true, Some(threads)),
        (2, false, true, Some(threads)),
    ] {
        verify_compute_derivative_group_modifiers(
            &mut module,
            &mut sink,
            location(line),
            quad,
            linear,
            decoration,
        )
        .unwrap();
    }
    assert_eq!(sink.error_count(), 3);
    writeln!(output, "\nerrors\t{}", sink.error_count()).unwrap();
    let mut bytes = output.into_bytes();
    bytes.extend_from_slice(sink.output());
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_def_use_legalization() {
    use crate::{ir::IrBuilder, ir_util::legalize_def_use, type_text_util::compile_target};
    use std::{env, process::Command};

    fn dump(module: &IrModule, func: InstId, output: &mut String) {
        let indices = module
            .children(func)
            .unwrap()
            .flat_map(|block| module.children(block).unwrap())
            .enumerate()
            .map(|(i, id)| (id, i + 1))
            .collect::<HashMap<_, _>>();
        for block in module.children(func).unwrap() {
            output.push_str("block");
            for id in module.children(block).unwrap() {
                let inst = module.require(id).unwrap();
                write!(output, "\t{}", inst.op().raw()).unwrap();
                for operand in inst.operands() {
                    write!(
                        output,
                        ",{}",
                        operand.and_then(|v| indices.get(&v).copied()).unwrap_or(0)
                    )
                    .unwrap();
                }
            }
            output.push('\n');
        }
    }
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("def-use")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    for target in [compile_target::SPIRV, compile_target::CPP_SOURCE] {
        let mut module = IrModule::new();
        let root = module.root();
        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
        let one = builder.get_int_value(integer, 1).unwrap();
        let condition = builder.get_bool_value(true).unwrap();
        let function = builder.create_func().unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(function));
        let entry = builder.emit_block().unwrap();
        let (_, _, no, after) = builder.emit_if_else_with_blocks(condition).unwrap();
        let local = builder.emit_var(integer, None).unwrap();
        let value = builder.emit_add(integer, one, one).unwrap();
        let address = builder.emit_get_offset_ptr(local, one).unwrap();
        let next = builder.emit_get_offset_ptr(address, one).unwrap();
        builder.emit_store(next, value).unwrap();
        builder.emit_branch(after, &[]).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(no));
        builder.emit_branch(after, &[]).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(after));
        let store = builder.emit_store(next, value).unwrap();
        let second = builder.emit_store(next, one).unwrap();
        let result = builder.emit_load(local).unwrap();
        builder.emit_return_value(Some(result)).unwrap();
        legalize_def_use(&mut module, function, target, false).unwrap();
        let pointer = module.require(store).unwrap().required_operand(0).unwrap();
        assert_ne!(module.require(second).unwrap().operand(0), Some(pointer));
        let pointer = module.require(pointer).unwrap();
        assert_eq!(pointer.parent(), Some(after));
        if target == compile_target::SPIRV {
            assert_eq!(pointer.op(), IrOp::GetOffsetPtr);
            let base = module
                .require(pointer.required_operand(0).unwrap())
                .unwrap();
            assert_eq!(base.parent(), Some(after));
            assert_eq!(base.operand(0), Some(local));
        } else {
            assert_eq!(pointer.op(), IrOp::Load);
        }
        writeln!(
            output,
            "local\t{}",
            u8::from(module.require(local).unwrap().parent() == Some(entry))
        )
        .unwrap();
        dump(&module, function, &mut output);

        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let loop_func = builder.create_func().unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(loop_func));
        let [header, test, body, exit] = std::array::from_fn(|_| builder.emit_block().unwrap());
        builder.set_insert_location(InsertLocation::AtEnd(header));
        builder.emit_loop(test, exit, test, &[]).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(test));
        let inside = builder.emit_var(integer, None).unwrap();
        let escaped = builder.emit_var(integer, None).unwrap();
        builder.emit_loop_test(condition, body, exit).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(body));
        builder.emit_store(inside, one).unwrap();
        builder.emit_store(escaped, one).unwrap();
        builder.emit_branch(test, &[]).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(exit));
        let result = builder.emit_load(escaped).unwrap();
        builder.emit_return_value(Some(result)).unwrap();
        legalize_def_use(&mut module, loop_func, target, false).unwrap();
        writeln!(
            output,
            "loop\t{}\t{}",
            u8::from(module.require(inside).unwrap().parent() == Some(test)),
            u8::from(module.require(escaped).unwrap().parent() == Some(header))
        )
        .unwrap();
        dump(&module, loop_func, &mut output);
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_builtin_names_sampler_splitting_and_pack_replacement() {
    use crate::{
        ir::IrBuilder,
        ir_util::{
            KnownBuiltinDeclName, emit_pack_like, get_builtin_func_enum, get_builtin_func_name,
            get_mangled_name, get_sampler_type_from_combined_texture_sampler,
            get_texture_type_from_combined_texture_sampler,
        },
        type_system_shared::TEXTURE_IS_COMBINED_PARAMETER_INDEX,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("decorated-types")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let [zero, one, two] = [0, 1, 2].map(|v| builder.get_int_value(integer, v).unwrap());
    for id in 0..=KnownBuiltinDeclName::COUNT.0 + 1 {
        let generic = builder.emit_generic().unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(generic));
        builder.emit_block().unwrap();
        let func = builder.create_func().unwrap();
        if id != KnownBuiltinDeclName::COUNT.0 {
            builder
                .add_known_builtin_decoration(func, KnownBuiltinDeclName(id))
                .unwrap();
        }
        builder.emit_return_value(Some(func)).unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let name = get_builtin_func_name(builder.module(), generic).unwrap();
        writeln!(
            output,
            "builtin\t{}\t{}",
            get_builtin_func_enum(builder.module(), generic).unwrap().0,
            std::str::from_utf8(name).unwrap()
        )
        .unwrap();
    }
    let shape = builder.get_type(IrOp::TextureShape2DType, &[]).unwrap();
    for shadow in [zero, one] {
        let mut args = [integer, shape, one, one, two, one, shadow, one, two].map(Some);
        let combined = builder.get_type(IrOp::TextureType, &args).unwrap();
        args[TEXTURE_IS_COMBINED_PARAMETER_INDEX as usize] = Some(zero);
        let texture = builder.get_type(IrOp::TextureType, &args).unwrap();
        let sampler =
            get_sampler_type_from_combined_texture_sampler(builder.module_mut(), combined).unwrap();
        let split =
            get_texture_type_from_combined_texture_sampler(builder.module_mut(), combined).unwrap();
        writeln!(
            output,
            "split\t{}\t{}",
            u8::from(split == texture),
            builder.module().require(sampler).unwrap().op().raw()
        )
        .unwrap();
    }
    let func = builder.create_func().unwrap();
    write!(
        output,
        "linkage\t{}\t",
        get_mangled_name(builder.module(), func).unwrap().len()
    )
    .unwrap();
    let name = builder.get_string_value(b"_SLpack").unwrap();
    builder
        .add_decoration(func, IrOp::ExportDecoration, &[Some(name)])
        .unwrap();
    writeln!(
        output,
        "{}",
        std::str::from_utf8(get_mangled_name(builder.module(), func).unwrap()).unwrap()
    )
    .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(func));
    builder.emit_block().unwrap();
    let tuple = builder.emit_make_tuple_inferred(&[one, two]).unwrap();
    let pack = builder.emit_make_value_pack_inferred(&[one, two]).unwrap();
    let ret = builder.emit_return().unwrap();
    for old in [tuple, pack] {
        module.set_source_loc(old, SourceLoc::from_raw(71)).unwrap();
        let result = emit_pack_like(&mut module, old, &[Some(two), Some(one)])
            .unwrap()
            .unwrap();
        let inst = module.require(result).unwrap();
        writeln!(
            output,
            "pack\t{}\t{}\t{}\t{}\t{}",
            inst.op().raw(),
            u8::from(inst.full_type() == module.require(old).unwrap().full_type()),
            u8::from(inst.next() == Some(old)),
            inst.source_loc.raw(),
            u8::from(inst.operand(0) == Some(two) && inst.operand(1) == Some(one))
        )
        .unwrap();
    }
    writeln!(
        output,
        "absent\t{}",
        u8::from(
            emit_pack_like(&mut module, ret, &[Some(one), Some(two)])
                .unwrap()
                .is_none()
        )
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_contained_types_and_legal_layout_chains() {
    use crate::{
        ir::{
            IrBuilder, LayoutOffset, LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder,
            TypeLayoutShape, VarLayoutBuilder,
        },
        legalize_types::{
            LegalVarChain, create_simple_var_layout, create_var_layout,
            find_best_source_loc_from_uses, get_deref_type_layout, get_field_layout,
            is_opaque_type, is_pointer_to_resource_type, is_unsized_type,
        },
        type_system_shared::{AccessQualifier, AddressSpace},
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("legal-layout")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let two = builder.get_int_value(integer, 2).unwrap();
    let sampler = builder.get_type(IrOp::SamplerStateType, &[]).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, sampler, Some(two), None)
        .unwrap();
    let runtime = builder
        .get_array_type_base(IrOp::UnsizedArrayType, integer, None, None)
        .unwrap();
    let tuple = builder
        .get_type(IrOp::TupleType, &[Some(runtime), Some(array)])
        .unwrap();
    let recursive = builder.create_struct_type().unwrap();
    for field in [recursive, tuple] {
        let key = builder.create_struct_key().unwrap();
        builder
            .create_struct_field(Some(recursive), key, field)
            .unwrap();
    }
    let pointers = builder.get_type(IrOp::PtrType, &[Some(tuple)]).unwrap();
    let [storage, user] = [AddressSpace::StorageBuffer, AddressSpace::UserPointer].map(|space| {
        builder
            .get_pointer_type(
                IrOp::PtrType,
                integer,
                AccessQualifier::ReadWrite,
                space,
                None,
            )
            .unwrap()
    });
    let inner = builder.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let resources = builder.get_type(IrOp::PtrType, &[Some(inner)]).unwrap();
    let nullable = builder.create_struct_type().unwrap();
    for field in [None, Some(tuple)] {
        let key = builder.create_struct_key().unwrap();
        builder
            .create_struct_field(Some(nullable), key, field)
            .unwrap();
    }
    let null_pointer = builder.get_type(IrOp::PtrType, &[None]).unwrap();
    let null_array = builder
        .get_type(IrOp::ArrayType, &[None, Some(two)])
        .unwrap();
    for ty in [
        integer,
        array,
        runtime,
        tuple,
        recursive,
        pointers,
        storage,
        user,
        resources,
        nullable,
        null_pointer,
        null_array,
    ] {
        let module = builder.module();
        let leaf = is_opaque_type(module, ty).unwrap();
        writeln!(
            output,
            "type\t{}\t{}\t{}\t{}",
            u8::from(leaf.is_some()),
            module.require(leaf.unwrap_or(integer)).unwrap().op().raw(),
            u8::from(is_unsized_type(module, ty).unwrap()),
            u8::from(is_pointer_to_resource_type(module, ty).unwrap())
        )
        .unwrap();
    }
    assert_eq!(is_opaque_type(builder.module(), tuple), Ok(Some(array)));
    assert_eq!(
        is_opaque_type(builder.module(), recursive),
        Ok(Some(recursive))
    );
    assert_eq!(is_unsized_type(builder.module(), recursive), Ok(true));
    assert_eq!(is_unsized_type(builder.module(), pointers), Ok(false));
    let located = builder.create_global_param(Some(integer)).unwrap();
    builder
        .module_mut()
        .set_source_loc(located, SourceLoc::from_raw(31))
        .unwrap();
    let user = builder.emit_add(integer, located, two).unwrap();
    builder
        .module_mut()
        .set_source_loc(user, SourceLoc::from_raw(47))
        .unwrap();
    builder.emit_add(integer, located, two).unwrap();
    writeln!(
        output,
        "location\t{}\t{}",
        find_best_source_loc_from_uses(builder.module(), located)
            .unwrap()
            .raw(),
        find_best_source_loc_from_uses(builder.module(), user)
            .unwrap()
            .raw()
    )
    .unwrap();

    let mut scalar_builder = TypeLayoutBuilder::new(TypeLayoutShape::Plain);
    scalar_builder
        .add_resource_usage(Kind::ShaderResource, LayoutSize::from_raw(1))
        .unwrap();
    let scalar = scalar_builder.build(&mut builder).unwrap();
    let var = |builder: &mut IrBuilder<'_>, ty, index, space, reg, sub| {
        let mut var = VarLayoutBuilder::new(ty);
        let info = var.find_or_add_resource_info(Kind::ShaderResource).unwrap();
        info.offset = LayoutOffset::from_raw(index);
        info.space = space;
        var.find_or_add_resource_info(Kind::RegisterSpace)
            .unwrap()
            .offset = LayoutOffset::from_raw(reg);
        var.find_or_add_resource_info(Kind::SubElementRegisterSpace)
            .unwrap()
            .offset = LayoutOffset::from_raw(sub);
        var.build(builder).unwrap()
    };
    let outer = var(&mut builder, scalar, 10, 2, 200, 13);
    let container = var(&mut builder, scalar, 0, 0, 3, 0);
    let key = builder.create_struct_key().unwrap();
    let structure = TypeLayoutBuilder::new(TypeLayoutShape::Struct(vec![(key, outer)]))
        .build(&mut builder)
        .unwrap();
    let group = TypeLayoutBuilder::new(TypeLayoutShape::ParameterGroup {
        container: Some(container),
        element: Some(outer),
        offset_element: Some(structure),
    })
    .build(&mut builder)
    .unwrap();
    let wrapped = TypeLayoutBuilder::new(TypeLayoutShape::Array(group))
        .build(&mut builder)
        .unwrap();
    let inner = var(&mut builder, group, 1, 4, 100, 5);
    let child = LegalVarChain::default()
        .with_layout(Some(outer))
        .with_layout(None)
        .with_layout(Some(inner));
    let unknown = builder.create_struct_key().unwrap();
    output.push_str("fields");
    for result in [
        get_deref_type_layout(builder.module(), Some(group)).unwrap() == Some(structure),
        get_deref_type_layout(builder.module(), Some(wrapped)).unwrap() == Some(wrapped),
        get_field_layout(builder.module(), Some(wrapped), key).unwrap() == Some(outer),
        get_field_layout(builder.module(), Some(wrapped), unknown)
            .unwrap()
            .is_none(),
        create_var_layout(&mut builder, &child, None)
            .unwrap()
            .is_none(),
    ] {
        write!(output, "\t{}", u8::from(result)).unwrap();
    }
    output.push('\n');
    scalar_builder
        .add_resource_usage(Kind::RegisterSpace, LayoutSize::from_raw(1))
        .unwrap();
    for ty in [scalar, scalar_builder.build(&mut builder).unwrap()] {
        let layout = create_var_layout(&mut builder, &child, Some(ty))
            .unwrap()
            .unwrap();
        let values = |kind| {
            let module = builder.module();
            let attr = module
                .var_layout_find_offset_attr(layout, kind)
                .unwrap()
                .unwrap();
            module.var_offset_attr_values(attr).unwrap()
        };
        let (index, space) = values(Kind::ShaderResource);
        let register = values(Kind::RegisterSpace).0;
        let same = create_simple_var_layout(&mut builder, child.primary(), Some(ty)).unwrap()
            == Some(layout);
        writeln!(
            output,
            "chain\t{index}\t{space}\t{register}\t{}",
            u8::from(same)
        )
        .unwrap();
    }
    assert!(
        output.ends_with("chain\t11\t6\t21\t1\nchain\t11\t6\t300\t1\n"),
        "{output}"
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

mod legal_type_fixtures {
    use super::*;
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        legalize_types::{
            LegalType, TypeLegalizationContext, TypeLegalizationPolicy,
            create_legal_uniform_buffer_type_for_resources, is_resource_type,
        },
        type_text_util::compile_target,
    };

    struct ResourcePolicy;
    impl TypeLegalizationPolicy for ResourcePolicy {
        fn is_special_type(&self, module: &IrModule, ty: Option<InstId>) -> Result<bool, IrError> {
            Ok(module
                .match_through_attributed_type(ty, |op| op.main_op() == IrOp::PseudoPtrType)?
                .is_some()
                || is_resource_type(module, ty)?)
        }
        fn is_simple_type(&self, _: &IrModule, _: InstId) -> Result<bool, IrError> {
            Ok(false)
        }
        fn create_legal_uniform_buffer_type(
            &self,
            builder: &mut IrBuilder<'_>,
            op: IrOp,
            element: &LegalType,
            layout: Option<InstId>,
        ) -> Result<LegalType, IrError> {
            create_legal_uniform_buffer_type_for_resources(self, builder, op, element, layout)
        }
    }

    #[test]
    fn failed_outer_transaction_discards_nested_legal_types_and_restores_decorations() {
        let mut module = IrModule::new();
        let root = module.root();
        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let mut sink = DiagnosticSink::default();
        let mut context =
            TypeLegalizationContext::new(&ResourcePolicy, compile_target::SPIRV, &mut sink);
        let mixed = builder.create_struct_type().unwrap();
        let marker = builder
            .add_decoration(mixed, IrOp::SynthesizedParameterGroupDecoration, &[])
            .unwrap();
        let int = builder.get_type(IrOp::IntType, &[]).unwrap();
        let sampler = builder.get_type(IrOp::SamplerStateType, &[]).unwrap();
        for ty in [int, sampler] {
            let key = builder.create_struct_key().unwrap();
            builder.create_struct_field(Some(mixed), key, ty).unwrap();
        }
        let group = builder
            .get_type(IrOp::ConstantBufferType, &[Some(mixed)])
            .unwrap();
        let before = builder.module().children(root).unwrap().collect::<Vec<_>>();
        let mut prior = None;
        let result = builder.transact(|builder| {
            prior = Some(context.legalize_type(builder, Some(group)).unwrap());
            let transient = builder.create_struct_type()?;
            context.legalize_type(builder, Some(transient)).unwrap();
            assert_eq!(builder.insert_location(), InsertLocation::Before(transient));
            Err::<(), _>(IrError::InvalidInstruction)
        });
        assert_eq!(result, Err(IrError::InvalidInstruction));
        assert_eq!(builder.insert_location(), InsertLocation::AtEnd(root));
        assert_eq!(
            builder.module().children(root).unwrap().collect::<Vec<_>>(),
            before
        );
        assert_eq!(
            builder.module().require(marker).unwrap().parent(),
            Some(mixed)
        );
        let Some(LegalType::Pair(old)) = prior else {
            panic!("expected split before rollback")
        };
        let LegalType::Pair(new) = context.legalize_type(&mut builder, Some(group)).unwrap() else {
            panic!("expected rebuilt pair")
        };
        assert!(!std::sync::Arc::ptr_eq(&old, &new));
        let LegalType::Simple(Some(ordinary)) = &new.ordinary else {
            panic!("expected rebuilt buffer")
        };
        let graph = builder.module();
        let structure = graph
            .require(*ordinary)
            .unwrap()
            .required_operand(0)
            .unwrap();
        assert_eq!(graph.require(marker).unwrap().parent(), Some(structure));
        assert_ne!(
            graph
                .find_decoration(mixed, IrOp::SynthesizedParameterGroupDecoration)
                .unwrap(),
            Some(marker)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires pinned native IR module probe"]
    fn native_and_rust_match_legalized_structs_and_buffer_wrapping() {
        use crate::{
            legalize_types::{
                LegalElementWrapping as Wrap, create_legal_uniform_buffer_type_for_existentials,
            },
            type_system_shared::{AccessQualifier, AddressSpace},
        };
        use std::{env, process::Command, sync::Arc};

        let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
            .arg("legal-types")
            .output()
            .unwrap();
        assert!(
            native.status.success(),
            "{}",
            String::from_utf8_lossy(&native.stderr)
        );
        let mut output = String::new();
        let sources = SourceManager::default();
        let file = sources.create_source_file_with_string(
            PathInfo::from_string(b"resources.slang".to_vec()),
            b"a\nb\nc\n",
        );
        let view = sources.create_source_view(file, None, SourceLoc::default());
        let loc = |line: u32| view.read().unwrap().range().loc_at(line * 2).unwrap();
        let mut sink = DiagnosticSink::new(Some(sources), None);
        let mut module = IrModule::new();
        let root = module.root();
        let mut builder = IrBuilder::new(&mut module);
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let mut context =
            TypeLegalizationContext::new(&ResourcePolicy, compile_target::SPIRV, &mut sink);
        let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
        let sampler = builder.get_type(IrOp::SamplerStateType, &[]).unwrap();
        let empty = builder.create_struct_type().unwrap();
        let [data, resource, absent] =
            std::array::from_fn(|_| builder.create_struct_key().unwrap());
        builder
            .module_mut()
            .set_source_loc(resource, loc(2))
            .unwrap();
        let original = builder.create_struct_type().unwrap();
        builder
            .module_mut()
            .set_source_loc(original, loc(0))
            .unwrap();
        let name = builder.get_string_value(b"Payload").unwrap();
        builder
            .add_decoration(original, IrOp::NameHintDecoration, &[Some(name)])
            .unwrap();
        let original_field = builder
            .create_struct_field(Some(original), data, integer)
            .unwrap();
        builder
            .add_decoration(original_field, IrOp::KeepAliveDecoration, &[])
            .unwrap();
        builder
            .create_struct_field(Some(original), resource, sampler)
            .unwrap();
        builder
            .create_struct_field(Some(original), absent, empty)
            .unwrap();
        let group = builder
            .get_type(IrOp::ConstantBufferType, &[Some(original)])
            .unwrap();
        let param = builder.create_global_param(Some(group)).unwrap();
        builder.module_mut().set_source_loc(param, loc(1)).unwrap();
        let LegalType::Pair(pair) = context.legalize_type(&mut builder, Some(group)).unwrap()
        else {
            panic!("expected split buffer")
        };
        let LegalType::Simple(Some(buffer)) = &pair.ordinary else {
            panic!("expected ordinary buffer")
        };
        let LegalType::ImplicitDeref(special) = &pair.special else {
            panic!("expected lifted resource")
        };
        let LegalType::Tuple(elements) = special.as_ref() else {
            panic!("expected resource tuple")
        };
        let module = builder.module();
        let buffer = module.require(*buffer).unwrap();
        let ordinary = buffer.required_operand(0).unwrap();
        let field = |structure, key| module.find_struct_field(structure, key).unwrap().unwrap();
        let data_field = field(ordinary, data);
        let void_field = |key| {
            let ty = module
                .require(field(ordinary, key))
                .unwrap()
                .required_operand(1)
                .unwrap();
            module.require(ty).unwrap().op() == IrOp::VoidType
        };
        output.push_str("ordinary");
        for flag in [
            buffer.op() == IrOp::ConstantBufferType,
            module.require(original).unwrap().next() == Some(ordinary),
            module.require(ordinary).unwrap().source_loc == loc(0),
            module
                .find_decoration(ordinary, IrOp::NameHintDecoration)
                .unwrap()
                .is_some(),
            module
                .find_decoration(original, IrOp::NameHintDecoration)
                .unwrap()
                .is_some(),
            module.require(data_field).unwrap().operand(1) == Some(integer),
            module
                .find_decoration(data_field, IrOp::KeepAliveDecoration)
                .unwrap()
                .is_some(),
            module
                .find_decoration(original_field, IrOp::KeepAliveDecoration)
                .unwrap()
                .is_none(),
            void_field(resource),
            void_field(absent),
        ] {
            write!(output, "\t{}", u8::from(flag)).unwrap();
        }
        write!(
            output,
            "\nspecial\t{}\t{}\t{}",
            elements.len(),
            u8::from(elements[0].0 == resource),
            u8::from(matches!(&elements[0].1,LegalType::Simple(Some(ty)) if *ty==sampler))
        )
        .unwrap();
        for key in [data, resource, absent] {
            write!(
                output,
                "\t{}",
                pair.info.as_ref().unwrap().find_element(key).unwrap().flags
            )
            .unwrap();
        }
        let LegalType::Pair(again) = context.legalize_type(&mut builder, Some(group)).unwrap()
        else {
            panic!("expected cached pair")
        };
        writeln!(output, "\t{}", u8::from(Arc::ptr_eq(&again, &pair))).unwrap();
        let structure = context.legalize_type(&mut builder, Some(original)).unwrap();
        let LegalType::WrappedBuffer {
            simple_type,
            element_info,
        } = create_legal_uniform_buffer_type_for_existentials(
            &mut builder,
            IrOp::ConstantBufferType,
            &structure,
            None,
        )
        .unwrap()
        else {
            panic!("expected wrapped buffer")
        };
        let graph = builder.module();
        let hoisted = graph
            .require(simple_type)
            .unwrap()
            .required_operand(0)
            .unwrap();
        let Wrap::Pair {
            ordinary: first,
            special: second,
            ..
        } = element_info.as_ref()
        else {
            panic!("expected pair mapping")
        };
        let Wrap::Simple {
            key: first_key,
            ty: first_ty,
        } = first.as_ref()
        else {
            panic!("expected ordinary mapping")
        };
        let Wrap::Tuple(moved) = second.as_ref() else {
            panic!("expected tuple mapping")
        };
        let Wrap::Simple {
            key: second_key,
            ty: second_ty,
        } = &moved[0].1
        else {
            panic!("expected resource mapping")
        };
        let moved_field = graph
            .find_struct_field(hoisted, *second_key)
            .unwrap()
            .unwrap();
        output.push_str("wrapped");
        for result in [
            *first_ty == Some(ordinary),
            moved[0].0 == resource,
            *second_ty == Some(sampler),
            *first_key != data && *second_key != resource,
            graph.require(moved_field).unwrap().operand(1) == Some(sampler),
        ] {
            write!(output, "\t{}", u8::from(result)).unwrap();
        }
        let LegalType::WrappedBuffer {
            simple_type,
            element_info,
        } = create_legal_uniform_buffer_type_for_existentials(
            &mut builder,
            IrOp::ConstantBufferType,
            &LegalType::Simple(None),
            None,
        )
        .unwrap()
        else {
            panic!("expected wrapped null field")
        };
        let Wrap::Simple { key, ty } = element_info.as_ref() else {
            panic!("expected null field mapping")
        };
        let graph = builder.module();
        let wrapper = graph
            .require(simple_type)
            .unwrap()
            .required_operand(0)
            .unwrap();
        let field = graph.find_struct_field(wrapper, *key).unwrap().unwrap();
        write!(
            output,
            "\nnull-field\t{}\t{}",
            u8::from(ty.is_none()),
            u8::from(graph.require(field).unwrap().operands().nth(1) == Some(None))
        )
        .unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let layout = builder
            .get_type(IrOp::DefaultBufferLayoutType, &[])
            .unwrap();
        let address = builder
            .get_pointer_type(
                IrOp::PtrType,
                empty,
                AccessQualifier::ReadWrite,
                AddressSpace::UserPointer,
                Some(layout),
            )
            .unwrap();
        let LegalType::Simple(Some(ptr)) =
            context.legalize_type(&mut builder, Some(address)).unwrap()
        else {
            panic!("expected physical pointer")
        };
        let simple = builder.get_type(IrOp::PtrType, &[Some(empty)]).unwrap();
        let structured = builder
            .get_type(IrOp::HLSLStructuredBufferType, &[Some(empty)])
            .unwrap();
        let LegalType::Simple(Some(replacement)) = context
            .legalize_type(&mut builder, Some(structured))
            .unwrap()
        else {
            panic!("expected structured buffer")
        };
        let removed = matches!(
            context.legalize_type(&mut builder, Some(simple)).unwrap(),
            LegalType::None
        );
        let graph = builder.module();
        let ptr = graph.require(ptr).unwrap();
        let void = graph.require(ptr.required_operand(0).unwrap()).unwrap();
        writeln!(
            output,
            "\nempty\t{}\t{}\t{}\t{}",
            u8::from(
                graph.pointer_type_address_and_layout(ptr).unwrap().0
                    == AddressSpace::UserPointer as u64
            ),
            u8::from(void.op() == IrOp::VoidType),
            u8::from(removed),
            u8::from(graph.require(replacement).unwrap().operand(0) == Some(integer))
        )
        .unwrap();
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let node = builder.create_struct_type().unwrap();
        let link = builder.get_type(IrOp::PtrType, &[Some(node)]).unwrap();
        let key = builder.create_struct_key().unwrap();
        builder.create_struct_field(Some(node), key, link).unwrap();
        let null_buffer = builder
            .get_type(IrOp::HLSLStructuredBufferType, &[None])
            .unwrap();
        let pseudo = builder.get_type(IrOp::PseudoPtrType, &[None]).unwrap();
        let pointer_to_pseudo = builder.get_type(IrOp::PtrType, &[Some(pseudo)]).unwrap();
        let physical = builder
            .get_pointer_type(
                IrOp::PtrType,
                pseudo,
                AccessQualifier::ReadWrite,
                AddressSpace::UserPointer,
                Some(layout),
            )
            .unwrap();
        let expected = builder.get_type(IrOp::PtrType, &[None]).unwrap();
        output.push_str("recursive");
        for (original, expected) in [
            (node, node),
            (link, link),
            (null_buffer, null_buffer),
            (pointer_to_pseudo, expected),
        ] {
            let result = context.legalize_type(&mut builder, Some(original)).unwrap();
            write!(
                output,
                "\t{}",
                u8::from(matches!(result,LegalType::Simple(Some(id)) if id==expected))
            )
            .unwrap();
        }
        let LegalType::Simple(Some(physical)) =
            context.legalize_type(&mut builder, Some(physical)).unwrap()
        else {
            panic!("expected physical pointer")
        };
        writeln!(
            output,
            "\t{}",
            u8::from(
                builder
                    .module()
                    .require(physical)
                    .unwrap()
                    .operands()
                    .next()
                    == Some(None)
            )
        )
        .unwrap();
        assert!(output.ends_with("recursive\t1\t1\t1\t1\t1\n"), "{output}");
        assert!(
            output.contains("special\t1\t1\t1\t1\t2\t0\t1\n"),
            "{output}"
        );
        builder.set_insert_location(InsertLocation::AtEnd(root));
        let aggregate = builder.create_struct_type().unwrap();
        let key = builder.create_struct_key().unwrap();
        builder
            .create_struct_field(Some(aggregate), key, pseudo)
            .unwrap();
        let count = builder.get_int_value(integer, 5).unwrap();
        let array = builder
            .get_array_type_base(IrOp::ArrayType, aggregate, Some(count), None)
            .unwrap();
        let LegalType::Tuple(tuple) = context.legalize_type(&mut builder, Some(array)).unwrap()
        else {
            panic!("expected lifted tuple")
        };
        let [(actual_key, LegalType::Simple(Some(nested)))] = tuple.as_ref() else {
            panic!("expected a single array")
        };
        let mut operands = builder.module().require(*nested).unwrap().operands();
        writeln!(
            output,
            "nested-null\t{}\t{}\t{}",
            u8::from(*actual_key == key),
            u8::from(operands.next() == Some(None)),
            u8::from(operands.next() == Some(Some(count)))
        )
        .unwrap();
        assert!(output.ends_with("nested-null\t1\t1\t1\n"), "{output}");
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
        assert_eq!(output, String::from_utf8(native.stdout).unwrap());
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_set_order_and_lazy_id_assignment() {
    use crate::ir::IrBuilder;
    use std::{env, process::Command};

    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-sets")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    for count in [0usize, 1, 2, 3, 16, 17, 18, 33, 65] {
        for seeded in [false, true] {
            if seeded && count < 2 {
                continue;
            }
            let mut module = IrModule::new();
            let root = module.root();
            let mut builder = IrBuilder::new(&mut module);
            builder.set_insert_location(InsertLocation::AtEnd(root));
            let values: Vec<_> = (0..count)
                .map(|_| builder.create_struct_type().unwrap())
                .collect();
            if seeded && count < 16 {
                builder.module_mut().unique_id(values[count - 1]).unwrap();
            } else if seeded {
                for index in [count - 1, 0, count / 2, 4] {
                    builder.module_mut().unique_id(values[index]).unwrap();
                }
            }
            let set = builder
                .module_mut()
                .get_set(IrOp::TypeSet, values.iter().copied())
                .unwrap();
            let ordered: Vec<_> = builder
                .module()
                .require(set)
                .unwrap()
                .operands()
                .map(Option::unwrap)
                .collect();
            write!(
                output,
                "{count}\t{}\t{}",
                u8::from(seeded),
                u8::from(builder.module().is_singleton_set(set).unwrap())
            )
            .unwrap();
            for value in &ordered {
                write!(
                    output,
                    "\t{}",
                    values.iter().position(|v| v == value).unwrap()
                )
                .unwrap();
            }
            let again = builder
                .module_mut()
                .get_set_from_sorted_elements(IrOp::TypeSet, &ordered)
                .unwrap();
            let reordered = builder
                .module_mut()
                .get_set(IrOp::TypeSet, values.iter().rev().copied())
                .unwrap();
            let independent = builder.create_struct_type().unwrap();
            let next = builder.module_mut().unique_id(independent).unwrap();
            assert_eq!(next as usize, if count < 2 { 1 } else { count + 1 });
            writeln!(
                output,
                "\t{}\t{}\t{next}",
                u8::from(set == reordered),
                u8::from(set == again)
            )
            .unwrap();
        }
    }
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    for op in [IrOp::UnboundedTypeElement, IrOp::UninitializedTypeElement] {
        let element = builder.get_type(op, &[Some(integer)]).unwrap();
        let set = builder
            .module_mut()
            .get_singleton_set(IrOp::TypeSet, element)
            .unwrap();
        let m = builder.module();
        writeln!(
            output,
            "element\t{}\t{}\t{}",
            u8::from(m.is_singleton_set(set).unwrap()),
            u8::from(m.try_get_unbounded_element(set).unwrap() == Some(element)),
            u8::from(m.try_get_uninitialized_element(set).unwrap() == Some(element))
        )
        .unwrap();
    }
    let float = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let mut ordered = vec![integer];
    for op in [IrOp::UnboundedTypeElement, IrOp::UninitializedTypeElement] {
        for ty in [float, integer] {
            ordered.push(builder.get_type(op, &[Some(ty)]).unwrap());
        }
    }
    for &value in &ordered {
        builder.module_mut().unique_id(value).unwrap();
    }
    let mixed = builder
        .module_mut()
        .get_set_from_sorted_elements(IrOp::TypeSet, &ordered)
        .unwrap();
    let tag = builder.get_type(IrOp::SetTagType, &[Some(mixed)]).unwrap();
    let m = builder.module();
    assert!(m.is_singleton_set(integer).is_err());
    writeln!(
        output,
        "mixed\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(m.is_unbounded_set(mixed).unwrap()),
        u8::from(m.contains_uninitialized_element(mixed).unwrap()),
        u8::from(m.try_get_unbounded_element(mixed).unwrap() == Some(ordered[1])),
        u8::from(m.try_get_uninitialized_element(mixed).unwrap() == Some(ordered[3])),
        u8::from(m.set_for_type(tag).unwrap() == Some(mixed)),
        u8::from(m.is_singleton_set_type(tag).unwrap())
    )
    .unwrap();
    let witness = builder
        .get_type(IrOp::UninitializedWitnessTableElement, &[Some(integer)])
        .unwrap();
    let tables = builder
        .module_mut()
        .get_singleton_set(IrOp::WitnessTableSet, witness)
        .unwrap();
    let types = builder
        .module_mut()
        .get_singleton_set(IrOp::TypeSet, integer)
        .unwrap();
    let single = builder
        .get_type(IrOp::TaggedUnionType, &[Some(tables), Some(types)])
        .unwrap();
    let many = builder
        .get_type(IrOp::TaggedUnionType, &[Some(tables), Some(mixed)])
        .unwrap();
    let m = builder.module();
    writeln!(
        output,
        "union\t{}\t{}",
        u8::from(m.is_singleton_set_type(single).unwrap()),
        u8::from(m.is_singleton_set_type(many).unwrap())
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_signature_repair_pack_expansion_and_literal_queries() {
    use crate::ir::IrBuilder;
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-signatures")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let floating = builder.get_type(IrOp::FloatType, &[]).unwrap();
    let zero = builder.get_int_value(integer, 0).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let plain = builder.get_func_type(integer, &[], None).unwrap();
    let func = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(func, Some(plain))
        .unwrap();
    builder.fix_up_debug_func_type(func).unwrap();
    let name = builder.get_string_value(b"signature").unwrap();
    let source = builder
        .emit_debug_source(b"func.slang", b"// fixture", false)
        .unwrap();
    let parent = builder.emit_debug_compilation_unit(source).unwrap();
    let old = builder
        .emit_debug_function(name, one, zero, source, plain, Some(parent))
        .unwrap();
    builder
        .add_decoration(old, IrOp::KeepAliveDecoration, &[])
        .unwrap();
    builder
        .add_decoration(func, IrOp::DebugFuncDecoration, &[Some(old)])
        .unwrap();
    let debug = |m: &IrModule| {
        let id = m
            .find_decoration(func, IrOp::DebugFuncDecoration)
            .unwrap()
            .unwrap();
        m.require(id).unwrap().required_operand(0).unwrap()
    };
    builder.fix_up_debug_func_type(func).unwrap();
    write!(
        output,
        "signature\t{}",
        u8::from(debug(builder.module()) == old)
    )
    .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(func));
    builder.emit_block().unwrap();
    builder.emit_param(Some(integer)).unwrap();
    let qualified = builder.ensure_spec_const_rate(floating).unwrap();
    builder.emit_param(Some(qualified)).unwrap();
    builder.fix_up_func_type(func).unwrap();
    let m = builder.module();
    let params = m.function_params(func).unwrap().collect::<Vec<_>>();
    write!(
        output,
        "\t{}\t{}\t{}\t{}",
        u8::from(m.function_result_type(func).unwrap() == Some(integer)),
        params.len(),
        u8::from(params[0] == Some(integer)),
        u8::from(params[1] == Some(qualified))
    )
    .unwrap();
    builder
        .fix_up_func_type_with_result(func, Some(floating))
        .unwrap();
    builder.fix_up_debug_func_type(func).unwrap();
    let current = debug(builder.module());
    builder.fix_up_debug_func_type(func).unwrap();
    let m = builder.module();
    let inst = m.require(current).unwrap();
    for check in [
        current != old,
        debug(m) == current,
        inst.operand(4) == m.data_type(func).unwrap(),
        m.function_result_type(func).unwrap() == Some(floating),
        inst.operand(5) == Some(parent),
        inst.operand(3) == Some(source),
        m.find_decoration(current, IrOp::KeepAliveDecoration)
            .unwrap()
            .is_some(),
        m.find_decoration(old, IrOp::KeepAliveDecoration)
            .unwrap()
            .is_some(),
    ] {
        write!(output, "\t{}", u8::from(check)).unwrap();
    }
    output.push('\n');
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let pack = builder
        .get_type(IrOp::TypePack, &[Some(integer), Some(floating)])
        .unwrap();
    let empty = builder.get_type(IrOp::TypePack, &[]).unwrap();
    let nested = builder.get_type(IrOp::TypePack, &[Some(pack)]).unwrap();
    let attr = builder.get_attr(IrOp::NoDiffAttr, &[]).unwrap();
    let packed = builder
        .get_func_type(integer, &[empty, pack, nested, integer], Some(attr))
        .unwrap();
    let value = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(value, Some(packed))
        .unwrap();
    let expanded = builder
        .maybe_expand_concrete_func_type_packs(Some(value), packed)
        .unwrap();
    let m = builder.module();
    let params = m
        .function_type_params(expanded)
        .unwrap()
        .collect::<Vec<_>>();
    write!(
        output,
        "packs\t{}\t{}\t{}",
        u8::from(m.require(value).unwrap().full_type() == Some(expanded)),
        u8::from(m.function_type_attribute(expanded).unwrap() == Some(attr)),
        params.len()
    )
    .unwrap();
    for (actual, expected) in params.into_iter().zip([integer, floating, pack, integer]) {
        write!(output, "\t{}", u8::from(actual == Some(expected))).unwrap();
    }
    writeln!(
        output,
        "\t{}",
        u8::from(
            builder
                .maybe_expand_concrete_func_type_packs(None, plain)
                .unwrap()
                == plain
        )
    )
    .unwrap();
    let nullable = builder.get_func_type(None, &[pack], None).unwrap();
    let expanded = builder
        .maybe_expand_concrete_func_type_packs(None, nullable)
        .unwrap();
    builder.fix_up_func_type_with_result(func, None).unwrap();
    builder.fix_up_func_type(func).unwrap();
    let m = builder.module();
    assert!(
        !m.require(func)
            .unwrap()
            .is_value_equal(m.require(value).unwrap())
    );
    writeln!(
        output,
        "nullable\t{}\t{}\t{}",
        u8::from(m.function_result_type(func).unwrap().is_none()),
        m.function_type_params(expanded).unwrap().len(),
        u8::from(m.require(expanded).unwrap().operand(0).is_none())
    )
    .unwrap();
    builder.module_mut().set_full_type(func, None).unwrap();
    builder.fix_up_debug_func_type(func).unwrap();
    let no_type = debug(builder.module());
    builder.fix_up_debug_func_type(func).unwrap();
    let m = builder.module();
    writeln!(
        output,
        "untyped\t{}\t{}",
        u8::from(m.require(no_type).unwrap().operands().nth(4) == Some(None)),
        u8::from(no_type == debug(m))
    )
    .unwrap();
    let qualified = builder.ensure_spec_const_rate(integer).unwrap();
    let size = builder.create_global_param(Some(qualified)).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(size), None)
        .unwrap();
    let dynamic = builder
        .get_array_type_base(IrOp::UnsizedArrayType, integer, None, None)
        .unwrap();
    let m = builder.module();
    writeln!(
        output,
        "sizes\t{}\t{}\t{}",
        m.array_size_value(m.array_element_count(array).unwrap().unwrap())
            .unwrap(),
        m.array_size_value(one).unwrap(),
        u8::from(m.array_element_count(dynamic).unwrap().is_none())
    )
    .unwrap();
    let double = builder.get_type(IrOp::DoubleType, &[]).unwrap();
    for bits in [
        0,
        0x8000000000000000,
        0x7ff0000000000000,
        0xfff0000000000000,
        0x7ff8000000000001,
    ] {
        let literal = builder
            .get_float_value(double, f64::from_bits(bits))
            .unwrap();
        let positive_zero = builder.get_float_value(double, 0.0).unwrap();
        let m = builder.module();
        let literal = m.require(literal).unwrap();
        writeln!(
            output,
            "kind\t{}\t{}\t{}",
            literal.float_kind().unwrap() as u8,
            u8::from(literal.is_finite().unwrap()),
            u8::from(literal.is_value_equal(m.require(positive_zero).unwrap()))
        )
        .unwrap();
    }
    let unsigned = builder.get_type(IrOp::UIntType, &[]).unwrap();
    let other = builder.get_int_value(unsigned, 1).unwrap();
    let null = builder.get_null_pointer_value(Some(integer)).unwrap();
    let pointer = builder.get_ptr_value(integer, 0).unwrap();
    let m = builder.module();
    let one = m.require(one).unwrap();
    let other = m.require(other).unwrap();
    writeln!(
        output,
        "values\t{}\t{}\t{}",
        u8::from(one.is_value_equal(other)),
        u8::from(one.constant_equal(other)),
        u8::from(null == pointer)
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_stripping_options_and_witness_retention() {
    use crate::{
        ir::IrBuilder,
        ir_strip::{
            IrStripOptions, strip_front_end_only_instructions, strip_imported_witness_table,
        },
        ir_strip_debug_info::strip_debug_info,
        ir_strip_legalization_insts::{strip_legalization_only_instructions, unpin_witness_tables},
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-strip")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let one = builder.get_int_value(integer, 1).unwrap();
    let source = builder
        .emit_debug_source(b"strip.slang", b"// test", false)
        .unwrap();
    let unit = builder.emit_debug_compilation_unit(source).unwrap();
    let name = builder.get_string_value(b"entry").unwrap();
    let signature = builder.get_func_type(integer, &[], None).unwrap();
    let debug = builder
        .emit_debug_function(name, one, one, source, signature, Some(unit))
        .unwrap();
    let func = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(func, Some(signature))
        .unwrap();
    for (op, operand) in [
        (IrOp::DebugFuncDecoration, debug),
        (IrOp::HighLevelDeclDecoration, one),
        (IrOp::NameHintDecoration, name),
    ] {
        builder.add_decoration(func, op, &[Some(operand)]).unwrap();
    }
    builder.set_insert_location(InsertLocation::AtEnd(func));
    let block = builder.emit_block().unwrap();
    builder.emit_debug_scope(debug, None).unwrap();
    builder.emit_debug_no_scope().unwrap();
    let result = builder.emit_return_value(Some(one)).unwrap();
    builder
        .add_decoration(result, IrOp::InParamProxyVarDecoration, &[Some(one)])
        .unwrap();
    for (id, line) in [(root, 20), (func, 30), (result, 40)] {
        module
            .set_source_loc(id, SourceLoc::from_raw(line))
            .unwrap();
    }
    fn count(m: &IrModule, parent: InstId, op: IrOp) -> usize {
        m.decorations_and_children(parent)
            .unwrap()
            .filter(|&child| m.require(child).unwrap().op() == op)
            .count()
    }
    strip_front_end_only_instructions(&mut module, IrStripOptions::default()).unwrap();
    let m = &module;
    writeln!(
        output,
        "front\t{}\t{}\t{}\t{}",
        count(m, func, IrOp::HighLevelDeclDecoration),
        count(m, func, IrOp::NameHintDecoration),
        count(m, result, IrOp::InParamProxyVarDecoration),
        m.require(result).unwrap().source_loc.raw()
    )
    .unwrap();
    strip_debug_info(&mut module).unwrap();
    let m = &module;
    writeln!(
        output,
        "debug\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        count(m, func, IrOp::DebugFuncDecoration),
        count(m, block, IrOp::DebugScope),
        count(m, block, IrOp::DebugNoScope),
        count(m, root, IrOp::DebugFunction),
        count(m, root, IrOp::DebugCompilationUnit),
        count(m, root, IrOp::DebugSource),
        count(m, block, IrOp::Return),
        m.require(func).unwrap().source_loc.raw()
    )
    .unwrap();
    strip_front_end_only_instructions(
        &mut module,
        IrStripOptions {
            should_strip_name_hints: true,
            strip_source_locs: true,
        },
    )
    .unwrap();
    let m = &module;
    writeln!(
        output,
        "location\t{}\t{}\t{}\t{}",
        count(m, func, IrOp::NameHintDecoration),
        m.require(root).unwrap().source_loc.raw(),
        m.require(func).unwrap().source_loc.raw(),
        m.require(result).unwrap().source_loc.raw()
    )
    .unwrap();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let key = builder.create_struct_key().unwrap();
    let ordinary = builder.create_struct_type().unwrap();
    let com = builder.create_struct_type().unwrap();
    builder
        .add_decoration(com, IrOp::ComInterfaceDecoration, &[])
        .unwrap();
    let imported = builder
        .create_witness_table(ordinary, Some(integer))
        .unwrap();
    let retained = builder.create_witness_table(com, Some(integer)).unwrap();
    let name = builder.get_string_value(b"_SLimport").unwrap();
    builder
        .add_decoration(imported, IrOp::ImportDecoration, &[Some(name)])
        .unwrap();
    for table in [imported, retained] {
        builder
            .add_decoration(table, IrOp::KeepAliveDecoration, &[])
            .unwrap();
        let extra = builder
            .module_mut()
            .allocate_inst(IrOp::KeepAliveDecoration, 0)
            .unwrap();
        builder
            .module_mut()
            .insert(extra, InsertLocation::AtStart(table))
            .unwrap();
        let pins = count(builder.module(), table, IrOp::KeepAliveDecoration);
        assert_eq!(pins, 2);
        writeln!(output, "pins-before\t{pins}").unwrap();
        builder
            .create_witness_table_entry(Some(table), key, Some(one))
            .unwrap();
        let nested_type = builder.create_struct_type().unwrap();
        let nested = builder
            .create_witness_table(ordinary, Some(nested_type))
            .unwrap();
        builder
            .module_mut()
            .insert(nested, InsertLocation::AtEnd(table))
            .unwrap();
    }
    let result_type = builder.create_struct_type().unwrap();
    let result_table = builder
        .create_witness_table(ordinary, Some(result_type))
        .unwrap();
    let nested_type = builder.create_struct_type().unwrap();
    let nested = builder
        .create_witness_table(ordinary, Some(nested_type))
        .unwrap();
    let associated = builder
        .create_witness_table_entry(Some(result_table), key, Some(nested))
        .unwrap();
    builder
        .module_mut()
        .insert(nested, InsertLocation::AtEnd(result_table))
        .unwrap();
    let outer = builder.emit_generic().unwrap();
    let name = builder.get_string_value(b"_SLgeneric").unwrap();
    builder
        .add_decoration(outer, IrOp::ImportDecoration, &[Some(name)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(outer));
    let outer_block = builder.emit_block().unwrap();
    let inner = builder.create_generic().unwrap();
    builder
        .module_mut()
        .insert(inner, InsertLocation::AtEnd(outer_block))
        .unwrap();
    builder.emit_return_value(Some(inner)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(inner));
    let inner_block = builder.emit_block().unwrap();
    builder
        .module_mut()
        .insert(result_table, InsertLocation::AtEnd(inner_block))
        .unwrap();
    builder.emit_return_value(Some(result_table)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let leaf_type = builder.create_struct_type().unwrap();
    let leaf = builder
        .create_witness_table(ordinary, Some(leaf_type))
        .unwrap();
    builder
        .module_mut()
        .insert(leaf, InsertLocation::AtEnd(nested))
        .unwrap();
    let alias = builder.emit_generic().unwrap();
    let name = builder.get_string_value(b"_SLalias").unwrap();
    builder
        .add_decoration(alias, IrOp::ImportDecoration, &[Some(name)])
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(alias));
    builder.emit_block().unwrap();
    builder.emit_return_value(Some(nested)).unwrap();
    strip_imported_witness_table(&mut module).unwrap();
    writeln!(
        output,
        "alias\t{}\t{}",
        u8::from(module.innermost_generic_return_value(Some(alias)).unwrap() == Some(nested)),
        count(&module, nested, IrOp::WitnessTable)
    )
    .unwrap();
    assert!(output.ends_with("alias\t1\t0\n"));
    let detached = module.require(nested).unwrap();
    writeln!(
        output,
        "associated\t{}\t{}\t{}\t{}",
        u8::from(module.require(associated).unwrap().operand(1) == Some(nested)),
        u8::from(detached.parent().is_none()),
        u8::from(detached.full_type().is_none()),
        u8::from(detached.operands().next() == Some(None))
    )
    .unwrap();
    assert!(output.ends_with("associated\t1\t1\t1\t1\n"));

    writeln!(
        output,
        "generic\t{}\t{}",
        count(&module, result_table, IrOp::WitnessTable),
        count(&module, result_table, IrOp::WitnessTableEntry)
    )
    .unwrap();
    let m = &module;
    writeln!(
        output,
        "import\t{}\t{}\t{}\t{}",
        count(m, imported, IrOp::WitnessTable),
        count(m, imported, IrOp::WitnessTableEntry),
        count(m, retained, IrOp::WitnessTable),
        count(m, imported, IrOp::ImportDecoration)
    )
    .unwrap();
    unpin_witness_tables(&mut module).unwrap();
    let m = &module;
    writeln!(
        output,
        "pins\t{}\t{}",
        count(m, imported, IrOp::KeepAliveDecoration),
        count(m, retained, IrOp::KeepAliveDecoration)
    )
    .unwrap();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let param = builder.create_global_param(Some(integer)).unwrap();
    for _ in 0..2 {
        builder
            .add_decoration(param, IrOp::EntryPointParamDecoration, &[Some(func)])
            .unwrap();
    }
    strip_legalization_only_instructions(&mut module).unwrap();
    let m = &module;
    writeln!(
        output,
        "legal\t{}\t{}\t{}\t{}",
        count(m, param, IrOp::EntryPointParamDecoration),
        u8::from(
            m.require(imported)
                .unwrap()
                .first_decoration_or_child()
                .is_none()
        ),
        count(m, retained, IrOp::WitnessTableEntry),
        count(m, retained, IrOp::WitnessTable)
    )
    .unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_bounds_optional_and_missing_return_diagnostics() {
    use crate::{
        check_out_of_bound_access::check_for_out_of_bound_access,
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_check_optional_none_usage::check_for_optional_none_usage,
        ir_missing_return::check_for_missing_returns,
        type_text_util::{LANGUAGE_VERSION_202C, LANGUAGE_VERSION_2026, compile_target as target},
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-checks")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"checks.slang".to_vec()),
        b"a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |line: u32| view.read().unwrap().range().loc_at(line * 2).unwrap();
    let mut module = IrModule::new();
    let root = module.root();
    let mut builder = IrBuilder::new(&mut module);
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let integer = builder.get_type(IrOp::IntType, &[]).unwrap();
    let optional = builder
        .get_type(IrOp::OptionalType, &[Some(integer)])
        .unwrap();
    let count = builder.get_int_value(integer, 3).unwrap();
    let last = builder.get_int_value(integer, 2).unwrap();
    let negative = builder.get_int_value(integer, -1).unwrap();
    let array = builder
        .get_array_type_base(IrOp::ArrayType, integer, Some(count), None)
        .unwrap();
    let dynamic = builder
        .get_array_type_base(IrOp::UnsizedArrayType, integer, None, None)
        .unwrap();
    let ptr_array = builder.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let ptr_int = builder.get_type(IrOp::PtrType, &[Some(integer)]).unwrap();
    let signature = builder.get_func_type(integer, &[], None).unwrap();
    let func = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(func, Some(signature))
        .unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(func));
    builder.emit_block().unwrap();
    let [base, pointer, other, variable, maybe] = [array, ptr_array, dynamic, integer, optional]
        .map(|ty| builder.emit_param(Some(ty)).unwrap());
    let accesses = [
        builder
            .emit_element_extract_as(Some(integer), base, negative)
            .unwrap(),
        builder
            .emit_element_address_as(ptr_int, pointer, count)
            .unwrap(),
        builder
            .emit_element_extract_as(Some(integer), base, last)
            .unwrap(),
        builder
            .emit_element_extract_as(Some(integer), base, variable)
            .unwrap(),
        builder
            .emit_element_extract_as(Some(integer), other, negative)
            .unwrap(),
    ];
    let nullable = builder
        .emit_inst(IrOp::GetElement, Some(integer), &[Some(base), None])
        .unwrap();
    builder
        .module_mut()
        .set_source_loc(nullable, loc(4))
        .unwrap();
    let none = builder.emit_make_optional_none(optional).unwrap();
    let read = builder.emit_get_optional_value(none).unwrap();
    let unknown = builder.emit_get_optional_value(maybe).unwrap();
    let untyped = builder
        .emit_inst(IrOp::GetOptionalValue, None, &[Some(none)])
        .unwrap();
    builder
        .module_mut()
        .set_source_loc(untyped, loc(2))
        .unwrap();
    let missing = builder.emit_missing_return().unwrap();
    for (line, inst) in accesses
        .into_iter()
        .chain([read, unknown, missing])
        .enumerate()
    {
        builder
            .module_mut()
            .set_source_loc(inst, loc(line as u32))
            .unwrap();
    }
    builder.set_insert_location(InsertLocation::AtEnd(root));
    let generic = builder.emit_generic().unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(generic));
    let body = builder.emit_block().unwrap();
    let inner = builder.create_func().unwrap();
    builder
        .module_mut()
        .set_full_type(inner, Some(signature))
        .unwrap();
    builder
        .module_mut()
        .insert(inner, InsertLocation::AtEnd(body))
        .unwrap();
    builder.emit_return_value(Some(inner)).unwrap();
    builder.set_insert_location(InsertLocation::AtEnd(inner));
    builder.emit_block().unwrap();
    let param = builder.emit_param(Some(array)).unwrap();
    let skipped = builder
        .emit_element_extract_as(Some(integer), param, count)
        .unwrap();
    let none = builder.emit_make_optional_none(optional).unwrap();
    let read = builder.emit_get_optional_value(none).unwrap();
    let missing = builder.emit_missing_return().unwrap();
    for (line, inst) in [(3, skipped), (8, read), (9, missing)] {
        builder
            .module_mut()
            .set_source_loc(inst, loc(line))
            .unwrap();
    }
    let mut output = String::new();
    let mut report = |sink: &DiagnosticSink| {
        writeln!(output, "errors\t{}", sink.error_count()).unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    };
    let mut basic = DiagnosticSink::new(Some(sources.clone()), None);
    check_for_out_of_bound_access(&module, &mut basic).unwrap();
    assert_eq!(basic.error_count(), 2);
    check_for_optional_none_usage(&module, &mut basic).unwrap();
    assert_eq!(basic.error_count(), 5);
    report(&basic);
    for target in [
        target::HLSL,
        target::GLSL,
        target::SPIRV,
        target::SPIRV_ASM,
        target::WGSL,
        target::WGSL_SPIRV,
        target::WGSL_SPIRV_ASM,
    ] {
        for version in [LANGUAGE_VERSION_2026, LANGUAGE_VERSION_202C] {
            for warnings in [false, true] {
                let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
                check_for_missing_returns(&module, &mut sink, version, target, warnings).unwrap();
                report(&sink);
            }
        }
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_validation_and_address_rewriting() {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrDiagnosticError},
        ir_validate::*,
        type_system_shared::AddressSpace,
        type_text_util::compile_target as target,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-validate")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"validate.slang".to_vec()),
        b"a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |line: u32| view.read().unwrap().range().loc_at(2 * line).unwrap();
    let sink = || DiagnosticSink::new(Some(sources.clone()), None);
    let mut output = String::new();
    let mut report = |sink: &DiagnosticSink, valid: bool| {
        writeln!(
            output,
            "result\t{}\t{}",
            u8::from(valid),
            sink.error_count()
        )
        .unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    };
    let mut module = IrModule::new();
    let root = module.root();
    let mut b = IrBuilder::new(&mut module);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[]).unwrap();
    let sampler = b.get_type(IrOp::SamplerStateType, &[]).unwrap();
    let one = b.get_int_value(i, 1).unwrap();
    let two = b.get_int_value(i, 2).unwrap();
    let short = b.get_type(IrOp::Int16Type, &[]).unwrap();
    let boolean = b.get_type(IrOp::BoolType, &[]).unwrap();
    for (line, (ty, count)) in [(i, 0), (short, 2), (boolean, 4), (sampler, 5), (i, -1)]
        .into_iter()
        .enumerate()
    {
        let vector = b.get_vector_type(ty, count).unwrap();
        b.module_mut()
            .set_source_loc(vector, loc(line as u32))
            .unwrap();
    }
    let float = b.get_type(IrOp::FloatType, &[]).unwrap();
    let nullable_vector = b.get_type(IrOp::VectorType, &[None, Some(two)]).unwrap();
    b.module_mut()
        .set_source_loc(nullable_vector, loc(6))
        .unwrap();
    let nullable_ptr = b.get_type(IrOp::PtrType, &[None]).unwrap();
    for ty in [None, Some(nullable_ptr)] {
        let nullable_buffer = b.get_type(IrOp::HLSLStructuredBufferType, &[ty]).unwrap();
        b.create_global_param(Some(nullable_buffer)).unwrap();
    }
    let matrix = b
        .get_type(IrOp::MatrixType, &[float, one, two, one].map(Some))
        .unwrap();
    b.module_mut().set_source_loc(matrix, loc(5)).unwrap();
    let node = b.create_struct_type().unwrap();
    let link = b.get_type(IrOp::PtrType, &[Some(node)]).unwrap();
    for ty in [link, sampler] {
        let key = b.create_struct_key().unwrap();
        b.create_struct_field(Some(node), key, ty).unwrap();
    }
    let buffer = b
        .get_type(IrOp::HLSLStructuredBufferType, &[Some(node)])
        .unwrap();
    let array = b
        .get_array_type_base(IrOp::ArrayType, buffer, Some(two), None)
        .unwrap();
    let pointer = b.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let param = b.create_global_param(Some(pointer)).unwrap();
    b.module_mut().set_source_loc(param, loc(0)).unwrap();
    let container = b.create_struct_type().unwrap();
    let key = b.create_struct_key().unwrap();
    let field = b.create_struct_field(Some(container), key, buffer).unwrap();
    b.module_mut().set_source_loc(field, loc(1)).unwrap();
    let dynamic = b
        .get_array_type_base(IrOp::UnsizedArrayType, i, None, None)
        .unwrap();
    for (ty, line) in [(dynamic, 3), (sampler, 4), (node, 5), (dynamic, 6)] {
        let var = b.create_global_var(ty, None).unwrap();
        b.module_mut().set_source_loc(var, loc(line)).unwrap();
        if line != 6 {
            b.add_decoration(var, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])
                .unwrap();
        }
    }
    let ptr = b.get_type(IrOp::PtrType, &[Some(i)]).unwrap();
    let out = b.get_type(IrOp::OutParamType, &[Some(i)]).unwrap();
    let func = b.create_func().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(func));
    b.emit_block().unwrap();
    let scalar = b.emit_param(Some(i)).unwrap();
    let resource = b.emit_param(Some(buffer)).unwrap();
    b.module_mut().set_source_loc(resource, loc(2)).unwrap();
    let arg = b.emit_param(Some(out)).unwrap();
    let local = b.emit_var(i, None).unwrap();
    let device = b.emit_var(i, Some(AddressSpace::StorageBuffer)).unwrap();
    let handle = b.emit_var(buffer, None).unwrap();
    let op = |b: &mut IrBuilder<'_>, opcode, ty, args: &[InstId], line| {
        let args = args.iter().copied().map(Some).collect::<Vec<_>>();
        let id = b.emit_inst(opcode, ty, &args).unwrap();
        b.module_mut().set_source_loc(id, loc(line)).unwrap();
        id
    };
    let offset = op(&mut b, IrOp::GetOffsetPtr, Some(ptr), &[device, one], 0);
    op(&mut b, IrOp::AtomicLoad, Some(i), &[offset], 0);
    op(&mut b, IrOp::AtomicAdd, Some(i), &[local, one], 1);
    op(&mut b, IrOp::AtomicLoad, Some(i), &[arg], 2);
    let assume = op(&mut b, IrOp::AssumeAddress, Some(ptr), &[local], 3);
    let load = op(&mut b, IrOp::Load, Some(i), &[assume], 4);
    let second = op(&mut b, IrOp::Load, Some(i), &[assume], 4);
    for (arg, line) in [(scalar, 5), (arg, 6), (resource, 7), (handle, 8)] {
        op(&mut b, IrOp::AssumeAddress, Some(ptr), &[arg], line);
    }
    let ret = b.emit_return_value(Some(load)).unwrap();
    for target in [
        target::HLSL,
        target::SPIRV,
        target::WGSL,
        target::WGSL_SPIRV_ASM,
        target::CPP_SOURCE,
        target::METAL,
        target::PTX,
    ] {
        let mut vectors = sink();
        validate_vectors_and_matrices(&module, &mut vectors, target, 8).unwrap();
        assert_eq!(
            vectors.error_count(),
            match target {
                target::HLSL => 4,
                target::WGSL | target::WGSL_SPIRV_ASM => 6,
                _ => 5,
            }
        );
        report(&vectors, true);
        let mut buffers = sink();
        let valid =
            validate_structured_buffer_resource_types(&module, &mut buffers, Some(target)).unwrap();
        assert_eq!(
            buffers.error_count(),
            if matches!(target, target::CPP_SOURCE | target::METAL | target::PTX) {
                0
            } else {
                3
            }
        );
        report(&buffers, valid);
    }
    let mut unbound = sink();
    let valid = validate_structured_buffer_resource_types(&module, &mut unbound, None).unwrap();
    report(&unbound, valid);
    let mut globals = sink();
    let valid = validate_mutable_global_variable_types(&module, &mut globals).unwrap();
    assert_eq!(globals.error_count(), 2);
    report(&globals, valid);
    for skip in [false, true] {
        let mut atomics = sink();
        validate_atomic_operations(&module, skip, &mut atomics).unwrap();
        assert_eq!(atomics.error_count(), if skip { 1 } else { 2 });
        report(&atomics, true);
    }
    let mut addresses = sink();
    validate_and_remove_assume_address(&mut module, true, &mut addresses).unwrap();
    assert_eq!(addresses.error_count(), 2);
    assert!(module.inst(assume).is_none());
    let replaced = [load, second]
        .into_iter()
        .all(|id| module.require(id).unwrap().operand(0) == Some(local));
    assert!(replaced);
    report(&addresses, replaced);
    let mut b = IrBuilder::new(&mut module);
    b.set_insert_location(InsertLocation::Before(load));
    let unchecked = op(&mut b, IrOp::AssumeAddress, Some(ptr), &[local], 9);
    module.set_operand(load, 0, Some(unchecked)).unwrap();
    let mut quiet = sink();
    validate_and_remove_assume_address(&mut module, false, &mut quiet).unwrap();
    assert!(module.inst(unchecked).is_none());
    report(
        &quiet,
        module.require(load).unwrap().operand(0) == Some(local),
    );
    let mut validate = |m: &IrModule, expected: bool| {
        let mut diagnostics = sink();
        let valid = match validate_ir_module(m, &mut diagnostics) {
            Ok(()) => true,
            Err(IrDiagnosticError::Emission(_)) => false,
            Err(error) => panic!("{error:?}"),
        };
        assert_eq!(
            valid,
            expected,
            "{}",
            String::from_utf8_lossy(diagnostics.output())
        );
        report(&diagnostics, valid);
    };
    validate(&module, true);
    module.insert(load, InsertLocation::Before(local)).unwrap();
    validate(&module, false);
    module.insert(load, InsertLocation::Before(ret)).unwrap();
    let mut b = IrBuilder::new(&mut module);
    b.set_insert_location(InsertLocation::Before(load));
    let scope = op(&mut b, IrOp::DebugScope, None, &[i], 9);
    validate(&module, false);
    module.retire_subtree(scope).unwrap();
    module.set_source_loc(scalar, loc(6)).unwrap();
    module.insert(scalar, InsertLocation::Before(load)).unwrap();
    validate(&module, false);
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_reachability_entry_point_references_and_recursion() {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder, ir_call_graph::*, ir_check_recursion::*,
        ir_reachability::ReachabilityContext, type_text_util::compile_target as target,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-flow")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"flow.slang".to_vec()),
        b"a\nb\nc\nd\ne\nf\ng\nh\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |line: u32| view.read().unwrap().range().loc_at(2 * line).unwrap();
    let mut output = String::new();
    let mut module = IrModule::new();
    let root = module.root();
    let mut b = IrBuilder::new(&mut module);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[]).unwrap();
    let v = b.get_type(IrOp::VoidType, &[]).unwrap();
    let one = b.get_int_value(i, 1).unwrap();
    let [direct, outer, inner, linked] = std::array::from_fn(|_| b.create_struct_type().unwrap());
    let name = |b: &mut IrBuilder<'_>, id, text: &[u8]| {
        let hint = b.get_string_value(text).unwrap();
        b.add_decoration(id, IrOp::NameHintDecoration, &[Some(hint)])
            .unwrap();
    };
    name(&mut b, direct, b"Direct");
    name(&mut b, outer, b"Outer");
    name(&mut b, inner, b"Inner");
    let array = b
        .get_array_type_base(IrOp::ArrayType, outer, Some(one), None)
        .unwrap();
    let link = b.get_type(IrOp::PtrType, &[Some(linked)]).unwrap();
    for (line, (owner, ty)) in [
        (direct, direct),
        (direct, direct),
        (outer, inner),
        (inner, array),
        (linked, link),
    ]
    .into_iter()
    .enumerate()
    {
        let key = b.create_struct_key().unwrap();
        let field = b.create_struct_field(Some(owner), key, ty).unwrap();
        b.module_mut()
            .set_source_loc(field, loc(line as u32))
            .unwrap();
    }
    for ty in [direct, outer, inner, linked] {
        write!(
            output,
            "{}",
            u8::from(is_type_recursive(b.module(), ty).unwrap())
        )
        .unwrap();
    }
    assert_eq!(output, "1000");
    output.push('\n');
    let [entry, kernel, helper, other, unused] = std::array::from_fn(|_| b.create_func().unwrap());
    name(&mut b, helper, b"helper");
    name(&mut b, unused, b"unused");
    let main = b.get_string_value(b"main").unwrap();
    let flow = b.get_string_value(b"flow").unwrap();
    b.add_decoration(
        entry,
        IrOp::EntryPointDecoration,
        &[one, main, flow].map(Some),
    )
    .unwrap();
    b.add_decoration(kernel, IrOp::CudaKernelDecoration, &[])
        .unwrap();
    let param = b.create_global_param(Some(i)).unwrap();
    let unreferenced = b.create_global_param(Some(i)).unwrap();
    let storage = b.create_global_var(i, None).unwrap();
    let heap = b.emit_spirv_resource_descriptor_heap().unwrap();
    let samplers = b.emit_spirv_sampler_descriptor_heap().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(entry));
    let [start, head, body, done, dead] = std::array::from_fn(|_| b.emit_block().unwrap());
    b.set_insert_location(InsertLocation::AtEnd(start));
    let first = b.emit_call(Some(v), helper, &[]).unwrap();
    let assembly = b.emit_spirv_asm(Some(v)).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(assembly));
    let reference = b.emit_spirv_asm_operand_inst(samplers).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(start));
    b.emit_branch(head, &[]).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(head));
    b.emit_conditional_branch(one, body, done).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(body));
    let back = b.emit_branch(head, &[]).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(done));
    let last = b.emit_return().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(dead));
    b.emit_branch(dead, &[]).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(kernel));
    let outside = b.emit_block().unwrap();
    b.emit_call(Some(v), helper, &[]).unwrap();
    b.emit_return().unwrap();
    for (func, callee, line) in [(helper, helper, 6), (other, helper, 5), (unused, unused, 7)] {
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block().unwrap();
        if func == helper {
            b.emit_call(Some(v), other, &[param, storage, heap].map(Some))
                .unwrap();
        }
        let call = b.emit_call(Some(v), callee, &[]).unwrap();
        b.module_mut().set_source_loc(call, loc(line)).unwrap();
        b.emit_return().unwrap();
    }
    let reach = ReachabilityContext::new(&module, entry).unwrap();
    let blocks = [
        Some(start),
        Some(head),
        Some(body),
        Some(done),
        Some(dead),
        Some(outside),
        None,
    ];
    for from in blocks {
        for to in blocks {
            write!(output, "{}", u8::from(reach.is_block_reachable(from, to))).unwrap();
        }
        output.push('\n');
    }
    let insts = [first, assembly, reference, back, last];
    for from in insts {
        for to in insts {
            write!(
                output,
                "{}",
                u8::from(reach.is_inst_reachable(&module, from, to).unwrap())
            )
            .unwrap();
        }
        output.push('\n');
    }
    let mut graph = EntryPointReferenceGraph::default();
    graph.entry(entry).or_default().insert(kernel);
    build_entry_point_reference_graph(&mut graph, &module).unwrap();
    build_entry_point_reference_graph(&mut graph, &module).unwrap();
    for node in [
        entry,
        kernel,
        helper,
        other,
        unused,
        param,
        unreferenced,
        storage,
        heap,
        samplers,
        assembly,
        reference,
    ] {
        let callers = get_referencing_entry_points(&graph, node);
        writeln!(
            output,
            "{}{}{}{}",
            u8::from(callers.is_some()),
            callers.map_or(0, |set| set.len()),
            u8::from(callers.is_some_and(|s| s.contains(&entry))),
            u8::from(callers.is_some_and(|s| s.contains(&kernel)))
        )
        .unwrap();
    }
    let mut report = |sink: &DiagnosticSink| {
        writeln!(output, "errors\t{}", sink.error_count()).unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    };
    let mut types = DiagnosticSink::new(Some(sources.clone()), None);
    check_for_recursive_types(&module, &mut types).unwrap();
    assert_eq!(types.error_count(), 2);
    report(&types);
    for target in [target::SPIRV, target::CPP_SOURCE] {
        let mut funcs = DiagnosticSink::new(Some(sources.clone()), None);
        check_for_recursive_functions(&module, target, &mut funcs).unwrap();
        assert_eq!(
            funcs.error_count(),
            if target == target::SPIRV { 3 } else { 0 }
        );
        report(&funcs);
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_matrix_layout_type_hints_and_struct_rewrites() {
    use crate::{
        compiler_options::{CompilerOptionSet, MATRIX_LAYOUT_COLUMN_MAJOR, MATRIX_LAYOUT_UNKNOWN},
        ir::IrBuilder,
        ir_legalize_uniform_buffer_load::legalize_uniform_buffer_load,
        ir_specialize_matrix_layout::specialize_matrix_layout,
        ir_strip_default_construct::remove_raw_default_constructors,
        ir_user_type_hint::add_user_type_hint_decorations,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-layout")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    fn row(output: &mut String, label: &str, fields: &[bool]) {
        write!(output, "{label}\t").unwrap();
        for &field in fields {
            write!(output, "{}", u8::from(field)).unwrap();
        }
        output.push('\n');
    }
    let mut output = String::new();
    for mode in [MATRIX_LAYOUT_UNKNOWN, MATRIX_LAYOUT_COLUMN_MAJOR] {
        let mut options = CompilerOptionSet::default();
        options.set_matrix_layout_mode(mode);
        let mut module = IrModule::new();
        let root = module.root();
        let mut b = IrBuilder::new(&mut module);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[]).unwrap();
        let u = b.get_type(IrOp::UIntType, &[]).unwrap();
        let unknown = b.get_int_value(u, 0).unwrap();
        let value = b
            .get_int_value(u, i64::from(options.matrix_layout_mode()))
            .unwrap();
        let two = b.get_int_value(i, 2).unwrap();
        let generic = b.emit_generic().unwrap();
        b.set_insert_location(InsertLocation::AtEnd(generic));
        let block = b.emit_block().unwrap();
        let rows = b.emit_param(Some(i)).unwrap();
        b.emit_param(Some(u)).unwrap();
        let mat = b
            .get_type(IrOp::MatrixType, &[i, rows, two, unknown].map(Some))
            .unwrap();
        let explicit = b
            .get_type(IrOp::MatrixType, &[i, rows, two, value].map(Some))
            .unwrap();
        let ret = b.emit_return_value(Some(mat)).unwrap();
        b.set_insert_location(InsertLocation::AtEnd(root));
        let kind = b.get_type(IrOp::TypeKind, &[]).unwrap();
        let spec = b
            .emit_specialize(Some(kind), generic, &[Some(two), Some(unknown)])
            .unwrap();
        let func = b.create_func().unwrap();
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block().unwrap();
        let user = b.emit_return_value(Some(unknown)).unwrap();
        specialize_matrix_layout(&mut module, &options).unwrap();
        row(
            &mut output,
            "matrix",
            &[
                module.require(explicit).unwrap().parent() == Some(block),
                module.require(ret).unwrap().operand(0) == Some(explicit),
                module.require(spec).unwrap().operand(1) == Some(two),
                module.require(spec).unwrap().operand(2) == Some(value),
                module.require(user).unwrap().operand(0) == Some(unknown),
            ],
        );
        assert!(output.ends_with("matrix\t11111\n"));
    }
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[]).unwrap();
    let f = b.get_type(IrOp::FloatType, &[]).unwrap();
    let record = b.create_struct_type().unwrap();
    let name = b.get_string_value(b"Record").unwrap();
    b.add_decoration(record, IrOp::NameHintDecoration, &[Some(name)])
        .unwrap();
    let a = b.create_struct_key().unwrap();
    let z = b.create_struct_key().unwrap();
    b.create_struct_field(Some(record), a, i).unwrap();
    b.create_struct_field(Some(record), z, f).unwrap();
    let buffer_ty = b
        .get_type(IrOp::ConstantBufferType, &[Some(record)])
        .unwrap();
    let buffer = b.create_global_param(Some(buffer_ty)).unwrap();
    let scalar_ty = b.get_type(IrOp::ConstantBufferType, &[Some(i)]).unwrap();
    let scalar = b.create_global_param(Some(scalar_ty)).unwrap();
    let named = b.create_global_param(Some(record)).unwrap();
    let vector_ty = b.get_vector_type(f, 3).unwrap();
    let vector = b.create_global_param(Some(vector_ty)).unwrap();
    add_user_type_hint_decorations(&mut m).unwrap();
    add_user_type_hint_decorations(&mut m).unwrap();
    for param in [buffer, scalar, named, vector] {
        for d in m.decorations(param).unwrap() {
            let d = m.require(d).unwrap();
            if d.op() != IrOp::UserTypeNameDecoration {
                continue;
            }
            let name = m.string_value(d.required_operand(0).unwrap()).unwrap();
            write!(output, "{}\t", std::str::from_utf8(name).unwrap()).unwrap();
        }
        output.push('\n');
    }
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let func = b.create_func().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(func));
    let block = b.emit_block().unwrap();
    let slot = b.emit_var(record, None).unwrap();
    let first = b.emit_default_construct_raw(record).unwrap();
    b.emit_store(slot, first).unwrap();
    b.emit_store(slot, first).unwrap();
    let unused = b.emit_default_construct_raw(i).unwrap();
    let mixed = b.emit_default_construct_raw(record).unwrap();
    let store = b.emit_store(slot, mixed).unwrap();
    let ordinary = b.emit_default_construct_raw(i).unwrap();
    let load = b.emit_load_as(Some(record), buffer).unwrap();
    let scalar_load = b.emit_load_as(Some(i), scalar).unwrap();
    let void = b.get_type(IrOp::VoidType, &[]).unwrap();
    let call = b
        .emit_call(
            Some(void),
            func,
            &[mixed, ordinary, load, scalar_load].map(Some),
        )
        .unwrap();
    let ret = b.emit_return_value(Some(load)).unwrap();
    remove_raw_default_constructors(&mut m).unwrap();
    assert!(m.inst(first).is_none() && m.inst(unused).is_none());
    legalize_uniform_buffer_load(&mut m).unwrap();
    let inst = |id| m.require(id).unwrap();
    let arg = |id, n| inst(id).required_operand(n).unwrap();
    let made = arg(call, 3);
    row(
        &mut output,
        "construct",
        &[
            inst(mixed).parent() == Some(block),
            inst(mixed).first_use().is_none(),
            arg(call, 1) == arg(store, 1),
            inst(arg(call, 1)).op() == IrOp::MakeStruct,
            arg(call, 2) == ordinary,
        ],
    );
    row(
        &mut output,
        "load",
        &[
            inst(made).op() == IrOp::MakeStruct,
            inst(made).full_type() == Some(record),
            arg(ret, 0) == made,
            inst(load).parent() == Some(block),
            inst(load).first_use().is_none(),
            arg(call, 4) == scalar_load,
        ],
    );
    assert_eq!(inst(made).operand_count(), 2);
    for (index, (key, ty)) in [(a, i), (z, f)].into_iter().enumerate() {
        let field = arg(made, index);
        let addr = arg(field, 0);
        row(
            &mut output,
            "field",
            &[
                inst(field).op() == IrOp::Load,
                inst(field).full_type() == Some(ty),
                inst(addr).op() == IrOp::FieldAddress,
                arg(addr, 0) == buffer,
                arg(addr, 1) == key,
            ],
        );
    }
    for child in m.children(block).unwrap() {
        write!(output, "{} ", inst(child).op().raw()).unwrap();
    }
    output.push('\n');
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ir_layout_caches_offsets_and_shift_diagnostics() {
    use crate::{
        capability::CapabilityName,
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, TypeLayoutRuleName as Rule},
        ir_layout::*,
        ir_operator_shift_overflow::check_for_operator_shift_overflow,
        type_text_util::compile_target as target,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-size")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let rules = [
        Rule::Natural,
        Rule::Std430,
        Rule::Std140,
        Rule::D3DConstantBuffer,
        Rule::MetalParameterBlock,
        Rule::C,
        Rule::CUDA,
        Rule::LLVM,
    ];
    for rule in rules {
        let op = get_op_from_type_layout_rule_name(rule);
        let back = get_type_layout_rule_name_from_op(op, Rule::LLVM).unwrap();
        assert_eq!(rule, back);
        writeln!(output, "{}\t{}", op.raw(), back as i32).unwrap();
    }
    for scenario in 0..3 {
        let mut options = CompilerOptionSet::default();
        if scenario == 1 {
            options.add_capability_atom(CapabilityName::lookup(b"spvBindlessTextureNV"));
        }
        let target = Some(LayoutTarget::new(
            if scenario == 2 {
                target::CPP_SOURCE
            } else {
                target::SPIRV
            },
            &options,
        ));
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let [i, f, boolean, byte, half] = [
            IrOp::IntType,
            IrOp::FloatType,
            IrOp::BoolType,
            IrOp::UInt8Type,
            IrOp::HalfType,
        ]
        .map(|op| b.get_type(op, &[]).unwrap());
        let [zero, one, two, three] = [0, 1, 2, 3].map(|n| b.get_int_value(i, n).unwrap());
        let vector = b.get_vector_type(f, 3).unwrap();
        let packed = b
            .get_type(IrOp::MetalPackedVectorType, &[f, three].map(Some))
            .unwrap();
        let [row, col] = [one, two].map(|mode| {
            b.get_type(IrOp::MatrixType, &[f, two, three, mode].map(Some))
                .unwrap()
        });
        let null_empty = b
            .get_array_type_base(IrOp::ArrayType, None, Some(zero), None)
            .unwrap();
        let [array, empty] = [two, zero].map(|len| {
            b.get_array_type_base(IrOp::ArrayType, vector, Some(len), None)
                .unwrap()
        });
        let tail = b
            .get_array_type_base(IrOp::UnsizedArrayType, half, None, None)
            .unwrap();
        let record = b.create_struct_type().unwrap();
        let mut fields = Vec::new();
        for member in [byte, boolean, vector, half, array, byte, tail] {
            let key = b.create_struct_key().unwrap();
            if fields.len() == 5 {
                let offset = b.get_int_value(i, 97).unwrap();
                b.add_decoration(key, IrOp::VkStructOffsetDecoration, &[Some(offset)])
                    .unwrap();
            }
            fields.push(b.create_struct_field(Some(record), key, member).unwrap());
        }
        let tuple = b
            .get_type(IrOp::TupleType, &[byte, vector, boolean, half].map(Some))
            .unwrap();
        let sampler = b.get_type(IrOp::SamplerStateType, &[]).unwrap();
        let structured = b
            .get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])
            .unwrap();
        let descriptor = b
            .get_type(IrOp::DescriptorHandleType, &[Some(sampler)])
            .unwrap();
        let recursive = b.create_struct_type().unwrap();
        let key = b.create_struct_key().unwrap();
        b.create_struct_field(Some(recursive), key, recursive)
            .unwrap();
        let nested = b.create_struct_type().unwrap();
        let key = b.create_struct_key().unwrap();
        b.create_struct_field(Some(nested), key, recursive).unwrap();
        let dynamic = b.create_global_param(Some(i)).unwrap();
        let unknown = b
            .get_type(IrOp::VectorType, &[f, dynamic].map(Some))
            .unwrap();
        let types = [
            byte,
            boolean,
            half,
            vector,
            packed,
            row,
            col,
            array,
            empty,
            null_empty,
            tail,
            record,
            tuple,
            b.get_type(IrOp::AtomicType, &[Some(i)]).unwrap(),
            b.create_enum_type(half).unwrap(),
            b.get_type(IrOp::AnyValueType, &[Some(three)]).unwrap(),
            b.create_interface_type(&[]).unwrap(),
            b.get_type(IrOp::RTTIHandleType, &[]).unwrap(),
            b.get_type(IrOp::PtrType, &[Some(i)]).unwrap(),
            b.get_type(IrOp::HLSLUnsizedStructuredBufferType, &[Some(i)])
                .unwrap(),
            structured,
            sampler,
            descriptor,
            unknown,
            recursive,
            b.get_array_type_base(IrOp::UnsizedArrayType, recursive, None, None)
                .unwrap(),
            b.get_array_type_base(IrOp::UnsizedArrayType, nested, None, None)
                .unwrap(),
        ];
        for rule in rules {
            let rules = TypeLayoutRules::get(rule).unwrap();
            write!(output, "offsets\t{}", rules.rule_name as i32).unwrap();
            for &field in &fields {
                let offset = get_offset(&mut m, target, rules, field).unwrap();
                write!(output, "\t{offset}").unwrap();
            }
            output.push('\n');
            for ty in types {
                match get_size_and_alignment(&mut m, target, rules, ty) {
                    Ok(layout) if layout.size == SizeAndAlignment::INDETERMINATE_SIZE => {
                        writeln!(output, "unsized\t{}", layout.alignment).unwrap()
                    }
                    Ok(layout) => writeln!(
                        output,
                        "{}\t{}\t{}",
                        layout.size,
                        layout.alignment,
                        layout.stride()
                    )
                    .unwrap(),
                    Err(LayoutError::RecursiveType) => output.push_str("recursive\n"),
                    Err(LayoutError::Indeterminate | LayoutError::Unavailable) => {
                        output.push_str("unknown\n")
                    }
                    Err(error) => panic!("{error:?}"),
                }
            }
        }
        let count = |id, op| {
            m.decorations(id)
                .unwrap()
                .filter(|&d| m.require(d).unwrap().op() == op)
                .count()
        };
        writeln!(
            output,
            "cache\t{}\t{}\t{}",
            count(record, IrOp::SizeAndAlignmentDecoration),
            count(fields[1], IrOp::OffsetDecoration),
            count(unknown, IrOp::SizeAndAlignmentDecoration)
        )
        .unwrap();
        assert!(output.ends_with("cache\t7\t7\t0\n"));
        if scenario != 0 {
            continue;
        }
        let sources = SourceManager::default();
        let file = sources.create_source_file_with_string(
            PathInfo::from_string(b"shift.slang".to_vec()),
            b"a\nb\nc\nd\ne\nf\n",
        );
        let view = sources.create_source_view(file, None, SourceLoc::default());
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let small_vec = b.get_vector_type(byte, 3).unwrap();
        let wide_vec = b.get_vector_type(i, 3).unwrap();
        let mat = b
            .get_type(IrOp::MatrixType, &[byte, two, three, two].map(Some))
            .unwrap();
        let func = b.create_func().unwrap();
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block().unwrap();
        let [small, wide, small_vec, wide_vec, mat] =
            [byte, i, small_vec, wide_vec, mat].map(|ty| b.emit_param(Some(ty)).unwrap());
        let string = b.get_type(IrOp::StringType, &[]).unwrap();
        let unavailable = b.emit_param(Some(string)).unwrap();
        let [seven, eight, nine, limit] = [7, 8, 9, 32].map(|n| b.get_int_value(i, n).unwrap());
        for (line, (lhs, rhs)) in [
            (small, seven),
            (small, eight),
            (small_vec, wide_vec),
            (mat, nine),
            (wide, small),
            (wide, limit),
        ]
        .into_iter()
        .enumerate()
        {
            let ty = b.module().data_type(lhs).unwrap();
            let shift = b.emit_inst(IrOp::Lsh, ty, &[lhs, rhs].map(Some)).unwrap();
            let loc = view
                .read()
                .unwrap()
                .range()
                .loc_at(2 * line as u32)
                .unwrap();
            b.module_mut().set_source_loc(shift, loc).unwrap();
        }
        for lhs in [wide, unavailable] {
            b.emit_inst(IrOp::Lsh, None, &[Some(lhs), None]).unwrap();
        }
        b.emit_return().unwrap();
        let mut sink = DiagnosticSink::new(Some(sources), None);
        check_for_operator_shift_overflow(&mut m, &mut sink).unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_parameter_checks_entry_points_and_existential_marks() {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError, LayoutResourceKind},
        ir_call_graph::{EntryPointReferenceGraph, build_entry_point_reference_graph},
        ir_check_push_constant_blocks::*,
        ir_check_shader_parameter_type::check_for_invalid_shader_parameter_type,
        ir_check_specialize_generic_with_existential::add_decorations_for_generics_specialized_with_existentials,
        ir_entry_point_pass::{EntryPointInfo, PerEntryPointPass},
        type_text_util::compile_target as target,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-params")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"params.slang".to_vec()),
        b"a\nb\nc\nd\ne\nf\ng\nh\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n: u32| view.read().unwrap().range().loc_at(2 * n).unwrap();
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[]).unwrap();
    let one = b.get_int_value(i, 1).unwrap();
    let v = b.get_type(IrOp::VoidType, &[]).unwrap();
    let sampler = b.get_type(IrOp::SamplerStateType, &[]).unwrap();
    let fields = |b: &mut IrBuilder<'_>, owner, tys: [InstId; 2]| {
        for ty in tys {
            let key = b.create_struct_key().unwrap();
            b.create_struct_field(Some(owner), key, ty).unwrap();
        }
    };
    let inner = b.create_struct_type().unwrap();
    fields(&mut b, inner, [inner, sampler]);
    let buffer = b
        .get_type(IrOp::ConstantBufferType, &[Some(inner)])
        .unwrap();
    let bad = b
        .get_type(IrOp::ParameterBlockType, &[Some(buffer)])
        .unwrap();
    b.module_mut().set_source_loc(bad, loc(0)).unwrap();
    let user = b.create_global_param(Some(bad)).unwrap();
    b.module_mut().set_source_loc(user, loc(1)).unwrap();
    b.create_global_param(Some(bad)).unwrap();
    let both = b.create_struct_type().unwrap();
    let input = b
        .get_type(IrOp::SubpassInputType, &[i, one].map(Some))
        .unwrap();
    fields(&mut b, both, [buffer, input]);
    let invalid = b.get_type(IrOp::ParameterBlockType, &[Some(both)]).unwrap();
    b.module_mut().set_source_loc(invalid, loc(2)).unwrap();
    let array = b
        .get_array_type_base(IrOp::ArrayType, input, Some(one), None)
        .unwrap();
    let valid = b.get_type(IrOp::ConstantBufferType, &[Some(i)]).unwrap();
    for ty in [array, valid] {
        b.get_type(IrOp::ParameterBlockType, &[Some(ty)]).unwrap();
    }
    for target in [
        target::SPIRV,
        target::METAL,
        target::METAL_LIB,
        target::METAL_LIB_ASM,
    ] {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        check_for_invalid_shader_parameter_type(b.module(), target, &mut sink).unwrap();
        assert_eq!(
            sink.error_count(),
            if target == target::SPIRV { 0 } else { 2 }
        );
        writeln!(output, "metal\t{}", sink.error_count()).unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    }
    let name = |b: &mut IrBuilder<'_>, id, text: &[u8]| {
        let hint = b.get_string_value(text).unwrap();
        b.add_decoration(id, IrOp::NameHintDecoration, &[Some(hint)])
            .unwrap();
        hint
    };
    let uniforms = b.create_struct_type().unwrap();
    for text in [b"k".as_slice(), b"scale"] {
        let key = b.create_struct_key().unwrap();
        name(&mut b, key, text);
        b.create_struct_field(Some(uniforms), key, i).unwrap();
    }
    let key_only = b.create_struct_key().unwrap();
    name(&mut b, key_only, b"bias");
    b.set_insert_location(InsertLocation::AtEnd(uniforms));
    b.emit_inst(IrOp::StructField, None, &[Some(key_only)])
        .unwrap();
    b.set_insert_location(InsertLocation::AtEnd(root));
    let pc = b.create_global_param(Some(i)).unwrap();
    name(&mut b, pc, b"push");
    let cb = b
        .get_type(IrOp::ConstantBufferType, &[Some(uniforms)])
        .unwrap();
    let own = b.create_global_param(Some(cb)).unwrap();
    let pointer = b.get_type(IrOp::PtrType, &[Some(uniforms)]).unwrap();
    let ptr = b.create_global_param(Some(pointer)).unwrap();
    let ignored = b.create_global_param(Some(i)).unwrap();
    for (id, line) in [(pc, 3), (own, 4), (ptr, 5)] {
        b.module_mut().set_source_loc(id, loc(line)).unwrap();
    }
    let plain = b.get_type_layout(IrOp::TypeLayoutBase, &[]).unwrap();
    let offset = b
        .get_var_offset_attr(LayoutResourceKind::PushConstantBuffer, 0, 0)
        .unwrap();
    let bound = b.get_var_layout(&[plain, offset].map(Some)).unwrap();
    let unbound = b.get_var_layout(&[Some(plain)]).unwrap();
    let group = b
        .get_type_layout(
            IrOp::ParameterGroupTypeLayout,
            &[bound, unbound, plain].map(Some),
        )
        .unwrap();
    let wrapped = b
        .get_type_layout(IrOp::ArrayTypeLayout, &[Some(group)])
        .unwrap();
    let outer = b.get_var_layout(&[Some(wrapped)]).unwrap();
    for (param, layout) in [(pc, bound), (own, outer), (ptr, bound)] {
        b.add_layout_decoration(param, Some(layout)).unwrap();
    }
    for param in [pc, own, ptr, ignored] {
        write!(
            output,
            "{}",
            u8::from(is_push_constant_block_by_layout(b.module(), param).unwrap())
        )
        .unwrap();
    }
    assert!(output.ends_with("1110"));
    output.push('\n');
    let [helper, main, alt, solo, kernel] = std::array::from_fn(|_| b.create_func().unwrap());
    b.add_decoration(kernel, IrOp::CudaKernelDecoration, &[])
        .unwrap();
    let file_name = b.get_string_value(b"params").unwrap();
    for (func, text, line) in [
        (main, b"main".as_slice(), 4),
        (alt, b"alt", 5),
        (solo, b"solo", 6),
    ] {
        let hint = name(&mut b, func, text);
        b.add_decoration(
            func,
            IrOp::EntryPointDecoration,
            &[one, hint, file_name].map(Some),
        )
        .unwrap();
        b.module_mut().set_source_loc(func, loc(line)).unwrap();
    }
    struct Visit<'a>(&'a mut String);
    impl PerEntryPointPass for Visit<'_> {
        fn process_entry_point_impl(
            &mut self,
            m: &mut IrModule,
            info: EntryPointInfo,
        ) -> Result<(), IrError> {
            let delta =
                m.require(info.func)?.source_loc.raw() - m.require(m.root())?.source_loc.raw();
            writeln!(
                self.0,
                "{delta}\t{}",
                u8::from(m.require(info.decoration)?.parent() == Some(info.func))
            )
            .unwrap();
            Ok(())
        }
    }
    b.module_mut().set_source_loc(root, loc(0)).unwrap();
    Visit(&mut output).process_module(b.module_mut()).unwrap();
    for func in [main, alt, solo, kernel] {
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block().unwrap();
        let args = [pc, if func == alt { ptr } else { own }, ignored].map(Some);
        b.emit_call(Some(v), helper, &args[..if func == solo { 1 } else { 3 }])
            .unwrap();
        b.emit_return().unwrap();
    }
    let mut graph = EntryPointReferenceGraph::new();
    build_entry_point_reference_graph(&mut graph, b.module()).unwrap();
    let mut sink = DiagnosticSink::new(Some(sources), None);
    check_for_multiple_push_constant_blocks_per_entry_point(
        b.module(),
        &graph,
        is_push_constant_block_by_layout,
        &mut sink,
    )
    .unwrap();
    assert_eq!(sink.error_count(), 2);
    output.push_str(std::str::from_utf8(sink.output()).unwrap());
    b.set_insert_location(InsertLocation::AtEnd(root));
    let iface = b.create_interface_type(&[]).unwrap();
    let key = b.create_struct_key().unwrap();
    b.set_insert_location(InsertLocation::AtEnd(helper));
    let block = b.emit_block().unwrap();
    let mut raw = |op, args: &[InstId]| {
        let id = m.allocate_inst(op, args.len() as u32).unwrap();
        m.insert(id, InsertLocation::AtEnd(block)).unwrap();
        m.set_full_type(id, None).unwrap();
        for (n, &value) in args.iter().enumerate() {
            m.init_use(
                UseId {
                    user: id,
                    slot: UseSlot::Operand(n as u32),
                },
                Some(value),
            )
            .unwrap();
        }
        id
    };
    let direct = raw(IrOp::Specialize, &[main, i, iface, iface]);
    raw(IrOp::Call, &[direct]);
    raw(IrOp::Call, &[direct]);
    let mut chain = iface;
    for n in 0..16 {
        chain = if n % 2 == 1 {
            raw(IrOp::LookupWitnessMethod, &[chain, key])
        } else {
            raw(IrOp::BuiltinCast, &[chain])
        };
    }
    let depth16 = raw(IrOp::Specialize, &[main, chain]);
    let deeper = raw(IrOp::BuiltinCast, &[chain]);
    let depth17 = raw(IrOp::Specialize, &[main, deeper]);
    let mut specs = vec![direct, depth16, depth17];
    for (op, args) in [
        (IrOp::TypeEqualityWitness, &[iface, iface][..]),
        (IrOp::TypeEqualityWitness, &[i, iface]),
        (IrOp::ExtractExistentialType, &[pc]),
        (IrOp::ExtractExistentialWitnessTable, &[pc]),
        (IrOp::MakeExistential, &[pc, iface]),
    ] {
        let arg = raw(op, args);
        specs.push(raw(IrOp::Specialize, &[main, arg]));
    }
    add_decorations_for_generics_specialized_with_existentials(&mut m, &mut sink).unwrap();
    for id in specs {
        let count = m
            .decorations(id)
            .unwrap()
            .filter(|&d| {
                m.require(d).unwrap().op() == IrOp::DisallowSpecializationWithExistentialsDecoration
            })
            .count();
        write!(output, "{count}").unwrap();
    }
    assert!(output.ends_with("31010111"));
    output.push('\n');
    #[derive(Default)]
    struct Mutate {
        added: Option<InstId>,
        visits: usize,
    }
    impl PerEntryPointPass for Mutate {
        fn process_entry_point_impl(
            &mut self,
            m: &mut IrModule,
            info: EntryPointInfo,
        ) -> Result<(), IrError> {
            self.visits += 1;
            if self.added.is_none() {
                let args = m.require(info.decoration)?.operands().collect::<Vec<_>>();
                let mut b = IrBuilder::new(m);
                b.set_insert_location(InsertLocation::After(info.func));
                let added = b.create_func()?;
                b.add_decoration(added, IrOp::EntryPointDecoration, &args)?;
                self.added = Some(added);
            } else if self.added == Some(info.func) {
                m.retire_subtree(info.func)?;
            }
            Ok(())
        }
    }
    let mut mutate = Mutate::default();
    mutate.process_module(&mut m).unwrap();
    assert_eq!(mutate.visits, 2);
    writeln!(output, "mutate\t{}", mutate.visits).unwrap();
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_entry_casts_varying_resolution_and_mesh_outputs() {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_entry_point_raw_ptr_params::convert_entry_point_ptr_params_to_raw_ptrs,
        ir_legalize_mesh_outputs::legalize_mesh_output_types,
        ir_mesh_output_reads::check_for_mesh_output_reads,
        ir_resolve_varying_input_ref::resolve_varying_input_ref,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-outputs")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    fn row(output: &mut String, label: &str, items: &[bool]) {
        write!(output, "{label}\t").unwrap();
        for &item in items {
            write!(output, "{}", u8::from(item)).unwrap();
        }
        output.push('\n');
        assert!(items.iter().all(|&x| x), "{output}");
    }
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[]).unwrap();
    let v = b.get_type(IrOp::VoidType, &[]).unwrap();
    let one = b.get_int_value(i, 1).unwrap();
    let count = b.get_int_value(i, 4).unwrap();
    let ptr = b.get_type(IrOp::PtrType, &[Some(i)]).unwrap();
    let buffer = b.get_type(IrOp::ConstantBufferType, &[Some(i)]).unwrap();
    let array = b
        .get_array_type_base(IrOp::ArrayType, i, Some(count), None)
        .unwrap();
    let array_ptr = b.get_type(IrOp::PtrType, &[Some(array)]).unwrap();
    let record = b.create_struct_type().unwrap();
    let key = b.create_struct_key().unwrap();
    b.create_struct_field(Some(record), key, array).unwrap();
    let record_ptr = b.get_type(IrOp::PtrType, &[Some(record)]).unwrap();
    let global = b.create_global_param(Some(record_ptr)).unwrap();
    let [entry, decl, clone] = std::array::from_fn(|_| b.create_func().unwrap());
    let rate = b.get_type(IrOp::GroupSharedRate, &[]).unwrap();
    let rated = b.get_rate_qualified_type(rate, ptr).unwrap();
    let original = b.get_func_type(v, &[ptr, i, buffer, rated], None).unwrap();
    let name = b.get_string_value(b"entry").unwrap();
    let file = b.get_string_value(b"outputs").unwrap();
    for func in [entry, decl] {
        b.set_data_type(func, original).unwrap();
        b.add_decoration(
            func,
            IrOp::EntryPointDecoration,
            &[one, name, file].map(Some),
        )
        .unwrap();
    }
    b.set_insert_location(InsertLocation::AtEnd(entry));
    let first = b.emit_block().unwrap();
    let [address, value, cb, unused] =
        [ptr, i, buffer, rated].map(|ty| b.emit_param(Some(ty)).unwrap());
    let store = b.emit_store(address, value).unwrap();
    let cb_load = b.emit_load_as(Some(i), cb).unwrap();
    let ptr_load = b.emit_load_as(Some(i), address).unwrap();
    b.emit_return().unwrap();
    convert_entry_point_ptr_params_to_raw_ptrs(b.module_mut()).unwrap();
    let raw = b.get_type(IrOp::RawPointerType, &[]).unwrap();
    let rated_raw = b.get_rate_qualified_type(rate, raw).unwrap();
    let changed = b.get_func_type(v, &[raw, i, raw, rated_raw], None).unwrap();
    let inst = |id| b.module().require(id).unwrap();
    let cast = inst(store).required_operand(0).unwrap();
    let cb_cast = inst(cb_load).required_operand(0).unwrap();
    let last_cast = inst(cb_cast).next().unwrap();
    row(
        &mut output,
        "cast",
        &[
            inst(entry).full_type() == Some(changed),
            inst(unused).full_type() == Some(rated_raw),
            b.module().rate(unused).unwrap() == Some(rate),
            inst(decl).full_type() == Some(original),
            b.module().first_ordinary_inst(first).unwrap() == Some(cast),
            inst(cast).op() == IrOp::BitCast,
            inst(cast).operand(0) == Some(address),
            inst(cast).full_type() == Some(ptr),
            inst(ptr_load).operand(0) == Some(cast),
            inst(cast).next() == Some(cb_cast),
            inst(cb_cast).operand(0) == Some(cb),
            inst(cb_cast).full_type() == Some(buffer),
            inst(last_cast).operand(0) == Some(unused),
            inst(last_cast).next() == Some(store),
        ],
    );
    b.set_insert_location(InsertLocation::AtEnd(clone));
    b.emit_block().unwrap();
    let input = b.emit_param(Some(record_ptr)).unwrap();
    let [local, duplicate, unknown] = std::array::from_fn(|_| b.emit_var(record, None).unwrap());
    let init = b.emit_load_as(Some(record), global).unwrap();
    for slot in [local, duplicate, duplicate] {
        b.emit_store(slot, init).unwrap();
    }
    let project = |b: &mut IrBuilder<'_>, base| {
        let field = b.emit_field_address_as(array_ptr, base, key).unwrap();
        b.emit_element_address_as(ptr, field, one).unwrap()
    };
    let resolve = |b: &mut IrBuilder<'_>, base| {
        let reference = b
            .emit_inst(IrOp::ResolveVaryingInputRef, Some(ptr), &[Some(base)])
            .unwrap();
        b.emit_load_as(Some(i), reference).unwrap()
    };
    let param_addr = project(&mut b, input);
    let direct = resolve(&mut b, param_addr);
    let [projected, ambiguous, unresolved] = [local, duplicate, unknown].map(|base| {
        let addr = project(&mut b, base);
        resolve(&mut b, addr)
    });
    let global_addr = project(&mut b, global);
    let direct_global = resolve(&mut b, global_addr);
    let inner = b
        .emit_inst(
            IrOp::ResolveVaryingInputRef,
            Some(record_ptr),
            &[Some(local)],
        )
        .unwrap();
    let nested = resolve(&mut b, inner);
    let nullable_addr = b.emit_element_address_as(None, local, None).unwrap();
    let nullable = resolve(&mut b, nullable_addr);
    b.emit_return().unwrap();
    resolve_varying_input_ref(b.module_mut()).unwrap();
    let inst = |id| b.module().require(id).unwrap();
    let hoisted = inst(nested).required_operand(0).unwrap();
    let replayed = inst(nullable).required_operand(0).unwrap();
    let gep = inst(projected).required_operand(0).unwrap();
    let field = inst(gep).required_operand(0).unwrap();
    row(
        &mut output,
        "varying",
        &[
            inst(input).full_type() == Some(record_ptr),
            inst(direct).operand(0) == Some(param_addr),
            inst(direct_global).operand(0) == Some(global_addr),
            inst(gep).op() == IrOp::GetElementPtr,
            inst(gep).operand(1) == Some(one),
            inst(gep).full_type() == Some(ptr),
            inst(field).op() == IrOp::FieldAddress,
            inst(field).full_type() == Some(array_ptr),
            inst(field).operand(0) == Some(global),
            inst(field).operand(1) == Some(key),
            inst(hoisted).op() == IrOp::ResolveVaryingInputRef,
            inst(hoisted).parent() == Some(root),
            inst(hoisted).operand(0) == Some(global),
            inst(replayed).op() == IrOp::GetElementPtr,
            inst(replayed).operand(0) == Some(global),
            inst(replayed).operand(1).is_none(),
            inst(replayed).full_type().is_none(),
            inst(inst(ambiguous).required_operand(0).unwrap()).op() == IrOp::ResolveVaryingInputRef,
            inst(inst(unresolved).required_operand(0).unwrap()).op()
                == IrOp::ResolveVaryingInputRef,
        ],
    );
    b.set_insert_location(InsertLocation::AtEnd(root));
    let mesh = b.create_func().unwrap();
    let outputs = [IrOp::VerticesType, IrOp::IndicesType, IrOp::PrimitivesType]
        .map(|op| b.get_type(op, &[i, count].map(Some)).unwrap());
    let non_param = b.create_global_param(Some(outputs[0])).unwrap();
    let out = b.get_type(IrOp::OutParamType, &[Some(i)]).unwrap();
    let consumer = b.create_func().unwrap();
    let sig = b.get_func_type(v, &[out, ptr, ptr], None).unwrap();
    b.set_data_type(consumer, sig).unwrap();
    b.set_insert_location(InsertLocation::AtEnd(mesh));
    b.emit_block().unwrap();
    let params = outputs.map(|ty| b.emit_param(Some(ty)).unwrap());
    let ordinary = b.emit_param(Some(ptr)).unwrap();
    let reference = b
        .emit_inst(
            IrOp::MeshOutputRef,
            Some(record_ptr),
            &[params[0], one].map(Some),
        )
        .unwrap();
    let path = project(&mut b, reference);
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"mesh.slang".to_vec()),
        b"a\nb\nc\nd\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let first = b.emit_load_as(Some(record), reference).unwrap();
    let second = b.emit_load_as(Some(i), path).unwrap();
    b.emit_load_as(Some(i), ordinary).unwrap();
    let read = [ordinary, path, path].map(Some);
    let write = [path, ordinary, ordinary, path].map(Some);
    let bad = b.emit_call(Some(v), consumer, &read).unwrap();
    let good = b.emit_call(Some(v), consumer, &write).unwrap();
    b.emit_call(Some(v), clone, &read).unwrap();
    b.emit_return().unwrap();
    for (n, id) in [first, second, bad, good].into_iter().enumerate() {
        let loc = view.read().unwrap().range().loc_at(2 * n as u32).unwrap();
        m.set_source_loc(id, loc).unwrap();
    }
    let mut sink = DiagnosticSink::new(Some(sources), None);
    check_for_mesh_output_reads(&m, &mut sink).unwrap();
    assert_eq!(sink.error_count(), 3);
    writeln!(output, "reads\t{}", sink.error_count()).unwrap();
    output.push_str(std::str::from_utf8(sink.output()).unwrap());
    legalize_mesh_output_types(&mut m).unwrap();
    let expected = [
        IrOp::VerticesDecoration,
        IrOp::IndicesDecoration,
        IrOp::PrimitivesDecoration,
    ];
    let mut checks = Vec::new();
    for n in 0..3 {
        let param = params[n];
        let decoration = m.decorations(param).unwrap().next().unwrap();
        let d = m.require(decoration).unwrap();
        checks.extend([
            m.data_type(param).unwrap() == Some(array),
            d.op() == expected[n] && d.operand(0) == Some(count),
            m.require(outputs[n]).unwrap().first_use().is_none(),
        ]);
    }
    checks.extend([
        m.data_type(non_param).unwrap() == Some(array),
        m.decorations(non_param).unwrap().next().is_none(),
    ]);
    row(&mut output, "mesh", &checks);
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_generic_dedup_and_target_switches() {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_deduplicate_generic_children::{
            deduplicate_generic_children, deduplicate_generic_children_in_generic,
        },
        ir_specialize_target_switch::specialize_target_switch,
    };
    use std::{env, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-switch")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[]).unwrap();
        let one = b.get_int_value(i, 1).unwrap();
        let generic = b.emit_generic().unwrap();
        b.set_insert_location(InsertLocation::AtEnd(generic));
        let block = b.emit_block().unwrap();
        let x = b.emit_param(Some(i)).unwrap();
        let y = b.emit_param(Some(i)).unwrap();
        let first = b.emit_add(i, x, one).unwrap();
        let second = b.emit_add(i, x, one).unwrap();
        let other = b.emit_add(i, y, one).unwrap();
        let used = b.emit_sub(i, first, other).unwrap();
        let repeated = b.emit_sub(i, second, other).unwrap();
        let reverse = b.emit_sub(i, other, second).unwrap();
        let ret = b.emit_return_value(Some(repeated)).unwrap();
        let changed = deduplicate_generic_children(&mut m).unwrap();
        let again = deduplicate_generic_children_in_generic(&mut m, generic).unwrap();
        output.push_str("dedup\t");
        for check in [
            changed,
            again,
            m.require(ret).unwrap().operand(0) == Some(used),
            m.require(used).unwrap().operand(0) == Some(first),
            m.require(used).unwrap().operand(1) == Some(other),
            m.uses(first)
                .unwrap()
                .map(|edge| edge.user)
                .eq([reverse, used]),
        ] {
            write!(output, "{}", u8::from(check)).unwrap();
        }
        writeln!(output, "\t{}", m.children(block).unwrap().count()).unwrap();
        assert_eq!(output, "dedup\t101111\t7\n");
    }

    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"switch.slang".to_vec()),
        b"target\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let mut run = |name: CapabilityName, cases: &[i64], nested: bool| {
        let caps = CapabilitySet::from_capability(name);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[]).unwrap();
        let v = b.get_type(IrOp::VoidType, &[]).unwrap();
        let signature = b.get_func_type(v, &[], None).unwrap();
        if nested {
            let generic = b.emit_generic().unwrap();
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block().unwrap();
        }
        let f = b.create_func().unwrap();
        b.set_data_type(f, signature).unwrap();
        if nested {
            b.emit_return_value(Some(f)).unwrap();
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let first = b.emit_block().unwrap();
        let stop = b.emit_block().unwrap();
        b.emit_return().unwrap();
        let mut args = vec![Some(stop)];
        let mut labels = Vec::new();
        for &case in cases {
            b.set_insert_location(InsertLocation::AtEnd(f));
            let block = b.emit_block().unwrap();
            b.emit_return().unwrap();
            labels.push(block);
            let ty = if case > i64::from(i32::MAX) {
                b.get_type(IrOp::Int64Type, &[]).unwrap()
            } else {
                i
            };
            let literal = b.get_int_value(ty, case).unwrap();
            assert_eq!(b.module().int_value(literal), Ok(case));
            args.push(Some(literal));
            args.push(Some(block));
        }
        b.set_insert_location(InsertLocation::AtEnd(first));
        let switch = b.emit_inst(IrOp::TargetSwitch, None, &args).unwrap();
        m.set_source_loc(switch, loc).unwrap();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        specialize_target_switch(&caps, &mut m, &mut sink).unwrap();
        let term = m
            .require(m.block_terminator(first).unwrap().unwrap())
            .unwrap();
        let index = if term.op() == IrOp::UnconditionalBranch {
            labels
                .iter()
                .position(|&id| Some(id) == term.operand(0))
                .unwrap() as i32
        } else {
            assert_eq!(term.op(), IrOp::MissingReturn);
            -1
        };
        writeln!(
            output,
            "{}\t{index}\t{}\t{}",
            term.op().raw(),
            m.children(f).unwrap().count(),
            sink.error_count()
        )
        .unwrap();
        output.push_str(std::str::from_utf8(sink.output()).unwrap());
    };
    let [hlsl, metal, glsl, old, new] = [
        b"hlsl".as_slice(),
        b"metal",
        b"glsl",
        b"spirv_1_0",
        b"spirv_1_5",
    ]
    .map(CapabilityName::lookup);
    let id = |name: CapabilityName| i64::from(name.raw());
    run(hlsl, &[0, id(metal), id(hlsl)], false);
    run(hlsl, &[0x100000000 + id(hlsl), 0], true);
    run(glsl, &[id(metal)], false);
    run(metal, &[id(glsl), 0, 0], false);
    run(old, &[id(new)], false);
    run(old, &[id(new), 0], false);
    run(new, &[id(old), id(new)], true);
    let glsl130 = CapabilityName::lookup(b"_GLSL_130");
    let glsl150 = CapabilityName::lookup(b"_GLSL_150");
    run(glsl130, &[id(glsl150)], false);
    run(glsl130, &[id(glsl150), 0], false);
    run(metal, &[], false);
    assert!(output.contains("E41011"), "{output}");
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}

#[cfg(target_os = "linux")]
fn show_function(m: &IrModule, func: InstId, sources: &SourceManager, output: &mut Vec<u8>) {
    use crate::ir::{IrDumpInputs, IrDumpMode, IrDumpOptions};
    let options = IrDumpOptions {
        mode: IrDumpMode::Detailed,
        flags: IrDumpOptions::SOURCE_LOCATIONS,
    };
    let inputs = IrDumpInputs {
        source_manager: Some(sources),
        disassemble_spirv: None,
    };
    m.dump_ir_inst(func, options, inputs, output).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_function_rewrites_and_string_hashes() -> Result<(), crate::ir::IrError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_init_local_var::{initialize_local_variables, initialize_out_parameters},
        ir_legalize_array_return_type::legalize_array_return_type,
        ir_string_hash::{
            add_global_hashed_string_literals, check_get_string_hash_insts,
            find_get_string_hash_insts, find_global_hashed_string_literals,
        },
        ir_vk_invert_y::{invert_y_of_position_output, rcp_w_of_position_input},
        string_slice_pool::{StringSlicePool, Style},
    };
    use std::{env, io::Write as _, process::Command};
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-functions")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"functions.slang".to_vec()),
        b"getStringHash(g)\nvar\nout\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    let mut output = Vec::new();
    // tests/diagnostics/get-string-hash-non-literal.slang after lowering.
    {
        let mut m = IrModule::new();
        let mut pool = StringSlicePool::new(Style::Default);
        add_global_hashed_string_literals(&pool, &mut m)?;
        pool.add(b"aaa");
        pool.add(b"b\0c");
        pool.add(b"aaa");
        add_global_hashed_string_literals(&pool, &mut m)?;
        let mut copy = StringSlicePool::new(Style::Default);
        copy.add(b"existing");
        find_global_hashed_string_literals(&m, &mut copy)?;
        for name in copy.added() {
            output.extend_from_slice(name);
            output.push(b'\n');
        }
        let table = m
            .get_or_create_linking_info()?
            .global_hashed_string_literals()
            .unwrap();
        writeln!(
            output,
            "{}",
            u8::from(
                m.find_decoration(table, IrOp::KeepAliveDecoration)?
                    .is_some()
            )
        )
        .unwrap();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let lit = b.get_string_value(b"aaa")?;
        let ptr = b.get_type(IrOp::PtrType, &[b.module().data_type(lit)?])?;
        let global = b.create_global_param(Some(ptr))?;
        let f = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let signature = b.get_func_type(void, &[], None)?;
        b.set_data_type(f, signature)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let good = b.emit_inst(IrOp::GetStringHash, Some(uint), &[Some(lit)])?;
        writeln!(
            output,
            "{}",
            check_get_string_hash_insts(b.module(), None).unwrap()
        )
        .unwrap();
        let load = b.emit_load(global)?;
        let bad = b.emit_inst(IrOp::GetStringHash, Some(uint), &[Some(load)])?;
        b.module_mut().set_source_loc(bad, loc(0))?;
        let load = b.emit_load(global)?;
        let second = b.emit_inst(IrOp::GetStringHash, Some(uint), &[Some(load)])?;
        b.module_mut().set_source_loc(second, loc(17))?;
        b.emit_return()?;
        let mut hashes = Vec::new();
        find_get_string_hash_insts(&m, &mut hashes)?;
        assert_eq!(hashes, [good, bad, second]);
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        writeln!(
            output,
            "{}{}{}\t{}\t{}\t{}",
            hashes.len(),
            u8::from(hashes[0] == good),
            u8::from(hashes[1] == bad),
            check_get_string_hash_insts(&m, None).unwrap(),
            check_get_string_hash_insts(&m, Some(&mut sink)).unwrap(),
            sink.error_count()
        )
        .unwrap();
        output.extend_from_slice(sink.output());
        assert!(String::from_utf8_lossy(&output).contains("E41023"));
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let out = b.get_type(IrOp::OutParamType, &[Some(i)])?;
        let f = b.create_func()?;
        let ty = b.get_func_type(i, &[out, i, out], None)?;
        b.set_data_type(f, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let first = b.emit_param(Some(out))?;
        b.module_mut().set_source_loc(first, loc(21))?;
        let input = b.emit_param(Some(i))?;
        let last = b.emit_param(Some(out))?;
        let a = b.emit_var(i, None)?;
        b.module_mut().set_source_loc(a, loc(17))?;
        let stored = b.emit_var(i, None)?;
        b.emit_store(stored, input)?;
        let read = b.emit_var(i, None)?;
        let value = b.emit_load(read)?;
        b.emit_store(last, value)?;
        let returned = b.emit_var(i, None)?;
        let ret = b.emit_load(returned)?;
        b.emit_return_value(Some(ret))?;
        initialize_out_parameters(&mut m, f)?;
        initialize_local_variables(&mut m, f)?;
        show_function(&m, f, &sources, &mut output);
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let two = b.get_int_value(i, 2)?;
        let array = b.get_array_type_base(IrOp::ArrayType, i, Some(two), None)?;
        let func = b.create_func()?;
        let ty = b.func_type_from_operands(Some(array), &[Some(i), None], None)?;
        b.set_data_type(func, ty)?;
        let caller = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let ty = b.get_func_type(void, &[], None)?;
        b.set_data_type(caller, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        b.emit_param(None)?;
        let array1 = b.emit_make_array_from_element(array, input)?;
        b.emit_return_value(Some(array1))?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let array2 = b.emit_make_array_from_element(array, two)?;
        b.emit_return_value(Some(array2))?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        b.emit_return_value(None)?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let dest = b.emit_var(array, None)?;
        for _ in 0..2 {
            let call = b.emit_call(Some(array), func, &[Some(two), None])?;
            b.emit_store(dest, call)?;
        }
        b.emit_return()?;
        legalize_array_return_type(&mut m)?;
        show_function(&m, func, &sources, &mut output);
        show_function(&m, caller, &sources, &mut output);
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let float = b.get_type(IrOp::FloatType, &[])?;
        let vec = b.get_vector_type(float, 4)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(vec)])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_int_value(i, 1)?;
        let two = b.get_int_value(i, 2)?;
        let arr = b.get_array_type_base(IrOp::ArrayType, vec, Some(two), None)?;
        let input = b.create_global_param(Some(ptr))?;
        let out = b.create_global_param(Some(ptr))?;
        let other = b.create_global_param(Some(ptr))?;
        let array_ptr = b.get_type(IrOp::PtrType, &[Some(arr)])?;
        let positions = b.create_global_param(Some(array_ptr))?;
        b.add_decoration(input, IrOp::GLPositionInputDecoration, &[])?;
        b.add_decoration(out, IrOp::GLPositionOutputDecoration, &[])?;
        b.add_decoration(positions, IrOp::GLPositionOutputDecoration, &[])?;
        let f = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let ty = b.get_func_type(void, &[], None)?;
        b.set_data_type(f, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let read = b.emit_load(input)?;
        b.emit_store(out, read)?;
        let copy = b.emit_load(out)?;
        b.emit_store(other, copy)?;
        let indexed = b.emit_element_address_as(ptr, positions, one)?;
        b.emit_store(indexed, copy)?;
        let indexed_value = b.emit_load(indexed)?;
        b.emit_store(other, indexed_value)?;
        b.emit_return()?;
        invert_y_of_position_output(&mut m)?;
        rcp_w_of_position_input(&mut m)?;
        show_function(&m, f, &sources, &mut output);
    }
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_hlsl_validation_entry_calls_and_swizzles() -> Result<(), crate::ir::IrError>
{
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_fix_entrypoint_callsite::fix_entry_point_callsites,
        ir_hlsl_legalize::{
            validate_barrier_flags_for_hlsl, validate_group_shared_params_for_hlsl,
        },
        ir_lower_matrix_swizzle_store::lower_matrix_swizzle_stores,
        ir_util_hlsl::{
            get_barrier_flag_value_inst, get_known_barrier_memory_type_flags,
            get_known_barrier_semantic_flags, is_barrier_flag_value_cast,
            is_valid_barrier_memory_type_flags, is_valid_barrier_semantic_flags,
        },
        type_system_shared::AddressSpace,
    };
    use std::{env, io::Write as _, process::Command};

    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-hlsl")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"barrier.slang".to_vec()),
        b"export void exportedWrite(groupshared uint scratch)\nBarrier(0xdead,0x81)\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    let mut output = Vec::new();

    let name = |b: &mut IrBuilder<'_>, inst, text: &[u8]| -> Result<(), IrError> {
        let name = b.get_string_value(text)?;
        b.add_decoration(inst, IrOp::NameHintDecoration, &[Some(name)])?;
        Ok(())
    };
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let group_rate = b.get_type(IrOp::GroupSharedRate, &[])?;
        let group = b.get_rate_qualified_type(group_rate, i)?;
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(b"hlsl"));
        write!(
            output,
            "{}\t{}\t",
            get_known_barrier_memory_type_flags(),
            get_known_barrier_semantic_flags()
        )
        .unwrap();
        for n in 0..256 {
            write!(
                output,
                "{}{}",
                u8::from(is_valid_barrier_memory_type_flags(n)),
                u8::from(is_valid_barrier_semantic_flags(n))
            )
            .unwrap();
        }
        output.push(b'\n');
        let barrier = |b: &mut IrBuilder<'_>, op, value, offset| -> Result<(), IrError> {
            let inst = b.emit_inst(op, Some(i), &[Some(value)])?;
            b.module_mut().set_source_loc(inst, loc(offset))
        };
        let memory = IrOp::GetEnumBarrierMemoryTypeFlags;
        let semantic = IrOp::GetEnumBarrierSemanticFlags;
        let zero = b.get_int_value(i, 0)?;
        barrier(&mut b, memory, zero, 60)?;
        barrier(&mut b, semantic, zero, 67)?;
        let wide = b.get_type(IrOp::Int64Type, &[])?;
        let wide_one = b.get_int_value(wide, 0x100000001)?;
        barrier(&mut b, memory, wide_one, 60)?;
        for k in 0..4 {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let f = b.create_func()?;
            let ty = b.get_func_type(v, &[group], None)?;
            b.set_data_type(f, ty)?;
            name(&mut b, f, b"exportedWrite")?;
            if k == 0 {
                b.add_decoration(f, IrOp::NoRefInlineDecoration, &[])?;
                let export = b.add_decoration(f, IrOp::HLSLExportDecoration, &[])?;
                b.module_mut().set_source_loc(export, loc(0))?;
            }
            if k == 1 {
                b.add_decoration(f, IrOp::NoRefInlineDecoration, &[])?;
            }
            if k == 3 {
                b.add_target_intrinsic_decoration(f, &caps, b"native", None)?;
            }
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(group))?;
            b.module_mut().set_source_loc(p, loc(43))?;
            name(&mut b, p, b"scratch")?;
            if k == 2 {
                b.add_decoration(p, IrOp::HLSLMeshPayloadDecoration, &[])?;
            }
            if k == 0 {
                let literal = b.get_int_value(i, 0xdead)?;
                let first = b.emit_out_implicit_cast(i, literal)?;
                let second = b.emit_in_out_implicit_cast(i, first)?;
                let check = |m: &IrModule, from, to| {
                    is_barrier_flag_value_cast(m, second, Some(from), Some(to)).map(u8::from)
                };
                write!(
                    output,
                    "{}{}",
                    u8::from(get_barrier_flag_value_inst(b.module(), second)? == literal),
                    check(b.module(), i, i)?
                )
                .unwrap();
                barrier(&mut b, memory, second, 60)?;
                write!(
                    output,
                    "{}{}{}",
                    check(b.module(), i, i)?,
                    check(b.module(), ptr, i)?,
                    check(b.module(), i, ptr)?
                )
                .unwrap();
                b.emit_add(i, second, first)?;
                writeln!(output, "{}", check(b.module(), i, i)?).unwrap();
                let bits = b.get_int_value(i, 0x81)?;
                let mask = b.emit_out_implicit_cast(i, bits)?;
                barrier(&mut b, semantic, mask, 67)?;
            }
            b.emit_return()?;
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        let generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(generic));
        b.emit_block()?;
        let inner = b.create_func()?;
        let ty = b.get_func_type(v, &[], None)?;
        b.set_data_type(inner, ty)?;
        b.emit_return_value(Some(inner))?;
        b.set_insert_location(InsertLocation::AtEnd(inner));
        b.emit_block()?;
        let bits = b.get_int_value(i, 0x81)?;
        let invalid = b.emit_out_implicit_cast(i, bits)?;
        barrier(&mut b, memory, invalid, 60)?;
        b.emit_return()?;
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        validate_barrier_flags_for_hlsl(&m, &mut sink).unwrap();
        validate_group_shared_params_for_hlsl(&m, &caps, &mut sink).unwrap();
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        assert_eq!(sink.error_count(), 6);
        for code in ["E31116", "E31117", "E30708"] {
            assert!(String::from_utf8_lossy(&output).contains(code));
        }
    }
    for kernel in [false, true] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let one = b.get_int_value(i, 1)?;
        let borrow = b.get_borrow_in_param_type(i, AddressSpace::Generic, false)?;
        let signature = b.get_func_type(v, &[borrow], None)?;
        let entry = b.create_func()?;
        b.set_data_type(entry, signature)?;
        if kernel {
            b.add_decoration(entry, IrOp::CudaKernelDecoration, &[])?;
        } else {
            let main = b.get_string_value(b"main")?;
            let example = b.get_string_value(b"example")?;
            b.add_decoration(
                entry,
                IrOp::EntryPointDecoration,
                &[one, main, example].map(Some),
            )?;
        }
        b.add_decoration(entry, IrOp::NumThreadsDecoration, &[Some(one); 3])?;
        b.add_decoration(entry, IrOp::KeepAliveDecoration, &[])?;
        b.add_decoration(entry, IrOp::PublicDecoration, &[])?;
        name(&mut b, entry, b"main")?;
        let idle = b.create_func()?;
        b.set_data_type(idle, signature)?;
        b.add_decoration(idle, IrOp::CudaKernelDecoration, &[])?;
        let helper = b.create_func()?;
        let higher = b.get_func_type(v, &[signature], None)?;
        b.set_data_type(helper, higher)?;
        let caller = b.create_func()?;
        let ty = b.get_func_type(v, &[], None)?;
        b.set_data_type(caller, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        b.emit_block()?;
        b.emit_param(Some(borrow))?;
        b.emit_return()?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let indirect = b.emit_call(Some(v), helper, &[Some(entry)])?;
        let value_call = b.emit_call(Some(v), entry, &[Some(one)])?;
        let ptr = b.emit_var(i, None)?;
        let pointer_call = b.emit_call(Some(v), entry, &[Some(ptr)])?;
        let mismatched = b.emit_call(Some(v), entry, &[])?;
        b.emit_return()?;
        fix_entry_point_callsites(&mut m)?;
        let copy = m.require(value_call)?.required_operand(0)?;
        let count = m
            .children(root)?
            .filter(|&id| m.require(id).unwrap().op() == IrOp::Func)
            .count();
        write!(output, "{count}").unwrap();
        for check in [
            copy != entry,
            m.require(pointer_call)?.operand(0) == Some(copy),
            m.require(mismatched)?.operand(0) == Some(copy),
            m.require(indirect)?.operand(0) == Some(helper),
            m.require(indirect)?.operand(1) == Some(entry),
            m.require(pointer_call)?.operand(1) == Some(ptr),
            m.require(m.require(value_call)?.required_operand(1)?)?.op() == IrOp::Var,
            m.find_decoration(entry, IrOp::KeepAliveDecoration)?
                .is_some(),
        ] {
            assert!(check);
            write!(output, "{}", u8::from(check)).unwrap();
        }
        assert_eq!(count, 5);
        output.push(b'\n');
        show_function(&m, copy, &sources, &mut output);
        show_function(&m, caller, &sources, &mut output);
    }
    for nested in [false, true] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let four = b.get_int_value(i, 4)?;
        let one = b.get_int_value(i, 1)?;
        let matrix = b.get_type(IrOp::MatrixType, &[i, four, four, one].map(Some))?;
        let vec = b.get_vector_type(i, 4)?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let signature = b.get_func_type(v, &[vec, i], None)?;
        if nested {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        b.set_data_type(f, signature)?;
        if nested {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let source = b.emit_param(Some(vec))?;
        let scalar = b.emit_param(Some(i))?;
        let dest = b.emit_var(matrix, None)?;
        b.emit_matrix_swizzle_store(dest, source, &[(2, 3), (0, 2), (2, 1), (1, 0)])?;
        b.emit_matrix_swizzle_store(dest, scalar, &[(2, 3)])?;
        b.emit_matrix_swizzle_store(dest, scalar, &[(3, 3), (3, 2)])?;
        b.emit_return()?;
        lower_matrix_swizzle_stores(&mut m)?;
        show_function(&m, f, &sources, &mut output);
    }
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_texture_formats_and_metal_buffer_wrapping()
-> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_resolve_texture_format::resolve_texture_format,
        ir_wrap_cbuffer_element::wrap_cbuffer_elements_for_metal,
    };
    use std::{env, process::Command};

    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-resources")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for op in [IrOp::ArrayType, IrOp::UnsizedArrayType] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_int_value(i, 0)?;
        let one = b.get_int_value(i, 1)?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let mut args = [i, shape, zero, zero, zero, one, zero, zero, zero].map(Some);
        let old = b.get_type(IrOp::TextureType, &args)?;
        args[8] = Some(one);
        let expected = b.get_type(IrOp::TextureType, &args)?;
        let count = if op == IrOp::ArrayType {
            Some(b.get_int_value(i, 4)?)
        } else {
            None
        };
        let array = b.get_array_type_base(op, old, count, None)?;
        let expected_array = b.get_array_type_base(op, expected, count, None)?;
        let param = b.create_global_param(Some(array))?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let format = b.get_int_value(uint, 1)?;
        b.add_decoration(param, IrOp::FormatDecoration, &[Some(format)])?;
        let plain = b.create_global_param(Some(old))?;
        let ignored = b.create_global_param(Some(expected))?;
        b.add_decoration(ignored, IrOp::FormatDecoration, &[Some(zero)])?;
        let same = b.create_global_param(Some(expected))?;
        b.add_decoration(same, IrOp::FormatDecoration, &[Some(one)])?;
        let single = b.create_global_param(Some(old))?;
        b.add_decoration(single, IrOp::FormatDecoration, &[Some(format)])?;
        let f = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(void, &[], None)?;
        b.set_data_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let extract = b.emit_inst(IrOp::GetElement, Some(old), &[param, zero].map(Some))?;
        let var = b.emit_var(old, None)?;
        b.emit_store(var, extract)?;
        let loaded = b.emit_load_as(Some(old), var)?;
        let array_var = b.emit_var(array, None)?;
        b.emit_store(array_var, param)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(old)])?;
        let address = b.emit_inst(IrOp::GetElementPtr, Some(ptr), &[array_var, zero].map(Some))?;
        let indirect = b.emit_load_as(Some(old), address)?;
        let unchanged = b.emit_inst(IrOp::BitCast, Some(old), &[Some(param)])?;
        b.emit_return()?;
        resolve_texture_format(&mut m)?;
        let full = |id| m.require(id).unwrap().full_type().unwrap();
        let element = |id| m.require(full(id)).unwrap().operand(0).unwrap();
        for check in [
            full(param) == expected_array,
            full(single) == expected,
            full(plain) == old,
            full(ignored) == expected,
            full(same) == expected,
            full(extract) == expected,
            element(var) == expected,
            full(loaded) == expected,
            element(array_var) == expected_array,
            element(address) == expected,
            full(indirect) == expected,
            full(unchanged) == old,
        ] {
            assert!(check);
            output.push(b'0' + u8::from(check));
        }
        output.push(b'\n');
        show_function(&m, f, &sources, &mut output);
    }
    for op in [IrOp::ConstantBufferType, IrOp::ParameterBlockType] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let element = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
        let arity = if op == IrOp::ConstantBufferType { 2 } else { 1 };
        let group = b.get_type(op, &[Some(element), Some(layout)][..arity])?;
        let first = b.create_global_param(Some(group))?;
        let second = b.create_global_param(Some(group))?;
        let four = b.get_int_value(i, 4)?;
        let one = b.get_int_value(i, 1)?;
        let allowed = [
            i,
            b.get_vector_type(i, 4)?,
            b.get_type(IrOp::MatrixType, &[i, four, four, one].map(Some))?,
            b.create_struct_type()?,
        ];
        let mut params = Vec::new();
        for ty in allowed {
            let group = b.get_type(op, &[Some(ty), Some(layout)][..arity])?;
            params.push(b.create_global_param(Some(group))?);
        }
        let f = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(void, &[], None)?;
        b.set_data_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_load_as(Some(element), first)?;
        let c = b.emit_load_as(Some(element), second)?;
        let d = b.emit_load_as(Some(element), first)?;
        b.emit_return()?;
        wrap_cbuffer_elements_for_metal(&mut m)?;
        let full = |id| m.require(id).unwrap().full_type().unwrap();
        let operand = |id, index| m.require(id).unwrap().operand(index).unwrap();
        let updated = full(first);
        let wrapper = operand(updated, 0);
        let field = operand(operand(a, 0), 1);
        for check in [
            updated == full(second),
            m.require(updated)?.operand_count() as usize == arity
                && (arity == 1 || operand(updated, 1) == layout),
            m.require(updated)?.op() == op,
            m.require(wrapper)?.op() == IrOp::StructType,
            operand(a, 0) != operand(d, 0),
            operand(operand(c, 0), 1) == field,
        ]
        .into_iter()
        .chain(
            params
                .into_iter()
                .zip(allowed)
                .map(|(p, t)| operand(full(p), 0) == t),
        ) {
            assert!(check);
            output.push(b'0' + u8::from(check));
        }
        for id in [wrapper, field] {
            output.push(b'\t');
            output.extend_from_slice(m.name_hint(id)?.unwrap());
        }
        output.push(b'\n');
        show_function(&m, f, &sources, &mut output);
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let group = b.get_type(IrOp::ParameterBlockType, &[None])?;
        let param = b.create_global_param(Some(group))?;
        wrap_cbuffer_elements_for_metal(&mut m)?;
        let wrapper = m
            .require(m.data_type(param)?.unwrap())?
            .required_operand(0)?;
        let field = m.children(wrapper)?.next().unwrap();
        assert_eq!(m.require(field)?.operands().nth(1), Some(None));
        output.extend_from_slice(m.name_hint(wrapper)?.unwrap());
        output.extend_from_slice(b"1\n");
    }
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_source_emitter_base() -> Result<(), crate::ir::IrError> {
    use crate::{
        emit_base::{SourceEmitterBase, extract_base_type, get_specialized_value, get_var_layout},
        ir::{IrBuilder, IrError},
        type_system_shared::BaseType,
    };
    #[derive(Default)]
    struct RecordingEmitter {
        calls: usize,
        value: Option<InstId>,
    }
    impl SourceEmitterBase for RecordingEmitter {
        fn handle_required_capabilities_impl(
            &mut self,
            _: &IrModule,
            inst: Option<InstId>,
        ) -> Result<(), IrError> {
            self.calls += 1;
            self.value = inst;
            Ok(())
        }
    }
    let mut output = String::new();
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    for ty in BaseType::PRIMITIVES {
        let id = b.get_basic_type(ty)?;
        write!(
            output,
            "{} ",
            extract_base_type(b.module(), Some(id))? as i32
        )
        .unwrap();
    }
    let f = b.get_basic_type(BaseType::Float)?;
    let vec = b.get_vector_type(f, 3)?;
    let attributed = b.get_attributed_type(vec, &[])?;
    let nested = b.get_vector_type(attributed, 2)?;
    let wrapped = b.get_attributed_type(nested, &[])?;
    let four = b.get_default_int_value(4)?;
    let array = b.get_array_type_base(IrOp::ArrayType, vec, Some(four), None)?;
    for id in [Some(nested), Some(wrapped), Some(array), None] {
        write!(output, "{} ", extract_base_type(b.module(), id)? as i32).unwrap();
    }
    let param = b.create_global_param(Some(f))?;
    let plain = b.get_type_layout(IrOp::TypeLayoutBase, &[])?;
    let layout = b.get_var_layout(&[Some(plain)])?;
    let before = get_var_layout(b.module(), param)?;
    b.add_layout_decoration(param, Some(layout))?;
    let after = get_var_layout(b.module(), param)?;
    let generic = |b: &mut IrBuilder<'_>, result| -> Result<InstId, IrError> {
        let g = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(g));
        b.emit_block()?;
        if let Some(id) = result {
            b.emit_return_value(Some(id))?;
        } else {
            b.emit_unreachable()?;
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        Ok(g)
    };
    let kind = b.get_type(IrOp::TypeKind, &[])?;
    let spec = |b: &mut IrBuilder<'_>, base| b.emit_specialize(Some(kind), base, &[]);
    let empty = b.emit_generic()?;
    let no_return = generic(&mut b, None)?;
    let inner = generic(&mut b, Some(param))?;
    let outer = generic(&mut b, Some(inner))?;
    let once = spec(&mut b, outer)?;
    let twice = spec(&mut b, once)?;
    let returns_twice = generic(&mut b, Some(twice))?;
    let returned_spec = spec(&mut b, returns_twice)?;
    let on_empty = spec(&mut b, empty)?;
    let on_no_return = spec(&mut b, no_return)?;
    let null_return = b.emit_generic()?;
    b.set_insert_location(InsertLocation::AtEnd(null_return));
    b.emit_block()?;
    b.emit_return_value(None)?;
    b.set_insert_location(InsertLocation::AtEnd(root));
    let on_null_return = spec(&mut b, null_return)?;
    let on_param = spec(&mut b, param)?;
    let recursive = b.emit_generic()?;
    let producer = generic(&mut b, Some(recursive))?;
    let repeat = spec(&mut b, producer)?;
    let middle = spec(&mut b, repeat)?;
    let deep = spec(&mut b, middle)?;
    b.set_insert_location(InsertLocation::AtEnd(recursive));
    b.emit_block()?;
    b.emit_return_value(Some(repeat))?;
    for check in [
        before.is_none(),
        after == Some(layout),
        get_specialized_value(&m, on_empty)? == Some(empty),
        get_specialized_value(&m, on_no_return)? == Some(no_return),
        get_specialized_value(&m, on_null_return)?.is_none(),
        get_specialized_value(&m, on_param)? == Some(param),
        get_specialized_value(&m, once)? == Some(inner),
        get_specialized_value(&m, twice)? == Some(param),
        get_specialized_value(&m, returned_spec)? == Some(twice),
        get_specialized_value(&m, deep)? == Some(repeat),
    ] {
        write!(output, "{}", u8::from(check)).unwrap();
    }
    let mut emitter = RecordingEmitter::default();
    for id in [Some(param), Some(once), Some(returned_spec), None] {
        emitter.handle_required_capabilities(&m, id)?;
        write!(
            output,
            "{}{}{}{}",
            emitter.calls,
            u8::from(emitter.value == Some(param)),
            u8::from(emitter.value == Some(inner)),
            u8::from(emitter.value.is_none())
        )
        .unwrap();
    }
    output.push('\n');
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("emitter-base")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_parameter_copy_and_generic_rewrites() -> Result<(), crate::ir::IrError> {
    use crate::{
        capability::CapabilitySet, ir::IrBuilder,
        ir_remove_unused_generic_param::remove_unused_generic_param,
        ir_undo_param_copy::undo_parameter_copy,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..8 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let callee = b.create_func()?;
        let ty = b.get_func_type(v, &[ptr], None)?;
        b.set_full_type(callee, ty)?;
        let f = b.create_func()?;
        let ty = b.get_func_type(i, &[ptr], None)?;
        b.set_full_type(f, ty)?;
        b.add_decoration(f, IrOp::KeepAliveDecoration, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let p = b.emit_param(Some(ptr))?;
        let temp = b.emit_var(i, None)?;
        if mode != 2 {
            let op = if mode == 1 {
                IrOp::TempCallArgImmutableVarDecoration
            } else {
                IrOp::TempCallArgVarDecoration
            };
            b.add_decoration(temp, op, &[])?;
        }
        match mode {
            3 => {
                b.emit_var(i, None)?;
            }
            4 => {
                b.emit_call(Some(v), callee, &[Some(p)])?;
            }
            5 => {
                let one = b.get_default_int_value(1)?;
                b.emit_store(temp, one)?;
            }
            7 => {
                b.emit_store(temp, None)?;
            }
            _ => {}
        }
        let initial = b.emit_load(p)?;
        b.emit_store(temp, initial)?;
        b.emit_call(Some(v), callee, &[Some(temp)])?;
        if mode == 6 {
            let next = b.create_block()?;
            b.emit_branch(next, &[])?;
            b.insert_block(next)?;
        }
        let copied = b.emit_load(temp)?;
        b.emit_store(p, copied)?;
        let two = b.get_default_int_value(2)?;
        b.emit_store(p, two)?;
        let value = b.emit_load(temp)?;
        b.emit_return_value(Some(value))?;
        undo_parameter_copy(&mut m)?;
        show_function(&m, f, &sources, &mut output);
    }
    for mode in 0..6 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let g = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(g));
        b.emit_block()?;
        let a = b.emit_param(Some(kind))?;
        let middle = b.emit_param(Some(kind))?;
        let c = b.emit_param(Some(kind))?;
        let result = match mode {
            4 => b.get_func_type(i, &[], None)?,
            1 => b.create_class_type()?,
            _ => b.create_struct_type()?,
        };
        if mode == 1 || mode == 5 {
            for param in [a, c, middle]
                .into_iter()
                .take(if mode == 1 { 2 } else { 3 })
            {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(result), key, param)?;
            }
        }
        if mode == 3 {
            b.add_target_intrinsic_decoration(result, &CapabilitySet::default(), b"native", None)?;
        }
        b.emit_return_value(Some(result))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let args = [
            i,
            b.get_type(IrOp::BoolType, &[])?,
            b.get_type(IrOp::FloatType, &[])?,
        ]
        .map(Some);
        let spec = b.emit_specialize(Some(kind), g, &args)?;
        b.add_decoration(spec, IrOp::KeepAliveDecoration, &[])?;
        let user = b.create_global_param(Some(spec))?;
        if mode == 2 {
            let iface = b.create_interface_type(&[])?;
            b.create_witness_table(iface, Some(spec))?;
        }
        let later = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(later));
        b.emit_block()?;
        if mode < 3 {
            b.emit_param(Some(kind))?;
        }
        let marker = b.create_struct_type()?;
        b.emit_return_value(Some(marker))?;
        let changed = remove_unused_generic_param(&mut m)?;
        let live = m.require(user)?.full_type().unwrap();
        let params = if m.inst(g).is_some() {
            m.entry_params(g)?.count()
        } else {
            0
        };
        write!(
            output,
            "{}{}{}{}{}{}{}",
            u8::from(changed),
            u8::from(m.require(result)?.parent() == Some(root)),
            params,
            u8::from(m.require(marker)?.parent() == Some(root)),
            u8::from(live == result),
            u8::from(live == spec),
            u8::from(
                m.find_decoration(live, IrOp::KeepAliveDecoration)?
                    .is_some()
            )
        )
        .unwrap();
        let inst = m.require(live)?;
        if inst.op() == IrOp::Specialize {
            write!(output, "{}", inst.operand_count() - 1).unwrap();
            for arg in inst.operands().skip(1) {
                write!(output, "{}", args.iter().position(|&v| v == arg).unwrap()).unwrap();
            }
        }
        output.push(b'\n');
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-parameter-rewrites")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_enum_and_logical_copy_lowering() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_lower_copy_logical::lower_copy_logical,
        ir_lower_enum_type::lower_enum_type,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let e = b.create_enum_type(boolean)?;
        let zero = b.get_int_value(e, 0)?;
        let one = b.get_int_value(e, 1)?;
        let negative = b.get_int_value(e, -3)?;
        let off = b.get_bool_value(false)?;
        let on = b.get_bool_value(true)?;
        let f = b.create_func()?;
        let ty = b.get_func_type(i, &[e], None)?;
        b.set_full_type(f, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let value = b.emit_param(Some(e))?;
        let lhs = b.create_block()?;
        let rhs = b.create_block()?;
        let end = b.create_block()?;
        let sw = b.emit_switch(value, end, end, &[zero, lhs, one, rhs].map(Some))?;
        for block in [lhs, rhs, end] {
            b.module_mut().insert(block, InsertLocation::AtEnd(f))?;
        }
        for (block, n) in [(lhs, 10), (rhs, 20)] {
            b.set_insert_location(InsertLocation::AtEnd(block));
            let lit = b.get_default_int_value(n)?;
            b.emit_return_value(Some(lit))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(end));
        let select = b.emit_inst(IrOp::Select, Some(e), &[on, negative, zero].map(Some))?;
        let converted = b.emit_inst(IrOp::CastEnumToInt, Some(i), &[Some(select)])?;
        b.emit_return_value(Some(converted))?;
        lower_enum_type(&mut m, None)?;
        for check in [
            m.require(sw)?.operand(3) == Some(off),
            m.require(sw)?.operand(5) == Some(on),
            m.require(value)?.full_type() == Some(boolean),
            m.require(select)?.operand(1) == Some(on),
        ] {
            write!(output, "{}", u8::from(check)).unwrap();
        }
        let mut remaining = 0;
        for id in m.children(root)? {
            let inst = m.require(id)?;
            if inst.op() == IrOp::IntLit && inst.full_type() == Some(boolean) {
                remaining += 1;
            }
        }
        writeln!(output, "{remaining}").unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let src = b.create_enum_type(i)?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let dst = b.create_enum_type(u)?;
        let attr = b.get_attr(IrOp::NoDiffAttr, &[])?;
        let wrapped = b.get_type(IrOp::AttributedType, &[Some(dst), Some(attr), None])?;
        let rate = b.get_type(IrOp::ConstExprRate, &[])?;
        let qualified = b.get_rate_qualified_type(rate, src)?;
        let f = b.create_func()?;
        let ty = b.get_func_type(wrapped, &[i, qualified], None)?;
        b.set_full_type(f, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_param(Some(i))?;
        let p = b.emit_param(Some(qualified))?;
        let first = b.emit_inst(IrOp::CastIntToEnum, Some(src), &[Some(a)])?;
        let second = b.emit_inst(IrOp::CastEnumToInt, Some(i), &[Some(p)])?;
        let sum = b.emit_add(i, first, second)?;
        let last = b.emit_inst(IrOp::EnumCast, Some(wrapped), &[Some(sum)])?;
        b.emit_return_value(Some(last))?;
        lower_enum_type(&mut m, None)?;
        writeln!(
            output,
            "{}{}",
            u8::from(m.rate(p)? == Some(rate)),
            u8::from(m.data_type(p)? == Some(i))
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    for length in [0, 2, 16, 17, 18, 64, -1] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let count = if length < 0 {
            b.create_global_param(Some(i))?
        } else {
            b.get_default_int_value(length)?
        };
        let record =
            |b: &mut IrBuilder<'_>, element: InstId| -> Result<InstId, crate::ir::IrError> {
                let result = b.create_struct_type()?;
                let mut array = b.get_array_type_base(IrOp::ArrayType, element, Some(count), None)?;
                if length == 18 {
                    array = b.get_array_type_base(IrOp::ArrayType, array, Some(count), None)?;
                }
                for field in [array, i] {
                    let key = b.create_struct_key()?;
                    b.create_struct_field(Some(result), key, field)?;
                }
                Ok(result)
            };
        let from_ty = record(&mut b, i)?;
        let float = b.get_type(IrOp::FloatType, &[])?;
        let to_ty = record(&mut b, float)?;
        let f = b.create_func()?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let ty = b.get_func_type(v, &[], None)?;
        b.set_full_type(f, ty)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let from = b.emit_var(from_ty, None)?;
        let to = b.emit_var(to_ty, None)?;
        b.emit_copy_logical(to, from, None)?;
        if length == 17 {
            b.emit_copy_logical(from, to, None)?;
        }
        b.emit_return()?;
        lower_copy_logical(&mut m)?;
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-enum-copy")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ray_location_operands() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_early_raytracing_intrinsic_simplification::{
            is_ray_tracing_location_operand, replace_location_intrinsics_with_raytracing_object,
        },
    };
    let mut output = String::new();
    for op in 0..=IrOp::COUNT as i32 {
        if is_ray_tracing_location_operand(IrOp::from_raw(op)) {
            write!(output, "{op} ").unwrap();
        }
    }
    output.push('\n');
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"ray.slang".to_vec()),
        b"unknown\ndynamic\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |offset| view.read().unwrap().range().loc_at(offset).unwrap();
    let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let v = b.get_type(IrOp::VoidType, &[])?;
    let zero = b.get_default_int_value(0)?;
    let one = b.get_default_int_value(1)?;
    let missing = b.get_default_int_value(7)?;
    b.module_mut().set_source_loc(missing, loc(0))?;
    let global = |b: &mut IrBuilder<'_>, role, index| -> Result<InstId, crate::ir::IrError> {
        let object = b.create_global_param(Some(i))?;
        b.add_decoration(object, role, &[Some(index)])?;
        Ok(object)
    };
    global(&mut b, IrOp::VulkanRayPayloadDecoration, zero)?;
    let p0 = global(&mut b, IrOp::VulkanRayPayloadDecoration, zero)?;
    let p1 = b.create_global_var(i, None)?;
    b.add_decoration(p1, IrOp::VulkanRayPayloadInDecoration, &[Some(one)])?;
    let attribute = global(&mut b, IrOp::VulkanHitObjectAttributesDecoration, zero)?;
    global(&mut b, IrOp::VulkanHitAttributesDecoration, missing)?;
    let u64_ty = b.get_type(IrOp::UInt64Type, &[])?;
    let wide = b.get_int_value(u64_ty, 0x1_0000_0001)?;
    let c0 = global(&mut b, IrOp::VulkanCallablePayloadDecoration, zero)?;
    let c1 = global(&mut b, IrOp::VulkanCallablePayloadInDecoration, one)?;
    let negative = b.get_default_int_value(-1)?;
    global(&mut b, IrOp::VulkanCallablePayloadDecoration, negative)?;
    let f = b.create_func()?;
    let signature = b.get_func_type(v, &[i], None)?;
    b.set_full_type(f, signature)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let block = b.emit_block()?;
    let dynamic = b.emit_param(Some(i))?;
    b.module_mut().set_source_loc(dynamic, loc(8))?;
    let assembly = b.emit_spirv_asm(Some(v))?;
    b.set_insert_location(InsertLocation::AtEnd(assembly));
    let opcode = b.emit_spirv_asm_operand_literal(zero)?;
    let first = b.emit_spirv_asm_operand_ray_payload_from_location(zero)?;
    let args = [
        first,
        b.emit_spirv_asm_operand_ray_payload_from_location(one)?,
        b.emit_spirv_asm_operand_ray_attribute_from_location(zero)?,
        b.emit_spirv_asm_operand_ray_callable_from_location(zero)?,
        b.emit_spirv_asm_operand_ray_callable_from_location(wide)?,
        b.emit_spirv_asm_operand_ray_attribute_from_location(missing)?,
        b.emit_spirv_asm_operand_ray_callable_from_location(dynamic)?,
        first,
    ]
    .map(Some);
    let inst = b.emit_spirv_asm_inst(opcode, &args)?;
    b.set_insert_location(InsertLocation::AtEnd(block));
    b.emit_return()?;
    replace_location_intrinsics_with_raytracing_object(&mut m, &mut sink)?;
    replace_location_intrinsics_with_raytracing_object(&mut m, &mut sink)?;
    for child in m.children(assembly)? {
        assert!(!is_ray_tracing_location_operand(m.require(child)?.op()));
    }
    let inst = m.require(inst)?;
    for (index, expected) in [p0, p1, attribute, c0, c1, zero, zero, p0]
        .into_iter()
        .enumerate()
    {
        let value = m.require(inst.required_operand(index + 1)?)?;
        write!(
            output,
            "{}{}{}",
            u8::from(value.op() == IrOp::SPIRVAsmOperandInst),
            u8::from(value.operand(0) == Some(expected)),
            u8::from(value.full_type() == m.require(expected)?.full_type())
        )
        .unwrap();
    }
    writeln!(
        output,
        "{} {}",
        u8::from(inst.operand(1) == inst.operand(8)),
        sink.error_count()
    )
    .unwrap();
    output.push_str(std::str::from_utf8(sink.output()).unwrap());
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-ray-locations")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_dll_signatures_and_wrappers() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_dll_export::generate_dll_export_funcs,
        ir_dll_import::generate_dll_import_funcs,
        ir_layout::LayoutTarget,
        ir_marshal_native_call::*,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let target = LayoutTarget::new(compile_target::CPP_SOURCE, &CompilerOptionSet::default());
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"native.slang".to_vec()),
        b"bad import\nbad export\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |offset| view.read().unwrap().range().loc_at(offset).unwrap();
    let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let f = b.get_type(IrOp::FloatType, &[])?;
    let string = b.get_type(IrOp::StringType, &[])?;
    let com = b.create_interface_type(&[])?;
    b.add_decoration(com, IrOp::ComInterfaceDecoration, &[])?;
    let plain = b.create_interface_type(&[])?;
    let object = b.create_class_type()?;
    let four = b.get_default_int_value(4)?;
    let array = b.get_array_type_base(IrOp::ArrayType, i, Some(four), None)?;
    let unsized_array = b.get_array_type_base(IrOp::UnsizedArrayType, i, None, None)?;
    let node = |b: &mut IrBuilder<'_>, last| -> Result<InstId, IrError> {
        let structure = b.create_struct_type()?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(structure)])?;
        for ty in [ptr, last] {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(structure), key, ty)?;
        }
        Ok(structure)
    };
    let supported = node(&mut b, array)?;
    let managed = node(&mut b, string)?;
    let make =
        |b: &mut IrBuilder<'_>, result: InstId, args: &[InstId]| -> Result<InstId, IrError> {
            let func = b.create_func()?;
            let ty = b.get_func_type(result, args, None)?;
            b.set_full_type(func, ty)?;
            Ok(func)
        };
    let params = [
        string,
        b.get_type(IrOp::PtrType, &[Some(supported)])?,
        b.get_type(IrOp::OutParamType, &[Some(i)])?,
        b.get_type(IrOp::NativeStringType, &[])?,
        b.get_type(IrOp::TupleType, &[Some(i), Some(f)])?,
        array,
        com,
        b.get_type(IrOp::ComPtrType, &[Some(com)])?,
        b.get_type(IrOp::NativePtrType, &[Some(com)])?,
    ];
    let valid = make(&mut b, supported, &params)?;
    let method = make(&mut b, i, &[object, i])?;
    let mut output = Vec::new();
    write!(
        output,
        "{}{}",
        u8::from(is_function_signature_valid_for_native_call(
            b.module(),
            valid,
            &mut sink
        )?),
        u8::from(is_com_method_signature_valid_for_native_call(
            b.module(),
            method,
            &mut sink
        )?)
    )
    .unwrap();
    let native_array = get_native_type(&mut b, array)?;
    let native_array = b.module().require(native_array)?;
    writeln!(
        output,
        " {} {}",
        native_array.op().raw(),
        native_array.operand_count()
    )
    .unwrap();
    let out_string = b.get_type(IrOp::OutParamType, &[Some(string)])?;
    let bad_import = make(&mut b, string, &[plain, out_string, unsized_array])?;
    let ptr_string = b.get_type(IrOp::PtrType, &[Some(string)])?;
    let tuple = b.get_type(IrOp::TupleType, &[Some(i), Some(com)])?;
    let bad_export = make(&mut b, object, &[managed, ptr_string, tuple])?;
    for (func, offset, name) in [
        (bad_import, 0, b"badImport".as_slice()),
        (bad_export, 11, b"badExport"),
    ] {
        b.module_mut().set_source_loc(func, loc(offset))?;
        let text = b.get_string_value(name)?;
        b.add_decoration(func, IrOp::NameHintDecoration, &[Some(text)])?;
    }
    let import =
        |b: &mut IrBuilder<'_>, func, library: &[u8], symbol: &[u8]| -> Result<(), IrError> {
            let lib = b.get_string_value(library)?;
            let name = b.get_string_value(symbol)?;
            b.add_decoration(func, IrOp::DllImportDecoration, &[Some(lib), Some(name)])?;
            Ok(())
        };
    let export = |b: &mut IrBuilder<'_>, func, symbol: &[u8]| -> Result<(), IrError> {
        let name = b.get_string_value(symbol)?;
        b.add_decoration(func, IrOp::DllExportDecoration, &[Some(name)])?;
        Ok(())
    };
    import(&mut b, bad_import, b"lib", b"bad")?;
    export(&mut b, bad_export, b"bad")?;
    let local = make(&mut b, i, &[i, f])?;
    let remote = make(&mut b, i, &[string, i])?;
    let again = make(&mut b, i, &[i])?;
    import(&mut b, local, b"", b"local")?;
    import(&mut b, remote, b"lib", b"remote")?;
    import(&mut b, again, b"other", b"again")?;
    let original = make(&mut b, i, &[string, i])?;
    b.add_decoration(original, IrOp::PublicDecoration, &[])?;
    b.add_decoration(original, IrOp::KeepAliveDecoration, &[])?;
    export(&mut b, original, b"exported")?;
    let transfer = make(&mut b, com, &[com])?;
    export(&mut b, transfer, b"transfer")?;
    generate_dll_import_funcs(&mut m, target, &mut sink)?;
    generate_dll_export_funcs(&mut m, &mut sink)?;
    writeln!(
        output,
        "{} {}{}{}{}",
        sink.error_count(),
        u8::from(m.children(bad_import)?.next().is_none()),
        u8::from(
            m.find_decoration(bad_export, IrOp::DllExportDecoration)?
                .is_some()
        ),
        u8::from(
            m.find_decoration(original, IrOp::PublicDecoration)?
                .is_none()
        ),
        u8::from(
            m.find_decoration(original, IrOp::KeepAliveDecoration)?
                .is_none()
        )
    )
    .unwrap();
    output.extend_from_slice(sink.output());
    let mut loaders = 0;
    for global in m.children(root)? {
        match m.require(global)?.op() {
            IrOp::Func => {
                if m.find_decoration(global, IrOp::TargetIntrinsicDecoration)?
                    .is_some()
                {
                    loaders += 1;
                }
                if m.children(global)?.next().is_some() {
                    show_function(&m, global, &sources, &mut output);
                }
            }
            IrOp::GlobalVar => show_function(&m, global, &sources, &mut output),
            _ => {}
        }
    }
    writeln!(output, "loaders {loaders}").unwrap();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let result_ty = b.get_type(IrOp::ResultType, &[Some(i), Some(f)])?;
    let result = make(&mut b, result_ty, &[i])?;
    let wrapper = generate_dll_export_wrapper_func(&mut b, result)?;
    show_function(b.module(), wrapper, &sources, &mut output);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let out = b.get_type(IrOp::OutParamType, &[Some(com)])?;
    let args = [com, out, string];
    let managed_call = make(&mut b, com, &args)?;
    let signature = data_type(b.module(), managed_call)?;
    let native = get_native_func_type(&mut b, signature)?;
    let callee = b.create_func()?;
    b.set_full_type(callee, native)?;
    let com_ptr = b.get_type(IrOp::ComPtrType, &[Some(com)])?;
    let caller = make(&mut b, com_ptr, &args)?;
    b.set_insert_location(InsertLocation::AtEnd(caller));
    b.emit_block()?;
    let args = [
        b.emit_param(Some(com))?,
        b.emit_param(Some(out))?,
        b.emit_param(Some(string))?,
    ];
    let value = marshal_native_call(&mut b, signature, native, callee, &args.map(Some))?;
    b.emit_return_value(Some(value))?;
    show_function(&m, caller, &sources, &mut output);
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-native-calls")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_com_methods_and_interface_uses() -> Result<(), crate::ir::IrDiagnosticError>
{
    use crate::{
        artifact_desc_util::ArtifactStyle,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_com_interface::lower_com_interfaces,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for style in [ArtifactStyle::Host, ArtifactStyle::Kernel] {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let string = b.get_type(IrOp::StringType, &[])?;
        let signature = b.get_func_type(i, &[i, string], None)?;
        let single = b.get_func_type(i, &[i], None)?;
        let bad = b.get_func_type(string, &[i], None)?;
        let method = b.create_struct_key()?;
        let same = b.create_struct_key()?;
        let rejected = b.create_struct_key()?;
        let absent = b.create_struct_key()?;
        let requirements = [
            b.create_interface_requirement_entry(same, Some(single))?,
            b.create_interface_requirement_entry(rejected, Some(bad))?,
            b.create_interface_requirement_entry(method, Some(signature))?,
        ];
        let iface = b.create_interface_type(&requirements.map(Some))?;
        b.add_decoration(iface, IrOp::ComInterfaceDecoration, &[])?;
        let class = b.create_class_type()?;
        let table = b.create_witness_table(iface, Some(class))?;
        let make = |b: &mut IrBuilder<'_>, ty| -> Result<InstId, IrError> {
            let f = b.create_func()?;
            b.set_full_type(f, ty)?;
            Ok(f)
        };
        let implementation = make(&mut b, signature)?;
        let keep = make(&mut b, single)?;
        let invalid = make(&mut b, bad)?;
        let name = b.get_string_value(b"invalid")?;
        b.add_decoration(invalid, IrOp::NameHintDecoration, &[Some(name)])?;
        let rewrapped = b.create_witness_table_entry(Some(table), method, Some(implementation))?;
        let unchanged = b.create_witness_table_entry(Some(table), same, Some(keep))?;
        let skip = b.create_witness_table_entry(Some(table), absent, Some(invalid))?;
        let reject = b.create_witness_table_entry(Some(table), rejected, Some(invalid))?;
        let global = b.create_global_param(Some(iface))?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(iface)])?;
        let pointer = b.create_global_param(Some(ptr))?;
        let native = b.get_type(IrOp::NativePtrType, &[Some(iface)])?;
        let managed = b.get_type(IrOp::ComPtrType, &[Some(iface)])?;
        let rtti = b.get_type(IrOp::RTTIPointerType, &[Some(iface)])?;
        let other = b.create_interface_type(&[])?;
        let untouched = b.create_global_param(Some(other))?;
        let ordinary_table = b.create_witness_table(other, Some(class))?;
        let caller = make(&mut b, signature)?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let args = [b.emit_param(Some(i))?, b.emit_param(Some(string))?].map(Some);
        let direct = b.emit_lookup_interface_method(Some(signature), table, method)?;
        let table_ty = b.module().require(table)?.full_type();
        let parent = b.emit_lookup_interface_method(table_ty, table, absent)?;
        let nested = b.emit_lookup_interface_method(Some(signature), parent, method)?;
        let ordinary = b.emit_lookup_interface_method(Some(signature), ordinary_table, method)?;
        let regular_call = b.emit_call(Some(i), ordinary, &args)?;
        let x = b.emit_call(Some(i), direct, &[None, args[1]])?;
        let y = b.emit_call(Some(i), nested, &args)?;
        let sum = b.emit_add(i, x, y)?;
        b.emit_return_value(Some(sum))?;
        lower_com_interfaces(&mut m, style, &mut sink)?;
        write!(output, "{} ", sink.error_count()).unwrap();
        let operand = |id, slot| m.require(id)?.required_operand(slot);
        let ty = |id| m.require(id)?.full_type().ok_or(IrError::InvalidOperand);
        let wrapper = operand(rewrapped, 1)?;
        let witness = m
            .find_decoration(class, IrOp::COMWitnessDecoration)?
            .unwrap();
        let first = operand(operand(sum, 0)?, 0)?;
        let second = operand(operand(sum, 1)?, 0)?;
        for check in [
            wrapper != implementation,
            operand(unchanged, 1)? == keep,
            operand(skip, 1)? == invalid,
            operand(reject, 1)? == invalid,
            operand(witness, 0)? == table,
            operand(requirements[2], 1)? == ty(direct)?,
            operand(requirements[0], 1)? == single,
            first == second,
            operand(first, 0)? == table,
            ty(global)?
                == if style == ArtifactStyle::Host {
                    managed
                } else {
                    native
                },
            operand(ty(pointer)?, 0)? == ty(global)?,
            operand(ty(table)?, 0)? == iface,
            operand(native, 0)? == iface,
            operand(managed, 0)? == iface,
            operand(rtti, 0)? == iface,
            ty(untouched)? == other,
            operand(regular_call, 0)? == ordinary,
            ty(ordinary)? == signature,
            m.require(operand(sum, 0)?)?.checked_operand(1)?.is_none(),
        ] {
            write!(output, "{}", u8::from(check)).unwrap();
        }
        output.push(b'\n');
        output.extend_from_slice(sink.output());
        show_function(&m, caller, &sources, &mut output);
        show_function(&m, wrapper, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-com-interfaces")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn inst_pass_preserves_pending_order_when_siblings_move() -> Result<(), crate::ir::IrError> {
    use crate::ir::{IrBuilder, IrError};
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let first = b.create_func()?;
    let middle = b.create_func()?;
    let last = b.create_func()?;
    let mut order = Vec::new();
    b.transact(|b| {
        b.process_all_insts(|b, id| -> Result<(), IrError> {
            if id == first {
                b.insert_with_undo(last, InsertLocation::AtEnd(first))?;
            }
            if [first, middle, last].contains(&id) {
                order.push(id);
            }
            Ok(())
        })
    })?;
    assert_eq!(order, [first, middle, last]);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_bit_field_accessors_and_expansion() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_bit_field_accessors::synthesize_bit_field_accessors,
        ir_lower_expand_type::lower_expand_type,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for (base, field, width, offset) in [
        (IrOp::UIntType, IrOp::IntType, 9, 5),
        (IrOp::Int16Type, IrOp::UInt8Type, 6, 10),
        (IrOp::UInt64Type, IrOp::UInt64Type, 64, 0),
        (IrOp::Int8Type, IrOp::Int8Type, 0, 4),
        (IrOp::UIntType, IrOp::UIntType, 0, 0),
        (IrOp::UIntPtrType, IrOp::IntPtrType, 6, 3),
    ] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let backing = b.get_type(base, &[])?;
        let ty = b.get_type(field, &[])?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, backing)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(record)])?;
        let make = |b: &mut IrBuilder<'_>, result, params: &[InstId]| -> Result<InstId, IrError> {
            let func = b.create_func()?;
            let sig = b.get_func_type(result, params, None)?;
            b.set_full_type(func, sig)?;
            let mut width = b.get_default_int_value(width)?;
            let mut offset = b.get_default_int_value(offset)?;
            if base == IrOp::Int16Type {
                width = b.get_type(IrOp::AttributedType, &[Some(width)])?;
                offset = b.get_type(IrOp::AttributedType, &[Some(offset)])?;
            }
            b.add_decoration(
                func,
                IrOp::BitFieldAccessorDecoration,
                &[Some(key), Some(width), Some(offset)],
            )?;
            Ok(func)
        };
        let getter = make(&mut b, ty, &[record])?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let setter = make(&mut b, void, &[ptr, ty])?;
        synthesize_bit_field_accessors(&mut m)?;
        show_function(&m, getter, &sources, &mut output);
        show_function(&m, setter, &sources, &mut output);
    }
    for existing in [false, true] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let pack = b.create_global_param(Some(kind))?;
        let each = b.emit_each(Some(kind), pack, None)?;
        let items = [each, i, each];
        let pattern = b.get_tuple_type(&items)?;
        let name = b.get_string_value(b"pair")?;
        b.add_decoration(pattern, IrOp::NameHintDecoration, &[Some(name)])?;
        let captures = [pack, i];
        let owner = if existing {
            let owner = b.emit_expand(Some(kind), &captures.map(Some))?;
            b.set_insert_location(InsertLocation::AtEnd(owner));
            b.emit_block()?;
            b.emit_param(Some(i))?;
            let value = b.emit_inst(IrOp::MakeTuple, Some(pattern), &items.map(Some))?;
            b.emit_yield(Some(value))?;
            owner
        } else {
            let expand = b.get_expand_type_or_val(Some(kind), pattern, &captures)?;
            b.create_global_param(Some(expand))?
        };
        lower_expand_type(&mut m)?;
        let expanded = if existing {
            owner
        } else {
            m.require(owner)?.full_type().unwrap()
        };
        let inst = m.require(expanded)?;
        writeln!(
            output,
            "{}{}{}",
            u8::from(inst.op() == IrOp::Expand),
            u8::from(inst.operand(0) == Some(pack)),
            u8::from(inst.operand(1) == Some(i))
        )
        .unwrap();
        show_function(&m, expanded, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-bit-expand")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_conditional_types_and_throwing_calls()
-> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_lower_conditional_type::lower_conditional_type,
        ir_lower_error_handling::lower_error_handling,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"conditional.slang".to_vec()),
        b"type\nmake\nget\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    for mode in 0..6 {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let flag = b.get_bool_value(true)?;
        let test = match mode {
            1 | 3 => b.get_bool_value(false)?,
            2 => b.get_default_int_value(-1)?,
            4 => {
                let boolean = b.get_type(IrOp::BoolType, &[])?;
                b.create_global_param(Some(boolean))?
            }
            5 => b.get_default_int_value(0)?,
            _ => flag,
        };
        let inner = b.get_type(IrOp::ConditionalType, &[Some(i), Some(test)])?;
        b.set_inst_source_loc(inner, loc(0))?;
        let outer = b.get_type(IrOp::ConditionalType, &[Some(inner), Some(flag)])?;
        let global = b.create_global_param(Some(outer))?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i, inner], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let param = b.emit_param(Some(inner))?;
        let make = b.emit_inst(IrOp::MakeConditionalValue, Some(inner), &[Some(input)])?;
        b.set_inst_source_loc(make, loc(5))?;
        let get = b.emit_inst(IrOp::GetConditionalValue, Some(i), &[Some(make)])?;
        b.set_inst_source_loc(get, loc(10))?;
        // A raw read without a result type must preserve that slot on the poison.
        let read_ty = (mode != 5).then_some(i);
        let from_param = b.emit_inst(IrOp::GetConditionalValue, read_ty, &[Some(param)])?;
        let sum = b.emit_add(i, get, from_param)?;
        b.emit_return_value(Some(sum))?;
        if mode >= 3 {
            m.insert(f, InsertLocation::Before(inner))?;
        }
        lower_conditional_type(&mut m, &mut sink)?;
        let lowered = m.require(global)?.full_type();
        writeln!(
            output,
            "{} {}{}",
            sink.error_count(),
            u8::from(lowered == m.require(param)?.full_type()),
            u8::from(lowered == Some(i))
        )
        .unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, f, &sources, &mut output);
    }
    for (bound, nullable) in [(false, false), (true, false), (true, true)] {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let error = b.get_type(IrOp::UIntType, &[])?;
        let attr = b.get_attr(IrOp::FuncThrowTypeAttr, &[Some(error)])?;
        let sig = b.get_func_type(i, &[i], Some(attr))?;
        let callee = b.create_func()?;
        b.set_full_type(callee, sig)?;
        let caller = b.create_func()?;
        let caller_ty = if bound {
            sig
        } else {
            b.get_func_type(i, &[i], None)?
        };
        b.set_full_type(caller, caller_ty)?;
        b.set_insert_location(InsertLocation::AtEnd(callee));
        b.emit_block()?;
        let param = b.emit_param(Some(i))?;
        b.emit_return_value((!nullable).then_some(param))?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let arg = b.emit_param(Some(i))?;
        let success = b.create_block()?;
        let failure = b.create_block()?;
        let call = b.emit_try_call(Some(v), success, failure, callee, &[Some(arg)])?;
        let name = b.get_string_value(b"attempt")?;
        b.add_decoration(call, IrOp::NameHintDecoration, &[Some(name)])?;
        b.insert_block(success)?;
        let value = b.emit_param(Some(i))?;
        b.emit_return_value(Some(value))?;
        b.insert_block(failure)?;
        if bound {
            let err = b.emit_param(Some(error))?;
            b.emit_throw((!nullable).then_some(err))?;
        } else {
            let missing = b.get_default_int_value(-1)?;
            b.emit_return_value(Some(missing))?;
        }
        lower_error_handling(&mut m, &mut sink)?;
        writeln!(
            output,
            "{} {}",
            sink.error_count(),
            u8::from(m.require(callee)?.full_type() == m.require(caller)?.full_type())
        )
        .unwrap();
        show_function(&m, callee, &sources, &mut output);
        show_function(&m, caller, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-conditional-errors")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_dynamic_resource_heaps() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, LayoutResourceKind as Kind},
        ir_lower_dynamic_resource_heap::{
            lower_dynamic_resource_heap, lower_untyped_resource_handle_to_uint,
        },
        ir_util::find_var_layout,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..3 {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(if mode == 2 {
            b"spirv"
        } else {
            b"hlsl"
        }));
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let u = b.get_type(IrOp::UIntType, &[])?;
        let array = b.get_type(IrOp::UnsizedArrayType, &[Some(u)])?;
        let bindings = [b.get_default_int_value(0)?, b.get_default_int_value(23)?];
        let mut heaps = Vec::new();
        if mode != 0 {
            for index in bindings {
                heaps.push(b.emit_inst(
                    IrOp::GetDynamicResourceHeap,
                    Some(array),
                    &[Some(index)],
                )?);
            }
        }
        let f = b.create_func()?;
        let sig = b.get_func_type(u, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let mut reads = Vec::new();
        for &heap in &heaps {
            reads.push(b.emit_inst(IrOp::GetElement, Some(u), &[Some(heap), Some(bindings[0])])?);
        }
        let result = if mode != 0 {
            b.emit_add(u, reads[0], reads[1])?
        } else {
            b.get_int_value(u, 0)?
        };
        b.emit_return_value(Some(result))?;
        lower_dynamic_resource_heap(&mut m, &caps, (mode == 2).then_some(13), &mut sink)?;
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        for (heap, read) in heaps.into_iter().zip(reads) {
            let value = m.require(read)?.required_operand(0)?;
            let inst = m.require(value)?;
            write!(
                output,
                "{}{}",
                u8::from(value == heap),
                u8::from(inst.full_type() == Some(array))
            )
            .unwrap();
            if let Some(layout) = find_var_layout(&m, value)? {
                let size = m
                    .type_layout_find_size_attr(
                        m.var_layout_type(layout)?,
                        Kind::DescriptorTableSlot,
                    )?
                    .unwrap();
                let name = m.find_decoration(value, IrOp::NameHintDecoration)?.unwrap();
                let name = m.string_value(m.require(name)?.required_operand(0)?)?;
                write!(
                    output,
                    "{}{}{}",
                    u8::from(inst.op() == IrOp::GlobalParam),
                    u8::from(name == b"__slang_resource_heap"),
                    u8::from(m.type_size_attr_size(size)?.is_infinite())
                )
                .unwrap();
                for kind in [Kind::RegisterSpace, Kind::DescriptorTableSlot] {
                    let attr = m.var_layout_find_offset_attr(layout, kind)?.unwrap();
                    write!(output, " {}", m.var_offset_attr_values(attr)?.0).unwrap();
                }
            }
            output.push(b'\n');
        }
    }
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let u = b.get_type(IrOp::UIntType, &[])?;
    let res = b.get_type(IrOp::UntypedResourceHandleType, &[])?;
    let sampler = b.get_type(IrOp::UntypedSamplerHandleType, &[])?;
    let a = b.create_global_param(Some(res))?;
    let c = b.create_global_param(Some(sampler))?;
    let f = b.create_func()?;
    let sig = b.get_func_type(u, &[u], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    let param = b.emit_param(Some(u))?;
    let r = b.emit_inst(
        IrOp::CastUIntToUntypedResourceHandle,
        Some(res),
        &[Some(param)],
    )?;
    let ri = b.emit_inst(IrOp::CastUntypedResourceHandleToUInt, Some(u), &[Some(r)])?;
    let s = b.emit_inst(
        IrOp::CastUIntToUntypedSamplerHandle,
        Some(sampler),
        &[Some(ri)],
    )?;
    let si = b.emit_inst(IrOp::CastUntypedSamplerHandleToUInt, Some(u), &[Some(s)])?;
    let sum = b.emit_add(u, si, ri)?;
    b.emit_return_value(Some(sum))?;
    lower_untyped_resource_handle_to_uint(&mut m)?;
    for check in [
        m.require(a)?.full_type() == Some(u),
        m.require(c)?.full_type() == Some(u),
        m.require(sum)?.operand(0) == Some(param),
        m.require(sum)?.operand(1) == Some(param),
    ] {
        write!(output, "{}", u8::from(check)).unwrap();
    }
    output.push(b'\n');
    show_function(&m, f, &sources, &mut output);
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-resource-heap")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_composite_selects() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_legalize_composite_select::legalize_non_vector_composite_select,
    };
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..5 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let n = b.get_default_int_value(2)?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let layout = b.get_int_value(u, 0)?;
        let shape = [i, n, n, layout].map(Some);
        let ty = match mode {
            0 => i,
            1 => b.get_type(IrOp::VectorType, &shape[..2])?,
            2 => b.get_type(IrOp::MatrixType, &shape)?,
            3 => b.get_type(IrOp::ArrayType, &shape[..2])?,
            _ => {
                let record = b.create_struct_type()?;
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(record), key, i)?;
                record
            }
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[boolean, ty, ty], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let mut args = [
            b.emit_param(Some(boolean))?,
            b.emit_param(Some(ty))?,
            b.emit_param(Some(ty))?,
        ]
        .map(Some);
        let first = b.emit_inst(IrOp::Select, Some(ty), &args)?;
        args[2] = Some(first);
        let second = b.emit_inst(IrOp::Select, Some(ty), &args)?;
        let other = b.create_block()?;
        b.emit_branch(other, &[])?;
        b.insert_block(other)?;
        args[2] = Some(second);
        if mode == 4 {
            args[0] = None;
        }
        let third = b.emit_inst(IrOp::Select, Some(ty), &args)?;
        b.emit_return_value(Some(third))?;
        legalize_non_vector_composite_select(&mut m)?;
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-composite-select")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_vector_and_empty_array_legalization() -> Result<(), crate::ir::IrError> {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_legalize_empty_array::legalize_empty_array,
        ir_legalize_vector_types::legalize_vector_types,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..5 {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let n = b.get_default_int_value(mode % 3)?;
        let n = if mode == 1 {
            b.get_type(IrOp::AttributedType, &[Some(n)])?
        } else {
            n
        };
        let array = mode >= 3;
        let ty = b.get_type(
            if array {
                IrOp::ArrayType
            } else {
                IrOp::VectorType
            },
            &[Some(i), Some(n)],
        )?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(ty)])?;
        let ip = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let two = b.get_default_int_value(2)?;
        let wide = b.get_type(IrOp::VectorType, &[Some(i), Some(two)])?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[ty, ptr, i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let value = b.emit_param(Some(ty))?;
        let dest = b.emit_param(Some(ptr))?;
        let scalar = b.emit_param(Some(i))?;
        let read = b.emit_inst(IrOp::GetElement, Some(i), &[Some(value), Some(zero)])?;
        let addr = b.emit_inst(IrOp::GetElementPtr, Some(ip), &[Some(dest), Some(zero)])?;
        let load = b.emit_load(addr)?;
        b.emit_store(addr, scalar)?;
        if array {
            b.emit_inst(IrOp::MakeArrayFromElement, Some(ty), &[Some(scalar)])?;
            if mode == 3 {
                b.emit_inst(IrOp::MakeArray, Some(ty), &[])?;
                let typed = b.emit_inst(IrOp::ArrayType, Some(ty), &[Some(i), Some(one)])?;
                b.emit_inst(IrOp::MakeArray, Some(typed), &[Some(scalar)])?;
                b.emit_inst(IrOp::MakeArrayFromElement, Some(typed), &[Some(scalar)])?;
                let poison = b.get_poison(i)?;
                for target in [poison, read] {
                    b.emit_inst(IrOp::Annotation, None, &[Some(target), Some(one), Some(zero)])?;
                }
            }
            b.emit_inst(IrOp::AtomicAdd, Some(i), &[Some(addr), Some(scalar)])?;
            b.emit_inst(IrOp::AtomicStore, None, &[Some(addr), Some(scalar)])?;
            let image = b.get_poison(ip)?;
            b.emit_inst(
                IrOp::ImageSubscript,
                Some(ip),
                &[Some(image), Some(zero), None],
            )?;
            b.emit_inst(
                IrOp::ImageLoad,
                Some(i),
                &[Some(image), Some(zero), None, None],
            )?;
            b.emit_inst(
                IrOp::ImageStore,
                None,
                &[Some(image), Some(zero), Some(scalar)],
            )?;
            let key = b.create_struct_key()?;
            let field = b.emit_inst(IrOp::FieldAddress, Some(ptr), &[Some(dest), Some(key)])?;
            b.emit_load(field)?;
        } else {
            let made = b.emit_make_vector_from_scalar(ty, scalar)?;
            b.emit_swizzle(i, made, &[Some(zero)])?;
            b.emit_swizzle(wide, made, &[Some(zero), Some(zero)])?;
            b.emit_inst(
                IrOp::SwizzledStore,
                None,
                &[Some(dest), Some(scalar), Some(zero)],
            )?;
            let vec = b.emit_make_vector(Some(ty), &[Some(scalar); 2][..mode as usize])?;
            b.emit_inst(IrOp::GetElement, Some(i), &[Some(vec), Some(zero)])?;
            if mode == 1 {
                let nested = b.get_type(IrOp::VectorType, &[Some(ty), Some(one)])?;
                let outer = b.emit_make_vector(Some(nested), &[Some(vec)])?;
                b.emit_inst(IrOp::GetElement, Some(ty), &[Some(outer), Some(zero)])?;
            }
        }
        let sum = b.emit_add(i, read, load)?;
        b.emit_return_value(Some(sum))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(generic));
        b.emit_block()?;
        let arg = b.emit_param(Some(ty))?;
        let untouched = b.emit_inst(IrOp::GetElement, Some(i), &[Some(arg), Some(zero)])?;
        let ret = b.emit_return_value(Some(untouched))?;
        if array {
            legalize_empty_array(&mut m, &mut sink)?;
        } else {
            legalize_vector_types(&mut m, &mut sink)?;
        }
        let kept = m.require(ret)?.operand(0) == Some(untouched);
        writeln!(output, "{}{}", sink.error_count(), u8::from(kept)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-shape-legalization")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ssbo_and_cooperative_vectors() -> Result<(), crate::ir::IrDiagnosticError>
{
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_lower_coopvec::lower_cooperative_vectors, ir_lower_glsl_ssbo_types::*,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"storage.slang".to_vec()),
        b"buffer\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let mut output = Vec::new();
    for pointers in [false, true] {
        for mode in 0..6 {
            let mut m = IrModule::new();
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let array = b.get_type(IrOp::UnsizedArrayType, &[(mode != 5).then_some(i)])?;
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            if mode == 2 {
                let prefix = b.create_struct_key()?;
                b.create_struct_field(Some(record), prefix, i)?;
            }
            if mode != 3 {
                b.create_struct_field(Some(record), key, if mode == 1 { i } else { array })?;
            }
            let layout = b.get_type(IrOp::ScalarBufferLayoutType, &[])?;
            let args = [Some(record), Some(layout)];
            let ty = b.get_type(
                IrOp::GLSLShaderStorageBufferType,
                &args[..if mode == 4 { 1 } else { 2 }],
            )?;
            b.set_inst_source_loc(ty, view.read().unwrap().range().loc_at(0).unwrap())?;
            let global = b.create_global_param(Some(ty))?;
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[], None)?;
            b.set_full_type(f, sig)?;
            let identity = b.add_decoration(f, IrOp::DependsOnDecoration, &[Some(global)])?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let ip = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let zero = b.get_default_int_value(0)?;
            let value = if mode == 1 {
                let ptr = b.emit_inst(IrOp::FieldAddress, Some(ip), &[Some(global), Some(key)])?;
                b.emit_load(ptr)?
            } else if mode != 3 {
                let ap = b.get_type(IrOp::PtrType, &[Some(array)])?;
                let field =
                    b.emit_inst(IrOp::FieldAddress, Some(ap), &[Some(global), Some(key)])?;
                let three = b.get_default_int_value(3)?;
                let ptr =
                    b.emit_inst(IrOp::GetElementPtr, Some(ip), &[Some(field), Some(three)])?;
                let other = b.emit_inst(IrOp::GetElementPtr, Some(ip), &[Some(field), None])?;
                let x = b.emit_load(ptr)?;
                let y = b.emit_load(other)?;
                b.emit_add(i, x, y)?
            } else {
                zero
            };
            b.emit_return_value(Some(value))?;
            if pointers {
                lower_glsl_shader_storage_buffer_objects_to_pointers(&mut m, &mut sink)
                    .unwrap_or_else(|err| panic!("SSBO pointers mode {mode}: {err:?}"));
            } else {
                lower_glsl_shader_storage_buffer_objects_to_structured_buffers(&mut m, &mut sink)
                    .unwrap_or_else(|err| panic!("SSBO structured_buffers mode {mode}: {err:?}"));
            }
            if mode == 5 {
                let load = m.require(value)?.required_operand(0)?;
                let address = m.require(load)?.required_operand(0)?;
                let ptr = m.require(address)?.full_type().unwrap();
                write!(output, "{} ", u8::from(m.require(ptr)?.operand(0).is_none())).unwrap();
            }
            let lowered = m.require(m.require(global)?.full_type().unwrap())?;
            writeln!(
                output,
                "{} {} {} {}{}{}",
                sink.error_count(),
                lowered.op().raw(),
                lowered.operand_count(),
                u8::from(lowered.operand(0) == Some(record)),
                u8::from(lowered.operand_count() > 1 && lowered.operand(1) == Some(layout)),
                u8::from(m.require(identity)?.operand(0) == Some(global))
            )
            .unwrap();
            output.extend_from_slice(sink.output());
            show_function(&m, f, &sources, &mut output);
        }
    }
    for lanes in [0, 2] {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let n = b.get_default_int_value(lanes)?;
        let cv = b.get_type(IrOp::CoopVectorType, &[Some(i), Some(n)])?;
        let float = b.get_type(IrOp::FloatType, &[])?;
        let floats = b.get_type(IrOp::CoopVectorType, &[Some(float), Some(n)])?;
        let f = b.create_func()?;
        let sig = b.get_func_type(cv, &[cv, cv, i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_param(Some(cv))?;
        let c = b.emit_param(Some(cv))?;
        let scale = b.emit_param(Some(i))?;
        let made = b.emit_inst(
            IrOp::MakeCoopVector,
            Some(cv),
            &[Some(scale); 2][..lanes as usize],
        )?;
        let sum = b.emit_add(cv, a, c)?;
        let mul = b.emit_mul(cv, sum, scale)?;
        b.emit_inst(IrOp::CastIntToFloat, Some(floats), &[Some(mul)])?;
        b.emit_inst(IrOp::Neg, Some(cv), &[Some(made)])?;
        b.emit_return_value(Some(mul))?;
        lower_cooperative_vectors(&mut m, &mut sink)
            .unwrap_or_else(|err| panic!("cooperative vector width {lanes}: {err:?}"));
        let result = m.function_result_type(f)?.unwrap();
        let hint = m
            .find_decoration(result, IrOp::NameHintDecoration)?
            .unwrap();
        writeln!(
            output,
            "{}{}{}",
            u8::from(Some(result) == m.require(a)?.full_type()),
            u8::from(m.require(result)?.op() == IrOp::ArrayType),
            u8::from(m.string_value(m.require(hint)?.required_operand(0)?)? == b"CoopVec")
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-buffer-coop")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_l_value_casts_and_image_stores() -> Result<(), crate::ir::IrDiagnosticError>
{
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_legalize_image_subscript::legalize_image_subscript,
        ir_lower_l_value_cast::lower_l_value_cast, profile::SourceLanguage,
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"image.slang".to_vec()),
        b"rwTexture\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let mut output = Vec::new();
    for language in [
        SourceLanguage::HLSL,
        SourceLanguage::CPP,
        SourceLanguage::GLSL,
    ] {
        for mode in 0..5 {
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let u = b.get_type(IrOp::UIntType, &[])?;
            let (from, to) = match mode {
                1 => (i, b.get_type(IrOp::FloatType, &[])?),
                2 => (b.get_vector_type(i, 2)?, b.get_vector_type(u, 2)?),
                3 => {
                    let two = b.get_default_int_value(2)?;
                    let three = b.get_default_int_value(3)?;
                    let layout = b.get_int_value(u, 0)?;
                    let from = b.get_type(IrOp::MatrixType, &[i, two, three, layout].map(Some))?;
                    let four = b.get_default_int_value(4)?;
                    let to = b.get_type(IrOp::MatrixType, &[u, four, three, layout].map(Some))?;
                    (from, to)
                }
                _ => (i, u),
            };
            let src = b.get_type(IrOp::PtrType, &[Some(from)])?;
            let dst = b.get_type(IrOp::PtrType, &[Some(to)])?;
            let f = b.create_func()?;
            let sig = b.get_func_type(to, &[src, to], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(src))?;
            let val = b.emit_param(Some(to))?;
            let name = b.get_string_value(b"destination")?;
            b.add_decoration(p, IrOp::NameHintDecoration, &[Some(name)])?;
            let cast = b.emit_inst(
                if mode == 4 {
                    IrOp::OutImplicitCast
                } else {
                    IrOp::InOutImplicitCast
                },
                Some(dst),
                &[Some(p)],
            )?;
            if mode == 0 && language == SourceLanguage::HLSL {
                let three = b.get_default_int_value(3)?;
                let flags = b.emit_out_implicit_cast(i, three)?;
                b.emit_inst(IrOp::GetEnumBarrierMemoryTypeFlags, Some(i), &[Some(flags)])?;
            }
            if mode == 0 && language == SourceLanguage::GLSL {
                let ptr = b.get_type(IrOp::PtrType, &[None])?;
                b.emit_out_implicit_cast(ptr, p)?;
            }
            b.emit_store(cast, val)?;
            let read = b.emit_load(cast)?;
            b.emit_return_value(Some(read))?;
            lower_l_value_cast(&mut m, language)?;
            show_function(&m, f, &sources, &mut output);
        }
    }
    for mode in 0..9 {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let metal = mode == 5 || mode == 6;
        let target = if metal { target::METAL } else { target::GLSL };
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let scalar = b.get_type(IrOp::FloatType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let width = match mode { 1 => 4, 8 => 0, _ => 2 };
        let texel = b.get_vector_type(scalar, width)?;
        let coord_ty = b.get_vector_type(i, if metal { 3 } else { 2 })?;
        let args = [
            texel,
            shape,
            if metal { one } else { zero },
            if mode >= 6 { one } else { zero },
            zero,
            one,
            zero,
            zero,
            zero,
        ];
        let texture = b.get_type(IrOp::TextureType, &args.map(Some))?;
        let image = b.create_global_param(Some(texture))?;
        b.set_inst_source_loc(image, view.read().unwrap().range().loc_at(0).unwrap())?;
        let f = b.create_func()?;
        let sig = b.get_func_type(v, &[coord_ty, texel, scalar, u], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let coord = b.emit_param(Some(coord_ty))?;
        let value = b.emit_param(Some(texel))?;
        let lane = b.emit_param(Some(scalar))?;
        let index = b.emit_param(Some(u))?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(texel)])?;
        let addr = b.emit_inst(
            IrOp::ImageSubscript,
            Some(ptr),
            &[Some(image), Some(coord), (mode >= 6).then_some(one)],
        )?;
        if matches!(mode, 2 | 3 | 5 | 7 | 8) {
            let ptr = b.get_type(IrOp::PtrType, &[Some(scalar)])?;
            let component = b.emit_inst(
                IrOp::GetElementPtr,
                Some(ptr),
                &[Some(addr), (mode != 8).then_some(if mode == 2 { one } else { index })],
            )?;
            b.emit_store(component, lane)?;
        } else if mode == 4 {
            b.emit_inst(
                IrOp::SwizzledStore,
                None,
                &[addr, value, one, zero].map(Some),
            )?;
        } else {
            b.emit_store(addr, value)?;
        }
        b.emit_return()?;
        legalize_image_subscript(&mut m, target, &mut sink)?;
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-store-legalization")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_stage_clones_and_late_capability_diagnostics()
-> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::{CompilerOptionName, CompilerOptionSet},
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_late_require_capability::process_late_require_capability_insts,
        ir_specialize_stage_switch::specialize_stage_switch,
        profile::{Profile, Stage},
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"stage.slang".to_vec()),
        b"main\ncall\nrequire\nother\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    let mut output = Vec::new();
    fn entry(b: &mut IrBuilder<'_>, f: InstId, stage: Stage) -> Result<(), IrError> {
        let name = b.get_string_value(b"main")?;
        let stage = b.get_default_int_value(i64::from(stage.raw()))?;
        b.add_decoration(
            f,
            IrOp::EntryPointDecoration,
            &[stage, name, name].map(Some),
        )?;
        Ok(())
    }
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let sig = b.get_func_type(i, &[], None)?;
        let mut func = || -> Result<InstId, IrError> {
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            Ok(f)
        };
        let leaf = func()?;
        let relay = func()?;
        let unused = func()?;
        let roots = [func()?, func()?, func()?, func()?];
        entry(&mut b, roots[0], Stage::Vertex)?;
        entry(&mut b, roots[1], Stage::Vertex)?;
        entry(&mut b, roots[2], Stage::Fragment)?;
        for &f in &roots[2..] {
            b.add_decoration(f, IrOp::CudaKernelDecoration, &[])?;
        }
        for f in [leaf, unused] {
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            if f == leaf {
                b.emit_call(Some(i), relay, &[])?;
            }
            let value = b.emit_get_current_stage()?;
            b.emit_return_value(Some(value))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(relay));
        b.emit_block()?;
        let call = b.emit_call(Some(i), leaf, &[])?;
        b.emit_return_value(Some(call))?;
        for f in roots {
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            b.emit_call(Some(i), relay, &[])?;
            let value = b.emit_get_current_stage()?;
            b.emit_return_value(Some(value))?;
        }
        specialize_stage_switch(&mut m)?;
        let count = m
            .children(root)?
            .filter(|&id| m.inst(id).unwrap().op() == IrOp::Func)
            .count();
        let block = |f| m.children(f).unwrap().next().unwrap();
        let first = |f| {
            m.require(m.first_ordinary_inst(block(f)).unwrap().unwrap())
                .unwrap()
        };
        writeln!(output, "{} {}", count, first(unused).op().raw()).unwrap();
        let callee = |f| first(f).required_operand(0).unwrap();
        let value = |f| {
            m.int_value(
                m.require(m.block_terminator(block(f)).unwrap().unwrap())
                    .unwrap()
                    .required_operand(0)
                    .unwrap(),
            )
            .unwrap()
        };
        for f in roots {
            let r = callee(f);
            let l = callee(r);
            writeln!(
                output,
                "{} {} {} {} {}",
                u8::from(r == callee(roots[0])),
                u8::from(l == callee(callee(roots[0]))),
                u8::from(callee(l) == r),
                value(f),
                value(l)
            )
            .unwrap();
        }
    }
    for mode in 0..6 {
        let mut m = IrModule::new();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut options = CompilerOptionSet::default();
        options.set_profile(&Profile::look_up(b"sm_6_0"));
        options.set(CompilerOptionName::RestrictiveCapabilityCheck, mode == 1);
        options.set(CompilerOptionName::IgnoreCapabilities, mode == 2);
        let required = CapabilitySet::from_capability(CapabilityName::lookup(b"_sm_6_6"));
        let target = if mode == 3 {
            required.clone()
        } else {
            CapabilitySet::from_capability(CapabilityName::lookup(b"hlsl"))
        };
        let module = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(module));
        let v = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(v, &[], None)?;
        let helper = b.create_func()?;
        b.set_full_type(helper, sig)?;
        let name = b.get_string_value(b"helper")?;
        b.add_decoration(helper, IrOp::NameHintDecoration, &[Some(name)])?;
        let caps = b.get_capability_value(&required)?;
        b.set_insert_location(InsertLocation::AtEnd(helper));
        b.emit_block()?;
        for offset in [10, 18] {
            let late = b.emit_inst(IrOp::LateRequireCapability, Some(v), &[Some(caps)])?;
            b.set_inst_source_loc(late, loc(offset))?;
        }
        b.emit_return()?;
        for n in 0..if mode == 5 { 2 } else { 1 } {
            b.set_insert_location(InsertLocation::AtEnd(module));
            let root = b.create_func()?;
            b.set_full_type(root, sig)?;
            b.set_inst_source_loc(root, loc(if n == 1 { 18 } else { 0 }))?;
            if mode == 4 {
                b.add_decoration(root, IrOp::CudaKernelDecoration, &[])?;
            } else {
                entry(&mut b, root, Stage::Compute)?;
            }
            let name = b.get_string_value(if n == 1 { b"other" } else { b"main" })?;
            b.add_decoration(root, IrOp::NameHintDecoration, &[Some(name)])?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            b.emit_block()?;
            let call = b.emit_call(Some(v), helper, &[])?;
            b.set_inst_source_loc(call, loc(5))?;
            b.emit_return()?;
        }
        process_late_require_capability_insts(&mut m, &target, &options, &mut sink)?;
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        assert_eq!(sink.error_count(), if mode == 1 { 1 } else { 0 });
        assert_eq!(
            String::from_utf8_lossy(sink.output())
                .matches("__requireCapability")
                .count(),
            match mode {
                0 | 1 => 1,
                5 => 2,
                _ => 0,
            }
        );
        show_function(&m, helper, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-stage-caps")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_indexed_regions_and_resource_construction()
-> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder,
        ir_autodiff_region::build_indexed_region_map,
        ir_detect_uninitialized_resources::detect_uninitialized_resources,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(v, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let blocks = (0..11)
            .map(|_| b.emit_block())
            .collect::<Result<Vec<_>, _>>()?;
        let flag = b.get_bool_value(true)?;
        for (index, &block) in blocks.iter().enumerate() {
            b.set_insert_location(InsertLocation::AtEnd(block));
            match index {
                0 => b.emit_loop(blocks[1], blocks[8], blocks[6], &[])?,
                1 => b.emit_if_else(flag, blocks[2], blocks[7], blocks[8])?,
                2 => b.emit_loop(blocks[3], blocks[6], blocks[4], &[])?,
                3 => b.emit_if_else(flag, blocks[4], blocks[5], blocks[6])?,
                4 => b.emit_conditional_branch(flag, blocks[3], blocks[10])?,
                10 => b.emit_branch(blocks[3], &[])?,
                5 => b.emit_branch(blocks[6], &[])?,
                6 => b.emit_branch(blocks[1], &[])?,
                7 => b.emit_branch(blocks[8], &[])?,
                _ => b.emit_return()?,
            };
        }
        let graph = build_indexed_region_map(&m, f)?;
        let index = |id| blocks.iter().position(|&b| b == id).unwrap();
        for block in blocks.iter().copied() {
            write!(output, "{}", u8::from(graph.has_mapping(block))).unwrap();
            if graph.has_mapping(block) {
                for region in graph.all_ancestor_regions(block) {
                    write!(
                        output,
                        " {}{}{}{}",
                        index(region.initializer_block(&m)?),
                        index(region.condition_block(&m)?),
                        index(region.update_block(&m)?),
                        index(region.break_block(&m)?)
                    )
                    .unwrap();
                }
            }
            writeln!(output).unwrap();
        }
    }
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"init.slang".to_vec()),
        b"struct Output\nmake()\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    for mode in 0..10 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let args = [i, shape, zero, zero, zero, zero, zero, zero, zero].map(Some);
        let texture = b.get_type(IrOp::TextureType, &args)?;
        let count = b.get_default_int_value(3)?;
        let array = b.get_type(IrOp::ArrayType, &[Some(texture), Some(count)])?;
        let nested = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(nested), key, array)?;
        let record = b.create_struct_type()?;
        if mode != 8 {
            b.set_inst_source_loc(record, loc(0))?;
            let name = b.get_string_value(b"Output")?;
            b.add_decoration(record, IrOp::NameHintDecoration, &[Some(name)])?;
        }
        let arg_type = match mode {
            1 | 2 => nested,
            3 => b.get_type(IrOp::SamplerStateType, &[])?,
            4 => b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?,
            5 => b.get_type(IrOp::GLSLImageType, &args)?,
            _ => texture,
        };
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, arg_type)?;
        let result = if mode == 6 { texture } else { record };
        let ctor = b.create_func()?;
        let count = if mode == 9 {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, array)?;
            2
        } else {
            1
        };
        let sig = b.get_func_type(result, &[arg_type, array][..count], None)?;
        b.set_full_type(ctor, sig)?;
        if mode != 7 {
            b.add_decoration(ctor, IrOp::ConstructorDecoration, &[])?;
        }
        let f = b.create_func()?;
        let sig = b.get_func_type(result, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let arg = match mode {
            1 | 2 => {
                let field = b.get_poison(array)?;
                b.emit_make_struct(Some(nested), &[Some(field)][..usize::from(mode == 2)])?
            }
            5 | 8 => b.emit_load_from_uninitialized_memory(arg_type)?,
            _ => b.get_poison(arg_type)?,
        };
        let values = [Some(arg), Some(b.get_poison(array)?)];
        let call = b.emit_call(Some(result), ctor, &values[..count])?;
        b.set_inst_source_loc(call, loc(14))?;
        b.emit_return_value(Some(call))?;
        detect_uninitialized_resources(&m, &mut sink)?;
        assert_eq!(
            sink.error_count(),
            match mode {
                0 | 1 | 5 | 6 | 8 => 1,
                9 => 2,
                _ => 0,
            }
        );
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-regions-resources")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_glsl_lifetimes_and_deferred_exits() -> Result<(), crate::ir::IrError> {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder, ir_glsl_liveness::apply_glsl_liveness,
        ir_lower_defer::lower_defer,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let v = b.get_type(IrOp::VoidType, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let sig = b.get_func_type(v, &[], None)?;
        for _ in 0..2 {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let x = b.emit_var(i, None)?;
            let y = b.emit_var(fp, None)?;
            b.emit_live_range_start(x)?;
            b.emit_live_range_start(y)?;
            b.emit_live_range_end(y)?;
            b.emit_live_range_end(x)?;
            let seven = b.get_default_int_value(7)?;
            b.emit_live_range_start(seven)?;
            let ptr = b.get_type(IrOp::PtrType, &[None])?;
            let opaque = b.get_poison(ptr)?;
            b.emit_live_range_start(opaque)?;
            b.emit_return()?;
        }
        apply_glsl_liveness(&mut m)?;
        apply_glsl_liveness(&mut m)?;
        let mut functions = 0;
        for f in m.children(root)? {
            if m.require(f)?.op() == IrOp::Func {
                show_function(&m, f, &sources, &mut output);
                functions += 1;
            }
        }
        assert_eq!(functions, 7);
    }
    for mode in 0..7 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let v = b.get_type(IrOp::VoidType, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let f = b.create_func()?;
        let mut sig = b.get_func_type(v, &[], None)?;
        let control = b.create_func()?;
        b.set_full_type(control, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(control));
        b.emit_block()?;
        b.emit_return()?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        if mode == 2 {
            let attr = b.get_attr(IrOp::FuncThrowTypeAttr, &[Some(i)])?;
            sig = b.get_func_type(v, &[], Some(attr))?;
        }
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let clean = b.emit_block()?;
        let merge = b.emit_block()?;
        let end = b.emit_block()?;
        let extra = (mode >= 4).then(|| b.emit_block()).transpose()?;
        let inner_merge = (mode == 6).then(|| b.emit_block()).transpose()?;
        b.set_insert_location(InsertLocation::AtEnd(start));
        let x = b.emit_var(i, None)?;
        b.emit_defer(clean, merge, end)?;
        b.set_insert_location(InsertLocation::AtEnd(clean));
        let value = b.emit_add(i, one, two)?;
        if mode == 5 {
            b.emit_branch(extra.unwrap(), &[])?;
            b.set_insert_location(InsertLocation::AtEnd(extra.unwrap()));
        }
        b.emit_store(x, value)?;
        b.emit_branch(merge, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(merge));
        match mode {
            0 => b.emit_return()?,
            1 => {
                b.emit_discard()?;
                b.emit_return()?
            }
            2 => b.emit_throw(Some(one))?,
            3 => b.emit_branch(end, &[])?,
            4 => {
                let flag = b.get_bool_value(true)?;
                b.emit_conditional_branch(flag, end, extra.unwrap())?;
                b.set_insert_location(InsertLocation::AtEnd(extra.unwrap()));
                b.emit_branch(end, &[])?
            }
            5 => {
                let message = b.get_string_value(b"defer cleanup")?;
                b.emit_inst(IrOp::Abort, Some(v), &[Some(message)])?;
                b.emit_store(x, two)?;
                b.emit_return()?
            }
            6 => {
                let cleanup = extra.unwrap();
                let after = inner_merge.unwrap();
                b.emit_defer(cleanup, after, end)?;
                b.set_insert_location(InsertLocation::AtEnd(cleanup));
                b.emit_store(x, two)?;
                b.emit_branch(after, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(after));
                b.emit_branch(end, &[])?
            }
            _ => unreachable!(),
        };
        b.set_insert_location(InsertLocation::AtEnd(end));
        b.emit_return()?;
        if mode == 2 {
            crate::ir_lower_error_handling::lower_error_handling(&mut m, &mut sink)?;
        }
        let tree = m.find_or_create_dominator_tree(control)?.unwrap();
        m.find_or_create_dominator_tree(f)?;
        lower_defer(&mut m, &mut sink)?;
        writeln!(
            output,
            "{} {}{}",
            sink.error_count(),
            u8::from(m.find_dominator_tree(f).is_none()),
            u8::from(std::sync::Arc::ptr_eq(&tree, &m.find_dominator_tree(control).unwrap()))
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-lifetimes")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn malformed_defer_restores_blocks_and_cached_dominators() -> Result<(), crate::ir::IrError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_lower_defer::lower_defer,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let f = b.create_func()?;
    let void = b.get_type(IrOp::VoidType, &[])?;
    let sig = b.get_func_type(void, &[], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let entry = b.emit_block()?;
    let first = b.emit_block()?;
    let second = b.emit_block()?;
    let merge = b.emit_block()?;
    let end = b.emit_block()?;
    b.set_insert_location(InsertLocation::AtEnd(entry));
    let defer = b.emit_defer(first, merge, end)?;
    b.set_insert_location(InsertLocation::AtEnd(first));
    // No unconditional jump to the merge exists in this cleanup.
    let flag = b.get_bool_value(true)?;
    b.emit_conditional_branch(flag, second, merge)?;
    for block in [second, merge, end] {
        b.set_insert_location(InsertLocation::AtEnd(block));
        b.emit_return()?;
    }
    let original = m.children(f)?.collect::<Vec<_>>();
    let tree = m.find_or_create_dominator_tree(f)?.unwrap();
    let mut sink = DiagnosticSink::new(None, None);
    assert_eq!(lower_defer(&mut m, &mut sink), Err(IrError::InvalidControlFlow));
    assert_eq!(m.children(f)?.collect::<Vec<_>>(), original);
    assert_eq!(m.block_terminator(entry)?, Some(defer));
    assert!(std::sync::Arc::ptr_eq(&tree, &m.find_dominator_tree(f).unwrap()));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_autodiff_parameter_expansion() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_expand_autodiff_parameter_contexts::expand_autodiff_parameter_contexts,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"ctx.slang".to_vec()),
        b"ctx\ncall\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    let mut output = Vec::new();
    for mode in 0..8 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let saved = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(saved), key, i)?;
        let context = b.create_struct_type()?;
        b.add_decoration(context, IrOp::AutodiffParameterContextTypeDecoration, &[])?;
        if mode != 5 {
            for ty in [saved, i] {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(context), key, ty)?;
            }
        }
        let full = b.create_struct_type()?;
        for ty in [saved, context] {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(full), key, ty)?;
        }
        let arg = match mode {
            4 => b.get_type(IrOp::PtrType, &[Some(full)])?,
            5 => context,
            _ => full,
        };
        let f = b.create_func()?;
        let caller = b.create_func()?;
        let sig = b.get_func_type(i, &[arg, i], None)?;
        b.set_full_type(f, sig)?;
        b.set_full_type(caller, sig)?;
        b.add_decoration(caller, IrOp::PublicDecoration, &[])?;
        if mode == 1 {
            b.add_decoration(f, IrOp::PublicDecoration, &[])?;
        }
        if mode == 6 {
            b.add_decoration(caller, IrOp::DependsOnDecoration, &[Some(f)])?;
        }
        let source = b.emit_debug_source(b"ctx.slang", b"ctx", false)?;
        let name = b.get_string_value(b"ctx")?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_param(Some(arg))?;
        b.set_inst_source_loc(a, loc(0))?;
        let x = b.emit_param(Some(i))?;
        let var = b.emit_debug_var(arg, source, one, zero, scope, Some(zero))?;
        let context_name = b.get_string_value(b"context")?;
        b.add_decoration(var, IrOp::NameHintDecoration, &[Some(context_name)])?;
        b.set_inst_source_loc(var, loc(0))?;
        b.emit_debug_value(var, a)?;
        let scalar = b.emit_debug_var(i, source, one, zero, scope, Some(one))?;
        b.emit_debug_value(scalar, x)?;
        if mode == 7 {
            b.emit_call(Some(i), f, &[Some(a), Some(x)])?;
        }
        if mode == 3 {
            b.emit_generic_asm(b"asm")?;
        } else {
            b.emit_return_value(Some(x))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let mut args = [Some(b.emit_param(Some(arg))?), Some(b.emit_param(Some(i))?)];
        if mode == 5 {
            args[0] = None;
        }
        if mode == 2 {
            let helper = b.create_func()?;
            let helper_ty = b.get_func_type(i, &[sig], None)?;
            b.set_full_type(helper, helper_ty)?;
            b.emit_call(Some(i), helper, &[Some(f)])?;
        }
        if mode == 6 {
            b.emit_call(Some(i), f, &args)?;
        }
        let call = b.emit_call(Some(i), f, &args)?;
        let name = b.get_string_value(b"invoke")?;
        b.add_decoration(call, IrOp::NameHintDecoration, &[Some(name)])?;
        b.set_inst_source_loc(call, loc(4))?;
        b.emit_return_value(Some(call))?;
        m.find_or_create_dominator_tree(f)?;
        expand_autodiff_parameter_contexts(&mut m)?;
        writeln!(output, "{}", u8::from(m.find_dominator_tree(f).is_none())).unwrap();
        let count = match mode {
            0 | 6 | 7 => 4,
            5 => 1,
            _ => 2,
        };
        assert_eq!(m.entry_params(f)?.count(), count);
        assert_eq!(m.function_params(f)?.len(), count);
        show_function(&m, f, &sources, &mut output);
        show_function(&m, caller, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-autodiff-parameters")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn failed_context_expansion_restores_earlier_functions() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_expand_autodiff_parameter_contexts::expand_autodiff_parameter_contexts,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let void = b.get_type(IrOp::VoidType, &[])?;
    let empty = b.create_struct_type()?;
    b.add_decoration(empty, IrOp::AutodiffParameterContextTypeDecoration, &[])?;
    let cycle = b.create_struct_type()?;
    let key = b.create_struct_key()?;
    b.create_struct_field(Some(cycle), key, cycle)?;
    let mut original = Vec::new();
    for ty in [empty, cycle] {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let func = b.create_func()?;
        let sig = b.get_func_type(void, &[ty], None)?;
        b.set_full_type(func, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let param = b.emit_param(Some(ty))?;
        b.emit_return()?;
        original.push((func, sig, param));
    }
    let first = original[0].0;
    let tree = m.find_or_create_dominator_tree(first)?.unwrap();
    assert_eq!(
        expand_autodiff_parameter_contexts(&mut m),
        Err(IrError::CyclicDependency)
    );
    for (func, sig, param) in original {
        assert_eq!(m.data_type(func)?, Some(sig));
        assert_eq!(m.entry_params(func)?.collect::<Vec<_>>(), [param]);
    }
    assert!(std::sync::Arc::ptr_eq(
        &tree,
        &m.find_dominator_tree(first).unwrap()
    ));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_typeflow_set_conversions() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_typeflow_set::{for_each_in_set, upcast_set},
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..18 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let none = b.get_type(IrOp::NoneTypeElement, &[])?;
        let witness = b.get_type(IrOp::UninitializedWitnessTableElement, &[Some(i)])?;
        let other = b.get_type(IrOp::UninitializedWitnessTableElement, &[Some(u)])?;
        let types = [i, u, fp, none];
        let tables = [witness, other];
        for item in types.into_iter().chain(tables) {
            b.module_mut().unique_id(item)?;
        }
        let a = b.module_mut().get_singleton_set(IrOp::TypeSet, i)?;
        let ab = b
            .module_mut()
            .get_set_from_sorted_elements(IrOp::TypeSet, &types[..2])?;
        let all = b
            .module_mut()
            .get_set_from_sorted_elements(IrOp::TypeSet, &types)?;
        let w = b
            .module_mut()
            .get_singleton_set(IrOp::WitnessTableSet, witness)?;
        let ww = b
            .module_mut()
            .get_set_from_sorted_elements(IrOp::WitnessTableSet, &tables)?;
        if mode == 0 {
            let first = b.create_struct_type()?;
            let second = b.create_struct_type()?;
            let replacement = b.create_struct_type()?;
            for item in [first, second] {
                b.module_mut().unique_id(item)?;
            }
            let set = b.module_mut().get_set_from_sorted_elements(IrOp::TypeSet, &[first, second])?;
            for_each_in_set(b.module_mut(), set, |m, id| {
                if id == Some(first) {
                    m.replace_uses(second, replacement)?;
                }
                write!(output, "{} ", u8::from(id == Some(second))).unwrap();
                Ok(())
            })?;
        }
        let small = b.get_type(IrOp::UntaggedUnionType, &[Some(ab)])?;
        let big = b.get_type(IrOp::UntaggedUnionType, &[Some(all)])?;
        let (src, dst) = match mode {
            0 => (i, Some(big)),
            1 => (small, Some(big)),
            2 => {
                let empty = b.module_mut().get_singleton_set(IrOp::TypeSet, none)?;
                (
                    b.get_type(IrOp::UntaggedUnionType, &[Some(empty)])?,
                    Some(big),
                )
            }
            3 => (
                b.get_type(IrOp::SetTagType, &[Some(ab)])?,
                Some(b.get_type(IrOp::SetTagType, &[Some(all)])?),
            ),
            4 | 5 => (
                b.get_type(
                    IrOp::TaggedUnionType,
                    &[Some(w), Some(if mode == 4 { a } else { ab })],
                )?,
                Some(b.get_type(IrOp::TaggedUnionType, &[Some(ww), Some(all)])?),
            ),
            6 => {
                let n = b.get_default_int_value(2)?;
                (
                    b.get_type(IrOp::ArrayType, &[Some(small), Some(n)])?,
                    Some(b.get_type(IrOp::ArrayType, &[Some(big), Some(n)])?),
                )
            }
            7 => (
                b.get_tuple_type(&[i, small])?,
                Some(b.get_tuple_type(&[big, big])?),
            ),
            8 | 9 | 14 => {
                let src = if mode == 9 {
                    b.get_type(IrOp::OptionalNoneType, &[])?
                } else {
                    b.get_type(
                        IrOp::OptionalType,
                        &[Some(if mode == 8 { small } else { i })],
                    )?
                };
                (
                    src,
                    Some(b.get_type(
                        IrOp::OptionalType,
                        &[Some(if mode == 14 { u } else { big })],
                    )?),
                )
            }
            10 => (i, Some(u)),
            11 => (big, Some(big)),
            12 => (i, Some(b.get_attributed_type(big, &[])?)),
            13 => (i, None),
            15 => (
                b.get_type(IrOp::TaggedUnionType, &[Some(w), Some(a)])?,
                Some(b.get_type(IrOp::TaggedUnionType, &[Some(ww), None])?),
            ),
            16 | 17 => {
                let dst = if mode == 16 {
                    b.get_type(IrOp::TaggedUnionType, &[Some(w), Some(a)])?
                } else {
                    b.get_type(IrOp::SetTagType, &[Some(ab)])?
                };
                (b.get_attributed_type(dst, &[])?, Some(dst))
            }
            _ => unreachable!(),
        };
        let f = b.create_func()?;
        let void = b.get_type(IrOp::VoidType, &[])?;
        let sig = b.get_func_type(void, &[src], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let mut arg = b.emit_param(Some(src))?;
        if mode == 10 {
            arg = b.emit_default_construct_raw(src)?;
        }
        let result = upcast_set(&mut b, arg, dst)?;
        b.emit_return()?;
        writeln!(
            output,
            "{} {} {}",
            mode,
            u8::from(arg == result),
            m.require(m.data_type(result)?.unwrap())?.op().raw()
        )
        .unwrap();
        for func in m.children(root)? {
            if m.require(func)?.op() == IrOp::Func {
                show_function(&m, func, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-upcasts")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_matrix_buffer_wrappers() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_wrap_structured_buffers::wrap_structured_buffers_of_matrices};
    use crate::type_system_shared::{AccessQualifier, AddressSpace};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for layout_value in [1, 2] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let scalar = b.get_type(IrOp::FloatType, &[])?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let layout = b.get_type(IrOp::ScalarBufferLayoutType, &[])?;
        let rows = b.get_default_int_value(2)?;
        let cols = b.get_default_int_value(3)?;
        let order = b.get_default_int_value(layout_value)?;
        let mat = b.get_type(IrOp::MatrixType, &[scalar, rows, cols, order].map(Some))?;
        let args = [mat, layout].map(Some);
        let read_type = b.get_type(IrOp::HLSLStructuredBufferType, &args)?;
        let write_type = b.get_type(IrOp::HLSLRWStructuredBufferType, &args)?;
        let default_layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let alt_ty = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(mat), Some(default_layout)])?;
        let alt = b.create_global_param(Some(alt_ty))?;
        let read = b.create_global_param(Some(read_type))?;
        let write = b.create_global_param(Some(write_type))?;
        let plain = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(scalar)])?;
        let control = b.create_global_param(Some(plain))?;
        let f = b.create_func()?;
        let sig = b.get_func_type(mat, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let status = b.emit_var(uint, None)?;
        let mut operands = [read, zero, status].map(Some);
        let value = b.emit_inst(IrOp::StructuredBufferLoad, Some(mat), &operands[..2])?;
        b.emit_inst(IrOp::StructuredBufferLoadStatus, Some(mat), &operands)?;
        operands[0] = Some(write);
        b.emit_inst(IrOp::RWStructuredBufferLoadStatus, Some(mat), &operands)?;
        b.emit_inst(IrOp::RWStructuredBufferLoad, Some(mat), &operands[..2])?;
        let ptr_ty = if layout_value == 2 {
            b.get_pointer_type(
                IrOp::PtrType,
                mat,
                AccessQualifier::ReadWrite,
                AddressSpace::StorageBuffer,
                Some(default_layout),
            )?
        } else {
            b.get_type(IrOp::PtrType, &[Some(mat)])?
        };
        let ptr = b.emit_inst(
            IrOp::RWStructuredBufferGetElementPtr,
            Some(ptr_ty),
            &operands[..2],
        )?;
        let load = b.emit_load(ptr)?;
        operands[2] = Some(value);
        let void = b.get_type(IrOp::VoidType, &[])?;
        b.emit_inst(IrOp::RWStructuredBufferStore, Some(void), &operands)?;
        b.emit_return_value(Some(value))?;
        wrap_structured_buffers_of_matrices(&mut m)?;
        let buffer = |id| {
            m.require(m.require(id).unwrap().full_type().unwrap())
                .unwrap()
        };
        let other = buffer(alt).required_operand(0)?;
        let left = buffer(read).required_operand(0)?;
        let right = buffer(write).required_operand(0)?;
        let field = |id| m.require(m.children(id).unwrap().next().unwrap()).unwrap();
        writeln!(
            output,
            "{}{}{}{}{}{}{}{} {} {}",
            u8::from(left != other),
            u8::from(field(left).operand(0) == field(other).operand(0)),
            buffer(ptr).operand_count(),
            u8::from(m.require(m.require(load)?.required_operand(0)?)?.full_type() == Some(ptr_ty)),
            u8::from(left != right),
            u8::from(field(left).operand(0) == field(right).operand(0)),
            u8::from(field(left).operand(1) == Some(mat)),
            u8::from(buffer(control).operand(0) == Some(scalar)),
            buffer(read).operand_count(),
            buffer(write).operand_count()
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-matrix-buffers")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_autodiff_address_elimination() -> Result<(), crate::ir::IrDiagnosticError>
{
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_addr_inst_elimination::eliminate_address_insts,
        type_system_shared::{AccessQualifier, AddressSpace},
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"addr.slang".to_vec()),
        b"read\nwrite\ncall\nother\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    for mode in 0..12 {
        let mut m = IrModule::new();
        let module = m.root();
        let mut b = IrBuilder::new(&mut m);
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        b.set_insert_location(InsertLocation::AtEnd(module));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let array = b.get_type(IrOp::ArrayType, &[Some(i), Some(two)])?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, array)?;
        if mode == 6 {
            b.add_decoration(record, IrOp::NonCopyableTypeDecoration, &[])?;
        }
        let callee = b.create_func()?;
        let arg_type = if mode == 2 {
            b.get_type(IrOp::BorrowInOutParamType, &[Some(i)])?
        } else {
            b.get_ref_param_type(i, AccessQualifier::ReadWrite, AddressSpace::Generic)?
        };
        let sig = b.get_func_type(v, &[arg_type, arg_type], None)?;
        b.set_full_type(callee, sig)?;
        let f = b.create_func()?;
        let input = match mode {
            3 => Some(b.get_ref_param_type(
                record,
                AccessQualifier::ReadWrite,
                AddressSpace::Generic,
            )?),
            4 => Some(b.get_borrow_in_param_type(record, AddressSpace::Generic, false)?),
            5 => Some(b.get_type(IrOp::PtrType, &[Some(record)])?),
            _ => None,
        };
        let sig = b.get_func_type(v, input.as_slice(), None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let root = if input.is_some() {
            b.emit_param(input)?
        } else {
            b.emit_var(record, (mode == 7).then_some(AddressSpace::UserPointer))?
        };
        if mode == 10 {
            let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let slot = b.emit_var(ptr, None)?;
            let loaded = b.emit_load(slot)?;
            b.set_inst_source_loc(loaded, loc(0))?;
            b.emit_load(loaded)?;
        } else if mode == 6 || mode == 7 {
            b.emit_load(root)?;
            let address = b.emit_get_address(Some(i), root)?;
            b.set_inst_source_loc(address, loc(16))?;
        } else {
            let field = b.emit_field_address(root, key)?;
            let first = b.emit_element_address(field, zero)?;
            let other = if mode == 11 {
                let local = b.emit_var(record, None)?;
                b.emit_field_address(local, key)?
            } else {
                field
            };
            let second = b.emit_element_address(other, one)?;
            match mode {
                0 | 9 => {
                    let read = b.emit_load(first)?;
                    b.set_inst_source_loc(read, loc(0))?;
                    let store = b.emit_store(second, (mode != 9).then_some(read))?;
                    b.set_inst_source_loc(store, loc(5))?;
                }
                8 => {
                    let hint = b.get_string_value(b"element")?;
                    b.add_decoration(first, IrOp::NameHintDecoration, &[Some(hint)])?;
                    let load = b.emit_load(first)?;
                    b.set_inst_source_loc(load, loc(0))?;
                    b.emit_atomic_store(first, one, zero)?;
                    b.emit_get_offset_ptr(first, one)?;
                    let address = b.emit_get_address(Some(i), first)?;
                    b.set_inst_source_loc(address, loc(16))?;
                }
                _ => {
                    let args = [Some(first), Some(second)];
                    let call = b.emit_call(Some(v), callee, &args)?;
                    b.set_inst_source_loc(call, loc(11))?;
                    if mode == 1 {
                        let call = b.emit_call(Some(v), callee, &args)?;
                        b.set_inst_source_loc(call, loc(16))?;
                    }
                }
            }
        }
        b.emit_return()?;
        let result = eliminate_address_insts(&mut m, f, &mut sink);
        writeln!(
            output,
            "{} {}",
            u8::from(result.is_ok()),
            sink.error_count()
        )
        .unwrap();
        result?;
        assert_eq!(sink.error_count(), if mode == 8 { 1 } else { 0 });
        output.extend_from_slice(sink.output());
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-address-elimination")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_loop_variable_scopes() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_variable_scope_correction::apply_variable_scope_correction,
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for target in [target::HLSL, target::CPP_SOURCE, target::PTX] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let zero = b.get_default_int_value(0)?;
        let tuple = b.get_tuple_type(&[i, i])?;
        let two = b.get_default_int_value(2)?;
        let array = b.get_type(IrOp::ArrayType, &[i, two].map(Some))?;
        let pairs = b.get_type(IrOp::ArrayType, &[tuple, two].map(Some))?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let p = b.emit_param(Some(i))?;
        let outer = b.emit_block()?;
        let body = b.emit_block()?;
        let latch = b.emit_block()?;
        let outside = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        b.emit_loop(outer, outside, latch, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(outer));
        b.emit_loop(body, latch, body, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(body));
        let local = b.emit_var(array, None)?;
        let address = b.emit_element_address(local, one)?;
        let add = b.emit_add(i, p, one)?;
        b.emit_store(address, add)?;
        let values = [add, p].map(Some);
        let aggregate = b.emit_make_tuple(Some(tuple), &values)?;
        let list = b.emit_make_array(Some(array), &values)?;
        let nested = b.emit_make_array(Some(pairs), &[aggregate, aggregate].map(Some))?;
        let flag = b.get_bool_value(false)?;
        b.emit_conditional_branch(flag, body, latch)?;
        b.set_insert_location(InsertLocation::AtEnd(latch));
        let inner = b.emit_add(i, add, one)?;
        b.emit_conditional_branch(flag, outer, outside)?;
        b.set_insert_location(InsertLocation::AtEnd(outside));
        let loaded = b.emit_load(address)?;
        let x = b.emit_inst(IrOp::GetTupleElement, Some(i), &[aggregate, zero].map(Some))?;
        let y = b.emit_inst(IrOp::GetElement, Some(i), &[list, one].map(Some))?;
        let pair = b.emit_inst(IrOp::GetElement, Some(tuple), &[nested, one].map(Some))?;
        let z = b.emit_inst(IrOp::GetTupleElement, Some(i), &[pair, one].map(Some))?;
        let xy = b.emit_add(i, x, y)?;
        let sum = b.emit_add(i, xy, z)?;
        let other = b.emit_add(i, inner, loaded)?;
        let result = b.emit_add(i, sum, other)?;
        b.emit_return_value(Some(result))?;
        apply_variable_scope_correction(&mut m, target)?;
        writeln!(
            output,
            "{} {}",
            u8::from(m.find_dominator_tree(f).is_some()),
            u8::from(m.require(local)?.parent() == Some(entry))
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-loop-scopes")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn failed_loop_scope_analysis_restores_cache() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder, ir_variable_scope_correction::apply_variable_scope_correction,
        type_text_util::compile_target as target,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    let mut funcs = Vec::new();
    for n in 0..3 {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        funcs.push(f);
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        if n != 2 {
            b.emit_return()?;
        }
    }
    let prior = m.find_or_create_dominator_tree(funcs[0])?.unwrap();
    assert!(apply_variable_scope_correction(&mut m, target::HLSL).is_err());
    assert!(std::sync::Arc::ptr_eq(
        &prior,
        &m.find_dominator_tree(funcs[0]).unwrap()
    ));
    assert!(m.find_dominator_tree(funcs[1]).is_none());
    assert!(m.find_dominator_tree(funcs[2]).is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_combined_sampler_layouts() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{
            IrBuilder, LayoutOffset, LayoutResourceKind as Kind, TypeLayoutBuilder,
            TypeLayoutShape, VarLayoutBuilder,
        },
        ir_lower_combined_texture_sampler::lower_combined_texture_samplers,
        ir_util::{
            get_sampler_type_from_combined_texture_sampler,
            get_texture_type_from_combined_texture_sampler,
        },
        profile::Stage,
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..5 {
        let mut m = IrModule::new();
        let root = m.root();
        let target = if matches!(mode, 1 | 3) {
            target::WGSL
        } else {
            target::HLSL
        };
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let args = [
            i,
            shape,
            zero,
            zero,
            zero,
            if mode == 2 { one } else { zero },
            if mode == 1 { one } else { zero },
            if mode == 4 { zero } else { one },
            zero,
        ]
        .map(Some);
        let combined = b.get_type(IrOp::TextureType, &args)?;
        let texture = get_texture_type_from_combined_texture_sampler(b.module_mut(), combined)?;
        let sampler = get_sampler_type_from_combined_texture_sampler(b.module_mut(), combined)?;
        let plain = b.create_global_param(Some(combined))?;
        let mut shared = None;
        if mode != 3 {
            let three = b.get_default_int_value(3)?;
            let inner = b.get_array_type_base(IrOp::ArrayType, combined, Some(three), None)?;
            let array = b.get_array_type_base(IrOp::UnsizedArrayType, inner, None, None)?;
            let param = b.create_global_param(Some(array))?;
            let original = TypeLayoutBuilder::new(TypeLayoutShape::Plain).build(&mut b)?;
            let mut var = VarLayoutBuilder::new(original);
            let binding = var.find_or_add_resource_info(if mode == 2 {
                Kind::UnorderedAccess
            } else {
                Kind::ShaderResource
            })?;
            binding.offset = LayoutOffset::from_raw(5);
            binding.space = 2;
            if mode == 1 {
                let slot = var.find_or_add_resource_info(Kind::DescriptorTableSlot)?;
                slot.offset = LayoutOffset::from_raw(11);
                slot.space = 7;
            }
            var.set_user_semantic(&mut b, b"TEXCOORD", 3)?;
            var.set_stage(&mut b, Stage::Vertex)?;
            let layout = var.build(&mut b)?;
            b.add_layout_decoration(param, Some(layout))?;
            if mode == 2 {
                let other = b.create_global_param(Some(texture))?;
                b.add_layout_decoration(other, Some(layout))?;
                shared = Some((other, layout));
            }
        }
        let handle = b.get_type(IrOp::DescriptorHandleType, &[Some(combined)])?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let uint2 = b.get_vector_type(uint, 2)?;
        let sig = b.get_func_type(combined, &[handle, uint2], None)?;
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let h = b.emit_param(Some(handle))?;
        let v = b.emit_param(Some(uint2))?;
        let cast = b.emit_inst(
            IrOp::CastDescriptorHandleToResource,
            Some(combined),
            &[Some(h)],
        )?;
        let heap = b.emit_inst(
            IrOp::MakeCombinedTextureSamplerFromHandle,
            Some(combined),
            &[Some(v)],
        )?;
        b.emit_inst(
            IrOp::CombinedTextureSamplerGetTexture,
            Some(texture),
            &[Some(cast)],
        )?;
        b.emit_inst(
            IrOp::CombinedTextureSamplerGetSampler,
            Some(sampler),
            &[Some(heap)],
        )?;
        b.emit_inst(
            IrOp::CombinedTextureSamplerGetSampler,
            Some(sampler),
            &[Some(plain)],
        )?;
        b.emit_return_value(Some(heap))?;
        if mode == 1 {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let nested_sig = b.get_func_type(texture, &[], None)?;
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            let block = b.emit_block()?;
            let nested = b.create_func()?;
            b.set_full_type(nested, nested_sig)?;
            b.emit_return_value(Some(nested))?;
            b.set_insert_location(InsertLocation::AtEnd(nested));
            b.emit_block()?;
            let result = b.emit_inst(
                IrOp::CombinedTextureSamplerGetTexture,
                Some(texture),
                &[Some(plain)],
            )?;
            b.emit_return_value(Some(result))?;
            writeln!(
                output,
                "{}",
                u8::from(b.module().require(nested)?.parent() == Some(block))
            )
            .unwrap();
        }
        lower_combined_texture_samplers(&mut m, target)?;
        if let Some((other, layout)) = shared {
            writeln!(
                output,
                "{}{}{}",
                u8::from(crate::ir_util::find_var_layout(&m, other)? == Some(layout)),
                u8::from(m.require(layout)?.parent().is_none()),
                u8::from(m.require(layout)?.checked_operand(0)?.is_none())
            )
            .unwrap();
        }
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-combined-samplers")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn layout_size_product_observes_sentinels_and_overflow() {
    use crate::ir::LayoutSize as Size;
    let two = Size::from_raw(2);
    assert_eq!(two * Size::from_raw(3), Size::from_raw(6));
    assert_eq!(Size::ZERO * Size::INFINITE, Size::ZERO);
    assert_eq!(Size::INFINITE * two, Size::INFINITE);
    assert_eq!(Size::INVALID * Size::ZERO, Size::INVALID);
    assert_eq!(Size::from_raw(Size::MAX_FINITE) * two, Size::INVALID);
    assert_eq!(Size::from_raw(Size::INVALID.raw() / 2) * two, Size::INVALID);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_entry_point_decorations() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_entry_point_decorations::{
            check_entry_point_decorations, convert_output_topology_string_to_enum,
        },
        profile::Stage,
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"decorations.slang".to_vec()),
        b"main\nwave\npost\ntopology\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    let mut output = Vec::new();
    for target in [
        target::HLSL,
        target::GLSL,
        target::SPIRV,
        target::SPIRV_ASM,
        target::METAL,
        target::METAL_LIB,
        target::METAL_LIB_ASM,
        target::CUDA_SOURCE,
        target::CUDA_HEADER,
        target::PTX,
        target::WGSL,
        target::WGSL_SPIRV,
        target::WGSL_SPIRV_ASM,
    ] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let name = b.get_string_value(b"main")?;
        let entry = |b: &mut IrBuilder<'_>, stage: Stage| -> Result<InstId, IrError> {
            let f = b.create_func()?;
            b.set_inst_source_loc(f, loc(0))?;
            let stage = b.get_default_int_value(i64::from(stage.raw()))?;
            b.add_decoration(
                f,
                IrOp::EntryPointDecoration,
                &[stage, name, name].map(Some),
            )?;
            Ok(f)
        };
        write!(
            output,
            "{}",
            convert_output_topology_string_to_enum(b"TrIaNgLe\0suffix") as i32
        )
        .unwrap();
        for (index, spelling) in [
            "PoInT",
            "LINE",
            "Triangle",
            "TRIANGLE_CW",
            "triangle_ccw",
            "quads",
            "line ",
        ]
        .iter()
        .enumerate()
        {
            let kind = convert_output_topology_string_to_enum(spelling.as_bytes());
            write!(output, "{}", kind as i32).unwrap();
            let stage = if index % 2 == 1 {
                Stage::Domain
            } else {
                Stage::Hull
            };
            let mut add = |stage| -> Result<(), IrError> {
                let f = entry(&mut b, stage)?;
                let text = b.get_string_value(spelling.as_bytes())?;
                let code = b.get_default_int_value(i64::from(kind as i32))?;
                let decor =
                    b.add_decoration(f, IrOp::OutputTopologyDecoration, &[text, code].map(Some))?;
                b.set_inst_source_loc(decor, loc(15))
            };
            add(stage)?;
            if matches!(
                target,
                target::HLSL
                    | target::GLSL
                    | target::SPIRV
                    | target::SPIRV_ASM
                    | target::METAL
                    | target::METAL_LIB
                    | target::METAL_LIB_ASM
            ) {
                add(Stage::Mesh)?;
            }
        }
        let plain = b.create_func()?;
        let post = b.add_decoration(plain, IrOp::PostDepthCoverageDecoration, &[])?;
        b.set_inst_source_loc(post, loc(0))?;
        let fragment = entry(&mut b, Stage::Fragment)?;
        let post = b.add_decoration(fragment, IrOp::PostDepthCoverageDecoration, &[])?;
        b.set_inst_source_loc(post, loc(10))?;
        let one = b.get_default_int_value(1)?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let expr = b.emit_add(i, one, one)?;
        for n in 0..6 {
            let f = entry(&mut b, Stage::Compute)?;
            let wave = if n == 3 {
                expr
            } else {
                b.get_default_int_value(if n == 1 { 32 } else { 64 })?
            };
            if n != 2 {
                let x = if n == 4 {
                    expr
                } else {
                    b.get_default_int_value(if n == 5 { 128 } else { 48 })?
                };
                b.add_num_threads_decoration(f, x, one, one)?;
            }
            let decor = b.add_wave_size_decoration(f, wave)?;
            b.set_inst_source_loc(decor, loc(5))?;
        }
        check_entry_point_decorations(&m, target, &mut sink)?;
        writeln!(output, " {}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-entry-decorations")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_optional_type_lowering() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_lower_optional_type::lower_optional_type};
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"optional.slang".to_vec()),
        b"some\nnone\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |n| view.read().unwrap().range().loc_at(n).unwrap();
    for mode in 0..13 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let ty = match mode {
            0 => i,
            1 => b.get_type(IrOp::PtrType, &[Some(i)])?,
            2 => b.get_type(IrOp::NativePtrType, &[Some(i)])?,
            3 => b.get_type(IrOp::NativeStringType, &[])?,
            4 => b.create_class_type()?,
            5..=7 => {
                let iface = b.create_interface_type(&[])?;
                if mode != 5 {
                    b.add_decoration(iface, IrOp::ComInterfaceDecoration, &[])?;
                }
                if mode == 7 {
                    b.get_type(IrOp::ComPtrType, &[Some(iface)])?
                } else {
                    iface
                }
            }
            8 => b.get_type(IrOp::OptionalType, &[Some(i)])?,
            9 => {
                let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
                b.get_type(IrOp::OptionalType, &[Some(ptr)])?
            }
            10 => {
                let resource = b.get_type(IrOp::SamplerStateType, &[])?;
                let tuple = b.get_tuple_type(&[i, resource])?;
                let s = b.create_struct_type()?;
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(s), key, tuple)?;
                s
            }
            11 => b.get_type(IrOp::SamplerStateType, &[])?,
            12 => {
                let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
                b.get_attributed_type(ptr, &[])?
            }
            _ => unreachable!(),
        };
        let opt = b.get_type(IrOp::OptionalType, &[Some(ty)])?;
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[ty, opt], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let value = b.emit_param(Some(ty))?;
        let input = b.emit_param(Some(opt))?;
        let some = b.emit_make_optional_value(opt, value)?;
        b.set_inst_source_loc(some, loc(0))?;
        let none = b.emit_make_optional_none(opt)?;
        b.set_inst_source_loc(none, loc(5))?;
        for arg in [input, some, none] {
            b.emit_optional_has_value(arg)?;
            let extracted = b.emit_get_optional_value(arg)?;
            if matches!(mode, 8 | 9) {
                b.emit_optional_has_value(extracted)?;
            }
        }
        let result = b.emit_get_optional_value(some)?;
        b.emit_return_value(Some(result))?;
        lower_optional_type(&mut m)?;
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-optional-types")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_void_cleanup() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_cleanup_void::clean_up_void_type};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..2 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let one = b.get_default_int_value(1)?;
        let zero = b.get_default_int_value(0)?;
        let two = b.get_default_int_value(2)?;
        let s = b.create_struct_type()?;
        let first = b.create_struct_key()?;
        let skip = b.create_struct_key()?;
        b.create_struct_field(Some(s), first, i)?;
        b.create_struct_field(Some(s), skip, v)?;
        let attr = if mode == 0 {
            None
        } else {
            Some(b.get_attr(IrOp::NoDiffAttr, &[])?)
        };
        let sig = b.get_func_type(v, &[i, v, i, v], attr)?;
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        let source = b.emit_debug_source(b"void.slang", b"void", false)?;
        let name = b.get_string_value(b"test")?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_param(Some(i))?;
        let removed = b.emit_param(Some(v))?;
        let c = b.emit_param(Some(i))?;
        let last = b.emit_param(Some(v))?;
        let address = b.emit_var(i, None)?;
        let before = b.emit_debug_var(i, source, one, zero, scope, Some(zero))?;
        b.emit_debug_value(before, a)?;
        let erased = b.emit_debug_var(i, source, one, zero, scope, Some(one))?;
        b.emit_debug_value(erased, a)?;
        let declaration = b.emit_debug_declare(erased, address)?;
        if mode == 1 {
            b.emit_load(erased)?;
            b.add_decoration(before, IrOp::DependsOnDecoration, &[Some(declaration)])?;
        }
        let after = b.emit_debug_var(i, source, one, zero, scope, Some(two))?;
        b.emit_debug_value(after, c)?;
        b.emit_debug_value(after, last)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(v)])?;
        let local = b.emit_debug_var(ptr, source, one, zero, scope, None)?;
        b.emit_debug_declare(local, address)?;
        for n in [-1, 9] {
            let index = b.get_default_int_value(n)?;
            b.emit_debug_var(i, source, one, zero, scope, Some(index))?;
        }
        let made = b.emit_make_struct(Some(s), &[a, removed].map(Some))?;
        let extract = b.emit_field_extract_as(v, made, skip)?;
        let call = b.emit_call(Some(v), f, &[a, extract, c, last].map(Some))?;
        b.emit_return_value(Some(call))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(generic));
        b.emit_block()?;
        let arg = b.emit_param(Some(v))?;
        let nested = b.create_struct_type()?;
        for field in [i, v] {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(nested), key, field)?;
        }
        let untouched = b.emit_make_struct(Some(nested), &[one, arg].map(Some))?;
        b.emit_return_value(Some(untouched))?;
        clean_up_void_type(&mut m)?;
        if mode == 1 {
            writeln!(
                output,
                "{}{}",
                u8::from(m.require(declaration)?.parent().is_none()),
                u8::from(m.require(declaration)?.checked_operand(0)?.is_none())
            )
            .unwrap();
        }
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-cleanup-void")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_function_property_propagation() -> Result<(), crate::ir::IrError> {
    use crate::{
        capability::CapabilitySet,
        ir::{IrBuilder, IrError},
        ir_propagate_func_properties::{
            propagate_func_properties, propagate_properties_for_single_func,
        },
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let sig = b.get_func_type(i, &[], None)?;
    let one = b.get_default_int_value(1)?;
    let global = b.create_global_var(i, None)?;
    let ty = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
    let buffer = b.create_global_param(Some(ty))?;
    let mut funcs = Vec::new();
    for _ in 0..18 {
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        funcs.push(f);
    }
    b.add_decoration(funcs[8], IrOp::ReadNoneDecoration, &[])?;
    b.add_decoration(funcs[9], IrOp::NoSideEffectDecoration, &[])?;
    b.add_target_intrinsic_decoration(funcs[10], &CapabilitySet::default(), b"target", None)?;
    let generic = b.emit_generic()?;
    b.set_insert_location(InsertLocation::AtEnd(generic));
    b.emit_block()?;
    let nested = b.create_func()?;
    b.set_full_type(nested, sig)?;
    b.emit_return_value(Some(nested))?;
    b.set_insert_location(InsertLocation::AtEnd(nested));
    b.emit_block()?;
    b.emit_return_value(Some(one))?;
    b.set_insert_location(InsertLocation::AtEnd(root));
    let spec = b.emit_specialize(Some(sig), generic, &[])?;
    // Neither nested function is returned. Only use edges can enqueue them.
    let container = b.emit_generic()?;
    b.set_insert_location(InsertLocation::AtEnd(container));
    let block = b.emit_block()?;
    let mut hidden = |callee| -> Result<InstId, IrError> {
        b.set_insert_location(InsertLocation::AtEnd(block));
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let value = b.emit_call(Some(i), callee, &[])?;
        b.emit_return_value(Some(value))?;
        Ok(f)
    };
    let via_spec = hidden(spec)?;
    let via_call = hidden(funcs[2])?;
    b.set_insert_location(InsertLocation::AtEnd(block));
    b.emit_return_value(Some(one))?;
    for (n, &f) in funcs.iter().enumerate() {
        if matches!(n, 8 | 9 | 11) {
            continue;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let result = match n {
            0 | 1 | 3 => b.emit_call(Some(i), funcs[n + 1], &[])?,
            2 => {
                let local = b.emit_var(i, None)?;
                b.emit_store(local, one)?;
                b.emit_load(local)?
            }
            4 => b.emit_load(global)?,
            5 => {
                b.emit_store(global, one)?;
                one
            }
            6 | 7 => b.emit_call(Some(i), funcs[n + 2], &[])?,
            12 => b.emit_call(Some(i), spec, &[])?,
            13 => b.emit_call(Some(i), f, &[])?,
            14 => b.emit_call(Some(i), funcs[11], &[])?,
            15 => b.emit_inst(
                IrOp::StructuredBufferLoad,
                Some(i),
                &[buffer, one].map(Some),
            )?,
            16 => b.emit_call(Some(i), funcs[10], &[])?,
            17 => b.emit_call(Some(i), funcs[5], &[])?,
            _ => one,
        };
        b.emit_return_value(Some(result))?;
    }
    let mut dump = |changed: bool, m: &IrModule| -> Result<(), IrError> {
        write!(output, "{}", u8::from(changed)).unwrap();
        for &f in funcs.iter().chain([&nested, &via_spec, &via_call]) {
            write!(
                output,
                " {}{}",
                u8::from(m.find_decoration(f, IrOp::ReadNoneDecoration)?.is_some()),
                u8::from(
                    m.find_decoration(f, IrOp::NoSideEffectDecoration)?
                        .is_some()
                )
            )
            .unwrap();
        }
        writeln!(output).unwrap();
        Ok(())
    };
    for _ in 0..2 {
        dump(propagate_func_properties(&mut m)?, &m)?;
    }
    for _ in 0..2 {
        dump(propagate_properties_for_single_func(&mut m, funcs[11])?, &m)?;
    }
    dump(propagate_func_properties(&mut m)?, &m)?;
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-function-properties")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_binary_legalization() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_layout::LayoutTarget,
        ir_legalize_binary_operator::{
            legalize_binary_op, legalize_logical_and_or, legalize_logical_and_or_inst,
        },
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"binary.slang".to_vec()),
        b"matrix\nx / y\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(9).unwrap();
    for format in [target::METAL, target::WGSL, target::WGSL_SPIRV_ASM] {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let target = LayoutTarget::new(format, &CompilerOptionSet::default());
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let wide = b.get_type(IrOp::IntPtrType, &[])?;
        let narrow = b.get_type(IrOp::Int16Type, &[])?;
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let layout = b.get_default_int_value(1)?;
        let vi = b.get_vector_type(i, 3)?;
        let vu = b.get_vector_type(u, 3)?;
        let vb = b.get_vector_type(boolean, 3)?;
        let attributed = b.get_attributed_type(vi, &[])?;
        let mut matrix =
            |element| b.get_type(IrOp::MatrixType, &[element, two, three, layout].map(Some));
        let mi = matrix(i)?;
        let mf = matrix(fp)?;
        let mb = matrix(boolean)?;
        let arr = b.get_array_type_base(IrOp::ArrayType, vb, Some(two), None)?;
        for (op, result, left, right) in [
            (IrOp::Lsh, i, i, i),
            (IrOp::Rsh, vi, vi, i),
            (IrOp::Lsh, vi, i, vi),
            (IrOp::Lsh, mi, mi, i),
            (IrOp::Rsh, mi, mi, mi),
            (IrOp::Rsh, vi, vi, vu),
            (IrOp::Add, vi, vi, i),
            (IrOp::Add, vi, attributed, i),
            (IrOp::Rsh, vi, vi, attributed),
            (IrOp::Mul, mf, fp, mf),
            (IrOp::Add, u, i, u),
            (IrOp::Sub, u, u, i),
            (IrOp::Mul, i, i, i),
            (IrOp::Div, mf, mf, fp),
            (IrOp::Div, mf, mf, mf),
            (IrOp::Div, mf, fp, mf),
            (IrOp::Rsh, wide, wide, wide),
            (IrOp::And, vi, vi, vi),
            (IrOp::Or, vb, vi, vb),
            (IrOp::Or, vi, vb, vi),
            (IrOp::And, boolean, boolean, boolean),
            (IrOp::Or, mb, mb, mb),
            (IrOp::And, arr, arr, arr),
            (IrOp::Or, arr, arr, arr),
            (IrOp::Rsh, i, i, u),
            (IrOp::Add, u, narrow, u),
            (IrOp::Lsh, mi, i, mi),
        ] {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let sig = b.get_func_type(result, &[left, right], None)?;
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let args = [b.emit_param(Some(left))?, b.emit_param(Some(right))?].map(Some);
            let inst = b.emit_inst(op, Some(result), &args)?;
            b.set_inst_source_loc(inst, loc)?;
            if op == IrOp::Div {
                b.add_decoration(inst, IrOp::PreciseDecoration, &[])?;
            }
            b.emit_return_value(Some(inst))?;
            if !matches!(op, IrOp::And | IrOp::Or) {
                legalize_binary_op(b.module_mut(), inst, &mut sink, target)?;
            } else if format == target::METAL {
                legalize_logical_and_or_inst(b.module_mut(), f)?;
            }
        }
        if format != target::METAL {
            legalize_logical_and_or(&mut m)?;
        }
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-binary-ops")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_phi_register_allocation() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_dominators::compute_dominator_tree,
        ir_eliminate_phis::{
            LivenessMode, PhiEliminationOptions, eliminate_phis, eliminate_phis_in_func,
        },
        ir_ssa_register_allocate::allocate_registers_for_func,
    };
    use std::{io::Write as _, sync::Arc};
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"phi.slang".to_vec()), b"phi\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..=12 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let vec = b.get_vector_type(i, 2)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i, i, vec, ptr], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let a = b.emit_param(Some(i))?;
        let c = b.emit_param(Some(i))?;
        let original = b.emit_param(Some(vec))?;
        let address = b.emit_param(Some(ptr))?;
        let mut tracked = Vec::new();
        if mode == 8 {
            b.emit_return_value(Some(a))?;
        } else if mode > 8 {
            let left = b.emit_block()?;
            let right = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let cond = b.get_bool_value(true)?;
            b.emit_if_else(cond, left, right, join)?;
            for block in [left, right] {
                b.set_insert_location(InsertLocation::AtEnd(block));
                let value = if block == left { a } else { c };
                let update = if mode == 12 && block == left {
                    b.emit_inst(
                        IrOp::UpdateElement,
                        Some(vec),
                        &[None, Some(value), Some(zero)],
                    )?
                } else {
                    b.emit_update_element(original, zero, value)?
                };
                tracked.push(update);
                b.emit_branch(join, &[Some(update)])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(join));
            let merged = b.emit_param(Some(vec))?;
            tracked.push(merged);
            let result = b.emit_element_extract(merged, zero)?;
            b.emit_return_value(Some(result))?;
        } else {
            let header = b.emit_block()?;
            let latch = b.emit_block()?;
            let exit = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let undef = if mode & 1 != 0 {
                b.get_poison(i)?
            } else {
                b.emit_load_from_uninitialized_memory(i)?
            };
            b.emit_loop(
                header,
                exit,
                latch,
                &[
                    Some(a),
                    Some(address),
                    Some(c),
                    Some(original),
                    Some(undef),
                    (mode >= 4).then_some(one),
                ],
            )?;
            b.set_insert_location(InsertLocation::AtEnd(header));
            let x = b.emit_param(Some(i))?;
            let p = b.emit_param(Some(ptr))?;
            let y = b.emit_param(Some(i))?;
            let v = b.emit_param(Some(vec))?;
            let z = b.emit_param(Some(i))?;
            let keep = b.emit_param(Some(i))?;
            b.add_name_hint_decoration(x, b"first")?;
            b.add_name_hint_decoration(y, b"second")?;
            b.add_name_hint_decoration(v, b"data")?;
            b.set_inst_source_loc(x, loc)?;
            b.set_inst_source_loc(p, loc)?;
            tracked.extend([x, p, y, v, z, keep]);
            let sum = b.emit_add(i, x, y)?;
            let cond = b.get_bool_value(false)?;
            b.emit_conditional_branch(cond, latch, exit)?;
            b.set_insert_location(InsertLocation::AtEnd(latch));
            let update = b.emit_update_element(v, zero, x)?;
            let next = b.emit_update_element(update, one, y)?;
            b.add_name_hint_decoration(next, b"data")?;
            tracked.extend([update, next]);
            b.emit_branch(header, &[y, p, x, next, x, keep].map(Some))?;
            b.set_insert_location(InsertLocation::AtEnd(exit));
            let scalar = b.emit_element_extract(v, one)?;
            let from_ptr = b.emit_load(p)?;
            let result = b.emit_add(i, sum, z)?;
            let result = b.emit_add(i, result, keep)?;
            let result = b.emit_add(i, result, scalar)?;
            let result = b.emit_add(i, result, from_ptr)?;
            b.emit_return_value(Some(result))?;
        }
        let options = PhiEliminationOptions {
            use_register_allocation: mode & 1 == 0,
            preserve_scalar_and_composite_phis: mode & 2 != 0,
        };
        let live = if mode & 4 != 0 {
            LivenessMode::Enabled
        } else {
            LivenessMode::Disabled
        };
        let old_dom = Arc::new(compute_dominator_tree(&m, f)?.unwrap());
        let mut dom = Some(old_dom.clone());
        let regs = allocate_registers_for_func(&m, f, &mut dom, options)?;
        write!(
            output,
            "{} {} {}",
            mode,
            u8::from(Arc::ptr_eq(dom.as_ref().unwrap(), &old_dom)),
            regs.map_inst_to_register.len()
        )
        .unwrap();
        for (&ty, group) in &regs.map_type_to_register_list {
            write!(output, " |{}", m.require(ty)?.op().raw()).unwrap();
            for reg in group {
                write!(output, " [").unwrap();
                for inst in &reg.insts {
                    let index = tracked.iter().position(|id| id == inst).unwrap();
                    let found = &regs.map_inst_to_register[inst];
                    write!(output, "{}:{},", index, u8::from(Arc::ptr_eq(reg, found))).unwrap();
                }
                write!(output, "]").unwrap();
            }
        }
        writeln!(output).unwrap();
        if mode & 4 != 0 {
            eliminate_phis_in_func(&mut m, f, live, options)?;
        } else {
            eliminate_phis(&mut m, live, options)?;
        }
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-phi-registers")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn phi_assignment_failure_restores_prior_branches() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_eliminate_phis::{LivenessMode, PhiEliminationOptions, eliminate_phis},
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let sig = b.get_func_type(i, &[], None)?;
    let one = b.get_default_int_value(1)?;
    let mut saved = Vec::new();
    for valid in [true, false] {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let target = b.emit_block()?;
        let param = b.emit_param(Some(i))?;
        b.add_name_hint_decoration(param, b"saved")?;
        let ret = b.emit_return_value(Some(param))?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let args = [Some(one)];
        let branch = b.emit_branch(target, if valid { &args } else { &[] })?;
        saved.push((entry, branch, valid, target, param, ret));
    }
    for options in [PhiEliminationOptions::default(), PhiEliminationOptions::fast()] {
        assert_eq!(
            eliminate_phis(&mut m, LivenessMode::Enabled, options),
            Err(IrError::InvalidControlFlow)
        );
        for &(entry, branch, valid, target, param, ret) in &saved {
            assert!(m.children(entry)?.eq([branch]));
            assert!(m.children(target)?.eq([param, ret]));
            assert_eq!(m.branch_arguments(branch)?.len(), usize::from(valid));
            if valid {
                assert_eq!(m.require(branch)?.operand(1), Some(one));
            }
            assert_eq!(m.name_hint(param)?, Some(b"saved".as_slice()));
            assert_eq!(m.require(ret)?.operand(0), Some(param));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_value_extraction() -> Result<(), crate::ir_layout::LayoutError> {
    use crate::{
        compiler_options::CompilerOptionSet, ir::IrBuilder,
        ir_extract_value_from_type::extract_value_at_offset, ir_layout::LayoutTarget,
        type_text_util::compile_target as target,
    };
    let sources = SourceManager::default();
    let mut output = Vec::new();
    let layout = LayoutTarget::new(target::WGSL, &CompilerOptionSet::default());
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let byte = b.get_type(IrOp::UInt8Type, &[])?;
    let half_word = b.get_type(IrOp::UInt16Type, &[])?;
    let word = b.get_type(IrOp::UIntType, &[])?;
    let wide = b.get_type(IrOp::UInt64Type, &[])?;
    let fp = b.get_type(IrOp::FloatType, &[])?;
    let two = b.get_default_int_value(2)?;
    let three = b.get_default_int_value(3)?;
    let record = b.create_struct_type()?;
    for ty in [byte, word, half_word] {
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, ty)?;
    }
    let records = b.get_array_type_base(IrOp::ArrayType, record, Some(two), None)?;
    let bytes = b.get_vector_type(byte, 4)?;
    let vector = b.get_vector_type(fp, 3)?;
    let array = b.get_array_type_base(IrOp::ArrayType, vector, Some(two), None)?;
    let one = b.get_default_int_value(1)?;
    let matrix = b.get_type(IrOp::MatrixType, &[fp, two, three, one].map(Some))?;
    let column = b.get_default_int_value(i64::from(crate::compiler_options::MATRIX_LAYOUT_COLUMN_MAJOR))?;
    let column_major = b.get_type(IrOp::MatrixType, &[fp, two, three, column].map(Some))?;
    for (ty, offset, size) in [
        (byte, 0, 1),
        (half_word, 0, 2),
        (word, 0, 1),
        (word, 1, 1),
        (word, 1, 3),
        (word, 4, 1),
        (wide, 0, 8),
        (wide, 5, 1),
        (wide, 2, 4),
        (wide, 6, 2),
        (record, 0, 4),
        (record, 1, 2),
        (record, 3, 1),
        (record, 4, 4),
        (record, 6, 4),
        (records, 10, 4),
        (records, 12, 8),
        (bytes, 0, 4),
        (vector, 1, 8),
        (array, 11, 4),
        (matrix, 12, 4),
        (matrix, 8, 8),
        (matrix, 20, 4),
        (matrix, 21, 4),
        (column_major, 12, 4),
        (b.get_type(IrOp::StringType, &[])?, 0, 4),
    ] {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let src = b.emit_param(Some(ty))?;
        let result = extract_value_at_offset(&mut b, layout, src, offset, size)?;
        let ret = if let Some(id) = result {
            b.module().data_type(id)?.unwrap()
        } else {
            b.get_type(IrOp::VoidType, &[])?
        };
        let sig = b.get_func_type(ret, &[ty], None)?;
        b.set_full_type(f, sig)?;
        if result.is_some() {
            b.emit_return_value(result)?;
        } else {
            b.emit_return()?;
        }
        show_function(b.module(), f, &sources, &mut output);
    }
    show_function(&m, root, &sources, &mut output);
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-value-extraction")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn extraction_rollback_includes_layout_cache() -> Result<(), crate::ir_layout::LayoutError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::{IrBuilder, IrError},
        ir_extract_value_from_type::extract_value_at_offset,
        ir_layout::{LayoutError, LayoutTarget},
        type_text_util::compile_target as target,
    };
    let layout = LayoutTarget::new(target::WGSL, &CompilerOptionSet::default());
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let ty = b.get_type(IrOp::UIntType, &[])?;
    let record = b.create_struct_type()?;
    let key = b.create_struct_key()?;
    let field = b.create_struct_field(Some(record), key, ty)?;
    let f = b.create_func()?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let block = b.emit_block()?;
    let src = b.emit_param(Some(record))?;
    let globals = b.module().children(root)?.collect::<Vec<_>>();
    let result = b.transact_result(|b| {
        assert!(extract_value_at_offset(b, layout, src, 1, 2)?.is_some());
        assert!(b.module().decorations(field)?.next().is_some());
        Err::<(), _>(LayoutError::Ir(IrError::InvalidControlFlow))
    });
    assert_eq!(result, Err(LayoutError::Ir(IrError::InvalidControlFlow)));
    assert!(b.module().children(root)?.eq(globals));
    assert!(b.module().children(block)?.eq([src]));
    for id in [ty, record, field] {
        assert!(b.module().decorations(id)?.next().is_none());
    }
    assert!(extract_value_at_offset(&mut b, layout, src, 1, 2)?.is_some());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_bit_cast_lowering() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::{CompilerOptionName, CompilerOptionSet, EMIT_SPIRV_VIA_GLSL},
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_layout::LayoutTarget,
        ir_lower_bit_cast::lower_bit_cast,
        type_system_shared::{AccessQualifier, AddressSpace},
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"bitcast.slang".to_vec()),
        b"bit_cast\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for (mode, format) in [
        target::HLSL,
        target::WGSL,
        target::SPIRV,
        target::SPIRV_ASM,
        target::SPIRV,
    ]
    .into_iter()
    .enumerate()
    {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut options = CompilerOptionSet::default();
        let caps = match mode {
            2 => CapabilitySet::from_capability(CapabilityName::lookup(b"spirv_1_4")),
            3 => CapabilitySet::from_capability(CapabilityName::lookup(b"spirv_1_5")),
            _ => CapabilitySet::make_empty(),
        };
        if mode == 4 {
            options.set(CompilerOptionName::EmitSpirvMethod, EMIT_SPIRV_VIA_GLSL);
        }
        let layout = LayoutTarget::new(format, &options);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let h = b.get_type(IrOp::HalfType, &[])?;
        let byte = b.get_type(IrOp::UInt8Type, &[])?;
        let wide = b.get_type(IrOp::UInt64Type, &[])?;
        let small = b.get_type(IrOp::UInt16Type, &[])?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let raw = b.get_type(IrOp::RawPointerType, &[])?;
        let word = b.get_type(IrOp::IntPtrType, &[])?;
        let flag = b.get_type(IrOp::BoolType, &[])?;
        let bf = b.get_type(IrOp::BFloat16Type, &[])?;
        let e4 = b.get_type(IrOp::FloatE4M3Type, &[])?;
        let e5 = b.get_type(IrOp::FloatE5M2Type, &[])?;
        let dbl = b.get_type(IrOp::DoubleType, &[])?;
        let s8 = b.get_type(IrOp::Int8Type, &[])?;
        let s16 = b.get_type(IrOp::Int16Type, &[])?;
        let s64 = b.get_type(IrOp::Int64Type, &[])?;
        let uw = b.get_type(IrOp::UIntPtrType, &[])?;
        let half2 = b.get_vector_type(h, 2)?;
        let half4 = b.get_vector_type(h, 4)?;
        let uint2 = b.get_vector_type(u, 2)?;
        let float2 = b.get_vector_type(fp, 2)?;
        let quad = b.get_vector_type(byte, 4)?;
        let small4 = b.get_vector_type(small, 4)?;
        let vector = b.get_vector_type(fp, 6)?;
        let bfpair = b.get_vector_type(bf, 2)?;
        let mut structure = |fields: &[InstId]| -> Result<InstId, crate::ir::IrError> {
            let s = b.create_struct_type()?;
            for &ty in fields {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(s), key, ty)?;
            }
            Ok(s)
        };
        let record = structure(&[half2, fp])?;
        let fp8pair = structure(&[e4, e5, small])?;
        let ints = structure(&[s8, s16])?;
        let three = b.get_default_int_value(3)?;
        let arr = b.get_array_type_base(IrOp::ArrayType, float2, Some(three), None)?;
        let two = b.get_default_int_value(2)?;
        let one = b.get_default_int_value(1)?;
        let matrix = b.get_type(IrOp::MatrixType, &[fp, two, three, one].map(Some))?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let floatptr = b.get_type(IrOp::PtrType, &[Some(fp)])?;
        let untyped = b.get_type(IrOp::PtrType, &[None])?;
        let atomic_null = b.get_type(IrOp::AtomicType, &[None])?;
        let atomic_untyped = b.get_type(IrOp::PtrType, &[Some(atomic_null)])?;
        let atomic = b.get_type(IrOp::AtomicType, &[Some(i)])?;
        let atomicptr = b.get_type(IrOp::PtrType, &[Some(atomic)])?;
        let default_layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let storage = b.get_pointer_type(
            IrOp::PtrType,
            i,
            AccessQualifier::ReadWrite,
            AddressSpace::StorageBuffer,
            Some(default_layout),
        )?;
        let structured = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
        let constant = b.get_type(IrOp::ConstantBufferType, &[Some(i)])?;
        let sig = b.get_func_type(i, &[], None)?;
        for (from, to) in [
            (u, fp),
            (u, wide),
            (u, half2),
            (half2, i),
            (fp, half2),
            (half4, uint2),
            (float2, half4),
            (half4, wide),
            (wide, half4),
            (uint2, float2),
            (uint2, uint2),
            (uint2, record),
            (record, wide),
            (record, float2),
            (arr, matrix),
            (matrix, arr),
            (matrix, vector),
            (vector, matrix),
            (quad, u),
            (u, quad),
            (u, float2),
            (float2, i),
            (small4, ptr),
            (ptr, small4),
            (ptr, uint2),
            (uint2, ptr),
            (ptr, wide),
            (wide, ptr),
            (ptr, floatptr),
            (untyped, floatptr),
            (atomic_untyped, untyped),
            (ptr, atomicptr),
            (atomicptr, floatptr),
            (ptr, storage),
            (sampler, u),
            (u, structured),
            (constant, wide),
            (uint2, raw),
            (uint2, word),
            (uint2, uw),
            (quad, flag),
            (quad, bfpair),
            (quad, fp8pair),
            (quad, ints),
            (uint2, dbl),
            (uint2, s64),
            (uint2, sig),
            (sig, uint2),
        ] {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let ty = b.get_func_type(to, &[from], None)?;
            let f = b.create_func()?;
            b.set_full_type(f, ty)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let param = b.emit_param(Some(from))?;
            let value = b.emit_bit_cast(to, param)?;
            b.set_inst_source_loc(value, loc)?;
            b.emit_return_value(Some(value))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        let generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(generic));
        b.emit_block()?;
        let param = b.emit_param(Some(wide))?;
        let cast = b.emit_bit_cast(half4, param)?;
        b.emit_return_value(Some(cast))?;
        lower_bit_cast(&mut m, layout, &options, &caps, &mut sink)?;
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-bit-casts")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_existential_bindings() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrDiagnosticError, IrError, LayoutResourceKind as Kind, LayoutSize},
        ir_bind_existentials::bind_existential_slots,
        profile::Stage,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"slots.slang".to_vec()),
        b"first\nsecond\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let location = |n| view.read().unwrap().range().loc_at(n).unwrap();
    for mode in 0..5 {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let iface = b.create_interface_type(&[])?;
        let wi = b.create_witness_table(iface, Some(i))?;
        let wf = b.create_witness_table(iface, Some(fp))?;
        let dynamic = b.get_type(IrOp::DynamicType, &[])?;
        let pair = b.create_struct_type()?;
        for _ in 0..2 {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(pair), key, iface)?;
        }
        let global = b.create_global_param(Some(iface))?;
        b.add_decoration(
            global,
            IrOp::BindExistentialSlotsDecoration,
            &[i, wi].map(Some),
        )?;
        let aggregate = b.create_global_param(Some(pair))?;
        b.add_decoration(
            aggregate,
            IrOp::BindExistentialSlotsDecoration,
            &[i, wi, fp, wf].map(Some),
        )?;
        let other = b.create_global_param(Some(iface))?;
        b.add_decoration(
            other,
            IrOp::BindExistentialSlotsDecoration,
            &[dynamic, wi].map(Some),
        )?;
        let plain = b.create_global_param(Some(iface))?;
        let rate = b.get_type(IrOp::ConstExprRate, &[])?;
        let qualified = b.get_rate_qualified_type(rate, pair)?;
        let rated = b.create_global_param(Some(qualified))?;
        b.add_decoration(rated, IrOp::BindExistentialSlotsDecoration, &[i, wi, fp, wf].map(Some))?;
        let raw = b.create_global_param(None)?;
        let raw_args = [fp, wf].map(Some);
        b.add_decoration(raw, IrOp::BindExistentialSlotsDecoration, if mode == 4 { &[] } else { &raw_args })?;
        let name = b.get_string_value(b"main")?;
        let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
        let f = b.create_func()?;
        let ty = b.get_func_type(iface, &[iface, i, pair, iface, iface, iface, iface], None)?;
        b.set_full_type(f, ty)?;
        b.add_decoration(f, IrOp::DependsOnDecoration, &[Some(global)])?;
        if mode != 3 {
            b.add_decoration(
                f,
                IrOp::EntryPointDecoration,
                &[stage, name, name].map(Some),
            )?;
        }
        let args = [fp, wf, i, wi, fp, wf, dynamic, wi].map(Some);
        if mode != 1 {
            b.add_decoration(
                f,
                IrOp::BindExistentialSlotsDecoration,
                &args[..if mode == 2 { 5 } else { 8 }],
            )?;
        }
        let mut layout = |count: usize, offset: Option<usize>| -> Result<InstId, IrError> {
            let mut attrs = Vec::new();
            if count > 0 {
                attrs.push(Some(b.get_type_size_attr(
                    Kind::ExistentialTypeParam,
                    LayoutSize::from_raw(count),
                )?));
            }
            let ty = b.get_type_layout(IrOp::TypeLayoutBase, &attrs)?;
            let mut values = vec![Some(ty)];
            if let Some(offset) = offset {
                values.push(Some(b.get_var_offset_attr(
                    Kind::ExistentialTypeParam,
                    offset,
                    0,
                )?));
            }
            b.get_var_layout(&values)
        };
        let single = layout(1, Some(9))?;
        let multi = layout(2, Some(45))?;
        let no_offset = layout(1, None)?;
        let no_size = layout(0, Some(19))?;
        b.get_attr(IrOp::StructFieldLayoutAttr, &[global, single].map(Some))?;
        b.get_type_layout(IrOp::PointerTypeLayout, &[Some(global)])?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let a = b.emit_param(Some(iface))?;
        b.add_layout_decoration(a, Some(single))?;
        b.set_inst_source_loc(a, location(0))?;
        let unused = b.emit_param(Some(i))?;
        let c = b.emit_param(Some(pair))?;
        b.add_layout_decoration(c, Some(multi))?;
        b.set_inst_source_loc(c, location(6))?;
        let d = b.emit_param(Some(iface))?;
        b.add_layout_decoration(d, Some(no_offset))?;
        let e = b.emit_param(Some(iface))?;
        b.add_layout_decoration(e, Some(b.module().var_layout_type(single)?))?;
        let g = b.emit_param(Some(iface))?;
        b.add_layout_decoration(g, Some(no_size))?;
        let last = b.emit_param(Some(iface))?;
        b.add_layout_decoration(last, Some(single))?;
        b.emit_make_tuple_inferred(&[
            global, a, global, aggregate, c, a, other, plain, d, e, g, last, unused,
        ])?;
        let first = b.emit_bit_cast(i, raw)?;
        let second = b.emit_bit_cast(fp, raw)?;
        b.emit_bit_cast(i, rated)?;
        b.emit_return_value(Some(a))?;
        if mode == 4 {
            b.add_decoration(plain, IrOp::BindExistentialSlotsDecoration, &[])?;
        }
        let aborted = match bind_existential_slots(&mut m, &mut sink) {
            Ok(()) => false,
            Err(IrDiagnosticError::Emission(_)) => true,
            Err(e) => return Err(e),
        };
        for edge in m.uses(raw)? {
            output.push(if edge.user == first {
                b'a'
            } else if edge.user == second {
                b'b'
            } else {
                b'w'
            });
        }
        writeln!(output, "{} {}", u8::from(aborted), sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-bind-existentials")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_debug_stores() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_insert_debug_value_store::{
            DebugValueStoreContext, insert_debug_value_store, resolve_debug_declares,
        },
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..5 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let v = b.get_type(IrOp::VoidType, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let sampler = b.get_type(IrOp::SamplerComparisonStateType, &[])?;
        let opaque = b.get_attributed_type(sampler, &[])?;
        let samplers = b.get_array_type_base(IrOp::ArrayType, sampler, Some(two), None)?;
        let buffer = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
        let vec = b.get_vector_type(i, 2)?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, vec)?;
        let reference = b.get_type(IrOp::RefParamType, &[Some(record)])?;
        let out = b.get_type(IrOp::OutParamType, &[Some(i)])?;
        let inout = b.get_type(IrOp::BorrowInOutParamType, &[Some(i)])?;
        let borrow = b.get_type(IrOp::BorrowInParamType, &[Some(i)])?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let patch = b.get_type(IrOp::HLSLInputPatchType, &[i, two].map(Some))?;
        let stream = b.get_type(IrOp::HLSLTriangleStreamType, &[Some(sampler)])?;
        let unbounded = b.get_type(IrOp::UnsizedArrayType, &[Some(i)])?;
        let mut ctx = DebugValueStoreContext::default();
        for ty in [
            v, i, sampler, opaque, samplers, buffer, vec, record, reference, out, inout, borrow,
            ptr, patch, stream, unbounded,
        ] {
            write!(
                output,
                "{}{}",
                u8::from(ctx.is_debuggable_type(b.module(), ty)?),
                u8::from(ctx.is_debug_var_type_supported(b.module(), ty)?)
            )
            .unwrap();
        }
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        writeln!(
            output,
            "{}{}{}",
            u8::from(ctx.is_type_kind(b.module(), None)?),
            u8::from(ctx.is_type_kind(b.module(), Some(i))?),
            u8::from(ctx.is_type_kind(b.module(), Some(kind))?)
        )
        .unwrap();
        let type_generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(type_generic));
        b.emit_block()?;
        b.emit_param(Some(i))?;
        let type_param = b.emit_param(Some(kind))?;
        b.emit_param(Some(kind))?;
        b.emit_return_value(Some(record))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let tag = b.get_type(IrOp::UInt16Type, &[])?;
        let spec = b.emit_specialize(Some(kind), type_generic, &[one, tag, sampler].map(Some))?;
        writeln!(
            output,
            "{}{}{}",
            u8::from(ctx.is_debuggable_type(b.module(), type_param)?),
            u8::from(ctx.is_debuggable_type(b.module(), spec)?),
            u8::from(ctx.map_type_to_debugability.contains_key(&tag))
        )
        .unwrap();
        let helper = b.create_func()?;
        let helper_ty = b.get_func_type(v, &[ptr, ptr, i], None)?;
        b.set_full_type(helper, helper_ty)?;
        if mode == 4 {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        if mode == 4 {
            b.emit_return_value(Some(f))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
        }
        let sig = b.get_func_type(v, &[i, sampler, reference, out, inout, borrow], None)?;
        b.set_full_type(f, sig)?;
        let source = b.emit_debug_source(b"variable.slang", b"value", false)?;
        let name = b.get_string_value(b"f")?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        if mode != 3 {
            b.add_decoration(f, IrOp::DebugFuncDecoration, &[Some(scope)])?;
            b.add_decoration(
                f,
                IrOp::DebugLocationDecoration,
                &[source, one, zero].map(Some),
            )?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let handle = b.emit_param(Some(sampler))?;
        let object = b.emit_param(Some(reference))?;
        let write = b.emit_param(Some(out))?;
        let both = b.emit_param(Some(inout))?;
        let read = b.emit_param(Some(borrow))?;
        b.add_name_hint_decoration(input, b"input")?;
        b.add_name_hint_decoration(object, b"object")?;
        b.add_decoration(
            object,
            IrOp::DebugLocationDecoration,
            &[source, two, one, scope].map(Some),
        )?;
        let proxy = b.emit_var(i, None)?;
        b.add_decoration(proxy, IrOp::InParamProxyVarDecoration, &[Some(input)])?;
        b.emit_store(proxy, input)?;
        let local = b.emit_var(i, None)?;
        b.add_name_hint_decoration(local, b"local")?;
        b.add_decoration(
            local,
            IrOp::DebugLocationDecoration,
            &[
                (mode != 4).then_some(source),
                Some(two),
                (mode != 4).then_some(zero),
                Some(scope),
            ],
        )?;
        b.emit_store(local, input)?;
        b.emit_store(local, None)?;
        let state = b.emit_var(sampler, None)?;
        b.add_decoration(
            state,
            IrOp::DebugLocationDecoration,
            &[source, one, one, scope].map(Some),
        )?;
        b.emit_store(state, handle)?;
        let skipped = b.emit_var(samplers, None)?;
        b.add_decoration(
            skipped,
            IrOp::DebugLocationDecoration,
            &[source, two, one, scope].map(Some),
        )?;
        let field = b.emit_field_address(object, key)?;
        let lane = b.emit_element_address(field, one)?;
        b.emit_store(lane, input)?;
        b.emit_swizzled_store(field, input, &[Some(zero)])?;
        b.emit_store(write, input)?;
        let value = b.emit_load(read)?;
        b.emit_store(both, value)?;
        b.emit_call(Some(v), helper, &[lane, local, input].map(Some))?;
        let ret = b.emit_return()?;
        if mode == 1 {
            ctx.insert_debug_value_store(b.module_mut(), f)?;
        } else {
            insert_debug_value_store(&mut ctx, b.module_mut())?;
        }
        b.set_insert_location(InsertLocation::Before(ret));
        let extra = b.emit_debug_var(i, source, one, zero, scope, None)?;
        b.emit_debug_declare(extra, proxy)?;
        b.emit_debug_declare(extra, local)?;
        b.emit_debug_value(extra, input)?;
        show_function(&m, f, &sources, &mut output);
        resolve_debug_declares(&mut m, |m, id| {
            let address = m.require(id).unwrap().operand(1).unwrap();
            output.push(if address == proxy {
                b'p'
            } else if address == local {
                b'l'
            } else if address == object {
                b'o'
            } else if address == both {
                b'b'
            } else if address == write {
                b'w'
            } else {
                b'r'
            });
            mode == 0 || (mode == 2 && address != local && address != both)
        })?;
        output.push(b'\n');
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-debug-stores")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_selection_warnings() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrDiagnosticError, IrError},
        ir_resource_selection_diagnostics::diagnose_resource_selection_dispatch,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"selection.slang".to_vec()),
        b"select\nconsume\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let use_loc = view.read().unwrap().range().loc_at(7).unwrap();
    let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
    let caps = CapabilitySet::from_capability(CapabilityName::lookup(b"hlsl"));
    let mut m = IrModule::new();
    let mut check = |m: &IrModule, consumer| -> Result<(), IrDiagnosticError> {
        diagnose_resource_selection_dispatch(m, &caps, &mut sink, consumer)?;
        write!(output, "{} ", sink.output().len()).unwrap();
        Ok(())
    };
    for n in 0..IrOp::COUNT {
        let op = IrOp::from_raw(n as i32);
        if matches!(op, IrOp::Call | IrOp::SPIRVAsm | IrOp::AttributedType) {
            continue;
        }
        let inst = m.allocate_inst(op, 0)?;
        m.set_source_loc(inst, loc)?;
        check(&m, inst)?;
    }
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let sig = b.get_func_type(i, &[], None)?;
    let func = |b: &mut IrBuilder<'_>| -> Result<InstId, IrError> {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        Ok(f)
    };
    let caller = func(&mut b)?;
    b.set_insert_location(InsertLocation::AtEnd(caller));
    let entry = b.emit_block()?;
    let dynamic = b.emit_param(Some(sig))?;
    for op in (-1..=spirv::Op::ImageSparseRead as i64).chain([9999]) {
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let block = b.emit_spirv_asm(Some(i))?;
        b.set_inst_source_loc(block, loc)?;
        b.set_insert_location(InsertLocation::AtEnd(block));
        let mut emit = |value: i64| -> Result<(), IrError> {
            let mut opcode = if value < 0 {
                b.emit_spirv_asm_operand_truncate()?
            } else {
                let word = b.get_default_int_value(value)?;
                if value % 2 != 0 {
                    b.emit_spirv_asm_operand_literal(word)?
                } else {
                    b.emit_spirv_asm_operand_enum(word)?
                }
            };
            if value % 3 == 0 {
                opcode = b.emit_global_value_ref(opcode)?;
            }
            b.emit_spirv_asm_inst(opcode, &[])?;
            Ok(())
        };
        emit(op)?;
        if op == 9999 {
            emit(spirv::Op::DPdx as i64)?;
        }
        check(b.module(), block)?;
    }
    let leaf = func(&mut b)?;
    let recursive = func(&mut b)?;
    let indirect = func(&mut b)?;
    let intrinsic = func(&mut b)?;
    let decl = func(&mut b)?;
    let quiet = func(&mut b)?;
    let body = |b: &mut IrBuilder<'_>, f| {
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()
    };
    body(&mut b, leaf)?;
    b.emit_inst(IrOp::RequireComputeDerivative, Some(i), &[])?;
    let one = b.get_default_int_value(1)?;
    b.emit_return_value(Some(one))?;
    body(&mut b, recursive)?;
    b.emit_call(Some(i), decl, &[])?;
    b.emit_call(Some(i), indirect, &[])?;
    let ret = b.emit_call(Some(i), leaf, &[])?;
    b.emit_return_value(Some(ret))?;
    for (function, callee) in [(indirect, recursive), (intrinsic, leaf), (quiet, quiet)] {
        body(&mut b, function)?;
        let ret = b.emit_call(Some(i), callee, &[])?;
        b.emit_return_value(Some(ret))?;
    }
    b.add_target_intrinsic_decoration(intrinsic, &CapabilitySet::default(), b"target", None)?;
    b.set_insert_location(InsertLocation::AtEnd(root));
    let generic = b.emit_generic()?;
    b.set_insert_location(InsertLocation::AtEnd(generic));
    b.emit_block()?;
    b.emit_return_value(Some(leaf))?;
    b.set_insert_location(InsertLocation::AtEnd(entry));
    let specialized = b.emit_specialize(Some(sig), generic, &[])?;
    for callee in [decl, quiet, intrinsic, indirect, dynamic, leaf, specialized] {
        let value = b.emit_call(Some(i), callee, &[])?;
        let user = b.emit_add(i, value, value)?;
        b.set_inst_source_loc(user, use_loc)?;
        if callee == leaf {
            b.set_inst_source_loc(value, loc)?;
        }
        check(b.module(), value)?;
    }
    writeln!(output, "\n{}", sink.error_count()).unwrap();
    output.extend_from_slice(sink.output());
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-selection-warnings")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_loop_inversion() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_loop_inversion::invert_loops};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"loop.slang".to_vec()), b"while\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..14 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        let source = b.emit_debug_source(b"loop.slang", b"while", false)?;
        let name = b.get_string_value(b"f")?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let limit = b.emit_param(Some(i))?;
        let header = b.emit_block()?;
        let bridge = if matches!(mode, 1 | 2 | 5 | 7) {
            Some(b.emit_block()?)
        } else {
            None
        };
        let body = b.emit_block()?;
        let alternative = if mode == 10 {
            Some(b.emit_block()?)
        } else {
            None
        };
        let latch = if matches!(mode, 3 | 7 | 10 | 11) {
            b.emit_block()?
        } else {
            header
        };
        let exit = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(start));
        let debug = b.emit_debug_var(i, source, one, zero, scope, None)?;
        let initial = [Some(zero)];
        let loop_inst = b.emit_loop(header, exit, latch, if mode == 9 { &[] } else { &initial })?;
        b.set_inst_source_loc(loop_inst, loc)?;
        b.add_decoration(loop_inst, IrOp::LoopMaxItersDecoration, &[Some(one)])?;
        b.set_insert_location(InsertLocation::AtEnd(header));
        let index = if mode == 9 {
            zero
        } else {
            let index = b.emit_param(Some(i))?;
            b.add_name_hint_decoration(index, b"index")?;
            index
        };
        for _ in 0..4 {
            b.emit_debug_no_scope()?;
        }
        let value = b.emit_add(i, index, one)?;
        b.add_name_hint_decoration(value, b"value")?;
        let condition = b.emit_less(value, limit)?;
        if matches!(mode, 4 | 11 | 13) {
            b.emit_add(i, limit, one)?;
        }
        if mode == 4 {
            b.emit_add(i, limit, one)?;
        }
        if mode == 13 {
            b.emit_debug_value(debug, value)?;
        }
        let leave = bridge.unwrap_or(exit);
        if mode == 6 {
            b.emit_conditional_branch(condition, body, exit)?;
        } else if mode % 2 != 0 {
            b.emit_if_else(condition, body, leave, body)?;
        } else {
            b.emit_if_else(condition, leave, body, if mode == 8 { exit } else { body })?;
        }
        if let Some(bridge) = bridge {
            b.set_insert_location(InsertLocation::AtEnd(bridge));
            b.emit_debug_no_scope()?;
            if mode == 5 {
                b.emit_add(i, limit, one)?;
            }
            b.emit_branch(exit, &[])?;
        }
        b.set_insert_location(InsertLocation::AtEnd(body));
        let next = b.emit_add(i, value, index)?;
        if mode == 12 {
            b.add_decoration(next, IrOp::DependsOnDecoration, &[Some(value)])?;
        }
        match mode {
            3 => {
                b.emit_conditional_branch(condition, exit, latch)?;
            }
            7 => {
                b.emit_conditional_branch(condition, bridge.unwrap(), latch)?;
            }
            10 => {
                let alt = alternative.unwrap();
                b.emit_conditional_branch(condition, latch, alt)?;
                b.set_insert_location(InsertLocation::AtEnd(alt));
                b.emit_branch(latch, &[])?;
            }
            11 => {
                b.emit_branch(latch, &[])?;
            }
            _ => {}
        }
        if latch != header {
            b.set_insert_location(InsertLocation::AtEnd(latch));
        }
        let args = [Some(next)];
        b.emit_branch(header, if mode == 9 { &[] } else { &args })?;
        b.set_insert_location(InsertLocation::AtEnd(exit));
        let result = b.emit_add(i, value, index)?;
        b.emit_return_value(Some(result))?;
        let changed = invert_loops(&mut m)?;
        writeln!(output, "{} {}", mode, u8::from(changed)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-invert-loops")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_tuple_lowering() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_lower_tuple_types::lower_tuples,
    };
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..5 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let v = b.get_type(IrOp::VoidType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        if mode == 4 {
            let raw = b.get_type(IrOp::TupleType, &[None])?;
            let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let f = b.create_func()?;
            let sig = b.get_func_type(v, &[raw], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(raw))?;
            b.emit_get_tuple_element(Some(i), p, zero)?;
            let var = b.emit_var(raw, None)?;
            b.emit_element_address_as(ptr, var, zero)?;
            let space = crate::type_system_shared::AddressSpace::StorageBuffer;
            let scoped = b.emit_var(raw, Some(space))?;
            b.emit_element_address_as(ptr, scoped, zero)?;
            b.emit_return()?;
        } else if mode == 0 {
            let pair = b.get_tuple_type(&[i, i])?;
            let text = b.get_string_value(b"Context")?;
            let name = b.get_type(IrOp::TupleNameType, &[Some(text)])?;
            b.add_decoration(name, IrOp::AutodiffParameterContextTypeDecoration, &[])?;
            let nested = b.get_tuple_type(&[i, pair, name])?;
            let array = b.get_type(IrOp::ArrayType, &[Some(nested), Some(two)])?;
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, array)?;
            let indexed = b.emit_inst(IrOp::IndexedFieldKey, Some(v), &[Some(pair), Some(one)])?;
            let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let f = b.create_func()?;
            let sig = b.get_func_type(pair, &[pair, record], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(pair))?;
            let r = b.emit_param(Some(record))?;
            let args = [Some(one), Some(zero)];
            let made = b.emit_make_tuple(Some(pair), &args)?;
            let context = b.emit_make_tuple(Some(nested), &[Some(zero), Some(made)])?;
            b.emit_get_tuple_element(Some(pair), context, one)?;
            b.emit_field_extract_as(i, p, indexed)?;
            b.emit_update_element_chain(r, &[key, zero, one, zero].map(Some), two)?;
            b.emit_update_element_chain(p, &[Some(one)], two)?;
            let var = b.emit_var(pair, None)?;
            b.emit_store(var, made)?;
            let addr = b.emit_element_address_as(ptr, var, zero)?;
            b.emit_store(addr, one)?;
            let sw = b.emit_swizzle(pair, p, &args)?;
            let scalar = b.emit_swizzle(i, sw, &args[..1])?;
            let updated = b.emit_swizzle_set(Some(pair), p, scalar, &args[..1])?;
            let both = b.emit_swizzle_set(Some(pair), updated, sw, &args)?;
            b.emit_swizzled_store(var, scalar, &args[..1])?;
            b.emit_swizzled_store(var, both, &args)?;
            b.emit_return_value(Some(both))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
            let made = b.emit_make_tuple(Some(pair), &args)?;
            b.emit_return_value(Some(made))?;
        } else {
            let kind = b.get_type(IrOp::TypeKind, &[])?;
            let witness = b.get_type(IrOp::WitnessTableType, &[Some(v)])?;
            let n = if mode == 3 { 1 } else { 3 };
            let pack = b.get_type(IrOp::TypePack, &[Some(i); 3][..n])?;
            let result = b.get_tuple_type(&[i; 3][..n - 1])?;
            let op = if mode == 1 {
                IrOp::TrimFirstOfPack
            } else {
                IrOp::TrimLastOfPack
            };
            let trim = |b: &mut IrBuilder<'_>, ty, base| -> Result<InstId, IrError> {
                let w = b.emit_inst(IrOp::NonEmptyPackWitness, Some(witness), &[Some(base)])?;
                b.emit_inst(op, Some(ty), &[Some(base), Some(w)])
            };
            trim(&mut b, kind, pack)?;
            let f = b.create_func()?;
            let sig = b.get_func_type(result, &[pack], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(pack))?;
            let made = b.emit_make_value_pack(Some(pack), &[zero, one, two].map(Some)[..n])?;
            trim(&mut b, result, made)?;
            let ret = trim(&mut b, result, p)?;
            b.emit_return_value(Some(ret))?;
        }
        lower_tuples(&mut m, None)?;
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-tuples")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_any_value_inference() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_any_value_inference::{
            diagnose_circular_conformances, infer_any_value_size_where_necessary,
        },
        ir_layout::LayoutTarget,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"conformance.slang".to_vec()),
        b"interface\nstruct\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let site = view.read().unwrap().range().loc_at(10).unwrap();
    let target = LayoutTarget::new(compile_target::HLSL, &CompilerOptionSet::default());
    for mode in 0..11 {
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let two = b.get_default_int_value(2)?;
        let mut make_interface = |name: &[u8]| -> Result<InstId, IrError> {
            let interface = b.create_interface_type(&[])?;
            b.add_name_hint_decoration(interface, name)?;
            b.set_inst_source_loc(interface, loc)?;
            Ok(interface)
        };
        let a = make_interface(b"IA")?;
        let c = make_interface(b"IC")?;
        let d = make_interface(b"ID")?;
        let record =
            |b: &mut IrBuilder<'_>, name: &[u8], field: InstId| -> Result<InstId, IrError> {
                let ty = b.create_struct_type()?;
                b.add_name_hint_decoration(ty, name)?;
                b.set_inst_source_loc(ty, site)?;
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(ty), key, field)?;
                Ok(ty)
            };
        let plain = record(&mut b, b"Plain", i)?;
        let aa = record(&mut b, b"Self", a)?;
        let array = b.get_type(IrOp::ArrayType, &[Some(c), Some(two)])?;
        let ac = record(&mut b, b"Array", array)?;
        let cd = record(&mut b, b"Member", d)?;
        let da = record(&mut b, b"Back", a)?;
        match mode {
            0 => {
                b.create_witness_table(a, Some(ac))?;
                b.create_witness_table(c, Some(cd))?;
                b.create_witness_table(d, Some(plain))?;
            }
            1 => {
                b.create_witness_table(a, Some(aa))?;
                let alt = record(&mut b, b"SelfAlt", a)?;
                b.create_witness_table(a, Some(alt))?;
            }
            2 => {
                b.create_witness_table(a, Some(plain))?;
                b.create_witness_table(a, Some(ac))?;
                b.create_witness_table(c, Some(cd))?;
                b.create_witness_table(d, Some(da))?;
            }
            3 => {
                b.create_witness_table(a, Some(aa))?;
                b.create_witness_table(a, Some(plain))?;
            }
            4 => {
                b.add_decoration(a, IrOp::AnyValueSizeDecoration, &[Some(two)])?;
                b.create_witness_table(a, Some(plain))?;
                b.create_witness_table(a, Some(aa))?;
            }
            5 => {
                b.add_decoration(a, IrOp::BuiltinDecoration, &[])?;
                b.add_decoration(c, IrOp::ComInterfaceDecoration, &[])?;
                b.create_witness_table(a, Some(aa))?;
                b.create_witness_table(c, Some(ac))?;
            }
            6 => {
                let ptr = b.get_type(IrOp::PtrType, &[Some(a)])?;
                let indirect = record(&mut b, b"Indirect", ptr)?;
                b.create_witness_table(a, Some(indirect))?;
            }
            7 => {
                let max = b.get_default_int_value(64)?;
                b.add_decoration(a, IrOp::AnyValueSizeDecoration, &[Some(max)])?;
                b.create_witness_table(a, Some(plain))?;
            }
            8 => {
                b.create_witness_table(a, Some(aa))?;
                b.create_witness_table(c, Some(aa))?;
                b.create_witness_table(a, Some(plain))?;
            }
            9 => {
                let kind = b.get_type(IrOp::TypeKind, &[])?;
                let generic = b.emit_generic()?;
                b.set_insert_location(InsertLocation::AtEnd(generic));
                b.emit_block()?;
                let arg = b.emit_param(Some(kind))?;
                b.emit_return_value(Some(arg))?;
                b.set_insert_location(InsertLocation::AtEnd(root));
                let spec = b.emit_specialize(Some(kind), generic, &[Some(a)])?;
                let ty = b.get_type(IrOp::ArrayType, &[Some(spec), Some(two)])?;
                let nested = record(&mut b, b"Nested", ty)?;
                b.create_witness_table(a, Some(nested))?;
            }
            10 => {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(cd), key, c)?;
                b.create_witness_table(a, Some(cd))?;
                b.create_witness_table(c, Some(plain))?;
                let other = record(&mut b, b"Other", i)?;
                b.create_witness_table(d, Some(other))?;
                let one = b.get_default_int_value(1)?;
                b.add_decoration(c, IrOp::AnyValueSizeDecoration, &[Some(one)])?;
                b.add_decoration(d, IrOp::AnyValueSizeDecoration, &[Some(two)])?;
            }
            _ => unreachable!(),
        }
        diagnose_circular_conformances(&m, &mut sink)?;
        if !matches!(mode, 1 | 2 | 9) {
            infer_any_value_size_where_necessary(&mut m, target, &mut sink)?;
        }
        writeln!(output, "{} {}", mode, sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-any-value")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_cuda_storage() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::{MATRIX_LAYOUT_COLUMN_MAJOR, MATRIX_LAYOUT_ROW_MAJOR},
        ir::IrBuilder,
        ir_lower_cuda_builtin_types::{BuiltinTypeLoweringEnv, lower_type},
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..10 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let scalar = b.get_type(IrOp::FloatType, &[])?;
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let layout = b.get_default_int_value(i64::from(if mode == 1 {
            MATRIX_LAYOUT_COLUMN_MAJOR
        } else {
            MATRIX_LAYOUT_ROW_MAJOR
        }))?;
        let matrix = b.get_type(IrOp::MatrixType, &[scalar, two, three, layout].map(Some))?;
        let vector = b.get_vector_type(scalar, 3)?;
        let array = b.get_array_type_base(IrOp::ArrayType, vector, Some(two), None)?;
        let record = b.create_struct_type()?;
        b.add_name_hint_decoration(record, b"Record")?;
        b.add_name_hint_decoration(record, b"Tagged")?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, i)?;
        if mode == 4 {
            for field in [matrix, array, vector, array] {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(record), key, field)?;
            }
        }
        if mode == 7 {
            for field in [None, Some(vector)] {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(record), key, field)?;
            }
        }
        let stride = b.get_default_int_value(16)?;
        let scalar_array = b.get_array_type_base(IrOp::ArrayType, i, Some(two), Some(stride))?;
        let raw = b.get_array_type_base(IrOp::ArrayType, None, Some(two), None)?;
        let unknown = b.get_array_type_base(IrOp::ArrayType, i, None, None)?;
        let ty = [
            matrix, matrix, vector, array, record, record, scalar_array, record, raw, unknown,
        ][mode];
        let mut env = BuiltinTypeLoweringEnv::default();
        let info = lower_type(&mut env, &mut b, ty, b"_cuda")?;
        let again = lower_type(&mut env, &mut b, ty, b"_unused")?;
        write!(output, "{} {} ", mode, env.cached_type_count()).unwrap();
        for flag in [
            info.original_type == Some(ty),
            info.lowered_type == Some(ty),
            info.lowered_inner_array_type.is_some(),
            info.lowered_inner_struct_key.is_some(),
            info.convert_original_to_lowered.is_some(),
            info.convert_lowered_to_original.is_some(),
            info.lowered_type == again.lowered_type,
            info.convert_original_to_lowered == again.convert_original_to_lowered,
            info.convert_lowered_to_original == again.convert_lowered_to_original,
        ] {
            write!(output, "{}", u8::from(flag)).unwrap();
        }
        writeln!(output).unwrap();
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-cuda-storage")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn failed_outer_transaction_rewinds_cuda_type_cache() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_lower_cuda_builtin_types::{BuiltinTypeLoweringEnv, lower_type},
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let mut env = BuiltinTypeLoweringEnv::default();
    let int = b.get_type(IrOp::IntType, &[])?;
    let pair = b.get_vector_type(int, 2)?;
    let triple = b.get_vector_type(int, 3)?;
    let prev = lower_type(&mut env, &mut b, pair, b"")?;
    let before = b.module().children(root)?.collect::<Vec<_>>();
    let result = b.transact(|b| {
        lower_type(&mut env, b, triple, b"_discarded")?;
        assert_eq!(env.cached_type_count(), 2);
        Err::<(), _>(IrError::InvalidOperand)
    });
    assert_eq!(result, Err(IrError::InvalidOperand));
    assert!(b.module().children(root)?.eq(before));
    assert_eq!(env.cached_type(pair), Some(prev));
    assert!(env.cached_type(triple).is_none());
    let retry = lower_type(&mut env, &mut b, triple, b"_retry")?;
    assert_eq!(b.module().require(retry.convert_original_to_lowered.unwrap())?.op(), IrOp::Func);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_global_values() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_legalize_global_values::{
            GlobalInliningTarget, GlobalInstInliningContextGeneric,
            inline_global_constants_for_legalization,
        },
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    struct InlineTarget;
    impl GlobalInliningTarget for InlineTarget {
        fn is_legal_global_inst_for_target(
            &self,
            m: &IrModule,
            id: InstId,
        ) -> Result<bool, IrError> {
            Ok(!matches!(m.require(id)?.op(), IrOp::Add | IrOp::SPIRVAsm))
        }
        fn is_inlinable_global_inst_for_target(
            &self,
            m: &IrModule,
            id: InstId,
        ) -> Result<bool, IrError> {
            Ok(m.require(id)?.op() == IrOp::SPIRVAsm)
        }
        fn should_be_inlined_for_target(&self, m: &IrModule, id: InstId) -> Result<bool, IrError> {
            Ok(m.require(id)?.op() == IrOp::Mul)
        }
        fn get_outside_asm(&self, m: &IrModule, id: InstId) -> Result<InstId, IrError> {
            if let Some(parent) = m.require(id)?.parent()
                && m.require(parent)?.op() == IrOp::SPIRVAsm
            {
                return Ok(parent);
            }
            Ok(id)
        }
    }
    let sources = SourceManager::default();
    let mut output = Vec::new();
    {
        let mut m = IrModule::new();
        let ctx = GlobalInstInliningContextGeneric::new(InlineTarget);
        for n in 0..IrOp::COUNT {
            let id = m.allocate_inst(IrOp::from_raw(n as i32), 0)?;
            write!(
                output,
                "{}",
                u8::from(ctx.is_inlinable_global_inst(&m, id)?)
            )
            .unwrap();
        }
        writeln!(output).unwrap();
    }
    for mode in 0..15 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let args = [Some(one), Some(two)];
        let mut constructor = None;
        let mut retained = None;
        let (ty, value) = if mode < 8 || mode == 14 {
            let record = b.create_struct_type()?;
            let x = b.create_struct_key()?;
            let y = b.create_struct_key()?;
            b.create_struct_field(Some(record), x, i)?;
            b.create_struct_field(Some(record), y, i)?;
            let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let ctor = b.create_func()?;
            constructor = Some(ctor);
            let sig = b.get_func_type(record, &[i, i], None)?;
            b.set_full_type(ctor, sig)?;
            let flag = b.get_bool_value(mode != 3 && mode != 14)?;
            b.add_decoration(ctor, IrOp::ConstructorDecoration, &[Some(flag)])?;
            b.set_insert_location(InsertLocation::AtEnd(ctor));
            b.emit_block()?;
            let first = b.emit_param(Some(i))?;
            let second = b.emit_param(Some(i))?;
            let var = b.emit_var(record, None)?;
            let fy = b.emit_field_address_as(ptr, var, y)?;
            b.emit_store(fy, first)?;
            if mode == 4 {
                b.emit_load(var)?;
            }
            if mode == 5 {
                b.emit_debug_no_scope()?;
            }
            let fx = b.emit_field_address_as(ptr, var, if mode == 2 { y } else { x })?;
            b.emit_store(fx, if mode == 1 { first } else { second })?;
            let loaded = b.emit_load(var)?;
            b.emit_return_value(Some(loaded))?;
            if mode == 6 {
                b.emit_block()?;
                let loaded = b.emit_load(var)?;
                b.emit_return_value(Some(loaded))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(root));
            let value = b.emit_call(Some(record), ctor, &args)?;
            if mode == 7 || mode == 14 {
                let ty = b.get_array_type_base(IrOp::ArrayType, record, Some(two), None)?;
                (ty, b.emit_make_array(Some(ty), &[Some(value); 2])?)
            } else {
                (record, value)
            }
        } else if mode < 10 {
            let half = b.get_type(IrOp::HalfType, &[])?;
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, half)?;
            let item = b.get_float_value(half, 1.5)?;
            (record, b.emit_make_struct(Some(record), &[Some(item)])?)
        } else if mode < 12 {
            let ty = b.get_vector_type(i, 2)?;
            let v = b.emit_make_vector(Some(ty), &args)?;
            let splat = b.emit_make_vector_from_scalar(ty, two)?;
            let value = b.emit_add(ty, v, splat)?;
            b.add_name_hint_decoration(value, b"sum")?;
            (ty, value)
        } else if mode == 12 {
            let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, sampler)?;
            let param = b.create_global_param(Some(sampler))?;
            let aggregate = b.emit_make_struct(Some(record), &[Some(param)])?;
            let value = b.emit_make_struct(Some(record), &[Some(param)])?;
            b.add_name_hint_decoration(aggregate, b"unused")?;
            (record, value)
        } else {
            let shared = b.emit_add(i, one, two)?;
            let legal = b.emit_sub(i, two, one)?;
            retained = Some(legal);
            let product = b.emit_mul(i, shared, legal)?;
            let assembly = b.emit_spirv_asm(Some(i))?;
            b.set_insert_location(InsertLocation::AtEnd(assembly));
            let opcode = b.emit_spirv_asm_operand_literal(one)?;
            b.emit_spirv_asm_inst(opcode, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            (i, b.emit_sub(i, product, assembly)?)
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        if mode == 0 {
            b.emit_call(Some(ty), constructor.unwrap(), &args)?;
        }
        if mode == 13 {
            b.emit_add(i, value, value)?;
            b.emit_sub(i, retained.unwrap(), one)?;
            let location = b.insert_location();
            let assembly = b.emit_spirv_asm(Some(i))?;
            b.set_insert_location(InsertLocation::AtEnd(assembly));
            b.emit_spirv_asm_operand_inst(value)?;
            b.set_insert_location(location);
        }
        b.emit_return_value(Some(value))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let global = b.create_global_var(ty, None)?;
        b.set_insert_location(InsertLocation::AtEnd(global));
        b.emit_block()?;
        b.emit_return_value(Some(value))?;
        if mode == 13 {
            GlobalInstInliningContextGeneric::new(InlineTarget)
                .inline_global_values_and_remove_if_unused(&mut m)?;
        } else {
            let target = if matches!(mode, 9 | 11) {
                compile_target::CUDA_SOURCE
            } else {
                compile_target::HLSL
            };
            inline_global_constants_for_legalization(&mut m, target)?;
        }
        writeln!(output, "{mode}").unwrap();
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-globals")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn global_inlining_restores_decisions_after_failure() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_clone::IrCloneEnv,
        ir_legalize_global_values::{GlobalInliningTarget, GlobalInstInliningContextGeneric},
    };
    struct Reject(InstId);
    impl GlobalInliningTarget for Reject {
        fn is_legal_global_inst_for_target(&self, _: &IrModule, id: InstId) -> Result<bool, IrError> {
            if id == self.0 {
                return Err(IrError::InvalidPayload);
            }
            Ok(false)
        }
        fn is_inlinable_global_inst_for_target(&self, _: &IrModule, _: InstId) -> Result<bool, IrError> {
            Ok(false)
        }
        fn should_be_inlined_for_target(&self, _: &IrModule, _: InstId) -> Result<bool, IrError> {
            Ok(false)
        }
        fn get_outside_asm(&self, _: &IrModule, id: InstId) -> Result<InstId, IrError> {
            Ok(id)
        }
    }

    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let ty = b.get_type(IrOp::IntType, &[])?;
    let one = b.get_default_int_value(1)?;
    let a = b.emit_add(ty, one, one)?;
    let z = b.emit_sub(ty, one, one)?;
    let f = b.create_func()?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let block = b.emit_block()?;
    let sum = b.emit_add(ty, a, z)?;
    let ret = b.emit_return_value(Some(sum))?;
    let mut context = GlobalInstInliningContextGeneric::new(Reject(z));
    context.should_inline.insert(one, false);
    let before = context.should_inline.clone();
    assert_eq!(
        context.inline_global_values_and_remove_if_unused(&mut m),
        Err(IrError::InvalidPayload)
    );
    assert_eq!(context.should_inline, before);
    assert!(m.children(block)?.eq([sum, ret]));
    assert_eq!(m.require(sum)?.operand(0), Some(a));
    let mut env = IrCloneEnv::default();
    env.set_replacement(a, None);
    context.should_inline.insert(a, true);
    let mut b = IrBuilder::new(&mut m);
    assert_eq!(context.inline_inst(&mut b, &mut env, a)?, None);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_matrix_types() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::{MATRIX_LAYOUT_COLUMN_MAJOR, MATRIX_LAYOUT_ROW_MAJOR},
        ir::IrBuilder,
        ir_legalize_matrix_types::{
            is_matrix_type_legalized_to_vector_array, legalize_matrix_types,
        },
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let matrix = |b: &mut IrBuilder<'_>, element, rows, cols, layout| {
        b.get_type(IrOp::MatrixType, &[element, rows, cols, layout].map(Some))
    };
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let layout = b.get_default_int_value(i64::from(MATRIX_LAYOUT_ROW_MAJOR))?;
        for format in 0..target::TARGET_COUNT_OF {
            for llvm in [false, true] {
                for k in IrOp::FirstBasicType.raw()..=IrOp::LastBasicType.raw() {
                    let element = b.get_type(IrOp::from_raw(k), &[])?;
                    let ty = matrix(&mut b, element, two, three, layout)?;
                    let lower =
                        is_matrix_type_legalized_to_vector_array(b.module(), format, llvm, ty)?;
                    write!(output, "{}", u8::from(lower)).unwrap();
                }
                writeln!(output).unwrap();
            }
        }
    }
    for format in [target::HLSL, target::SPIRV, target::HOST_LLVM_IR] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let one = b.get_default_int_value(1)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let two = b.get_int_value(uint, 2)?;
        let three = b.get_default_int_value(3)?;
        let layout = b.get_default_int_value(i64::from(MATRIX_LAYOUT_COLUMN_MAJOR))?;
        b.get_type(IrOp::MatrixType, &[Some(i), None, Some(three), Some(layout)])?;
        b.get_type(IrOp::MatrixType, &[Some(i), Some(two), None, Some(layout)])?;
        let ints = matrix(&mut b, i, two, three, layout)?;
        let floats = matrix(&mut b, fp, two, three, layout)?;
        let bools = matrix(&mut b, boolean, two, three, layout)?;
        let vec = b.get_type(IrOp::VectorType, &[Some(i), Some(three)])?;
        let f = b.create_func()?;
        let sig = b.get_func_type(ints, &[ints, floats, vec], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let x = b.emit_param(Some(ints))?;
        let y = b.emit_param(Some(floats))?;
        let row = b.emit_param(Some(vec))?;
        let values =
            b.emit_make_matrix(Some(ints), &[one, three, one, three, one, three].map(Some))?;
        let pair = b.emit_make_matrix(Some(ints), &[Some(row); 2])?;
        let splat = b.emit_make_matrix_from_scalar(ints, one)?;
        let sum = b.emit_add(ints, x, values)?;
        b.emit_inst(IrOp::Sub, Some(ints), &[Some(one), Some(pair)])?;
        b.emit_inst(IrOp::BitOr, Some(ints), &[Some(splat), Some(row)])?;
        b.emit_inst(IrOp::Mul, Some(ints), &[Some(row), Some(x)])?;
        let casted = b.emit_inst(IrOp::CastFloatToInt, Some(ints), &[Some(y)])?;
        b.emit_inst(IrOp::CastIntToFloat, Some(floats), &[Some(casted)])?;
        b.emit_inst(IrOp::BitNot, Some(ints), &[Some(x)])?;
        b.emit_inst(IrOp::Neg, Some(ints), &[Some(pair)])?;
        let cmp = b.emit_inst(IrOp::Less, Some(bools), &[Some(one), Some(x)])?;
        b.emit_inst(IrOp::Eql, Some(bools), &[Some(y), Some(y)])?;
        b.emit_inst(IrOp::Geq, Some(bools), &[Some(values), Some(one)])?;
        b.emit_inst(IrOp::Not, Some(bools), &[Some(cmp)])?;
        b.emit_return_value(Some(sum))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let generic = b.emit_generic()?;
        b.set_insert_location(InsertLocation::AtEnd(generic));
        b.emit_block()?;
        let value = b.emit_make_matrix_from_scalar(ints, one)?;
        b.emit_return_value(Some(value))?;
        legalize_matrix_types(&mut m, format, false, None)?;
        show_function(&m, root, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-matrices")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn matrix_legalization_rolls_back_wrong_row_width() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::MATRIX_LAYOUT_ROW_MAJOR,
        ir::{IrBuilder, IrError},
        ir_legalize_matrix_types::legalize_matrix_types,
        type_text_util::compile_target,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let two = b.get_default_int_value(2)?;
    let three = b.get_default_int_value(3)?;
    let layout = b.get_default_int_value(i64::from(MATRIX_LAYOUT_ROW_MAJOR))?;
    let ty = b.get_type(IrOp::MatrixType, &[i, two, three, layout].map(Some))?;
    let short = b.get_vector_type(i, 2)?;
    let row = b.emit_make_vector(Some(short), &[Some(two), Some(three)])?;
    let value = b.emit_make_matrix(Some(ty), &[Some(row); 2])?;
    let before = m.children(root)?.collect::<Vec<_>>();
    assert_eq!(
        legalize_matrix_types(&mut m, compile_target::SPIRV, false, None),
        Err(IrError::InvalidOperand)
    );
    assert!(m.children(root)?.eq(before));
    assert_eq!(m.data_type(value)?, Some(ty));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_cfg_simplification() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_simplify_cfg::{
            CfgSimplificationOptions, is_trivial_single_iteration_loop, simplify_cfg,
            simplify_cfg_in_func,
        },
    };
    use std::io::Write as _;
    let mut failures = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..24 {
        let mut output = Vec::new();
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let yes = b.get_bool_value(true)?;
        let no = b.get_bool_value(false)?;
        let sig = b.get_func_type(i, &[i], None)?;
        let callee = b.create_func()?;
        b.set_full_type(callee, sig)?;
        if mode == 16 {
            b.add_decoration(callee, IrOp::ReadNoneDecoration, &[])?;
        }
        let generic = if mode == 19 || mode == 20 {
            let g = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(g));
            b.emit_block()?;
            Some(g)
        } else {
            None
        };
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if generic.is_some() {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let cond = b.emit_less(input, one)?;
        let a = b.emit_block()?;
        let c = b.emit_block()?;
        let end = b.emit_block()?;
        let mut options = CfgSimplificationOptions::default();
        let mut candidate = None;
        if mode <= 4 || mode == 23 {
            b.set_insert_location(InsertLocation::AtEnd(start));
            let condition = if mode == 23 { b.get_poison(boolean)? } else { cond };
            b.emit_if_else(condition, a, c, end)?;
            for (block, t, f, val) in [(a, yes, no, zero), (c, no, yes, one)] {
                b.set_insert_location(InsertLocation::AtEnd(block));
                if mode == 2 {
                    b.emit_debug_no_scope()?;
                }
                if (mode == 3 && block == c) || (mode == 4 && block == a) {
                    b.emit_add(i, input, one)?;
                }
                let values = [t, f, val, val, input].map(Some);
                b.emit_branch(
                    end,
                    match mode {
                        0 | 23 => &values,
                        1 | 2 => &values[4..],
                        _ => &[],
                    },
                )?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            if mode == 0 || mode == 23 {
                let p = b.emit_param(Some(boolean))?;
                let q = b.emit_param(Some(boolean))?;
                let x = b.emit_param(Some(i))?;
                let y = b.emit_param(Some(i))?;
                let z = b.emit_param(Some(i))?;
                b.emit_not(boolean, p)?;
                b.emit_not(boolean, q)?;
                let sum = b.emit_add(i, x, y)?;
                let result = b.emit_add(i, sum, z)?;
                b.emit_return_value(Some(result))?;
            } else {
                let result = if mode < 3 {
                    b.emit_param(Some(i))?
                } else {
                    input
                };
                b.emit_return_value(Some(result))?;
            }
        } else if mode <= 9 {
            let bridge = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            let cases = [zero, bridge, one, c].map(Some);
            b.emit_switch(input, end, a, if mode == 9 { &[] } else { &cases })?;
            b.set_insert_location(InsertLocation::AtEnd(bridge));
            b.emit_debug_no_scope()?;
            b.emit_branch(c, &[])?;
            for block in [a, c] {
                b.set_insert_location(InsertLocation::AtEnd(block));
                if mode == 7 && block == c {
                    b.emit_add(i, input, one)?;
                }
                let arg = [Some(if mode == 6 && block == c { one } else { zero })];
                b.emit_branch(end, if mode >= 8 { &[] } else { &arg })?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            let value = if mode >= 8 {
                input
            } else {
                b.emit_param(Some(i))?
            };
            b.emit_return_value(Some(value))?;
        } else if mode <= 17 {
            b.set_insert_location(InsertLocation::AtEnd(start));
            let var = b.emit_var(i, None)?;
            let loop_inst = b.emit_loop(a, end, if mode <= 11 { c } else { a }, &[Some(input)])?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let index = b.emit_param(Some(i))?;
            if mode <= 11 {
                b.emit_branch(end, &[])?;
            } else {
                b.emit_if_else(cond, c, end, c)?;
            }
            b.set_insert_location(InsertLocation::AtEnd(c));
            if mode <= 11 {
                b.emit_return_value(Some(input))?;
            } else {
                if mode == 13 || mode == 14 {
                    b.emit_store(var, index)?;
                }
                if mode == 15 || mode == 16 {
                    b.emit_call(Some(i), callee, &[Some(index)])?;
                }
                let next = b.emit_add(i, index, one)?;
                b.emit_branch(a, &[Some(next)])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            let result = match mode {
                14 => b.emit_load(var)?,
                17 => index,
                _ => input,
            };
            b.emit_return_value(Some(result))?;
            if mode == 11 {
                options = CfgSimplificationOptions::fast();
            }
            candidate = Some(loop_inst);
        } else if mode >= 21 {
            let resume = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            let outer = b.emit_loop(a, end, a, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let inner = b.emit_loop(c, resume, c, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            if mode == 21 {
                b.emit_conditional_branch(cond, end, resume)?;
            } else {
                b.emit_branch(end, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(resume));
            if mode == 21 {
                b.emit_branch(a, &[])?;
            } else {
                b.emit_unreachable()?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            b.emit_return_value(Some(input))?;
            options.remove_side_effect_free_loops = false;
            candidate = Some(if mode == 21 { inner } else { outer });
        } else {
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_branch(a, &[Some(input)])?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let value = b.emit_param(Some(i))?;
            b.emit_branch(end, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            b.emit_branch(end, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            b.emit_return_value(Some(value))?;
        }
        let tree = m.find_or_create_dominator_tree(f)?;
        let trivial = if let Some(id) = candidate {
            let result = is_trivial_single_iteration_loop(&m, tree.as_deref(), f, id)?;
            assert_eq!(result, is_trivial_single_iteration_loop(&m, None, f, id)?);
            i32::from(result)
        } else {
            -1
        };
        let changed = if mode == 20 {
            simplify_cfg_in_func(&mut m, generic.unwrap(), options)?
        } else if mode % 2 != 0 {
            simplify_cfg(&mut m, options)?
        } else {
            simplify_cfg_in_func(&mut m, f, options)?
        };
        writeln!(
            output,
            "{mode} {trivial} {} {}",
            u8::from(changed),
            u8::from(m.find_dominator_tree(f).is_some())
        )
        .unwrap();
        show_function(&m, f, &sources, &mut output);
        let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
            .arg("ir-cfg-simplify")
            .arg(mode.to_string())
            .output()
            .unwrap();
        if !native.status.success() || native.stdout != output {
            failures.push(format!(
                "CFG {mode} ({})\n{}Rust\n{}Native\n{}",
                native.status,
                String::from_utf8_lossy(&native.stderr),
                String::from_utf8_lossy(&output),
                String::from_utf8_lossy(&native.stdout)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_single_return() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_single_return::{
            convert_func_to_single_return_form, get_return_count, is_single_return_func,
        },
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"return.slang".to_vec()), b"f\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..9 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let result = if mode == 1 || mode == 4 {
            b.get_type(IrOp::VoidType, &[])?
        } else {
            i
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(result, &[i, i], None)?;
        b.set_full_type(f, sig)?;
        b.set_inst_source_loc(f, loc)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let y = b.emit_param(Some(i))?;
        b.add_name_hint_decoration(x, b"x")?;
        if mode < 3 {
            let cond = b.emit_less(x, y)?;
            let left = b.emit_block()?;
            let right = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_if_else(cond, left, right, right)?;
            b.set_insert_location(InsertLocation::AtEnd(left));
            match mode {
                0 => b.emit_return_value(Some(x))?,
                1 => b.emit_return()?,
                _ => b.emit_missing_return()?,
            };
            b.set_insert_location(InsertLocation::AtEnd(right));
            if mode == 1 {
                b.emit_return()?;
            } else {
                b.emit_return_value(Some(y))?;
            }
        } else if mode == 3 {
            b.emit_unreachable()?;
        } else if mode == 4 || mode == 7 {
            b.emit_inst(IrOp::Return, None, &[])?;
        } else if mode == 8 {
            b.emit_return_value(None)?;
        } else if mode == 5 {
            let body = b.emit_block()?;
            let leave = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_loop(body, leave, body, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let cond = b.emit_less(x, y)?;
            let early = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            b.emit_if_else(cond, early, leave, leave)?;
            b.set_insert_location(InsertLocation::AtEnd(early));
            b.emit_return_value(Some(x))?;
            b.set_insert_location(InsertLocation::AtEnd(leave));
            b.emit_return_value(Some(y))?;
        } else {
            let body = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_branch(body, &[Some(x)])?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let value = b.emit_param(Some(i))?;
            b.emit_return_value(Some(value))?;
        }
        let mut report = |m: &IrModule| -> Result<(), crate::ir::IrError> {
            writeln!(
                output,
                "{} {}",
                get_return_count(m, f)?,
                u8::from(is_single_return_func(m, f)?)
            )
            .unwrap();
            Ok(())
        };
        report(&m)?;
        convert_func_to_single_return_form(&mut m, f)?;
        report(&m)?;
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-single-return")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn single_return_restores_preceding_cfg_merge_on_type_error() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_single_return::convert_func_to_single_return_form,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let f = b.create_func()?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let first = b.emit_block()?;
    let last = b.emit_block()?;
    let ret = b.emit_return()?;
    b.set_insert_location(InsertLocation::AtEnd(first));
    let branch = b.emit_branch(last, &[])?;
    assert_eq!(
        convert_func_to_single_return_form(&mut m, f),
        Err(IrError::InvalidInstruction)
    );
    assert_eq!(m.children(f)?.collect::<Vec<_>>(), [first, last]);
    assert_eq!(m.block_terminator(first)?, Some(branch));
    assert_eq!(m.block_terminator(last)?, Some(ret));
    assert_eq!(m.require(branch)?.operand(0), Some(last));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_redundancy() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_redundancy_removal::{
            eliminate_redundant_load_store, remove_available_in_downstream_module_decorations,
            remove_redundancy, remove_redundancy_in_func,
        },
        ir_util::CalleeSideEffectCache,
        type_system_shared::{AccessQualifier, AddressSpace},
        type_text_util::compile_target as target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..26 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let ptr = b.get_pointer_type(
            IrOp::PtrType,
            i,
            if mode >= 24 {
                AccessQualifier::ReadWrite
            } else {
                AccessQualifier::Immutable
            },
            AddressSpace::Generic,
            Some(layout),
        )?;
        let key = b.create_struct_key()?;
        let inner = b.create_struct_type()?;
        b.create_struct_field(Some(inner), key, i)?;
        let outer = b.create_struct_type()?;
        let field = b.create_struct_key()?;
        b.create_struct_field(Some(outer), field, inner)?;
        let row = b.get_array_type(i, Some(two), None)?;
        let array = b.get_array_type(row, Some(two), None)?;
        let in_array = b.get_borrow_in_param_type(
            array,
            if mode == 15 {
                AddressSpace::UserPointer
            } else {
                AddressSpace::Generic
            },
            false,
        )?;
        let in_record = b.get_borrow_in_param_type(outer, AddressSpace::Generic, false)?;
        let by_ref = b.get_borrow_in_param_type(
            i,
            if mode == 19 {
                AddressSpace::Uniform
            } else {
                AddressSpace::Generic
            },
            false,
        )?;
        let helper = b.create_func()?;
        let helper_args = [by_ref];
        let helper_sig = b.get_func_type(i, if mode >= 24 { &[] } else { &helper_args }, None)?;
        b.set_full_type(helper, helper_sig)?;
        if mode == 24 {
            b.add_decoration(helper, IrOp::ReadNoneDecoration, &[])?;
        }
        if mode != 20 && mode < 24 {
            b.set_insert_location(InsertLocation::AtEnd(helper));
            b.emit_block()?;
            let p = b.emit_param(Some(by_ref))?;
            let value = b.emit_load(p)?;
            b.emit_return_value(Some(value))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
        }
        let global = b.create_global_var(
            i,
            Some(if mode == 10 {
                AddressSpace::ThreadLocal
            } else {
                AddressSpace::Global
            }),
        )?;
        let sig = b.get_func_type(i, &[i, ptr, in_array, in_record], None)?;
        if mode == 23 {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
            let arg = b.emit_param(Some(i))?;
            b.emit_add(i, arg, one)?;
            b.emit_add(i, arg, one)?;
        }
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if mode == 23 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let src = b.emit_param(Some(ptr))?;
        let arr = b.emit_param(Some(in_array))?;
        let obj = b.emit_param(Some(in_record))?;
        let result = match mode {
            0 | 23 => {
                let first = b.emit_add(i, x, one)?;
                let second = b.emit_add(i, x, one)?;
                b.emit_add(i, first, second)?
            }
            1 => {
                b.emit_add(i, x, one)?;
                let test = b.emit_less(x, two)?;
                let a = b.emit_block()?;
                let c = b.emit_block()?;
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(start));
                b.emit_if_else(test, a, c, end)?;
                for block in [a, c] {
                    b.set_insert_location(InsertLocation::AtEnd(block));
                    let prev = b.emit_add(i, x, one)?;
                    let value = b.emit_mul(i, prev, two)?;
                    b.emit_branch(end, &[Some(value)])?;
                }
                b.set_insert_location(InsertLocation::AtEnd(end));
                b.emit_param(Some(i))?
            }
            2 | 3 => {
                let body = b.emit_block()?;
                let latch = b.emit_block()?;
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(start));
                b.emit_loop(body, end, body, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(body));
                let a = b.emit_add(i, x, one)?;
                let c = b.emit_add(i, x, one)?;
                let test = b.emit_less(a, c)?;
                b.emit_if_else(test, latch, end, latch)?;
                b.set_insert_location(InsertLocation::AtEnd(latch));
                b.emit_mul(i, a, two)?;
                b.emit_branch(body, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
                x
            }
            4..=9 => {
                let v = b.emit_var(i, None)?;
                b.emit_store(v, x)?;
                match mode {
                    5 => {
                        b.emit_store(v, one)?;
                    }
                    6 | 8 => {
                        let val = b.emit_load(v)?;
                        b.emit_store(if mode == 6 { v } else { global }, val)?;
                    }
                    7 => {
                        let next = b.emit_block()?;
                        b.set_insert_location(InsertLocation::AtEnd(start));
                        b.emit_branch(next, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(next));
                        b.emit_store(v, two)?;
                    }
                    _ => {}
                }
                if mode == 9 { x } else { b.emit_load(v)? }
            }
            10 | 11 => {
                b.emit_store(global, x)?;
                x
            }
            12 | 13 | 18..=20 => {
                let v = b.emit_var(i, None)?;
                if mode == 13 {
                    b.add_decoration(v, IrOp::DisableCopyEliminationDecoration, &[])?;
                }
                let load = b.emit_load(src)?;
                b.emit_store(v, load)?;
                if mode >= 18 {
                    b.emit_call(Some(i), helper, &[Some(v)])?
                } else {
                    let next = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(start));
                    b.emit_branch(next, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(next));
                    b.emit_load(v)?
                }
            }
            14 | 15 => {
                let addr = b.emit_element_address(arr, one)?;
                let loaded = b.emit_load(addr)?;
                b.emit_element_extract(loaded, zero)?
            }
            16 => {
                let addr = b.emit_field_address(obj, field)?;
                let loaded = b.emit_load(addr)?;
                b.emit_field_extract(loaded, key)?
            }
            17 => {
                let v = b.emit_var(inner, None)?;
                let addr = b.emit_field_address(v, key)?;
                b.emit_store(addr, x)?;
                x
            }
            24 | 25 => {
                b.emit_store(src, x)?;
                b.emit_call(Some(i), helper, &[])?;
                b.emit_load(src)?
            }
            _ => x,
        };
        b.emit_return_value(Some(result))?;
        if matches!(mode, 21 | 22) {
            let dxil = b.get_default_int_value(i64::from(target::DXIL))?;
            b.add_decoration(f, IrOp::AvailableInDownstreamIRDecoration, &[Some(dxil)])?;
        }
        let mut cache = CalleeSideEffectCache::default();
        let changed = match mode {
            21 | 22 => {
                remove_available_in_downstream_module_decorations(
                    &mut m,
                    if mode == 21 {
                        target::HLSL
                    } else {
                        target::SPIRV
                    },
                )?;
                false
            }
            4..=11 | 14..=17 | 24 | 25 => {
                eliminate_redundant_load_store(&mut m, f, Some(&mut cache))?
            }
            1 | 23 => remove_redundancy(&mut m, false, Some(&mut cache))?,
            _ => remove_redundancy_in_func(&mut m, f, mode == 3, Some(&mut cache))?,
        };
        if mode >= 24 {
            assert_eq!(cache.get(&Some(helper)), Some(&(mode == 25)));
        }
        writeln!(output, "{mode} {} {}", u8::from(changed), cache.len()).unwrap();
        show_function(&m, root, &sources, &mut output);
    }

    for s in 0..8 {
        for l in 0..8 {
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let val = b.get_default_int_value(42)?;
            let align = b.get_default_int_value(4)?;
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let var = b.emit_var(i, None)?;
            let store_scope = b.get_default_int_value(s)?;
            b.emit_store_with_memory_scope(var, val, Some(align), Some(store_scope))?;
            let scope = b.get_default_int_value(l)?;
            let attr = b.get_attr(IrOp::MemoryScopeAttr, &[Some(scope)])?;
            let load = b.emit_load_with_attributes(Some(i), var, &[Some(attr)])?;
            let ret = b.emit_return_value(Some(load))?;
            let changed = eliminate_redundant_load_store(&mut m, f, None)?;
            writeln!(
                output,
                "{}{}",
                u8::from(changed),
                u8::from(m.require(ret)?.operand(0) == Some(val))
            )
            .unwrap();
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-redundancy")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn cfg_null_condition_preserves_direct_phi_and_negates_the_null_slot() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_simplify_cfg::simplify_cfg};
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let boolean = b.get_type(IrOp::BoolType, &[])?;
    let yes = b.get_bool_value(true)?;
    let no = b.get_bool_value(false)?;
    let f = b.create_func()?;
    let sig = b.get_func_type(boolean, &[], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let start = b.emit_block()?;
    let left = b.emit_block()?;
    let right = b.emit_block()?;
    let end = b.emit_block()?;
    b.set_insert_location(InsertLocation::AtEnd(start));
    b.emit_if_else(None, left, right, end)?;
    for (block, direct, inverse) in [(left, yes, no), (right, no, yes)] {
        b.set_insert_location(InsertLocation::AtEnd(block));
        b.emit_branch(end, &[Some(direct), Some(inverse)])?;
    }
    b.set_insert_location(InsertLocation::AtEnd(end));
    let direct = b.emit_param(Some(boolean))?;
    let inverse = b.emit_param(Some(boolean))?;
    let ret = b.emit_return_value(Some(inverse))?;
    assert!(simplify_cfg(&mut m, Default::default())?);
    assert!(m.block_params(end)?.eq([direct]));
    assert!(m.inst(inverse).is_none());
    let negated = m.require(m.require(ret)?.required_operand(0)?)?;
    assert_eq!(negated.op(), IrOp::Not);
    assert_eq!(negated.full_type(), Some(boolean));
    assert!(negated.operands().eq([None]));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_deferred_loads() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::IrBuilder,
        ir_defer_buffer_load::{
            defer_buffer_load, is_memory_location_unmodified_between_load_and_user,
            is_type_preferrable_to_defer_load,
        },
        ir_layout::LayoutTarget,
        type_system_shared::AddressSpace,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let target = LayoutTarget::new(compile_target::SPIRV, &CompilerOptionSet::default());
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let mut check = |b: &mut IrBuilder<'_>, ty| -> Result<(), crate::ir::IrError> {
            write!(
                output,
                "{}",
                u8::from(is_type_preferrable_to_defer_load(
                    b.module_mut(),
                    target,
                    ty
                )?)
            )
            .unwrap();
            Ok(())
        };
        check(&mut b, i)?;
        let borrowed = b.get_borrow_in_param_type(i, AddressSpace::Generic, false)?;
        check(&mut b, borrowed)?;
        for n in [4, 5, 32, 33] {
            let count = b.get_default_int_value(n)?;
            let array = b.get_array_type(i, Some(count), None)?;
            check(&mut b, array)?;
            let flat = b.create_struct_type()?;
            for _ in 0..n {
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(flat), key, i)?;
            }
            check(&mut b, flat)?;
            let inner = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(inner), key, array)?;
            let nested = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(nested), key, inner)?;
            check(&mut b, nested)?;
        }
        let opaque = b.get_type(IrOp::DynamicType, &[])?;
        check(&mut b, opaque)?;
        let mixed = b.create_struct_type()?;
        let count = b.get_default_int_value(1)?;
        let small = b.get_array_type(i, Some(count), None)?;
        let inner = b.create_struct_type()?;
        for (parent, ty) in [(inner, small), (mixed, inner), (mixed, opaque)] {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(parent), key, ty)?;
        }
        check(&mut b, mixed)?;
        writeln!(output).unwrap();
    }
    for mode in 0..17 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let four = b.get_default_int_value(4)?;
        let n = b.get_default_int_value(if mode == 11 { 4 } else { 6 })?;
        let array = b.get_array_type(i, Some(n), None)?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, array)?;
        let compound = matches!(mode, 6 | 7 | 14);
        let ty = if compound { record } else { array };
        let kind = if mode == 16 {
            IrOp::HLSLRWStructuredBufferType
        } else {
            IrOp::HLSLStructuredBufferType
        };
        let buffer_ty = b.get_type(kind, &[Some(ty)])?;
        let buffer = b.create_global_param(Some(buffer_ty))?;
        let helper = b.create_func()?;
        let helper_sig = b.get_func_type(i, &[], None)?;
        b.set_full_type(helper, helper_sig)?;
        let sig = b.get_func_type(i, &[ty], None)?;
        if mode == 10 {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if mode == 10 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let value = b.emit_param(Some(ty))?;
        let ptr = b.emit_var(ty, None)?;
        let other = b.emit_var(ty, None)?;
        let load = match mode {
            7 | 14 => b.emit_inst(
                IrOp::StructuredBufferLoad,
                Some(ty),
                &[Some(buffer), Some(one)],
            )?,
            15 | 16 => {
                let uint = b.get_type(IrOp::UIntType, &[])?;
                let status = b.emit_var(uint, None)?;
                let op = if mode == 15 {
                    IrOp::StructuredBufferLoadStatus
                } else {
                    IrOp::RWStructuredBufferLoadStatus
                };
                b.emit_inst(op, Some(ty), &[buffer, one, status].map(Some))?
            }
            3 => b.emit_load_with_alignment(Some(ty), ptr, Some(four))?,
            4 => {
                let scope = b.get_attr(IrOp::MemoryScopeAttr, &[Some(one)])?;
                b.emit_load_with_attributes(Some(ty), ptr, &[Some(scope)])?
            }
            _ => b.emit_load(ptr)?,
        };
        b.add_name_hint_decoration(load, b"source")?;
        if mode == 1 || mode == 2 {
            b.emit_store(if mode == 1 { ptr } else { other }, value)?;
        }
        if mode == 5 {
            b.emit_store(other, load)?;
        }
        if mode == 13 || mode == 14 {
            b.emit_call(Some(i), helper, &[])?;
        }
        let blocks = if mode == 8 || mode == 9 {
            let body = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            if mode == 9 {
                b.emit_loop(body, end, body, &[])?;
            } else {
                b.emit_branch(body, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(body));
            if mode == 8 {
                b.emit_store(ptr, value)?;
            }
            Some((body, end))
        } else {
            None
        };
        let user = if compound {
            b.emit_field_extract(load, key)?
        } else {
            b.emit_element_extract(load, zero)?
        };
        b.add_name_hint_decoration(user, b"selected")?;
        let mut result = if compound {
            b.emit_element_extract(user, zero)?
        } else {
            user
        };
        if mode == 12 {
            let second = b.emit_element_extract(load, one)?;
            result = b.emit_add(i, result, second)?;
        }
        if let Some((body, end)) = blocks {
            if mode == 9 {
                b.emit_store(ptr, value)?;
                let cond = b.emit_less(result, one)?;
                b.emit_if_else(cond, body, end, end)?;
            } else {
                b.emit_branch(end, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
        }
        b.emit_return_value(Some(result))?;
        writeln!(
            output,
            "{mode} {}",
            u8::from(is_memory_location_unmodified_between_load_and_user(
                &mut m,
                Some(target.target),
                load,
                user
            )?)
        )
        .unwrap();
        defer_buffer_load(&mut m, target)?;
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-deferred-loads")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ssa_construction() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_ssa::{construct_ssa, construct_ssa_for_code, construct_ssa_for_inst},
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"ssa.slang".to_vec()), b"var\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..28 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let array = b.get_array_type(i, Some(two), None)?;
        let key = b.create_struct_key()?;
        let record = b.create_struct_type()?;
        b.create_struct_field(Some(record), key, array)?;
        let sig = b.get_func_type(i, &[i], None)?;
        let source = b.emit_debug_source(b"ssa.slang", b"var", false)?;
        let name = b.get_string_value(b"f")?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        if mode == 13 || mode == 14 {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
            if mode == 14 {
                let inner = b.emit_generic()?;
                b.emit_return_value(Some(inner))?;
                b.set_insert_location(InsertLocation::AtEnd(inner));
                b.emit_block()?;
            }
        }
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if mode == 13 || mode == 14 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let cond = b.emit_less(input, two)?;
        let ty = match mode {
            3 | 4 => record,
            21..=23 => array,
            _ => i,
        };
        let v = b.emit_var(ty, None)?;
        b.set_inst_source_loc(v, loc)?;
        b.add_name_hint_decoration(v, b"local")?;
        b.add_decoration(v, IrOp::PreciseDecoration, &[])?;
        let branch = |b: &mut IrBuilder<'_>, end| -> Result<(), IrError> {
            let args = [Some(input)];
            let br = b.emit_branch(end, if mode == 17 { &args } else { &[] })?;
            b.set_inst_source_loc(br, loc)?;
            b.add_name_hint_decoration(br, b"edge")?;
            Ok(())
        };
        if mode == 24 || mode == 25 {
            let mut pointer = b.get_type(IrOp::PtrType, &[(mode == 24).then_some(i)])?;
            if mode == 24 {
                pointer = b.get_attributed_type(pointer, &[])?;
            }
            b.set_full_type(v, pointer)?;
            let load = b.emit_load_as(Some(i), v)?;
            b.emit_return_value(Some(load))?;
        } else if (21..=23).contains(&mode) {
            let mut pointer = b.get_type(IrOp::PtrType, &[(mode != 22).then_some(i)])?;
            if mode == 23 {
                pointer = b.get_attributed_type(pointer, &[])?;
            }
            let addr = b.emit_inst(
                IrOp::GetElementPtr,
                Some(pointer),
                &[Some(v), (mode != 21).then_some(one)],
            )?;
            let load = b.emit_load_as(Some(i), addr)?;
            b.emit_return_value(Some(load))?;
        } else if mode == 3 || mode == 4 {
            let init = b.emit_make_array_from_element(array, input)?;
            let made = b.emit_make_struct(Some(record), &[Some(init)])?;
            b.emit_store(v, made)?;
            let addr = b.emit_field_address(v, key)?;
            b.add_name_hint_decoration(addr, b"field")?;
            let index = b.emit_element_address(addr, one)?;
            if mode == 4 {
                b.emit_store(index, two)?;
            } else {
                let debug = b.emit_debug_var(i, source, one, zero, scope, None)?;
                b.emit_debug_declare(debug, index)?;
            }
            let val = b.emit_load(index)?;
            b.emit_return_value(Some(val))?;
        } else if matches!(mode, 5 | 6 | 7 | 16 | 17 | 20) {
            if mode == 16 {
                b.emit_live_range_start(v)?;
            }
            let w = if mode == 20 {
                Some(b.emit_var(i, None)?)
            } else {
                None
            };
            b.emit_store(v, input)?;
            if let Some(w) = w {
                b.emit_store(w, one)?;
            }
            let yes = b.emit_block()?;
            let no = if mode == 7 || mode == 16 {
                None
            } else {
                Some(b.emit_block()?)
            };
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_if_else(cond, yes, no.unwrap_or(end), end)?;
            b.set_insert_location(InsertLocation::AtEnd(yes));
            if mode != 6 {
                b.emit_store(v, two)?;
            }
            if let Some(w) = w {
                b.emit_store(w, input)?;
            }
            branch(&mut b, end)?;
            if let Some(no) = no {
                b.set_insert_location(InsertLocation::AtEnd(no));
                branch(&mut b, end)?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            let mut extra = if mode == 17 {
                Some(b.emit_param(Some(i))?)
            } else {
                None
            };
            b.emit_debug_line(source, 1, 1, 0, 2)?;
            let mut value = b.emit_load(v)?;
            if let Some(w) = w {
                extra = Some(b.emit_load(w)?);
            }
            if let Some(extra) = extra {
                value = b.emit_add(i, value, extra)?;
            }
            b.emit_return_value(Some(value))?;
        } else if mode == 8 || mode == 9 {
            b.emit_store(v, input)?;
            let header = b.emit_block()?;
            let body = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            let loop_inst = b.emit_loop(header, end, header, &[])?;
            b.set_inst_source_loc(loop_inst, loc)?;
            b.add_decoration(loop_inst, IrOp::LoopMaxItersDecoration, &[Some(two)])?;
            b.set_insert_location(InsertLocation::AtEnd(header));
            let prior = b.emit_load(v)?;
            let test = b.emit_less(prior, two)?;
            b.emit_if_else(test, body, end, body)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            if mode == 8 {
                let next = b.emit_add(i, prior, one)?;
                b.emit_store(v, next)?;
            }
            branch(&mut b, header)?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            let val = b.emit_load(v)?;
            b.emit_return_value(Some(val))?;
        } else if mode == 10 || mode == 11 || mode >= 26 {
            b.emit_store(v, input)?;
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            let cases = [zero, a, one, c, two, c].map(Some);
            let count = if mode >= 26 { 6 } else { 4 };
            b.emit_switch(input, end, end, &cases[..count])?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            b.emit_store(v, two)?;
            branch(&mut b, if mode == 10 || mode == 27 { c } else { end })?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            let val = b.emit_load(v)?;
            b.emit_add(i, val, one)?;
            branch(&mut b, end)?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            let val = b.emit_load(v)?;
            b.emit_return_value(Some(val))?;
        } else {
            if mode == 2 || mode == 12 {
                let debug = b.emit_debug_var(i, source, one, zero, scope, None)?;
                b.emit_debug_declare(debug, v)?;
            }
            if mode != 1 && mode != 12 {
                b.emit_store(v, input)?;
            }
            if mode == 15 {
                b.emit_live_range_start(v)?;
            }
            if mode == 18 {
                let asm = b.emit_spirv_asm(Some(i))?;
                b.set_insert_location(InsertLocation::AtEnd(asm));
                let val = b.emit_load(v)?;
                b.emit_spirv_asm_operand_inst(val)?;
                b.set_insert_location(InsertLocation::AtEnd(start));
            }
            let val = b.emit_load(v)?;
            b.emit_return_value(Some(val))?;
            if mode == 19 {
                b.emit_block()?;
                let val = b.emit_load(v)?;
                b.emit_return_value(Some(val))?;
            }
        }
        let changed = if mode == 13 || mode == 14 {
            construct_ssa(&mut m)?
        } else if mode % 2 != 0 {
            construct_ssa_for_inst(&mut m, f)?
        } else {
            construct_ssa_for_code(&mut m, f)?
        };
        writeln!(output, "{mode} {}", u8::from(changed)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-ssa")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_switch_threading() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_thread_switch_on_constant_phi::thread_switch_on_constant_phi};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..22 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let src = b.emit_debug_source(b"switch.slang", b"if", false)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(boolean, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let start = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let cond = b.emit_less(x, one)?;
        let a = b.emit_block()?;
        let c = b.emit_block()?;
        let depth = match mode {
            16 => 127,
            17 => 128,
            1 | 2 | 8 | 9 => 1,
            _ => 0,
        };
        let mut via = Vec::new();
        for _ in 0..depth {
            via.push(b.emit_block()?);
        }
        let mut dispatch = vec![Some(one), Some(c)];
        let mut additional = Vec::new();
        if mode == 19 || mode == 20 {
            for j in 2..if mode == 19 { 64 } else { 65 } {
                let value = b.get_default_int_value(j)?;
                let arm = b.emit_block()?;
                let body = b.emit_block()?;
                dispatch.extend([Some(value), Some(arm)]);
                additional.push((value, arm, body));
            }
        }
        let header = b.emit_block()?;
        let first = b.emit_block()?;
        let second = b.emit_block()?;
        let other = b.emit_block()?;
        let merge = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(start));
        let join = via.first().copied().unwrap_or(header);
        if mode == 19 || mode == 20 {
            b.emit_switch(x, merge, a, &dispatch)?;
        } else {
            b.emit_if_else(cond, a, c, if mode == 13 { first } else { join })?;
        }
        for &(value, arm, body) in &additional {
            b.set_insert_location(InsertLocation::AtEnd(arm));
            b.emit_branch(join, &[Some(value)])?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let result = b.emit_less(x, value)?;
            b.emit_branch(merge, &[Some(result)])?;
        }
        b.set_insert_location(InsertLocation::AtEnd(a));
        b.emit_branch(join, &[Some(zero)])?;
        b.set_insert_location(InsertLocation::AtEnd(c));
        let tag = match mode {
            3 => zero,
            4 => two,
            5 => x,
            _ => one,
        };
        b.emit_branch(join, &[Some(tag)])?;
        for (j, &block) in via.iter().enumerate() {
            b.set_insert_location(InsertLocation::AtEnd(block));
            let arg = b.emit_param(Some(i))?;
            if mode == 2 {
                b.emit_debug_line(src, 1, 1, 0, 1)?;
            }
            if mode == 8 {
                b.emit_add(i, x, one)?;
            }
            if mode == 9 {
                b.emit_add(i, arg, one)?;
            }
            b.emit_branch(via.get(j + 1).copied().unwrap_or(header), &[Some(arg)])?;
        }
        b.set_insert_location(InsertLocation::AtEnd(header));
        let selector = b.emit_param(Some(i))?;
        if mode == 6 {
            b.emit_add(i, selector, one)?;
        }
        if mode == 7 {
            let var = b.emit_var(i, None)?;
            b.emit_store(var, x)?;
        }
        let extra = b.emit_add(i, x, two)?;
        let mut cases = [
            zero,
            first,
            if mode == 10 { x } else { one },
            if mode == 11 { first } else { second },
        ]
        .map(Some)
        .to_vec();
        for (value, _, body) in additional {
            cases.extend([Some(value), Some(body)]);
        }
        b.emit_switch(
            selector,
            merge,
            if mode == 12 || mode == 21 { merge } else { other },
            if mode == 18 { &[] } else { &cases },
        )?;
        let finish = |b: &mut IrBuilder<'_>, value| {
            let args = [Some(value), Some(x)];
            b.emit_branch(merge, &args[..if mode == 15 { 2 } else { 1 }])
        };
        b.set_insert_location(InsertLocation::AtEnd(first));
        let result = b.emit_less(if mode == 14 { extra } else { x }, two)?;
        finish(&mut b, result)?;
        b.set_insert_location(InsertLocation::AtEnd(second));
        let result = b.emit_less(zero, x)?;
        finish(&mut b, result)?;
        b.set_insert_location(InsertLocation::AtEnd(other));
        if mode == 12 || mode == 21 {
            b.emit_unreachable()?;
        } else {
            let result = b.emit_less(one, extra)?;
            finish(&mut b, result)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(merge));
        let joined = b.emit_param(Some(boolean))?;
        if mode == 15 {
            b.emit_param(Some(i))?;
        }
        let returned = if mode == 21 { b.emit_less(extra, two)? } else { joined };
        b.emit_return_value(Some(returned))?;
        let changed = thread_switch_on_constant_phi(&mut m)?;
        match mode {
            0 | 16 | 19 => assert!(changed, "mode {mode}"),
            17 | 20 | 21 => assert!(!changed, "mode {mode}"),
            _ => {}
        }
        writeln!(output, "{mode} {}", u8::from(changed)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-switch-threading")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_sccp() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{InstPayload, IrBuilder, IrError},
        ir_sccp::*,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"fold.slang".to_vec()),
        b"return x / 0;\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(9).unwrap();
    for n in 0..IrOp::COUNT {
        if is_evaluable_op_code(IrOp::from_raw(n as i32)) {
            write!(output, "{n} ").unwrap();
        }
    }
    writeln!(output).unwrap();
    {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let f = b.get_type(IrOp::FloatType, &[])?;
        let yes = b.get_bool_value(true)?;
        let no = b.get_bool_value(false)?;
        let func = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        b.emit_block()?;
        let mut fold =
            |b: &mut IrBuilder<'_>, op: IrOp, ty, operands: &[InstId]| -> Result<(), IrError> {
                let args = operands.iter().copied().map(Some).collect::<Vec<_>>();
                let expr = b.emit_inst(op, Some(ty), &args)?;
                let folded = fold_in_builder(b, None, expr)?;
                let m = b.module();
                let inst = m.require(folded)?;
                write!(
                    output,
                    "{} {} {}",
                    op.raw(),
                    inst.op().raw(),
                    m.require(m.data_type(folded)?.unwrap())?.op().raw()
                )
                .unwrap();
                if let InstPayload::Integer(bits) | InstPayload::Float(bits) = inst.payload() {
                    write!(output, " {bits}").unwrap();
                }
                writeln!(output).unwrap();
                Ok(())
            };
        for kind in [
            IrOp::Int8Type,
            IrOp::UInt8Type,
            IrOp::Int16Type,
            IrOp::UInt16Type,
            IrOp::IntType,
            IrOp::UIntType,
            IrOp::Int64Type,
            IrOp::UInt64Type,
            IrOp::IntPtrType,
            IrOp::UIntPtrType,
        ] {
            let ty = b.get_type(kind, &[])?;
            let x = b.get_int_value(ty, -85)?;
            let y = b.get_int_value(ty, 3)?;
            let neg = b.get_int_value(ty, -1)?;
            let wide = b.get_int_value(ty, 32)?;
            for op in [
                IrOp::Add,
                IrOp::Sub,
                IrOp::Mul,
                IrOp::Div,
                IrOp::IRem,
                IrOp::BitAnd,
                IrOp::BitOr,
                IrOp::BitXor,
                IrOp::Lsh,
                IrOp::Rsh,
            ] {
                fold(&mut b, op, ty, &[x, y])?;
            }
            for op in [IrOp::Lsh, IrOp::Rsh] {
                fold(&mut b, op, ty, &[x, neg])?;
                fold(&mut b, op, ty, &[x, wide])?;
            }
            for op in [
                IrOp::Eql,
                IrOp::Neq,
                IrOp::Geq,
                IrOp::Leq,
                IrOp::Less,
                IrOp::Greater,
            ] {
                fold(&mut b, op, boolean, &[x, y])?;
            }
            fold(&mut b, IrOp::Neg, ty, &[x])?;
            fold(&mut b, IrOp::BitNot, ty, &[x])?;
            fold(&mut b, IrOp::IntCast, i, &[x])?;
            fold(&mut b, IrOp::CastIntToFloat, f, &[x])?;
            for value in [42.75, 1.0e30] {
                let float = b.get_float_value(f, value)?;
                fold(&mut b, IrOp::CastFloatToInt, ty, &[float])?;
            }
            fold(&mut b, IrOp::Select, ty, &[yes, x, y])?;
            fold(&mut b, IrOp::DefaultConstruct, ty, &[])?;
            let sign = b.get_float_value(f, -0.0)?;
            fold(&mut b, IrOp::BitCast, ty, &[sign])?;
            let zero = b.get_int_value(ty, 0)?;
            fold(&mut b, IrOp::Div, ty, &[x, zero])?;
        }
        for kind in [
            IrOp::FloatType,
            IrOp::DoubleType,
            IrOp::HalfType,
            IrOp::BFloat16Type,
            IrOp::FloatE4M3Type,
            IrOp::FloatE5M2Type,
        ] {
            let ty = b.get_type(kind, &[])?;
            let x = b.get_float_value(ty, -5.5)?;
            let y = b.get_float_value(ty, 2.0)?;
            for op in [IrOp::Add, IrOp::Sub, IrOp::Mul, IrOp::Div, IrOp::FRem] {
                fold(&mut b, op, ty, &[x, y])?;
            }
            if matches!(kind, IrOp::FloatType | IrOp::DoubleType | IrOp::HalfType) {
                for op in [
                    IrOp::Eql,
                    IrOp::Neq,
                    IrOp::Geq,
                    IrOp::Leq,
                    IrOp::Less,
                    IrOp::Greater,
                ] {
                    fold(&mut b, op, boolean, &[x, y])?;
                }
            }
            fold(&mut b, IrOp::Neg, ty, &[x])?;
            fold(&mut b, IrOp::DefaultConstruct, ty, &[])?;
            fold(&mut b, IrOp::BitCast, i, &[x])?;
            fold(&mut b, IrOp::FloatCast, f, &[x])?;
            let other = b.get_float_value(f, 3.75)?;
            fold(&mut b, IrOp::FloatCast, ty, &[other])?;
            fold(&mut b, IrOp::CastFloatToInt, boolean, &[x])?;
        }
        fold(&mut b, IrOp::Not, boolean, &[no])?;
        fold(&mut b, IrOp::And, boolean, &[no, yes])?;
        fold(&mut b, IrOp::Or, boolean, &[no, yes])?;
        let nan = b.get_int_value(i, 0x7fa12345)?;
        fold(&mut b, IrOp::BitCast, f, &[nan])?;
        let big = b.get_type(IrOp::Int64Type, &[])?;
        let uint = b.get_type(IrOp::UInt64Type, &[])?;
        let high = b.get_int_value(uint, -1)?;
        let low = b.get_int_value(i, -1)?;
        fold(&mut b, IrOp::Less, boolean, &[low, high])?;
        fold(&mut b, IrOp::Eql, boolean, &[high, low])?;
        let min = b.get_int_value(big, i64::MIN)?;
        let neg = b.get_int_value(big, -1)?;
        fold(&mut b, IrOp::Div, big, &[min, neg])?;
        fold(&mut b, IrOp::IRem, big, &[min, neg])?;
        let double = b.get_type(IrOp::DoubleType, &[])?;
        fold(&mut b, IrOp::BitCast, double, &[min])?;
    }

    for mode in 0..22 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let computed = if mode == 10 || mode == 11 {
            b.emit_constexpr_shl(i, two, one)?
        } else {
            two
        };
        if mode == 12 {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        if mode == 12 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let mut observer = None;
        if mode >= 20 {
            let boolean = b.get_type(IrOp::BoolType, &[])?;
            let flag = b.emit_var(boolean, None)?;
            let cond = b.emit_less(if mode == 20 { zero } else { two }, one)?;
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_if_else(cond, a, c, join)?;
            for (block, value) in [(a, false), (c, true)] {
                b.set_insert_location(InsertLocation::AtEnd(block));
                let lit = b.get_bool_value(value)?;
                b.emit_store(flag, lit)?;
                b.emit_branch(join, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(join));
            let value = b.emit_load(flag)?;
            let cast = b.emit_inst(IrOp::IntCast, Some(i), &[Some(value)])?;
            let div = b.emit_inst(IrOp::Div, Some(i), &[Some(one), Some(cast)])?;
            b.set_inst_source_loc(div, loc)?;
            b.emit_return_value(Some(div))?;
            assert!(crate::ir_ssa::construct_ssa_for_code(&mut m, f)?);
        } else if mode == 19 {
            b.emit_block()?;
            let address = b.emit_var(i, None)?;
            b.emit_return_value(Some(two))?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let checkpoint = b.emit_report_checkpoint_store(i, f, address)?;
            b.emit_return_value(Some(input))?;
            observer = Some((checkpoint, address));
        } else if (6..=8).contains(&mode) {
            let bad = b.emit_inst(
                if mode == 7 { IrOp::IRem } else { IrOp::Div },
                Some(i),
                &[Some(input), Some(zero)],
            )?;
            b.set_inst_source_loc(bad, loc)?;
            b.emit_return_value(Some(bad))?;
        } else if (9..=13).contains(&mode) {
            let sum = b.emit_add(i, computed, one)?;
            let value = b.emit_add(i, sum, one)?;
            b.emit_return_value(Some(value))?;
            if mode == 13 {
                b.emit_block()?;
                b.emit_return_value(Some(two))?;
            }
        } else if mode == 14 || mode == 15 {
            let header = b.emit_block()?;
            let body = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_loop(header, end, header, &[Some(one)])?;
            b.set_insert_location(InsertLocation::AtEnd(header));
            let p = b.emit_param(Some(i))?;
            let cond = b.emit_less(p, two)?;
            b.emit_if_else(cond, body, end, body)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let next = if mode == 14 {
                one
            } else {
                b.emit_add(i, p, one)?
            };
            b.emit_branch(header, &[Some(next)])?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            b.emit_return_value(Some(p))?;
        } else {
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            if (3..=5).contains(&mode) {
                b.emit_switch(
                    match mode {
                        3 => one,
                        4 => zero,
                        _ => input,
                    },
                    join,
                    c,
                    &[one, a, two, c].map(Some),
                )?;
            } else {
                let cond = b.emit_less(
                    match mode {
                        0 | 16 => zero,
                        1 => two,
                        _ => input,
                    },
                    one,
                )?;
                b.emit_if_else(cond, a, c, join)?;
            }
            b.set_insert_location(InsertLocation::AtEnd(a));
            let left = if mode == 17 {
                one
            } else {
                b.emit_add(i, one, two)?
            };
            if mode == 16 {
                b.emit_return_value(Some(left))?;
            } else {
                b.emit_branch(join, &[Some(left)])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(c));
            let right = match mode {
                17 => one,
                18 => b.emit_add(i, two, one)?,
                _ => two,
            };
            if mode == 16 {
                b.emit_return_value(Some(right))?;
            } else {
                b.emit_branch(join, &[Some(right)])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(join));
            if mode == 16 {
                b.emit_unreachable()?;
            } else {
                let phi = b.emit_param(Some(i))?;
                let result = b.emit_add(i, phi, one)?;
                b.emit_return_value(Some(result))?;
            }
        }
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let changed = match mode {
            10 => apply_sparse_conditional_constant_propagation_for_global_scope(
                &mut m,
                None,
                Some(&mut sink),
            )?,
            9 => {
                let inst = m.first_ordinary_inst(entry)?.unwrap();
                try_constant_fold_inst(&mut m, None, inst)? != inst
            }
            12 | 11 | 0 | 8 => apply_sparse_conditional_constant_propagation(
                &mut m,
                None,
                (mode != 8).then_some(&mut sink),
            )?,
            _ => apply_sparse_conditional_constant_propagation_for_inst(
                &mut m,
                f,
                None,
                Some(&mut sink),
                None,
            )?,
        };
        let again = apply_sparse_conditional_constant_propagation_for_inst(
            &mut m,
            f,
            None,
            (mode != 8).then_some(&mut sink),
            None,
        )?;
        writeln!(
            output,
            "{mode} {} {} {}",
            u8::from(changed),
            u8::from(again),
            sink.error_count()
        )
        .unwrap();
        output.extend_from_slice(sink.output());
        if mode >= 20 {
            assert_eq!(sink.error_count(), i32::from(mode == 20));
        }
        if let Some((checkpoint, address)) = observer {
            assert!(!changed && !again);
            writeln!(
                output, "{}{}{}",
                u8::from(m.require(checkpoint)?.required_operand(2)? == address),
                u8::from(m.require(address)?.parent().is_none()),
                u8::from(m.require(address)?.full_type().is_none()),
            ).unwrap();
        } else {
            show_function(&m, f, &sources, &mut output);
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-sccp")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let actual = String::from_utf8(output).unwrap();
    let expected = String::from_utf8(native.stdout).unwrap();
    if actual != expected {
        for (n, (rust, cpp)) in actual.lines().zip(expected.lines()).enumerate() {
            assert_eq!(rust, cpp, "output line {}", n + 1);
        }
        assert_eq!(actual, expected);
    }
    Ok(())
}
#[test]
fn sccp_external_resolution_and_pointer_size() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_layout::LayoutTarget,
        ir_sccp::*,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let global = b.create_global_param(Some(i))?;
    let other = b.create_global_param(Some(i))?;
    let one = b.get_default_int_value(1)?;
    let two = b.get_default_int_value(2)?;
    let f = b.create_func()?;
    let sig = b.get_func_type(i, &[], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    let first = b.emit_add(i, one, one)?;
    let sum = b.emit_add(i, global, first)?;
    let ret = b.emit_return_value(Some(sum))?;
    let mut cyclic = |_: &mut IrBuilder<'_>, id| Ok(if id == global { other } else { global });
    assert!(matches!(
        apply_sparse_conditional_constant_propagation_for_inst(
            &mut m,
            f,
            None,
            None,
            Some(&mut cyclic)
        ),
        Err(crate::ir::IrDiagnosticError::Ir(IrError::CyclicDependency))
    ));
    assert_eq!(m.require(ret)?.required_operand(0)?, sum);
    let mut resolve = |_: &mut IrBuilder<'_>, id| {
        assert_eq!(id, global);
        Ok(two)
    };
    assert!(apply_sparse_conditional_constant_propagation_for_inst(
        &mut m,
        f,
        None,
        None,
        Some(&mut resolve)
    )?);
    assert_eq!(m.int_value(m.require(ret)?.required_operand(0)?)?, 4);

    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::Before(ret));
    let ptr = b.get_type(IrOp::UIntPtrType, &[])?;
    let wide = b.get_type(IrOp::UInt64Type, &[])?;
    let x = b.get_int_value(wide, 0x1_ffff_ffff)?;
    let cast = b.emit_inst(IrOp::BitCast, Some(ptr), &[Some(x)])?;
    assert_eq!(try_constant_fold_inst(&mut m, None, cast)?, cast);
    for (pointer_size, expected) in [(4, 0xffff_ffff_i64), (8, 0x1_ffff_ffff_i64)] {
        let target = LayoutTarget {
            target: crate::type_text_util::compile_target::CPP_SOURCE,
            pointer_size,
            string_layout: None,
            bindless_texture_nv: false,
        };
        let folded = try_constant_fold_inst(&mut m, Some(target), cast)?;
        assert_eq!(m.int_value(folded)?, expected);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_peephole() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::{IrBuilder, IrError},
        ir_layout::LayoutTarget,
        ir_peephole::*,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"simplify.slang".to_vec()),
        b"return x;\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let target = PeepholeTarget {
        layout: LayoutTarget::new(compile_target::HLSL, &CompilerOptionSet::default()),
        emit_spirv_directly: false,
        minimum_optimizations: false,
    };
    for mode in 0..97 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let fp = b.get_type(IrOp::FloatType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let yes = b.get_bool_value(true)?;
        let no = b.get_bool_value(false)?;
        let fzero = b.get_float_value(fp, 0.0)?;
        let layout = b.get_type(IrOp::Std140BufferLayoutType, &[])?;
        let arr = b.get_type(IrOp::ArrayType, &[i, two].map(Some))?;
        let vec = b.get_type(IrOp::VectorType, &[i, two].map(Some))?;
        let bigvec = b.get_type(IrOp::VectorType, &[i, three].map(Some))?;
        let fvec = b.get_type(IrOp::VectorType, &[fp, two].map(Some))?;
        let tuplety = b.get_type(IrOp::TupleType, &[i, i].map(Some))?;
        let packty = b.get_type(IrOp::TypePack, &[i, i].map(Some))?;
        let single = b.get_type(IrOp::TypePack, &[i].map(Some))?;
        let result = b.get_type(IrOp::ResultType, &[i, i].map(Some))?;
        let opt = b.get_type(IrOp::OptionalType, &[i].map(Some))?;
        let optopt = b.get_type(IrOp::OptionalType, &[opt].map(Some))?;
        let ptr = b.get_type(IrOp::PtrType, &[i].map(Some))?;
        let mat = b.get_type(IrOp::MatrixType, &[i, two, two, one].map(Some))?;
        let bigger = b.get_type(IrOp::MatrixType, &[i, three, three, one].map(Some))?;
        let floatmat = b.get_type(IrOp::MatrixType, &[fp, two, two, one].map(Some))?;
        let coop = b.get_type(IrOp::CoopVectorType, &[i, two].map(Some))?;
        let record = b.create_struct_type()?;
        let key0 = b.create_struct_key()?;
        let key1 = b.create_struct_key()?;
        b.create_struct_field(Some(record), key0, if mode >= 94 { arr } else { i })?;
        b.create_struct_field(Some(record), key1, i)?;
        let poisonptr = b.get_poison(ptr)?;
        let f = b.create_func()?;
        if mode == 7 {
            b.add_floating_mode_override_decoration(f, 1)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let fx = b.emit_param(Some(fp))?;
        let source = b.emit_param(Some(arr))?;
        let recordparam = b.emit_param(Some(record))?;
        let address = b.emit_var(i, None)?;
        let mut emit = |op, ty, values: &[InstId]| -> Result<InstId, IrError> {
            let args = values.iter().copied().map(Some).collect::<Vec<_>>();
            b.emit_inst(op, Some(ty), &args)
        };
        let pack = emit(IrOp::MakeValuePack, packty, &[one, two])?;
        let order = emit(IrOp::MakeValuePack, packty, &[one, zero])?;
        let duplicate = emit(IrOp::MakeValuePack, packty, &[zero, zero])?;
        let witness = emit(IrOp::NonEmptyPackWitness, i, &[pack])?;
        let cond = emit(IrOp::Less, boolean, &[x, one])?;
        let vecval = emit(IrOp::MakeVector, vec, &[x, one])?;
        let constvec = emit(IrOp::MakeVector, vec, &[one, two])?;
        let nestedvec = emit(IrOp::MakeVector, bigvec, &[one, vecval])?;
        let success = emit(IrOp::MakeResultValue, result, &[x])?;
        let failure = emit(IrOp::MakeResultError, result, &[one])?;
        let tuple = emit(IrOp::MakeTuple, tuplety, &[x, one])?;
        let array = emit(IrOp::MakeArray, arr, &[x, two])?;
        let splat = emit(IrOp::MakeArrayFromElement, arr, &[one])?;
        let recordval = emit(IrOp::MakeStruct, record, &[if mode >= 94 { array } else { one }, two])?;
        let updated = emit(IrOp::UpdateElement, arr, &[source, one, zero])?;
        let changedrec = emit(IrOp::UpdateElement, record, &[recordparam, if mode >= 94 { source } else { two }, key0])?;
        let present = emit(IrOp::MakeOptionalValue, opt, &[x])?;
        let absent = emit(IrOp::MakeOptionalNone, opt, &[])?;
        let doublepresent = emit(IrOp::MakeOptionalValue, optopt, &[present])?;
        let matrixval = emit(IrOp::MakeMatrix, mat, &[one, zero, zero, one])?;
        let candidate = match mode {
            0 => emit(IrOp::Add, i, &[x, zero])?,
            1 => emit(IrOp::Sub, i, &[x, x])?,
            2 => emit(IrOp::Mul, i, &[zero, x])?,
            3 => emit(IrOp::Div, i, &[x, one])?,
            4 => emit(IrOp::And, boolean, &[yes, cond])?,
            5 => emit(IrOp::Or, boolean, &[cond, no])?,
            6 => emit(IrOp::Mul, fp, &[fx, fzero])?,
            7 => emit(IrOp::Mul, fp, &[fx, fzero])?,
            8 => emit(IrOp::Add, vec, &[vecval, zero])?,
            9 => emit(IrOp::Mul, vec, &[vecval, one])?,
            10 => emit(IrOp::GetResultValue, i, &[success])?,
            11 => emit(IrOp::GetResultError, i, &[failure])?,
            12 => emit(IrOp::IsResultError, boolean, &[success])?,
            13 => emit(IrOp::IsResultError, boolean, &[failure])?,
            14 => emit(IrOp::GetTupleElement, i, &[tuple, one])?,
            15 => emit(IrOp::GetTupleElement, i, &[tuple, two])?,
            16 => emit(IrOp::GetTupleElement, i, &[pack, zero])?,
            17 => emit(IrOp::ExtractFirstFromPack, i, &[pack, witness])?,
            18 => emit(IrOp::ExtractLastFromPack, i, &[pack, witness])?,
            19 => emit(IrOp::TrimFirstOfPack, single, &[pack, witness])?,
            20 => emit(IrOp::TrimLastOfPack, single, &[pack, witness])?,
            21 => emit(IrOp::ShapeConcat, packty, &[pack, pack, one])?,
            22 => emit(IrOp::ShapeConcat, packty, &[pack, order, one])?,
            23 => emit(IrOp::ShapePermute, packty, &[pack, order])?,
            24 => emit(IrOp::ShapePermute, packty, &[pack, duplicate])?,
            25 => emit(IrOp::ShapeSwap, packty, &[pack, one, zero])?,
            26 => emit(IrOp::ShapeSwap, packty, &[pack, two, two])?,
            27 => emit(IrOp::ShapeReduce, packty, &[pack, one])?,
            28 => emit(IrOp::MakeTuple, tuplety, &[pack, one])?,
            29 => emit(IrOp::GetArrayLength, i, &[array])?,
            30 => emit(IrOp::GetElement, i, &[array, zero])?,
            31 => emit(IrOp::GetElement, i, &[array, x])?,
            32 => emit(IrOp::GetElement, i, &[splat, x])?,
            33 => emit(IrOp::GetElement, i, &[vecval, one])?,
            34 => emit(IrOp::GetElement, i, &[nestedvec, two])?,
            35 => emit(IrOp::FieldExtract, i, &[recordval, key1])?,
            36 => emit(IrOp::UpdateElement, arr, &[array, x, zero])?,
            37 => emit(IrOp::UpdateElement, arr, &[splat, x, one])?,
            38 => emit(IrOp::UpdateElement, record, &[recordval, x, key1])?,
            39 => emit(IrOp::GetElement, i, &[updated, zero])?,
            40 => emit(IrOp::GetElement, i, &[updated, one])?,
            41 => emit(IrOp::GetElement, i, &[updated, x])?,
            42 => emit(IrOp::UpdateElement, arr, &[updated, x, one])?,
            43 => emit(IrOp::UpdateElement, arr, &[updated, x, zero])?,
            44 => emit(IrOp::UpdateElement, record, &[changedrec, x, key1])?,
            45 => emit(IrOp::FieldExtract, i, &[changedrec, key0])?,
            46 => emit(IrOp::FieldExtract, i, &[changedrec, key1])?,
            47 => emit(IrOp::IntCast, i, &[x])?,
            48 => emit(IrOp::CastIntToFloat, fvec, &[vecval])?,
            49 => emit(IrOp::CastIntToFloat, fvec, &[constvec])?,
            50 => emit(IrOp::BitCast, i, &[x])?,
            51 => emit(IrOp::GetOptionalValue, i, &[present])?,
            52 => emit(IrOp::OptionalHasValue, boolean, &[present])?,
            53 => emit(IrOp::OptionalHasValue, boolean, &[absent])?,
            54 => emit(IrOp::OptionalHasValue, boolean, &[doublepresent])?,
            55 => emit(IrOp::GetConditionalValue, i, &[x])?,
            56 => emit(IrOp::GetConditionalValue, fp, &[x])?,
            57 => emit(IrOp::DefaultConstruct, vec, &[])?,
            58 => emit(IrOp::BuiltinCast, arr, &[vecval])?,
            59 => emit(IrOp::BuiltinCast, vec, &[array])?,
            60 => emit(IrOp::VectorReshape, i, &[vecval])?,
            61 => emit(IrOp::VectorReshape, bigvec, &[vecval])?,
            62 => emit(IrOp::Swizzle, i, &[x, zero])?,
            63 => emit(IrOp::Swizzle, vec, &[x, zero, zero])?,
            64 => emit(IrOp::Swizzle, vec, &[vecval, one, zero])?,
            65 => emit(IrOp::Swizzle, i, &[vecval, one])?,
            66 => emit(IrOp::TypeEquals, boolean, &[i, fp])?,
            67 => emit(IrOp::TypeEquals, boolean, &[x, i])?,
            68 => emit(IrOp::IsInt, boolean, &[vecval])?,
            69 => emit(IrOp::IsFloat, boolean, &[fx])?,
            70 => emit(IrOp::IsHalf, boolean, &[fx])?,
            71 => emit(IrOp::IsUnsignedInt, boolean, &[x])?,
            72 => emit(IrOp::IsSignedInt, boolean, &[x])?,
            73 => emit(IrOp::IsBool, boolean, &[cond])?,
            74 => emit(IrOp::IsVector, boolean, &[vecval])?,
            75 => emit(IrOp::IsCoopFloat, boolean, &[fx])?,
            76 => emit(IrOp::IsBindlessTextureNVEncodable, boolean, &[x])?,
            77 => emit(IrOp::GetNaturalStride, i, &[vecval])?,
            78 => emit(IrOp::GetNaturalAlignment, i, &[vecval])?,
            79 => emit(IrOp::SizeOf, i, &[vec, layout])?,
            80 => emit(IrOp::AlignOf, i, &[arr, layout])?,
            81 => emit(IrOp::SizeOf, i, &[vec, layout])?,
            82 => emit(IrOp::Load, i, &[poisonptr])?,
            83 => emit(IrOp::CastPtrToBool, boolean, &[address])?,
            84 => emit(IrOp::GetElement, i, &[updated, one])?,
            85 => emit(IrOp::Add, i, &[one, two])?,
            86 => emit(IrOp::Add, i, &[x, zero])?,
            87 => emit(IrOp::ShapeReduce, packty, &[pack, zero])?,
            88 => emit(IrOp::Add, i, &[x, zero])?,
            89 => emit(IrOp::GetOptionalValue, i, &[present])?,
            90 => emit(IrOp::MatrixReshape, bigger, &[matrixval])?,
            91 => emit(IrOp::CastIntToFloat, floatmat, &[matrixval])?,
            92 => emit(IrOp::MakeCoopVectorFromValuePack, coop, &[pack])?,
            93 => emit(IrOp::MakeCoopVectorFromValuePack, coop, &[pack])?,
            94 | 95 => {
                let field = emit(IrOp::FieldExtract, arr, &[changedrec, key0])?;
                emit(IrOp::GetElement, i, &[field, if mode == 94 { one } else { x }])?
            }
            96 => {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let global = b.emit_add(i, zero, one)?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                global
            }
            _ => unreachable!(),
        };
        b.set_inst_source_loc(candidate, loc)?;
        let ret = b.emit_return_value(Some(candidate))?;
        let ty = b.module().data_type(candidate)?.unwrap();
        let sig = b.get_func_type(ty, &[i, fp, arr, record], None)?;
        b.set_full_type(f, sig)?;
        let t = (mode != 81).then_some(target);
        let changed = match mode {
            7 | 6 | 88 => peephole_optimize_for_func(&mut m, t, f)?,
            84..=86 | 93 => try_replace_inst_uses_with_simplified_value(&mut m, t, candidate)?,
            87 | 96 => peephole_optimize_global_scope(&mut m, t)?,
            89 => peephole_optimize(&mut m, t, Default::default())?,
            _ => peephole_optimize_inst(&mut m, t, candidate)?,
        };
        let parent = m.inst(candidate).and_then(|v| v.parent());
        let value = m.require(ret)?.required_operand(0)?;
        writeln!(
            output,
            "case {mode} {} {} {}",
            u8::from(changed),
            u8::from(parent.is_some()),
            m.require(value)?.op().raw()
        )
        .unwrap();
        if mode == 96 {
            assert!(changed);
            assert_eq!(value, one);
        }
        show_function(&m, f, &sources, &mut output);
    }

    for mode in 0..11 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let iface = b.create_interface_type(&[])?;
        let table = b.create_witness_table(iface, Some(i))?;
        let key = b.create_struct_key()?;
        let other = b.create_struct_key()?;
        let missing = b.create_struct_key()?;
        b.create_witness_table_entry(Some(table), other, Some(two))?;
        b.create_witness_table_entry(Some(table), key, Some(one))?;
        if mode == 1 || mode == 2 {
            b.add_decoration(table, IrOp::UserExternDecoration, &[])?;
        }
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        if mode < 4 {
            let args = [table, if mode == 3 { missing } else { key }].map(Some);
            let lookup = b.emit_inst(IrOp::LookupWitnessMethod, Some(i), &args)?;
            b.emit_return_value(Some(lookup))?;
        } else if mode < 7 {
            let v = b.emit_var(i, None)?;
            let value = if mode == 4 {
                b.get_poison(i)?
            } else {
                b.emit_load_from_uninitialized_memory(i)?
            };
            if mode == 6 {
                b.emit_debug_value(v, value)?;
            } else {
                b.emit_store(v, value)?;
            }
            b.emit_return_value(Some(x))?;
        } else {
            let sum = b.emit_add(i, x, one)?;
            let cond = b.emit_less(x, two)?;
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_if_else(cond, a, c, join)?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let value = if mode == 7 { one } else { sum };
            b.emit_branch(join, &[Some(value)])?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            let value = if mode == 10 { b.get_poison(i)? } else { value };
            b.emit_branch(join, &[Some(value)])?;
            b.set_insert_location(InsertLocation::AtEnd(join));
            let param = b.emit_param(Some(i))?;
            b.emit_return_value(Some(param))?;
        }
        let opts = if mode == 1 {
            PeepholeOptimizationOptions::prelinking()
        } else {
            Default::default()
        };
        let changed = peephole_optimize(&mut m, (mode != 8).then_some(target), opts)?;
        writeln!(output, "special {mode} {}", u8::from(changed)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }

    for mode in 0..7 {
        let spv = PeepholeTarget {
            layout: LayoutTarget::new(compile_target::SPIRV, &CompilerOptionSet::default()),
            emit_spirv_directly: mode != 1,
            minimum_optimizations: false,
        };
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let flag = b.get_int_value(uint, 1)?;
        let mut args = [i, shape, zero, zero, zero, one, zero, flag, zero].map(Some);
        let combined = b.get_type(IrOp::TextureType, &args)?;
        args[7] = Some(b.get_int_value(uint, 0)?);
        let plain = b.get_type(IrOp::TextureType, &args)?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let f = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let value = if mode <= 2 {
            b.emit_load_from_uninitialized_memory(combined)?
        } else {
            let pair = if mode == 3 {
                b.get_poison(combined)?
            } else {
                let texture = b.emit_load_from_uninitialized_memory(if mode == 6 {
                    combined
                } else {
                    plain
                })?;
                let state = b.emit_load_from_uninitialized_memory(sampler)?;
                b.emit_make_combined_texture_sampler(combined, texture, state)?
            };
            let (op, ty) = if mode == 5 {
                (IrOp::CombinedTextureSamplerGetSampler, sampler)
            } else {
                (IrOp::CombinedTextureSamplerGetTexture, plain)
            };
            b.emit_inst(op, Some(ty), &[Some(pair)])?
        };
        let returned = if mode == 2 {
            b.get_poison(combined)?
        } else {
            value
        };
        let result = b.module().data_type(returned)?.unwrap();
        let sig = b.get_func_type(result, &[], None)?;
        b.set_full_type(f, sig)?;
        b.emit_return_value(Some(returned))?;
        let changed = peephole_optimize_inst(&mut m, Some(spv), value)?;
        writeln!(output, "texture {mode} {}", u8::from(changed)).unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-peephole")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let actual = String::from_utf8(output).unwrap();
    let expected = String::from_utf8(native.stdout).unwrap();
    let mut context = "";
    for (n, (rust, cpp)) in actual.lines().zip(expected.lines()).enumerate() {
        if cpp.starts_with("case ") || cpp.starts_with("special ") || cpp.starts_with("texture ") {
            context = cpp;
        }
        assert_eq!(rust, cpp, "{context}, line {}", n + 1);
    }
    assert_eq!(actual, expected);
    Ok(())
}

#[cfg(target_os = "linux")]
fn profile_calls(name: &std::ffi::CStr) -> u32 {
    let snapshot = crate::performance_profiler::PerformanceProfiler::get_profiler().snapshot();
    (0..snapshot.entry_count() as u32)
        .filter(|&i| snapshot.entry_name(i) == Some(name))
        .map(|i| snapshot.entry_invocation_times(i))
        .sum()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ssa_simplification() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::{CompilerOptionName, CompilerOptionSet},
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_sccp::apply_sparse_conditional_constant_propagation_for_inst,
        ir_ssa_simplification::*,
        ir_util::CalleeSideEffectCache,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"pipeline.slang".to_vec()),
        b"x / 0\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for driver in 0..3 {
        for mode in 0..14 {
            let minimal = mode == 3 || mode == 4;
            let mut options = CompilerOptionSet::default();
            options.set(CompilerOptionName::MinimumSlangOptimization, minimal);
            options.set(CompilerOptionName::PreserveParameters, mode == 4);
            let opts = (mode != 0).then_some(&options);
            let t = opts.map(|opts| PeepholeTarget {
                layout: LayoutTarget::new(compile_target::HLSL, opts),
                emit_spirv_directly: false,
                minimum_optimizations: minimal,
            });
            let mut cache = CalleeSideEffectCache::new();
            let mut opt = if mode == 2 || mode == 4 || mode >= 12 {
                IrSimplificationOptions::fast(opts)
            } else {
                IrSimplificationOptions::for_target(opts)
            };
            opt.remove_redundancy = mode == 1 || mode == 5 || mode >= 12;
            opt.hoist_loop_invariant_insts = mode == 5 || mode == 13;
            opt.peephole_options.is_prelinking = mode == 11;
            writeln!(
                output,
                "{driver} {mode} {}{}{}{}{}",
                u8::from(opt.cfg_options.remove_trivial_single_iteration_loops),
                u8::from(opt.cfg_options.remove_side_effect_free_loops),
                u8::from(opt.minimal_optimization),
                u8::from(opt.dead_code_elim_options.keep_global_params_alive),
                u8::from(opt.dead_code_elim_options.use_fast_analysis)
            )
            .unwrap();
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let two = b.get_default_int_value(2)?;
            let unused = b.create_global_param(Some(i))?;
            let lookup = if mode == 10 || mode == 11 {
                let iface = b.create_interface_type(&[])?;
                let table = b.create_witness_table(iface, Some(i))?;
                let key = b.create_struct_key()?;
                b.create_witness_table_entry(Some(table), key, Some(two))?;
                b.add_decoration(table, IrOp::UserExternDecoration, &[])?;
                Some([Some(table), Some(key)])
            } else {
                None
            };
            let sig = b.get_func_type(i, &[i], None)?;
            let helper = b.create_func()?;
            b.set_full_type(helper, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(helper));
            b.emit_block()?;
            let p = b.emit_param(Some(i))?;
            let result = b.emit_add(i, p, zero)?;
            b.emit_return_value(Some(result))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            let f = b.create_func()?;
            b.add_decoration(f, IrOp::KeepAliveDecoration, &[])?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            let start = b.emit_block()?;
            let x = b.emit_param(Some(i))?;
            b.emit_call(Some(i), helper, &[Some(x)])?;
            let v = b.emit_var(i, None)?;
            let cond = b.emit_less(if mode <= 1 { zero } else { x }, one)?;
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(start));
            b.emit_if_else(cond, a, c, join)?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let sum = b.emit_add(i, one, one)?;
            b.emit_store(v, sum)?;
            b.emit_branch(join, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            b.emit_store(v, if mode == 5 { two } else { x })?;
            b.emit_branch(join, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(join));
            let y = b.emit_load(v)?;
            let mut z = b.emit_add(i, y, zero)?;
            if mode == 6 || mode == 7 {
                z = b.emit_inst(IrOp::Div, Some(i), &[Some(z), Some(zero)])?;
                b.set_inst_source_loc(z, loc)?;
            }
            if let Some(args) = lookup {
                let value = b.emit_inst(IrOp::LookupWitnessMethod, Some(i), &args)?;
                z = b.emit_add(i, z, value)?;
            }
            if mode >= 12 {
                let header = b.emit_block()?;
                let body = b.emit_block()?;
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(join));
                b.emit_loop(header, end, header, &[Some(z)])?;
                b.set_insert_location(InsertLocation::AtEnd(header));
                let p = b.emit_param(Some(i))?;
                let cond = b.emit_less(p, x)?;
                b.emit_if_else(cond, body, end, body)?;
                b.set_insert_location(InsertLocation::AtEnd(body));
                let invariant = b.emit_add(i, x, two)?;
                let next = b.emit_add(i, p, invariant)?;
                b.emit_branch(header, &[Some(next)])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
                z = p;
            }
            b.emit_return_value(Some(z))?;
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            if mode == 7 {
                apply_sparse_conditional_constant_propagation_for_inst(
                    &mut m,
                    f,
                    t.map(|t| t.layout),
                    Some(&mut sink),
                    None,
                )?;
            }
            cache.insert(Some(unused), true);
            if mode != 9 {
                opt.dead_code_elim_options.callee_side_effect_cache = Some(&mut cache);
            }
            let calls = profile_calls(c"simplifyIR");
            match driver {
                0 => simplify_ir(&mut m, t, opt, Some(&mut sink))?,
                1 => simplify_non_ssa_ir(&mut m, t, opt, Some(&mut sink))?,
                _ => simplify_func(&mut m, t, f, opt, Some(&mut sink))?,
            }
            write!(output, "{} ", profile_calls(c"simplifyIR") - calls).unwrap();
            let live = |id| u8::from(m.inst(id).and_then(|v| v.parent()).is_some());
            writeln!(
                output,
                "{} {} {} {} {}",
                sink.error_count(),
                cache.len(),
                u8::from(cache.contains_key(&Some(unused))),
                live(unused),
                live(helper)
            )
            .unwrap();
            output.extend_from_slice(sink.output());
            show_function(&m, f, &sources, &mut output);
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-simplification")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_loop_unrolling() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{diagnostic_sink::DiagnosticSink, ir::IrBuilder, ir_loop_unroll::*};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources
        .create_source_file_with_string(PathInfo::from_string(b"unroll.slang".to_vec()), b"for\n");
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..23 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let header = b.emit_block()?;
        let body = b.emit_block()?;
        let cont = if (11..=13).contains(&mode) {
            b.emit_block()?
        } else {
            header
        };
        let end = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let loop_inst = b.emit_loop(header, end, cont, &[Some(zero)])?;
        b.set_inst_source_loc(loop_inst, loc)?;
        if !matches!(mode, 0 | 14) {
            let n = match mode {
                3 => zero,
                4 => one,
                5 => b.get_default_int_value(-1)?,
                17 => input,
                18 => b.get_default_int_value(10000)?,
                _ => two,
            };
            b.add_decoration(loop_inst, IrOp::ForceUnrollDecoration, &[Some(n)])?;
        }
        if cont != header {
            b.add_decoration(loop_inst, IrOp::LoopMaxItersDecoration, &[Some(two)])?;
        }
        b.set_insert_location(InsertLocation::AtEnd(header));
        let p = b.emit_param(Some(i))?;
        if mode == 8 {
            b.add_name_hint_decoration(p, b"counter")?;
        }
        let vector = if mode >= 21 {
            let coop = b.get_type(IrOp::CoopVectorType, &[Some(i), Some(two)])?;
            let pack = b.emit_make_value_pack_inferred(&[one, two])?;
            let id = b.emit_inst(IrOp::MakeCoopVectorFromValuePack, Some(coop), &[Some(pack)])?;
            assert_eq!(b.module().require(id)?.parent(), Some(header));
            Some(id)
        } else {
            None
        };
        let bound = match mode {
            2 | 20 => zero,
            6 | 15 => input,
            _ => two,
        };
        let value = if mode == 19 {
            b.emit_add(i, p, input)?
        } else {
            p
        };
        if mode == 9 {
            b.emit_switch(
                p,
                end,
                end,
                &[
                    Some(zero),
                    Some(body),
                    Some(one),
                    Some(body),
                    Some(two),
                    Some(end),
                ],
            )?;
        } else {
            let cond = if mode == 22 {
                b.get_bool_value(false)?
            } else {
                b.emit_less(p, bound)?
            };
            b.emit_if_else(cond, body, end, body)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(body));
        let mut address = if mode == 20 {
            Some(b.emit_var(i, None)?)
        } else if mode == 22 {
            vector
        } else {
            None
        };
        if mode == 16 {
            // The inner bound becomes constant only after specializing the outer iteration.
            let inner = b.emit_block()?;
            let again = b.emit_block()?;
            let done = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let nested = b.emit_loop(inner, done, inner, &[Some(zero)])?;
            b.add_decoration(nested, IrOp::ForceUnrollDecoration, &[Some(two)])?;
            b.set_insert_location(InsertLocation::AtEnd(inner));
            let j = b.emit_param(Some(i))?;
            let cond = b.emit_less(j, p)?;
            b.emit_if_else(cond, again, done, again)?;
            b.set_insert_location(InsertLocation::AtEnd(again));
            let step = b.emit_add(i, j, one)?;
            b.emit_branch(inner, &[Some(step)])?;
            b.set_insert_location(InsertLocation::AtEnd(done));
        }
        if matches!(mode, 12 | 13) {
            b.emit_branch(cont, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(cont));
        }
        let next = b.emit_add(i, p, one)?;
        b.emit_branch(header, &[Some(next)])?;
        if mode == 11 {
            b.set_insert_location(InsertLocation::AtEnd(cont));
            address = Some(b.emit_var(i, None)?);
            b.emit_unreachable()?;
        }
        b.set_insert_location(InsertLocation::AtEnd(end));
        let observer = if let Some(address) = address {
            Some((b.emit_report_checkpoint_store(i, f, address)?, address))
        } else {
            None
        };
        let result = match mode {
            7 => input,
            8 => b.emit_add(i, p, p)?,
            _ => value,
        };
        b.emit_return_value(Some(result))?;
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut changed = mode == 14;
        let calls = profile_calls(c"unrollLoopsInModule");
        let ok = match mode {
            10 | 11 => {
                eliminate_continue_blocks(&mut m, loop_inst)?;
                true
            }
            12 => {
                eliminate_continue_blocks_in_func(&mut m, f)?;
                true
            }
            _ if mode % 2 == 0 => unroll_loops_in_module(
                &mut m,
                None,
                Some(&mut sink),
                (mode != 18).then_some(&mut changed),
            )?,
            _ => unroll_loops_in_func(
                &mut m,
                None,
                f,
                (mode != 15).then_some(&mut sink),
                Some(&mut changed),
            )?,
        };
        writeln!(
            output,
            "case {mode} {} {} {} {}",
            u8::from(ok),
            u8::from(changed),
            sink.error_count(),
            profile_calls(c"unrollLoopsInModule") - calls
        )
        .unwrap();
        output.extend_from_slice(sink.output());
        if let Some((checkpoint, address)) = observer {
            let observed = m.require(checkpoint)?.required_operand(2)?;
            writeln!(
                output,
                "{}{}{}",
                u8::from(observed == address),
                u8::from(m.require(observed)?.parent().is_none()),
                u8::from(m.require(observed)?.full_type().is_none())
            )
            .unwrap();
        } else {
            show_function(&m, f, &sources, &mut output);
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-loop-unroll")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_multi_level_break() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_eliminate_multilevel_break::*, type_text_util::compile_target};
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..17 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let cond = b.emit_less(x, one)?;
        if mode == 0 {
            b.emit_return_value(Some(x))?;
        } else if mode == 15 {
            let head = b.emit_block()?;
            let body = b.emit_block()?;
            let latch = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_loop(head, end, head, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(head));
            b.emit_if_else(cond, end, body, end)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            b.emit_conditional_branch(cond, end, latch)?;
            b.set_insert_location(InsertLocation::AtEnd(latch));
            b.emit_branch(head, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            b.emit_return_value(Some(x))?;
        } else {
            let deep = matches!(mode, 8 | 9 | 14);
            let special = matches!(mode, 6 | 7);
            let outer = b.emit_block()?;
            let mid = if deep { b.emit_block()? } else { outer };
            let inner = b.emit_block()?;
            let leave = b.emit_block()?;
            let local = b.emit_block()?;
            let inner_exit = b.emit_block()?;
            let mid_exit = if deep && mode != 9 {
                b.emit_block()?
            } else {
                inner_exit
            };
            let cont = if special { b.emit_block()? } else { outer };
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            if mode == 4 {
                b.emit_switch(x, end, end, &[Some(zero), Some(outer)])?;
            } else {
                b.emit_loop(outer, end, cont, &[])?;
            }
            if deep {
                b.set_insert_location(InsertLocation::AtEnd(outer));
                b.emit_loop(mid, mid_exit, mid, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(mid));
            if matches!(mode, 5 | 11) {
                let cases = [Some(zero), Some(inner), Some(one), Some(inner_exit)];
                b.emit_switch(
                    x,
                    inner_exit,
                    inner_exit,
                    &cases[..if mode == 5 { 2 } else { 4 }],
                )?;
            } else {
                b.emit_loop(inner, inner_exit, inner, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(inner));
            match mode {
                1 => b.emit_if_else(cond, end, local, end)?,
                13 => b.emit_if_else(cond, leave, inner_exit, inner_exit)?,
                _ => b.emit_if_else(cond, leave, local, local)?,
            };
            b.set_insert_location(InsertLocation::AtEnd(leave));
            let outgoing = if mode == 16 {
                b.emit_add(i, x, one)?
            } else {
                x
            };
            match mode {
                1 | 12 => b.emit_branch(inner_exit, &[])?,
                10 => b.emit_branch(end, &[Some(one)])?,
                _ => b.emit_branch(if special { cont } else { end }, &[])?,
            };
            b.set_insert_location(InsertLocation::AtEnd(local));
            match mode {
                3 | 9 | 13 => b.emit_unreachable()?,
                7 => b.emit_branch(end, &[])?,
                14 => b.emit_branch(mid_exit, &[])?,
                _ => b.emit_branch(inner_exit, &[])?,
            };
            b.set_insert_location(InsertLocation::AtEnd(inner_exit));
            match mode {
                3 | 9 | 7 => b.emit_unreachable()?,
                10 => b.emit_branch(end, &[Some(x)])?,
                16 => b.emit_branch(outer, &[])?,
                _ => b.emit_branch(if deep { mid_exit } else { end }, &[])?,
            };
            if mid_exit != inner_exit {
                b.set_insert_location(InsertLocation::AtEnd(mid_exit));
                b.emit_branch(end, &[])?;
            }
            if special {
                b.set_insert_location(InsertLocation::AtEnd(cont));
                b.emit_branch(outer, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            let value = if mode == 10 {
                b.emit_param(Some(i))?
            } else {
                outgoing
            };
            b.emit_return_value(Some(value))?;
        }
        if mode % 2 == 0 {
            eliminate_multi_level_break(&mut m, compile_target::HLSL, false)?;
        } else {
            eliminate_multi_level_break_for_func(&mut m, f, compile_target::HLSL, false)?;
        }
        writeln!(output, "case {mode}").unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-multilevel-break")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_call_specialization() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::CompilerOptionSet,
        ir::{IrBuilder, IrError},
        ir_defunctionalization::specialize_higher_order_parameters,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_specialize_arrays::specialize_array_parameters,
        ir_specialize_buffer_load_arg::specialize_funcs_for_buffer_load_args,
        ir_specialize_function_call::*,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    struct FirstParameter(bool);
    impl FunctionCallSpecializeCondition for FirstParameter {
        fn does_param_want_specialization(
            &mut self,
            m: &mut IrModule,
            p: InstId,
            _value: Option<InstId>,
            _call: InstId,
        ) -> Result<bool, IrError> {
            Ok(m.children(m.require(p)?.parent().unwrap())?.next() == Some(p))
        }
        fn is_param_suitable_for_specialization(
            &mut self,
            m: &mut IrModule,
            _p: InstId,
            value: InstId,
        ) -> Result<bool, IrError> {
            Ok(self.0 || is_argument_suitable_for_specialization(m, value)?)
        }
    }
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let options = CompilerOptionSet::default();
    let caps = CapabilitySet::from_capability(CapabilityName::lookup(b"spirv"));
    let target = SpecializationTarget {
        program: PeepholeTarget {
            layout: LayoutTarget::new(compile_target::SPIRV, &options),
            emit_spirv_directly: true,
            minimum_optimizations: false,
        },
        capabilities: &caps,
        options: &options,
    };
    for mode in 0..44 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let four = b.get_default_int_value(4)?;
        let n = b.get_default_int_value(if mode == 30 { 4 } else { 8 })?;
        let n = if mode == 38 {
            b.create_global_param(Some(i))?
        } else {
            n
        };
        let array = b.get_array_type(i, Some(n), None)?;
        let unsized_array = b.get_type(IrOp::UnsizedArrayType, &[Some(i)])?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        b.create_struct_field(Some(record), key, i)?;
        let unary = b.get_func_type(i, &[i], None)?;
        let (mut formal, mut actual, mut global_type) = (i, i, i);
        let higher = matches!(mode, 17 | 18 | 41);
        let arrays = (19..=24).contains(&mode) || matches!(mode, 38 | 39);
        let buffer = (25..=30).contains(&mode);
        if higher {
            formal = unary;
            actual = unary;
            global_type = unary;
        }
        if arrays {
            formal = if mode == 24 { array } else { unsized_array };
            actual = if mode == 23 { unsized_array } else { array };
            if (20..=22).contains(&mode) || mode == 39 {
                let op = match mode {
                    39 => IrOp::BorrowInOutParamType,
                    20 => IrOp::RefParamType,
                    21 => IrOp::OutParamType,
                    _ => IrOp::BorrowInParamType,
                };
                formal = b.get_type(op, &[Some(unsized_array)])?;
                actual = b.get_type(IrOp::PtrType, &[Some(array)])?;
            }
            global_type = actual;
        }
        if buffer {
            formal = array;
            actual = array;
            global_type = match mode {
                26 => b.get_type(IrOp::HLSLByteAddressBufferType, &[])?,
                27 | 28 => b.get_type(IrOp::PtrType, &[Some(array)])?,
                _ => b.get_type(IrOp::HLSLStructuredBufferType, &[Some(array)])?,
            };
        }
        global_type = match mode {
            8 => b.get_type(IrOp::PtrType, &[Some(i)])?,
            9..=11 => array,
            12 | 42 => record,
            33 => b.get_type(IrOp::PtrType, &[Some(array)])?,
            34 => b.get_type(IrOp::PtrType, &[Some(record)])?,
            36 => b.get_type(IrOp::HLSLRWStructuredBufferType, &[Some(i)])?,
            _ => global_type,
        };
        let mut global = b.create_global_param(Some(global_type))?;
        let other = b.create_global_param(Some(global_type))?;
        let mut leaf = None;
        if matches!(mode, 17 | 37) {
            let func = b.create_func()?;
            b.set_full_type(func, unary)?;
            b.set_insert_location(InsertLocation::AtEnd(func));
            b.emit_block()?;
            let input = b.emit_param(Some(i))?;
            let sum = b.emit_add(i, input, one)?;
            b.emit_return_value(Some(sum))?;
            if mode == 17 {
                global = func;
            } else {
                leaf = Some(func);
            }
            b.set_insert_location(InsertLocation::AtEnd(root));
        }
        let helper = b.create_func()?;
        let companion = if mode == 43 {
            b.get_type(IrOp::PtrType, &[None])?
        } else {
            i
        };
        let sig = b.get_func_type(i, &[formal, companion], None)?;
        b.set_full_type(helper, sig)?;
        b.add_name_hint_decoration(helper, b"consume")?;
        if mode == 5 {
            b.add_target_intrinsic_decoration(helper, &CapabilitySet::default(), b"native", None)?;
        }
        if mode == 6 {
            b.add_decoration(helper, IrOp::KeepAliveDecoration, &[])?;
        }
        if mode == 7 {
            b.add_decoration(helper, IrOp::ReadNoneDecoration, &[])?;
            b.add_decoration(helper, IrOp::NoSideEffectDecoration, &[])?;
            let export = b.get_string_value(b"exported")?;
            b.add_decoration(helper, IrOp::ExportDecoration, &[Some(export)])?;
        }
        if mode != 4 {
            b.set_insert_location(InsertLocation::AtEnd(helper));
            b.emit_block()?;
            let p = b.emit_param(Some(formal))?;
            let y = b.emit_param(Some(companion))?;
            if mode == 43 {
                let load = b.emit_load_as(Some(i), y)?;
                b.add_decoration(load, IrOp::KeepAliveDecoration, &[])?;
            }
            let y = if mode == 41 || mode == 43 { one } else { y };
            let mut result = if let Some(leaf) = leaf {
                b.emit_call(Some(i), leaf, &[Some(p)])?
            } else {
                p
            };
            if higher {
                result = b.emit_call(Some(i), p, &[Some(y)])?;
            } else if arrays || buffer {
                if (20..=22).contains(&mode) || mode == 39 {
                    result = b.emit_load_as(Some(unsized_array), p)?;
                }
                result = b.emit_inst(IrOp::GetElement, Some(i), &[Some(result), Some(zero)])?;
            }
            let sum = b.emit_add(i, result, y)?;
            b.emit_return_value(Some(sum))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        let caller = b.create_func()?;
        b.set_full_type(caller, unary)?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let x = b.emit_param(Some(i))?;
        let mut invoke = |base, mut index| -> Result<InstId, IrError> {
            let a = match mode {
                1 => x,
                42 => b.emit_inst(IrOp::FieldExtract, Some(i), &[Some(base), None])?,
                8 | 27 | 28 => b.emit_load_as(Some(actual), base)?,
                9..=11 => {
                    if mode == 10 || (mode == 11 && index == x) {
                        let marked =
                            b.emit_inst(IrOp::NonUniformResourceIndex, Some(i), &[Some(index)])?;
                        let cast = b.emit_inst(IrOp::IntCast, Some(i), &[Some(marked)])?;
                        index = b.emit_add(i, cast, one)?;
                    }
                    b.emit_inst(IrOp::GetElement, Some(i), &[Some(base), Some(index)])?
                }
                12 => b.emit_field_extract_as(i, base, key)?,
                13 => b.emit_inst(IrOp::CastDescriptorHandleToResource, Some(i), &[Some(x)])?,
                14 => b.emit_load_from_uninitialized_memory(i)?,
                15 => b.emit_inst(
                    IrOp::MakeCombinedTextureSampler,
                    Some(i),
                    &[Some(base), Some(other)],
                )?,
                16 => {
                    let heap = b.emit_inst(IrOp::SPIRVResourceHeap, Some(global_type), &[])?;
                    b.emit_inst(
                        IrOp::SPIRVLoadDescriptorFromHeap,
                        Some(i),
                        &[Some(heap), Some(index)],
                    )?
                }
                25 | 30 => b.emit_inst(
                    IrOp::StructuredBufferLoad,
                    Some(array),
                    &[Some(base), Some(index)],
                )?,
                26 => b.emit_inst(
                    IrOp::ByteAddressBufferLoad,
                    Some(array),
                    &[Some(base), Some(zero), Some(four)],
                )?,
                29 => b.get_poison(array)?,
                31 => b.emit_inst(IrOp::CastDynamicResource, Some(i), &[Some(base)])?,
                32 => b.emit_inst(IrOp::SizedBufferToUnsizedBuffer, Some(i), &[Some(base)])?,
                33 | 34 => {
                    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
                    let addr = if mode == 33 {
                        b.emit_inst(IrOp::GetElementPtr, Some(ptr), &[Some(base), Some(index)])?
                    } else {
                        b.emit_field_address_as(ptr, base, key)?
                    };
                    b.emit_load_as(Some(i), addr)?
                }
                35 => {
                    let addr = b.emit_var(
                        i,
                        Some(crate::type_system_shared::AddressSpace::UserPointer),
                    )?;
                    b.emit_load_as(Some(i), addr)?
                }
                36 => {
                    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
                    let addr = b.emit_inst(
                        IrOp::RWStructuredBufferGetElementPtr,
                        Some(ptr),
                        &[Some(base), Some(index)],
                    )?;
                    b.emit_load_as(Some(i), addr)?
                }
                _ => base,
            };
            if mode == 28 {
                let poison = b.get_poison(array)?;
                b.emit_store(base, poison)?;
            }
            let second = if mode == 43 {
                b.create_global_param(Some(companion))?
            } else if mode == 40 {
                b.emit_inst(IrOp::NonUniformResourceIndex, Some(i), &[Some(x)])?
            } else {
                x
            };
            b.emit_call(Some(i), helper, &[Some(a), (mode != 41).then_some(second)])
        };
        let mut value = invoke(global, x)?;
        if matches!(mode, 2 | 3 | 9 | 10 | 11 | 19 | 25) {
            let second = invoke(if mode == 3 { other } else { global }, one)?;
            value = b.emit_add(i, value, second)?;
        }
        b.emit_return_value(Some(value))?;
        let changed = if higher {
            specialize_higher_order_parameters(&mut m, target)?
        } else if arrays {
            specialize_array_parameters(&mut m, target)?;
            false
        } else if buffer {
            specialize_funcs_for_buffer_load_args(&mut m, target)?;
            false
        } else {
            specialize_function_calls(&mut m, target, &mut FirstParameter(matches!(mode, 14 | 15)))?
        };
        writeln!(
            output,
            "case {mode} {} {}",
            u8::from(changed),
            u8::from(m.inst(helper).and_then(|n| n.parent()).is_some())
        )
        .unwrap();
        for id in m.children(root)? {
            if m.require(id)?.op() == IrOp::Func {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-call-specialization")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_undefined_handles() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrDiagnosticError},
        ir_eliminate_undefined_opaque_handles::*,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_specialize_function_call::SpecializationTarget,
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"handles.slang".to_vec()),
        b"image\nsample\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let options = CompilerOptionSet::default();
    let caps = CapabilitySet::from_capability(CapabilityName::lookup(b"spirv"));
    let target = SpecializationTarget {
        program: PeepholeTarget {
            layout: LayoutTarget::new(compile_target::SPIRV, &options),
            emit_spirv_directly: true,
            minimum_optimizations: false,
        },
        capabilities: &caps,
        options: &options,
    };
    for mode in 0..24 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let flag = b.get_int_value(uint, 1)?;
        let mut args = [i, shape, zero, zero, zero, one, zero, flag, zero].map(Some);
        let combined = b.get_type(IrOp::TextureType, &args)?;
        args[7] = Some(b.get_int_value(uint, 0)?);
        let plain = b.get_type(IrOp::TextureType, &args)?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let global = b.create_global_param(Some(plain))?;
        let other = b.create_global_param(Some(sampler))?;
        let pair = matches!(mode, 5 | 6 | 7 | 14 | 15);
        let helper = if (13..=16).contains(&mode) {
            let func = b.create_func()?;
            let param = if pair { combined } else { plain };
            let sig = b.get_func_type(i, &[param], None)?;
            b.set_full_type(func, sig)?;
            if mode != 16 {
                b.set_insert_location(InsertLocation::AtEnd(func));
                b.emit_block()?;
                let p = b.emit_param(Some(param))?;
                let load = b.emit_image_load(Some(i), &[p, zero, zero, zero].map(Some))?;
                b.emit_return_value(Some(load))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(root));
            Some(func)
        } else {
            None
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[plain], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let local = b.emit_param(Some(plain))?;
        let mut resource = match mode {
            2 | 3 | 5 | 7 | 9 | 11 | 13 | 16 | 20 => b.get_poison(plain)?,
            4 => {
                let sub = b.get_type(IrOp::SubpassInputType, &[Some(i), Some(zero)])?;
                b.emit_load_from_uninitialized_memory(sub)?
            }
            18 => {
                let accel = b.get_type(IrOp::RaytracingAccelerationStructureType, &[])?;
                b.get_poison(accel)?
            }
            19 => b.get_poison(i)?,
            17 => b.emit_load_from_uninitialized_memory(sampler)?,
            _ if mode != 0 && !pair => b.emit_load_from_uninitialized_memory(plain)?,
            _ => global,
        };
        if pair {
            let state = if mode == 5 {
                other
            } else {
                b.emit_load_from_uninitialized_memory(sampler)?
            };
            if mode == 15 {
                resource = local;
            }
            resource = b.emit_inst(
                IrOp::MakeCombinedTextureSampler,
                Some(combined),
                &[Some(resource), Some(state)],
            )?;
        }
        let result = if let Some(func) = helper {
            b.emit_call(Some(i), func, &[Some(resource)])?
        } else if mode == 3 {
            let void = b.get_type(IrOp::VoidType, &[])?;
            b.emit_image_store(Some(void), &[resource, zero, one].map(Some))?;
            one
        } else if mode == 4 {
            b.emit_inst(IrOp::SubpassLoad, Some(i), &[resource, zero].map(Some))?
        } else if pair {
            b.emit_inst(
                IrOp::ImageGatherOffset,
                Some(i),
                &[resource, zero, zero, one].map(Some),
            )?
        } else if matches!(mode, 8 | 9 | 23) {
            let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let address = b.emit_inst(
                IrOp::ImageSubscript,
                Some(ptr),
                &[resource, zero, zero].map(Some),
            )?;
            match mode {
                23 => b.emit_load_as(Some(i), address)?,
                8 => b.emit_inst(IrOp::AtomicAdd, Some(i), &[address, one].map(Some))?,
                _ => b.emit_inst(IrOp::AtomicLoad, Some(i), &[Some(address)])?,
            }
        } else if matches!(mode, 10..=12 | 18 | 19) {
            if mode == 19 {
                b.get_poison(sampler)?;
            }
            let block = b.emit_spirv_asm(Some(i))?;
            if mode != 11 {
                b.add_decoration(block, IrOp::AssumeValidResourceOperandsDecoration, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(block));
            if mode == 12 {
                b.emit_spirv_asm_operand_literal(resource)?;
            } else {
                b.emit_spirv_asm_operand_inst(resource)?;
                if mode == 10 {
                    b.emit_spirv_asm_operand_inst(resource)?;
                }
            }
            b.set_insert_location(InsertLocation::AtEnd(entry));
            block
        } else if matches!(mode, 17 | 20) {
            let value = b.emit_inst(IrOp::BitCast, Some(i), &[Some(resource)])?;
            b.set_inst_source_loc(value, loc)?;
            value
        } else {
            let load = b.emit_image_load(Some(i), &[resource, zero, zero, zero].map(Some))?;
            if mode == 22 {
                let void = b.get_type(IrOp::VoidType, &[])?;
                b.emit_image_store(Some(void), &[resource, zero, load].map(Some))?;
                one
            } else if mode != 21 {
                load
            } else {
                one
            }
        };
        b.emit_return_value(Some(result))?;
        eliminate_undefined_opaque_handles(&mut m, target)?;
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let aborted = if matches!(mode, 0 | 17 | 18 | 20) {
            match diagnose_undefined_opaque_handles(&mut m, &mut sink) {
                Ok(()) => false,
                Err(IrDiagnosticError::Emission(_)) => true,
                Err(e) => return Err(e),
            }
        } else {
            false
        };
        writeln!(
            output,
            "case {mode} {} {}",
            u8::from(aborted),
            sink.error_count()
        )
        .unwrap();
        output.extend_from_slice(sink.output());
        for id in m.children(root)? {
            if m.require(id)?.op() == IrOp::Func {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-undefined-handles")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_address_spaces() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_specialize_address_space::*,
        profile::Stage,
        type_system_shared::{AccessQualifier, AddressSpace},
    };
    use std::io::Write as _;
    struct Assigner(usize);
    impl InitialAddressSpaceAssigner for Assigner {
        fn try_assign_address_space(
            &mut self,
            m: &IrModule,
            inst: InstId,
        ) -> Result<Option<u64>, IrError> {
            self.0 += 1;
            let space = if m.require(inst)?.op() == IrOp::Var {
                AddressSpace::GroupShared
            } else {
                AddressSpace::StorageBuffer
            };
            Ok(
                m.match_id_through_attributed_type(m.data_type(inst)?, |op| {
                    op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
                })?
                .map(|_| space as u64),
            )
        }
        fn get_address_space_from_var_type(
            &mut self,
            m: &IrModule,
            ty: Option<InstId>,
        ) -> Result<u64, IrError> {
            NoOpInitialAddressSpaceAssigner.get_address_space_from_var_type(m, ty)
        }
        fn get_leaf_inst_address_space(
            &mut self,
            m: &IrModule,
            inst: InstId,
        ) -> Result<u64, IrError> {
            if m.require(inst)?.op() == IrOp::GlobalParam {
                self.get_address_space_from_var_type(m, m.data_type(inst)?)
            } else {
                Ok(AddressSpace::Generic as u64)
            }
        }
    }
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"slots.slang".to_vec()),
        b"var slot\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..30 {
        let mut custom = Assigner(0);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let zero = b.get_default_int_value(0)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let storage = b.get_pointer_type(
            IrOp::PtrType,
            i,
            AccessQualifier::ReadWrite,
            AddressSpace::StorageBuffer,
            Some(layout),
        )?;
        let user = b.get_pointer_type(
            IrOp::PtrType,
            i,
            AccessQualifier::ReadWrite,
            AddressSpace::UserPointer,
            Some(layout),
        )?;
        let sb = b.create_global_param(Some(storage))?;
        let up = b.create_global_param(Some(user))?;
        let name = b.get_string_value(b"main")?;
        let sig = b.get_func_type(if mode == 24 { ptr } else { i }, &[], None)?;
        let source = b.emit_debug_source(b"slots.slang", b"var slot", false)?;
        let scope = b.emit_debug_function(name, one, zero, source, sig, None)?;
        let helper = if (14..=20).contains(&mode) || mode >= 28 {
            let h = b.create_func()?;
            let second = if mode == 28 {
                let rate = b.get_type(IrOp::GroupSharedRate, &[])?;
                b.get_rate_qualified_type(rate, ptr)?
            } else {
                i
            };
            let ty = b.get_func_type(if mode == 19 { storage } else { i }, &[ptr, second], None)?;
            b.set_full_type(h, ty)?;
            if mode != 18 {
                b.set_insert_location(InsertLocation::AtEnd(h));
                b.emit_block()?;
                let p = b.emit_param(Some(ptr))?;
                b.emit_param(Some(second))?;
                let value = if mode == 19 {
                    sb
                } else {
                    b.emit_load_as(Some(i), p)?
                };
                b.emit_return_value(Some(value))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(root));
            Some(h)
        } else {
            None
        };
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if !matches!(mode, 8 | 20) {
            let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
            b.add_decoration(
                f,
                IrOp::EntryPointDecoration,
                &[stage, name, name].map(Some),
            )?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let offset = |b: &mut IrBuilder<'_>, base, ty| {
            b.emit_inst(IrOp::GetOffsetPtr, Some(ty), &[Some(base), Some(one)])
        };
        let mut initial = Vec::new();
        if mode <= 13 {
            let other = b.emit_var(user, None)?;
            let slot = if matches!(mode, 6 | 7) {
                b.emit_debug_var(user, source, one, zero, scope, None)?
            } else {
                b.emit_var(if mode == 9 { storage } else { user }, None)?
            };
            b.set_inst_source_loc(slot, loc)?;
            b.add_name_hint_decoration(slot, b"slot")?;
            if matches!(mode, 6 | 7) {
                b.emit_debug_value(slot, sb)?;
                if mode == 7 {
                    b.emit_debug_value(slot, up)?;
                }
            } else if mode != 10 {
                let value = if mode == 11 {
                    offset(&mut b, sb, user)?
                } else {
                    sb
                };
                b.emit_store(slot, value)?;
                if matches!(mode, 2 | 3 | 13) {
                    b.emit_store(slot, up)?;
                }
                if mode == 4 {
                    b.emit_store(slot, sb)?;
                }
            }
            let mut read = b.emit_load(slot)?;
            if matches!(mode, 5 | 9 | 12 | 13) {
                if mode == 12 {
                    read = offset(&mut b, read, user)?;
                }
                b.emit_store(other, read)?;
                if mode == 13 {
                    b.emit_store(other, sb)?;
                }
                read = b.emit_load(other)?;
            }
            let projected = offset(&mut b, read, user)?;
            let value = b.emit_load_as(Some(i), projected)?;
            b.emit_return_value(Some(value))?;
        } else if let Some(h) = helper {
            let first = if matches!(mode, 14 | 19) {
                b.emit_var(i, Some(AddressSpace::StorageBuffer))?
            } else if mode == 29 {
                b.get_poison(ptr)?
            } else {
                sb
            };
            let mut call = |a, second| {
                b.emit_call(
                    Some(if mode == 19 { ptr } else { i }),
                    h,
                    &[a, second].map(Some),
                )
            };
            let mut result = call(first, if mode == 28 { up } else { one })?;
            if mode == 28 {
                result = call(first, sb)?;
            }
            if mode == 29 {
                result = call(first, one)?;
            }
            if matches!(mode, 15 | 16) {
                result = call(if mode == 16 { up } else { sb }, one)?;
            }
            if mode == 19 {
                result = b.emit_load_as(Some(i), result)?;
            }
            b.emit_return_value(Some(result))?;
        } else if mode <= 23 || mode == 27 {
            let base = if mode == 23 {
                b.emit_var(i, Some(AddressSpace::StorageBuffer))?
            } else {
                sb
            };
            let target = b.emit_block()?;
            b.emit_param(Some(i))?;
            let p = b.emit_param(Some(ptr))?;
            let projected = offset(&mut b, p, ptr)?;
            let value = b.emit_load_as(Some(i), projected)?;
            b.emit_return_value(Some(value))?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let args = [one, base].map(Some);
            if mode == 22 {
                b.emit_loop(target, target, target, &args)?;
            } else {
                b.emit_branch(target, &args)?;
            }
            if matches!(mode, 21 | 22) {
                initial.push(base);
            }
        } else if mode == 24 {
            let result = b.emit_var(i, Some(AddressSpace::UserPointer))?;
            b.emit_return_value(Some(result))?;
        } else {
            let projected = if mode == 25 {
                let base = b.emit_var(i, None)?;
                let cast = b.emit_inst(IrOp::BitCast, Some(ptr), &[Some(base)])?;
                offset(&mut b, cast, ptr)?
            } else {
                initial.push(sb);
                let mut value = sb;
                for _ in 0..3 {
                    value = offset(&mut b, value, ptr)?;
                }
                value
            };
            let result = b.emit_load_as(Some(i), projected)?;
            b.emit_return_value(Some(result))?;
        }
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        if initial.is_empty() {
            let assigner: &mut dyn InitialAddressSpaceAssigner =
                if matches!(mode, 15 | 16 | 18 | 20 | 25 | 27..=29) {
                    &mut custom
                } else {
                    &mut NoOpInitialAddressSpaceAssigner
                };
            specialize_address_space(
                &mut m,
                assigner,
                (!matches!(mode, 1 | 3)).then_some(&mut sink),
            )?;
        } else {
            propagate_address_space_from_insts(&mut m, initial)?;
        }
        writeln!(output, "case {mode} {} {}", sink.error_count(), custom.0).unwrap();
        output.extend_from_slice(sink.output());
        for id in m.children(root)? {
            if m.require(id)?.op() == IrOp::Func {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-address-spaces")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn address_space_result_change_revisits_the_caller() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        ir::IrBuilder, ir_specialize_address_space::*, profile::Stage,
        type_system_shared::AddressSpace,
    };
    // A changed result adds the caller to the pinned pass's persistent work set.
    // Run this graph in Rust alone because the C++ loop never empties that set.
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
    let h = b.create_func()?;
    let sig = b.get_func_type(ptr, &[ptr], None)?;
    b.set_full_type(h, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(h));
    b.emit_block()?;
    let p = b.emit_param(Some(ptr))?;
    b.emit_return_value(Some(p))?;
    b.set_insert_location(InsertLocation::AtEnd(root));
    let f = b.create_func()?;
    let sig = b.get_func_type(ptr, &[], None)?;
    b.set_full_type(f, sig)?;
    let name = b.get_string_value(b"main")?;
    let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
    b.add_decoration(
        f,
        IrOp::EntryPointDecoration,
        &[stage, name, name].map(Some),
    )?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    let value = b.emit_var(i, Some(AddressSpace::StorageBuffer))?;
    let call = b.emit_call(Some(ptr), h, &[Some(value)])?;
    b.emit_return_value(Some(call))?;
    specialize_address_space(&mut m, &mut NoOpInitialAddressSpaceAssigner, None)?;
    let callee = m.require(call)?.required_operand(0)?;
    assert_ne!(callee, h);
    let result = m.data_type(call)?.unwrap();
    assert_eq!(
        m.pointer_type_qualifiers(result)?.1,
        AddressSpace::StorageBuffer as u64
    );
    assert_eq!(m.function_result_type(callee)?, Some(result));
    assert_eq!(m.function_result_type(f)?, Some(result));
    Ok(())
}

#[test]
fn address_space_generic_recursion_finishes_the_caller() -> Result<(), crate::ir::IrDiagnosticError>
{
    use crate::{
        ir::IrBuilder, ir_specialize_address_space::*, profile::Stage,
        type_system_shared::AddressSpace,
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
    let sig = b.get_func_type(i, &[], None)?;
    let f = b.create_func()?;
    b.set_full_type(f, sig)?;
    let name = b.get_string_value(b"recursive")?;
    let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
    b.add_decoration(
        f,
        IrOp::EntryPointDecoration,
        &[stage, name, name].map(Some),
    )?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    let call = b.emit_call(Some(i), f, &[])?;
    let var = b.emit_var(i, Some(AddressSpace::UserPointer))?;
    let offset = b.emit_inst(IrOp::GetOffsetPtr, Some(ptr), &[Some(var), Some(call)])?;
    let result = b.emit_load(offset)?;
    b.emit_return_value(Some(result))?;
    specialize_address_space(&mut m, &mut NoOpInitialAddressSpaceAssigner, None)?;
    assert_eq!(m.require(call)?.required_operand(0)?, f);
    assert_eq!(
        m.pointer_type_qualifiers(m.data_type(offset)?.unwrap())?.1,
        AddressSpace::UserPointer as u64
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_any_value_marshalling() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::{IrBuilder, IrError},
        ir_any_value_marshalling::*,
        ir_layout::LayoutTarget,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    fn record(b: &mut IrBuilder<'_>, fields: &[InstId]) -> Result<InstId, IrError> {
        let s = b.create_struct_type()?;
        for &ty in fields {
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(s), key, ty)?;
        }
        Ok(s)
    }
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let options = CompilerOptionSet::default();
    for mode in 0..43 {
        let format = match mode {
            23 | 25 | 26 | 30 | 31 | 38 => t::CPP_SOURCE,
            24 | 27 => t::CUDA_SOURCE,
            28 => t::HOST_LLVM_IR,
            29 => t::METAL,
            _ => t::SPIRV,
        };
        let target = LayoutTarget::new(format, &options);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let scalar = [
            IrOp::IntType,
            IrOp::UIntType,
            IrOp::FloatType,
            IrOp::BoolType,
            IrOp::UInt8Type,
            IrOp::Int8Type,
            IrOp::FloatE4M3Type,
            IrOp::FloatE5M2Type,
            IrOp::UInt16Type,
            IrOp::Int16Type,
            IrOp::HalfType,
            IrOp::BFloat16Type,
            IrOp::UInt64Type,
            IrOp::Int64Type,
            IrOp::DoubleType,
            IrOp::UIntPtrType,
            IrOp::IntPtrType,
        ];
        let ty = match mode {
            0..=16 => b.get_type(scalar[mode], &[])?,
            17 => b.get_type(IrOp::PtrType, &[Some(i)])?,
            18 => {
                let byte = b.get_type(IrOp::Int8Type, &[])?;
                b.get_vector_type(byte, 4)?
            }
            19 => {
                let half = b.get_type(IrOp::HalfType, &[])?;
                b.get_array_type(half, Some(three), None)?
            }
            20 | 21 => b.get_type(
                IrOp::MatrixType,
                &[i, two, three, if mode == 20 { one } else { two }].map(Some),
            )?,
            22 => {
                let byte = b.get_type(IrOp::UInt8Type, &[])?;
                let half = b.get_type(IrOp::HalfType, &[])?;
                let inner = record(&mut b, &[half, byte])?;
                record(&mut b, &[byte, inner, byte, i])?
            }
            25 => {
                let f = b.get_type(IrOp::FloatType, &[])?;
                record(&mut b, &[i, f])?
            }
            26 | 27 => b.get_vector_type(i, 2)?,
            29 | 30 | 32 | 33 => b.get_type(IrOp::DescriptorHandleType, &[Some(sampler)])?,
            31 => {
                let buffer = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
                b.get_type(IrOp::DescriptorHandleType, &[Some(buffer)])?
            }
            34 | 35 => sampler,
            36 => b.get_type(IrOp::DoubleType, &[])?,
            37 | 38 => b.create_enum_type(i)?,
            39 => b.get_any_value_type(4)?,
            42 => b.get_type(IrOp::VoidType, &[])?,
            _ => i,
        };
        let size = get_any_value_size(&mut m, ty, target)?;
        assert!(size >= 0, "mode {mode}");
        writeln!(output, "case {mode} {size}").unwrap();
        let capacity = match mode {
            33 | 35 | 36 => 4,
            39 | 40 => 7,
            42 => 0,
            _ => size,
        };
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let any = if mode == 41 {
            ty
        } else {
            b.get_any_value_type(capacity)?
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[ty], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        let p = b.emit_param(Some(ty))?;
        let packed = b.emit_pack_any_value(any, p)?;
        let mut val = b.emit_unpack_any_value(ty, packed)?;
        if mode == 40 {
            let packed = b.emit_pack_any_value(any, val)?;
            val = b.emit_unpack_any_value(ty, packed)?;
            let small = b.get_any_value_type(4)?;
            let packed = b.emit_pack_any_value(small, val)?;
            val = b.emit_unpack_any_value(ty, packed)?;
        }
        b.emit_return_value(Some(val))?;
        generate_any_value_marshalling_functions(&mut m, target, false)?;
        for id in m.children(root)? {
            if matches!(
                m.require(id)?.op(),
                IrOp::Func | IrOp::StructType | IrOp::StructKey
            ) {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    {
        let target = LayoutTarget::new(t::SPIRV, &options);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let a = b.create_interface_type(&[])?;
        let c = b.create_interface_type(&[])?;
        for (interface, size) in [(a, 17), (c, 6)] {
            let n = b.get_default_int_value(size)?;
            b.add_decoration(interface, IrOp::AnyValueSizeDecoration, &[Some(n)])?;
        }
        let assoc = b.get_type(IrOp::AssociatedType, &[a, c].map(Some))?;
        let key = b.create_struct_key()?;
        let wrong = b.create_struct_key()?;
        let i = b.get_type(IrOp::IntType, &[])?;
        let first = b.create_interface_requirement_entry(wrong, Some(i))?;
        let ordinary = b.create_interface_requirement_entry(key, Some(i))?;
        let second = b.create_interface_requirement_entry(key, Some(assoc))?;
        let iface = b.create_interface_type(&[first, ordinary, second].map(Some))?;
        let witness = b.get_type(IrOp::WitnessTableType, &[Some(iface)])?;
        let w = b.create_global_param(Some(witness))?;
        let two = b.get_default_int_value(2)?;
        let global = b.create_global_param(Some(c))?;
        let types = [
            assoc,
            b.get_type(IrOp::ThisType, &[Some(a)])?,
            b.get_type(IrOp::ExtractExistentialType, &[Some(global)])?,
            b.get_type(IrOp::LookupWitnessMethod, &[w, key].map(Some))?,
            b.get_type(IrOp::LookupWitnessMethod, &[w, wrong].map(Some))?,
            b.get_type(IrOp::CoopVectorType, &[i, two].map(Some))?,
        ];
        for ty in types {
            writeln!(output, "size {}", get_any_value_size(&mut m, ty, target)?).unwrap();
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-any-value-marshalling")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn any_value_32_bit_pointer_cursor_matches_pinned_pack_and_unpack() -> Result<(), crate::ir::IrError>
{
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::{IrBuilder, IrError},
        ir_any_value_marshalling::generate_any_value_marshalling_functions,
        ir_layout::LayoutTarget,
        type_text_util::compile_target,
    };
    let mut target = LayoutTarget::new(compile_target::CPP_SOURCE, &CompilerOptionSet::default());
    target.pointer_size = 4;
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
    let two = b.get_default_int_value(2)?;
    let array = b.get_array_type(ptr, Some(two), None)?;
    let payload = b.get_any_value_type(8)?;
    let f = b.create_func()?;
    let sig = b.get_func_type(payload, &[array], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    b.emit_block()?;
    let p = b.emit_param(Some(array))?;
    let packed = b.emit_pack_any_value(payload, p)?;
    b.emit_return_value(Some(packed))?;
    generate_any_value_marshalling_functions(&mut m, target, false)?;
    let fields = |name: &[u8]| -> Result<Vec<String>, IrError> {
        let helper = m
            .children(root)?
            .find(|&id| m.name_hint(id) == Ok(Some(name)))
            .unwrap();
        let mut seen = Vec::new();
        m.visit_children_preorder(helper, |id| -> Result<(), IrError> {
            let node = m.require(id)?;
            if node.op() == IrOp::FieldAddress {
                let key = node.required_operand(1)?;
                seen.push(String::from_utf8(m.name_hint(key)?.unwrap().to_vec()).unwrap());
            }
            Ok(())
        })?;
        Ok(seen)
    };
    // The first two addresses zero the payload. Both pointer stores use word zero.
    assert_eq!(
        fields(b"packAnyValue8")?,
        ["field0", "field1", "field0", "field0"]
    );
    assert_eq!(fields(b"unpackAnyValue8")?, ["field0", "field1"]);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_packed_lowering() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_any_value_marshalling::generate_any_value_marshalling_functions,
        ir_layout::LayoutTarget,
        ir_lower_reinterpret::*,
        ir_lower_result_type::lower_result_type,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"casts.slang".to_vec()),
        b"reinterpret\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    let target = LayoutTarget::new(t::SPIRV, &CompilerOptionSet::default());
    let mut output = Vec::new();
    let dump = |m: &IrModule, output: &mut Vec<u8>| -> Result<(), IrError> {
        for id in m.children(m.root())? {
            if matches!(
                m.require(id)?.op(),
                IrOp::Func | IrOp::StructType | IrOp::StructKey
            ) {
                show_function(m, id, &sources, output);
            }
        }
        Ok(())
    };
    for mode in 0..24 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        writeln!(output, "case {mode}").unwrap();
        let i = b.get_type(IrOp::IntType, &[])?;
        let fl = b.get_type(IrOp::FloatType, &[])?;
        let wide = b.get_type(IrOp::DoubleType, &[])?;
        if mode < 10 || mode >= 22 {
            let value = match mode {
                2 | 3 | 8 => b.get_type(IrOp::VoidType, &[])?,
                5 => wide,
                9 => b.get_vector_type(i, 3)?,
                _ => i,
            };
            let error = if matches!(mode, 4 | 7) { wide } else { fl };
            let result = b.get_type(IrOp::ResultType, &[value, error].map(Some))?;
            let f = b.create_func()?;
            let failure = matches!(mode, 1 | 2 | 4 | 23);
            let incoming = matches!(mode, 6..=8);
            let param = if incoming {
                result
            } else if failure {
                error
            } else {
                value
            };
            let ret = if mode == 3 {
                result
            } else if mode == 6 {
                b.get_type(IrOp::BoolType, &[])?
            } else if failure || matches!(mode, 7 | 8) {
                error
            } else {
                value
            };
            let sig = b.get_func_type(ret, &[param], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(param))?;
            let r = if incoming {
                p
            } else if failure {
                b.emit_make_result_error(result, (mode != 23).then_some(p))?
            } else {
                b.emit_make_result_value(result, (!matches!(mode, 3 | 22)).then_some(p))?
            };
            let test = b.emit_is_result_error(r)?;
            let val = if mode == 6 {
                test
            } else if mode == 3 {
                r
            } else if failure || matches!(mode, 7 | 8) {
                b.emit_get_result_error(r)?
            } else {
                b.emit_get_result_value(r)?
            };
            b.emit_return_value(Some(val))?;
            lower_result_type(&mut m, target, Some(&mut sink))?;
        } else {
            let mut from = i;
            let mut to = fl;
            if mode == 11 {
                to = i;
            }
            if mode == 12 {
                to = wide;
            }
            if mode == 13 {
                from = wide;
            }
            if matches!(mode, 14 | 16) {
                from = b.get_type(IrOp::OptionalType, &[Some(i)])?;
            }
            if matches!(mode, 15 | 16) {
                to = b.get_type(IrOp::OptionalType, &[Some(fl)])?;
            }
            if mode == 17 {
                let kind = b.get_type(IrOp::TypeKind, &[])?;
                let generic = b.emit_global_generic_param(Some(kind))?;
                from = b.get_array_type(i, Some(generic), None)?;
            }
            if mode >= 18 {
                from = b.get_type(IrOp::OptionalType, &[Some(i)])?;
                to = if mode == 21 {
                    from
                } else {
                    b.get_type(
                        IrOp::OptionalType,
                        &[Some(if mode == 20 { wide } else { fl })],
                    )?
                };
            }
            let f = b.create_func()?;
            let sig = b.get_func_type(to, &[from], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(from))?;
            if mode == 19 {
                b.emit_inst(IrOp::ReinterpretOptional, Some(to), &[Some(p)])?;
            }
            let val = if mode >= 18 {
                b.emit_inst(IrOp::ReinterpretOptional, Some(to), &[Some(p)])?
            } else {
                b.emit_reinterpret(to, p)?
            };
            if mode == 19 {
                b.emit_inst(IrOp::ReinterpretOptional, Some(from), &[Some(val)])?;
            }
            b.set_inst_source_loc(val, loc)?;
            b.emit_return_value(Some(val))?;
            if mode >= 18 {
                lower_reinterpret_optional(&mut m, target, Some(&mut sink))?;
                dump(&m, &mut output)?;
            }
            lower_reinterpret(&mut m, target, &mut sink)?;
        }
        writeln!(output, "errors {}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        dump(&m, &mut output)?;
        if matches!(mode, 2 | 9 | 12 | 20) {
            generate_any_value_marshalling_functions(&mut m, target, false)?;
            dump(&m, &mut output)?;
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-packed-lowering")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_unsupported_instructions() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrDiagnosticError, IrError},
        ir_check_unsupported_inst::*,
        type_system_shared::{AddressSpace, MemoryScope},
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"unsupported.slang".to_vec()),
        b"data\nload\ncall\nval\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |offset| view.read().unwrap().range().loc_at(offset).unwrap();
    let formats = [
        t::DXIL,
        t::DXBC_ASM,
        t::HLSL,
        t::METAL,
        t::METAL_LIB_ASM,
        t::SPIRV,
        t::WGSL,
        t::GLSL,
        t::CPP_SOURCE,
        t::PTX,
        t::SHADER_LLVM_IR,
        t::CPP_PYTORCH_BINDING,
    ];
    for mode in 0..28 {
        let target = if mode < 12 {
            formats[mode]
        } else if mode == 27 {
            t::SPIRV
        } else {
            t::METAL
        };
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let fl = b.get_type(IrOp::FloatType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let texture =
            |b: &mut IrBuilder<'_>, element, array: bool, ms: bool| -> Result<InstId, IrError> {
                let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
                let u = b.get_type(IrOp::UIntType, &[])?;
                let flag = b.get_int_value(u, 0)?;
                b.get_type(
                    IrOp::TextureType,
                    &[
                        element,
                        shape,
                        if array { one } else { zero },
                        if ms { one } else { zero },
                        zero,
                        one,
                        zero,
                        flag,
                        zero,
                    ]
                    .map(Some),
                )
            };
        let simple = b.get_func_type(i, &[], None)?;
        if mode < 12 {
            let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
            let tex = texture(&mut b, fl, false, true)?;
            b.set_inst_source_loc(tex, loc(0))?;
            let array = b.get_array_type(sampler, Some(two), None)?;
            let nested = b.get_array_type(array, Some(two), None)?;
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.set_inst_source_loc(key, loc(5))?;
            b.create_struct_field(Some(record), key, simple)?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, nested)?;
            let tuple = b.get_type(IrOp::TupleType, &[i, record].map(Some))?;
            let invalid = b.get_vector_type(record, 2)?;
            b.set_inst_source_loc(invalid, loc(10))?;
            let global = b.create_global_var(simple, None)?;
            b.set_inst_source_loc(global, loc(15))?;
            let string = b.get_type(IrOp::StringType, &[])?;
            let callee = b.create_func()?;
            let sig = b.get_func_type(i, &[string], None)?;
            b.set_full_type(callee, sig)?;
            let native_string = b.get_type(IrOp::NativeStringType, &[])?;
            let native_callee = b.create_func()?;
            let sig = b.get_func_type(i, &[native_string], None)?;
            b.set_full_type(native_callee, sig)?;
            let extra = b.create_struct_type()?;
            b.set_insert_location(InsertLocation::AtEnd(extra));
            b.emit_inst(IrOp::StructField, None, &[None, Some(i)])?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            if matches!(mode, 0 | 6) {
                let generic = b.emit_generic()?;
                b.set_insert_location(InsertLocation::AtEnd(generic));
                b.emit_block()?;
            }
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[simple], None)?;
            b.set_full_type(f, sig)?;
            if matches!(mode, 0 | 6) {
                b.emit_return_value(Some(f))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(simple))?;
            b.set_inst_source_loc(p, loc(0))?;
            for (ty, n) in [
                (simple, 5),
                (sampler, 0),
                (tex, 0),
                (array, 5),
                (nested, 10),
                (tuple, 5),
            ] {
                let v = b.emit_var(ty, None)?;
                b.set_inst_source_loc(v, loc(n))?;
            }
            let rate = b.get_type(IrOp::GroupSharedRate, &[])?;
            let rated = b.get_rate_qualified_type(rate, array)?;
            let v = b.emit_var(rated, None)?;
            b.set_inst_source_loc(v, loc(15))?;
            let rated_sampler = b.get_rate_qualified_type(rate, sampler)?;
            let array_rated = b.get_array_type(rated_sampler, Some(two), None)?;
            b.emit_var(array_rated, None)?;
            let rated_nested = b.get_rate_qualified_type(rate, nested)?;
            b.emit_var(rated_nested, None)?;
            let local = b.emit_var(sampler, None)?;
            let load = b.emit_load(local)?;
            b.set_inst_source_loc(load, loc(15))?;
            b.emit_var(sampler, None)?;
            b.emit_var(sampler, None)?;
            let def = b.emit_default_construct_raw(record)?;
            b.set_inst_source_loc(def, loc(15))?;
            let length = b.emit_inst(IrOp::GetArrayLength, Some(i), &[Some(local)])?;
            b.set_inst_source_loc(length, loc(10))?;
            let s = b.emit_default_construct_raw(string)?;
            b.set_inst_source_loc(s, loc(5))?;
            let call = b.emit_call(Some(i), callee, &[Some(s)])?;
            b.set_inst_source_loc(call, loc(10))?;
            let literal = b.get_string_value(b"literal")?;
            let call = b.emit_call(Some(i), native_callee, &[Some(literal)])?;
            b.set_inst_source_loc(call, loc(15))?;
            b.emit_return_value(Some(one))?;
        } else if mode < 23 {
            let elem = if mode == 16 {
                b.get_type(IrOp::HalfType, &[])?
            } else {
                fl
            };
            let image = if mode >= 19 {
                let pixel = if mode == 20 {
                    b.get_vector_type(fl, 2)?
                } else {
                    fl
                };
                let tex = texture(&mut b, pixel, mode >= 21, false)?;
                Some(b.create_global_param(Some(tex))?)
            } else {
                None
            };
            let f = b.create_func()?;
            b.set_full_type(f, simple)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let ptr = if let Some(image) = image {
                let coord = if mode == 22 {
                    let vector = b.get_vector_type(i, 3)?;
                    b.get_poison(vector)?
                } else {
                    zero
                };
                let ptr = b.get_type(IrOp::PtrType, &[Some(elem)])?;
                let sub = b.emit_inst(
                    IrOp::ImageSubscript,
                    Some(ptr),
                    &[Some(image), Some(coord), None],
                )?;
                b.set_inst_source_loc(sub, loc(5))?;
                sub
            } else {
                let space = match mode {
                    12 => AddressSpace::Global,
                    13 => AddressSpace::UserPointer,
                    _ => AddressSpace::GroupShared,
                };
                b.emit_var(elem, Some(space))?
            };
            let value = b.get_poison(elem)?;
            let op = match mode {
                15 => b.emit_inst(IrOp::AtomicMin, Some(elem), &[ptr, value].map(Some))?,
                17 => b.emit_inst(
                    IrOp::AtomicCompareExchange,
                    Some(elem),
                    &[ptr, value, value].map(Some),
                )?,
                18 => b.emit_inst(IrOp::AtomicAdd, Some(elem), &[ptr, value].map(Some))?,
                _ => b.emit_inst(IrOp::AtomicLoad, Some(elem), &[Some(ptr)])?,
            };
            b.set_inst_source_loc(op, loc(10))?;
            b.emit_return_value(Some(one))?;
        } else {
            let eight = b.get_default_int_value(8)?;
            let subgroup = b.get_default_int_value(MemoryScope::Subgroup as i64)?;
            let args = [
                if mode == 25 { i } else { fl },
                if mode == 24 { one } else { subgroup },
                if mode == 23 || mode == 27 { two } else { eight },
                eight,
                zero,
            ]
            .map(Some);
            let ty = b.get_type(IrOp::CoopMatrixType, &args)?;
            b.set_inst_source_loc(ty, loc(5))?;
            let f = b.create_func()?;
            b.set_full_type(f, simple)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.get_poison(ty)?;
            let flag = b.get_bool_value(mode == 26)?;
            let op = b.emit_inst(IrOp::CoopMatMulAdd, Some(ty), &[p, p, p, flag].map(Some))?;
            b.set_inst_source_loc(op, loc(10))?;
            b.emit_return_value(Some(one))?;
        }
        for locals in [true, false] {
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let result = if locals {
                check_unsupported_resource_locals(&m, target, &mut sink)
            } else {
                check_unsupported_inst(&m, target, &mut sink)
            };
            let aborted = match result {
                Ok(()) => false,
                Err(IrDiagnosticError::Emission(_)) => true,
                Err(e) => return Err(e),
            };
            writeln!(
                output,
                "case {mode} {} {} {}",
                u8::from(locals),
                u8::from(aborted),
                sink.error_count()
            )
            .unwrap();
            output.extend_from_slice(sink.output());
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-unsupported-inst")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_constexpr_propagation() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_constexpr::propagate_const_expr,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"constexpr.slang".to_vec()),
        b"add\ncall\nloop\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |offset| view.read().unwrap().range().loc_at(offset).unwrap();
    for mode in 0..25 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let rate = b.get_type(IrOp::ConstExprRate, &[])?;
        let rated = b.get_rate_qualified_type(rate, i)?;
        let generic_helper = if mode == 22 {
            let g = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(g));
            b.emit_block()?;
            b.emit_param(Some(i))?;
            Some(g)
        } else {
            None
        };
        let helper = b.create_func()?;
        let sig = b.get_func_type(i, &[i, rated], None)?;
        b.set_full_type(helper, sig)?;
        b.add_name_hint_decoration(helper, b"constantSecond")?;
        let callee = if let Some(g) = generic_helper {
            b.emit_return_value(Some(helper))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            let ordinary = b.get_func_type(i, &[i, i], None)?;
            b.emit_specialize(Some(ordinary), g, &[Some(one)])?
        } else {
            helper
        };
        let pure = b.create_func()?;
        let sig = b.get_func_type(i, &[], None)?;
        b.set_full_type(pure, sig)?;
        if mode != 7 {
            b.add_decoration(pure, IrOp::ReadNoneDecoration, &[])?;
        }
        if matches!(mode, 9 | 10) {
            let generic = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(generic));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        let param = if mode == 8 { rated } else { i };
        let sig = b.get_func_type(i, &[param], None)?;
        b.set_full_type(f, sig)?;
        if matches!(mode, 9 | 10) {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let input = b.emit_param(Some(param))?;
        let call = |b: &mut IrBuilder<'_>, arg| -> Result<InstId, IrError> {
            let result = b.emit_call(Some(i), callee, &[input, arg].map(Some))?;
            b.set_inst_source_loc(result, loc(4))?;
            Ok(result)
        };
        if mode < 12 || mode == 22 {
            let arg = match mode {
                0 | 9 => one,
                6 | 7 => b.emit_call(Some(i), pure, &[])?,
                11 => {
                    let local = b.emit_var(i, None)?;
                    b.emit_load_as(Some(i), local)?
                }
                _ => input,
            };
            let plus = b.emit_add(if matches!(mode, 2 | 10) { rated } else { i }, arg, one)?;
            b.set_inst_source_loc(plus, loc(0))?;
            let product = b.emit_mul(i, plus, two)?;
            let result = match mode {
                3 | 22 => call(&mut b, input)?,
                4 | 8 | 11 => call(&mut b, product)?,
                5 => call(&mut b, one)?,
                6 | 7 => call(&mut b, arg)?,
                _ => product,
            };
            b.emit_return_value(Some(result))?;
        } else {
            let header = b.emit_block()?;
            let index = b.emit_param(Some(if mode == 20 { rated } else { i }))?;
            let body = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let initial = if matches!(mode, 15 | 16) {
                let initial = b.emit_add(i, input, one)?;
                b.set_inst_source_loc(initial, loc(0))?;
                if mode == 16 {
                    b.emit_mul(i, initial, two)?;
                }
                initial
            } else {
                zero
            };
            if matches!(mode, 20 | 21) {
                b.emit_branch(header, &[Some(initial)])?;
            } else {
                let lp = b.emit_loop(header, end, body, &[Some(initial)])?;
                if mode == 14 {
                    let seven = b.get_default_int_value(7)?;
                    b.add_decoration(lp, IrOp::ForceUnrollDecoration, &[Some(seven)])?;
                }
            }
            b.set_insert_location(InsertLocation::AtEnd(header));
            let condition = b.emit_less(
                match mode {
                    13 => input,
                    17 => zero,
                    _ => index,
                },
                two,
            )?;
            b.emit_if_else(condition, body, end, end)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            if matches!(mode, 18 | 21) {
                call(&mut b, index)?;
            } else {
                let value = b.emit_mul(if mode == 19 { i } else { rated }, index, two)?;
                b.set_inst_source_loc(value, loc(9))?;
            }
            if mode >= 23 {
                let test = b.emit_less(if mode == 23 { input } else { index }, two)?;
                let cont = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(body));
                b.emit_if_else(test, cont, end, end)?;
                b.set_insert_location(InsertLocation::AtEnd(cont));
            }
            let next = b.emit_add(i, index, one)?;
            b.emit_branch(header, &[Some(next)])?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            b.emit_return_value(Some(zero))?;
        }
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        propagate_const_expr(&mut m, &mut sink)?;
        writeln!(output, "case {mode} {}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-constexpr")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[test]
fn constexpr_switch_exit_uses_its_own_condition() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink, ir::IrBuilder, ir_constexpr::propagate_const_expr,
    };
    for dynamic in [false, true] {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let rate = b.get_type(IrOp::ConstExprRate, &[])?;
        let rated = b.get_rate_qualified_type(rate, i)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(i, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let input = b.emit_param(Some(i))?;
        let header = b.emit_block()?;
        let index = b.emit_param(Some(i))?;
        let body = b.emit_block()?;
        let end = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        let lp = b.emit_loop(header, end, body, &[Some(zero)])?;
        b.set_insert_location(InsertLocation::AtEnd(header));
        b.emit_switch(
            if dynamic { input } else { index },
            end,
            end,
            &[zero, body].map(Some),
        )?;
        b.set_insert_location(InsertLocation::AtEnd(body));
        b.emit_mul(rated, index, one)?;
        let next = b.emit_add(i, index, one)?;
        b.emit_branch(header, &[Some(next)])?;
        b.set_insert_location(InsertLocation::AtEnd(end));
        b.emit_return_value(Some(zero))?;
        let mut sink = DiagnosticSink::new(None, None);
        propagate_const_expr(&mut m, &mut sink)?;
        assert_eq!(
            m.find_decoration(lp, IrOp::ForceUnrollDecoration)?
                .is_some(),
            !dynamic
        );
        assert_eq!(sink.error_count(), if dynamic { 1 } else { 0 });
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_explicit_global_init() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_explicit_global_init::move_global_var_initialization_to_entry_points,
        profile::Stage,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"init.slang".to_vec()),
        b"static data\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = view.read().unwrap().range().loc_at(0).unwrap();
    for mode in 0..41 {
        let caps = if mode >= 35 {
            CapabilitySet::from_capability(CapabilityName::lookup(b"spirv"))
        } else {
            CapabilitySet::default()
        };
        let format = match mode {
            0 | 10 => t::HOST_HOST_CALLABLE,
            1 | 6 | 7 | 11 => t::HLSL,
            2 | 8 => t::DXIL,
            4 => t::CPP_SOURCE,
            _ => t::SPIRV,
        };
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let handle = b.create_global_param(Some(sampler))?;
        let old = b.create_global_var(i, None)?;
        let ordinary = b.create_global_var(i, None)?;
        b.set_insert_location(InsertLocation::AtEnd(ordinary));
        b.emit_block()?;
        b.emit_return_value(Some(one))?;
        b.set_insert_location(InsertLocation::AtEnd(root));
        let ty = match mode {
            6 | 8 => b.get_array_type(i, Some(two), None)?,
            7 => b.get_type(IrOp::CoopVectorType, &[Some(i), Some(two)])?,
            10.. => sampler,
            _ => i,
        };
        let helper = if matches!(mode,17..=21|35..=37) {
            let f = b.create_func()?;
            let sig = b.get_func_type(sampler, &[], None)?;
            b.set_full_type(f, sig)?;
            if mode == 35 || mode == 36 {
                let target =
                    CapabilitySet::from_capability(CapabilityName::lookup(if mode == 35 {
                        b"spirv"
                    } else {
                        b"hlsl"
                    }));
                b.add_target_intrinsic_decoration(f, &target, b"testIntrinsic", None)?;
            }
            if mode != 18 {
                b.set_insert_location(InsertLocation::AtEnd(f));
                b.emit_block()?;
                if mode == 19 {
                    b.emit_call(Some(sampler), f, &[])?;
                }
                if mode == 20 {
                    b.emit_store(old, two)?;
                }
                if mode == 21 {
                    b.emit_unreachable()?;
                } else {
                    b.emit_return_value(Some(handle))?;
                }
                if mode == 37 {
                    b.emit_block()?;
                    b.emit_generic_asm(b"target body")?;
                }
                b.set_insert_location(InsertLocation::AtEnd(root));
            }
            Some(f)
        } else {
            None
        };
        let group = if (27..=29).contains(&mode) {
            let record = b.create_struct_type()?;
            if mode == 28 {
                b.add_decoration(record, IrOp::SynthesizedParameterGroupDecoration, &[])?;
            }
            let cb = b.get_type(IrOp::ConstantBufferType, &[Some(record)])?;
            Some(b.create_global_param(Some(cb))?)
        } else {
            None
        };
        let buffer = if mode >= 38 {
            let buf = b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?;
            Some(b.create_global_param(Some(buf))?)
        } else {
            None
        };
        let global = b.create_global_var(ty, None)?;
        b.add_name_hint_decoration(global, b"data")?;
        b.set_inst_source_loc(global, loc)?;
        if mode >= 10 && mode != 12 {
            b.add_decoration(global, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])?;
        }
        if matches!(mode, 5 | 13 | 14) {
            let full = b.module().require(global)?.full_type().unwrap();
            let rate = b.get_type(
                if mode == 14 {
                    IrOp::GroupSharedRate
                } else {
                    IrOp::ActualGlobalRate
                },
                &[],
            )?;
            let qualified = b.get_rate_qualified_type(rate, full)?;
            b.set_full_type(global, qualified)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(global));
        let start = b.emit_block()?;
        let mut result = match mode {
            3 | 4 | 9 => b.emit_add(i, one, two)?,
            6 | 8 => b.emit_make_array_from_element(ty, one)?,
            7 => b.get_poison(ty)?,
            10.. => handle,
            _ => one,
        };
        if mode == 15 {
            b.emit_load_as(Some(i), old)?;
        }
        if let Some(buf) = buffer {
            if mode == 38 {
                b.emit_inst(IrOp::StructuredBufferLoad, Some(i), &[Some(buf), Some(one)])?;
            }
            if mode == 39 {
                let ptr = b.emit_inst(
                    IrOp::GetStructuredBufferPtr,
                    b.module().data_type(old)?,
                    &[Some(buf)],
                )?;
                b.emit_load_as(Some(i), ptr)?;
            }
            if mode == 40 {
                b.emit_load_as(Some(i), buf)?;
            }
        }
        if mode == 16 || mode == 32 {
            b.emit_store(old, two)?;
        }
        if let Some(f) = helper {
            result = b.emit_call(Some(sampler), f, &[])?;
            if mode == 17 {
                b.emit_call(Some(sampler), f, &[])?;
            }
        }
        if (22..=26).contains(&mode) {
            let local = b.emit_var(i, None)?;
            let ptr = b.module().data_type(local)?;
            let alt = if mode == 24 || mode == 26 { old } else { local };
            let addr = if mode == 23 || mode == 24 {
                let flag = b.get_bool_value(true)?;
                b.emit_inst(IrOp::Select, ptr, &[flag, local, alt].map(Some))?
            } else if mode == 25 || mode == 26 {
                let left = b.emit_block()?;
                let right = b.emit_block()?;
                let join = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(start));
                let flag = b.get_bool_value(true)?;
                b.emit_if_else(flag, left, right, join)?;
                b.set_insert_location(InsertLocation::AtEnd(left));
                b.emit_branch(join, &[Some(local)])?;
                b.set_insert_location(InsertLocation::AtEnd(right));
                b.emit_branch(join, &[Some(alt)])?;
                b.set_insert_location(InsertLocation::AtEnd(join));
                b.emit_param(ptr)?
            } else {
                local
            };
            b.emit_store(addr, one)?;
            b.emit_load_as(Some(i), addr)?;
        }
        if let Some(cb) = group {
            b.emit_load_as(Some(if mode == 29 { sampler } else { i }), cb)?;
        }
        match mode {
            30 => b.emit_branch(start, &[])?,
            31 => b.emit_unreachable()?,
            _ => b.emit_return_value(Some(result))?,
        };
        if mode == 33 {
            b.emit_block()?;
            b.emit_store(old, two)?;
            b.emit_unreachable()?;
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        if mode == 32 {
            let extra = b.create_global_var(sampler, None)?;
            b.add_decoration(extra, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])?;
            b.add_name_hint_decoration(extra, b"other")?;
            b.set_inst_source_loc(extra, loc)?;
            b.set_insert_location(InsertLocation::AtEnd(extra));
            b.emit_block()?;
            b.emit_store(old, one)?;
            b.emit_return_value(Some(handle))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
        }
        let name = b.get_string_value(b"main")?;
        let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
        for n in 0..4 {
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[i], None)?;
            b.set_full_type(f, sig)?;
            if n == 0 || n == 3 {
                b.add_decoration(
                    f,
                    IrOp::EntryPointDecoration,
                    &[stage, name, name].map(Some),
                )?;
            }
            if n == 1 {
                b.add_decoration(f, IrOp::CudaKernelDecoration, &[])?;
            }
            if n == 3 || mode == 34 {
                continue;
            }
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let p = b.emit_param(Some(i))?;
            let sum = b.emit_add(i, p, one)?;
            b.emit_return_value(Some(sum))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
        }
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        move_global_var_initialization_to_entry_points(&mut m, format, &caps, &mut sink)?;
        if mode >= 35 {
            assert_eq!(
                sink.error_count(),
                if mode == 36 { 0 } else { 1 },
                "case {mode}"
            );
        }
        writeln!(output, "case {mode} {}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        for id in m.children(root)? {
            if matches!(m.require(id)?.op(), IrOp::Func | IrOp::GlobalVar) {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-explicit-global-init")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_liveness() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_liveness::{LivenessMode::*, add_range_ends, add_variable_range_starts},
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..34 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let flag = b.get_bool_value(true)?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        let two = b.get_default_int_value(2)?;
        let array = b.get_array_type(i, Some(two), None)?;
        b.create_struct_field(Some(record), key, array)?;
        let helper = b.create_func()?;
        let sig = b.get_func_type(i, &[ptr, ptr], None)?;
        b.set_full_type(helper, sig)?;
        let f = b.create_func()?;
        let sig = b.get_func_type(if mode == 29 { ptr } else { i }, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let aggregate = matches!(mode, 10 | 11 | 13);
        let mut x = if mode == 30 {
            None
        } else {
            Some(b.emit_var(if aggregate { record } else { i }, None)?)
        };
        if matches!(mode, 15..=19 | 30) {
            let a = b.emit_block()?;
            let c = b.emit_block()?;
            let join = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_if_else(flag, a, c, join)?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            if mode == 30 {
                x = Some(b.emit_var(i, None)?);
            }
            let x = x.unwrap();
            if mode != 18 {
                b.emit_load_as(Some(i), x)?;
            }
            b.emit_branch(join, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(c));
            if mode == 16 {
                b.emit_load_as(Some(i), x)?;
            }
            if mode == 17 {
                b.emit_store(x, one)?;
            }
            if mode == 19 {
                b.emit_live_range_start(x)?;
            }
            b.emit_branch(join, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(join));
            if mode == 18 {
                b.emit_load_as(Some(i), x)?;
            }
            b.emit_return_value(Some(one))?;
        } else if matches!(mode, 20..=25 | 28) {
            let x = x.unwrap();
            let head = b.emit_block()?;
            let body = b.emit_block()?;
            let latch = b.emit_block()?;
            let exit = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_loop(head, exit, latch, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(head));
            b.emit_if_else(flag, body, exit, body)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            if mode == 20 {
                b.emit_load_as(Some(i), x)?;
            }
            if mode == 21 {
                b.emit_store(x, zero)?;
            }
            if mode == 22 {
                b.emit_live_range_start(x)?;
            }
            if mode == 23 {
                let y = b.emit_var(i, None)?;
                b.emit_load_as(Some(i), y)?;
            }
            if mode == 28 {
                let inner = b.emit_block()?;
                let cont = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(body));
                b.emit_loop(inner, latch, cont, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(inner));
                b.emit_if_else(flag, cont, latch, cont)?;
                b.set_insert_location(InsertLocation::AtEnd(cont));
                b.emit_load_as(Some(i), x)?;
                b.emit_branch(inner, &[])?;
            } else {
                b.emit_branch(latch, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(latch));
            b.emit_branch(head, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(exit));
            if mode == 24 {
                b.emit_load_as(Some(i), x)?;
            }
            let result = if mode == 25 {
                b.emit_load_as(Some(i), x)?
            } else {
                one
            };
            b.emit_return_value(Some(result))?;
        } else {
            let x = x.unwrap();
            let mut result = one;
            if mode == 3 {
                b.emit_store(x, one)?;
            }
            if (4..=7).contains(&mode) {
                let val = b.emit_load_as(Some(i), x)?;
                if mode == 5 {
                    b.emit_store(x, zero)?;
                }
                if mode == 6 {
                    result = val;
                }
                if mode == 7 {
                    result = b.emit_inst(IrOp::IntCast, Some(i), &[Some(val)])?;
                }
            }
            if mode == 8 {
                b.emit_call(Some(i), helper, &[Some(x), Some(x)])?;
            }
            if mode == 9 {
                let address = b.emit_get_address(Some(ptr), x)?;
                b.emit_load_as(Some(i), address)?;
            }
            if aggregate {
                let field = b.emit_field_address(x, key)?;
                let address = b.emit_element_address(field, zero)?;
                let val = b.emit_load_as(Some(i), address)?;
                if mode == 11 {
                    result = val;
                }
                if mode == 13 {
                    b.emit_live_range_start(x)?;
                    b.emit_load_as(Some(i), address)?;
                }
            }
            if matches!(mode, 12 | 26 | 27) {
                let y = if mode == 27 {
                    Some(b.emit_var(i, None)?)
                } else {
                    None
                };
                b.emit_load_as(Some(i), x)?;
                b.emit_store(x, one)?;
                b.emit_live_range_start(x)?;
                b.emit_load_as(Some(i), x)?;
                if let Some(y) = y {
                    b.emit_live_range_start(y)?;
                    b.emit_load_as(Some(i), y)?;
                }
            }
            if mode == 14 {
                b.emit_load_as(Some(i), x)?;
                b.emit_live_range_end(x)?;
            }
            if mode == 29 {
                result = x;
            }
            if mode == 33 {
                b.emit_load_as(Some(i), x)?;
                let void = b.get_type(IrOp::VoidType, &[])?;
                b.emit_inst(IrOp::LiveRangeEnd, Some(void), &[None])?;
            }
            if mode == 31 || mode == 32 {
                b.emit_load_as(Some(i), x)?;
                result = b.emit_inst(
                    if mode == 31 {
                        IrOp::Load
                    } else {
                        IrOp::IntCast
                    },
                    Some(i),
                    &[None],
                )?;
            }
            b.emit_return_value(Some(result))?;
        }
        add_variable_range_starts(&mut m, if mode == 0 { Disabled } else { Enabled })?;
        if mode == 26 {
            add_variable_range_starts(&mut m, Enabled)?;
        }
        add_range_ends(&mut m, if mode <= 1 { Disabled } else { Enabled })?;
        writeln!(output, "case {mode}").unwrap();
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-liveness")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}
#[test]
fn liveness_direct_back_edge_visits_start_prefix_once() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_liveness::{LivenessMode, add_range_ends},
    };
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let i = b.get_type(IrOp::IntType, &[])?;
    let f = b.create_func()?;
    let sig = b.get_func_type(i, &[], None)?;
    b.set_full_type(f, sig)?;
    b.set_insert_location(InsertLocation::AtEnd(f));
    let entry = b.emit_block()?;
    let local = b.emit_var(i, None)?;
    let body = b.emit_block()?;
    b.set_insert_location(InsertLocation::AtEnd(entry));
    b.emit_branch(body, &[])?;
    b.set_insert_location(InsertLocation::AtEnd(body));
    b.emit_live_range_start(local)?;
    let load = b.emit_load(local)?;
    let back = b.emit_branch(body, &[])?;
    add_range_ends(&mut m, LivenessMode::Enabled)?;
    let end = m.require(m.require(load)?.next().unwrap())?;
    assert_eq!(end.op(), IrOp::LiveRangeEnd);
    assert_eq!(end.required_operand(0)?, local);
    assert_eq!(end.next(), Some(back));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_non_uniform_index() -> Result<(), crate::ir::IrError> {
    use crate::{ir::IrBuilder, ir_float_non_uniform_resource_index::*};
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for spirv in 0..=1 {
        for mode in 0..47 {
            let stage = if spirv == 1 {
                NonUniformResourceIndexFloatMode::Spirv
            } else {
                NonUniformResourceIndexFloatMode::Textual
            };
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let u = b.get_type(IrOp::UIntType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let two = b.get_default_int_value(2)?;
            let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
            let mut args = [
                i,
                shape,
                zero,
                zero,
                zero,
                one,
                zero,
                b.get_int_value(u, 1)?,
                zero,
            ]
            .map(Some);
            let combined = b.get_type(IrOp::TextureType, &args)?;
            args[7] = Some(b.get_int_value(u, 0)?);
            let tex = b.get_type(IrOp::TextureType, &args)?;
            let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
            let vec = b.get_vector_type(u, 2)?;
            let arr = b.get_array_type(sampler, Some(two), None)?;
            let ptr = b.get_type(IrOp::PtrType, &[Some(sampler)])?;
            let resources = b.create_global_param(Some(arr))?;
            let other = b.create_global_param(Some(arr))?;
            let storage = b.create_global_var(arr, None)?;
            let texture = b.create_global_param(Some(tex))?;
            let state = b.create_global_param(Some(sampler))?;
            let address = b.create_global_var(sampler, None)?;
            let key = b.create_struct_key()?;
            let images = if mode == 45 {
                let array = b.get_array_type(tex, Some(two), None)?;
                Some(b.create_global_param(Some(array))?)
            } else {
                None
            };
            if mode == 46 {
                let generic = b.emit_generic()?;
                b.set_insert_location(InsertLocation::AtEnd(generic));
                b.emit_block()?;
            }
            let f = b.create_func()?;
            if mode == 46 {
                b.emit_return_value(Some(f))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            let index = b.emit_param(Some(i))?;
            macro_rules! raw{($ty:expr,$op:expr,$($arg:expr),+)=>{{let ty=$ty;let args=[$($arg),+].map(Some);b.emit_inst($op,Some(ty),&args)?}};}
            macro_rules! mark {
                ($value:expr) => {{
                    let input = $value;
                    b.emit_non_uniform_resource_index_inst(input)?
                }};
            }
            macro_rules! get {
                ($value:expr) => {
                    raw!(sampler, IrOp::GetElement, resources, $value)
                };
            }
            let mut single = None;
            let mut unaffected = None;
            let result = match mode {
                0 | 46 => get!(mark!(index)),
                1 => {
                    let v = mark!(index);
                    let elem = b.emit_element_address_as(ptr, storage, v)?;
                    b.emit_load_as(Some(sampler), elem)?
                }
                2 => mark!(state),
                3 => {
                    let v = mark!(mark!(index));
                    single = Some(v);
                    get!(v)
                }
                4 => get!(raw!(u, IrOp::IntCast, mark!(index))),
                5 => raw!(vec, IrOp::CastDescriptorHandleToUInt2, mark!(state)),
                6 => raw!(u, IrOp::Swizzle, mark!(b.get_poison(vec)?), zero),
                7 | 8 => {
                    let t = if mode == 7 { mark!(texture) } else { texture };
                    let s = if mode == 8 { mark!(state) } else { state };
                    b.emit_make_combined_texture_sampler(combined, t, s)?
                }
                9 | 10 => {
                    let pair = b.emit_make_combined_texture_sampler(combined, texture, state)?;
                    if mode == 9 {
                        raw!(tex, IrOp::CombinedTextureSamplerGetTexture, mark!(pair))
                    } else {
                        raw!(sampler, IrOp::CombinedTextureSamplerGetSampler, mark!(pair))
                    }
                }
                11 => raw!(
                    b.get_type(IrOp::PtrType, &[Some(i)])?,
                    IrOp::ImageTexelPointer,
                    mark!(texture),
                    index,
                    zero
                ),
                12 => {
                    let marked = mark!(address);
                    b.emit_load_as(Some(sampler), marked)?
                }
                13 => raw!(ptr, IrOp::GetLegalizedSPIRVGlobalParamAddr, mark!(state)),
                14 => raw!(sampler, IrOp::GetElement, mark!(resources), index),
                15 => raw!(ptr, IrOp::GetElementPtr, mark!(storage), index),
                16 => raw!(i, IrOp::Select, b.get_bool_value(true)?, mark!(index), one),
                17 => {
                    let shared = mark!(index);
                    get!(b.emit_add(i, shared, shared)?)
                }
                18 => {
                    mark!(index);
                    one
                }
                19..=30 => {
                    let ops = [
                        IrOp::Add,
                        IrOp::Sub,
                        IrOp::Mul,
                        IrOp::Div,
                        IrOp::IRem,
                        IrOp::Lsh,
                        IrOp::Rsh,
                        IrOp::BitAnd,
                        IrOp::BitOr,
                        IrOp::BitXor,
                        IrOp::BitNot,
                        IrOp::Neg,
                    ];
                    let op = ops[mode - 19];
                    let v = mark!(index);
                    let arithmetic = if mode >= 29 {
                        raw!(i, op, v)
                    } else {
                        raw!(i, op, v, one)
                    };
                    get!(arithmetic)
                }
                31 => {
                    b.add_spirv_non_uniform_resource_decoration(resources)?;
                    let first = get!(zero);
                    unaffected = Some(raw!(sampler, IrOp::GetElement, other, zero));
                    first
                }
                32..=34 => {
                    let elem = b.emit_element_address_as(ptr, storage, index)?;
                    b.add_spirv_non_uniform_resource_decoration(match mode {
                        32 => storage,
                        33 => index,
                        _ => elem,
                    })?;
                    b.emit_load_as(Some(sampler), elem)?
                }
                35 | 36 => {
                    b.add_spirv_non_uniform_resource_decoration(resources)?;
                    if mode == 35 {
                        raw!(ptr, IrOp::FieldAddress, resources, key)
                    } else {
                        raw!(sampler, IrOp::FieldExtract, resources, key)
                    }
                }
                37 => {
                    b.add_spirv_non_uniform_resource_decoration(texture)?;
                    raw!(i, IrOp::ImageSubscript, texture, index, zero)
                }
                38 => {
                    b.add_spirv_non_uniform_resource_decoration(index)?;
                    raw!(ptr, IrOp::RWStructuredBufferGetElementPtr, storage, index)
                }
                39 => mark!(b.emit_load_as(Some(sampler), address)?),
                40 => {
                    let shared = mark!(index);
                    get!(shared);
                    get!(b.emit_add(i, shared, one)?)
                }
                41 => {
                    let elem = b.emit_element_address_as(ptr, storage, index)?;
                    mark!(b.emit_load_as(Some(sampler), elem)?)
                }
                42 => {
                    let v = mark!(texture);
                    b.emit_make_combined_texture_sampler(combined, v, None)?
                }
                43 => {
                    let v = mark!(state);
                    b.emit_make_combined_texture_sampler(combined, None, v)?
                }
                44 => {
                    let v = mark!(texture);
                    b.emit_make_combined_texture_sampler(None, v, state)?;
                    one
                }
                45 => {
                    let selected = raw!(tex, IrOp::GetElement, images.unwrap(), mark!(index));
                    let legal = raw!(
                        b.get_type(IrOp::PtrType, &[Some(tex)])?,
                        IrOp::GetLegalizedSPIRVGlobalParamAddr,
                        selected
                    );
                    raw!(
                        b.get_type(IrOp::PtrType, &[Some(i)])?,
                        IrOp::ImageTexelPointer,
                        legal,
                        index,
                        zero
                    )
                }
                _ => unreachable!(),
            };
            let sig = b.get_func_type(b.module().data_type(result)?, &[i], None)?;
            b.set_full_type(f, sig)?;
            b.emit_return_value(Some(result))?;
            if let Some(marker) = single {
                process_non_uniform_resource_index(&mut m, marker, stage)?;
            } else {
                float_non_uniform_resource_index(&mut m, stage)?;
            }
            for phase in 0..=spirv {
                if phase == 1 {
                    propagate_non_uniform_decorations(&mut m)?;
                }
                write!(output, "case {spirv} {mode} {phase} ").unwrap();
                for id in [
                    zero, index, resources, other, storage, texture, state, address,
                ]
                .map(Some)
                .into_iter()
                .chain([unaffected])
                {
                    let marked = match id {
                        Some(id) => m
                            .find_decoration(id, IrOp::SPIRVNonUniformResourceDecoration)?
                            .is_some(),
                        None => false,
                    };
                    if id == Some(zero) || id == unaffected {
                        assert!(!marked);
                    }
                    output.push(if marked { b'1' } else { b'0' });
                }
                output.push(b'\n');
                show_function(&m, f, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-non-uniform-index")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_simplify_for_emit() -> Result<(), crate::ir::IrError> {
    use crate::{
        capability::CapabilitySet, ir::IrBuilder, ir_simplify_for_emit::simplify_for_emit,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    for mode in 0..53 {
        let format = match mode {
            41 | 42 => t::SPIRV,
            _ if mode % 2 == 1 => t::CUDA_SOURCE,
            _ => t::CPP_SOURCE,
        };
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let arr = b.get_array_type(i, Some(two), None)?;
        let vec = b.get_vector_type(i, 2)?;
        let small = b.get_vector_type(i, 1)?;
        let mat = b.get_type(IrOp::MatrixType, &[i, two, two, zero].map(Some))?;
        let record = b.create_struct_type()?;
        let key = b.create_struct_key()?;
        let second = b.create_struct_key()?;
        if mode == 46 {
            b.set_insert_location(InsertLocation::AtEnd(record));
            b.emit_inst(IrOp::StructField, None, &[None, Some(i)])?;
            b.set_insert_location(InsertLocation::AtEnd(root));
        } else {
            b.create_struct_field(Some(record), key, i)?;
        }
        b.create_struct_field(Some(record), second, if mode == 4 { arr } else { i })?;
        let helper = b.create_func()?;
        let sig = b.get_func_type(i, &[small, vec], None)?;
        b.set_full_type(helper, sig)?;
        if mode != 40 {
            b.add_target_intrinsic_decoration(
                helper,
                &CapabilitySet::default(),
                b"intrinsic",
                None,
            )?;
        }
        let observer = if mode >= 44 && mode <= 48 && mode != 46 {
            let callee = b.create_func()?;
            let pointer = b.get_type(IrOp::PtrType, &[Some(i)])?;
            let sig = b.get_func_type(i, &[pointer], None)?;
            b.set_full_type(callee, sig)?;
            if mode == 45 || mode == 48 {
                b.add_decoration(callee, IrOp::ReadNoneDecoration, &[])?;
            }
            Some(callee)
        } else {
            None
        };
        let external = if mode == 47 || mode == 48 {
            Some(b.create_global_var(i, None)?)
        } else {
            None
        };
        let image = if mode >= 50 {
            let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
            let args = [
                i,
                shape,
                zero,
                zero,
                zero,
                one,
                zero,
                b.get_int_value(u, 0)?,
                zero,
            ]
            .map(Some);
            let tex = b.get_type(IrOp::TextureType, &args)?;
            Some((
                b.create_global_param(Some(tex))?,
                b.get_array_type(tex, Some(two), None)?,
            ))
        } else {
            None
        };
        let global = if mode == 43 {
            let input = b.create_global_param(Some(vec))?;
            Some(b.emit_add(vec, input, one)?)
        } else {
            None
        };
        if mode == 17 {
            let g = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(g));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        if mode == 17 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let p = b.emit_param(Some(i))?;
        let mut value = one;
        if mode <= 5 || mode == 17 || mode == 46 {
            let structure = matches!(mode, 0 | 4 | 5 | 46);
            let ty = if structure { record } else { arr };
            let local = b.emit_var(ty, None)?;
            b.emit_add(i, p, one)?;
            let extra = if mode == 4 {
                b.emit_make_array_from_element(arr, p)?
            } else {
                one
            };
            let values = [Some(p), Some(extra)];
            let init = if structure {
                b.emit_make_struct(Some(ty), &values)?
            } else if mode == 2 {
                b.emit_make_array_from_element(ty, p)?
            } else {
                b.emit_make_array(Some(ty), &values)?
            };
            b.emit_store(local, init)?;
            if mode == 3 {
                let another = b.emit_var(arr, None)?;
                b.emit_store(another, init)?;
            }
            if mode == 5 {
                value = init;
            }
        } else if mode == 49 {
            value = b.emit_load_as(Some(i), None)?;
        } else if let Some((image, tex_array)) = image {
            let ty = if mode == 52 { i } else { tex_array };
            let local = b.emit_var(ty, None)?;
            value = b.emit_load_as(Some(ty), local)?;
            let void = b.get_type(IrOp::VoidType, &[])?;
            if mode == 50 {
                b.emit_inst(IrOp::ImageStore, Some(void), &[image, zero, one].map(Some))?;
            } else {
                b.emit_inst(IrOp::MetalTextureFence, Some(void), &[Some(image)])?;
            }
        } else if let Some(observer) = observer {
            let arg = b.emit_var(i, None)?;
            let read = b.emit_load_as(Some(i), external.unwrap_or(arg))?;
            b.emit_call(Some(i), observer, &[Some(arg)])?;
            value = b.emit_add(i, read, p)?;
        } else if mode <= 12 {
            let x = b.emit_var(i, None)?;
            let y = b.emit_var(i, None)?;
            b.emit_add(i, p, one)?;
            b.emit_store(x, p)?;
            let read = b.emit_load_as(Some(i), x)?;
            if mode == 7 || mode == 11 {
                b.emit_store(x, one)?;
            }
            if mode == 8 {
                b.emit_store(y, p)?;
            }
            if mode == 9 {
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                b.emit_branch(end, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
            }
            if mode == 11 || mode == 12 {
                b.emit_add(i, read, one)?;
            }
            if mode != 10 {
                value = b.emit_add(i, read, read)?;
            }
        } else if mode <= 16 {
            let obj = b.get_poison(if mode == 13 { arr } else { record })?;
            let v = if mode == 13 {
                b.emit_element_extract_as(Some(i), obj, one)?
            } else {
                b.emit_field_extract_as(i, obj, key)?
            };
            if mode == 15 {
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                b.emit_branch(end, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
            }
            if mode != 14 {
                b.emit_add(i, p, one)?;
            }
            if mode != 16 {
                value = b.emit_add(i, v, v)?;
            }
        } else if matches!(mode, 39 | 40 | 42) {
            let values = [b.get_poison(small)?, b.get_poison(vec)?];
            value = b.emit_call(Some(i), helper, &values.map(Some))?;
        } else if mode == 43 {
            value = global.unwrap();
        } else {
            let ops = [
                IrOp::Add,
                IrOp::Sub,
                IrOp::Mul,
                IrOp::Div,
                IrOp::IRem,
                IrOp::FRem,
                IrOp::And,
                IrOp::Or,
                IrOp::BitAnd,
                IrOp::BitOr,
                IrOp::BitXor,
                IrOp::Leq,
                IrOp::Less,
                IrOp::Geq,
                IrOp::Greater,
                IrOp::Eql,
                IrOp::Neq,
                IrOp::Lsh,
                IrOp::Rsh,
            ];
            let op = if mode <= 36 {
                ops[mode - 18]
            } else {
                IrOp::Add
            };
            let ty = if mode == 37 || mode == 38 { mat } else { vec };
            let left = b.get_poison(ty)?;
            let scalar = if mode == 35 || mode == 36 {
                b.get_int_value(u, 2)?
            } else {
                p
            };
            let operands = if mode % 2 == 1 {
                [left, scalar]
            } else {
                [scalar, left]
            };
            value = b.emit_inst(op, Some(ty), &operands.map(Some))?;
        }
        let sig = b.get_func_type(b.module().data_type(value)?, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.emit_return_value(Some(value))?;
        simplify_for_emit(&mut m, format)?;
        writeln!(output, "case {mode}").unwrap();
        if let Some(id) = global {
            show_function(&m, id, &sources, &mut output);
        }
        show_function(&m, f, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-simplify-for-emit")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_cuda_immutable_loads() -> Result<(), crate::ir::IrError> {
    use crate::{
        compiler_options::CompilerOptionSet,
        ir::IrBuilder,
        ir_cuda_immutable_load::lower_immutable_or_aligned_buffer_load_for_cuda,
        ir_layout::LayoutTarget,
        type_system_shared::{AccessQualifier, AddressSpace},
        type_text_util::compile_target,
    };
    use std::io::Write as _;
    let mut output = Vec::new();
    let sources = SourceManager::default();
    let target = LayoutTarget::new(compile_target::CUDA_SOURCE, &CompilerOptionSet::default());
    for mode in 0..56 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let two = b.get_default_int_value(2)?;
        let three = b.get_default_int_value(3)?;
        let four = b.get_default_int_value(4)?;
        let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
        let scalar = [
            IrOp::FloatType,
            IrOp::HalfType,
            IrOp::DoubleType,
            IrOp::Int8Type,
            IrOp::Int16Type,
            IrOp::IntType,
            IrOp::Int64Type,
            IrOp::IntPtrType,
            IrOp::UInt8Type,
            IrOp::UInt16Type,
            IrOp::UIntType,
            IrOp::UInt64Type,
            IrOp::UIntPtrType,
            IrOp::BoolType,
            IrOp::CharType,
        ];
        let ty = match mode {
            0..=14 => b.get_type(scalar[mode], &[])?,
            15 => b.get_vector_type(i, 1)?,
            16 => {
                let double = b.get_type(IrOp::DoubleType, &[])?;
                b.get_vector_type(double, 2)?
            }
            17 | 38 | 41 | 48 => b.get_vector_type(i, 3)?,
            18 => b.get_vector_type(i, 4)?,
            19 => {
                let half = b.get_type(IrOp::HalfType, &[])?;
                b.get_vector_type(half, 4)?
            }
            20 | 21 => {
                let layout = b.get_default_int_value(if mode == 20 { 1 } else { 2 })?;
                b.get_type(IrOp::MatrixType, &[i, two, three, layout].map(Some))?
            }
            22 => {
                let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
                b.get_pointer_type(
                    IrOp::PtrType,
                    i,
                    AccessQualifier::ReadWrite,
                    AddressSpace::UserPointer,
                    Some(layout),
                )?
            }
            23 => b.get_array_type(i, Some(two), None)?,
            24 | 26 | 43 | 44 => {
                let record = b.create_struct_type()?;
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(record), key, i)?;
                let child = if mode == 26 {
                    sampler
                } else {
                    b.get_vector_type(i, 3)?
                };
                let key = b.create_struct_key()?;
                b.create_struct_field(Some(record), key, child)?;
                record
            }
            25 | 39 | 42 => sampler,
            27 => b.get_array_type(sampler, Some(two), None)?,
            28..=36 => b.get_array_type(i, Some(if mode == 33 { three } else { four }), None)?,
            49 | 50 => {
                let record = b.create_struct_type()?;
                let first = b.create_struct_key()?;
                let wide = b.get_vector_type(i, 3)?;
                b.create_struct_field(Some(record), first, wide)?;
                let key = if mode == 49 {
                    None
                } else {
                    Some(b.create_struct_key()?)
                };
                b.set_insert_location(InsertLocation::AtEnd(record));
                b.emit_inst(
                    IrOp::StructField,
                    None,
                    &[key, if mode == 50 { None } else { Some(i) }],
                )?;
                b.set_insert_location(InsertLocation::AtEnd(root));
                record
            }
            51 => b.get_type(IrOp::ArrayType, &[None, Some(two)])?,
            _ => i,
        };
        let aligned = (28..=36).contains(&mode);
        let access = if mode == 46 {
            AccessQualifier::Read
        } else if matches!(mode, 45 | 47 | 55) || aligned && !matches!(mode, 29 | 35) {
            AccessQualifier::ReadWrite
        } else {
            AccessQualifier::Immutable
        };
        let space = match mode {
            34 => AddressSpace::Generic,
            47 => AddressSpace::Input,
            _ => AddressSpace::UserPointer,
        };
        let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
        let ptr = b.get_pointer_type(IrOp::PtrType, ty, access, space, Some(layout))?;
        let mut source = b.create_global_param(Some(ptr))?;
        if (40..=44).contains(&mode) {
            let op = match mode {
                43 => IrOp::ConstantBufferType,
                44 => IrOp::ParameterBlockType,
                _ => IrOp::HLSLStructuredBufferType,
            };
            let buffer = b.get_type(op, &[Some(ty)])?;
            source = b.create_global_param(Some(buffer))?;
        }
        let key = if mode == 52 || mode == 53 {
            let record = b.create_struct_type()?;
            let key = b.create_struct_key()?;
            b.create_struct_field(Some(record), key, if mode == 52 { i } else { ptr })?;
            let group = b.get_type(IrOp::ConstantBufferType, &[Some(record)])?;
            source = b.create_global_param(Some(group))?;
            Some(key)
        } else {
            None
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        b.emit_block()?;
        if let Some(key) = key {
            let pointer = b.get_type(IrOp::PtrType, &[Some(if mode == 52 { i } else { ptr })])?;
            let field = b.emit_field_address_as(pointer, source, key)?;
            source = if mode == 52 {
                b.emit_bit_cast(ptr, field)?
            } else {
                b.emit_load_as(Some(ptr), field)?
            };
        }
        let value = if mode == 54 {
            b.emit_load_as(None, source)?
        } else if mode == 55 {
            let item = b.emit_load_as(None, source)?;
            b.emit_store(source, item)?;
            b.emit_load_as(Some(ty), source)?
        } else if aligned {
            let align = b.get_default_int_value(match mode {
                31 => 4,
                32 => 32,
                _ => 16,
            })?;
            if mode == 30 || mode == 36 {
                let data = b.get_poison(ty)?;
                b.emit_store_with_alignment(source, data, Some(align))?;
            }
            if mode == 35 || mode == 36 {
                b.emit_load_with_alignment(Some(ty), source, Some(align))?;
            }
            if mode == 36 {
                let eight = b.get_default_int_value(8)?;
                b.emit_load_with_alignment(Some(ty), source, Some(eight))?;
            }
            b.emit_load_with_alignment(Some(ty), source, Some(align))?
        } else if (37..=39).contains(&mode) {
            b.emit_inst(IrOp::CUDALDG, Some(ty), &[Some(source)])?
        } else if (40..=42).contains(&mode) {
            b.emit_inst(
                IrOp::StructuredBufferLoad,
                Some(ty),
                &[Some(source), Some(two)],
            )?
        } else {
            if mode == 48 {
                b.emit_load_as(Some(ty), source)?;
            }
            b.emit_load_as(Some(ty), source)?
        };
        b.emit_return_value(Some(value))?;
        lower_immutable_or_aligned_buffer_load_for_cuda(&mut m, target)?;
        writeln!(output, "case {mode}").unwrap();
        for id in m.children(root)? {
            if matches!(m.require(id)?.op(), IrOp::Func | IrOp::StructType) {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-cuda-loads")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_structured_regions() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_restructure::*,
    };
    use std::io::Write as _;
    struct Printer<'a> {
        m: &'a IrModule,
        tree: &'a RegionTree,
        seen: Vec<RegionId>,
        blocks: &'a [InstId],
        out: &'a mut Vec<u8>,
        flag: InstId,
        one: InstId,
    }
    impl Printer<'_> {
        fn number(&self, id: Option<RegionId>) -> i32 {
            id.map_or(-1, |id| {
                self.seen
                    .iter()
                    .position(|&r| r == id)
                    .map_or(-2, |p| p as i32)
            })
        }
        fn visit(&mut self, id: Option<RegionId>) -> Result<(), IrError> {
            let Some(id) = id else {
                self.out.extend_from_slice(b"-\n");
                return Ok(());
            };
            let r = self.tree.region(id);
            self.seen.push(id);
            let parent = self.number(r.parent);
            write!(self.out, "{} {parent} ", r.flavor() as i32).unwrap();
            for &other in &self.seen {
                self.out
                    .push(b'0' + u8::from(self.tree.is_descendent_of(id, other)));
            }
            self.out.push(b' ');
            for &block in self.blocks {
                self.out
                    .push(b'0' + u8::from(self.tree.is_descendent_of_block(id, block)));
            }
            self.out.push(b' ');
            match &r.kind {
                RegionKind::Simple {
                    block,
                    next_for_same_block,
                } => {
                    let n = self.blocks.iter().position(|v| v == block).unwrap();
                    let next = self.number(*next_for_same_block);
                    writeln!(self.out, "{n} {next}").unwrap();
                }
                RegionKind::If {
                    then_region,
                    else_region,
                    ..
                } => {
                    writeln!(
                        self.out,
                        "{}",
                        u8::from(r.condition(self.m)? == Some(self.flag))
                    )
                    .unwrap();
                    self.visit(*then_region)?;
                    self.visit(*else_region)?;
                }
                RegionKind::Loop { body, .. } => {
                    self.out.extend_from_slice(b"loop\n");
                    self.visit(*body)?;
                }
                RegionKind::Break { outer } | RegionKind::Continue { outer } => {
                    let n = self.number(Some(*outer));
                    writeln!(self.out, "{n}").unwrap();
                    return Ok(());
                }
                RegionKind::Switch {
                    cases,
                    default_case,
                    ..
                } => {
                    writeln!(
                        self.out,
                        "{} {}",
                        u8::from(r.condition(self.m)? == Some(self.one)),
                        cases.len()
                    )
                    .unwrap();
                    for (j, arm) in cases.iter().enumerate() {
                        self.out.push(b'0' + u8::from(*default_case == Some(j)));
                        for &v in &arm.values {
                            write!(
                                self.out,
                                " {}",
                                match v {
                                    Some(id) => self.m.int_value(id)?,
                                    None => -1,
                                }
                            )
                            .unwrap();
                        }
                        self.out.push(b'\n');
                        self.visit(arm.body)?;
                    }
                }
            }
            self.visit(r.next)
        }
    }
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"region.slang".to_vec()),
        b"switch\nbreak\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let loc = |offset| view.read().unwrap().range().loc_at(offset).unwrap();
    let mut output = Vec::new();
    for mode in 0..34 {
        for preserve in 0..=1 {
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let two = b.get_default_int_value(2)?;
            let flag = b.get_bool_value(true)?;
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            let mut blocks = Vec::new();
            if mode != 0 {
                for _ in 0..8 {
                    blocks.push(b.emit_block()?);
                }
                let [entry, a, c, d, inner, tail, merge, end]: [InstId; 8] =
                    blocks.as_slice().try_into().unwrap();
                b.set_inst_source_loc(end, loc(7))?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                match mode {
                    32 | 33 => {
                        let args = [
                            Some(one),
                            Some(end),
                            Some(end),
                            if mode == 32 { Some(zero) } else { None },
                            Some(a),
                            Some(two),
                        ];
                        b.emit_inst(IrOp::Switch, None, &args[..if mode == 32 { 6 } else { 5 }])?;
                    }
                    27 => {
                        b.emit_inst(IrOp::UnconditionalBranch, None, &[None])?;
                    }
                    28 | 29 => {
                        b.emit_inst(
                            IrOp::IfElse,
                            None,
                            &[
                                Some(flag),
                                Some(a),
                                if mode == 28 { Some(c) } else { None },
                                None,
                            ],
                        )?;
                    }
                    30 => {
                        b.emit_inst(IrOp::Loop, None, &[Some(a), None, Some(a)])?;
                    }
                    31 => {
                        b.emit_inst(IrOp::Switch, None, &[Some(one), None, None])?;
                    }
                    1 => {
                        b.emit_return_value(Some(one))?;
                    }
                    2 => {
                        b.emit_unreachable()?;
                    }
                    3 => {
                        b.emit_missing_return()?;
                    }
                    4 => {
                        b.emit_generic_asm(b"asm")?;
                    }
                    5 => {
                        b.emit_branch(end, &[])?;
                    }
                    6 | 7 => {
                        b.emit_if_else(flag, a, if mode == 6 { c } else { end }, end)?;
                        b.set_insert_location(InsertLocation::AtEnd(a));
                        b.emit_branch(end, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(c));
                        b.emit_return_value(Some(zero))?;
                    }
                    8 => {
                        b.emit_branch(entry, &[])?;
                    }
                    9..=13 => {
                        b.emit_loop(a, end, tail, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(a));
                        match mode {
                            9 => b.emit_branch(a, &[])?,
                            10 => b.emit_if_else(flag, c, end, c)?,
                            _ => b.emit_loop(c, merge, c, &[])?,
                        };
                        b.set_insert_location(InsertLocation::AtEnd(c));
                        if mode == 10 {
                            b.emit_branch(tail, &[])?;
                        } else {
                            b.emit_if_else(flag, d, merge, d)?;
                        }
                        b.set_insert_location(InsertLocation::AtEnd(d));
                        b.emit_branch(
                            match mode {
                                11 => c,
                                12 => end,
                                _ => a,
                            },
                            &[],
                        )?;
                        b.set_insert_location(InsertLocation::AtEnd(merge));
                        b.emit_branch(tail, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(tail));
                        b.emit_branch(a, &[])?;
                    }
                    _ => {
                        let cases = [two, d, zero, a, one, a].map(Some);
                        let default = match mode {
                            14 => end,
                            15 => a,
                            _ => c,
                        };
                        let sw = b.emit_switch(
                            one,
                            end,
                            default,
                            if mode == 16 { &[] } else { &cases },
                        )?;
                        b.set_inst_source_loc(sw, loc(0))?;
                        b.set_insert_location(InsertLocation::AtEnd(a));
                        match mode {
                            20 | 25 => {
                                b.emit_if_else(flag, inner, end, inner)?;
                            }
                            21 => {
                                b.emit_loop(inner, c, inner, &[])?;
                            }
                            22 | 26 => {
                                let nested =
                                    b.emit_switch(one, c, c, &[Some(zero), Some(inner)])?;
                                b.set_inst_source_loc(nested, loc(0))?;
                            }
                            23 => {
                                b.emit_return_value(Some(one))?;
                            }
                            _ => {
                                b.emit_branch(
                                    match mode {
                                        17 => end,
                                        18 => d,
                                        _ => c,
                                    },
                                    &[],
                                )?;
                            }
                        }
                        b.set_insert_location(InsertLocation::AtEnd(inner));
                        b.emit_branch(if mode == 25 { tail } else { c }, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(tail));
                        b.emit_branch(c, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(c));
                        b.emit_branch(if matches!(mode, 19 | 24 | 26) { d } else { end }, &[])?;
                        b.set_insert_location(InsertLocation::AtEnd(d));
                        b.emit_branch(end, &[])?;
                    }
                }
                for &block in &blocks {
                    if b.module().block_terminator(block)?.is_none() {
                        b.set_insert_location(InsertLocation::AtEnd(block));
                        b.emit_return_value(Some(one))?;
                    }
                }
            }
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let tree = generate_region_tree_for_func(
                &m,
                f,
                if mode == 24 { None } else { Some(&mut sink) },
                preserve == 1,
            )?;
            writeln!(output, "case {mode} {preserve} {}", sink.error_count()).unwrap();
            output.extend_from_slice(sink.output());
            let mut printer = Printer {
                m: &m,
                tree: &tree,
                seen: Vec::new(),
                blocks: &blocks,
                out: &mut output,
                flag,
                one,
            };
            printer.visit(tree.root)?;
            for block in &blocks {
                let n = printer.number(tree.map_block_to_region.get(block).copied());
                write!(printer.out, "{n} ").unwrap();
            }
            output.push(b'\n');
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-region-tree")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_region_scoping() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        ir::IrBuilder, ir_restructure::generate_region_tree_for_func,
        ir_restructure_scoping::fix_value_scoping,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..26 {
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let two = b.get_default_int_value(2)?;
        let flag = b.get_bool_value(true)?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
        let array = b.get_array_type(i, Some(two), None)?;
        let global = b.create_global_var(array, None)?;
        let types = [
            IrOp::BoolType,
            IrOp::IntType,
            IrOp::UIntType,
            IrOp::UInt64Type,
            IrOp::HalfType,
            IrOp::FloatType,
            IrOp::DoubleType,
            IrOp::Int64Type,
        ];
        let ty = if mode < 8 {
            b.get_type(types[mode], &[])?
        } else if mode == 8 {
            array
        } else if mode == 23 {
            b.get_attributed_type(i, &[])?
        } else if mode == 24 {
            let rate = b.get_type(IrOp::ConstExprRate, &[])?;
            b.get_rate_qualified_type(rate, i)?
        } else {
            i
        };
        let f = b.create_func()?;
        let sig = b.get_func_type(ty, &[i], None)?;
        b.set_full_type(f, sig)?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let p = b.emit_param(Some(i))?;
        let a = b.emit_block()?;
        let c = b.emit_block()?;
        let inner = b.emit_block()?;
        let bail = b.emit_block()?;
        let middle = b.emit_block()?;
        let end = b.emit_block()?;
        let dead = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        if mode == 18 || mode == 19 {
            b.emit_switch(p, end, c, &[one, a, two, c].map(Some))?;
        } else {
            b.emit_if_else(flag, a, c, end)?;
        }
        b.set_insert_location(InsertLocation::AtEnd(c));
        b.emit_unreachable()?;
        b.set_insert_location(InsertLocation::AtEnd(a));
        if mode == 11 {
            b.emit_if_else(flag, inner, bail, middle)?;
            b.set_insert_location(InsertLocation::AtEnd(inner));
        }
        let value = match mode {
            9 => {
                let v = b.emit_var(i, None)?;
                b.emit_store(v, p)?;
                v
            }
            12..=16 => {
                let index = if mode == 12 {
                    p
                } else {
                    b.emit_add(i, p, one)?
                };
                let v = b.emit_element_address_as(ptr, global, index)?;
                if mode == 14 {
                    b.emit_get_offset_ptr(v, one)?
                } else {
                    v
                }
            }
            20 => p,
            21 => b.emit_add(i, one, two)?,
            22 => b.emit_add(i, p, one)?,
            25 => {
                let n = b.emit_add(i, p, one)?;
                let v = b.emit_element_address_as(ptr, global, n)?;
                b.module_mut().set_operand(v, 0, None)?;
                v
            }
            _ => b.emit_load_from_uninitialized_memory(ty)?,
        };
        if mode == 11 {
            b.emit_branch(middle, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(middle));
            b.emit_add(i, value, p)?;
            b.emit_branch(end, &[])?;
        } else if mode == 17 {
            b.emit_return_value(Some(value))?;
        } else {
            b.emit_branch(end, &[])?;
        }
        b.set_insert_location(InsertLocation::AtEnd(end));
        match mode {
            9 | 25 | 12..=16 => {
                if mode == 16 {
                    b.emit_store(value, p)?;
                }
                let r = b.emit_load_as(Some(i), value)?;
                b.emit_return_value(Some(r))?;
            }
            10 => {
                let sum = b.emit_add(i, value, value)?;
                b.emit_return_value(Some(sum))?;
            }
            17 => {
                b.emit_unreachable()?;
            }
            _ => {
                b.emit_return_value(Some(value))?;
            }
        }
        b.set_insert_location(InsertLocation::AtEnd(dead));
        let r = if mode == 17 { value } else { b.get_poison(ty)? };
        b.emit_return_value(Some(r))?;
        for block in [inner, bail, middle] {
            if b.module().block_terminator(block)?.is_none() {
                b.set_insert_location(InsertLocation::AtEnd(block));
                b.emit_unreachable()?;
            }
        }
        let tree = generate_region_tree_for_func(&m, f, None, mode != 19)?;
        writeln!(output, "case {mode}").unwrap();
        fix_value_scoping(&mut m, &tree, |m, id| {
            let op = m.require(id).unwrap().op();
            let folded = matches!(op, IrOp::GetElementPtr | IrOp::GetOffsetPtr)
                || op == IrOp::Add
                    && (mode == 21
                        || mode == 22
                        || mode == 15 && m.uses(id).unwrap().nth(1).is_none());
            if matches!(op, IrOp::Add | IrOp::GetElementPtr | IrOp::GetOffsetPtr) {
                writeln!(output, "fold {} {}", op.raw(), u8::from(folded)).unwrap();
            }
            folded
        })?;
        for id in m.children(root)? {
            if id == f || m.require(id)?.op() == IrOp::Add {
                show_function(&m, id, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-region-scoping")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_source_writer() {
    use crate::{
        emit_source_writer::{LineDirectiveMode, NameLoc, SourceWriter, StringSliceLoc},
        source_map::SourceMap,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"dir\\a.slang".to_vec()),
        b"0123456789\n1\n2\n3\n4\n5\n6\n7\n8\n9\n",
    );
    let view = sources.create_source_view(file, None, SourceLoc::default());
    let range = view.read().unwrap().range();
    let at = |offset| range.loc_at(offset).unwrap();
    view.write()
        .unwrap()
        .add_line_directive(at(27), b"remap.slang", 47);
    let second = sources
        .create_source_file_with_string(PathInfo::from_string(b"inc.slang".to_vec()), b"012345\n");
    let other = sources
        .create_source_view(second, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let counted = |path: &[u8]| {
        let f =
            sources.create_source_file_with_string(PathInfo::from_string(path.to_vec()), b"test");
        sources
            .create_source_view(f, None, SourceLoc::default())
            .read()
            .unwrap()
            .range()
            .begin
    };
    let left = counted(b"same\0A");
    let right = counted(b"same\0B");
    let imported =
        sources.create_source_file_with_string(PathInfo::from_string(b"imported".to_vec()), b"x");
    let mut origin = SourceMap::default();
    let index = origin.source_file_index(b"mapped.slang");
    origin.add_entry(crate::source_map::Entry {
        source_file_index: index as isize,
        source_line: 1234567890123455i64 as isize,
        ..Default::default()
    });
    imported.write().unwrap().set_source_map(
        Some(std::sync::Arc::new(origin)),
        crate::source_loc::SourceMapKind::Normal,
    );
    let mapped_loc = sources
        .create_source_view(imported, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let name = NamePool::default().intern(b"name");
    let mut output = Vec::new();
    let print = |output: &mut Vec<u8>, text: &[u8]| {
        write!(output, "{} ", text.len()).unwrap();
        output.extend_from_slice(text);
        output.push(b'\n');
    };
    for mode in [
        LineDirectiveMode::Default,
        LineDirectiveMode::None,
        LineDirectiveMode::Standard,
        LineDirectiveMode::Glsl,
        LineDirectiveMode::SourceMap,
    ] {
        for mapped in 0..=1 {
            let mut map = SourceMap::default();
            let mut w = SourceWriter::new(Some(&sources), mode, (mapped == 1).then_some(&mut map));
            writeln!(output, "case {} {mapped}", w.line_directive_mode() as u32).unwrap();
            w.indent();
            w.emit("\n\n");
            w.emit_raw_text(c"raw\r\n");
            w.advance_to_source_location(at(0));
            w.emit("");
            w.emit_name_at(NameLoc {
                name: Some(&name),
                loc: at(1),
            });
            w.emit_char(b'\n');
            w.indent();
            w.emit_slice_at(StringSliceLoc {
                name: b"word",
                loc: at(11),
            });
            w.emit("\n\nx\n");
            w.dedent();
            w.advance_to_source_location(at(23));
            w.emit("a");
            w.advance_to_source_location(at(23));
            w.emit("b\n");
            w.advance_to_source_location(SourceLoc::default());
            w.emit("c");
            w.advance_to_source_location(at(0));
            w.emit("é");
            w.advance_to_source_location(at(2));
            w.emit("d");
            w.advance_to_source_location(at(8));
            w.emit("e");
            w.advance_to_source_location(at(15));
            w.emit("f");
            w.advance_to_source_location(at(25));
            w.emit("g");
            w.advance_to_source_location(at(27));
            w.emit("h");
            w.emit_name_at(NameLoc {
                name: Some(&name),
                loc: other,
            });
            w.emit_name(Some(&name));
            w.emit_name(None);
            w.suppress_line_directive();
            w.advance_to_source_location(at(0));
            w.emit("a\u{1f600}");
            w.advance_to_source_location(at(1));
            w.emit("\r\n\n\r\n\x0e");
            w.advance_to_source_location(at(2));
            w.emit_char(b'r');
            w.resume_line_directive();
            w.advance_to_source_location(at(0));
            w.emit("z\n");
            w.emit_name_at(NameLoc {
                name: Some(&name),
                loc: left,
            });
            w.emit_name_at(NameLoc {
                name: Some(&name),
                loc: right,
            });
            w.emit_name_at(NameLoc {
                name: Some(&name),
                loc: mapped_loc,
            });
            w.emit_char(b'\n');
            w.dedent();
            w.dedent();
            let raw = b"a\0b\nc";
            w.emit(raw);
            w.emit_raw_text_span(raw);
            w.advance_to_source_location(other);
            w.emit("end\n");
            print(&mut output, &w.content_and_clear());
            w.advance_to_source_location(at(0));
            w.emit("resume");
            print(&mut output, w.content());
            w.clear_content();
            print(&mut output, w.content());
            if let Some(m) = w.source_map() {
                writeln!(output, "lines {}", m.generated_line_count()).unwrap();
                for i in 0..m.generated_line_count() {
                    for e in m.entries_for_line(i) {
                        write!(
                            output,
                            "{i} {} {} {} {} {} ",
                            e.generated_column,
                            e.source_file_index,
                            e.source_line,
                            e.source_column,
                            e.name_index
                        )
                        .unwrap();
                        print(
                            &mut output,
                            m.source_file_name(e.source_file_index as usize).unwrap(),
                        );
                    }
                }
            }
        }
    }
    let mut n = SourceWriter::new(None, LineDirectiveMode::None, None);
    n.emit_int32(i32::MIN);
    n.emit(",");
    n.emit_uint32(u32::MAX);
    n.emit(",");
    n.emit_int64(i64::MIN);
    n.emit(",");
    n.emit_uint64(u64::MAX);
    n.emit("\n");
    print(&mut output, &n.content_and_clear());
    let mut bits = 0x12349876u64;
    let mut number = |v| {
        n.emit_double(v);
        n.emit_char(b'\n');
    };
    for v in [
        0.0f64,
        -0.,
        1.,
        -0.25,
        0.1,
        1.0e-4,
        1.0e-5,
        10000.,
        65535.,
        65536.,
        1. / 65536.,
        1. / 131072.,
        1. / 262144.,
    ] {
        for delta in [u64::MAX, 0, 1] {
            number(f64::from_bits(v.to_bits().wrapping_add(delta)));
        }
    }
    for v in [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(0x7ff8000000000001),
        f64::from_bits(0xfff8000000000001),
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::MIN,
    ] {
        number(v);
    }
    for _ in 0..4096 {
        bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
        number(f64::from_bits(bits));
    }
    output.extend_from_slice(n.content());
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("source-writer")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let mut lines = native.stdout.split(|&c| c == b'\n');
    for (i, actual) in output.split(|&c| c == b'\n').enumerate() {
        let expected = lines.next().unwrap();
        assert_eq!(
            std::str::from_utf8(actual).unwrap(),
            std::str::from_utf8(expected).unwrap(),
            "writer line {i}"
        );
    }
    assert_eq!(lines.next(), None);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_obfuscated_locations() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::IrBuilder,
        ir_obfuscate_loc::obfuscate_module_locs,
        source_loc::{SourceMapKind, SourceViewRef},
    };
    use std::sync::Arc;
    let mut output = String::new();
    for mode in 0..12 {
        let core = SourceManager::default();
        let make = |sm: &SourceManager, path: &str, data: &[u8]| {
            let file = sm.create_source_file_with_string(
                PathInfo::from_string(path.as_bytes().to_vec()),
                data,
            );
            sm.create_source_view(file, None, SourceLoc::default())
        };
        let stdlib = make(&core, "core", b"abc\n");
        let user = SourceManager::new(Some(core.clone()), None);
        let sm = if mode == 10 { &core } else { &user };
        let a = make(
            sm,
            if mode == 6 { "dir/é.slang" } else { "a.slang" },
            b"\t\xc3\xa9xyz\n1\n2\n3\n4\n",
        );
        let second = make(sm, "inc.slang", b"foo\nbar\n");
        let a = if mode == 11 {
            let file = a.read().unwrap().file().clone();
            let alias = PathInfo::found(b"alias.slang".to_vec());
            let view = sm.create_source_view(file.clone(), Some(&alias), SourceLoc::default());
            let mut upstream = crate::source_map::SourceMap::default();
            let index = upstream.source_file_index(b"original.slang");
            upstream.add_entry(crate::source_map::Entry {
                source_file_index: index as isize,
                source_line: 65,
                source_column: 9,
                ..Default::default()
            });
            upstream.advance_to_line(5);
            file.write()
                .unwrap()
                .set_source_map(Some(Arc::new(upstream)), SourceMapKind::Normal);
            view
        } else {
            a
        };
        let loc = |v: &SourceViewRef, n| v.read().unwrap().range().loc_at(n).unwrap();
        if mode == 7 || mode == 8 {
            let x = loc(&a, 7);
            let y = loc(&a, 11);
            let z = loc(&second, 4);
            a.write().unwrap().add_line_directive(x, b"one.slang", 12);
            a.write().unwrap().add_line_directive(y, b"two.slang", 101);
            if mode == 8 {
                second
                    .write()
                    .unwrap()
                    .add_line_directive(z, b"three.slang", 41);
            }
        }
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let f = b.create_func()?;
        let marker = b.add_decoration(f, IrOp::KeepAliveDecoration, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(f));
        let block = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(block));
        let mut nodes = vec![root, f, block];
        let int = b.get_type(IrOp::IntType, &[])?;
        for _ in 0..if mode == 9 { 720 } else { 8 } {
            nodes.push(b.emit_var(int, None)?);
        }
        nodes.push(b.emit_return()?);
        m.set_source_loc(marker, loc(&a, 4))?;
        if mode == 1 {
            m.set_source_loc(root, loc(&a, 1))?;
        } else if mode == 2 {
            for &id in &nodes {
                m.set_source_loc(id, loc(&a, 3))?;
            }
        } else if mode >= 3 {
            let positions = [
                loc(&a, 15),
                loc(&a, 0),
                loc(&a, 3),
                loc(&a, 7),
                loc(&a, 9),
                loc(&a, 11),
                loc(&a, 13),
                loc(&a, 7),
                SourceLoc::default(),
                loc(&second, 4),
                loc(&second, 1),
                loc(&stdlib, 2),
            ];
            if mode == 9 {
                let many = make(sm, "large", &[b'x'; 800]);
                for (i, &id) in nodes.iter().enumerate() {
                    m.set_source_loc(id, loc(&many, i as u32))?;
                }
            } else {
                for (i, &id) in nodes.iter().enumerate() {
                    m.set_source_loc(
                        id,
                        if mode == 3 {
                            loc(&stdlib, (i % 4) as u32)
                        } else {
                            positions[if mode == 4 { i % 9 } else { i }]
                        },
                    )?;
                }
            }
        }
        obfuscate_module_locs(&mut m, sm)?;
        writeln!(
            output,
            "case {mode} {} {}",
            sm.next_range_start().raw(),
            m.require(marker)?.source_loc.raw()
        )
        .unwrap();
        for id in nodes {
            write!(output, "{} ", m.require(id)?.source_loc.raw()).unwrap();
        }
        output.push('\n');
        if let Some(map) = m.obfuscated_source_map() {
            let view = sm
                .find_source_view_recursively(m.require(root)?.source_loc)
                .unwrap();
            let v = view.read().unwrap();
            let file = v.file().read().unwrap();
            writeln!(
                output,
                "{} {} {} {}",
                String::from_utf8_lossy(&map.file),
                map.generated_line_count(),
                u8::from(Arc::ptr_eq(file.source_map().unwrap(), map)),
                u8::from(file.source_map_kind() == SourceMapKind::Obfuscated)
            )
            .unwrap();
            for i in 0..map.generated_line_count() {
                let [e] = map.entries_for_line(i) else {
                    panic!("one mapping per line")
                };
                writeln!(
                    output,
                    "{} {} {} {} {} {}",
                    e.generated_column,
                    e.source_file_index,
                    e.source_line,
                    e.source_column,
                    e.name_index,
                    String::from_utf8_lossy(
                        map.source_file_name(e.source_file_index as usize)
                            .unwrap_or_default()
                    )
                )
                .unwrap();
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-obfuscate-loc")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_hlsl_prelude() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        emit_hlsl_prelude::*,
        emit_source_writer::{LineDirectiveMode, SourceWriter},
        ir::IrBuilder,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"prelude.slang".to_vec()),
        b"mat\nscope\n",
    );
    let start = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
    let mut output = Vec::new();
    let mut w = SourceWriter::new(Some(&sources), LineDirectiveMode::None, None);
    for text in [
        BUILTIN_PRELUDE64_BIT_CAST,
        COOP_VEC_PRELUDE_SM610,
        COOP_VEC_PRELUDE_SM609,
        COOP_MAT_PRELUDE,
    ] {
        writeln!(output, "{text}").unwrap();
    }
    for op in [
        IrOp::Int8Type,
        IrOp::UInt8Type,
        IrOp::Int16Type,
        IrOp::UInt16Type,
        IrOp::IntType,
        IrOp::UIntType,
        IrOp::Int64Type,
        IrOp::UInt64Type,
        IrOp::HalfType,
        IrOp::FloatType,
        IrOp::DoubleType,
        IrOp::FloatE4M3Type,
        IrOp::FloatE5M2Type,
        IrOp::BFloat16Type,
    ] {
        writeln!(
            output,
            "{}",
            get_coop_mat_component_type_name(op, &mut sink, start)?.unwrap_or("-")
        )
        .unwrap();
    }
    for i in 0..3 {
        writeln!(output, "{}", get_coop_mat_matrix_use_name(i)).unwrap();
    }
    for scope in [-1, 0, 1, 2, 3, 4, 5, 6, 0x100000003, 0x100000009] {
        writeln!(
            output,
            "{}",
            get_coop_mat_matrix_scope_name(scope, &mut sink, start.offset(4))?.unwrap_or("-")
        )
        .unwrap();
    }
    for modern in [false, true] {
        for scalar in [
            ScalarType::FloatE4M3,
            ScalarType::FloatE5M2,
            ScalarType::Float16,
            ScalarType::Float32,
            ScalarType::Int8,
            ScalarType::Int16,
            ScalarType::Int32,
            ScalarType::UInt8,
            ScalarType::UInt16,
            ScalarType::UInt32,
        ] {
            for packing in [1, 0, 4, -1] {
                if packing != 1 && !matches!(scalar, ScalarType::Int8 | ScalarType::UInt8) {
                    continue;
                }
                w.emit_uint32(scalar as u32);
                w.emit(" ");
                w.emit(get_coop_vec_component_type_enum(scalar, packing, modern));
                w.emit("\n");
            }
        }
    }
    for i in -1..=6 {
        w.emit(get_interpolation_modifier_keyword(i));
        w.emit("\n");
    }
    for flags in 1..=15 {
        emit_named_memory_type_flag_set(&mut w, flags);
        w.emit("\n");
    }
    for flags in 0..8 {
        emit_named_semantic_flag_set(&mut w, flags);
        w.emit("\n");
    }
    let mut m = IrModule::new();
    let root = m.root();
    let mut b = IrBuilder::new(&mut m);
    b.set_insert_location(InsertLocation::AtEnd(root));
    let int = b.get_type(IrOp::IntType, &[])?;
    for op in [
        IrOp::DispatchNodeInputRecordType,
        IrOp::ThreadNodeInputRecordType,
        IrOp::GroupNodeInputRecordsType,
        IrOp::EmptyNodeInputType,
        IrOp::ThreadNodeOutputRecordsType,
        IrOp::GroupNodeOutputRecordsType,
        IrOp::NodeOutputType,
        IrOp::NodeOutputArrayType,
        IrOp::EmptyNodeOutputType,
        IrOp::EmptyNodeOutputArrayType,
    ] {
        let ty = if matches!(
            op,
            IrOp::EmptyNodeInputType | IrOp::EmptyNodeOutputType | IrOp::EmptyNodeOutputArrayType
        ) {
            b.get_type(op, &[])?
        } else {
            b.get_type(op, &[Some(int)])?
        };
        emit_work_graph_record_type(&mut w, b.module(), ty, |w, id| {
            assert_eq!(id, int);
            w.emit("int");
            Ok(())
        })?;
        w.emit("\n");
    }
    let attributed = b.get_attributed_type(int, &[])?;
    for element in [None, Some(attributed)] {
        let ty = b.get_type(IrOp::NodeOutputType, &[element])?;
        emit_work_graph_record_type(&mut w, b.module(), ty, |w, id| {
            assert_eq!(Some(id), element);
            // The parent C-like emitter separates an attributed declarator with a space.
            w.emit("int ");
            Ok(())
        })?;
        w.emit("\n");
    }
    output.extend_from_slice(w.content());
    writeln!(output, "{}", sink.error_count()).unwrap();
    output.extend_from_slice(sink.output());
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("hlsl-prelude")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(output).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_resource_selections() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_specialize_function_call::SpecializationTarget,
        ir_specialize_resource_selections::specialize_resource_selections,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"resources.slang".to_vec()),
        b"pick\nuse\n",
    );
    let loc = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let mut output = Vec::new();
    for format in [t::SPIRV, t::GLSL, t::HLSL] {
        let cap: &[u8] = match format {
            t::SPIRV => b"spirv",
            t::GLSL => b"glsl",
            _ => b"hlsl",
        };
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(cap));
        let options = CompilerOptionSet::default();
        let target = SpecializationTarget {
            program: PeepholeTarget {
                layout: LayoutTarget::new(format, &options),
                emit_spirv_directly: format == t::SPIRV,
                minimum_optimizations: false,
            },
            capabilities: &caps,
            options: &options,
        };
        for mode in 0..57 {
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            macro_rules! emit { ($op:expr,$ty:expr,$($arg:expr),* )=>{b.emit_inst($op,Some($ty),&[$(Some($arg)),*])?} }
            let i = b.get_type(IrOp::IntType, &[])?;
            let u = b.get_type(IrOp::UIntType, &[])?;
            let flag = b.get_type(IrOp::BoolType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let s = b.get_type(IrOp::SamplerStateType, &[])?;
            let eight = b.get_default_int_value(8)?;
            let array = b.get_array_type(s, Some(eight), None)?;
            macro_rules! pick {
                ($cond:expr,$yes:expr,$no:expr) => {
                    emit!(IrOp::Select, s, $cond, $yes, $no)
                };
            }
            let key = b.create_struct_key()?;
            let mut global = |ty, name: &[u8]| -> Result<_, crate::ir::IrError> {
                let g = b.create_global_param(Some(ty))?;
                b.add_name_hint_decoration(g, name)?;
                Ok(g)
            };
            let mut a = global(s, b"a")?;
            let mut d = global(s, b"b")?;
            let e = global(s, b"c")?;
            let arr = global(array, b"arr")?;
            let other = global(array, b"other")?;
            let spec = if mode == 56 {
                let ty = b.ensure_spec_const_rate(flag)?;
                let g = b.create_global_param(Some(ty))?;
                b.add_name_hint_decoration(g, b"spec")?;
                Some(g)
            } else {
                None
            };
            let f = b.create_func()?;
            let sig = b.get_func_type(i, &[flag, flag, i, s], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            let entry = b.emit_block()?;
            let x = b.emit_param(Some(flag))?;
            let y = b.emit_param(Some(flag))?;
            let n = b.emit_param(Some(i))?;
            let p = b.emit_param(Some(s))?;
            macro_rules! element {
                ($base:expr,$index:expr) => {
                    emit!(IrOp::GetElement, s, $base, $index)
                };
            }
            macro_rules! value {
                ($r:expr) => {{
                    let v = emit!(IrOp::BitCast, i, $r);
                    b.module_mut().set_source_loc(v, loc.offset(5))?;
                    v
                }};
            }
            if (30..=39).contains(&mode) || (51..=52).contains(&mode) {
                let left = b.emit_block()?;
                let right = b.emit_block()?;
                let merge = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                if mode == 37 || mode == 38 {
                    b.emit_loop(merge, right, left, &[Some(n), Some(a)])?;
                } else if mode == 39 {
                    b.emit_return_value(Some(n))?;
                } else {
                    b.emit_if_else(x, left, right, merge)?;
                }
                b.set_insert_location(InsertLocation::AtEnd(merge));
                let counter = b.emit_param(Some(i))?;
                let r = b.emit_param(Some(s))?;
                b.module_mut().set_source_loc(r, loc)?;
                b.add_name_hint_decoration(r, b"choice")?;
                let extra = if mode >= 51 {
                    Some(b.emit_param(Some(s))?)
                } else {
                    None
                };
                let mut consumed = value!(r);
                if let Some(extra) = extra {
                    let second = value!(extra);
                    consumed = b.emit_add(i, consumed, second)?;
                }
                if mode == 37 || mode == 38 {
                    b.emit_if_else(y, left, right, right)?;
                } else {
                    let add = b.emit_add(i, counter, consumed)?;
                    b.emit_return_value(Some(add))?;
                }
                for side in [left, right] {
                    b.set_insert_location(InsertLocation::AtEnd(side));
                    if mode == 39 {
                        b.emit_unreachable()?;
                        continue;
                    }
                    if (mode == 37 || mode == 38) && side == right {
                        b.emit_return_value(Some(consumed))?;
                        continue;
                    }
                    let mut arg = if side == left { a } else { d };
                    if mode == 31 {
                        arg = a;
                    }
                    if mode == 32 || mode == 33 {
                        arg = element!(
                            if mode == 33 && side == left {
                                other
                            } else {
                                arr
                            },
                            if side == left { one } else { zero }
                        );
                    }
                    if mode == 34 {
                        arg = b.emit_load_from_uninitialized_memory(s)?;
                    }
                    if mode == 35 && side == left {
                        arg = pick!(y, a, e);
                    }
                    if mode == 36 && side == right {
                        arg = emit!(IrOp::BitCast, s, n);
                    }
                    if mode == 37 {
                        arg = pick!(x, r, d);
                    }
                    if mode == 38 {
                        arg = r;
                    }
                    let additional = if mode == 52 {
                        element!(arr, if side == left { one } else { n })
                    } else {
                        p
                    };
                    let args = [Some(one), Some(arg), Some(additional)];
                    let br = b.emit_branch(merge, &args[..if mode >= 51 { 3 } else { 2 }])?;
                    b.module_mut().set_source_loc(br, loc)?;
                    b.add_decoration(br, IrOp::KeepAliveDecoration, &[])?;
                }
            } else {
                b.set_insert_location(InsertLocation::AtEnd(entry));
                let mut cond = x;
                if mode == 1 {
                    d = a;
                }
                if mode == 2 {
                    d = p;
                }
                if mode == 3 {
                    cond = b.get_bool_value(true)?;
                }
                if mode == 4 {
                    cond = b.emit_not(flag, x)?;
                }
                if (5..=7).contains(&mode) {
                    a = pick!(
                        if mode == 5 { x } else { y },
                        a,
                        if mode == 7 { d } else { e }
                    );
                }
                if (8..=19).contains(&mode) {
                    let mut index = n;
                    if mode == 10 {
                        index = b.get_int_value(u, 2)?;
                    }
                    if mode == 11 {
                        let u64ty = b.get_type(IrOp::UInt64Type, &[])?;
                        index = b.get_int_value(u64ty, 4)?;
                    }
                    if mode == 12 {
                        index = one;
                    }
                    a = element!(arr, index);
                    if mode != 13 {
                        d = element!(if mode == 9 { other } else { arr }, one);
                    }
                    if mode == 14 {
                        let z = element!(other, zero);
                        d = pick!(y, d, z);
                    }
                    if mode == 15 {
                        a = pick!(x, a, d);
                    }
                    if (16..=19).contains(&mode) {
                        a = emit!(IrOp::MakeCombinedTextureSampler, s, a, p);
                        d = emit!(
                            IrOp::MakeCombinedTextureSampler,
                            s,
                            d,
                            if mode == 16 { p } else { e }
                        );
                    }
                }

                if (20..=22).contains(&mode) {
                    let heap = b.emit_inst(
                        if mode == 20 {
                            IrOp::SPIRVResourceHeap
                        } else {
                            IrOp::SPIRVSamplerHeap
                        },
                        Some(array),
                        &[],
                    )?;
                    a = emit!(
                        IrOp::SPIRVLoadDescriptorFromHeap,
                        s,
                        if mode == 22 { arr } else { heap },
                        n
                    );
                    d = emit!(IrOp::SPIRVLoadDescriptorFromHeap, s, heap, one);
                }
                if mode == 23 {
                    a = b.get_poison(s)?;
                }
                if mode == 24 {
                    a = b.emit_load_from_uninitialized_memory(s)?;
                    d = b.emit_load_from_uninitialized_memory(s)?;
                }
                if mode == 25 {
                    a = emit!(IrOp::BitCast, s, n);
                }
                if mode == 26 {
                    d = emit!(IrOp::CombinedTextureSamplerGetTexture, s, d);
                }
                if mode == 27 {
                    d = emit!(IrOp::CombinedTextureSamplerGetSampler, s, d);
                }
                if let Some(spec) = spec {
                    cond = spec;
                    a = element!(arr, zero);
                    d = element!(arr, one);
                }
                let mut r = if mode == 53 {
                    emit!(IrOp::Select, array, x, arr, other)
                } else {
                    pick!(cond, a, d)
                };
                b.module_mut().set_source_loc(r, loc)?;
                b.add_name_hint_decoration(r, b"choice")?;
                if mode == 18 || mode == 19 {
                    r = emit!(
                        if mode == 18 {
                            IrOp::CombinedTextureSamplerGetTexture
                        } else {
                            IrOp::CombinedTextureSamplerGetSampler
                        },
                        s,
                        r
                    );
                }
                if mode == 53 {
                    let index = value!(r);
                    let texture = element!(r, index);
                    let v = value!(texture);
                    b.emit_return_value(Some(v))?;
                } else if mode == 54 {
                    value!(r);
                    b.emit_generic_asm(b"opaque")?;
                } else if mode == 55 {
                    let assembly = b.emit_spirv_asm(Some(i))?;
                    b.module_mut().set_source_loc(assembly, loc.offset(5))?;
                    b.set_insert_location(InsertLocation::AtEnd(assembly));
                    let code = b.get_default_int_value(207)?;
                    let opcode = b.emit_spirv_asm_operand_literal(code)?;
                    let arg = b.emit_spirv_asm_operand_inst(r)?;
                    b.emit_spirv_asm_inst(opcode, &[Some(arg)])?;
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                    b.emit_return_value(Some(assembly))?;
                } else if mode == 28 {
                    b.emit_return_value(Some(r))?;
                } else if mode == 29 {
                    b.emit_return_value(Some(n))?;
                } else {
                    let ptr = b.get_type(IrOp::PtrType, &[Some(i)])?;
                    if mode == 40 {
                        r = emit!(IrOp::FieldAddress, ptr, r, key);
                    }
                    if mode == 41 {
                        r = emit!(IrOp::GetElementPtr, ptr, r, n);
                    }
                    if mode == 42 {
                        r = emit!(IrOp::RWStructuredBufferGetElementPtr, ptr, r, n);
                    }
                    if mode == 43 {
                        r = emit!(IrOp::ImageSubscript, ptr, r, n, one);
                    }
                    if mode == 44 {
                        r = emit!(IrOp::ImageTexelPointer, ptr, r, n, one);
                    }
                    if mode == 45 {
                        r = emit!(IrOp::GetEquivalentStructuredBuffer, s, r);
                    }
                    if mode == 46 {
                        r = emit!(IrOp::SizedBufferToUnsizedBuffer, s, r);
                    }
                    let result = match mode {
                        47 => {
                            let t = pick!(y, p, e);
                            let c = emit!(IrOp::Sample, i, r, t, n);
                            b.module_mut().set_source_loc(c, loc.offset(5))?;
                            c
                        }
                        48 => {
                            let v = value!(r);
                            let m1 = element!(arr, v);
                            let m2 = element!(arr, n);
                            let t = pick!(y, m1, m2);
                            value!(t)
                        }
                        49 => {
                            let v = value!(r);
                            let w = value!(r);
                            b.emit_add(i, v, w)?
                        }
                        50 => {
                            let void = b.get_type(IrOp::VoidType, &[])?;
                            let v = emit!(IrOp::Store, void, r, n);
                            b.module_mut().set_source_loc(v, loc.offset(5))?;
                            n
                        }
                        _ => value!(r),
                    };
                    b.emit_return_value(Some(result))?;
                }
            }
            writeln!(output, "case {format} {mode}").unwrap();
            let changed = specialize_resource_selections(&mut m, target, &mut sink)
                .unwrap_or_else(|err| panic!("target {format} mode {mode} {err:?}"));
            writeln!(output, "{} {}", u8::from(changed), sink.error_count()).unwrap();
            output.extend_from_slice(sink.output());
            show_function(&m, f, &sources, &mut output);
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-select-resources")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_inlining() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::CompilerOptionSet,
        ir::IrBuilder,
        ir_inline::*,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_specialize_function_call::SpecializationTarget,
        type_text_util::compile_target as t,
    };
    use std::{collections::HashSet, io::Write as _};
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"inline.slang".to_vec()),
        b"body\ncall\nnext\n",
    );
    let loc = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let mut output = Vec::new();
    for mode in 0..46 {
        writeln!(output, "case {mode}").unwrap();
        let format = if matches!(mode, 29 | 36 | 37) {
            t::HLSL
        } else {
            t::SPIRV
        };
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(if mode == 43 {
            b"SPV_KHR_variable_pointers"
        } else if matches!(mode, 29 | 36 | 37) {
            b"hlsl"
        } else {
            b"spirv"
        }));
        let options = CompilerOptionSet::default();
        let target = SpecializationTarget {
            program: PeepholeTarget {
                layout: LayoutTarget::new(format, &options),
                emit_spirv_directly: format == t::SPIRV,
                minimum_optimizations: false,
            },
            capabilities: &caps,
            options: &options,
        };
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let one = b.get_default_int_value(1)?;
        let zero = b.get_default_int_value(0)?;
        let truth = b.get_bool_value(true)?;
        let multi = matches!(mode, 3 | 4 | 15 | 16 | 17 | 32 | 42);
        let is_void = mode == 2 || mode == 4 || mode == 42;
        let debug = (10..=17).contains(&mode) || mode == 42;
        let result_type = if is_void {
            b.get_type(IrOp::VoidType, &[])?
        } else {
            i
        };
        let ty = match mode {
            45 => b.get_type(IrOp::PtrType, &[Some(i)])?,
            24 | 25 | 43 | 44 => b.get_type(IrOp::RefParamType, &[Some(i)])?,
            26 | 27 | 29 => b.get_type(IrOp::BorrowInParamType, &[Some(i)])?,
            28 => b.get_type(IrOp::NativeStringType, &[])?,
            33 => b.get_type(IrOp::StringType, &[])?,
            36 | 37 => {
                let two = b.get_default_int_value(2)?;
                let matrix = b.get_type(
                    IrOp::MatrixType,
                    &[i, two, two, if mode == 36 { two } else { one }].map(Some),
                )?;
                let array = b.get_array_type(matrix, Some(two), None)?;
                b.get_type(IrOp::OutParamType, &[Some(array)])?
            }
            _ => i,
        };
        let storage = if mode == 45 {
            use crate::type_system_shared::{AccessQualifier, AddressSpace};
            let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            let ptr = b.get_pointer_type(
                IrOp::PtrType,
                i,
                AccessQualifier::ReadWrite,
                AddressSpace::StorageBuffer,
                Some(layout),
            )?;
            Some(b.create_global_param(Some(ptr))?)
        } else {
            None
        };
        let sig = b.get_func_type(result_type, &[ty], None)?;
        let caller = b.create_func()?;
        let csig = b.get_func_type(i, &[ty], None)?;
        b.set_full_type(caller, csig)?;
        b.add_decoration(caller, IrOp::KeepAliveDecoration, &[])?;
        let mut offset = one;
        let generic = if mode == 34 || mode == 41 {
            let g = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(g));
            let block = b.emit_block()?;
            offset = b.emit_param(Some(i))?;
            Some((g, block))
        } else {
            None
        };
        let f = b.create_func()?;
        b.set_full_type(f, sig)?;
        if mode == 5 || mode == 6 {
            let op = if mode == 5 { IrOp::Nop } else { IrOp::Neg };
            let code = b.get_default_int_value(i64::from(op.raw()))?;
            b.add_decoration(f, IrOp::IntrinsicOpDecoration, &[Some(code)])?;
        }
        if mode == 7 || mode == 8 {
            b.add_decoration(f, IrOp::UnsafeForceInlineEarlyDecoration, &[])?;
        }
        if matches!(mode, 9 | 20..=23 | 35 | 40 | 41) {
            b.add_decoration(f, IrOp::ForceInlineDecoration, &[])?;
        }
        if mode == 43 || mode == 44 {
            b.add_decoration(f, IrOp::NoInlineDecoration, &[])?;
        }
        if mode == 25 {
            b.add_decoration(f, IrOp::NoRefInlineDecoration, &[])?;
        }
        let dbg = if debug {
            let src = b.emit_debug_source(b"inline.slang", b"body", false)?;
            let name = b.get_string_value(b"callee")?;
            let scope = b.emit_debug_function(name, one, zero, src, sig, None)?;
            let name = b.get_string_value(b"outer")?;
            let outer = b.emit_debug_function(name, one, zero, src, sig, None)?;
            b.add_decoration(f, IrOp::DebugFuncDecoration, &[Some(scope)])?;
            let u = b.get_type(IrOp::UIntType, &[])?;
            let line = b.get_int_value(u, 1)?;
            b.add_decoration(
                f,
                IrOp::DebugLocationDecoration,
                &[Some(src), Some(line), Some(line)],
            )?;
            b.add_decoration(caller, IrOp::DebugFuncDecoration, &[Some(outer)])?;
            Some((src, scope, outer))
        } else {
            None
        };
        if !matches!(mode, 5 | 6 | 18) {
            b.set_insert_location(InsertLocation::AtEnd(f));
            let first = b.emit_block()?;
            let param_type = if mode == 43 || mode == 44 {
                let rate = b.get_type(IrOp::GroupSharedRate, &[])?;
                b.get_rate_qualified_type(rate, ty)?
            } else {
                ty
            };
            let p = b.emit_param(Some(param_type))?;
            if let Some((src, scope, _)) = dbg {
                let chain = if mode == 14 || mode == 16 {
                    Some(b.emit_debug_inlined_at(one, zero, src, scope, None)?)
                } else {
                    None
                };
                b.emit_debug_scope(scope, chain)?;
                b.emit_debug_line(src, 1, 1, 1, 2)?;
            }
            if mode == 19 {
                b.emit_generic_asm(b"assembly")?;
            } else {
                let v = if mode == 45 {
                    let ptr = b.emit_inst(IrOp::GetOffsetPtr, Some(ty), &[Some(p), Some(one)])?;
                    b.emit_load_as(Some(i), ptr)?
                } else if ty != i {
                    zero
                } else if matches!(mode, 21..=23) {
                    b.emit_spirv_asm(Some(i))?
                } else if mode == 30 {
                    b.emit_load_from_uninitialized_memory(i)?
                } else if mode != 1 {
                    b.emit_add(i, p, offset)?
                } else {
                    p
                };
                if v != p && v != zero {
                    b.module_mut().set_source_loc(v, loc)?;
                }
                if multi {
                    b.set_insert_location(InsertLocation::AtEnd(f));
                    let a = b.emit_block()?;
                    let d = b.emit_block()?;
                    let end = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(first));
                    b.emit_if_else(truth, a, d, end)?;
                    b.set_insert_location(InsertLocation::AtEnd(a));
                    if is_void {
                        b.emit_return()?;
                    } else {
                        b.emit_return_value(Some(v))?;
                    }
                    b.set_insert_location(InsertLocation::AtEnd(d));
                    if mode == 17 {
                        b.emit_debug_scope(dbg.unwrap().1, None)?;
                    }
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(end));
                    if mode == 42 {
                        b.emit_debug_scope(dbg.unwrap().1, None)?;
                    }
                    if is_void {
                        b.emit_return()?;
                    } else {
                        b.emit_return_value(Some(p))?;
                    }
                } else if is_void {
                    b.emit_return()?;
                } else {
                    b.emit_return_value(Some(v))?;
                }
            }
        }
        b.set_insert_location(InsertLocation::AtEnd(root));
        let callee = if let Some((generic, block)) = generic {
            b.set_insert_location(InsertLocation::AtEnd(block));
            b.emit_return_value(Some(f))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            b.emit_specialize(Some(sig), generic, &[Some(one)])?
        } else {
            f
        };
        let callee = if mode == 38 || mode == 39 {
            let iface = b.create_interface_type(&[])?;
            let table = b.create_witness_table(iface, Some(i))?;
            let key = b.create_struct_key()?;
            let other = b.create_struct_key()?;
            b.create_witness_table_entry(Some(table), other, Some(caller))?;
            if mode == 38 {
                b.create_witness_table_entry(Some(table), key, Some(f))?;
            }
            b.emit_inst(
                IrOp::LookupWitnessMethod,
                Some(sig),
                &[Some(table), Some(key)],
            )?
        } else {
            callee
        };
        if mode == 40 || mode == 41 {
            b.add_annotation(
                callee,
                crate::type_system_shared::AnnotationKind::ForwardDerivative,
                caller,
            )?;
        }
        let mut arg = one;
        if !(30..=32).contains(&mode) {
            b.set_insert_location(InsertLocation::AtEnd(caller));
            b.emit_block()?;
            arg = b.emit_param(Some(ty))?;
            if let Some(storage) = storage {
                arg = storage;
            }
            if mode == 27 {
                arg = b.emit_var(i, None)?;
            }
            if let Some((src, _, outer)) = dbg {
                if mode != 12 {
                    b.emit_debug_line(src, 2, 2, 1, 2)?;
                }
                if mode == 11 || mode == 15 {
                    b.emit_debug_scope(outer, None)?;
                }
                if mode == 13 {
                    b.emit_debug_no_scope()?;
                }
            }
        }
        let call = b.emit_call(Some(result_type), callee, &[Some(arg)])?;
        if !matches!(mode, 1 | 8 | 16) {
            b.module_mut().set_source_loc(call, loc.offset(5))?;
        }
        if (30..=32).contains(&mode) {
            b.set_insert_location(InsertLocation::AtEnd(caller));
            b.emit_block()?;
            b.emit_param(Some(ty))?;
        }
        let mut returned = if is_void { one } else { call };
        if mode == 8 || mode == 35 {
            returned = b.emit_call(Some(i), f, &[Some(returned)])?;
        }
        let ret = b.emit_return_value(Some(returned))?;
        m.set_source_loc(ret, loc.offset(10))?;
        let mut modified = HashSet::new();
        let changed = match mode {
            5 | 7 | 8 => i32::from(perform_mandatory_early_inlining(
                &mut m,
                Some(&mut modified),
            )?),
            9 => i32::from(perform_force_inlining_in(&mut m, caller)?),
            20 | 21 | 40 | 41 => i32::from(perform_pre_auto_diff_force_inlining(&mut m)?),
            22 => i32::from(perform_pre_auto_diff_force_inlining_in(&mut m, caller)?),
            23 => {
                perform_intrinsic_function_inlining(&mut m)?;
                -1
            }
            24..=29 | 33 | 36 | 37 | 43 | 44 => {
                perform_type_inlining(&mut m, target)?;
                -1
            }
            35 => {
                perform_force_inlining(&mut m)?;
                -1
            }
            _ => i32::from(inline_call(&mut m, call)?),
        };
        writeln!(
            output,
            "{changed} {} {}",
            modified.len(),
            u8::from(modified.contains(&caller))
        )
        .unwrap();
        if mode == 45 {
            let mut addresses = Vec::new();
            for block in m.children(caller)? {
                for inst in m.children(block)? {
                    if m.require(inst)?.op() == IrOp::GetOffsetPtr {
                        addresses.push(m.pointer_type_qualifiers(m.data_type(inst)?.unwrap())?.1);
                    }
                }
            }
            assert_eq!(
                addresses,
                [crate::type_system_shared::AddressSpace::StorageBuffer as u64]
            );
            writeln!(output, "address {}", addresses[0]).unwrap();
        }
        show_function(&m, caller, &sources, &mut output);
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-inline")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_resource_usage() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        compiler_options::CompilerOptionSet,
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_inline::perform_glsl_resource_return_function_inlining,
        ir_layout::LayoutTarget,
        ir_peephole::PeepholeTarget,
        ir_specialize_function_call::SpecializationTarget,
        ir_specialize_resources::*,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for format in [
        t::SPIRV,
        t::GLSL,
        t::HLSL,
        t::WGSL,
        t::METAL,
        t::CUDA_SOURCE,
    ] {
        let cap: &[u8] = match format {
            t::SPIRV => b"spirv",
            t::GLSL => b"glsl",
            t::HLSL => b"hlsl",
            t::WGSL => b"wgsl",
            t::METAL => b"metal",
            _ => b"cuda",
        };
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(cap));
        let options = CompilerOptionSet::default();
        let target = SpecializationTarget {
            program: PeepholeTarget {
                layout: LayoutTarget::new(format, &options),
                emit_spirv_directly: format == t::SPIRV,
                minimum_optimizations: false,
            },
            capabilities: &caps,
            options: &options,
        };
        for mode in 0..32 {
            writeln!(output, "case {format} {mode}").unwrap();
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let flag = b.get_type(IrOp::BoolType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let two = b.get_default_int_value(2)?;
            let sampler = b.get_type(IrOp::SamplerStateType, &[])?;
            let s = match mode {
                0 => b.get_type(IrOp::ConstantBufferType, &[Some(i)])?,
                1 => b.get_array_type(sampler, Some(two), None)?,
                2..=5 => {
                    let shape = b.get_type(IrOp::TextureShape2DType, &[])?;
                    let access = b.get_default_int_value(mode - 2)?;
                    let u = b.get_type(IrOp::UIntType, &[])?;
                    let fmt = b.get_int_value(u, 0)?;
                    b.get_type(
                        IrOp::TextureType,
                        &[i, shape, zero, zero, zero, access, zero, fmt, zero].map(Some),
                    )?
                }
                6 => b.get_type(IrOp::HLSLStructuredBufferType, &[Some(i)])?,
                7 => {
                    let buffer = b.get_type(IrOp::HLSLByteAddressBufferType, &[])?;
                    b.get_array_type(buffer, Some(two), None)?
                }
                9 => b.get_type(IrOp::RayQueryType, &[Some(zero)])?,
                10 => {
                    let hit = b.get_type(IrOp::HitObjectType, &[])?;
                    b.get_array_type(hit, Some(two), None)?
                }
                _ => sampler,
            };
            let ir = b.module();
            writeln!(
                output,
                "{}{}{}{}",
                u8::from(is_illegal_glsl_parameter_type(ir, Some(s))?),
                u8::from(is_illegal_wgsl_parameter_type(ir, Some(s))?),
                u8::from(is_illegal_spirv_parameter_type(ir, Some(s), false)?),
                u8::from(is_illegal_spirv_parameter_type(ir, Some(s), true)?)
            )
            .unwrap();
            let out = matches!(mode,9..=11|20..=25|30|31);
            let returns = (12..=19).contains(&mode);
            let param = if out {
                b.get_type(
                    if mode == 10 || mode == 21 {
                        IrOp::BorrowInOutParamType
                    } else {
                        IrOp::OutParamType
                    },
                    &[Some(s)],
                )?
            } else if returns {
                flag
            } else {
                s
            };
            let result = if returns { s } else { i };
            let sig = b.get_func_type(result, &[param], None)?;
            let g = b.create_global_param(Some(s))?;
            b.add_name_hint_decoration(g, b"first")?;
            let h = b.create_global_param(Some(s))?;
            b.add_name_hint_decoration(h, b"second")?;
            let consume = b.create_func()?;
            let csig = b.get_func_type(i, &[s], None)?;
            b.set_full_type(consume, csig)?;
            b.add_name_hint_decoration(consume, b"consume")?;
            let arg_ty = if mode == 27 { s } else { flag };
            let caller = b.create_func()?;
            let ty = b.get_func_type(i, &[arg_ty], None)?;
            b.set_full_type(caller, ty)?;
            b.add_decoration(caller, IrOp::KeepAliveDecoration, &[])?;
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            b.add_name_hint_decoration(f, b"helper")?;
            let child = if mode >= 30 {
                let nested = b.create_func()?;
                b.set_full_type(nested, sig)?;
                b.add_name_hint_decoration(nested, b"nested")?;
                b.set_insert_location(InsertLocation::AtEnd(nested));
                b.emit_block()?;
                let dst = b.emit_param(Some(param))?;
                b.emit_store(dst, g)?;
                if mode == 31 {
                    b.emit_store(dst, h)?;
                }
                b.emit_return_value(Some(one))?;
                Some(nested)
            } else {
                None
            };
            b.set_insert_location(InsertLocation::AtEnd(f));
            let entry = b.emit_block()?;
            let p = b.emit_param(Some(param))?;
            if returns {
                if mode == 13 || mode == 14 {
                    b.set_insert_location(InsertLocation::AtEnd(f));
                    let a = b.emit_block()?;
                    let d = b.emit_block()?;
                    let end = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                    b.emit_if_else(p, a, d, end)?;
                    b.set_insert_location(InsertLocation::AtEnd(a));
                    b.emit_return_value(Some(g))?;
                    b.set_insert_location(InsertLocation::AtEnd(d));
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(end));
                    b.emit_return_value(Some(if mode == 13 { g } else { h }))?;
                } else {
                    let value = match mode {
                        15 => {
                            let local = b.emit_var(s, None)?;
                            b.emit_store(local, g)?;
                            b.emit_load(local)?
                        }
                        16 => b.emit_call(Some(s), f, &[Some(p)])?,
                        17 => b.emit_inst(IrOp::Select, Some(s), &[Some(p), Some(g), Some(h)])?,
                        _ => g,
                    };
                    b.emit_return_value(Some(value))?;
                }
            } else if out {
                if mode == 21 {
                    let prev = b.emit_load(p)?;
                    b.emit_call(Some(i), consume, &[Some(prev)])?;
                }
                if let Some(child) = child {
                    b.emit_call(Some(i), child, &[Some(p)])?;
                } else if mode != 22 {
                    b.emit_store(p, g)?;
                }
                if mode == 23 || mode == 24 {
                    b.emit_store(p, if mode == 23 { g } else { h })?;
                }
                b.emit_return_value(Some(one))?;
            } else {
                let value =
                    b.emit_call(Some(i), if mode == 28 { f } else { consume }, &[Some(p)])?;
                b.emit_return_value(Some(value))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(caller));
            b.emit_block()?;
            let cond = b.emit_param(Some(arg_ty))?;
            let arg = if out {
                let var = b.emit_var(s, None)?;
                b.emit_store(var, h)?;
                var
            } else if mode == 26 || mode == 28 {
                let local = b.emit_var(s, None)?;
                b.emit_store(local, g)?;
                b.emit_load(local)?
            } else if returns || mode == 27 {
                cond
            } else {
                g
            };
            let mut call = b.emit_call(Some(result), f, &[Some(arg)])?;
            if mode == 19 {
                call = b.emit_call(Some(result), f, &[Some(arg)])?;
            }
            if returns || out {
                let value = if out { b.emit_load(arg)? } else { call };
                call = b.emit_call(Some(i), consume, &[Some(value)])?;
            }
            b.emit_return_value(Some(call))?;
            let changed = match mode {
                0..=8 => i32::from(specialize_resource_parameters(&mut m, target)?),
                9..=11 => {
                    legalize_modes_of_non_copyable_opaque_typed_params_for_glsl(&mut m)?;
                    -1
                }
                18 | 25 => {
                    perform_glsl_resource_return_function_inlining(&mut m, target)?;
                    -1
                }
                _ => i32::from(
                    specialize_resource_usage(&mut m, target, &mut sink)
                        .unwrap_or_else(|err| panic!("target {format} mode {mode} {err:?}")),
                ),
            };
            writeln!(output, "{changed} {}", sink.error_count()).unwrap();
            output.extend_from_slice(sink.output());
            for inst in m.children(root)? {
                if m.require(inst)?.op() == IrOp::Func {
                    show_function(&m, inst, &sources, &mut output);
                }
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-resource-usage")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_lower_out_parameters() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, TypeLayoutBuilder, TypeLayoutShape, VarLayoutBuilder},
        ir_lower_out_parameters::lower_out_parameters,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for force in [false, true] {
        for mode in 0..20 {
            writeln!(output, "case {} {mode}", u8::from(force)).unwrap();
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let one = b.get_default_int_value(1)?;
            let out = b.get_type(IrOp::OutParamType, &[Some(i)])?;
            let io = b.get_type(IrOp::BorrowInOutParamType, &[Some(i)])?;
            let is_void = matches!(mode, 0 | 2 | 4 | 6 | 8 | 15);
            let result = if is_void {
                b.get_type(IrOp::VoidType, &[])?
            } else {
                i
            };
            let mut types = Vec::new();
            if matches!(mode, 1 | 7 | 8 | 13 | 17) {
                types.push(i);
            }
            if mode >= 2 && mode != 4 && mode != 5 {
                types.push(out);
            }
            if (4..=7).contains(&mode) {
                types.push(io);
            }
            if matches!(mode, 6 | 8 | 13) {
                types.push(out);
            }
            if mode == 7 || mode == 8 {
                types.push(i);
            }
            let sig = b.get_func_type(result, &types, None)?;
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            let keep = b.add_decoration(f, IrOp::KeepAliveDecoration, &[])?;
            let entry_info = if mode == 19 || mode == 17 {
                let name = b.get_string_value(b"main")?;
                let stage =
                    b.get_default_int_value(i64::from(crate::profile::Stage::Compute.raw()))?;
                let ep = b.add_decoration(
                    f,
                    IrOp::EntryPointDecoration,
                    &[stage, name, name].map(Some),
                )?;
                Some((ep, name))
            } else {
                None
            };
            if mode == 18 {
                b.add_name_hint_decoration(f, b"init\0suffix")?;
            } else if mode >= 5 {
                b.add_name_hint_decoration(f, b"entry")?;
            }
            macro_rules! semantic {
                ($target:expr,$name:expr,$index:expr) => {{
                    let index = b.get_default_int_value($index)?;
                    let name = b.get_string_value($name)?;
                    b.add_decoration(
                        $target,
                        IrOp::SemanticDecoration,
                        &[Some(name), Some(index)],
                    )?;
                }};
            }
            if mode == 9 || mode == 10 {
                semantic!(f, b"SV_Target", 4);
            }
            if (10..=12).contains(&mode) {
                let ty = TypeLayoutBuilder::new(TypeLayoutShape::Plain).build(&mut b)?;
                let mut var = VarLayoutBuilder::new(ty);
                if mode == 12 {
                    var.set_user_semantic(&mut b, b"TEXCOORD", 1)?;
                } else {
                    var.set_system_value_semantic(&mut b, b"SV_Position", 2)?;
                }
                let layout = var.build(&mut b)?;
                let entry = b.get_entry_point_layout(Some(layout), Some(layout))?;
                b.add_layout_decoration(f, Some(entry))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(f));
            let first = b.emit_block()?;
            let mut args = Vec::new();
            for &ty in &types {
                let p = b.emit_param(Some(ty))?;
                args.push(p);
                if mode >= 5 && ty != i {
                    b.add_name_hint_decoration(
                        p,
                        if mode == 18 {
                            b"out\0suffix"
                        } else if ty == io {
                            b"value"
                        } else {
                            b"written"
                        },
                    )?;
                    semantic!(p, b"COLOR", args.len() as i64 - 1);
                    if mode == 13 {
                        semantic!(p, b"TEXCOORD", -1);
                    }
                }
            }
            let mut ret = one;
            for (ty, arg) in types.into_iter().zip(args) {
                if ty == i {
                    ret = b.emit_add(i, ret, arg)?;
                } else {
                    if ty == io {
                        let load = b.emit_load(arg)?;
                        ret = b.emit_add(i, ret, load)?;
                    }
                    if mode != 14 {
                        b.emit_store(arg, ret)?;
                    }
                }
            }
            if mode == 15 || mode == 16 {
                b.set_insert_location(InsertLocation::AtEnd(f));
                let yes = b.emit_block()?;
                let no = b.emit_block()?;
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(first));
                let truth = b.get_bool_value(true)?;
                b.emit_if_else(truth, yes, no, end)?;
                b.set_insert_location(InsertLocation::AtEnd(yes));
                if is_void {
                    b.emit_return()?;
                } else {
                    b.emit_return_value(Some(one))?;
                }
                b.set_insert_location(InsertLocation::AtEnd(no));
                b.emit_branch(end, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
            }
            if is_void {
                b.emit_return()?;
            } else {
                b.emit_return_value(Some(ret))?;
            }
            if mode == 17 {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let g = b.create_func()?;
                let sig = b.get_func_type(i, &[], None)?;
                b.set_full_type(g, sig)?;
                b.set_insert_location(InsertLocation::AtEnd(g));
                b.emit_block()?;
                let var = b.emit_var(i, None)?;
                let call = b.emit_call(Some(i), f, &[Some(one), Some(var)])?;
                b.emit_return_value(Some(call))?;
            }
            let lowered = lower_out_parameters(&mut m, f, force)
                .unwrap_or_else(|err| panic!("force {force} mode {mode} {err:?}"));
            writeln!(output, "{}", u8::from(lowered == f)).unwrap();
            writeln!(output, "{}", u8::from(m.require(keep)?.parent().is_none())).unwrap();
            if let Some((ep, name)) = entry_info {
                writeln!(
                    output,
                    "{} {}",
                    u8::from(m.require(ep)?.parent().is_none()),
                    u8::from(m.require(ep)?.operand(1) == Some(name))
                )
                .unwrap();
            }
            for inst in m.children(root)? {
                if matches!(
                    m.require(inst)?.op(),
                    IrOp::Func | IrOp::StructType | IrOp::StructKey
                ) {
                    if mode == 18
                        && let Some(name) = m.name_hint(inst)?
                    {
                        writeln!(output, "length {}", name.len()).unwrap();
                    }
                    show_function(&m, inst, &sources, &mut output);
                }
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-lower-out")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_cooperation_fusion() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_fuse_satcoop::fuse_calls_to_saturated_cooperation,
        ir_util::KnownBuiltinDeclName as Builtin,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..24 {
        writeln!(output, "case {mode}").unwrap();
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let kind = b.get_type(IrOp::TypeKind, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let mask = b.get_vector_type(u, 4)?;
        let binary = b.get_func_type(i, &[i, i], None)?;
        let unary = b.get_func_type(mask, &[i], None)?;
        let declare = |b: &mut IrBuilder<'_>, sig, name: &[u8]| -> Result<_, IrError> {
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            b.add_name_hint_decoration(f, name)?;
            Ok(f)
        };
        let fast = declare(&mut b, binary, b"fast")?;
        let slow = declare(&mut b, binary, b"slow")?;
        let wave = declare(&mut b, unary, b"wave")?;
        let lane = declare(&mut b, binary, b"lane")?;
        let wave2 = declare(&mut b, unary, b"wave2")?;
        let lane2 = declare(&mut b, binary, b"lane2")?;
        let signature = [binary, binary, unary, binary, i, i];
        let sig = b.get_func_type(i, &signature, None)?;
        let mut generic = |name, body| -> Result<_, IrError> {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let g = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(g));
            let entry = b.emit_block()?;
            let n = if (20..=22).contains(&mode) { 4 } else { 3 };
            for _ in 0..n {
                b.emit_param(Some(kind))?;
            }
            let inner = b.create_func()?;
            b.set_full_type(inner, sig)?;
            b.add_known_builtin_decoration(inner, name)?;
            if let Some(body) = body {
                b.set_insert_location(InsertLocation::AtEnd(inner));
                b.emit_block()?;
                let mut args = Vec::new();
                for ty in signature {
                    args.push(Some(b.emit_param(Some(ty))?));
                }
                let call = b.emit_call(Some(i), body, &args)?;
                b.emit_return_value(Some(call))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_return_value(Some(inner))?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            b.emit_specialize(Some(kind), g, &[Some(i); 4][..n])
        };
        let base = generic(
            if mode == 16 {
                Builtin::DispatchMesh
            } else {
                Builtin::saturated_cooperation_using
            },
            None,
        )?;
        let op = if mode == 17 || mode == 18 {
            generic(Builtin::saturated_cooperation, Some(base))?
        } else {
            base
        };
        let other = if mode == 23 {
            let binary = b.get_func_type(u, &[u, u], None)?;
            let fast = declare(&mut b, binary, b"unsignedFast")?;
            let slow = declare(&mut b, binary, b"unsignedSlow")?;
            let wave_sig = b.get_func_type(mask, &[u], None)?;
            let wave = declare(&mut b, wave_sig, b"unsignedWave")?;
            let lane_sig = b.get_func_type(u, &[u, i], None)?;
            let lane = declare(&mut b, lane_sig, b"unsignedLane")?;
            let x = b.get_int_value(u, 17)?;
            let y = b.get_int_value(u, 23)?;
            let g = b.module().require(base)?.required_operand(0)?;
            let spec = b.emit_specialize(Some(kind), g, &[Some(u); 3])?;
            Some((spec, [fast, slow, wave, lane, x, y].map(Some)))
        } else {
            None
        };
        let caller = declare(&mut b, binary, b"caller")?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        b.emit_block()?;
        let a = b.emit_param(Some(i))?;
        let d = b.emit_param(Some(i))?;
        let apply = |b: &mut IrBuilder<'_>, callee, x, y, alt: bool| {
            let args = [
                if alt { slow } else { fast },
                if alt { fast } else { slow },
                if alt && mode == 4 { wave2 } else { wave },
                if alt && mode == 5 { lane2 } else { lane },
                x,
                y,
            ];
            b.emit_call(Some(i), callee, &args.map(Some))
        };
        let first = apply(&mut b, op, a, d, false)?;
        let mut x = if mode == 1 || mode == 3 { d } else { a };
        let mut y = if mode == 2 || mode == 3 { a } else { d };
        let mut extra = None;
        if mode == 6 || mode == 20 {
            x = first;
        }
        if mode == 7 {
            y = b.emit_add(i, first, a)?;
        }
        if mode == 8 || mode == 21 {
            let tmp = b.emit_add(i, first, d)?;
            y = b.emit_add(i, tmp, a)?;
        }
        if (9..=11).contains(&mode) {
            x = b.emit_add(i, a, d)?;
        }
        if mode == 10 || mode == 11 {
            y = b.emit_add(i, x, d)?;
        }
        if mode == 11 || mode == 12 {
            extra = Some(b.emit_add(i, first, d)?);
        }
        if mode == 13 || mode == 22 {
            let var = b.emit_var(i, None)?;
            b.emit_store(var, d)?;
        }
        if mode == 14 {
            extra = Some(b.emit_call(Some(i), fast, &[Some(a), Some(d)])?);
        }
        let second = if let Some((spec, args)) = other {
            let value = b.emit_call(Some(u), spec, &args)?;
            b.emit_inst(IrOp::IntCast, Some(i), &[Some(value)])?
        } else if mode == 15 {
            d
        } else {
            apply(&mut b, if mode == 18 { base } else { op }, x, y, true)?
        };
        let third = if mode == 19 {
            Some(apply(&mut b, op, d, a, false)?)
        } else {
            None
        };
        let mut result = b.emit_add(i, first, second)?;
        if let Some(extra) = extra {
            result = b.emit_add(i, result, extra)?;
        }
        if let Some(third) = third {
            result = b.emit_add(i, result, third)?;
        }
        b.emit_return_value(Some(result))?;
        fuse_calls_to_saturated_cooperation(&mut m)
            .unwrap_or_else(|err| panic!("mode {mode} {err:?}"));
        for inst in m.children(root)? {
            if m.require(inst)?.op() == IrOp::Func {
                show_function(&m, inst, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-cooperation")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_binding_queries() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError, LayoutResourceKind as Kind, LayoutSize},
        ir_lower_binding_query::lower_binding_queries,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"binding.slang".to_vec()),
        b"param\nindex\nspace\n",
    );
    let loc = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let mut output = Vec::new();
    for mode in 0..33 {
        writeln!(output, "case {mode}").unwrap();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let u = b.get_type(IrOp::UIntType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let one = b.get_default_int_value(1)?;
        let n = b.get_int_value(u, 2)?;
        let mut s = b.get_type(IrOp::SamplerStateType, &[])?;
        let kinds = [
            Kind::ShaderResource,
            Kind::UnorderedAccess,
            Kind::ConstantBuffer,
            Kind::SamplerState,
            Kind::DescriptorTableSlot,
        ];
        let mut kind = if mode < 5 {
            kinds[mode]
        } else {
            Kind::SamplerState
        };
        if mode == 11 {
            s = b.get_type(IrOp::ConstantBufferType, &[Some(i)])?;
            kind = Kind::ConstantBuffer;
        }
        if (12..=15).contains(&mode) {
            let shape = b.get_type(
                if mode == 15 {
                    IrOp::TextureShapeBufferType
                } else {
                    IrOp::TextureShape2DType
                },
                &[],
            )?;
            let fmt = b.get_int_value(u, 0)?;
            s = b.get_type(
                IrOp::TextureType,
                &[
                    i,
                    shape,
                    if mode == 14 { one } else { zero },
                    zero,
                    zero,
                    if mode == 13 { one } else { zero },
                    zero,
                    fmt,
                    zero,
                ]
                .map(Some),
            )?;
            kind = if mode == 13 {
                Kind::UnorderedAccess
            } else {
                Kind::ShaderResource
            };
        }
        if mode == 16 {
            s = i;
        }
        let mut attrs = Vec::new();
        if (9..=15).contains(&mode) {
            if mode != 10 {
                attrs.push(Some(b.get_type_size_attr(kind, LayoutSize::from_raw(3))?));
            }
            attrs.push(Some(b.get_type_size_attr(
                Kind::DescriptorTableSlot,
                LayoutSize::from_raw(7),
            )?));
        }
        let ty = b.get_type_layout(IrOp::TypeLayoutBase, &attrs)?;
        if (9..=17).contains(&mode) {
            b.add_layout_decoration(s, Some(ty))?;
        }
        let mut values = vec![Some(ty), Some(b.get_var_offset_attr(Kind::Uniform, 1, 0)?)];
        if mode != 5 {
            values.push(Some(b.get_var_offset_attr(
                kind,
                9,
                if mode == 4 { 0 } else { 4 },
            )?));
        }
        let layout = b.get_var_layout(&values)?;
        let array = (8..=17).contains(&mode);
        let gty = if array {
            let count = b.get_default_int_value(8)?;
            b.get_array_type(s, Some(count), None)?
        } else {
            s
        };
        let g = b.create_global_param(Some(gty))?;
        b.add_name_hint_decoration(g, b"resource")?;
        if mode == 7 {
            b.add_layout_decoration(g, Some(ty))?;
        } else if mode != 6 && mode != 31 {
            b.add_layout_decoration(g, Some(layout))?;
        }
        let query = |b: &mut IrBuilder<'_>, arg| -> Result<_, IrError> {
            let a = b.emit_inst(IrOp::GetRegisterIndex, Some(u), &[Some(arg)])?;
            b.module_mut().set_source_loc(a, loc.offset(6))?;
            let c = b.emit_inst(IrOp::GetRegisterSpace, Some(u), &[Some(arg)])?;
            b.module_mut().set_source_loc(c, loc.offset(12))?;
            b.emit_add(u, a, c)
        };
        let caller = b.create_func()?;
        let sig = b.get_func_type(u, &[], None)?;
        b.set_full_type(caller, sig)?;
        b.add_decoration(caller, IrOp::KeepAliveDecoration, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(caller));
        let entry = b.emit_block()?;
        let value = if array {
            b.emit_inst(IrOp::GetElement, Some(s), &[Some(g), Some(n)])?
        } else if mode == 18 {
            b.emit_load_from_uninitialized_memory(s)?
        } else {
            g
        };
        let mut result;
        if mode < 20 {
            result = query(&mut b, value)?;
            if mode == 9 || mode == 19 {
                let other = query(&mut b, value)?;
                result = b.emit_add(u, result, other)?;
            }
        } else if mode == 32 {
            b.set_insert_location(InsertLocation::AtEnd(caller));
            let left = b.emit_block()?;
            let right = b.emit_block()?;
            let target = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let truth = b.get_bool_value(true)?;
            b.emit_if_else(truth, left, right, target)?;
            b.set_insert_location(InsertLocation::AtEnd(left));
            b.emit_branch(target, &[Some(g)])?;
            b.set_insert_location(InsertLocation::AtEnd(right));
            b.emit_branch(target, &[Some(g)])?;
            b.set_insert_location(InsertLocation::AtEnd(target));
            let p = b.emit_param(Some(s))?;
            result = query(&mut b, p)?;
        } else if (26..=28).contains(&mode) {
            b.set_insert_location(InsertLocation::AtEnd(caller));
            let target = b.emit_block()?;
            let end = if mode == 28 {
                Some(b.emit_block()?)
            } else {
                None
            };
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let args = [n, g, n].map(Some);
            if let Some(end) = end {
                b.emit_loop(target, end, target, &args)?;
            } else {
                b.emit_branch(target, &args)?;
            }
            b.set_insert_location(InsertLocation::AtEnd(target));
            b.emit_param(Some(u))?;
            let p = b.emit_param(Some(s))?;
            b.module_mut().set_source_loc(p, loc)?;
            b.emit_param(Some(u))?;
            if mode != 27 {
                b.add_name_hint_decoration(p, b"blockResource")?;
            }
            result = query(&mut b, p)?;
            if let Some(end) = end {
                b.emit_branch(end, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
            }
        } else {
            let before = if mode == 24 {
                Some(query(&mut b, g)?)
            } else {
                None
            };
            b.set_insert_location(InsertLocation::AtEnd(root));
            let f = b.create_func()?;
            let sig = b.get_func_type(u, &[u, s, s, u], None)?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            b.emit_block()?;
            b.emit_param(Some(u))?;
            let a = b.emit_param(Some(s))?;
            let c = b.emit_param(Some(s))?;
            b.emit_param(Some(u))?;
            b.module_mut().set_source_loc(a, loc)?;
            b.module_mut().set_source_loc(c, loc.offset(6))?;
            if mode != 21 {
                b.add_name_hint_decoration(a, b"input")?;
            }
            b.add_name_hint_decoration(c, b"second")?;
            let mut r = query(&mut b, if mode == 23 { c } else { a })?;
            if mode == 22 || mode == 23 {
                let extra = query(&mut b, if mode == 23 { a } else { c })?;
                r = b.emit_add(u, r, extra)?;
            }
            b.emit_return_value(Some(r))?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let mut args = [n, g, g, n].map(Some);
            result = b.emit_call(Some(u), f, &args)?;
            b.add_name_hint_decoration(result, b"read")?;
            if mode == 25 {
                let other = b.emit_call(Some(u), f, &args)?;
                result = b.emit_add(u, result, other)?;
            }
            if let Some(before) = before {
                result = b.emit_add(u, before, result)?;
            }
            if mode == 29 {
                let more = query(&mut b, g)?;
                result = b.emit_add(u, result, more)?;
            }
            if mode == 30 {
                let local = b.emit_var(s, None)?;
                b.emit_store(local, g)?;
                args[1] = Some(b.emit_load(local)?);
                let more = b.emit_call(Some(u), f, &args)?;
                result = b.emit_add(u, result, more)?;
            }
        }
        b.emit_return_value(Some(result))?;
        lower_binding_queries(&mut m, &mut sink)
            .unwrap_or_else(|err| panic!("mode {mode} {err:?}"));
        writeln!(output, "{}", sink.error_count()).unwrap();
        output.extend_from_slice(sink.output());
        for inst in m.children(root)? {
            if m.require(inst)?.op() == IrOp::Func {
                show_function(&m, inst, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-binding-queries")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_ray_payloads() -> Result<(), crate::ir::IrError> {
    use crate::{
        capability::{CapabilityName, CapabilitySet},
        ir::{
            IrBuilder, LayoutOffset, LayoutResourceKind, TypeLayoutBuilder, TypeLayoutShape,
            VarLayoutBuilder,
        },
        ir_ray_tracing_legalize::legalize_ray_tracing_payloads,
        ir_util::KnownBuiltinDeclName as Builtin,
        profile::{Profile, Stage},
        type_text_util::compile_target as t,
    };
    use spirv::Op;
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for format in [t::HLSL, t::DXIL, t::SPIRV, t::GLSL, t::CUDA_SOURCE] {
        let name: &[u8] = match format {
            t::SPIRV => b"spirv",
            t::GLSL => b"glsl",
            t::CUDA_SOURCE => b"cuda",
            _ => b"hlsl",
        };
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(name));
        for mode in 0..55 {
            writeln!(output, "case {format} {mode}").unwrap();
            let profile = Profile::look_up(if format == t::DXIL {
                b"sm_6_7"
            } else {
                b"sm_6_6"
            });
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let empty = b.create_struct_type()?;
            b.add_name_hint_decoration(empty, b"Empty")?;
            let record = b.create_struct_type()?;
            b.add_name_hint_decoration(record, b"Data")?;
            let key = b.create_struct_key()?;
            b.add_name_hint_decoration(key, b"member")?;
            b.create_struct_field(Some(record), key, i)?;
            if (10..=14).contains(&mode) {
                b.add_decoration(record, IrOp::RayPayloadDecoration, &[])?;
                let value = b.get_string_value(b"caller")?;
                if mode == 11 || mode == 13 {
                    b.add_decoration(key, IrOp::StageReadAccessDecoration, &[Some(value)])?;
                }
                if mode == 12 || mode == 13 {
                    b.add_decoration(key, IrOp::StageWriteAccessDecoration, &[Some(value)])?;
                }
            }
            let simple = b.get_func_type(i, &[], None)?;
            let caller = b.create_func()?;
            b.set_full_type(caller, simple)?;
            b.add_decoration(caller, IrOp::KeepAliveDecoration, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(caller));
            let entry = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(root));
            if mode < 17 || (48..=50).contains(&mode) {
                let stage = match mode {
                    1 | 4 | 6 => Stage::Callable,
                    7 | 8 => Stage::ClosestHit,
                    9 => Stage::Vertex,
                    16 | 48 | 49 => Stage::AnyHit,
                    _ => Stage::Miss,
                };
                let attr = matches!(mode, 7 | 8 | 16 | 48 | 49);
                let value = match mode {
                    0..=2 | 14 => empty,
                    5 | 6 | 8 | 10..=13 | 15 => record,
                    _ => i,
                };
                let ptr = b.get_type(
                    if mode == 48 {
                        IrOp::ByValueBorrowInParamType
                    } else if mode == 49 {
                        IrOp::PtrType
                    } else if attr {
                        IrOp::BorrowInParamType
                    } else {
                        IrOp::BorrowInOutParamType
                    },
                    &[Some(value)],
                )?;
                let ptr = if mode == 50 {
                    use crate::type_system_shared::{AccessQualifier, AddressSpace};
                    let layout = b.get_type(IrOp::Std430BufferLayoutType, &[])?;
                    b.get_pointer_type(
                        IrOp::BorrowInOutParamType,
                        value,
                        AccessQualifier::ReadWrite,
                        AddressSpace::StorageBuffer,
                        Some(layout),
                    )?
                } else {
                    ptr
                };
                let two = matches!(mode, 2 | 14 | 15);
                let extra = if mode == 14 {
                    record
                } else if mode == 15 {
                    empty
                } else {
                    value
                };
                let args = [ptr, b.get_type(IrOp::OutParamType, &[Some(extra)])?];
                let f = b.create_func()?;
                let sig = b.get_func_type(i, &args[..if two { 2 } else { 1 }], None)?;
                b.set_full_type(f, sig)?;
                let name = b.get_string_value(b"ray")?;
                let stage = b.get_default_int_value(i64::from(stage.raw()))?;
                b.add_decoration(
                    f,
                    IrOp::EntryPointDecoration,
                    &[stage, name, name].map(Some),
                )?;
                b.set_insert_location(InsertLocation::AtEnd(f));
                b.emit_block()?;
                let p = b.emit_param(Some(ptr))?;
                if two {
                    b.emit_param(Some(args[1]))?;
                }
                if attr {
                    let ty = TypeLayoutBuilder::new(TypeLayoutShape::Plain).build(&mut b)?;
                    let mut var = VarLayoutBuilder::new(ty);
                    var.find_or_add_resource_info(LayoutResourceKind::HitAttributes)?
                        .offset = LayoutOffset::from_raw(0);
                    let layout = var.build(&mut b)?;
                    b.add_layout_decoration(p, Some(layout))?;
                }
                let old = b.emit_load(p)?;
                if !attr {
                    b.emit_store(p, old)?;
                }
                b.emit_return_value(Some(zero))?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                let mut inputs = vec![Some(b.emit_var(value, None)?)];
                if two {
                    inputs.push(Some(b.emit_var(extra, None)?));
                }
                b.emit_call(Some(i), f, &inputs)?;
                if mode == 3 || mode == 16 {
                    b.emit_call(Some(i), f, &inputs)?;
                }
            } else if mode < 28 {
                let callable = mode <= 19;
                let report = mode == 20 || mode == 21;
                let value = match mode {
                    17 | 22 | 27 => empty,
                    19 | 21 | 24 | 26 => record,
                    _ => i,
                };
                let ptr = b.get_type(IrOp::BorrowInOutParamType, &[Some(value)])?;
                let params = [i, if report { i } else { ptr }, value];
                let len = if report { 3 } else { 2 };
                let f = b.create_func()?;
                let sig = b.get_func_type(i, &params[..len], None)?;
                b.set_full_type(f, sig)?;
                b.add_target_intrinsic_decoration(f, &CapabilitySet::default(), b"native", None)?;
                if callable {
                    b.add_known_builtin_decoration(f, Builtin::CallShader)?;
                }
                if report {
                    b.add_known_builtin_decoration(f, Builtin::ReportHit)?;
                }
                b.set_insert_location(InsertLocation::AtEnd(f));
                b.emit_block()?;
                for &ty in &params[..len] {
                    b.emit_param(Some(ty))?;
                }
                b.emit_return_value(Some(zero))?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                let local = b.emit_var(value, None)?;
                let mut args = [Some(zero), Some(local), None];
                if report {
                    args[1] = Some(zero);
                    args[2] = Some(b.emit_load(local)?);
                } else if !callable {
                    let op = if (25..=27).contains(&mode) {
                        IrOp::ForceVarIntoStructTemporarily
                    } else {
                        IrOp::ForceVarIntoRayPayloadStructTemporarily
                    };
                    let ty = b.module().require(local)?.full_type();
                    args[1] = Some(b.emit_inst(op, ty, &[Some(local)])?);
                }
                b.emit_call(Some(i), f, &args[..len])?;
                if mode == 23 {
                    b.emit_call(Some(i), f, &args[..2])?;
                }
            } else {
                let value = if mode == 45 { record } else { empty };
                let global = b.create_global_var(value, None)?;
                let decor = match mode {
                    29 => IrOp::VulkanRayPayloadInDecoration,
                    30 | 52 => IrOp::VulkanCallablePayloadDecoration,
                    31 => IrOp::VulkanCallablePayloadInDecoration,
                    _ => IrOp::VulkanRayPayloadDecoration,
                };
                if mode != 46 {
                    b.add_decoration(global, decor, &[Some(zero)])?;
                }
                b.add_name_hint_decoration(global, b"logical")?;
                b.add_decoration(caller, IrOp::DependsOnDecoration, &[Some(global)])?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                b.emit_load(global)?;
                b.emit_inst(
                    IrOp::GetVulkanRayTracingPayloadLocation,
                    Some(i),
                    &[Some(global)],
                )?;
                if mode >= 32 {
                    let logical = if mode == 44 || mode == 47 {
                        b.emit_var(value, None)?
                    } else {
                        global
                    };
                    let ops = [
                        Op::TraceRayKHR,
                        Op::ExecuteCallableKHR,
                        Op::TraceRayMotionNV,
                        Op::HitObjectTraceRayNV,
                        Op::HitObjectTraceRayEXT,
                        Op::HitObjectTraceReorderExecuteEXT,
                        Op::HitObjectTraceRayMotionNV,
                        Op::HitObjectTraceRayMotionEXT,
                        Op::HitObjectTraceMotionReorderExecuteEXT,
                        Op::HitObjectExecuteShaderNV,
                        Op::HitObjectExecuteShaderEXT,
                        Op::HitObjectReorderExecuteShaderEXT,
                    ];
                    let n = if mode < 44 {
                        mode - 32
                    } else {
                        usize::from(mode == 47 || mode == 52)
                    };
                    let assembly = b.emit_spirv_asm(Some(i))?;
                    b.set_insert_location(InsertLocation::AtEnd(assembly));
                    let word = b.get_default_int_value(ops[n] as i64)?;
                    let code = b.emit_spirv_asm_operand_literal(word)?;
                    let code = match mode {
                        51 => {
                            let en = b.emit_spirv_asm_operand_enum(word)?;
                            b.emit_global_value_ref(en)?
                        }
                        53 => b.emit_spirv_asm_operand_truncate()?,
                        54 => {
                            let nop = b.get_default_int_value(Op::Nop as i64)?;
                            b.emit_spirv_asm_operand_literal(nop)?
                        }
                        _ => code,
                    };
                    let operand = b.emit_spirv_asm_operand_inst(logical)?;
                    let operand = if mode == 52 {
                        b.emit_spirv_asm_operand_ray_callable_from_location(zero)?
                    } else {
                        operand
                    };
                    b.emit_spirv_asm_inst(code, &[Some(operand); 13])?;
                    if mode == 44 {
                        b.emit_spirv_asm_inst(code, &[Some(operand); 13])?;
                    }
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                }
            }
            b.emit_return_value(Some(zero))?;
            legalize_ray_tracing_payloads(&mut m, format, profile, &caps)
                .unwrap_or_else(|err| panic!("target {format} mode {mode} {err:?}"));
            for inst in m.children(root)? {
                if matches!(
                    m.require(inst)?.op(),
                    IrOp::Func | IrOp::StructType | IrOp::StructKey | IrOp::GlobalVar
                ) {
                    show_function(&m, inst, &sources, &mut output);
                }
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-ray-payloads")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_active_mask() -> Result<(), crate::ir::IrError> {
    use crate::{
        ir::{IrBuilder, IrError},
        ir_synthesize_active_mask::synthesize_active_mask,
        profile::Stage,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let mut output = Vec::new();
    for mode in 0..28 {
        writeln!(output, "case {mode}").unwrap();
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let u = b.get_type(IrOp::UIntType, &[])?;
        let cond = b.get_bool_value(true)?;
        let zero = b.get_int_value(u, 0)?;
        let one = b.get_int_value(u, 1)?;
        let two = b.get_int_value(u, 2)?;
        let sig = b.get_func_type(u, &[u], None)?;
        let make = |b: &mut IrBuilder<'_>| -> Result<_, IrError> {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let f = b.create_func()?;
            b.set_full_type(f, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(f));
            let entry = b.emit_block()?;
            let p = b.emit_param(Some(u))?;
            Ok((f, entry, p))
        };
        let query = |b: &mut IrBuilder<'_>| b.emit_inst(IrOp::WaveGetActiveMask, Some(u), &[]);
        let mark = |b: &mut IrBuilder<'_>, f| -> Result<_, IrError> {
            let name = b.get_string_value(b"main")?;
            let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
            b.add_decoration(
                f,
                IrOp::EntryPointDecoration,
                &[stage, name, name].map(Some),
            )
        };
        let (f, entry, p) = make(&mut b)?;
        if mode == 2 || mode == 9 {
            mark(&mut b, f)?;
        }
        if mode == 5 {
            b.add_decoration(f, IrOp::CudaKernelDecoration, &[])?;
        }
        if mode == 6 {
            b.add_decoration(f, IrOp::CudaHostDecoration, &[])?;
        }
        if mode < 8 {
            let mut result = if mode == 0 { p } else { query(&mut b)? };
            if mode == 1 || mode == 2 {
                let other = query(&mut b)?;
                result = b.emit_bit_and(u, result, other)?;
            }
            if mode == 7 {
                result = b.emit_call(Some(u), f, &[Some(result)])?;
            }
            b.emit_return_value(Some(result))?;
            if (3..=6).contains(&mode) {
                let (mid, _, arg) = make(&mut b)?;
                let mut call = b.emit_call(Some(u), f, &[Some(arg)])?;
                if mode == 4 {
                    call = b.emit_call(Some(u), f, &[Some(call)])?;
                }
                b.emit_return_value(Some(call))?;
                let (top, _, _) = make(&mut b)?;
                mark(&mut b, top)?;
                let call = b.emit_call(Some(u), mid, &[Some(zero)])?;
                b.emit_return_value(Some(call))?;
            }
        } else if mode < 17 || mode == 26 {
            let a = b.emit_block()?;
            let other = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_if_else(
                cond,
                a,
                if mode == 10 || mode == 11 { end } else { other },
                end,
            )?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            let val = query(&mut b)?;
            match mode {
                11 | 12 => b.emit_return_value(Some(val))?,
                13 => b.emit_unreachable()?,
                14 => b.emit_missing_return()?,
                15 => b.emit_branch(end, &[Some(val)])?,
                _ => b.emit_branch(end, &[])?,
            };
            b.set_insert_location(InsertLocation::AtEnd(other));
            if mode == 10 || mode == 11 {
                b.emit_unreachable()?;
            } else if mode == 15 {
                b.emit_branch(end, &[Some(p)])?;
            } else {
                if mode == 9 || mode == 16 {
                    query(&mut b)?;
                }
                b.emit_branch(end, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            if mode == 15 {
                b.emit_param(Some(u))?;
            }
            let result = if mode == 16 { p } else { query(&mut b)? };
            b.emit_return_value(Some(result))?;
        } else if mode < 21 || mode == 27 {
            let a = b.emit_block()?;
            let other = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            let cases = [
                one,
                a,
                two,
                match mode {
                    18 => a,
                    19 => end,
                    _ => other,
                },
            ]
            .map(Some);
            b.emit_switch(p, end, if mode == 20 { end } else { other }, &cases)?;
            b.set_insert_location(InsertLocation::AtEnd(a));
            query(&mut b)?;
            b.emit_branch(end, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(other));
            query(&mut b)?;
            b.emit_branch(end, &[])?;
            b.set_insert_location(InsertLocation::AtEnd(end));
            let result = query(&mut b)?;
            b.emit_return_value(Some(result))?;
        } else {
            let header = b.emit_block()?;
            let body = b.emit_block()?;
            let latch = b.emit_block()?;
            let end = b.emit_block()?;
            b.set_insert_location(InsertLocation::AtEnd(entry));
            b.emit_loop(
                header,
                end,
                if mode == 23 { header } else { latch },
                &[Some(p)],
            )?;
            b.set_insert_location(InsertLocation::AtEnd(header));
            let iter = b.emit_param(Some(u))?;
            query(&mut b)?;
            b.emit_if_else(cond, body, end, end)?;
            b.set_insert_location(InsertLocation::AtEnd(body));
            let val = query(&mut b)?;
            if mode == 22 {
                b.emit_return_value(Some(val))?;
            } else if mode == 24 {
                b.emit_if_else(cond, latch, end, latch)?;
            } else {
                b.emit_branch(latch, &[])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(latch));
            if mode == 22 {
                b.emit_unreachable()?;
            } else {
                query(&mut b)?;
                b.emit_branch(header, &[Some(iter)])?;
            }
            b.set_insert_location(InsertLocation::AtEnd(end));
            let result = if mode == 25 { p } else { query(&mut b)? };
            b.emit_return_value(Some(result))?;
        }
        if mode >= 26 {
            let term = m.block_terminator(entry)?.unwrap();
            m.set_operand(term, 0, None)?;
        }
        synthesize_active_mask(&mut m, None).unwrap_or_else(|err| panic!("mode {mode} {err:?}"));
        for inst in m.children(root)? {
            if m.require(inst)?.op() == IrOp::Func {
                show_function(&m, inst, &sources, &mut output);
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-active-mask")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_uninitialized_uses() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_use_uninitialized_values::{
            GeneratedResourceLocalUseEffect as Effect,
            check_for_using_uninitialized_generated_resource_local,
            check_for_using_uninitialized_values,
        },
        ir_util::KnownBuiltinDeclName as Builtin,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"uninitialized.slang".to_vec()),
        b"func\ntype\nkey\nstore\nload\nread\nreturn\n",
    );
    let start = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let loc = |offset: u32| SourceLoc::from_raw(start.raw() + offset);
    let mut output = Vec::new();
    for mode in 0..78 {
        writeln!(output, "case {mode}").unwrap();
        let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
        let mut m = IrModule::new();
        let root = m.root();
        let mut b = IrBuilder::new(&mut m);
        b.set_insert_location(InsertLocation::AtEnd(root));
        let i = b.get_type(IrOp::IntType, &[])?;
        let flag = b.get_type(IrOp::BoolType, &[])?;
        let zero = b.get_default_int_value(0)?;
        let yes = b.get_bool_value(true)?;
        let no = b.get_bool_value(false)?;
        let record = b.create_struct_type()?;
        b.add_name_hint_decoration(record, b"Data")?;
        let a = b.create_struct_key()?;
        b.add_name_hint_decoration(a, b"a")?;
        let d = b.create_struct_key()?;
        b.add_name_hint_decoration(d, b"d")?;
        if mode != 8 {
            let first = if mode == 9 {
                b.get_type(IrOp::PtrType, &[Some(record)])?
            } else {
                i
            };
            b.create_struct_field(Some(record), a, first)?;
            if mode != 9 {
                let second = if mode == 39 {
                    b.create_struct_type()?
                } else {
                    i
                };
                let field = b.create_struct_field(Some(record), d, second)?;
                if mode == 77 {
                    b.module_mut().set_operand(field, 0, None)?;
                }
            }
        }
        let ctor = (30..40).contains(&mode) || mode == 77;
        let result = if ctor { record } else { i };
        let param = b.get_type(
            if mode == 15 {
                IrOp::BorrowInOutParamType
            } else {
                IrOp::OutParamType
            },
            &[Some(i)],
        )?;
        let has_out = (10..20).contains(&mode) || (73..=75).contains(&mode);
        let param = if (73..=75).contains(&mode) {
            let op = match mode {
                73 => IrOp::VerticesType,
                74 => IrOp::IndicesType,
                _ => IrOp::PrimitivesType,
            };
            let count = b.get_default_int_value(3)?;
            let mesh = b.get_type(op, &[Some(i), Some(count)])?;
            b.get_type(IrOp::OutParamType, &[Some(mesh)])?
        } else {
            param
        };
        if mode == 66 {
            let gen_inst = b.emit_generic()?;
            b.set_insert_location(InsertLocation::AtEnd(gen_inst));
            b.emit_block()?;
        }
        let f = b.create_func()?;
        let sig = b.get_func_type(result, &[param][..usize::from(has_out)], None)?;
        b.set_full_type(f, sig)?;
        b.set_inst_source_loc(f, loc(0))?;
        if mode == 66 {
            b.emit_return_value(Some(f))?;
        }
        b.set_insert_location(InsertLocation::AtEnd(f));
        let entry = b.emit_block()?;
        let mut global = None;
        let mut resource = None;
        let mut effects = Vec::new();
        let read = |b: &mut IrBuilder<'_>, ptr, offset| -> Result<_, IrError> {
            let v = b.emit_load(ptr)?;
            b.set_inst_source_loc(v, loc(offset))?;
            Ok(v)
        };
        let finish = |b: &mut IrBuilder<'_>, v| -> Result<_, IrError> {
            let ret = b.emit_return_value(Some(v))?;
            b.set_inst_source_loc(ret, loc(30))
        };
        if mode < 10 {
            if mode == 6 || mode == 7 {
                let v = b.emit_load_from_uninitialized_memory(i)?;
                if mode == 7 {
                    b.add_name_hint_decoration(v, b"temp")?;
                }
                let add = b.emit_add(i, v, v)?;
                b.set_inst_source_loc(add, loc(25))?;
                finish(&mut b, add)?;
            } else {
                let v = b.emit_var(if mode >= 8 { record } else { i }, None)?;
                if mode != 0 {
                    b.add_name_hint_decoration(v, b"local")?;
                }
                if mode == 2 {
                    b.emit_store(v, zero)?;
                }
                if mode != 5 {
                    read(&mut b, v, 20)?;
                }
                if mode == 3 {
                    b.emit_store(v, zero)?;
                }
                if mode == 3 || mode == 4 {
                    read(&mut b, v, 25)?;
                }
                finish(&mut b, zero)?;
            }
        } else if has_out {
            let p = b.emit_param(Some(param))?;
            if mode != 10 {
                b.add_name_hint_decoration(p, b"outputValue")?;
            }
            if mode == 13 {
                b.emit_store(p, zero)?;
            }

            if mode == 16 {
                let op = b.get_default_int_value(i64::from(IrOp::Unmodified.raw()))?;
                b.add_decoration(f, IrOp::IntrinsicOpDecoration, &[Some(op)])?;
            }
            if (17..=19).contains(&mode) {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let callee = b.create_func()?;
                let formal = b.get_type(
                    match mode {
                        17 => IrOp::OutParamType,
                        18 => IrOp::RefParamType,
                        _ => IrOp::BorrowInParamType,
                    },
                    &[Some(i)],
                )?;
                let sig = b.get_func_type(i, &[formal], None)?;
                b.set_full_type(callee, sig)?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                let call = b.emit_call(Some(i), callee, &[Some(p)])?;
                b.set_inst_source_loc(call, loc(14))?;
            }
            if mode != 11 && mode < 73 {
                read(&mut b, p, 20)?;
            }
            if mode == 12 {
                b.emit_store(p, zero)?;
            }
            if mode == 14 {
                b.emit_generic_asm(b"code")?;
            } else {
                finish(&mut b, zero)?;
            }
        } else if mode < 30 {
            b.set_insert_location(InsertLocation::AtEnd(root));
            let g = b.create_global_var(i, None)?;
            global = Some(g);
            b.add_name_hint_decoration(g, b"sharedValue")?;
            if mode == 21 || mode == 22 {
                b.add_decoration(g, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])?;
            }
            if mode == 23 {
                b.add_decoration(g, IrOp::GlobalInputDecoration, &[])?;
            }
            if mode == 24 {
                b.add_decoration(g, IrOp::VulkanHitAttributesDecoration, &[])?;
            }
            if mode == 25 {
                let text = b.get_string_value(b"TEXCOORD")?;
                b.add_decoration(g, IrOp::SemanticDecoration, &[Some(text), Some(zero)])?;
            }
            if (26..=28).contains(&mode) {
                let text = b.get_string_value(b"external")?;
                b.add_decoration(g, IrOp::ExternCppDecoration, &[Some(text)])?;
            }
            if mode == 27 {
                b.add_decoration(g, IrOp::PublicDecoration, &[])?;
            }
            if mode == 28 {
                b.add_decoration(g, IrOp::HLSLExportDecoration, &[])?;
            }
            if mode == 29 {
                b.set_insert_location(InsertLocation::AtEnd(g));
                b.emit_block()?;
                b.emit_return_value(Some(zero))?;
            }
            b.set_insert_location(InsertLocation::AtEnd(entry));
            read(&mut b, g, 20)?;
            if mode == 22 {
                b.emit_store(g, zero)?;
            }
            finish(&mut b, zero)?;
        } else if ctor {
            let synthesized = (34..=38).contains(&mode);
            b.add_decoration(
                f,
                IrOp::ConstructorDecoration,
                &[Some(if synthesized { yes } else { no })],
            )?;
            if mode == 35 || mode == 37 {
                b.set_inst_source_loc(record, loc(5))?;
            }
            if mode == 35 || mode == 38 {
                b.set_inst_source_loc(d, loc(10))?;
            }
            let v = b.emit_var(record, None)?;
            if mode != 30 {
                let field = b.emit_field_address(v, a)?;
                b.emit_store(field, zero)?;
            }
            if mode == 32 {
                let field = b.emit_field_address(v, d)?;
                b.emit_store(field, zero)?;
            }
            if mode == 33 {
                let poison = b.get_poison(record)?;
                b.emit_store(v, poison)?;
            }
            let value = read(&mut b, v, 20)?;
            finish(&mut b, value)?;
            if synthesized && mode != 34 {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let caller = b.create_func()?;
                let sig = b.get_func_type(record, &[], None)?;
                b.set_full_type(caller, sig)?;
                b.set_insert_location(InsertLocation::AtEnd(caller));
                b.emit_block()?;
                let call = b.emit_call(Some(record), f, &[])?;
                b.emit_return_value(Some(call))?;
            }
        } else if mode == 76 {
            let v = b.emit_var(i, None)?;
            resource = Some(v);
            let value = read(&mut b, v, 20)?;
            effects.push(Effect {
                pointer_use: UseId {
                    user: value,
                    slot: UseSlot::Operand(0),
                },
                reads_value: true,
                may_write_value: false,
                stops_uninitialized_state_propagation: false,
            });
            let untyped = b.get_type(IrOp::PtrType, &[None])?;
            b.set_full_type(v, untyped)?;
            finish(&mut b, value)?;
        } else if mode >= 66 {
            let v = b.emit_var(i, None)?;
            b.add_name_hint_decoration(v, b"object")?;
            let ptr = b.module().require(v)?.full_type().unwrap();
            if mode == 67 || mode == 68 {
                if mode == 68 {
                    read(&mut b, v, 14)?;
                }
                let assembly = b.emit_spirv_asm(Some(i))?;
                b.set_insert_location(InsertLocation::AtEnd(assembly));
                b.emit_spirv_asm_operand_inst(v)?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
            } else if mode == 69 {
                let undef = b.emit_load_from_uninitialized_memory(i)?;
                let store = b.emit_store(v, undef)?;
                b.set_inst_source_loc(store, loc(14))?;
            } else if mode == 70 {
                let dst = b.emit_var(ptr, None)?;
                b.emit_store(dst, v)?;
            } else if mode >= 71 {
                resource = Some(v);
                b.set_insert_location(InsertLocation::AtEnd(root));
                let f2 = b.create_func()?;
                let sig = b.get_func_type(i, &[ptr, ptr], None)?;
                b.set_full_type(f2, sig)?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                let call = b.emit_call(Some(i), f2, &[Some(v), Some(v)])?;
                b.set_inst_source_loc(call, loc(14))?;
                for slot in 1..=2 {
                    effects.push(Effect {
                        pointer_use: UseId {
                            user: call,
                            slot: UseSlot::Operand(slot),
                        },
                        reads_value: true,
                        may_write_value: true,
                        stops_uninitialized_state_propagation: slot == 2 && mode == 72,
                    });
                }
            }
            let value = read(&mut b, v, 20)?;
            if resource.is_some() {
                effects.push(Effect {
                    pointer_use: UseId {
                        user: value,
                        slot: UseSlot::Operand(0),
                    },
                    reads_value: true,
                    may_write_value: false,
                    stops_uninitialized_state_propagation: false,
                });
            }
            finish(&mut b, value)?;
        } else {
            let v = b.emit_var(i, None)?;
            if mode != 59 {
                b.add_name_hint_decoration(v, b"value")?;
            }
            let mut effect =
                |user, reads_value, may_write_value, stops_uninitialized_state_propagation| {
                    effects.push(Effect {
                        pointer_use: UseId {
                            user,
                            slot: UseSlot::Operand(0),
                        },
                        reads_value,
                        may_write_value,
                        stops_uninitialized_state_propagation,
                    });
                };
            if (50..60).contains(&mode) {
                resource = Some(v);
            }
            if matches!(mode, 49 | 58 | 59) {
                let head = b.emit_block()?;
                let body = b.emit_block()?;
                let end = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                b.emit_loop(head, end, body, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(head));
                b.emit_if_else(yes, body, end, end)?;
                b.set_insert_location(InsertLocation::AtEnd(body));
                effect(b.emit_store(v, zero)?, false, mode == 59, mode != 59);
                b.emit_branch(head, &[])?;
                b.set_insert_location(InsertLocation::AtEnd(end));
                let value = read(&mut b, v, 20)?;
                effect(value, true, false, false);
                finish(&mut b, value)?;
            } else if (50..=55).contains(&mode) {
                if mode == 53 {
                    effect(read(&mut b, v, 14)?, true, false, false);
                }
                if mode != 50 {
                    effect(
                        b.emit_store(v, zero)?,
                        mode == 54,
                        mode == 51 || mode == 55,
                        mode != 51 && mode != 55,
                    );
                }
                let value = read(&mut b, v, 20)?;
                effect(value, true, false, false);
                if mode == 55 {
                    effect(read(&mut b, v, 25)?, true, true, true);
                }
                finish(&mut b, value)?;
            } else {
                let mut cond = yes;
                let mut broadcast = None;
                if mode >= 60 {
                    b.set_insert_location(InsertLocation::AtEnd(root));
                    let elect = b.create_func()?;
                    let sig = b.get_func_type(flag, &[], None)?;
                    b.set_full_type(elect, sig)?;
                    b.add_known_builtin_decoration(elect, Builtin::WaveIsFirstLane)?;
                    let func = b.create_func()?;
                    let sig = b.get_func_type(i, &[i], None)?;
                    b.set_full_type(func, sig)?;
                    b.add_known_builtin_decoration(func, Builtin::WaveReadLaneFirst)?;
                    broadcast = Some(func);
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                    cond = b.emit_call(Some(flag), elect, &[])?;
                }
                let left = b.emit_block()?;
                let right = b.emit_block()?;
                let join = b.emit_block()?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
                b.emit_if_else(cond, left, right, join)?;
                let phi = mode == 43 || mode == 44;
                let test = (45..=48).contains(&mode);
                b.set_insert_location(InsertLocation::AtEnd(left));
                if mode != 42 && !phi && mode != 63 && mode != 65 {
                    effect(b.emit_store(v, zero)?, false, true, mode != 57);
                }
                let lhs = if phi { v } else { yes };
                let n = usize::from(phi || test);
                b.emit_branch(join, &[Some(lhs)][..n])?;
                b.set_insert_location(InsertLocation::AtEnd(right));
                if mode == 41 || mode == 56 || mode == 65 {
                    effect(b.emit_store(v, zero)?, false, false, true);
                }
                let mut rhs = if mode == 45 || mode == 47 { no } else { yes };
                if phi {
                    rhs = v;
                    if mode == 44 {
                        let other = b.emit_var(i, None)?;
                        b.emit_store(other, zero)?;
                        rhs = other;
                    }
                }
                b.emit_branch(join, &[Some(rhs)][..n])?;
                b.set_insert_location(InsertLocation::AtEnd(join));
                let mut ptr = v;
                if phi {
                    let ty = b.module().require(v)?.full_type();
                    ptr = b.emit_param(ty)?;
                }
                if test {
                    let p = b.emit_param(Some(flag))?;
                    let t = b.emit_block()?;
                    let n = b.emit_block()?;
                    let end = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(join));
                    b.emit_if_else(p, t, n, end)?;
                    b.set_insert_location(InsertLocation::AtEnd(t));
                    if mode <= 46 {
                        read(&mut b, v, 20)?;
                    }
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(n));
                    if mode >= 47 {
                        read(&mut b, v, 20)?;
                    }
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(end));
                    finish(&mut b, zero)?;
                } else {
                    let mut value = read(&mut b, ptr, 20)?;
                    effect(value, true, false, false);
                    if mode == 61 {
                        b.emit_add(i, value, zero)?;
                    }
                    if mode == 64 {
                        b.emit_inst(IrOp::IsInt, Some(flag), &[Some(value)])?;
                    }
                    if let Some(broadcast) = broadcast
                        && mode != 62
                    {
                        value = b.emit_call(Some(i), broadcast, &[Some(value)])?;
                    }
                    finish(&mut b, value)?;
                }
            }
        }
        let result = if let Some(v) = resource {
            check_for_using_uninitialized_generated_resource_local(&m, f, v, &effects, &mut sink)
        } else {
            check_for_using_uninitialized_values(&mut m, &mut sink)
        };
        result.unwrap_or_else(|e| panic!("mode {mode} {e:?}"));
        let written = if let Some(g) = global {
            m.find_decoration(
                g,
                IrOp::UninitializedGlobalCheckFoundPossibleWriteDecoration,
            )?
            .is_some()
        } else {
            false
        };
        writeln!(output, "{} {}", sink.error_count(), u8::from(written)).unwrap();
        output.extend_from_slice(sink.output());
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-uninitialized-uses")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_resource_globals() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        capability::CapabilitySet,
        diagnostic_sink::DiagnosticSink,
        ir::{IrBuilder, IrError},
        ir_legalize_resource_globals::legalize_resource_global_vars,
        profile::Stage,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"resource.slang".to_vec()),
        b"global\nentry\nhelper\ncall\nread\nwrite\n",
    );
    let start = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let loc = |offset: u32| SourceLoc::from_raw(start.raw() + offset);
    let mut output = Vec::new();
    let caps = CapabilitySet::default();
    for mode in 0..73 {
        for check in 0..2 {
            writeln!(output, "case {mode} {check}").unwrap();
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let i = b.get_type(IrOp::IntType, &[])?;
            let zero = b.get_default_int_value(0)?;
            let one = b.get_default_int_value(1)?;
            let truth = b.get_bool_value(true)?;
            let s = if mode == 0 {
                i
            } else {
                b.get_type(IrOp::SamplerStateType, &[])?
            };
            let array = (44..=48).contains(&mode);
            let ty = if array {
                let n = b.get_default_int_value(2)?;
                b.get_array_type(s, Some(n), None)?
            } else {
                s
            };
            let input = b.create_global_param(Some(ty))?;
            b.add_name_hint_decoration(input, b"input")?;
            let object = b.create_global_param(Some(s))?;
            b.add_name_hint_decoration(object, b"element")?;
            let make_global = |b: &mut IrBuilder<'_>, name: &[u8]| -> Result<_, IrError> {
                let g = b.create_global_var(ty, None)?;
                b.set_inst_source_loc(g, loc(0))?;
                b.add_name_hint_decoration(g, name)?;
                if mode != 1 {
                    b.add_decoration(g, IrOp::FileOrNamespaceScopeMutableVarDecoration, &[])?;
                }
                Ok(g)
            };
            let g = make_global(&mut b, b"state")?;
            let second = if matches!(mode, 20 | 21 | 59 | 65) {
                Some(make_global(&mut b, b"more")?)
            } else {
                None
            };
            if matches!(mode, 6 | 21 | 60) {
                b.add_decoration(
                    g,
                    IrOp::UninitializedGlobalCheckFoundPossibleWriteDecoration,
                    &[],
                )?;
            }
            let sig = b.get_func_type(i, &[], None)?;
            let main = b.create_func()?;
            b.set_full_type(main, sig)?;
            b.set_inst_source_loc(main, loc(7))?;
            b.add_name_hint_decoration(main, b"main")?;
            if mode == 9 || mode == 67 {
                b.add_decoration(main, IrOp::CudaKernelDecoration, &[])?;
            } else {
                let name = b.get_string_value(b"main")?;
                let stage = b.get_default_int_value(i64::from(Stage::Compute.raw()))?;
                b.add_decoration(
                    main,
                    IrOp::EntryPointDecoration,
                    &[stage, name, name].map(Some),
                )?;
            }
            b.set_insert_location(InsertLocation::AtEnd(main));
            let entry = b.emit_block()?;
            let read = |b: &mut IrBuilder<'_>, p| -> Result<_, IrError> {
                let v = b.emit_load(p)?;
                b.set_inst_source_loc(v, loc(25))?;
                Ok(v)
            };
            let write = |b: &mut IrBuilder<'_>, p, v: InstId| -> Result<_, IrError> {
                let st = b.emit_store(p, v)?;
                b.set_inst_source_loc(st, loc(30))
            };
            let call = |b: &mut IrBuilder<'_>, f, arg: Option<InstId>| -> Result<_, IrError> {
                let c = b.emit_call(Some(i), f, &[arg][..usize::from(arg.is_some())])?;
                b.set_inst_source_loc(c, loc(20))?;
                b.add_name_hint_decoration(c, b"invoke")?;
                Ok(c)
            };
            let mut result = zero;
            if mode >= 70 {
                let ty = b.get_type(IrOp::PtrType, &[Some(i)])?;
                let address = b.emit_bit_cast(ty, g)?;
                if mode == 70 {
                    let store = b.emit_atomic_store(address, one, zero)?;
                    b.set_inst_source_loc(store, loc(30))?;
                }
                let args = [Some(address), Some(one)];
                result = b.emit_inst(
                    if mode == 72 {
                        IrOp::AtomicAdd
                    } else {
                        IrOp::AtomicLoad
                    },
                    Some(i),
                    &args[..if mode == 72 { 2 } else { 1 }],
                )?;
                b.set_inst_source_loc(result, loc(25))?;
            } else if matches!(mode, 66 | 67 | 69) {
                read(&mut b, g)?;
                b.set_insert_location(InsertLocation::AtEnd(root));
                let launcher = b.create_func()?;
                b.set_full_type(launcher, sig)?;
                b.set_insert_location(InsertLocation::AtEnd(launcher));
                b.emit_block()?;
                if mode == 67 {
                    b.emit_cuda_kernel_launch(main, one, one, zero, None)?;
                } else {
                    b.emit_dispatch_kernel(
                        Some(i),
                        main,
                        one,
                        one,
                        &[Some(main)][..usize::from(mode == 69)],
                    )?;
                }
                b.emit_return_value(Some(zero))?;
                b.set_insert_location(InsertLocation::AtEnd(entry));
            } else if mode < 10 {
                if mode == 5 {
                    read(&mut b, g)?;
                }
                if matches!(mode, 3..=5 | 9) {
                    write(&mut b, g, input)?;
                }
                if mode == 7 {
                    let flag = b.get_type(IrOp::BoolType, &[])?;
                    b.emit_inst(IrOp::IsInt, Some(flag), &[Some(g)])?;
                } else if mode != 3 && mode != 8 {
                    read(&mut b, g)?;
                }
            } else if matches!(mode,10..=23|30..=33|65|68) {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let mut f = b.create_func()?;
                b.set_full_type(f, sig)?;
                b.set_inst_source_loc(f, loc(13))?;
                b.add_name_hint_decoration(f, b"helper")?;
                if mode == 68 {
                    let src = b.emit_debug_source(b"resource.slang", b"helper", false)?;
                    let name = b.get_string_value(b"helper")?;
                    let scope = b.emit_debug_function(name, one, zero, src, sig, None)?;
                    b.add_decoration(f, IrOp::DebugFuncDecoration, &[Some(scope)])?;
                }
                if mode == 30 || mode == 33 {
                    b.add_decoration(f, IrOp::KeepAliveDecoration, &[])?;
                }
                if mode == 31 || mode == 33 {
                    b.add_target_intrinsic_decoration(f, &caps, b"native", None)?;
                }
                b.set_insert_location(InsertLocation::AtEnd(f));
                let body = b.emit_block()?;
                if mode == 12 || mode == 23 {
                    read(&mut b, g)?;
                }
                if matches!(mode, 14..=17 | 65) {
                    let a = b.emit_block()?;
                    let other = b.emit_block()?;
                    let end = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(body));
                    b.emit_if_else(truth, a, other, end)?;
                    b.set_insert_location(InsertLocation::AtEnd(a));
                    write(&mut b, g, input)?;
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(other));
                    if mode == 15 {
                        write(&mut b, g, input)?;
                    }
                    if mode == 16 {
                        b.emit_unreachable()?;
                    } else {
                        b.emit_branch(end, &[])?;
                    }
                    b.set_insert_location(InsertLocation::AtEnd(end));
                    if mode == 17 {
                        read(&mut b, g)?;
                    }
                } else if mode == 22 {
                    let flag = b.get_type(IrOp::BoolType, &[])?;
                    b.emit_inst(IrOp::IsInt, Some(flag), &[Some(g)])?;
                } else {
                    if matches!(mode, 11..=13 | 18 | 20 | 23) {
                        write(&mut b, g, input)?;
                    }
                    if !matches!(mode, 11 | 18 | 20) {
                        read(&mut b, g)?;
                    }
                    if mode == 23 {
                        call(&mut b, f, None)?;
                    }
                }
                if let Some(second) = second {
                    read(&mut b, second)?;
                    if mode != 20 {
                        write(&mut b, second, input)?;
                    }
                }
                if mode == 32 {
                    b.emit_generic_asm(b"native")?;
                } else {
                    b.emit_return_value(Some(zero))?;
                }
                if matches!(mode, 18 | 19 | 65) {
                    b.set_insert_location(InsertLocation::AtEnd(root));
                    let mid = b.create_func()?;
                    b.set_full_type(mid, sig)?;
                    b.set_insert_location(InsertLocation::AtEnd(mid));
                    b.emit_block()?;
                    if mode == 19 {
                        write(&mut b, g, input)?;
                    }
                    let c = call(&mut b, f, None)?;
                    b.emit_return_value(Some(c))?;
                    f = mid;
                }
                b.set_insert_location(InsertLocation::AtEnd(entry));
                result = call(&mut b, f, None)?;
                if mode == 21 {
                    let c = call(&mut b, f, None)?;
                    result = b.emit_add(i, result, c)?;
                }
                if matches!(mode, 11 | 14..=16 | 18 | 20 | 65) {
                    read(&mut b, g)?;
                }
            } else if mode < 37 {
                if mode == 24 || mode == 29 {
                    b.add_decoration(g, IrOp::PublicDecoration, &[])?;
                }
                if mode == 25 {
                    b.add_decoration(g, IrOp::KeepAliveDecoration, &[])?;
                }
                if mode == 26 || mode == 29 {
                    b.set_insert_location(InsertLocation::AtEnd(root));
                    read(&mut b, g)?;
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                }
                if mode == 27 || mode == 29 {
                    b.add_decoration(main, IrOp::DependsOnDecoration, &[Some(g)])?;
                }
                if mode == 28 {
                    let decor = b.module().find_decoration(g, IrOp::NameHintDecoration)?;
                    b.add_decoration(main, IrOp::DependsOnDecoration, &[decor])?;
                }
                if mode == 34 {
                    b.add_decoration(main, IrOp::PatchConstantFuncDecoration, &[Some(main)])?;
                }
                if mode == 35 {
                    b.add_target_intrinsic_decoration(main, &caps, b"native", None)?;
                }
                if mode == 36 {
                    b.add_decoration(main, IrOp::DispatchFuncDecoration, &[Some(main)])?;
                }
                read(&mut b, g)?;
            } else if mode < 44 {
                let mut address = g;
                let ptr = b.module().require(g)?.full_type().unwrap();
                if mode == 37 || mode == 38 {
                    address = b.emit_get_offset_ptr(g, if mode == 37 { zero } else { one })?;
                }
                if mode == 39 {
                    address = b.emit_bit_cast(ptr, g)?;
                }
                if mode == 40 {
                    let dest = b.get_type(IrOp::PtrType, &[Some(i)])?;
                    address = b.emit_bit_cast(dest, g)?;
                }
                if mode == 41 {
                    address = b.emit_out_implicit_cast(ptr, g)?;
                }
                if mode == 42 {
                    let dst = b.emit_var(ptr, None)?;
                    write(&mut b, dst, g)?;
                }
                if mode == 43 {
                    address = b.emit_in_out_implicit_cast(ptr, g)?;
                }
                if address != g {
                    b.set_inst_source_loc(address, loc(13))?;
                }
                read(&mut b, address)?;
                if mode == 41 || mode == 43 {
                    write(&mut b, address, input)?;
                }
            } else if array {
                if mode == 45 {
                    write(&mut b, g, input)?;
                }
                let part = b.emit_element_address(g, zero)?;
                if mode != 47 {
                    write(&mut b, part, object)?;
                }
                if mode == 48 {
                    write(&mut b, g, input)?;
                }
                if mode != 46 {
                    read(&mut b, part)?;
                }
            } else if mode <= 60 {
                b.set_insert_location(InsertLocation::AtEnd(root));
                let op = match mode {
                    49 => IrOp::OutParamType,
                    50 | 59 => IrOp::BorrowInOutParamType,
                    51 => IrOp::RefParamType,
                    56 => IrOp::PtrType,
                    58 => IrOp::ByValueBorrowInParamType,
                    _ => IrOp::BorrowInParamType,
                };
                let param = b.get_type(op, &[Some(s)])?;
                let f = b.create_func()?;
                let ty = b.get_func_type(i, &[param], None)?;
                b.set_full_type(f, ty)?;
                b.set_inst_source_loc(f, loc(13))?;
                b.add_name_hint_decoration(f, b"touch")?;
                if mode == 57 {
                    b.add_target_intrinsic_decoration(f, &caps, b"native", None)?;
                }
                if mode != 55 {
                    b.set_insert_location(InsertLocation::AtEnd(f));
                    b.emit_block()?;
                    let p = b.emit_param(Some(param))?;
                    if mode != 49 {
                        read(&mut b, p)?;
                    }
                    if matches!(mode, 49..=51 | 54) {
                        write(&mut b, p, input)?;
                    }
                    if matches!(mode, 53 | 54 | 60) {
                        read(&mut b, g)?;
                    }
                    if mode == 59 {
                        write(&mut b, second.unwrap(), input)?;
                    }
                    if mode == 56 {
                        let dst = b.emit_var(param, None)?;
                        write(&mut b, dst, p)?;
                    }
                    b.emit_return_value(Some(zero))?;
                }
                b.set_insert_location(InsertLocation::AtEnd(entry));
                result = call(&mut b, f, Some(g))?;
                read(&mut b, g)?;
            } else {
                if mode == 61 {
                    b.add_decoration(g, IrOp::DependsOnDecoration, &[Some(g)])?;
                }
                if mode == 62 {
                    b.add_decoration(g, IrOp::ExternCDecoration, &[])?;
                    read(&mut b, g)?;
                }
                if mode == 63 {
                    let left = b.emit_block()?;
                    let right = b.emit_block()?;
                    let end = b.emit_block()?;
                    b.set_insert_location(InsertLocation::AtEnd(entry));
                    b.emit_if_else(truth, left, right, end)?;
                    b.set_insert_location(InsertLocation::AtEnd(left));
                    write(&mut b, g, input)?;
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(right));
                    b.emit_branch(end, &[])?;
                    b.set_insert_location(InsertLocation::AtEnd(end));
                    read(&mut b, g)?;
                }
                if mode == 64 {
                    let p = b.emit_get_offset_ptr(g, zero)?;
                    write(&mut b, p, input)?;
                    read(&mut b, g)?;
                }
            }
            b.emit_return_value(Some(result))?;
            legalize_resource_global_vars(&mut m, &caps, check != 0, &mut sink)
                .unwrap_or_else(|e| panic!("mode {mode} check {check} {e:?}"));
            writeln!(output, "{}", sink.error_count()).unwrap();
            output.extend_from_slice(sink.output());
            for inst in m.children(root)? {
                if matches!(
                    m.require(inst)?.op(),
                    IrOp::Func | IrOp::GlobalVar | IrOp::Load | IrOp::DebugFunction
                ) {
                    show_function(&m, inst, &sources, &mut output);
                }
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-resource-globals")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native IR module probe"]
fn native_and_rust_match_byte_address_legalization() -> Result<(), crate::ir::IrDiagnosticError> {
    use crate::{
        compiler_options::{
            CompilerOptionSet, MATRIX_LAYOUT_COLUMN_MAJOR, MATRIX_LAYOUT_ROW_MAJOR,
        },
        diagnostic_sink::DiagnosticSink,
        ir::IrBuilder,
        ir_byte_address_legalize::{
            ByteAddressBufferLegalizationOptions, legalize_byte_address_buffer_ops,
        },
        ir_layout::LayoutTarget,
        type_text_util::compile_target as t,
    };
    use std::io::Write as _;
    let sources = SourceManager::default();
    let file = sources.create_source_file_with_string(
        PathInfo::from_string(b"buffer.slang".to_vec()),
        b"offset\nstore\n",
    );
    let start = sources
        .create_source_view(file, None, SourceLoc::default())
        .read()
        .unwrap()
        .range()
        .begin;
    let mut output = Vec::new();
    for policy in 0..6 {
        for mode in 0..if policy == 3 { 61 } else { 30 } {
            writeln!(output, "case {policy} {mode}").unwrap();
            let format = if mode == 47 {
                t::CUDA_SOURCE
            } else if policy == 2 {
                t::WGSL
            } else if policy == 4 || mode == 48 {
                t::HOST_LLVM_IR
            } else {
                t::SPIRV
            };
            let mut target = LayoutTarget::new(format, &CompilerOptionSet::default());
            target.bindless_texture_nv = matches!(mode, 55 | 56);
            let mut sink = DiagnosticSink::new(Some(sources.clone()), None);
            let opt = ByteAddressBufferLegalizationOptions {
                scalarize_vector_load_store: matches!(policy, 1 | 2),
                use_bit_cast_from_uint: matches!(policy, 1 | 2),
                translate_to_structured_buffer_ops: (policy == 3 && !matches!(mode, 46 | 51 | 52))
                    || policy == 5,
                lower_basic_type_ops: matches!(policy, 1 | 2),
                load_half_from_32_bit_words: policy == 2,
                minimum_store_scalar_size: if policy == 2 { 4 } else { 0 },
                treat_get_equivalent_structured_buffer_as_get_this: mode == 45,
            };
            let mut m = IrModule::new();
            let root = m.root();
            let mut b = IrBuilder::new(&mut m);
            b.set_insert_location(InsertLocation::AtEnd(root));
            let u = b.get_type(IrOp::UIntType, &[])?;
            let f = b.get_type(IrOp::FloatType, &[])?;
            let h = b.get_type(IrOp::HalfType, &[])?;
            let two = b.get_default_int_value(2)?;
            let three = b.get_default_int_value(3)?;
            let ty = match mode {
                0 => u,
                1 => b.get_type(IrOp::IntType, &[])?,
                2 => b.get_type(IrOp::Int8Type, &[])?,
                3 => b.get_type(IrOp::UInt16Type, &[])?,
                4 => h,
                5 => b.get_type(IrOp::BoolType, &[])?,
                6 => b.get_type(IrOp::Int64Type, &[])?,
                7 | 8 => b.get_type(IrOp::DoubleType, &[])?,
                9 => b.get_type(IrOp::RawPointerType, &[])?,
                10..=13 => b.get_vector_type(f, mode - 8)?,
                14 => {
                    let flag = b.get_type(IrOp::BoolType, &[])?;
                    b.get_vector_type(flag, 3)?
                }
                15 => b.get_vector_type(h, 3)?,
                16 | 17 => b.get_array_type(f, Some(three), None)?,
                18..=20 => {
                    let layout = b.get_default_int_value(i64::from(if mode == 18 {
                        MATRIX_LAYOUT_ROW_MAJOR
                    } else {
                        MATRIX_LAYOUT_COLUMN_MAJOR
                    }))?;
                    b.get_type(
                        IrOp::MatrixType,
                        &[if mode == 20 { h } else { f }, three, two, layout].map(Some),
                    )?
                }
                21 | 22 => {
                    let s = b.create_struct_type()?;
                    let key = b.create_struct_key()?;
                    b.create_struct_field(Some(s), key, u)?;
                    let key = b.create_struct_key()?;
                    let vec = b.get_vector_type(f, 3)?;
                    b.create_struct_field(Some(s), key, vec)?;
                    let key = b.create_struct_key()?;
                    let array =
                        b.get_array_type(if mode == 21 { h } else { f }, Some(two), None)?;
                    b.create_struct_field(Some(s), key, array)?;
                    s
                }
                23 | 24 => b.get_vector_type(f, 4)?,
                28 => b.get_type(IrOp::UInt64Type, &[])?,
                29 => b.get_type(IrOp::PtrType, &[Some(u)])?,
                30 | 55 | 56 => {
                    let s = b.get_type(
                        if mode == 56 {
                            IrOp::HLSLByteAddressBufferType
                        } else {
                            IrOp::SamplerStateType
                        },
                        &[],
                    )?;
                    b.get_type(IrOp::DescriptorHandleType, &[Some(s)])?
                }
                _ => f,
            };
            let raw = b.get_type(
                match mode {
                    31 => IrOp::HLSLByteAddressBufferType,
                    32 => IrOp::HLSLRasterizerOrderedByteAddressBufferType,
                    33 => IrOp::HLSLUnsizedByteAddressBufferType,
                    34 | 47 | 48 => IrOp::HLSLUnsizedRWByteAddressBufferType,
                    _ => IrOp::HLSLRWByteAddressBufferType,
                },
                &[],
            )?;
            let mut container = raw;
            if matches!(mode, 53 | 54) {
                container = b.get_array_type_base(IrOp::UnsizedArrayType, raw, None, None)?;
            }
            if matches!(mode, 35 | 36 | 52 | 41) {
                container = b.get_array_type(raw, Some(two), None)?;
            }
            if matches!(mode, 36 | 52) {
                container = b.get_array_type(container, Some(three), None)?;
            }
            let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
            let view = b.get_type(
                if matches!(mode, 47 | 48) {
                    IrOp::HLSLUnsizedRWStructuredBufferType
                } else {
                    IrOp::HLSLRWStructuredBufferType
                },
                &[f, layout].map(Some),
            )?;
            if mode == 49 {
                container = view;
            }
            let global = b.create_global_param(Some(container))?;
            b.add_name_hint_decoration(global, b"buffer")?;
            if matches!(mode, 40 | 41) {
                let one = b.get_default_int_value(1)?;
                b.add_decoration(global, IrOp::MemoryQualifierSetDecoration, &[Some(one)])?;
                b.add_decoration(global, IrOp::KeepAliveDecoration, &[])?;
                let name = b.get_string_value(b"exported")?;
                b.add_decoration(global, IrOp::ExportDecoration, &[Some(name)])?;
            }
            let retained = if matches!(mode, 59 | 60) {
                let marker = if mode == 59 {
                    b.add_decoration(global, IrOp::KeepAliveDecoration, &[])?
                } else {
                    b.module()
                        .find_decoration(global, IrOp::NameHintDecoration)?
                        .unwrap()
                };
                let other = b.create_global_var(u, None)?;
                Some((
                    b.add_decoration(other, IrOp::DependsOnDecoration, &[Some(marker)])?,
                    marker,
                ))
            } else {
                None
            };
            let func = b.create_func()?;
            let formal = if matches!(mode, 42 | 46) { raw } else { u };
            let void = b.get_type(IrOp::VoidType, &[])?;
            let sig = b.get_func_type(void, &[formal], None)?;
            b.set_full_type(func, sig)?;
            b.set_insert_location(InsertLocation::AtEnd(func));
            b.emit_block()?;
            let param = b.emit_param(Some(formal))?;
            let mut buf = global;
            if matches!(mode, 35 | 36 | 52) {
                let one = b.get_default_int_value(1)?;
                buf = b.emit_element_extract(buf, one)?;
            }
            if mode == 53 {
                let one = b.get_default_int_value(1)?;
                buf = b.emit_element_extract_as(Some(raw), buf, one)?;
            }
            if matches!(mode, 36 | 52) {
                let one = b.get_default_int_value(1)?;
                buf = b.emit_element_extract(buf, one)?;
            }
            if mode == 37 {
                buf = b.emit_inst(IrOp::CastDynamicResource, Some(raw), &[Some(param)])?;
            }
            if matches!(mode, 38 | 57 | 58) {
                buf = b.emit_inst(
                    IrOp::SPIRVLoadDescriptorFromHeap,
                    Some(raw),
                    &[
                        (mode != 57).then_some(global),
                        (mode != 58).then_some(param),
                    ],
                )?;
            }
            if mode == 39 {
                buf = b.emit_inst(
                    IrOp::LoadResourceDescriptorFromHeap,
                    Some(raw),
                    &[Some(param)],
                )?;
            }
            if matches!(mode, 42 | 46) {
                buf = param;
            }
            if mode == 43 {
                let dest = b.get_type(IrOp::HLSLUnsizedRWByteAddressBufferType, &[])?;
                buf = b.emit_inst(IrOp::SizedBufferToUnsizedBuffer, Some(dest), &[Some(buf)])?;
            }
            if (44..=49).contains(&mode) || matches!(mode, 51 | 52) {
                buf = b.emit_inst(
                    IrOp::GetEquivalentStructuredBuffer,
                    Some(view),
                    &[Some(buf)],
                )?;
            }
            if !matches!(mode, 41 | 54) {
                let offset = match mode {
                    8 | 23 | 24 => param,
                    _ => b.get_int_value(
                        u,
                        match mode {
                            2 => 1,
                            4 => 2,
                            7 | 12 | 16 | 28 => 0,
                            _ => 4,
                        },
                    )?,
                };
                let alignment = b.get_int_value(
                    u,
                    match mode {
                        24 => 16,
                        25 => 3,
                        26 => 2,
                        27 => 8,
                        _ => 0,
                    },
                )?;
                b.set_inst_source_loc(offset, start)?;
                let args = [buf, offset, alignment].map(Some);
                let val = b.emit_inst(IrOp::ByteAddressBufferLoad, Some(ty), &args)?;
                if !matches!(mode, 31 | 33) {
                    let store =
                        b.emit_byte_address_buffer_store(buf, offset, Some(alignment), val)?;
                    b.set_inst_source_loc(store, SourceLoc::from_raw(start.raw() + 7))?;
                }
                if matches!(mode, 40 | 50) {
                    b.emit_inst(IrOp::ByteAddressBufferLoad, Some(u), &args)?;
                }
            }
            b.emit_return()?;
            legalize_byte_address_buffer_ops(&mut m, target, false, policy == 5, &mut sink, opt)
                .unwrap_or_else(|e| panic!("policy {policy} mode {mode} {e:?}"));
            if let Some((edge, marker)) = retained {
                writeln!(
                    output,
                    "{}",
                    u8::from(m.require(edge)?.operand(0) == Some(marker))
                )
                .unwrap();
            }
            writeln!(output, "{}", sink.error_count()).unwrap();
            output.extend_from_slice(sink.output());
            for inst in m.children(root)? {
                if matches!(
                    m.require(inst)?.op(),
                    IrOp::Func | IrOp::GlobalParam | IrOp::StructType
                ) {
                    show_function(&m, inst, &sources, &mut output);
                }
            }
        }
    }
    let native = std::process::Command::new(std::env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("ir-byte-address")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}: {} after {:?}",
        native.status,
        String::from_utf8_lossy(&native.stderr),
        String::from_utf8_lossy(&native.stdout).lines().last()
    );
    let rust = String::from_utf8(output).unwrap();
    let cpp = String::from_utf8(native.stdout).unwrap();
    let mut rows = cpp.split("\ncase ");
    for graph in rust.split("\ncase ") {
        assert_eq!(graph, rows.next().unwrap());
    }
    assert!(rows.next().is_none());
    Ok(())
}
