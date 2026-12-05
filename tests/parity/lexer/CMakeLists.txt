add_executable(
    rslang-lexer-probe
    diagnostics.cpp
    include-system.cpp
    name-convention.cpp
    slang-lexer.cpp
    type-text.cpp
    ${slang_SOURCE_DIR}/tools/unit-test/slang-unit-test.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-diagnostic-warning-level.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-name-convention.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-file-bom.cpp
    ${slang_SOURCE_DIR}/tools/slang-unit-test/unit-test-source-file-set-contents.cpp
)
target_compile_features(rslang-lexer-probe PRIVATE cxx_std_20)
target_include_directories(rslang-lexer-probe PRIVATE ${slang_SOURCE_DIR}/tools)
target_link_libraries(rslang-lexer-probe PRIVATE compiler-core core)
