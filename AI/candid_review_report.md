# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/setup-eye-model-download`
- **Base (merge-base)**: `cf47be97`
- **Reviewed-Diff-Fingerprint**: `15619be32a06ea3c99e5a2a7b14029683fcd15fae12d5f32951bca3910d2ab90`
- **Audited Files**: `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/456_setup_eye_model_download.md`, `Docs/DAEMON.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `crates/admin-cli/src/presence_intent.rs`, `crates/admin-cli/tests/it/presence_intent_status_tests.rs`, `crates/daemon/src/eye_state_backend.rs`, `crates/setup-tui/src/answers.rs`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/decisions.rs`, `crates/setup-tui/src/main.rs`, `crates/setup-tui/src/platform.rs`, `crates/setup-tui/src/progress.rs`, `crates/setup-tui/src/terminal.rs`, `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/decisions_tests.rs`, `crates/setup-tui/tests/it/eye_model_tests.rs`, `crates/setup-tui/tests/it/main.rs`, `models/optional_models.toml`, `scripts/download_models.sh`, `scripts/setup.sh`, `tests/invariants/src/eye_model_setup_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

Third pass on `feat/setup-eye-model-download` (GitHub #881) after the rebase onto origin/main
cf47be97 (#882). `git range-diff fae93ead..97f9f65b cf47be97..e8e069da` shows that dcbb689e and e8e069da
equal the reviewed 364ebcc5 and 97f9f65b. The only differences are context lines of `AI/DECISIONS.md`
added upstream by #882, so the earlier APPROVED analysis carries over.

The new commit c2f0f965 resolves the open points:
- It adds `eye_model_set_aside cp|mv`. `EYE_MODEL_FILE_BACKUP` is set only after the copy or move
  succeeds. A partial backup is deleted and never moved over the intact file, and the failure is
  reported after a full undo.
- The candidate-size check now runs after the foreign-table SKIP, so an administrator's own table
  is skipped instead of failing.

One new MINOR finding (a narrow signal window on the `off` path) fails closed and does not block approval.

## 2. Test Changes

- `tests/invariants/src/eye_model_setup_contract.rs`: `for n in 1..=11` becomes `1..=12`. The
  matrix-row check now also requires EMD12, so it is stricter.
- `tests/invariants/src/setup_contract.rs`: the new EMD12 tests are additions only.
- No assertion is removed or loosened, and no escape hatch is added. Justified.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `cp` failure on `on`: the partial backup is removed and the variable stays empty.
  `eye_model_abort` restores the manifest and leaves the original file untouched (EYE_MODEL_FILE_ADDED
  is false). The original 4.1 is fixed. PASS.
- `mv` failure on `off`: `mv` within one filesystem is atomic, so the file stays in place and the
  empty mktemp is removed. PASS.
- Foreign table with a near-limit manifest: SKIP now comes before the size check. PASS.
- Ordering: `set_aside` runs after `JOURNAL+=(eye_model_changed)`, so on failure `eye_model_abort`
  pops exactly that entry. PASS.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
See finding 4.1. Every failure exits through the abort path, and the double blink stays refused. PASS.

### Test Integrity & Anti-Weakening
Section 2. `soos-invariants --lib -- emd setup_contract`: 109 passed. `bash -n` on both scripts: OK. PASS.

### Memory, Bounds & Secrets
The backup is a 0600 mktemp in the root-owned models directory. No change to the download or
verification path since the second pass. PASS.

### Supply Chain & Automation
Unchanged since the second pass. PASS.

### English-Only Policy
All additions are in English. Matrix EMD1-EMD12 IDs are unique. PASS.

## 4. Detailed Findings & Action Items

- **4.1 [MINOR]** `scripts/setup.sh:4676` (`eye_model_set_aside mv`). For the `off` path the
  variable is now set only after `mv` returns. A SIGINT/SIGTERM handled between the `mv` and the
  assignment runs `rollback_journal` with an empty `EYE_MODEL_FILE_BACKUP`. The manifest (still
  attesting the model) is restored, but the moved file stays orphaned under its hidden name.
  soos-daemon would then refuse to start at its next restart. This fails closed, the window is a few
  shell statements, and the old code had no such window for `mv` because a rename is never partial.
  Fix: for `mv`, assign the variable before the rename (keep the deferred assignment for `cp` only).

## 5. Final Verdict

**VERDICT: APPROVED**
