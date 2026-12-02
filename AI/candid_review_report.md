# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `feat/nixos-support`
- **Base (merge-base)**: `c43fa80`
- **Reviewed-Diff-Fingerprint**: `b295584abb9d11f9c2aa0af6ae0d0ac45f689cc0165d7be3d9a9f6d4838fc6e5`
- **Audited Files**: `.gitignore`, `AI/DECISIONS.md`, `Docs/NIXOS.md`, `Docs/README.md`,
  `flake.lock`, `flake.nix`, `nix/models.nix`, `nix/module.nix`, `nix/package.nix`

## 1. Executive Summary

The change adds NixOS support as a flake plus three Nix expressions and a documentation
record; it touches no Rust source, no test, no script, no workflow and no FHS packaging file.
The review concentrated on the invariants this surface can break: PAM stack generation
(fail-open risk), fidelity of the ported daemon sandbox, model attestation (digest
divergence), secret or identity leakage into the world-readable Nix store, and
documentation-drift contracts. No CRITICAL or MAJOR finding remains.

This report supersedes the previous one for this branch for two reasons.

1. **The report file held two concatenated reports.** `AI/candid_review_report.md` is a
   rolling, single-branch file. It contained a truncated report for this branch (sections 1
   and 2 only, no verdict) followed by the complete report of the already-merged
   `chore/repo-hygiene` branch. The layer-2 gate reads the *first* 64-hex fingerprint in the
   file, so it read the stale `0442f34…` and failed with "the report was written for a
   different diff". The file is now a single report for `feat/nixos-support`.
2. **Two CI contracts that landed on `main` after the review now reject the branch**, and the
   fixes changed four lines (see §4).

**Delta since the previously reviewed tree (`5bb3a07`, fingerprint `0442f34…`).** `main` was
merged in, moving the merge-base from `3f7fbf5` to `cb409b7`; `.gitignore` and
`AI/DECISIONS.md` therefore shifted by content inherited from `main`, not by edits on this
branch. The only edits on this branch since the review are four lines: three metadata URLs
and one documentation table row. `flake.nix`, `nix/package.nix` (except its `homepage`),
`nix/models.nix` and `Docs/NIXOS.md` are otherwise byte-identical to the reviewed tree, so
the prior review's conclusions on sandbox fidelity, model attestation and store hygiene carry
over unchanged. The ordering and control flags of the generated PAM rules were re-verified
directly against `nix/module.nix` for this report.

