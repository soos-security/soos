# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/pam-success-done`
- **Base (merge-base)**: `3f7fbf5`
- **Reviewed-Diff-Fingerprint**: `668fa14bb185208016e994600721e31bf538df8482a39ea01486106b3011d13a`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_pam_success_done.md`,
  `AI/auditor_constraints_pam_success_done.md`, `AI/walkthroughs/264_pam_success_done.md`,
  `Cargo.lock`, `Cargo.toml`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `crates/admin-cli/Cargo.toml`,
  `crates/admin-cli/src/{args,gdm,lib,main,pam_check}.rs`,
  `crates/admin-cli/tests/{gdm_flag_path_tests,pam_success_done_tests}.rs`,
  `packaging/pam/fedora/soos/README`, `packaging/rpm/soos.spec`, `scripts/install.sh`,
  `tests/invariants/src/{lib,pam_success_done_contract}.rs`

Fresh, independent review after the rebase onto `origin/main` `3f7fbf5` (security review batch 10,
GitHub #487: #574 `PSTK-01`, #575 `PSTK-02`, #581 `PSTKC-01`). The earlier reports were bound to
the old base and are void; only the raw diff `origin/main...HEAD` was judged, against the issue
and its finding sub-issues (fix-design caveat `G302-03` included), `AI/ARCHITECTURE.md` and
`Docs/SECURITY_AND_QUALITY_GUIDELINES.md`.

## 1. Executive Summary

The branch adds a read-only `soos-admin pam check` (bounded flattener of `include`/`@include`/
`substack`, then a face-vs-password simulation over every assignment of up to 8 conditional
rules), makes `gdm enable` refuse to insert its `[success=done]` block when the password path
still runs an enforcing auth rule after the anchor (in the edited file, a later delegation, or the
anchor's own shared stack after its credential module), derives the `gdm disable`/`status` flag
from the rule `pam_soos.so` applies (`PamConfig::is_disabled`) and refuses a flag the module never
reads, and gates the `custom/soos` authselect activation hint (installer and RPM `%post`) on
local-only profiles.

`crates/pam` is untouched: no PAM/FFI path, no IPC and no daemon code change. No existing test is
modified or removed. Every new refusal fails closed (unanalysable tail refuses, unfollowable run
counts every enforcing rule). #574 is only partly remediated: the packaged Debian pam-config still
ships `[success=done]` (PSK12, deferred to the owner because an existing contract test would need
migration); the branch documents the behaviour, provides `pam check`, and references the issue
(`Refs #574`) instead of closing it. This matches the "smallest" fix named by the finding plus
the `pam check` deeper item; the `substack`/jump form is recorded as an owner question. No
CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3)

Commands run on `target/candid_diff.patch`:

- Test files touched: `crates/admin-cli/tests/gdm_flag_path_tests.rs` (new),
  `crates/admin-cli/tests/pam_success_done_tests.rs` (new), `tests/invariants/src/lib.rs`
  (one `mod pam_success_done_contract;` declaration appended, nothing removed),
  `tests/invariants/src/pam_success_done_contract.rs` (new).
