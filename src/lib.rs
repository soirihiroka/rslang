//! Rust port of the Slang shader compiler.

#[path = "../source/core/slang-archive-file-system.rs"]
pub mod archive_file_system;

#[path = "../source/compiler-core/slang-artifact-associated-impl.rs"]
pub mod artifact_associated_impl;

#[path = "../source/compiler-core/slang-artifact-diagnostic-util.rs"]
pub mod artifact_diagnostic_util;

#[path = "../source/compiler-core/slang-artifact-desc-util.rs"]
pub mod artifact_desc_util;

#[path = "../source/compiler-core/slang-artifact-handler-impl.rs"]
pub mod artifact_handler_impl;

#[path = "../source/compiler-core/slang-artifact-helper.rs"]
pub mod artifact_helper;

#[path = "../source/compiler-core/slang-artifact-impl.rs"]
pub mod artifact_impl;

#[path = "../source/compiler-core/slang-artifact-container-util.rs"]
pub mod artifact_container_util;

#[path = "../source/compiler-core/slang-artifact-representation-impl.rs"]
pub mod artifact_representation_impl;

#[path = "../source/compiler-core/slang-artifact-util.rs"]
pub mod artifact_util;

#[path = "../source/slang/slang-base-type-info.rs"]
pub mod base_type_info;

#[path = "../source/core/slang-blob.rs"]
pub mod blob;

#[path = "../source/core/slang-blob-builder.rs"]
pub mod blob_builder;

#[path = "../source/core/slang-builtin-module-cache.rs"]
pub mod builtin_module_cache;

#[path = "../source/core/slang-byte-encode-util.rs"]
pub mod byte_encode_util;

#[path = "../source/slang/slang-capability.rs"]
pub mod capability;

#[path = "../source/core/slang-castable.rs"]
pub mod castable;

#[path = "../source/core/slang-char-encode.rs"]
pub mod char_encode;

#[path = "../source/core/slang-char-util.rs"]
pub mod char_util;

#[path = "../source/core/slang-crypto.rs"]
pub mod crypto;

#[path = "../source/core/slang-command-line.rs"]
pub mod command_line;

#[path = "../source/compiler-core/slang-command-line-args.rs"]
pub mod command_line_args;

#[path = "../source/core/slang-command-options.rs"]
pub mod command_options;

#[path = "../source/core/slang-command-options-writer.rs"]
pub mod command_options_writer;

#[path = "../source/slang/slang-compiler.rs"]
pub mod compiler;

#[path = "../source/slang/slang-compiler-options.rs"]
pub mod compiler_options;

#[path = "../source/compiler-core/slang-core-diagnostics.rs"]
pub mod core_diagnostics;

#[path = "../source/core/slang-deflate-compression-system.rs"]
pub mod deflate_compression_system;

#[path = "../source/compiler-core/slang-diagnostic-sink.rs"]
pub mod diagnostic_sink;

#[path = "../source/compiler-core/slang-doc-extractor.rs"]
pub mod doc_extractor;

#[path = "../source/compiler-core/slang-downstream-compiler.rs"]
pub mod downstream_compiler;

#[path = "../source/compiler-core/slang-downstream-compiler-set.rs"]
pub mod downstream_compiler_set;

#[path = "../source/slang/emission/slang-emit-base.rs"]
pub mod emit_base;

#[path = "../source/slang/emission/slang-emit-hlsl-prelude.rs"]
pub mod emit_hlsl_prelude;

#[path = "../source/slang/emission/slang-emit-metal-prelude.rs"]
pub mod emit_metal_prelude;

#[path = "../source/slang/emission/slang-emit-source-writer.rs"]
pub mod emit_source_writer;

#[path = "../source/slang/emission/slang-emit-precedence.rs"]
pub mod emit_precedence;

#[path = "../source/slang/emission/slang-extension-tracker.rs"]
pub mod extension_tracker;

#[path = "../source/slang/slang-diagnostics.rs"]
pub mod diagnostics;

