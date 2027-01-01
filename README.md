# rslang

rslang aims to port the [Slang shader compiler](https://github.com/shader-slang/slang) to Rust with 1:1 feature parity. That includes the Slang language and standard library, HLSL compatibility, shader targets, optimization, reflection, and the public compiler interfaces and tooling.

The compatibility reference is [Slang commit `3024065830519bee5e45a13599ee5a6051edd90b`](https://github.com/shader-slang/slang/commit/3024065830519bee5e45a13599ee5a6051edd90b) on upstream's default branch, `master`.

## Port status

**The Rust compiler cannot yet compile a Slang program end to end.** The parser, semantic checking, lowering to IR, remaining IR passes and optimizations, code generation, standard modules, reflection, public compiler API, CLI and tooling still need work. Running the full upstream compiler test suite against Rust remains a milestone.

The [source inventory](PORT_STATUS.md) links each tracked upstream `.cpp` under `source/` to its Rust counterpart or marks it missing. It lists Rust counterparts of generated translation units separately. The counts measure file coverage. GitHub Actions checks behavior with direct comparisons against the pinned C++ build.

Composite select legalization sets the insertion point before splitting the block and moves the remaining instructions into the merge block. The pinned walker leaves the builder without a function, and its helper reverses the parent and child in `insertAtEnd`. The comparison runs the pinned pass for scalar, vector and matrix selects. For arrays and structs it constructs the expected control flow directly with the pinned IR builder.

Two internal memory operations differ for safety. After an individual free, the pinned C++ `FreeList::deallocateAll` can leave a link to a slot in a recycled block and issue the same address twice. Rust clears that link so each live allocation has its own storage. The pinned `StringRepresentation::cloneWithCapacity` copies from a new, uninitialized buffer into the original. Rust copies the initialized bytes and terminator into the new buffer, preserving both strings.

The Unix process port also keeps pipe descriptors above the standard descriptors and closes them on exec. This prevents a redirect from closing itself when the parent has a closed standard descriptor, and prevents a later child from keeping an earlier child’s stdin open. Callers must wait for Unix children to reap them. As in the pinned implementation, a failed wait, including an interrupted wait, marks the process terminated. Hosted process tests cover Linux, macOS and Windows. Android and Emscripten remain unverified.

| Area | Implemented components |
| --- | --- |
| Front end | Lexer and literal readers, documentation comment extraction, include resolution, preprocessing, source maps and locations, diagnostic catalogs, sinks, renderers and warning overrides |
| Intermediate representation | Opcode metadata and stable names, graph and builder, validation, address checks, cloning, deduplication, dominance, reachability, call graphs, type layouts, hashed string tables and dumps |
| IR passes | Texture format resolution, Metal buffer element wrapping, direct calls to shader and CUDA entry points, matrix swizzle stores, array returns via out parameters, local and output parameter initialization, Vulkan position conversion, entry-point traversal and raw-pointer conversion, varying input resolution, mesh output legalization, parameter copy elimination, unused generic parameter removal, enum and logical copy lowering, SPIR-V ray location resolution, native call marshaling, DLL import and export wrappers, COM method and interface lowering, bit-field accessors, pack expansion, conditional types, throwing calls, dynamic resource heaps and untyped handles, composite select legalization, zero- and one-element vector and empty array legalization, GLSL shader storage buffers, cooperative vector lowering, l-value casts, image store legalization, stage specialization, late capability checks, indexed autodiff regions, uninitialized resource diagnostics, GLSL lifetime intrinsics, deferred cleanup, autodiff parameter expansion, type-flow set conversions, matrix structured buffer wrappers, autodiff address elimination, loop variable scope correction, combined texture and sampler lowering, entry-point attribute diagnostics, optional type lowering, void argument and debug variable cleanup, function effect inference, Metal and WebGPU binary operation legalization, SSA register allocation and phi elimination, byte extraction across aggregate fields and matrix rows, target-specific bit-cast lowering, global and entry-point existential slot binding, debug variable updates and declaration resolution, resource selection derivative and control-flow diagnostics, loop inversion with carried values and early exits, tuple and type pack lowering, circular conformance diagnostics and interface storage size inference, CUDA builtin storage conversion, target-specific global initializer inlining and synthesized constructor folding, target-specific matrix lowering to arrays of row vectors, control flow simplification, single return conversion, redundancy removal and load forwarding, deferred buffer loads, SSA construction, switch threading through constant parameters, sparse conditional constant propagation, peephole optimization, iterative SSA and non-SSA simplification, forced loop unrolling and continue elimination, multilevel break elimination, call specialization for higher-order functions, arrays and buffer loads, undefined opaque-handle elimination and diagnostics, address space specialization and slot reconciliation, AnyValue layout and marshalling, result and reinterpret lowering, unsupported instructions and mutable resource storage, compile-time constant propagation, global initializer safety and entry point injection, variable live ranges through aliases, branches and loops, non-uniform resource indices for textual and SPIR-V targets, pre-emission simplification of stores, loads and operands, CUDA immutable reads and aligned pointer loads and stores, structured region trees and switch fall-through handling, lexical scope repair for folded and stored expressions, generic child deduplication, target switch specialization, dead code elimination, matrix layout specialization, uniform-buffer loads, type hints, default constructor cleanup, metadata and debug stripping |
| IR diagnostics | HLSL barrier flags and groupshared parameter restrictions, nonliteral string hashes, recursion, invalid indexing, missing returns, optional values, shift overflow, push-constant conflicts, Metal parameter restrictions and mesh output reads. The specialization check marks existential arguments for later diagnostics. |
| Targets and options | Capabilities, profiles, language versions, command-line arguments and help, compiler options, HLSL-to-Vulkan binding shifts, SPIR-V grammar, GLSL.std.450 lookup and SPIR-V snippet parsing |
| Serialization | Binary types, string tables, serialized debug locations and IR modules, fossil codec, relative pointers, aligned blobs, repro validation, RIFF, ZIP, LZ4 and Deflate |
| Source emission | Source text, numeric literals, line directives and source maps, specialization and capability resolution, variable layouts, vector element types, operator precedence and associativity, GLSL and WGSL extension directives, SPIR-V version requirements and Metal helper source |
| Compiler support | Language-server protocol records, name interning, pretty printing, Markdown extraction, artifact descriptions, representations, containers, downstream diagnostics, post-emit metadata, compiler registry, command-line compiler base and GCC, Clang and Metal adapters, temporary files, output names, source embedding, COM blob and castable interfaces, built-in module caching, SHA-1 and persistent blob caches |
| Test support | JSON-RPC messages and connections, test-server protocol records, render API aliases and availability, tool exit codes, prelude paths, subtest selection and exclusions |
| Core | Runtime type information, reflected value construction and copying, free lists, memory arenas, intrusive lists, terminated string slices, character encoding, copy-on-write byte strings and builders, string utilities and slice indexing, streams, HTTP packet framing, Unix and Windows child processes and pipes, COM writers, performance profiling and COM snapshots, standard channels, per-thread compiler signals, hex dumps, primitive types, typed integer arithmetic, deterministic random sequences, integer sets, semantic versions, perfect hashing, bit encoding, relocatable storage, JSON, shared libraries, paths, URIs, file locking, directory collection and OS, relative, archive, cached and in-memory filesystems |

Runtime type descriptors use the actual Rust storage layouts. The native comparison checks sizes and alignments for scalar values, strings, slices, pointers, lists, arrays, records and optionals. Dictionaries and JSON values have different internal layouts in Rust. Their type names and operation flags are compared separately. Rust runs typed constructors and destructors for owning fields, including when replacing a list via `set_list_count`. It rejects sizes and alignments that would overflow the upstream metadata fields.

The artifact tests include a Linux C++ caller built against the pinned headers. It checks diagnostic text, cloning, versioned coverage and synthetic resource records, cooperative types and the lifetime of copied exported names. The native comparison covers the COM interfaces. Private C++ object layouts are internal to each implementation.

The IR comparisons use the pinned Linux C++ build. Lazy set IDs depend on the order in which the C++ standard library compares elements. The Rust implementation follows libstdc++ for this build. Other sorting implementations remain unverified. IR dumping accepts a SPIR-V disassembler supplied by the host. Integration with the compiler session and its downstream compilers remains open.

## Updating the source inventory and tables

After staging a group of files, regenerate the inventory from the repository root with a checkout containing the pinned commit.

```sh
python3 tools/generate-port-status.py /path/to/slang > PORT_STATUS.md.new &&
  mv PORT_STATUS.md.new PORT_STATUS.md
```

Use [generate-capability-tables.py](tools/generate-capability-tables.py) with the pinned `source/slang/slang-capabilities.capdef` and [generate-profile-tables.py](tools/generate-profile-tables.py) with the pinned checkout to regenerate the table blocks in [slang-capability.rs](source/slang/slang-capability.rs) and [slang-profile.rs](source/slang/slang-profile.rs).

Run [generate-emission-tables.py](tools/generate-emission-tables.py) with `precedence` or `metal` and the pinned checkout to regenerate the operator table and Metal helper literals under `source/slang/emission/`.

Use [generate-artifact-descriptors.py](tools/generate-artifact-descriptors.py) with the pinned checkout to regenerate public compile target IDs and the artifact kind, payload, and style hierarchies.

Run [generate-ir-op-tables.lua](tools/generate-ir-op-tables.lua) from the pinned upstream checkout with Lua to regenerate the opcode metadata and stable-name tables in [slang-ir-insts-info.rs](source/slang/ir/slang-ir-insts-info.rs).

Run `python3 tools/generate-language-server-protocol.py /path/to/slang` to regenerate the protocol tables in [slang-language-server-protocol.rs](source/compiler-core/slang-language-server-protocol.rs). The generator takes field types and initial values from the header and wire order, optional flags and reflected names from the C++ builders.

Run [generate-rich-diagnostics.lua](tools/generate-rich-diagnostics.lua) with Lua from the pinned upstream checkout to regenerate the catalog block in [slang-rich-diagnostics.rs](source/slang/slang-rich-diagnostics.rs).

Literate Slang, archive compression, and the embedded SPIR-V grammar use the pinned Slang revisions of [cmark-gfm](external/cmark), [LZ4](external/lz4), [miniz](external/miniz), and [SPIRV-Headers](external/spirv-headers). Initialize them with `git submodule update --init` when cloning without submodules. Cargo builds the Markdown and compression libraries with CMake and a C/C++ toolchain.

The control-flow comparison uses a typed boolean poison value for an undefined condition. The [pinned native simplifier crashed](https://github.com/soirihiroka/rslang/actions/runs/53139861954) when given a malformed `IfElse` with a null condition and inverted boolean arguments at the join. A Rust-only regression checks the null operand behavior. The loop predicate comparison supplies a module-owned dominator tree because the native helper's null-tree path stores a raw pointer to a temporary owner.

Address space specialization clears the set of callers to revisit at the start of each round. The pinned pass retains every caller once a callee changes its return address space, so it can loop indefinitely. A Rust regression checks that the updated pointer type reaches the call and the caller’s return type. A separate Rust regression checks recursive calls. The Rust worklist skips requeueing a generic callee if it is already on the current path, preserving repeated visits from distinct call sites.

On a direct back edge to a live-range start, Rust examines the instructions before that start once. The pinned liveness pass can recurse indefinitely on the same edge. A Rust regression checks the end marker after the last load.

For a switch controlling a loop exit, constant propagation reads the selector from the switch. The pinned validator dereferences a failed conditional-branch cast on this path. A Rust regression checks both constant and runtime selectors.

The loop inversion comparison preserves a known limitation of the pinned pass. In the early-exit case (mode 3), the first trip can leave the body before evaluating the original header addition. The exit edge still uses that addition, so its definition does not dominate the use. This fixture checks agreement with upstream and does not establish SSA validity.

[GitHub Actions](https://github.com/soirihiroka/rslang/actions) builds and tests the repository. See [AGENTS.md](AGENTS.md) for the build and commit workflow.

The [native reference workflow](.github/workflows/upstream-tests.yml) builds the pinned C++ compiler in isolation. Slang’s CMake configuration selects the prebuilt `slang-llvm` plugin from the corresponding tagged release. The workflow runs the diagnostic and non-GPU SPIR-V fixtures for undefined opaque handles with SPIR-V validation and then the upstream Linux suite for compiler, unit, CPU and LLVM tests. It runs on workflow changes or manual dispatch. These results establish the native baseline only. GPU execution and end-to-end Rust shader tests remain outstanding.

Licensed under [Apache 2.0 with the LLVM exception](LICENSE), matching upstream Slang.
