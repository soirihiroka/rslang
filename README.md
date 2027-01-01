# rslang

rslang aims to port the [Slang shader compiler](https://github.com/shader-slang/slang) to Rust with 1:1 feature parity. That includes the Slang language and standard library, HLSL compatibility, shader targets, optimization, reflection, and the public compiler interfaces and tooling.

The compatibility reference is [Slang commit `3024065830519bee5e45a13599ee5a6051edd90b`](https://github.com/shader-slang/slang/commit/3024065830519bee5e45a13599ee5a6051edd90b) on upstream's default branch, `master`.

The Rust port follows the upstream `source/` layout. The port currently covers character encoding and classification, string escaping and utilities, text, file, and buffered streams, perfect-hash lookup generation, bit encoding, relocatable offset storage, relative pointers and aligned blob construction, repro payload validation, timestamped built-in module caching, SHA-1 digests and persistent blob caching, RIFF serialization, ZIP and RIFF archive filesystems, LZ4 and Deflate compression, shared primitive types, integer sets, semantic versions, name interning and normalization, source maps and source locations, JSON parsing and native value conversion, the lexer and its literal-value readers, include resolution and loading, diagnostic catalogs, sinks, renderers and warning overrides, preprocessing, capability and target-profile selection, SPIR-V grammar and GLSL.std.450 lookup, SPIR-V intrinsic snippet parsing, IR opcode metadata and stable serialization names, the IR graph and builder, IR validation and address checks, cloning, deduplication, dominance, reachability, entry-point reference graphs, type and function recursion checks, dead code elimination, type legalization utilities, metadata and debug stripping, checks for out-of-bounds indexing, optional-none use and missing returns, IR dumps and module serialization, binary serialization types, string tables, serialized debug source locations and the generic fossil object codec, artifact descriptions, representations, temporary files, shared-library artifacts, output naming and source embedding, command-line argument handling, literate Markdown extraction, COM blob and castable interfaces, platform support, shared-library loading, file and path operations, URI conversion and file locking, OS, relative, and in-memory filesystem interfaces, implicit directory collection, and file caching, command option catalogs and help rendering, compiler option sets, HLSL-to-Vulkan binding shifts, and the tables for language versions, targets, and compiler options. GitHub Actions compares these components directly with the pinned C++ implementation.

Still to port are Slang parsing and semantic checking, lowering to IR, the remaining IR passes and optimizations, code generation for all targets, standard modules, reflection, the public API and CLI, and tooling. The upstream compiler test suite remains a parity milestone.

The IR comparisons use the pinned Linux C++ build. Lazy set IDs depend on the order in which the C++ standard library compares elements. The Rust implementation follows libstdc++ for this build. Other sorting implementations remain unverified. IR dumping accepts a SPIR-V disassembler supplied by the host. Integration with the compiler session and its downstream compilers remains open.

Use [generate-capability-tables.py](tools/generate-capability-tables.py) with the pinned `source/slang/slang-capabilities.capdef` and [generate-profile-tables.py](tools/generate-profile-tables.py) with the pinned checkout to regenerate the table blocks in [slang-capability.rs](source/slang/slang-capability.rs) and [slang-profile.rs](source/slang/slang-profile.rs).

Use [generate-artifact-descriptors.py](tools/generate-artifact-descriptors.py) with the pinned checkout to regenerate public compile target IDs and the artifact kind, payload, and style hierarchies.

Run [generate-ir-op-tables.lua](tools/generate-ir-op-tables.lua) from the pinned upstream checkout with Lua to regenerate the opcode metadata and stable-name tables in [slang-ir-insts-info.rs](source/slang/ir/slang-ir-insts-info.rs).

Run [generate-rich-diagnostics.lua](tools/generate-rich-diagnostics.lua) with Lua from the pinned upstream checkout to regenerate the catalog block in [slang-rich-diagnostics.rs](source/slang/slang-rich-diagnostics.rs).

Literate Slang, archive compression, and the embedded SPIR-V grammar use the pinned Slang revisions of [cmark-gfm](external/cmark), [LZ4](external/lz4), [miniz](external/miniz), and [SPIRV-Headers](external/spirv-headers). Initialize them with `git submodule update --init` when cloning without submodules. Cargo builds the Markdown and compression libraries with CMake and a C/C++ toolchain.

[GitHub Actions](https://github.com/soirihiroka/rslang/actions) builds and tests the repository. See [AGENTS.md](AGENTS.md) for the build and commit workflow.

Licensed under [Apache 2.0 with the LLVM exception](LICENSE), matching upstream Slang.