- Removed/changed assertions (`^-` lines with `assert`, `#[test]`, `proptest!`,
  `should_panic`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`):
  **none**.
- Inline test modules: one new `mod tests` in `crates/admin-cli/src/pam_check.rs` (additions
  only; its `unwrap`/`expect` are scoped by an `allow` inside the test module).

The CLI change of `--disable-file` (default removed, now `Option`) breaks no existing test: the
whole `soos-admin-cli` suite (unit and integration) passes unchanged. No contract migration was
needed, and none was performed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Scenario: Debian `@include common-auth` (packaged layout: soos `done`, `pam_unix [success=1]`,
  `requisite pam_deny`, `required pam_permit`) followed by
  `auth [success=ok user_unknown=bad default=ignore] pam_u2f.so`, `-auth required
  /usr/lib/security/pam_u2f.so`, `auth Required pam_shells.so`, and a conditional
  `[success=1 default=ignore] pam_succeed_if.so` + `[success=done default=die] pam_oath.so`.
  Built `soos-admin` and ran `pam check` on these files: all four reported with file and line,
  exit 1. Controls: `auth substack common-auth` + `required pam_u2f.so` (confined `done`),
  `optional pam_gnome_keyring.so`, and an `account required` line are correctly not reported.
  PASS.
- Scenario: `action()` semantics vs pam.conf(5): keyword controls case-insensitive, bracket keys
  with `default` fallback and implicit `bad`, `done`/`die` terminate, `N` jumps; jumps over a
  `substack` node or past the frame end mark the run unknown (fail closed, reported as
  unanalysed / refused). PASS.
- Scenario: `gdm enable` gate-copy exemptions: an identical `required`/`requisite` copy that ran
  before the managed rule, `pam_faillock authsucc` after an enforcing `preauth` gate, and the
  anchor stack's `pam_deny.so` only when reached in every assignment. Each exemption is sound
  (the earlier copy already decides the stack via the `done` "unless a prior failure" rule), and
  a conditional `pam_deny.so` is still refused. PASS.
- Scenario (#581): `--pam-file /etc/pam.d/sddm` with no `--disable-file` now derives
  `/etc/soos/sddm.disable`; `--disable-file /root/gdm-off` is refused for `disable` and warns for
  `status` (status recomputed from `/etc/soos`); a non-flag-safe service name refuses. The rule is
  pinned to `PamConfig::is_disabled` by `test_pstkc01_flag_rule_matches_pam_module` through a
  `soos-pam` dev-dependency (not a runtime dependency). PASS.
- Scenario (#575): `install.sh` hint for `sssd with-mkhomedir`, `winbind`, `nis`, an empty
  profile, `custom/soos ...`, and `local with-faillock with-silent-lastlog` (feature carried over,
  `with-faillock` de-duplicated, no `--force`). RPM `%post` uses whole-profile `case` patterns
  (no `%%` expansion pitfall), verified by PSK10b running the macro-expanded block. PASS.
- Scope: everything in the diff maps to #574/#575/#581 and their documentation; no unrelated
  change. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched; the new code lives in the root admin CLI only. No Tokio, thread or
  blocking call is added to the PAM module. PASS (not applicable).

### Panic Safety & Fail-Closed

- Scanned every added production line under `crates/*/src/`: no `unwrap()`, `expect(`, `panic!`,
  `todo!`, `unreachable!` or `unsafe`; slice access uses `get`, arithmetic is checked or
  saturating, the assignment enumerator uses `checked_mul`/`checked_rem`. The only `unwrap` is in
  the `#[cfg(test)]` module. PASS.
- No path from an error to `PAM_SUCCESS` (no PAM code changed). Every analysis error in
  `gdm enable` refuses and writes nothing; `pam check` reports an unanalysable service as
  `[UNKNOWN]` with exit 2, never as clean. PASS.

### Test Integrity & Anti-Weakening

- No existing assertion removed or changed (section 2).
- Mutation 1: `gdm_tail_skips` replaced by `Ok(None)` in `plan_gdm_enable` → 15 of the 30
  `pam_success_done_tests` fail (every `refuses_*` test, including the conditional-deny and
  anchor-stack ones). Mutation 2: the `is_module_service_flag` check in `gdm disable` bypassed →
  `test_pstkc01_disable_refuses_flag_not_read_for_service` and
  `test_pstkc01_disable_refuses_arbitrary_flag_name` fail. The new tests pin the fixes.
- Positive controls exist (stock Ubuntu tail, packaged Fedora and Arch stacks, clean after
  `gdm enable`), so an over-eager refusal would also be caught. PASS.

### Memory, Bounds & Secrets

- Every read is bounded (`read_bounded_utf8`, 64 KiB), plus 256 services, 4 include levels,
  32 file opens and 1024 rules per service, 8 branch points (at most 6561 runs per scenario).
  Include targets are validated as plain names inside the PAM directory (no `/`, no leading
  `.`). Operator-visible text goes through `printable()` (control characters replaced). No
  credential, frame or embedding is touched or logged. PASS.

### Supply Chain & Automation

- `Cargo.toml`/`Cargo.lock`: only the in-workspace `soos-pam` added as a dev-dependency of
  `soos-admin-cli`; no third-party crate. `scripts/install.sh` and `packaging/rpm/soos.spec`
  change only messaging and a `case`; `bash -n scripts/install.sh` passes. No `.github/` change.
  PASS.

### English-Only Policy

- Code, comments, docs, ADR, walkthrough and commit messages are English. No owner-host data and
  nothing from `target/security-review/` in the diff (scanned for home paths, host names, mail
  addresses, private addresses). PASS.

### Commands Run

- `cargo test -p soos-admin-cli -- --test-threads=4`: all pass.
- `cargo test -p soos-invariants pam_success_done -- --test-threads=4`: 7 passed.
- `cargo test -p soos-pam -- --test-threads=4`: all pass.
- `cargo fmt --all -- --check`: clean. `cargo clippy -p soos-admin-cli -p soos-invariants
  --all-targets --all-features -- -D warnings`: clean.

## 4. Detailed Findings & Action Items

- **[MINOR]** `packaging/pam/debian/soos` (unchanged) — #574's main Debian vector (`sudo` /
  `gdm-password` with `@include common-auth` followed by a second factor) is still downgraded to
  face-only on a host where the administrator does not run `soos-admin pam check`; the branch
  documents it and defers the `[success=end]` pam-config to the owner (PSK12). Keep #574 open
  (`Refs`, not `Fixes`) until PSK12 lands; the PR description must say so.
- **[MINOR]** `crates/admin-cli/src/main.rs:202` — with an explicit `--disable-file` outside
  `/etc/soos`, `gdm enable` only warns and then still removes that file (pre-existing behaviour,
  root-only CLI). Consider refusing `enable` like `disable` in a follow-up.
- **[MINOR]** `AI/walkthroughs/264_pam_success_done.md` — numbered below the newest walkthrough on
  `main` (271); acceptable if 264 was reserved for this batch, otherwise renumber.
- **[SUGGESTION]** `crates/admin-cli/src/pam_check.rs` `action()` — the failure branch is
  explored only through the `auth_err` key; a bracket that jumps or terminates only on another
  code (`user_unknown=N`, `cred_insufficient=die`) is not explored. Rules after such a jump are
  still reached on the explored default path, so this does not hide a skipped rule in the tested
  layouts, but forking on every distinct action listed in the bracket would remove the gap.

## 5. Final Verdict

No CRITICAL or MAJOR finding. Every in-scope finding has a fix with tests that fail without it,
or a written, owner-gated deferral (PSK12).

**VERDICT: APPROVED**