#[path = "../source/core/slang-file-system.rs"]
pub mod file_system;

#[path = "../source/core/slang-free-list.rs"]
pub mod free_list;

#[path = "../source/slang/serialization/slang-fossil.rs"]
pub mod fossil;

#[path = "../source/core/slang-hex-dump-util.rs"]
pub mod hex_dump_util;

#[path = "../source/core/slang-http.rs"]
pub mod http;

#[path = "../source/compiler-core/slang-gcc-compiler-util.rs"]
pub mod gcc_compiler_util;

#[path = "../source/slang/slang-hlsl-to-vulkan-layout-options.rs"]
pub mod hlsl_to_vulkan_layout_options;

#[path = "../source/core/slang-implicit-directory-collector.rs"]
pub mod implicit_directory_collector;

#[path = "../source/slang/ir/slang-ir.rs"]
pub mod ir;

#[path = "../source/slang/ir/slang-ir-clone.rs"]
pub mod ir_clone;

#[path = "../source/slang/ir-passes/slang-ir-dce.rs"]
pub mod ir_dce;

#[path = "../source/slang/ir/slang-ir-deduplicate.rs"]
pub mod ir_deduplicate;

#[path = "../source/slang/ir-passes/slang-ir-dominators.rs"]
pub mod ir_dominators;

#[path = "../source/slang/ir/slang-ir-insts-info.rs"]
pub mod ir_insts_info;

#[path = "../source/slang/ir/slang-ir-insts-stable-names.rs"]
pub mod ir_insts_stable_names;

#[path = "../source/slang/ir-passes/slang-ir-remove-unused-generic-param.rs"]
pub mod ir_remove_unused_generic_param;

#[path = "../source/slang/ir-passes/slang-ir-undo-param-copy.rs"]
pub mod ir_undo_param_copy;

#[path = "../source/slang/ir-passes/slang-ir-lower-copy-logical.rs"]
pub mod ir_lower_copy_logical;

#[path = "../source/slang/ir-passes/slang-ir-lower-enum-type.rs"]
pub mod ir_lower_enum_type;

#[path = "../source/slang/ir-passes/slang-ir-early-raytracing-intrinsic-simplification.rs"]
pub mod ir_early_raytracing_intrinsic_simplification;

#[path = "../source/slang/ir-passes/slang-ir-marshal-native-call.rs"]
pub mod ir_marshal_native_call;

#[path = "../source/slang/ir-passes/slang-ir-dll-import.rs"]
pub mod ir_dll_import;

#[path = "../source/slang/ir-passes/slang-ir-dll-export.rs"]
pub mod ir_dll_export;

#[path = "../source/slang/ir-passes/slang-ir-lower-com-methods.rs"]
pub mod ir_lower_com_methods;

#[path = "../source/slang/ir-passes/slang-ir-com-interface.rs"]
pub mod ir_com_interface;

#[path = "../source/slang/ir-passes/slang-ir-bit-field-accessors.rs"]
pub mod ir_bit_field_accessors;

#[path = "../source/slang/ir-passes/slang-ir-lower-expand-type.rs"]
pub mod ir_lower_expand_type;

#[path = "../source/slang/ir-passes/slang-ir-lower-conditional-type.rs"]
pub mod ir_lower_conditional_type;

#[path = "../source/slang/ir-passes/slang-ir-lower-error-handling.rs"]
pub mod ir_lower_error_handling;

#[path = "../source/slang/ir-passes/slang-ir-lower-dynamic-resource-heap.rs"]
pub mod ir_lower_dynamic_resource_heap;

#[path = "../source/slang/ir-passes/slang-ir-legalize-composite-select.rs"]
pub mod ir_legalize_composite_select;

#[path = "../source/slang/ir-passes/slang-ir-legalize-vector-types.rs"]
pub mod ir_legalize_vector_types;

#[path = "../source/slang/ir-passes/slang-ir-legalize-empty-array.rs"]
pub mod ir_legalize_empty_array;

