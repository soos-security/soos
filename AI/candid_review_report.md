# Candid Review Report

- **Date**: 2026-12-07
- **Target Branch**: `fix/ring-button-wait`
- **Base (merge-base)**: `9ad5e58`
- **Reviewed-Diff-Fingerprint**: `611011fa4bd3f237833e05024e64133db1a83afc148cae85fc85546bcac9c72c`
- **Audited Files**: `crates/remote/assets/app.js`, `tests/invariants/src/remote_ring_contract.rs`

## 1. Executive Summary
The web app ring card disabled "Ring the PC" while `retry_after_s > 0` but stopped polling `GET /api/ring` once the state was idle, so the button never re-enabled without a reload. The fix keeps polling while `busy || view.retry_after_s > 0`. The change is minimal, bounded and matches the report. One static contract test was added. No finding above SUGGESTION.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
- Test files touched: `tests/invariants/src/remote_ring_contract.rs` (one new test appended, `test_rng_f5_card_keeps_polling_until_the_cooldown_ends`).
- Removed or changed assertions: none (no `^-` assertion lines in the patch).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules: none added.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Polling stops once the wait ends: `retry_after_s` is the whole seconds left, computed server side (`crates/remote/src/ring.rs`, `ceil_secs(cooldown.saturating_sub(since))`), so it reaches 0 and the next `renderRing` takes the `stopRingPolling()` branch. Polling is bounded by the cooldown, not endless. PASS.
- Fetch error: `fetchRing` catch calls `stopRingPolling()`; the card then relies on the next user action or page event (existing behavior, unchanged). Acceptable, no regression. PASS.
- `retry_after_s` undefined, null or non-number: `undefined > 0`, `null > 0` and `"x" > 0` are false (a numeric string such as "5" would coerce, but the server only emits an integer). Falls back to the old behavior. PASS.
- `startRingPolling` is guarded by `ringTimer === null`, so repeated renders do not stack timers. PASS.
- The word "cooldown" does not appear in `app.js` (the added comment says "wait"), so camera contract M13 is respected. PASS.
### PAM Concurrency & Deadlines
Not touched. PASS.
### Panic Safety & Fail-Closed
No Rust production code changed. The change is UI only and cannot grant the ring or bypass the passkey check (the start button remains disabled on `!caps.webauthn`, `reachable === false`). PASS.
### Test Integrity & Anti-Weakening
The new test slices `renderRing`, finds the `if (` guarding `startRingPolling()` and asserts it mentions both `busy` and `retry_after_s`. Reverting to `if (busy)` fails it. It is a substring check, so it would not catch every wrong condition (for example `busy || retry_after_s < 0`), but it is not tied to exact formatting. Meaningful, mildly loose. PASS.
### Memory, Bounds & Secrets
No allocation, secret or log change. PASS.
### Supply Chain & Automation
No `Cargo.*`, CI or script change. PASS.
### English-Only Policy
Code, comments and test docs are English. PASS.

Executed: `cargo test --locked -p soos-invariants remote_` gives 219 passed, 1 failed (`setup_user_phase_contract::test_set_u17_install_remote_uses_cargo_target_dir`, the known NixOS-only failure, unrelated to this diff). `cargo fmt --all -- --check` is clean.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `tests/invariants/src/remote_ring_contract.rs:617` — the test doc and name say "cooldown" while `app.js` must avoid that word (M13); harmless since it is Rust, but the condition check could also assert `retry_after_s > 0` literally to reject `< 0`.

## 5. Final Verdict
**VERDICT: APPROVED**
