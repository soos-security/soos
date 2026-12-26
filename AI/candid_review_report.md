# Candid Review Report

- **Date**: 2026-12-26 (fifth review; replaces the one of `28882322…`)
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `aadbf9dd`
- **Reviewed-Diff-Fingerprint**: `edefcf16277eb0583bdee0baaa2ada1cf51d8c96dd81342450bd684b79ba2520`
- **Audited Files**: the merge `c099b56b` (its 7 files, the conflict of this report included) and the installer steps of this
  branch under the new rollback rules. The rest of the branch is unchanged since the four reviews of today and rests on them.

## 1. Executive Summary

The merge changed nothing but what `main` brought (#1006), and the diff of the branch against `main` has the same lines as
before. The new installs of this branch roll back completely under the new rules: measured on real runs of `install.sh`
into scratch stages. One MINOR finding: the mode of an existing `SoosLockDesigns` directory is not corrected, unlike its
siblings. **The owner has not agreed yet to the cost of the alarm over the curtain (7 to 9 % of one core, accepted bound 2 %):
this approval does not replace that answer, due before the merge into `main`.**

## 2. Test Changes

- By the merge, all from #1006 and already in `main`: LKI3 gets four existing directories with other modes (stricter);
  fixtures of `setup_contract.rs` and `setup_user_phase_contract.rs` set their modes explicitly. No assertion changed.
- By this branch: none since the fourth review. `test_lde11_install_and_uninstall_the_designs` stands next to the extended
  LKI3, both whole.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Merge: the automatic merge of both parents equals the commit, except for this report, the only conflict, where the version
  of the branch was kept. Changed lines from the first parent equal those of #1006; changed lines of the branch against `main`
  are the same before and after → PASS.
- `scripts/install.sh` run unprivileged with `--destdir`, `umask 002`, whole stage compared (path, type, mode, link, content):
  - empty stage, failure at the model step after the designs were installed: stage as before → PASS;
  - older `Banner.qml` (0600), older picture, a foreign file and a directory at 0775, same failure: all as before → PASS;
  - the same stage, success: the six files and the picture 0644 → PASS;
  - a link in place of `SoosLockDesigns`, `quickshell` or `lockscreen`: refused, stage as before, nothing written behind the
    link → PASS;
  - a link in place of `Curtain.qml`, late failure: link back, its target untouched → PASS;
  - an existing directory at 0700, success → FINDING M1.
- No plain `chmod` in the steps of this branch, so no change of mode escapes the journal → PASS.
### PAM Concurrency & Deadlines
- Nothing in `crates/` changes in the merge → PASS.
### Panic Safety & Fail-Closed
- A failed install ends non-zero and says that everything was rolled back, which was true in every run → PASS.
### Test Integrity & Anti-Weakening
- See section 2 → PASS.
### Memory, Bounds & Secrets
- Unchanged → PASS.
### Supply Chain & Automation
- `stat` joins the required tools of the preflight (coreutils, like the others) → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR] M1** `scripts/install.sh:1278` (older than the merge) — `ensure_dir "${TARGET_LOCK_DESIGNS_DIR}" 0755` lacks
  `owned`, which the GNOME extension, the KDE wallpaper and, since #1006, `SoosLockEyes` have. The mode of an existing
  directory is then left as it is. Measured: with both directories at 0700 before, a successful install leaves
  `SoosLockDesigns` at 0700 and puts `SoosLockEyes` at 0755. On a real system the lock screen of the user could then not read
  the designs (KDE shows only the blue background), and a new install would not repair it; a directory open to others would
  stay open too. It needs a directory made by something other than this script. Correction: add `owned`; the rollback of
  #1006 then covers the mode, and `SoosLockDesigns` belongs in the list of LKI3.

Tests run: no cargo command, as asked. The installer runs above, and `bash -n scripts/install.sh`.

Not checked: the Rust tests, clippy and the workspace gate on the merged tree (run by the author at the same time; the push
must wait for them); an install as root on a live system; the packages; real Plasma 6, quickshell, swaylock-plugin or
hyprlock (LDE13); the CPU figures; whether the pull request asks the owner about the cost.

## 5. Final Verdict

**VERDICT: APPROVED**