#[path = "../source/slang/ir-passes/slang-ir-lower-glsl-ssbo-types.rs"]
pub mod ir_lower_glsl_ssbo_types;

#[path = "../source/slang/ir-passes/slang-ir-lower-coopvec.rs"]
pub mod ir_lower_coopvec;

#[path = "../source/slang/ir-passes/slang-ir-lower-l-value-cast.rs"]
pub mod ir_lower_l_value_cast;

#[path = "../source/slang/ir-passes/slang-ir-legalize-image-subscript.rs"]
pub mod ir_legalize_image_subscript;

#[path = "../source/slang/ir-passes/slang-ir-specialize-stage-switch.rs"]
pub mod ir_specialize_stage_switch;

#[path = "../source/slang/ir-passes/slang-ir-late-require-capability.rs"]
pub mod ir_late_require_capability;

#[path = "../source/slang/ir-passes/slang-ir-autodiff-region.rs"]
pub mod ir_autodiff_region;

#[path = "../source/slang/ir-passes/slang-ir-detect-uninitialized-resources.rs"]
pub mod ir_detect_uninitialized_resources;

#[path = "../source/slang/ir-passes/slang-ir-glsl-liveness.rs"]
pub mod ir_glsl_liveness;

#[path = "../source/slang/ir-passes/slang-ir-lower-defer.rs"]
pub mod ir_lower_defer;

#[path = "../source/slang/ir-passes/slang-ir-expand-autodiff-parameter-contexts.rs"]
pub mod ir_expand_autodiff_parameter_contexts;

#[path = "../source/slang/ir-passes/slang-ir-typeflow-set.rs"]
pub mod ir_typeflow_set;

#[path = "../source/slang/ir-passes/slang-ir-wrap-structured-buffers.rs"]
pub mod ir_wrap_structured_buffers;

#[path = "../source/slang/ir-passes/slang-ir-addr-inst-elimination.rs"]
pub mod ir_addr_inst_elimination;

#[path = "../source/slang/ir-passes/slang-ir-variable-scope-correction.rs"]
pub mod ir_variable_scope_correction;

#[path = "../source/slang/ir-passes/slang-ir-lower-combined-texture-sampler.rs"]
pub mod ir_lower_combined_texture_sampler;

#[path = "../source/slang/ir-passes/slang-ir-entry-point-decorations.rs"]
pub mod ir_entry_point_decorations;

#[path = "../source/slang/ir-passes/slang-ir-lower-optional-type.rs"]
pub mod ir_lower_optional_type;

#[path = "../source/slang/ir-passes/slang-ir-cleanup-void.rs"]
pub mod ir_cleanup_void;

#[path = "../source/slang/ir-passes/slang-ir-propagate-func-properties.rs"]
pub mod ir_propagate_func_properties;

#[path = "../source/slang/ir-passes/slang-ir-legalize-binary-operator.rs"]
pub mod ir_legalize_binary_operator;

#[path = "../source/slang/ir-passes/slang-ir-ssa-register-allocate.rs"]
pub mod ir_ssa_register_allocate;

#[path = "../source/slang/ir-passes/slang-ir-eliminate-phis.rs"]
pub mod ir_eliminate_phis;

#[path = "../source/slang/ir-passes/slang-ir-extract-value-from-type.rs"]
pub mod ir_extract_value_from_type;

#[path = "../source/slang/ir-passes/slang-ir-lower-bit-cast.rs"]
pub mod ir_lower_bit_cast;

#[path = "../source/slang/ir-passes/slang-ir-bind-existentials.rs"]
pub mod ir_bind_existentials;

#[path = "../source/slang/ir-passes/slang-ir-insert-debug-value-store.rs"]
pub mod ir_insert_debug_value_store;

#[path = "../source/slang/ir-passes/slang-ir-resource-selection-diagnostics.rs"]
pub mod ir_resource_selection_diagnostics;

#[path = "../source/slang/ir-passes/slang-ir-loop-inversion.rs"]
pub mod ir_loop_inversion;

