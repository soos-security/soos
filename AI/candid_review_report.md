# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `fix/gnome-lockscreen-live-update`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `ed461fd5a7943804762d8145a8c8807c1136a53c0aa6a3b8e48835412d65b8f2`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_gnome_lock_designs.md`, `AI/walkthroughs/504_gnome_lockscreen_live_update.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `scripts/gnome_lockscreen_check.js`, `scripts/gnome_lockscreen_check.sh`, `tests/invariants/src/lockscreen_gnome_designs_contract.rs`

## 1. Executive Summary

Third review, on commit `3ee8d769`, of the whole diff. The findings of the first review (commit `7ffd99d3`) were found corrected in the second one (commit `b9503eb9`), where the hand-over was probed again in the isolated GNOME Shell 46. The change since then closes the MINOR finding of the second review: an import that ends after the unlock is no longer handed over and is tried again at the next look. That change was read line by line and probed on its own. No open CRITICAL, MAJOR or MINOR finding; two suggestions remain.

## 2. Test Changes (mechanical listing)

- Changed against the base: `test_lkd8_the_eyes_core_is_trusted_or_not_loaded`, count of `import(` from 1 to 2. Justified in spec section 9 and the ADR; both imports are pinned to their method, so no protection is lost.
- New: `test_lkd14_an_update_is_taken_over_without_a_new_login`, extended since the first review. Since the second one its condition also requires a locked session, which is stricter.
- `scripts/gnome_lockscreen_check.js`: new checks only, each update with its own style. The log filter of the `.sh` file accepts the expected warnings and pins the count of four of them; "starting the new version failed" is now expected 4 times, for the one broken version that was added.
- No removed test, no `#[ignore]`, no new tolerance.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Four updates with different styles, the last one removing the rule: PASS, each applied, always one sheet loaded, none after the extension is turned off.
- Eyes updated with the extension: PASS (shipped check). Two looks in a row: PASS (shipped check). Import that ends while the shell has the extension off: PASS, retried with the right style.
- Import that ends after the unlock, probed on this commit with locks of 1 and 5 ms: PASS. A version whose frame cannot be built is tried at the next lock and the version before stays with its notice; a good one is taken at the next lock.
- Locked, unlocked and locked again at once: PASS, the new version, once.
- View kept over the unlock, then a lock with a silent bridge: PASS, no word and no notice.
- Each retry uses one of the about 19 imports of a login: accepted, it needs an unlock within about 90 ms of the lock.

### PAM Concurrency & Deadlines
- Not touched. PASS.

### Panic Safety & Fail-Closed
- No `enable()`, a frame that cannot be built, a bridge start that throws: PASS, the version before comes back with its notice, and the next good update is taken without a restart.
- A version that fails and cannot turn itself off: SUGGESTION 1.
- Notice of the remote view, every painted frame, in the four designs, at rest and during a scan, and during a failed take-over (second review; that code is unchanged): PASS, no frame without it, one notice.
- No unlock path, no input signal, nothing above the password field: PASS.

### Test Integrity & Anti-Weakening
- PASS. `soos-invariants` filtered on `lkd lkg lki lde`: 66 pass on this commit. The shipped check: 185 checks pass on this commit with one monitor; 177 passed with two on `b9503eb9`.

### Memory, Bounds & Secrets
- After every unlock no actor and no bridge process, except in SUGGESTION 1. Trust rule unchanged; the eyes are checked at their plain path and imported below `/proc/self/root`, the same file. PASS.

### Supply Chain & Automation
- The sandbox now binds a temporary copy of the eyes core as writable, not the repository. PASS.

### English-Only Policy
- PASS. Nothing private in the added lines.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `packaging/gnome-shell/soos-lockscreen@soos/extension.js` (`_handOver`, `next.disable()`) — a new version that fails after it has drawn something and whose `disable()` also throws leaves its design and its bridge beside the old version, for the rest of the login. Measured with such a version. The old version cannot clean up after foreign code in general; one sentence in the spec is enough.
- **[SUGGESTION]** `packaging/gnome-shell/soos-lockscreen@soos/extension.js` (`_sync`) — `_lookForNewer()` runs after the frame is built, so a version loaded at login whose frame fails never looks for its repair. Looking also in the error path would cover it.

## 5. Final Verdict

**VERDICT: APPROVED**
