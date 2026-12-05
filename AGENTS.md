# Agent Instructions

## Compiler compatibility

- Port Slang to Rust with full feature parity. Preserve the language, target backends, reflection, and documented CLI and API behavior.
- Use the upstream version named in `README.md` as the reference. Run the relevant upstream tests and compare observable behavior against that version as features are ported.
- Track incomplete features explicitly. Preserve upstream notices and record the source revision when porting code or tests.

## Builds and verification

- Use GitHub Actions for all builds and tests. Run a local build or test only if the user explicitly requests it.
- Verify the workflow for the exact commit with `gh run list --commit <sha>` and `gh run watch <run-id> --exit-status`. Inspect failures with `gh run view <run-id> --log-failed`.

## Git commits

- Use UTC for both the Git author and committer timestamps on every commit. Set both explicitly when creating a commit, including an amend, and verify that both stored offsets are `+0000`.

  ```sh
  commit_timestamp=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  TZ=UTC GIT_AUTHOR_DATE="$commit_timestamp" GIT_COMMITTER_DATE="$commit_timestamp" git commit
  git show -s --format='%ai%n%ci' HEAD
  ```