#[path = "../source/slang/ir-passes/slang-ir-lower-tuple-types.rs"]
pub mod ir_lower_tuple_types;

#[path = "../source/slang/ir-passes/slang-ir-any-value-inference.rs"]
pub mod ir_any_value_inference;

#[path = "../source/slang/ir-passes/slang-ir-lower-cuda-builtin-types.rs"]
pub mod ir_lower_cuda_builtin_types;

#[path = "../source/slang/ir-passes/slang-ir-legalize-global-values.rs"]
pub mod ir_legalize_global_values;

#[path = "../source/slang/ir-passes/slang-ir-legalize-matrix-types.rs"]
pub mod ir_legalize_matrix_types;

#[path = "../source/slang/ir-passes/slang-ir-simplify-cfg.rs"]
pub mod ir_simplify_cfg;

#[path = "../source/slang/ir-passes/slang-ir-single-return.rs"]
pub mod ir_single_return;

#[path = "../source/slang/ir-passes/slang-ir-redundancy-removal.rs"]
pub mod ir_redundancy_removal;

#[path = "../source/slang/ir-passes/slang-ir-defer-buffer-load.rs"]
pub mod ir_defer_buffer_load;

#[path = "../source/slang/ir-passes/slang-ir-ssa.rs"]
pub mod ir_ssa;

#[path = "../source/slang/ir-passes/slang-ir-thread-switch-on-constant-phi.rs"]
pub mod ir_thread_switch_on_constant_phi;

#[path = "../source/slang/ir-passes/slang-ir-sccp.rs"]
pub mod ir_sccp;

#[path = "../source/slang/ir-passes/slang-ir-peephole.rs"]
pub mod ir_peephole;

#[path = "../source/slang/ir-passes/slang-ir-ssa-simplification.rs"]
pub mod ir_ssa_simplification;

#[path = "../source/slang/ir-passes/slang-ir-loop-unroll.rs"]
pub mod ir_loop_unroll;

#[path = "../source/slang/ir-passes/slang-ir-eliminate-multilevel-break.rs"]
pub mod ir_eliminate_multilevel_break;

#[path = "../source/slang/ir-passes/slang-ir-specialize-function-call.rs"]
pub mod ir_specialize_function_call;

#[path = "../source/slang/ir-passes/slang-ir-defunctionalization.rs"]
pub mod ir_defunctionalization;

#[path = "../source/slang/ir-passes/slang-ir-specialize-arrays.rs"]
pub mod ir_specialize_arrays;

#[path = "../source/slang/ir-passes/slang-ir-specialize-buffer-load-arg.rs"]
pub mod ir_specialize_buffer_load_arg;

#[path = "../source/slang/ir-passes/slang-ir-eliminate-undefined-opaque-handles.rs"]
pub mod ir_eliminate_undefined_opaque_handles;

#[path = "../source/slang/ir-passes/slang-ir-specialize-address-space.rs"]
pub mod ir_specialize_address_space;

#[path = "../source/slang/ir-passes/slang-ir-any-value-marshalling.rs"]
pub mod ir_any_value_marshalling;

#[path = "../source/slang/ir-passes/slang-ir-lower-result-type.rs"]
pub mod ir_lower_result_type;

#[path = "../source/slang/ir-passes/slang-ir-lower-reinterpret.rs"]
pub mod ir_lower_reinterpret;

#[path = "../source/slang/ir-passes/slang-ir-check-unsupported-inst.rs"]
pub mod ir_check_unsupported_inst;

#[path = "../source/slang/ir-passes/slang-ir-constexpr.rs"]
pub mod ir_constexpr;

#[path = "../source/slang/ir-passes/slang-ir-explicit-global-init.rs"]
pub mod ir_explicit_global_init;

#[path = "../source/slang/ir-passes/slang-ir-liveness.rs"]
pub mod ir_liveness;

#[path = "../source/slang/ir-passes/slang-ir-float-non-uniform-resource-index.rs"]
pub mod ir_float_non_uniform_resource_index;

