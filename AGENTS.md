# Agent Instructions

## Compiler compatibility

- Port Slang to Rust with full feature parity. Preserve the language, target backends, reflection, and documented CLI and API behavior.
- Use the upstream version named in `README.md` as the reference. Run the relevant upstream tests and compare observable behavior against that version as features are ported.
- Track incomplete features explicitly. Preserve upstream notices and record the source revision when porting code or tests.

## Complete-file ports

- Each Slang implementation file must be a complete Rust port of its corresponding upstream `.cpp` file. Preserve the upstream path and stem under `source/`. Carry over the header definitions needed by that translation unit. This mapping applies to compiler implementation files. Cargo wiring, tests, and build tooling follow their own layouts.
- Deliver complete, independently reviewable groups of files with their required dependencies. Keep unfinished translations in a scratch worktree or outside the repository until the entire group is ready.
- Do not commit partial ports, stubs, substitute implementations, fallback to the upstream compiler, or TODO comments. Record remaining scope in the port status documentation.
- Use Rust crates and standard library facilities where they preserve upstream behavior. Verify behavior at the boundaries covered by an upstream implementation.

## Compiler invariants

- When a mismatch appears in lowering or emission, trace the input back to the pass or builder that produced it. Repair malformed AST, IR, types, and witness tables at their construction boundary. Reuse canonicalization, substitution, and lookup code and keep each semantic fact in one representation.
- Look up unordered entries, including interface requirements and witness-table entries, by their semantic keys. Use assertions for impossible internal states and report invalid user input through Slang diagnostics.
- Preserve the public C and COM ABI, including numeric enum values, interface UUIDs, vtable slots, signatures, and calling conventions. Verify the ABI with callers built against the pinned upstream headers.
- Preserve stable identifiers and named target constants. Carry HLSL named constants through IR as symbols so the emitter can write their names.
- Change the source definitions of generated tables or documentation and regenerate them with the corresponding generator.

The compiler invariant, test, and review guidance adapts the pinned upstream [AGENTS.md](https://github.com/shader-slang/slang/blob/3024065830519bee5e45a13599ee5a6051edd90b/AGENTS.md) and [CLAUDE.md](https://github.com/shader-slang/slang/blob/3024065830519bee5e45a13599ee5a6051edd90b/CLAUDE.md) by The Khronos Group, Inc., licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## Builds and verification

- Use GitHub Actions for all builds and tests. Run a local build or test only if the user explicitly requests it.
- Run relevant `slang-test` fixtures from the upstream checkout root. Start with the smallest fixture that reaches the changed compiler stage, then run the relevant broader suite. Use a direct native comparison for implementation files without a `slang-test` fixture. Compare the native and Rust implementations with the same inputs, options, and target profiles. Check diagnostic IDs, severity, and source locations when relevant.
- For native SPIR-V validation in parity fixtures, set `SLANG_RUN_SPIRV_VALIDATION=1` and use the `slang-glslang` validator from the pinned upstream build.
- Verify the workflow for the exact commit with `gh run list --commit <sha>` and `gh run watch <run-id> --exit-status`. Inspect failures with `gh run view <run-id> --log-failed`.

## Required adversarial review

- Before submitting a change, have an independent review agent challenge the diff. Ask it to look for upstream behavior mismatches, missed edge cases, missing parity checks, duplicated logic, and unnecessary code.
- For nontrivial compiler changes, identify the input shape, its producer, the invariant affected, and the smallest test that reaches the fix. Include that trace in the review handoff.
- Fix actionable findings and ask the reviewer to recheck the fixes. Record the review outcome in `LOCAL.md` and include unresolved findings in the submission.

## Local coordination

- Create an ignored root `LOCAL.md` if it is missing. Read the first 25 and last 30 lines at task start and before editing shared files.
- Append UTC-dated ownership, progress, requests, review outcomes, and handoffs. Preserve other agents' entries and check for pending requests before finishing.

## Git commits

- Use UTC for both the Git author and committer timestamps on every commit. Set both explicitly when creating a commit, including an amend, and verify that both stored offsets are `+0000`.

  ```sh
  commit_timestamp=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  TZ=UTC GIT_AUTHOR_DATE="$commit_timestamp" GIT_COMMITTER_DATE="$commit_timestamp" git commit
  git show -s --format='%ai%n%ci' HEAD
  ```
