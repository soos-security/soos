# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/install-rollback-dir-modes`
- **Base (merge-base)**: `58ce053b`
- **Reviewed-Diff-Fingerprint**: `a19b7d9ad6a1790bfd53bcc878113a2ba38f3c15804e9d36b7349049c93c1f04`
- **Audited Files**: `scripts/install.sh`, `tests/invariants/src/lockscreen_installer_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`, `Docs/PACKAGING_AND_PROVISIONING.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/488_install_rollback_dir_modes.md`

## 1. Executive Summary

Second review. The first one (fingerprint `945f5641…`) approved the change with one minor finding and two suggestions. The minor finding and the first suggestion are now fixed in `scripts/install.sh`; comparing the two frozen patches shows no other change. The staging runs of section 3 were repeated on the new version; the rest of the first review was not redone.

`install.sh` now records the mode of an existing soos-owned directory before it changes it, and the rollback restores it. The defect is real and the fix works: with the base script a failed staging install left the changed modes behind; with the new script the tree is identical again. One suggestion remains (test coverage), not blocking.

Not done by this review:

- No cargo command was run: the Rust tests were read, not executed. The author reports `soos-invariants` passing under `umask 002` and `umask 022`, 1742 tests in each. That is the author's result; this review neither repeated it nor established whether it was obtained before or after the two fixes.
- No live or root install. The `chown` steps, `/run/soos`, the master key, the PAM snapshot, group creation and removal, and systemd were only read.
- `shellcheck` (a CI step) is not installed here; `bash -n` and layer 1 (`scripts/candid_review.sh`) pass.
- Only GNU coreutils was used; BusyBox `stat` and `chmod`, and directories with access control lists, were not tried.
- No signal was sent to a running install; the fix of the interruption window was only read.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed or changed assertions: none. New escape hatches (`#[ignore]`, `should_panic`, tolerances): none. New inline test modules: none.
- `lockscreen_installer_contract.rs`, LKI3: four existing directories with explicit modes are added before the unchanged whole-tree comparison, which includes modes. This makes the test stricter; the same directory modes on the base script leave differences.
- `setup_contract.rs`, `test_rh8`: `~/.cargo` is set to 0755. The refusal case now depends only on the 0664 file, so it is not weaker.
- `setup_user_phase_contract.rs`: a `create_config_dir` helper sets 0755, and `daemon.toml` is set to 0644 before the first snapshot. The refusal of a writable configuration directory is still tested by `test_set_u20`, unchanged, with an explicit 0775.

## 3. Deep Reasoning Audit

### Logic & Architecture

Staging runs in a scratch directory, with a model that fails verification:

- Previous modes 2775, 1777, 3770, 0555 and 0500, including a state directory without the write bit: tree identical after the rollback: PASS.
- `biometrics` as a symbolic link to a directory: `stat -L` reads the directory that `chmod` changes, and its mode is restored: PASS.
- Directories created by the run are removed and never recorded for a mode restore: PASS.
- Reverse order restores children before their parents: PASS.
- Successful install with a 0700 `SoosLockEyes`: exit 0, both eyes directories 0755, backup directory removed: PASS.
- `chmod` refused during the install (`chmod` stub): the rollback skips the unchanged directory, reports "all changes were rolled back", leaves the tree identical and removes the backup directory: PASS (minor finding of the first review, fixed).
- `stat` failing in the rollback gives an empty mode, so `chmod` is still tried and a failure still reported. Read only: PASS.
- `set -e`: `previous` is declared separately from its assignment, so a failing `stat` aborts before any change; no caller runs `ensure_dir` in a condition: PASS.
- `set -u` in the rollback, which `set +e` does not turn off: the mode is now appended before the directory, so every listed directory has a mode at the same index. Read only: PASS (suggestion of the first review, fixed).

### PAM Concurrency & Deadlines

- No file of `crates/pam` changes: PASS.

### Panic Safety & Fail-Closed

- No Rust production code changes. A failed install still exits non-zero, and a mode that cannot be restored is reported: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS. Special bits and symbolic links have no automated test: see section 4.

### Memory, Bounds & Secrets

- After a failed install a loose previous mode comes back (for example `biometrics` 0755), where the base script left 0700. That is the state before the run, and the biometric store still refuses a group- or world-writable directory (`FORBIDDEN_STORE_DIR_BITS`): PASS.
- The owner changed by `chown` in a live install is not restored, as before; the walkthrough says so. Read only.
- The refusals to install through a symbolic link still run before `ensure_dir`: PASS.

### Supply Chain & Automation

- `stat` joins the preflight tools. It belongs to coreutils like the others, and the restricted tool lists of the installer and setup test harnesses contain it: PASS.

### English-Only Policy

- All added text is English: PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/lockscreen_installer_contract.rs:269` — no case has a special bit, a directory without the write bit, or a symbolic link, so replacing `stat -L` with `stat`, or moving the restore before the removals, would go unnoticed. The refused `chmod` case has no automated test either. Left as it is by the author. Correction: use such a mode for one of the four directories, and add a linked one.

## 5. Final Verdict

**VERDICT: APPROVED**