**Second merge of `main` (2026-12-02, afternoon).** `main` advanced to `c43fa80` (#672,
`chore/agent-build-guide`), which conflicted on this file only: `AI/candid_review_report.md`
is a rolling, single-branch file and `main` carried #672's report. Resolved in favour of this
branch's report, which is what the layer-2 gate checks against this branch's diff. The merge
moved the merge-base from `cb409b7` to `c43fa80`, so the fingerprint above was recomputed; no
reviewed file changed. The six new `build_loop_contract` tests that #672 added pass on this
branch, and the differential invariant run is unchanged (75 FHS-dependent failures on both the
merge base and the branch, identical sets).

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch`:

- Test files touched: **none** (`grep -E '^diff --git' | grep -E 'tests?[/_.]|/tests/|fixtures'`
  returns nothing).
- Removed or changed assertions: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): **none**.
- Inline `mod tests` added or removed: **none**.

No test was modified, weakened or deleted. The two contracts that failed in CI were satisfied
by changing the reviewed artefacts, not the assertions.

## 3. Deep Reasoning Audit

### Logic & Architecture

`nix/module.nix` generates the PAM rules through `security.pam.services`, mirroring the FHS
snippets rather than reimplementing a stack:

- `auth sufficient pam_soos.so` at `unix.order - 10`, i.e. immediately before `pam_unix`
  (`autoOrderRules` spaces rules by 100). A face match authenticates; any other outcome falls
  through to the password rule. The fall-through direction is towards *more* authentication,
  not less.
- When `pam.passwordFailedEvents` is set, `auth optional pam_soos.so event=password-failed
  timeout_ms=20` at `unix.order + 10`, i.e. after `pam_unix`. Because `pam_unix` is
  `sufficient`, success never reaches it; `optional` means it cannot change the PAM result.

Both match `packaging/pam/*/system-auth.snippet`. `pam_soos.so` answers `PAM_IGNORE` on any
unavailability, so a missing daemon or model degrades to password authentication.

### PAM Concurrency & Deadlines

No change: this surface adds no Rust code and no runtime path. The `timeout_ms=20` argument on
the event rule is the value already used by the FHS snippets.

### Panic Safety & Fail-Closed

No Rust code is touched, so the `#![forbid(unsafe_code)]` and PAM panic-containment invariants
are unaffected; layer 1 re-verified them mechanically (zero `unsafe`, `unwrap`, `expect`,
`panic!` additions in PAM pathways, no async runtime in `crates/pam`, no prohibited camera or
OpenCV dependency).

One evaluation-time robustness note, not a security issue: the rule order is derived from
`config.security.pam.services.${svc}.rules.auth.unix.order`, so listing a service whose stack
has no `unix` rule fails at evaluation. That is a loud, build-time failure, never a silent
permissive stack. Recorded in §4 as an informational item.

### Test Integrity & Anti-Weakening

Nothing weakened; see §2. Both newly satisfied contracts are *stricter* checks landing from
`main`, and the branch now conforms to them.

### Memory, Bounds & Secrets

The Nix store is world-readable, so anything the module writes into it is public. The derived
`daemon.toml` holds thresholds and paths only. Keys, templates and evidence stay under
`/var/lib/soos` at runtime, outside the store; `remote.toml` is bootstrapped into the user's
own state directory, not the store. No credential, token or VAPID key is placed in a
store path by this change.

### Supply Chain & Automation

Models come from fixed-output derivations with pinned hashes (`nix/models.nix`), so a changed
upstream artefact fails the build instead of silently substituting weights — the same
attestation property the FHS path gets from its manifest. `flake.lock` pins every input.

The three metadata URLs previously pointed at the former owner's namespace
(`github.com/Mysticaly622/soos`). A freed GitHub namespace can be re-registered by anyone, at
which point unit `documentation=` links and the package `homepage` would direct operators to
attacker-controlled content. Now `github.com/soos-security/soos`, matching the repository's
own remote.

### English-Only Policy

All additions are English; layer 1 re-verified mechanically.

## 4. Detailed Findings & Action Items

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | MAJOR | `nix/module.nix` (×2) and `nix/package.nix` (×1) carried the former owner's GitHub namespace, which `repo_hygiene_contract::test_rh1_no_stale_repository_namespace` forbids. A re-registered namespace turns operator-facing links into attacker-controlled content. | **Fixed** in this diff: all three now use `github.com/soos-security/soos`; the contract passes. |
| 2 | MINOR | `Docs/README.md` lost `main`'s macOS row when `main` was merged into this branch: the conflict was resolved in favour of the branch's older wording ("separate private `soos-macos`"), which `portable_crates_contract::test_msr_docs_describe_the_port_in_this_repository` forbids since the port moved into this repository (#657). | **Fixed** in this diff: `main`'s wording restored, the NixOS row kept; the contract passes. |
| 3 | MINOR | The report file held two concatenated reports, so the layer-2 gate read a stale fingerprint. | **Fixed**: this file is now a single report for this branch, bound to `6d683a15…`. |
| 4 | INFO | `auth sufficient pam_soos.so` short-circuits the remainder of the auth stack on success, so factors placed after the include are skipped. | **Inherited, not introduced.** The module mirrors the FHS snippets; the behaviour is tracked project-wide as GitHub #574 (`PSTK-01`) and is out of scope for this PR. |
| 5 | INFO | Listing a PAM service whose stack has no `unix` rule fails at evaluation time, because the rule order is derived from `…rules.auth.unix.order`. | **Accepted.** A build-time failure, never a silently permissive stack. |

No action item remains open for this branch.

## 5. Final Verdict

The change is confined to Nix expressions and documentation, weakens no test and no
architectural invariant, keeps secrets out of the world-readable store, preserves model
attestation through fixed-output derivations, and generates PAM rules that degrade towards
password authentication rather than away from it. The two contracts that `main` added after
the first review are now satisfied at their source.

**VERDICT: APPROVED**
