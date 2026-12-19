# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/setup-eye-model-download`
- **Base (merge-base)**: `cf47be97`
- **Reviewed-Diff-Fingerprint**: `4662f299b2f5365ae6003aa20c413916f90fcd121cb4f9996e2c82f67d71ee35`
- **Audited Files**: `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/456_setup_eye_model_download.md`, `Docs/DAEMON.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `crates/admin-cli/src/presence_intent.rs`, `crates/admin-cli/tests/it/presence_intent_status_tests.rs`, `crates/daemon/src/eye_state_backend.rs`, `crates/setup-tui/src/answers.rs`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/decisions.rs`, `crates/setup-tui/src/main.rs`, `crates/setup-tui/src/platform.rs`, `crates/setup-tui/src/progress.rs`, `crates/setup-tui/src/terminal.rs`, `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/decisions_tests.rs`, `crates/setup-tui/tests/it/eye_model_tests.rs`, `crates/setup-tui/tests/it/main.rs`, `models/optional_models.toml`, `scripts/download_models.sh`, `scripts/setup.sh`, `tests/invariants/src/eye_model_setup_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

Fourth pass on `feat/setup-eye-model-download` (GitHub #881). The diff is unchanged since the third
pass (APPROVED, fingerprint `15619be3…`) except for adb7d955, which changes only `scripts/setup.sh`
and fixes that pass's MINOR (signal window on the `off` path).
- For `mv`, `EYE_MODEL_FILE_BACKUP` and the new `EYE_MODEL_FILE_BACKUP_MOVED=true` are now set
  before the rename.
- If the rename fails, both are cleared and the placeholder is deleted.
- When MOVED is true and the original file still exists (the rename never happened), the restore
  deletes the empty placeholder instead of moving it over the original.
- `cp` keeps the late assignment.

No path restores the empty placeholder over a real file. No new findings.

## 2. Test Changes

None in adb7d955. The signal window cannot be tested deterministically.
`soos-invariants --lib -- emd setup_contract`: 109 passed. `bash -n scripts/setup.sh`: OK.

## 3. Deep Reasoning Audit

### Logic & Architecture (scenarios against `eye_model_restore`, `scripts/setup.sh:4620`, and `eye_model_set_aside`, `:4685`)
- **Signal after the mktemp but before the assignment.** The variables are still empty, so nothing is
  restored. Only an empty 0600 hidden placeholder is left behind, which is harmless. PASS.
- **Signal after the assignment but before the rename.** MOVED is true and the original still exists,
  so the placeholder is deleted and the original is kept. PASS.
- **Signal after the rename.** The original is gone, so the backup holding the real bytes is moved
  back and the restored manifest attests a present, intact file. PASS.
- **Rename fails.** `mv` is an atomic rename and the original stays in place. The placeholder is
  deleted, the variables are cleared and the step is aborted. PASS.
- **`off` succeeds and a later phase fails.** The rollback runs the restore. The file is absent
  because nothing in the `off` path recreates it, so the backup is moved back. PASS.
- **`off` succeeds and the run ends normally.** The EXIT trap's `eye_model_drop_backups` deletes the
  moved file (the intended removal) and resets MOVED. PASS.
- **Interplay with `EYE_MODEL_FILE_ADDED`.**
  - On the `off` path, ADDED is true only when the file was absent. In that case set_aside is never
    called, and the restore's `rm -f` of the absent file is a no-op.
  - With the file present, ADDED is false.
  - On the `on` path, MOVED is never set, so the `cp` backup is restored as before.
  - PASS.
- **Residual case (not a finding).** Under MOVED=true, the placeholder test is `-e file`. If another
  root process recreated the file during the step, the real backup would be deleted. That requires a
  concurrent root writer in the models directory, which is outside the threat model. The restored
  manifest would then fail closed on the hash.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
Every failure still exits through `eye_model_abort`, and the double blink stays refused. PASS.

### Test Integrity & Anti-Weakening
No test changed. PASS.

### Memory, Bounds & Secrets
No change. PASS.

### Supply Chain & Automation
No change. PASS.

### English-Only Policy
The new comments are in English. PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**
