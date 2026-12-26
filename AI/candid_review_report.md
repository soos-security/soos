# Candid Review Report

- **Date**: 2026-12-26 (fourth review; replaces the one of `25b48171…`)
- **Target Branch**: `feat/gnome-lock-designs`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `a682fbfdfb0a77a9d5281dcc6f4b0d92e1c4b55f3817e22f34bcce92feefa750`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_gnome_lock_designs.md`, `AI/architect_spec_lockscreen_gnome.md`,
  `AI/walkthroughs/484_gnome_lock_designs.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/LOCK_EYES_CRATE.md`,
  `crates/lock-eyes/src/{design,lib}.rs`, `crates/lock-eyes/tests/it/{design_cases.txt,design_tests.rs,main.rs}`,
  `packaging/gnome-shell/soos-lockscreen@soos/{extension.js,stylesheet.css}`,
  `scripts/gnome_lockscreen_check.{js,sh}`,
  `tests/invariants/src/{lib,lockscreen_gnome_contract,lockscreen_gnome_designs_contract}.rs`

## 1. Executive Summary

Both findings of the third review are fixed, and no new defect was found in the five files that changed or in
what a restart of the extension at a lock can reach. The security boundary holds: no unlock path, no input
signal, inert actors, the curtain behind the prompt, one fixed spawn, a bounded exit after the unlock, and the
remote view notice with every design, with `off` and after a failure of a design.

Run: `cargo test -p soos-lock-eyes` (38 passed), `cargo test -p soos-invariants gnome` (28 passed),
`scripts/gnome_lockscreen_check.sh` with one and with two monitors (105 checks each, RESULT ok),
`scripts/candid_review.sh` (passed), and own probes on scratch copies in the same sandbox.

## 2. Test Changes

- New: `design_tests.rs`, `design_cases.txt`, `lockscreen_gnome_designs_contract.rs`.
- `lockscreen_gnome_contract.rs`: unchanged since the second review; card replaced by owner decision (spec
  section 7), migrations of LKG6, LKG8, LKG12 and LKG16 justified.
- Since the third review: LKD5 pins the condition of the early return, LKD8 pins the object that marks an import.
  The driver starts three ordinary extensions before ours. Run against the third version of the extension it
  fails ("eyes: one design at the top"), so it covers that defect.
- No `#[ignore]`, `should_panic` or tolerance was added.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Six other extensions, soos last in the order, first lock, each of the four settings: 6 restarts, one frame,
  one design, one word, one bridge process: PASS.
- Five restarts in the middle of a scan with a remote view: the same counts: PASS.
- Restart in the middle of the exit: nothing left at once and later: PASS.
- Unlock and lock again twice while the eyes load and the shell restarts the extension: one design: PASS.
- Curtain and banner both fail, or the curtain fails without a monitor: the notice shows; the banner comes with
  the monitor: PASS.
- `_setDesign` destroys the design before it: every caller has already dropped it, except a late import, which
  the mark refuses: PASS.
### PAM Concurrency & Deadlines
Not touched: PASS.
### Panic Safety & Fail-Closed
After every unlock no actor, no bridge process and no timer of the extension is left: PASS.
### Test Integrity & Anti-Weakening
PASS.
### Memory, Bounds & Secrets
Setting bounded and owner-checked, nothing logged: PASS.
### Supply Chain & Automation
No dependency or CI change; the check script stays isolated: PASS.
### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md`, row LKD11 — the row does not name the restarts by the shell at the
   first lock, which the check now covers. The row can say so in a later change.

Not covered by this review: GNOME 45 and 47 to 51, X11, HiDPI, a real monitor being unplugged, real hardware and
battery (row LKD12 is pending), and the full workspace gate.

## 5. Final Verdict

**VERDICT: APPROVED**
