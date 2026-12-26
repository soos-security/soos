# Candid Review Report

- **Date**: 2026-12-26 (sixth review; replaces the one of `edefcf16…`)
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `aadbf9dd`
- **Reviewed-Diff-Fingerprint**: `fb152b99785be1d43fe4704049f8467b7876eccb683ecfcea3a438444a71a10c`
- **Audited Files**: every hunk of `97e07246` (`scripts/install.sh`, `lockscreen_installer_contract.rs`, this report). The rest
  of the branch is unchanged since the five reviews of today and rests on them.

## 1. Executive Summary

The MINOR finding of the fifth review is solved: an install puts an existing `SoosLockDesigns` directory back to 0755, and a
failed install gives it its previous mode again. No finding is left. **The owner has not agreed yet to the cost of the alarm
over the curtain (7 to 9 % of one core, accepted bound 2 %): this approval does not replace that answer, due before the merge
into `main`.**

## 2. Test Changes

- `test_lde11_install_and_uninstall_the_designs`: new check, a directory at 0700 is at 0755 after the next install. It fails
  without the correction: the fifth review measured 0700 there.
- `test_lki3_late_failure_rolls_back_the_adapters`: `SoosLockDesigns` at 0775 joins the directories whose mode must come back.
- No assertion removed or loosened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `install.sh` run unprivileged with `--destdir`, `umask 002`, whole stage compared (path, type, mode, link, content), with the
  directory at 0700, 0775, 0777 and 0500 before and an older `Banner.qml` in it: a late failure restores everything, a success
  ends at 0755 → PASS.
- Empty stage: 0755 → PASS.
- A link in place of the directory is refused before any change of mode; its target stays at 0700 → PASS.
### PAM Concurrency & Deadlines
- Nothing in `crates/` changes → PASS.
### Panic Safety & Fail-Closed
- A failed install ends non-zero and rolled back everything in every run → PASS.
### Test Integrity & Anti-Weakening
- See section 2 → PASS.
### Memory, Bounds & Secrets
- Unchanged → PASS.
### Supply Chain & Automation
- One word added to an installer step that #1006 already journals → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

None.

Tests run on this commit: `soos-invariants -- lockscreen_installer lock_designs`: 36 pass, 0 fail. `cargo fmt --check` and
`bash -n scripts/install.sh` are clean.

Not checked by this review: the workspace gate. The author reports, for the merge `c099b56b` just below this commit, a clean
clippy and 8373 tests that pass, with two known failures (`test_lkg7_*` and `test_camera_device_path_uses_stable_by_id`); that
report was not repeated here, nor was the second failure examined. Also not checked: an install as root on a live system; the
packages; real Plasma 6, quickshell, swaylock-plugin or hyprlock (LDE13); the CPU figures; whether the pull request asks the
owner about the cost.

## 5. Final Verdict

**VERDICT: APPROVED**