#[path = "../source/slang/ir-passes/slang-ir-simplify-for-emit.rs"]
pub mod ir_simplify_for_emit;

#[path = "../source/slang/ir-passes/slang-ir-cuda-immutable-load.rs"]
pub mod ir_cuda_immutable_load;

#[path = "../source/slang/ir-passes/slang-ir-restructure.rs"]
pub mod ir_restructure;

#[path = "../source/slang/ir-passes/slang-ir-restructure-scoping.rs"]
pub mod ir_restructure_scoping;

#[path = "../source/slang/ir-passes/slang-ir-obfuscate-loc.rs"]
pub mod ir_obfuscate_loc;

#[path = "../source/slang/ir-passes/slang-ir-specialize-resource-selections.rs"]
pub mod ir_specialize_resource_selections;

#[path = "../source/slang/ir-passes/slang-ir-inline.rs"]
pub mod ir_inline;

#[path = "../source/slang/ir-passes/slang-ir-specialize-resources.rs"]
pub mod ir_specialize_resources;

#[path = "../source/slang/ir-passes/slang-ir-lower-out-parameters.rs"]
pub mod ir_lower_out_parameters;

#[path = "../source/slang/ir-passes/slang-ir-fuse-satcoop.rs"]
pub mod ir_fuse_satcoop;

#[path = "../source/slang/ir-passes/slang-ir-lower-binding-query.rs"]
pub mod ir_lower_binding_query;

#[path = "../source/slang/ir-passes/slang-ir-ray-tracing-legalize.rs"]
pub mod ir_ray_tracing_legalize;

#[path = "../source/slang/ir-passes/slang-ir-synthesize-active-mask.rs"]
pub mod ir_synthesize_active_mask;

#[path = "../source/slang/ir-passes/slang-ir-use-uninitialized-values.rs"]
pub mod ir_use_uninitialized_values;

#[path = "../source/slang/ir-passes/slang-ir-legalize-resource-globals.rs"]
pub mod ir_legalize_resource_globals;

#[path = "../source/slang/ir-passes/slang-ir-byte-address-legalize.rs"]
pub mod ir_byte_address_legalize;

#[path = "../source/slang/ir-passes/slang-ir-lower-buffer-element-type.rs"]
pub mod ir_lower_buffer_element_type;

#[path = "../source/slang/ir-passes/slang-ir-lower-cpu-resource-types.rs"]
pub mod ir_lower_cpu_resource_types;

#[path = "../source/slang/ir-passes/slang-ir-lower-append-consume-structured-buffer.rs"]
pub mod ir_lower_append_consume_structured_buffer;

#[path = "../source/slang/ir-passes/slang-ir-metadata.rs"]
pub mod ir_metadata;

#[path = "../source/slang/ir-passes/slang-ir-coverage-instrument.rs"]
pub mod ir_coverage_instrument;

#[path = "../source/slang/ir-passes/slang-ir-collect-global-uniforms.rs"]
pub mod ir_collect_global_uniforms;

#[path = "../source/slang/ir-passes/slang-ir-translate-global-varying-var.rs"]
pub mod ir_translate_global_varying_var;

#[path = "../source/slang/ir-passes/slang-ir-pytorch-cpp-binding.rs"]
pub mod ir_pytorch_cpp_binding;

#[path = "../source/slang/ir-passes/slang-ir-lower-dynamic-dispatch-insts.rs"]
pub mod ir_lower_dynamic_dispatch_insts;

#[path = "../source/slang/ir-passes/slang-ir-strip-debug-info.rs"]
pub mod ir_strip_debug_info;

#[path = "../source/slang/ir-passes/slang-ir-strip-legalization-insts.rs"]
pub mod ir_strip_legalization_insts;

#[path = "../source/slang/ir-passes/slang-ir-strip.rs"]
pub mod ir_strip;

#[path = "../source/slang/ir-passes/slang-check-out-of-bound-access.rs"]
pub mod check_out_of_bound_access;

#[path = "../source/slang/ir-passes/slang-ir-check-optional-none-usage.rs"]
pub mod ir_check_optional_none_usage;

