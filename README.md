# rslang

rslang aims to port the [Slang shader compiler](https://github.com/shader-slang/slang) to Rust with 1:1 feature parity. That includes the Slang language and standard library, HLSL compatibility, shader targets, optimization, reflection, and the public compiler interfaces and tooling.

The initial compatibility reference is [Slang v2026.17](https://github.com/shader-slang/slang/releases/tag/v2026.17). This repository currently contains the project setup and CI workflow. As features land, compare their behavior with the reference release and use its test suite to verify compatibility.

[GitHub Actions](https://github.com/soirihiroka/rslang/actions) builds and tests the repository. See [AGENTS.md](AGENTS.md) for the build and commit workflow.

Licensed under [Apache 2.0 with the LLVM exception](LICENSE), matching upstream Slang.
