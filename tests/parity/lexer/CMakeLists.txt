add_executable(rslang-test-process ${slang_SOURCE_DIR}/tools/test-process/test-process-main.cpp)
set_target_properties(rslang-test-process PROPERTIES OUTPUT_NAME test-process)
target_compile_features(rslang-test-process PRIVATE cxx_std_20)
target_link_libraries(rslang-test-process PRIVATE compiler-core core)

add_executable(
    rslang-lexer-probe
    artifact-descriptors.cpp
    command-line.cpp
    command-options.cpp
    core-values.cpp
    diagnostics.cpp
    http.cpp
    include-system.cpp
    io.cpp
    json.cpp
    json-rpc.cpp
    rpc-connection.cpp
    language-server-protocol.cpp
    doc-extractor.cpp
    artifact-container.cpp
    name-convention.cpp
    numeric.cpp
    offset-container.cpp
    perfect-hash.cpp
    platform.cpp
    primitive-types.cpp
    process.cpp
    slang-lexer.cpp
    source-embed.cpp
    stream.cpp
    riff.cpp
    rtti.cpp
    string-escape.cpp
    string-util.cpp
    strings.cpp
    type-text.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-base-type-info.cpp
    ${slang_SOURCE_DIR}/tools/unit-test/slang-unit-test.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-allocator.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-artifact-desc.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-artifact-diagnostics.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-builtin-module-cache.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-byte-encode.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-command-line-args.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-command-options-writer.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-compression.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-crypto.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-diagnostic-warning-level.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-file-system.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-free-list.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-io.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-json.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-json-native.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-lock-file.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-math-int-ops.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-memory-arena.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-metal-compile-args.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-name-convention.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-offset-container.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-path.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-persistent-cache.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-process.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-riff.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-rtti.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-rtti-util.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-map.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-semantic-version.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-slice-allocator.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-embed-util.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-file-bom.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-file-set-contents.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-string-escape.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-string-util.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-string.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-subtest-matching.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-test-tool-util.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-token-reader.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-unclosable-shared-library.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-vtable-stability.cpp
)
add_dependencies(rslang-lexer-probe rslang-test-process)
target_compile_features(rslang-lexer-probe PRIVATE cxx_std_20)
target_include_directories(rslang-lexer-probe PRIVATE ${slang_SOURCE_DIR}/tools)
target_link_libraries(rslang-lexer-probe PRIVATE compiler-core core)

add_executable(
    rslang-ir-insts-probe
    ir-insts.cpp
    ${slang_SOURCE_DIR}/source/slang/ir/slang-ir-insts-info.cpp
    ${slang_SOURCE_DIR}/source/slang/ir/slang-ir-insts-stable-names.cpp
)
target_compile_features(rslang-ir-insts-probe PRIVATE cxx_std_20)
target_link_libraries(
    rslang-ir-insts-probe
    PRIVATE compiler-core core slang-fiddle-output slang-capability-defs SPIRV-Headers::SPIRV-Headers
)

add_executable(
    rslang-serialization-probe
    blob-builder.cpp
    fossil.cpp
    fossil-codec.cpp
    serialization-source-loc.cpp
    serialization-types.cpp
    ${slang_SOURCE_DIR}/source/slang/serialization/slang-fossil.cpp
    ${slang_SOURCE_DIR}/source/slang/serialization/slang-serialize-fossil.cpp
    ${slang_SOURCE_DIR}/source/slang/serialization/slang-serialize-types.cpp
    ${slang_SOURCE_DIR}/source/slang/serialization/slang-serialize-ir-types.cpp
    ${slang_SOURCE_DIR}/source/slang/serialization/slang-serialize-source-loc.cpp
)
target_compile_features(rslang-serialization-probe PRIVATE cxx_std_20)
target_compile_definitions(rslang-serialization-probe PRIVATE SLANG_ENABLE_VALIDATION_FOSSIL=1)
target_link_libraries(
    rslang-serialization-probe
    PRIVATE compiler-core core slang-fiddle-output slang-capability-defs SPIRV-Headers::SPIRV-Headers
)

add_executable(rslang-spirv-grammar-probe spirv-core-grammar.cpp)
target_compile_features(rslang-spirv-grammar-probe PRIVATE cxx_std_20)
target_link_libraries(
    rslang-spirv-grammar-probe
    PRIVATE compiler-core core slang-lookup-tables SPIRV-Headers::SPIRV-Headers
)