#[path = "../source/slang/ir-passes/slang-ir-missing-return.rs"]
pub mod ir_missing_return;

#[path = "../source/slang/ir/slang-ir-validate.rs"]
pub mod ir_validate;

#[path = "../source/slang/ir-passes/slang-ir-call-graph.rs"]
pub mod ir_call_graph;

#[path = "../source/slang/ir-passes/slang-ir-check-recursion.rs"]
pub mod ir_check_recursion;

#[path = "../source/slang/ir-passes/slang-ir-reachability.rs"]
pub mod ir_reachability;

#[path = "../source/slang/ir-passes/slang-ir-legalize-uniform-buffer-load.rs"]
pub mod ir_legalize_uniform_buffer_load;

#[path = "../source/slang/ir-passes/slang-ir-specialize-matrix-layout.rs"]
pub mod ir_specialize_matrix_layout;

#[path = "../source/slang/ir-passes/slang-ir-strip-default-construct.rs"]
pub mod ir_strip_default_construct;

#[path = "../source/slang/ir-passes/slang-ir-user-type-hint.rs"]
pub mod ir_user_type_hint;

#[path = "../source/slang/ir/slang-ir-layout.rs"]
pub mod ir_layout;

#[path = "../source/slang/ir-passes/slang-ir-operator-shift-overflow.rs"]
pub mod ir_operator_shift_overflow;

#[path = "../source/slang/ir-passes/slang-ir-check-push-constant-blocks.rs"]
pub mod ir_check_push_constant_blocks;

#[path = "../source/slang/ir-passes/slang-ir-check-shader-parameter-type.rs"]
pub mod ir_check_shader_parameter_type;

#[path = "../source/slang/ir-passes/slang-ir-check-specialize-generic-with-existential.rs"]
pub mod ir_check_specialize_generic_with_existential;

#[path = "../source/slang/ir-passes/slang-ir-entry-point-pass.rs"]
pub mod ir_entry_point_pass;

#[path = "../source/slang/ir-passes/slang-ir-entry-point-raw-ptr-params.rs"]
pub mod ir_entry_point_raw_ptr_params;

#[path = "../source/slang/ir-passes/slang-ir-legalize-mesh-outputs.rs"]
pub mod ir_legalize_mesh_outputs;

#[path = "../source/slang/ir-passes/slang-ir-mesh-output-reads.rs"]
pub mod ir_mesh_output_reads;

#[path = "../source/slang/ir-passes/slang-ir-resolve-varying-input-ref.rs"]
pub mod ir_resolve_varying_input_ref;

#[path = "../source/slang/ir-passes/slang-ir-deduplicate-generic-children.rs"]
pub mod ir_deduplicate_generic_children;

#[path = "../source/slang/ir-passes/slang-ir-specialize-target-switch.rs"]
pub mod ir_specialize_target_switch;

#[path = "../source/slang/ir-passes/slang-ir-init-local-var.rs"]
pub mod ir_init_local_var;

#[path = "../source/slang/ir-passes/slang-ir-legalize-array-return-type.rs"]
pub mod ir_legalize_array_return_type;

#[path = "../source/slang/ir-passes/slang-ir-string-hash.rs"]
pub mod ir_string_hash;

#[path = "../source/slang/ir-passes/slang-ir-vk-invert-y.rs"]
pub mod ir_vk_invert_y;

#[path = "../source/slang/ir-passes/slang-ir-fix-entrypoint-callsite.rs"]
pub mod ir_fix_entrypoint_callsite;

#[path = "../source/slang/ir-passes/slang-ir-hlsl-legalize.rs"]
pub mod ir_hlsl_legalize;

#[path = "../source/slang/ir-passes/slang-ir-lower-matrix-swizzle-store.rs"]
pub mod ir_lower_matrix_swizzle_store;

#[path = "../source/slang/ir-passes/slang-ir-util-hlsl.rs"]
pub mod ir_util_hlsl;

