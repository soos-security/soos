# Walkthrough 299 — Tag-triggered draft release workflow

- **Date**: 2026-12-09
- **Issue**: GitHub #716, PR 3 of 3 (slice 2 of epic #361, no backlog id) — **Branch**: `chore/release-tag-workflow`
- **Matrix criteria**: RLW5, RLW6, RLW7 (RLW8 pending: the owner's SSH release key and the `v*` tag ruleset)

PR 3 says `Closes #716`: the remaining step (RLW8) is owner-only and tracked in `Docs/RELEASING.md` section 3.

## 1. Context & Objectives

ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag Workflow" item (5): a
workflow that runs only on a pushed `v*` tag, verifies it, builds the dry-run tarballs and creates a draft release
that the owner checks, signs and publishes by hand. The owner's key does not exist yet; the workflow is merged now
and refuses every tag until `packaging/release_signers` is committed.

## 2. Design

- `scripts/release_verify_tag.sh [--main-ref REF] TAG`: name `v<MAJOR.MINOR.PATCH>`, annotated tag object, tagged
  commit an ancestor of `REF`, `packaging/release_signers` read from the tagged commit (so a signer file on a branch
  cannot vouch for itself), `git verify-tag` under `gpg.format=ssh` against it, `[workspace.package] version`
  equal to the tag, newest `CHANGELOG.md` section dated. Version on stdout, messages on stderr, exit 0/1/2.
- `.github/workflows/release.yml`: `verify` (fetches the tag object explicitly, because a checkout of a tag ref may
  not carry the annotated object) → `build` (dry run, `SHA256SUMS` as a base64 job output, no artifact) → `draft`
  (`contents: write` here only; rebuilds, compares `SHA256SUMS`, `gh release create --draft --verify-tag` with the
  tarballs, `SHA256SUMS` and the newest changelog section as notes; `GH_TOKEN` in that step only).
- Building twice instead of passing files: the ADR forbids Actions artifacts, and the second build doubles as a
  reproducibility check on a different runner.

## 3. Tests

`tests/invariants/src/release_tag_workflow_contract.rs`: scratch repositories under `target/` with two throwaway
ed25519 keys (`ssh-keygen -N ""`) exercise every acceptance and refusal path of the script; static checks pin the
workflow trigger, permissions, SHA-pinned actions, draft-only creation, the absence of signing, pushing, secrets and
artifacts, the token scope and the `env:`-only rule for expressions.

## 4. Candid Review Round 1 (CHANGES_REQUESTED) and Fixes

- MAJOR: `build` and `draft` checked out `github.ref` (the tag name, resolved again), so a tag moved after
  verification would be built. Now `verify` checks that the tag still points at `github.sha` and outputs the
  commit; `build` and `draft` check out `github.sha` and refuse any other `HEAD`.
- MAJOR: the gate ran from the unverified tagged commit. `verify` now checks out `main` and runs the gate from it.
  Because GitHub reads the workflow file itself from the tagged commit, the draft job runs in the environment
  `release`, and the docs, ADR amendment (5a) and owner checklist require a `v*` tag ruleset and a required
  reviewer on that environment.
- MINOR: `verify-tag` uses `refs/tags/<tag>`; signers are read from the `main` tip, so a revocation applies.
- Found while fixing: the release-notes `awk` exited on the first section heading and produced empty notes; a test
  now runs the workflow's own `awk` program on a sample changelog.

## 5. Candid Review Round 2 (CHANGES_REQUESTED) and Fixes

- MAJOR (docs): the environment was presented as a guarantee, but a pushed tag can rewrite the workflow and drop
  it. The docs, workflow header and ADR amendment now name the `v*` tag ruleset (with branch protection of `main`)
  as the control that matters, and the environment as a confirmation for unmodified runs only.
- MINOR: the owner checklist says to create the environment before the first tag (GitHub would auto-create it
  unprotected) and how to configure it.
- MINOR: the gate refuses a signed tag object whose own `tag` header names another tag; the draft job re-fetches the
  tag and stops if the tag object changed since verification.

## 6. Verification

- `cargo test --locked -p soos-invariants --all-features release_`: all green; `shellcheck` clean.