add_executable(
    rslang-generated-diagnostics-probe
    generated-diagnostics.cpp
    spirv-snippet.cpp
    ${slang_SOURCE_DIR}/source/slang/emission/slang-ir-spirv-snippet.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-diagnostics.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-rich-diagnostics.cpp
)
target_compile_features(rslang-generated-diagnostics-probe PRIVATE cxx_std_20)
# This probe invokes the original compiler diagnostic definitions for scalar and name inputs.
# Discard unused AST and IR diagnostic routines so the probe can link against compiler-core.
target_compile_options(rslang-generated-diagnostics-probe PRIVATE -ffunction-sections -fdata-sections)
target_link_options(rslang-generated-diagnostics-probe PRIVATE -Wl,--gc-sections)
target_link_libraries(
    rslang-generated-diagnostics-probe
    PRIVATE compiler-core core slang-fiddle-output slang-capability-defs slang-lookup-tables
            SPIRV-Headers::SPIRV-Headers
)

add_executable(
    rslang-preprocessor-probe
    ../preprocessor/preprocessor.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-compiler.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-diagnostics.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-rich-diagnostics.cpp
)
target_compile_features(rslang-preprocessor-probe PRIVATE cxx_std_20)
# The probe includes the preprocessor implementation to install its private warning tracker.
# Drop the unused linkage overload and unrelated AST and IR diagnostic routines.
target_compile_options(rslang-preprocessor-probe PRIVATE -ffunction-sections -fdata-sections)
target_link_options(rslang-preprocessor-probe PRIVATE -Wl,--gc-sections)
target_link_libraries(
    rslang-preprocessor-probe
    PRIVATE compiler-core core slang-fiddle-output slang-capability-defs SPIRV-Headers::SPIRV-Headers
)

add_executable(
    rslang-capability-probe
    capabilities.cpp
    emission.cpp
    ${slang_SOURCE_DIR}/source/slang/emission/slang-emit-precedence.cpp
    ${slang_SOURCE_DIR}/source/slang/emission/slang-extension-tracker.cpp
    ${slang_SOURCE_DIR}/source/slang/emission/slang-emit-metal-prelude.cpp
    compiler-options.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-compiler-options.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-diagnostics.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-hlsl-to-vulkan-layout-options.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-profile.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-rich-diagnostics.cpp
)
target_compile_features(rslang-capability-probe PRIVATE cxx_std_20)
# The probe includes the implementation to access the generated definitions and discards unused
# sections requiring an AST builder. The generated lookup and runtime operations remain native.
target_compile_options(rslang-capability-probe PRIVATE -ffunction-sections -fdata-sections)
target_link_options(rslang-capability-probe PRIVATE -Wl,--gc-sections)
target_link_libraries(
    rslang-capability-probe
    PRIVATE compiler-core core slang-fiddle-output slang-capability-defs slang-capability-lookup
            SPIRV-Headers::SPIRV-Headers
)

add_executable(
    rslang-markdown-probe
    markdown.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-markdown.cpp
)
target_compile_features(rslang-markdown-probe PRIVATE cxx_std_20)
target_link_libraries(rslang-markdown-probe PRIVATE core libcmark-gfm)

add_library(
    rslang-com-abi-probe SHARED
    builtin-module-cache.cpp
    com-allocators.cpp
    com-archive-file-system.cpp
    com-artifact.cpp
    com-artifact-associated.cpp
    com-blob.cpp
    com-compression.cpp
    com-downstream.cpp
    com-file-system.cpp
    com-gcc.cpp
    com-profiler.cpp
    com-shared-library.cpp
    com-writer.cpp
    persistent-cache.cpp
    repro-validator.cpp
    ${slang_SOURCE_DIR}/source/slang/slang-repro-validator.cpp
)
add_library(rslang-platform-sample SHARED platform-sample.cpp)
target_compile_features(rslang-com-abi-probe PRIVATE cxx_std_20)
target_link_libraries(
    rslang-com-abi-probe PRIVATE compiler-core core miniz slang-fiddle-output slang-capability-defs
                                SPIRV-Headers::SPIRV-Headers
)
set_target_properties(
    rslang-com-abi-probe rslang-platform-sample
    PROPERTIES LIBRARY_OUTPUT_DIRECTORY "${CMAKE_RUNTIME_OUTPUT_DIRECTORY}"
)

# The IR builder, legalization and serializer probes call internal compiler APIs.
# Link the pinned static compiler so both generated and ordinary definitions match.
add_executable(rslang-ir-module-probe ../ir/ir-module-probe.cpp)
target_compile_features(rslang-ir-module-probe PRIVATE cxx_std_20)
target_include_directories(
    rslang-ir-module-probe
    PRIVATE ${slang_SOURCE_DIR}/tools ${slang_BINARY_DIR}/source/slang/slang-version-header
)
target_link_libraries(
    rslang-ir-module-probe
    PRIVATE slang-without-embedded-core-module compiler-core core slang-fiddle-output
            slang-capability-defs slang-lookup-tables SPIRV-Headers::SPIRV-Headers
)