#[path = "../source/slang/ir-passes/slang-ir-resolve-texture-format.rs"]
pub mod ir_resolve_texture_format;

#[path = "../source/slang/ir-passes/slang-ir-wrap-cbuffer-element.rs"]
pub mod ir_wrap_cbuffer_element;

#[path = "../source/slang/ir/slang-ir-util.rs"]
pub mod ir_util;

#[path = "../source/compiler-core/slang-include-system.rs"]
pub mod include_system;

#[path = "../source/core/slang-internally-linked-list.rs"]
pub mod internally_linked_list;

#[path = "../source/core/slang-io.rs"]
pub mod io;

#[path = "../source/compiler-core/slang-json-diagnostics.rs"]
pub mod json_diagnostics;

#[path = "../source/compiler-core/slang-json-lexer.rs"]
pub mod json_lexer;

#[path = "../source/compiler-core/slang-json-native.rs"]
pub mod json_native;

#[path = "../source/compiler-core/slang-json-parser.rs"]
pub mod json_parser;

#[path = "../source/compiler-core/slang-json-rpc.rs"]
pub mod json_rpc;

#[path = "../source/compiler-core/slang-json-rpc-connection.rs"]
pub mod json_rpc_connection;

#[path = "../source/compiler-core/slang-language-server-protocol.rs"]
pub mod language_server_protocol;

#[path = "../source/compiler-core/slang-test-server-protocol.rs"]
pub mod test_server_protocol;

#[path = "../source/compiler-core/slang-json-source-map-util.rs"]
pub mod json_source_map_util;

#[path = "../source/compiler-core/slang-json-value.rs"]
pub mod json_value;

#[path = "../source/compiler-core/slang-lexer.rs"]
pub mod lexer;

#[path = "../source/slang/ir-passes/slang-legalize-types.rs"]
pub mod legalize_types;

#[path = "../source/slang/slang-lookup-tables/slang-lookup-GLSLstd450.rs"]
pub mod lookup_glsl_std_450;

#[path = "../source/core/slang-lz4-compression-system.rs"]
pub mod lz4_compression_system;

#[path = "../source/core/slang-memory-arena.rs"]
pub mod memory_arena;

#[path = "../source/core/slang-memory-file-system.rs"]
pub mod memory_file_system;

#[path = "../source/compiler-core/slang-metal-compiler.rs"]
pub mod metal_compiler;

#[path = "../source/slang/slang-markdown.rs"]
pub mod markdown;

#[path = "../source/compiler-core/slang-name.rs"]
pub mod name;

#[path = "../source/compiler-core/slang-name-convention-util.rs"]
pub mod name_convention_util;

#[path = "../source/core/slang-name-value.rs"]
pub mod name_value;

#[path = "../source/core/slang-offset-container.rs"]
pub mod offset_container;

#[path = "../source/compiler-core/slang-perfect-hash.rs"]
pub mod perfect_hash;

#[path = "../source/compiler-core/slang-perfect-hash-codegen.rs"]
pub mod perfect_hash_codegen;

#[path = "../source/core/slang-performance-profiler.rs"]
pub mod performance_profiler;

#[path = "../source/core/slang-persistent-cache.rs"]
pub mod persistent_cache;

#[path = "../source/core/slang-platform.rs"]
pub mod platform;

#[path = "../source/core/slang-process-util.rs"]
pub mod process_util;

#[cfg(unix)]
#[path = "../source/core/unix/slang-unix-process.rs"]
mod unix_process;

#[cfg(windows)]
#[path = "../source/core/windows/slang-win-process.rs"]
mod win_process;

#[path = "../source/slang/preprocessor/slang-preprocessor.rs"]
pub mod preprocessor;

#[path = "../source/compiler-core/slang-pretty-writer.rs"]
pub mod pretty_writer;

#[path = "../source/slang/slang-profile.rs"]
pub mod profile;

#[path = "../source/core/slang-relative-ptr.rs"]
pub mod relative_ptr;

#[path = "../source/slang/slang-repro-validator.rs"]
pub mod repro_validator;

