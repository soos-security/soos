# Candid Review Report

- **Date**: 2026-12-07
- **Target Branch**: `feat/logo-reveal`
- **Base (merge-base)**: `cce6a9f`
- **Reviewed-Diff-Fingerprint**: `b57a0e56caa65f487ab6e2c8d383b38fe332ec9d53683a68c103c5ead34ca656`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_brand_reveal.md`, `AI/walkthroughs/293_brand_reveal_spec.md`, `Docs/GUI_APPLICATION.md`, `Docs/REMOTE_COMPANION.md`, `Docs/UI_MOTION.md`, `Docs/prototypes/brand_reveal_prototype.html`, `tests/invariants/src/brand_reveal_spec_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

Re-review after merging `origin/main` (`cce6a9f`, which only bumps `serde_json` in `Cargo.lock`) into the branch.
The merge brings no change into the reviewed diff: the patch from the new merge-base still lists the same eleven
files and yields the same content fingerprint. The diff itself was reviewed again from scratch.

PR 1 of GitHub #709 is documentation plus one static invariant module: the 2026-12-07 ADR amending the
2026-10-13 Motion System ADR for the start-up brand reveal only, `Docs/UI_MOTION.md` section 12, the architect
spec for PR 2 and PR 3, the self-contained prototype (94 551 bytes), pointers in the GUI and remote docs, matrix
rows BRV1–BRV12, a backlog section, walkthrough 293, and `brand_reveal_spec_contract.rs` (BRV1). No production
code, no `Cargo.*`, no script, CI or hook change. No blocking finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/brand_reveal_spec_contract.rs` (new, four `#[test]`),
  `tests/invariants/src/lib.rs` (adds `#[cfg(test)] mod brand_reveal_spec_contract;` and its doc comment only).
- Removed or changed assertions (`^-` with assert/#[test]/proptest/should_panic): none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- No existing test is modified. `Docs/UI_MOTION.md` sections 1 to 11 and the Motion System ADR line are untouched;
  `cargo test -p soos-invariants -- brand_reveal ui_motion` → 13 passed, and the `remote_motion`,
  `remote_brand` and `gui_motion` contracts stay green on this tree.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Timeline: V17 entry in the prototype is `outro: 8, intro: 7.4, speed: 1.25, end: 11.1`; 8 / 1.25 = 6.4
  (`EXIT_START_S`, step 8 start), 7.4 / 1.25 = 5.92 (step 7 end), 11.1 − 8 + 6.4 = 9.5 (`REVEAL_TOTAL_S`, end row
  of 12.2). Step 11 ends at 8.00 since the exit runs at its own pace. PASS.
- `CHOSEN = 16` is zero-based and the 17th `VERSIONS` entry is `'Pinwheel exit'` (V17). Out-of-range `#vN` and
  `?v=` are clamped to the list. PASS.
- Truth first: section 12.1 and spec section 1 keep the overlay `aria-hidden`, skip-only, with the app state written
  underneath, and step 13 settles the daemon switch into its real state, never "on" when the daemon is inactive. PASS.
- Scope and granularity: Android, CSP, PAM, daemon and IPC out of scope; PR 2 plans a new std-only
  `soos-brand-reveal` crate (gui is over the split threshold) with `#![forbid(unsafe_code)]` and its doc page;
  PR 3 promises recorded (not silent) contract migrations. PASS.
- ADR is one line, amends rather than replaces the Motion System ADR, and lists exceptions as "reveal only". PASS.

### PAM Concurrency & Deadlines
- No file under `crates/pam` or any runtime crate touched. PASS (not applicable).

### Panic Safety & Fail-Closed
- Only test code; `expect`/`panic!` are confined to the invariant module under the usual `#![allow]` with a reason.
  No production path, no `Allow`/`PAM_SUCCESS` path. PASS.

### Test Integrity & Anti-Weakening
- Tried plausible wrong states: removing the ADR's "never silently weakened" clause, dropping a BRV row from the
  spec, adding an external `https://` font or `fetch(` to the prototype, or reselecting another default version;
  each breaks a named needle. The checks are needle-based (docs consistency), which is the right strength for a
  docs-only PR; behavioural tests are owed by PR 2 and PR 3 (BRV2–BRV11). PASS.

### Memory, Bounds & Secrets
- The invariant reads four repository files; the prototype is capped at 128 KiB by the test. The prototype's
  `innerHTML` sinks are fed only from in-file constants; `location.hash`, `?v` and `?t` are parsed as numbers and
  clamped, never injected. No secret, frame or embedding anywhere. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change in the reviewed diff (the
  `serde_json` bump comes from `main`, outside the diff). PASS.

### English-Only Policy
- All added prose, comments, identifiers and prototype labels are English; the Layer 1 English check passes. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/brand_reveal_spec_contract.rs:136` — the self-contained check forbids
  `http://`, `https://`, `<link`, `@import`, `fetch(` and `XMLHttpRequest` but not a protocol-relative
  `src="//…"`; adding that needle would close the gap. Not blocking (the prototype has no such reference).

## 5. Final Verdict

**VERDICT: APPROVED**
