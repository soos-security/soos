# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/pam-success-done`
- **Base (merge-base)**: `0cd12be`
- **Reviewed-Diff-Fingerprint**: `2899b5b0f83dd0679f9b8c6c80d8b90aeb7d75410e7bba414f03a0713a93da72`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_pam_success_done.md`,
  `AI/auditor_constraints_pam_success_done.md`, `AI/walkthroughs/264_pam_success_done.md`,
  `Cargo.lock`, `Cargo.toml`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `crates/admin-cli/Cargo.toml`,
  `crates/admin-cli/src/{args,gdm,lib,main,pam_check}.rs`,
  `crates/admin-cli/tests/{gdm_flag_path_tests,pam_success_done_tests}.rs`,
  `packaging/pam/fedora/soos/README`, `packaging/rpm/soos.spec`, `scripts/install.sh`,
  `tests/invariants/src/{lib,pam_success_done_contract}.rs`

Fresh review after the rebase onto `origin/main` `0cd12be` (security review batch 10, GitHub #487:
#574 `PSTK-01`, #575 `PSTK-02`, #581 `PSTKC-01`; PR #650). The previous report (fingerprint
`668fa14b...`, base `3f7fbf5`, branch tip `2c1cfc2`) is void because the base moved; the raw diff
`origin/main...HEAD` was re-judged in full.

## 1. Executive Summary

The only commit between the old base `3f7fbf5` and the new base `0cd12be` is #654
(`url` 2.5.8 -> 2.5.9 and `form_urlencoded` 1.2.3 in `Cargo.lock`, plus its own review report).
It touches no file of this branch except `Cargo.lock`, in hunks disjoint from the branch's single
lockfile hunk (`soos-pam` added to the `soos-admin-cli` dependency list).

Rebase equivalence was verified mechanically: `git diff 3f7fbf5 2c1cfc2` and
`git diff 0cd12be HEAD`, both excluding `AI/candid_review_report.md` and with `index` lines
stripped, are byte-identical. The branch content is therefore exactly the previously approved
change; no conflict resolution altered code, tests, docs or packaging. The resulting
`Cargo.lock` carries a single `url` 2.5.9 entry and the branch's `soos-pam` dev-dependency edge,
so `--locked` builds stay consistent.

Substance (unchanged): read-only `soos-admin pam check` (bounded flattening of
`include`/`@include`/`substack`, face-vs-password simulation over up to 8 conditional rules);
`gdm enable` refuses to insert `[success=done]` when the password path would still run an
enforcing auth rule after the anchor; the `gdm` flag derives from `PamConfig::is_disabled`; the
`custom/soos` authselect hint is gated on local-only profiles. `crates/pam` is untouched. #574 is
referenced, not closed (PSK12 Debian pam-config deferral documented). No CRITICAL or MAJOR
finding.

## 2. Test Changes (mechanical listing from step 3)

Commands run on `target/candid_diff.patch`:

- Test files touched: `crates/admin-cli/tests/gdm_flag_path_tests.rs` (new),
  `crates/admin-cli/tests/pam_success_done_tests.rs` (new), `tests/invariants/src/lib.rs`
  (one module declaration appended), `tests/invariants/src/pam_success_done_contract.rs` (new).
- Removed/changed assertions: **none** (grep empty).
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`):
  **none** (grep empty).
- Inline test modules: one new `mod tests` in `crates/admin-cli/src/pam_check.rs`
  (additions only; its single `unwrap` is inside that module).

No contract migration was needed and none was performed. The rebase did not touch any test.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: could the rebase have silently re-resolved a conflict in `Cargo.lock`, `deny.toml` or a
  shared doc so that the branch now differs from the approved state? Byte-identical diff
  comparison rules this out. PASS.
- Tried: does #654 change any API or behavior the branch relies on (`soos-pam`, admin-cli, PAM
  parsing)? It only bumps `url` reachable via `soos-gui`. PASS.
- Re-checked the bounds in `pam_check.rs` (`MAX_PAM_CHECK_SERVICES` 256, `MAX_PAM_CHECK_RULES`
  1024, `MAX_PAM_CHECK_BRANCHES` 8, reuse of `MAX_PAM_INCLUDE_DEPTH` / `MAX_PAM_STACK_READS`):
  every limit is enforced before the next allocation or read and yields a refusal. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not in the diff; `soos-pam` is a dev-dependency of the admin CLI only. No
  runtime, thread or blocking call reaches the PAM module. PASS.

### Panic Safety & Fail-Closed
- Grep of added production lines in `crates/admin-cli/src` for `unwrap(`/`expect(`/`panic!`/
  `todo!`/`unreachable!`/`unsafe`: the only hit is in the test module. Unanalysable stacks refuse
  (`gdm enable`) or are reported as unanalysable (`pam check`); no path turns an error into an
  "ok". PASS.

### Test Integrity & Anti-Weakening
- Section 2: no removal, no escape hatch. The new tests exercise refusal paths that a naive
  implementation (insert unconditionally, or ignore later delegations) would fail. PASS.

### Memory, Bounds & Secrets
- Stack files read through `read_bounded_utf8`; counts capped as above; output limited to
  service names and sanitised rule text (control characters escaped, covered by the inline
  test). No secret, frame or embedding involved. PASS.

### Supply Chain & Automation
- `Cargo.lock` / `Cargo.toml`: only an internal path dependency (`soos-pam`) is added; no
  external crate, no source or license change. `.github/` and `deny.toml` are not touched by the
  branch. `scripts/install.sh` and `packaging/rpm/soos.spec` changes only print advisory
  warnings for authselect profiles; no new download or privilege. PASS.
- `cargo fmt --all --check`: clean. Build/clippy/tests are delegated to GitHub CI per owner
  instruction (no local compile this round; the code is byte-identical to the state that passed
  them before the rebase).

### English-Only Policy
- All added text in code, docs, walkthrough and this report is English. PASS.

## 4. Detailed Findings & Action Items

- None (no CRITICAL, MAJOR or MINOR finding). Carried-over note, unchanged and already tracked:
  #574 stays open for the Debian pam-config `[success=done]` deferral (PSK12, owner decision).

## 5. Final Verdict

**VERDICT: APPROVED**
