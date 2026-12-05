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

## Builds and verification

- Use GitHub Actions for all builds and tests. Run a local build or test only if the user explicitly requests it.
- Verify the workflow for the exact commit with `gh run list --commit <sha>` and `gh run watch <run-id> --exit-status`. Inspect failures with `gh run view <run-id> --log-failed`.

## Required adversarial review

- Before submitting a change, have an independent review agent challenge the diff. Ask it to look for upstream behavior mismatches, missed edge cases, missing parity checks, duplicated logic, and unnecessary code.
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
