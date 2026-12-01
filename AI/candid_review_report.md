# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/enrollment-account-binding`
- **Base (merge-base)**: `5494249`
- **Reviewed-Diff-Fingerprint**: `248ce10339286cd48a4c1cd5bb16e89621785895fa8726849a38b6ac63c85e4e`
- **Review round**: 4 (rebind after the rebase onto `origin/main` `5494249`; round 3 at
  fingerprint `71e7ef42…` on base `0cd12be` was APPROVED; round 2 at `532d1eea…` on base
  `0cce947` was APPROVED; round 1 at `9105e22c…` was CHANGES_REQUESTED with one MAJOR, two
  MINOR items and one SUGGESTION)
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_enrollment_account_binding.md`,
  `AI/walkthroughs/265_enrollment_account_binding.md`, `Docs/BIOMETRIC_STORE_CRATE.md`,
  `Docs/DAEMON.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/ENROLLMENT_CLI.md`,
  `Docs/GUI_APPLICATION.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/assets/MANIFEST.toml`,
  `Docs/assets/screenshots/gui-guided-enrollment.png`, `crates/biometric-store/src/lib.rs`,
  `crates/biometric-store/src/store.rs`, `crates/biometric-store/src/template.rs`,
  `crates/biometric-store/tests/account_binding_tests.rs`,
  `crates/daemon/src/account_binding.rs`, `crates/daemon/src/dispatcher.rs`,
  `crates/daemon/src/lib.rs`, `crates/daemon/src/presence/worker.rs`,
  `crates/daemon/tests/account_lookup_cap_tests.rs`,
  `crates/daemon/tests/presence_account_binding_tests.rs`,
  `crates/daemon/tests/template_account_binding_tests.rs`, `crates/enrollment-cli/src/audit.rs`,
  `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/lib.rs`,
  `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`,
  `crates/enrollment-cli/tests/account_binding_tests.rs`,
  `crates/enrollment-cli/tests/mock_template_isolation_tests.rs`,
  `crates/enrollment-cli/tests/template_audit_tests.rs`, `crates/gui/src/app.rs`,
  `crates/gui/src/app/capture.rs`, `crates/gui/src/enrollment_target.rs`,
  `crates/gui/src/lib.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`,
  `crates/gui/tests/enrollment_target_tests.rs`, `scripts/setup.sh`,
  `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

**Round 4 (rebase rebind).** The branch was rebased from `0cd12be` onto `5494249`, which adds
#657 (macOS port moved into this repository), #651 (batch 2, `crates/remote` tailnet limiters),
#649 (batch 3, setup companion defaults and `remote.toml` reader) and #650 (batch 10,
`admin-cli pam check`, packaging pam-config). The rebase was checked mechanically:

- `git diff 0cd12be d22664d` (round 3 approved tip) and `git diff 5494249 <new tip>`, both
  without the two report files and with context, `@@`, `index` and header lines removed, are
  identical line for line. The only difference after the conflict resolution (a blank line lost
  before the `enrollment-account-binding` component in `AI/VERIFICATION_MATRIX.md`) was
  restored before this fingerprint was taken.
- Overlap with the merged batches, read without compiling: they touch no file under
  `crates/daemon`, `crates/enrollment-cli`, `crates/biometric-store`, nor `crates/gui/src/app*`,
  `state.rs`, `store_mode.rs` or `enrollment_target.rs` (main only changed
  `crates/gui/src/onboarding*.rs`, which does not use `EnrollmentGuiState`). In
  `scripts/setup.sh`, main's hunks are in the feature resolution, the remote config
  render/parse/classify functions and the companion guide; the branch's hunks (option parsing,
  `session_user`, `enroll_other_user_refused`, `phase_enrollment`, the enrollment plan line,
  `SYSTEM_ARGS`) edit none of those functions. `tests/invariants/src/setup_contract.rs` is not
  touched by main. The new `portable_crates_contract` keeps `soos-biometric-store` portable by
  dependency; the branch changes no `Cargo.*` file and adds no OS-specific API to that crate.
  No Rust function, shared type or signature is edited by both sides.
