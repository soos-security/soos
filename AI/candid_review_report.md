# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-setup-switch`
- **Base (merge-base)**: `f090a607` (rebased again after #875; commits `d32b9ce5` (= `5d99afd9`), `70fb840e` (= `9f8b5831`), `43ba819a` (ADR de-duplication))
- **Reviewed-Diff-Fingerprint**: `e74b9eb63dd74afa812625064eb09f41f5b06144fa2a2cc17748c76e96554b47`
- **Audited Files**: `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/452_sonar_setup_switch.md`, `Docs/DAEMON.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `Docs/SONAR_CRATE.md`, `Docs/SONAR_HELPER_CRATE.md`, `crates/admin-cli/src/absence_lock_config.rs`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/error.rs`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/sonar_config.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/admin-cli/tests/it/sonar_config_tests.rs`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/setup-tui/src/answers.rs`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/decisions.rs`, `crates/setup-tui/src/progress.rs`, `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/decisions_tests.rs`, `crates/setup-tui/tests/it/main.rs`, `crates/setup-tui/tests/it/sonar_tests.rs`, `crates/sonar-helper/src/baseline.rs`, `crates/sonar-helper/src/cli.rs`, `crates/sonar-helper/src/error.rs`, `crates/sonar-helper/src/flow.rs`, `crates/sonar-helper/src/lib.rs`, `crates/sonar-helper/src/main.rs`, `crates/sonar-helper/src/mock.rs`, `crates/sonar-helper/src/route.rs`, `crates/sonar-helper/src/store.rs`, `crates/sonar-helper/tests/it/baseline_tests.rs`, `crates/sonar-helper/tests/it/cli_tests.rs`, `crates/sonar-helper/tests/it/link_tests.rs`, `crates/sonar-helper/tests/it/main.rs`, `crates/sonar/src/calibration.rs`, `crates/sonar/tests/it/calibration_tests.rs`, `scripts/setup.sh`, `tests/invariants/src/daemon_check_config_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/sonar_helper_contract.rs`, `tests/invariants/src/sonar_switch_contract.rs`

## 1. Executive Summary

GitHub #819 PR 4 (kept sonar baseline, `soos-admin sonar on|off`, `setup.sh --sonar`, Advanced-only
wizard question, read-only GUI row), re-reviewed after the rebase onto `1a348cc3` and a review
follow-up commit. `git range-diff 4402347a..aa26337c 1a348cc3..5d99afd9` reports the first commit
identical (`aa26337c = 5d99afd9`), so the full review of fingerprint `cb5f9edc…` (APPROVED, two MINOR,
two SUGGESTION) carries over for that commit; this report audits the follow-up `9f8b5831` in depth and
re-binds the whole diff. All four earlier findings are addressed. No CRITICAL, MAJOR or MINOR
finding remains; one SUGGESTION.

Evidence (shared target, build lock, sources touched): `cargo test --locked -p soos-sonar-helper`
(55 ok), `-p soos-invariants --lib -- ssw setup_contract` (97 ok), `bash -n scripts/setup.sh` OK.

### Re-binding after the rebase onto `f090a607` (#875)

- Patch identity: excluding `AI/DECISIONS.md`, the added and removed lines of `git diff 1a348cc3 9f8b5831`
  and `git diff f090a607 70fb840e` are identical (only hunk offsets differ); the reviewed content is
  unchanged.
- `43ba819a` touches only `AI/DECISIONS.md` (1+/3-): it removes the stale sonar ADR copies left by the
  union merge. `git diff origin/main -- AI/DECISIONS.md` is now 1+/1-: the removed line is
  byte-identical (SHA-256) to the sonar ADR line on `1a348cc3`, the added line byte-identical to the
  one reviewed at `9f8b5831` and on `origin/feat/sonar-setup-switch`; the sonar ADR occurs once and the
  eye-state ADR from main is kept.
- No duplicates from union merges: `AGENTS.md`, `AI/ARCHITECTURE.md`, `Docs/README.md` are unchanged
  versus `origin/main`; `AI/VERIFICATION_MATRIX.md` (+18 lines, SSW1–SSW15 once each) and
  `AI/MOCK_STRATEGY.md` (+5, `MemoryStore`) have no duplicated long line or matrix ID; walkthrough
  numbers 450 (main), 451, 452 are distinct. `git merge-tree` with `origin/main` is clean.
- Tests are run by the coordinator under the build lock; this re-binding builds nothing.

## 2. Test Changes

Follow-up commit, mechanical listing: no removed or changed assertion, no ignore/tolerance hatch.
Additions only: SSW3 `test_ssw3_linked_ancestor_allowed_linked_state_dir_refused` (save and load
through a linked ancestor succeed; a linked `soos` directory is refused by both, nothing written in
the link target), SSW4 `test_ssw4_file_store_paths_printed` (exact output lines), SSW10 ban list
+`print!(`, `eprint!(`, `extern `, `tempfile` (strengthening), SSW9 +needle for the plan warning.
First commit: unchanged from the previous review (no assertion removed; planned migrations of
SPI10 setup, SAH16 narrowed and compensated by SSW10, DCC9 3 -> 4, STW3 additive).

## 3. Deep Reasoning Audit

### Logic & Architecture
- `ensure_dir`: ancestors resolved with `fs::metadata` (link followed, must be a directory), the last
  component with `symlink_metadata`; then `check_dir(dir)` (real directory, owner uid, no group/other
  write), the same function `load` uses. Scenarios: linked `soos` dir -> `symlink_metadata` not a dir
  -> Unsafe; link planted after a `NotFound` (create returns AlreadyExists, now accepted) -> final
  `check_dir` refuses the link; foreign-owned or 0o777 `soos` dir -> refused; last-component detection
  uses `Path ==` (component-wise, `.` and trailing `/` normalized; `..` rejected). PASS.
- Swapped file: `load` keeps the dev/ino comparison of the opened fd; `save` keeps `create_new` 0600
  temp + rename inside the checked directory. A swap of the directory itself between `check_dir` and
  the open needs write access to its parent, i.e. the owner (or the owner's own choice of a shared
  parent); the helper runs as the owner, so no privilege boundary is crossed. PASS.
- Printed path: `baseline path <abs>` only after a successful calibration and after `baseline missing`;
  it is the owner's own state path (from the owner's own environment), no device name, level or sample;
  the helper's stdout is not parsed by the daemon (verdicts travel on the socket). PASS.
- setup.sh plan warning: read-only `grep` of `daemon.toml`, printed only when an absence-lock option
  is given and the sonar is or will be on. PASS (see SUGGESTION).

### PAM Concurrency & Deadlines
- No change under `crates/pam`. PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect` in production; every store refusal still means no emission. PASS.

### Test Integrity & Anti-Weakening
- Section 2; the new tests fail against the old asymmetric rule and against a writer following a
  linked `soos` directory. PASS.

### Memory, Bounds & Secrets
- Unchanged bounds; nothing sensitive printed. PASS.

### Supply Chain & Automation
- No Cargo, workflow or hook change. PASS.

### English-Only Policy
- All additions in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `scripts/setup.sh:5325` — the plan warning also appears for `--absence-lock on --sonar
  on` when the sonar is not on yet, although that run succeeds (the absence lock step runs before
  `phase_sonar on`); the text could say "once the sonar is on". Wording only; SSW9 pins the needle.

## 5. Final Verdict

**VERDICT: APPROVED**