#[path = "../source/slang/slang-rich-diagnostics.rs"]
pub mod rich_diagnostics;

#[path = "../source/compiler-core/slang-rich-diagnostics-render.rs"]
pub mod rich_diagnostics_render;

#[path = "../source/core/slang-render-api-util.rs"]
pub mod render_api_util;

#[path = "../source/core/slang-riff.rs"]
pub mod riff;

#[path = "../source/core/slang-riff-file-system.rs"]
pub mod riff_file_system;

#[path = "../source/core/slang-rtti-info.rs"]
pub mod rtti_info;

#[path = "../source/core/slang-rtti-util.rs"]
pub mod rtti_util;

#[path = "../source/core/slang-math-int-ops.rs"]
pub mod math_int_ops;

#[path = "../source/core/slang-random-generator.rs"]
pub mod random_generator;

#[path = "../source/core/slang-semantic-version.rs"]
pub mod semantic_version;

#[path = "../source/slang/serialization/slang-serialize.rs"]
pub mod serialize;

#[path = "../source/slang/serialization/slang-serialize-fossil.rs"]
pub mod serialize_fossil;

#[path = "../source/slang/serialization/slang-serialize-ir.rs"]
pub mod serialize_ir;

#[path = "../source/slang/serialization/slang-serialize-ir-types.rs"]
pub mod serialize_ir_types;

#[path = "../source/slang/serialization/slang-serialize-source-loc.rs"]
pub mod serialize_source_loc;

#[path = "../source/slang/serialization/slang-serialize-types.rs"]
pub mod serialize_types;

#[path = "../source/core/slang-signal.rs"]
pub mod signal;

#[path = "../source/compiler-core/slang-slice-allocator.rs"]
pub mod slice_allocator;

#[path = "../source/core/slang-shared-library.rs"]
pub mod shared_library;

#[path = "../source/compiler-core/slang-source-embed-util.rs"]
pub mod source_embed_util;

#[path = "../source/compiler-core/slang-source-loc.rs"]
pub mod source_loc;

#[path = "../source/compiler-core/slang-source-map.rs"]
pub mod source_map;

#[path = "../source/compiler-core/slang-spirv-core-grammar.rs"]
pub mod spirv_core_grammar;

#[path = "../source/slang/slang-lookup-tables/slang-spirv-core-grammar-embed.rs"]
mod spirv_core_grammar_embed;

#[path = "../source/slang/emission/slang-ir-spirv-snippet.rs"]
pub mod spirv_snippet;

#[path = "../source/core/slang-std-writers.rs"]
pub mod std_writers;

#[path = "../source/core/slang-stream.rs"]
pub mod stream;

#[path = "../source/core/slang-string-escape-util.rs"]
pub mod string_escape_util;

#[path = "../source/core/slang-string.rs"]
pub mod slang_string;

#[path = "../source/core/slang-string-slice-index-map.rs"]
pub mod string_slice_index_map;

#[path = "../source/core/slang-string-slice-pool.rs"]
pub mod string_slice_pool;

#[path = "../source/core/slang-string-util.rs"]
pub mod string_util;

#[path = "../source/core/slang-test-tool-util.rs"]
pub mod test_tool_util;

#[path = "../source/core/slang-text-io.rs"]
pub mod text_io;

#[path = "../source/compiler-core/slang-token.rs"]
pub mod token;

#[path = "../source/core/slang-token-reader.rs"]
pub mod token_reader;

#[path = "../source/core/slang-type-convert-util.rs"]
pub mod type_convert_util;

#[path = "../source/core/slang-type-text-util.rs"]
pub mod type_text_util;

#[path = "../source/slang/slang-type-system-shared.rs"]
pub mod type_system_shared;

#[path = "../source/core/slang-uint-set.rs"]
pub mod uint_set;

#[path = "../source/core/slang-writer.rs"]
pub mod writer;

#[path = "../source/core/slang-zip-file-system.rs"]
pub mod zip_file_system;
