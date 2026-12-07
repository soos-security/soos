# Candid Review Report

- **Date**: 2026-12-07
- **Target Branch**: `feat/logo-reveal`
- **Base (merge-base)**: `9ad5e58`
- **Reviewed-Diff-Fingerprint**: `b57a0e56caa65f487ab6e2c8d383b38fe332ec9d53683a68c103c5ead34ca656`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_brand_reveal.md`, `AI/walkthroughs/293_brand_reveal_spec.md`, `Docs/GUI_APPLICATION.md`, `Docs/REMOTE_COMPANION.md`, `Docs/UI_MOTION.md`, `Docs/prototypes/brand_reveal_prototype.html`, `tests/invariants/src/brand_reveal_spec_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

PR 1 of GitHub #709 is documentation plus one new static invariant module: an ADR amending the 2026-10-13
Motion System ADR for the start-up brand reveal only, `Docs/UI_MOTION.md` section 12, the architect spec for PR 2
and PR 3, the self-contained prototype, pointers in the GUI and remote docs, matrix rows BRV1–BRV12, a backlog
section, walkthrough 293, and `brand_reveal_spec_contract.rs` (BRV1). No production code, no `Cargo.*`, no
script, CI or hook file changes. No blocking finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/brand_reveal_spec_contract.rs` (new), `tests/invariants/src/lib.rs`
  (adds `#[cfg(test)] mod brand_reveal_spec_contract;` only).
- Removed or changed assertions (`^-` with assert/#[test]/proptest/should_panic): none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- No existing test is modified; the old Motion System ADR line and `Docs/UI_MOTION.md` sections 1 to 11 are
  untouched, so the needles of `ui_motion_spec_contract` (UIM-S1..S4) still hold (run: green).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Timeline consistency: tried to find a mismatch between section 12.2, the spec constants and the prototype. V17
  entry: `outro: 8, speed: 1.25, intro: 7.4, end: 11.1`; `introWall = 8 / 1.25 = 6.4` (= `EXIT_START_S`, step 8
  start), `intro 7.4 / 1.25 = 5.92` (= step 7 end), `realEnd = 11.1 - 8 + 6.4 = 9.5` (= `REVEAL_TOTAL_S`, end row).
  Step 11 ends at 6.4 + 1.6 = 8.00 wall-clock since the exit keeps its own pace. PASS.
- Index of the chosen version: `CHOSEN = 16` (zero-based) and the rail marks `i === 16` as chosen = V17, entry
  named 'Pinwheel exit'. PASS.
- Blade radius closed form: quadrant minus the disc of radius R on corner (R, -R); on the ray, |t·d − (R,−R)|² = R²
  gives t² − 2Rt·a + R² = 0 with a = cos θ − sin θ, smaller root R(a − √(a² − 1)); a = 1 on the axes gives R. PASS.
- Truth first: 12.1 and spec 2.2 state the overlay is `aria-hidden`, skip-only, the app state is written underneath,
  and step 13 settles the daemon switch into its real state, never "on" when inactive. PASS.
- Scope: Android, CSP, routes, PAM, daemon, IPC explicitly out of scope; crate granularity respected by planning a
  new std-only crate instead of growing `gui`. PASS.

### PAM Concurrency & Deadlines
- No change under `crates/`. Not applicable. PASS.

### Panic Safety & Fail-Closed
- No production code. The test module uses `expect`/`panic!` under a scoped `#![allow(...)]` with a reason, as the
  other invariant modules do. PASS.

### Test Integrity & Anti-Weakening
- Tried a plausible wrong state for each BRV1 test: removing the ADR, renaming section 12, dropping a BRV row from
  the spec, adding a `https://` font link or changing `CHOSEN` each makes a test fail. The `"skip"` ADR needle is
  weak (SUGGESTION below). Ran `cargo test -p soos-invariants --all-features -- brv1 ui_motion_spec_contract`:
  11 passed. PASS.

### Memory, Bounds & Secrets
- Prototype: 94,551 bytes (< 128 KiB bound), no `http://`/`https://`, no `<link>`, no `@import`, no `fetch(`, no
  storage API, no personal path or user name. `innerHTML` is fed only static version data and computed path
  strings; `?v=` is parsed with `parseInt` and clamped, `?t=` clamped to `[0, realEnd]` with a NaN fallback to 0;
  query values are never written into markup. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. `python3 scripts/sync_issue.py --check`:
  OK. `nix develop -c cargo fmt --all -- --check`: exit 0. PASS.

### English-Only Policy
- Every added line is English; the only non-ASCII characters are typographic dashes, `×`, `θ`, `√`, `·`. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/brand_reveal_spec_contract.rs:56` — the ADR needle `"skip"` is matched by
  many words; a more specific needle such as `"a click, a tap or any key"` would pin owner decision 3 better.
- **[SUGGESTION]** `AI/architect_spec_brand_reveal.md:44` — the `RevealPhase` sketch is returned by value from
  `phase()`; PR 2 should derive `Clone, Copy, PartialEq, Eq, Debug` on it (sketch only, no change needed here).

## 5. Final Verdict

**VERDICT: APPROVED**