- `cargo fmt --all --check` is clean. Build, clippy and tests were not re-run locally for this
  round (owner rule: CI runs them); the branch code is unchanged since round 2.

The round 3 and round 2 summaries below still apply to the code.

**Round 3 (rebase rebind).** The branch was rebased from `0cce947` onto `0cd12be`, which adds
#652 (`p256 0.14` migration in `crates/remote`, full Arch upgrade in the package matrix, ADR
"`p256 0.14` Migration", matrix RMC39 and SDP30, walkthrough 271) and #654 (`url` lock bump).
The full raw diff against the new merge-base was re-read, and the rebase was checked
mechanically:

- `git range-diff 0cce947..0962a49 0cd12be..bd21c20`: commits 3 and 4 are identical (`=`);
  commits 1 and 2 differ only in diff context (the new main-side ADR and SDP30 rows next to the
  branch's appended entries) and in the replaced report file.
- The diff of every file except `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` and the report
  is byte-identical (ignoring `index`/`@@` lines) to the round 2 approved diff.
- `AI/DECISIONS.md`: the branch adds exactly one line; the ADR "Templates Bound to the Account
  Name" appears once and is identical to the branch tip before the rebase; main's "`p256 0.14`
  Migration" ADR appears once, unchanged.
- `AI/VERIFICATION_MATRIX.md`: the branch adds only the `enrollment-account-binding`
  component (EAB1-EAB11, each row once, in the latest form of commit `1acd422`, identical to the
  pre-rebase tip); main's SDP30 and RMC39 rows appear once, unchanged.
- No overlap between the branch's files and the files of #652/#654 except the shared
  append-only registers; the branch touches no `Cargo.*` file, so the lock changes cannot
  interact. The invariant added on main (SDP30) reads only `tests/docker/setup_packages_test.sh`,
  which the branch does not touch. Walkthrough 265 does not collide with main's 271.
- `cargo fmt --all --check` is clean. Build, clippy and tests were not re-run locally for this
  round (owner rule: CI runs them); the code under review is unchanged since round 2, where they
  were green.

The round 2 summary below still applies to the code.

Batch 11 of the 2026-11-10 security review (#488: #499 BSTO-01, #547 GUI-01, #524 ENRL-01,
#500 BSTO-02, #551 GUI-06, #620 SETA-02). The whole diff was re-read from the merge-base, with
particular attention to the round 2 delta (dev-store path resolution, primary-name check, lookup
cap). Every round 1 item is addressed in production code; the new GUI-06 regression test was
mutation-checked (it fails against the round 1 `store_mode.rs` and passes on the branch). No
existing test assertion was removed or changed. Format, clippy (`-D warnings`, touched crates,
all targets) and the tests of the touched crates are green. No CRITICAL or MAJOR finding remains.

## 2. Test Changes

Round 3: the mechanical greps were re-run on the diff against `0cd12be`: same nine test files,
no removed or changed assertion, no new escape hatch.

Mechanical listing on `target/candid_diff.patch`:

- Test files touched: `crates/biometric-store/tests/account_binding_tests.rs`,
  `crates/daemon/tests/account_lookup_cap_tests.rs`,
  `crates/daemon/tests/presence_account_binding_tests.rs`,
  `crates/daemon/tests/template_account_binding_tests.rs`,
  `crates/enrollment-cli/tests/account_binding_tests.rs`,
  `crates/enrollment-cli/tests/mock_template_isolation_tests.rs`,
  `crates/enrollment-cli/tests/template_audit_tests.rs` (all new files);
  `crates/gui/tests/enrollment_target_tests.rs` (new on the branch, round 2 adds two tests);
  `tests/invariants/src/setup_contract.rs` (additions only).
- Removed/changed assertions (`^-` with `assert`, `#[test]`, …): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): **none**.
- Inline `mod tests` lines added or removed: **none**. The only change inside an existing
  `#[cfg(test)]` module is `crates/biometric-store/src/template.rs` `metadata_tests`, which adds
  the new `account: None` field to a `TemplateWire` literal so it still compiles; no assertion
  changes.
- `setup_contract.rs`: the `id` and `getent` stubs gain one `bob` line each (fixture
  additions), plus two new tests (SETA-02). No existing line is removed.
- No `-` line exists anywhere under `tests/` or `crates/*/tests/` in the diff.

The batch-3 default migration exception is not used and not needed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **BSTO-01 (#499)**: the account name is stored inside the AEAD-authenticated CBOR payload
  (`skip_serializing_if = "Option::is_none"`, so an unbound template keeps its exact bytes),
  validated on read (`validate_account_name`, 256-byte bound, no control/`:`/`/`). The daemon
  checks a bound template against `getpwuid_r(uid)` before the reservation and the camera and
  answers `Unavailable`/`InternalError` on `Mismatch` or `NoAccount`. Scenario tried: UID reused
  by `bob` for a template recorded as `alice` → `Mismatch` → Unavailable (test
  `test_bsto01_template_of_another_account_is_unavailable`). Lookup error and timeout →
  `NoAccount` (fail closed). Presence compares the recorded name with the logind owner name.
  Fix-design caveat `G202-04` respected: no home-inode marker, no shadow last-change field; the
  same-name re-creation residual is written down in `AI/DECISIONS.md` and the walkthrough.
  Legacy (unbound) templates keep their behaviour and are flagged by `soos-enroll list`; this is
  a documented upgrade residual, not a fail-open introduced by the change. PASS.
- **GUI-01 (#547)**: the free-typed UID is gone; the UID is resolved from the name at Save
  time, the cache is bypassed on Save, root is never an implicit default
  (`resolve_default_target_uid`), replacing a listed template needs a second explicit click.
  Round 2: the direct system-store path now refuses an alias whose `getpwuid_r` name differs
  (`require_primary_name`), matching what the daemon compares and the Polkit import binds.
  Scenario: `bobby` → UID 1001 whose primary name is `bob` → `NotPrimaryName`. PASS.
- **ENRL-01 (#524)**: `--mock` templates record `soos_mock_embedding`; both production daemon
  builders call `with_expected_embedding_model(EMBEDDING_MODEL_ID)` (`crates/daemon/src/main.rs`
  lines 161 and 227), so such a template is a foreign model and never matches; `--mock` never
  replaces a real-model template (`MockWouldReplaceTemplate`). PASS.
- **BSTO-02 (#500)**: value-free journal record after each successful enroll/import/delete
  (CLI and GUI direct system-store path); values are flattened to one line, so a typed name
  cannot inject a `KEY=value` line; best effort, never fails a write. Accepted residual (root can
  suppress it) is stated. PASS.
- **GUI-06 (#551)**: round 1 MAJOR re-tested. `resolve_path` now walks components left to
  right, canonicalizing each existing prefix, and applies `..` to the resolved prefix, i.e. the
  same walk the kernel does once `DirBuilder::recursive` has created the missing directories.
  Scenarios tried: `<tmp>/missing/../var/lib/soos`, `missing/deeper/../../…`,
  `missing/../var/lib/soos/biometrics/dev`, `var/lib/soos/missing/..`, a symlink reached after
  a popped missing component, `/../` at the root, and a relative path (refused earlier by
  `RelativeDevStore`, so the empty-prefix `..` case cannot occur). All refused before any key is
  created. The overlap check is repeated after `create_private_dir` with device/inode on both the
  resolved and the raw path before `MasterKey::load_or_create`. Mutation check: the new test
  `test_gui06_parent_dir_after_a_missing_component_is_refused` FAILS on the round 1
  `store_mode.rs` and passes on the branch. PASS.
- **SETA-02 (#620)**: setup skips enrollment of an account that is not the session user (user
  half: `id -un`; root start and `--system-phase`: the invoking user) unless
  `--enroll-other-user`, prints the exact command, and forwards the option to the system phase.
  Scenario: root start through sudo as `alice` with `--user bob` → skip. PASS.
- Scope: limited to the six findings plus their docs/screenshot; no unrelated change.

### PAM Concurrency & Deadlines

`crates/pam` and `crates/protocol` are untouched. The daemon-side lookup is bounded
(250 ms timeout) and, round 2, capped at 4 lookups in flight with the slot released only when
the blocking task returns; past the cap the check fails closed without spawning. Scenario: four
hung lookups then a fast one → `NoAccount` and the fast lookup is never called; slots come back
after the hung lookups return (`test_bsto01_hung_lookups_are_capped_and_fail_closed`). A hung
daemon still cannot stall PAM: the PAM side keeps its own clamped deadline. PASS.

### Panic Safety & Fail-Closed

No new `unwrap`/`expect`/`panic!`/indexing in production code (clippy workspace lints clean).
Every new failure path maps to `Unavailable` (daemon) or a refusal (CLI/GUI); nothing maps an
error to `Allow`/`PAM_SUCCESS`. `LookupSlot::drop` runs only for a slot that was acquired, so
the counter cannot underflow. PASS.

### Test Integrity & Anti-Weakening

See section 2: zero removed or changed assertions. New tests fail against plausible wrong
implementations (GUI-06 mutation-checked above; the cap test asserts the fast lookup counter
stays 0; the alias test asserts the exact error). PAM failure paths are unaffected by this
diff. PASS.

### Memory, Bounds & Secrets

Account names are bounded (256 bytes) on write and on read; `get_template_account` reads the
size-bounded, authenticated payload through the existing decryption path and deserializes an
account-only view that skips the embedding. Audit records and `soos-enroll list` warnings carry
no embedding, score or key material; `list` does not even print recorded names. Daemon warnings
log the UID and the binding class only. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. `scripts/setup.sh` gains one option and a
skip branch; no new external command. PASS.

### English-Only Policy

All code, comments, docs, test text and commit messages are English. No owner-host material
(user names, host paths, local options) and no private review material; findings are referred
to by public issue numbers and IDs only (the `/home/bob` line is a synthetic stub fixture).
PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/gui/src/store_mode.rs:113` — between the second
  `refuse_system_overlap` and `MasterKey::load_or_create` a path component could in theory be
  swapped by another root process; the `--dev-store` path is chosen by root itself (outside the
  threat model), so this is noted only. Opening the key relative to a directory descriptor of
  the checked directory would close it completely.
- **[SUGGESTION]** `crates/daemon/src/account_binding.rs:28` — the in-flight cap is
  process-wide, so while NSS hangs one caller can keep every slot busy and every bound template
  answers `Unavailable` (PAM then falls back to the password). This is the intended fail-closed
  trade-off; it could be stated next to the `PrivateNetwork=yes` note in `Docs/DAEMON.md`.

Round 1 items: MAJOR 1 (GUI-06 `..` detour) fixed and regression-tested; MINOR 2 (alias
binding) fixed and tested; MINOR 3 (unbounded hung lookups) fixed and tested; SUGGESTION 4
(`PrivateNetwork=yes` NSS caveat) documented in `Docs/DAEMON.md`.

Commands run (lane build environment, `--test-threads=4`): `cargo fmt --all -- --check`;
`cargo clippy -p soos-gui -p soos-daemon -p soos-enrollment-cli -p soos-biometric-store
-p soos-invariants --all-targets -- -D warnings`; `cargo test -p soos-biometric-store
-p soos-enrollment-cli -p soos-gui`; `cargo test -p soos-daemon --test account_lookup_cap_tests
--test presence_account_binding_tests --test template_account_binding_tests`;
`cargo test -p soos-invariants seta02`. All green.

## 5. Final Verdict

**VERDICT: APPROVED**
