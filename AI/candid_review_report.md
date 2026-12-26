# Candid Review Report

- **Date**: 2026-12-26 (fourth review; replaces the one of `78fcf384…`)
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `28882322933e77ef3b2ee68ee13e07d5ef94b308c33063055fb7e32fbd89d4c0`
- **Audited Files**: every hunk of `cea4f3b4` (7 files) with the code around it. The rest of the branch rests on the three
  reviews of today, and the commits of `fix/logo-single-shape` and `feat/gnome-lock-designs` on their own approvals.

## 1. Executive Summary

Both MINOR findings of the third review are solved: a change of the output size shows no red, and the records say that the
cost of the alarm over the curtain awaits the owner. No defect was found in the correction. **The owner has not agreed to
that cost yet: this approval does not replace the answer, which is due before the merge.**

## 2. Test Changes

- `lock_designs_contract.rs` (LDE5): the pinned `Behavior` is the one on `share` instead of `y`; still exactly one, and still
  off with `reduced`. Same strictness.
- `scripts/lock_designs_qml_check.sh`: two checks added, red during a refusal and none after a resize at rest. With the
  former animation of `y` put back the probe fails ("red without a refusal"), so it does catch the defect.
- No assertion removed or loosened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Share of the red at each drawn frame, `basic` and `threaded` loops, in the four centre bands:
  - refusal in and out: 0 to 1 and back over about 260 ms, from the value on the screen, no flash → PASS;
  - resize during a refusal: stays 1; at rest: stays 0; in the middle of the rise: goes on from 0.52 → PASS;
  - out, then in again after 80 ms: turns round at 0.48, ends at 1 → PASS;
  - reduced motion: 0 or 1 in the first frame, a resize included → PASS;
  - `leave()` during a refusal: down to 0 while the bands rise → PASS;
  - curtain loaded during a refusal: rises from 0 → PASS.
- Records: the ADR, matrix row ITA47 and walkthrough 492 section 6 give 7 to 9 % against the accepted 2 %, "about 2 %" for the
  banner, and say that the owner has not agreed yet. Honest → PASS.
### PAM Concurrency & Deadlines
- Nothing in `crates/pam`, `crates/daemon` or `crates/protocol` changes → PASS.
### Panic Safety & Fail-Closed
- No Rust production code changes in this commit → PASS.
### Test Integrity & Anti-Weakening
- See section 2 → PASS.
### Memory, Bounds & Secrets
- Unchanged → PASS.
### Supply Chain & Automation
- The probe stays offscreen → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION] S1** `AI/DECISIONS.md:330` — "asked in the pull request of GitHub #1008" is true only once the pull request
  puts the question; its description must do so. When the owner has answered, replace this sentence, the one of ITA47 and the
  one of walkthrough section 6 with the answer.
- **[SUGGESTION] S2** `Docs/LOCKSCREEN_WIDGET.md:191` — the user page gives the 7 to 9 % without saying that it is above the
  accepted bound or awaits an answer. The records say it, so this is optional.

Tests run: `soos-invariants -- lock`: 255 pass and `test_lkg7_*` fails, as documented for the stacked branch.
`cargo fmt --check` is clean. Both QML probes pass with Qt 6. The Rust crates did not change since the third review, where
their tests passed; they were not run again.

Not checked: real Plasma 6, quickshell, swaylock-plugin or hyprlock (LDE13); the widget in a headless compositor; the CPU
figures; the full workspace gate, clippy, `cargo deny` and package builds; whether the pull request asks the question.

## 5. Final Verdict

**VERDICT: APPROVED**
