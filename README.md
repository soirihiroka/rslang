# rslang

rslang is a Rust port of the [Slang shader compiler](https://github.com/shader-slang/slang) in its initial setup. Its goal is 1:1 feature parity with upstream, including the Slang language and standard library, HLSL compatibility, shader targets, optimization, reflection, and the public compiler interfaces and tooling.

The initial compatibility reference is [Slang v2026.17](https://github.com/shader-slang/slang/releases/tag/v2026.17). Compiler implementation has yet to begin. As features land, compare their behavior with that release and use its test suite to verify compatibility.

[GitHub Actions](https://github.com/soirihiroka/rslang/actions) builds and tests the repository. See [AGENTS.md](AGENTS.md) for the build and commit workflow.

Licensed under [Apache 2.0 with the LLVM exception](LICENSE), matching upstream Slang.
