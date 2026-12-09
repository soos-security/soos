# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `fix/ring-button-wait`
- **Base (merge-base)**: `29de7cc`
- **Reviewed-Diff-Fingerprint**: `611011fa4bd3f237833e05024e64133db1a83afc148cae85fc85546bcac9c72c`
- **Audited Files**: `crates/remote/assets/app.js`, `tests/invariants/src/remote_ring_contract.rs`

## 1. Executive Summary
Re-review after merging `origin/main` (29de7cc) into the branch. The branch diff against the new merge base is byte-identical to the previously reviewed diff (same fingerprint); the merge brought no branch-side change. The web app ring card disabled "Ring the PC" while `retry_after_s > 0` but stopped polling `GET /api/ring` once the state was `idle`, so the button never re-enabled without a reload. The fix keeps polling while `busy || view.retry_after_s > 0`. One static contract test was added. No finding above SUGGESTION.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
- Test files touched: `tests/invariants/src/remote_ring_contract.rs` (one new test appended, `test_rng_f5_card_keeps_polling_until_the_cooldown_ends`).
- Removed or changed assertions: none (no `^-` assertion lines in the patch).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline test modules: none added or removed.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Polling ends with the wait: `retry_after_s` is computed server side as `ceil_secs(cooldown.saturating_sub(since))` (`crates/remote/src/ring.rs:245`), so it reaches 0 and the next `renderRing` takes `stopRingPolling()`. Polling is bounded by the cooldown (1 request per `RING_POLL_MS` = 1000 ms). PASS.
- Fetch error: `fetchRing` catch calls `stopRingPolling()` (`app.js:2216`); unchanged behavior, recovery via the existing `visibilitychange` / action triggers. No regression. PASS.
- Malformed `retry_after_s` (undefined, null, non-number): comparison is false, falls back to the old behavior. PASS.
- Timer stacking: `startRingPolling` is guarded by `ringTimer === null`. PASS.
- Signed-out or disabled ring: the early return at the top of `renderRing` still stops polling before the new condition. PASS.
- The added comment says "wait", not "cooldown", so the app.js wording contract is respected. PASS.
### PAM Concurrency & Deadlines
Not touched. PASS.
### Panic Safety & Fail-Closed
No Rust production code changed. The UI change cannot start a ring or bypass the passkey check; the start button stays disabled on `!caps.webauthn`, `reachable === false` or `retry_after_s > 0`. PASS.
### Test Integrity & Anti-Weakening
The new test slices `renderRing` from the comment-stripped source (`strip_comments`, `read` imported from `remote_companion_contract`), finds the `if (` guarding `startRingPolling()` and asserts it mentions both `busy` and `retry_after_s`. Reverting to `if (busy)` fails it. `expect` is allowed in this test crate (`clippy::expect_used` allowed at the module head). It is a substring check and would not catch every wrong condition (for example `retry_after_s < 0`), but it is not tied to formatting. PASS.
### Memory, Bounds & Secrets
No allocation, logging or secret handling changed; the poll response is the same status view already fetched. PASS.
### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change in the branch diff (the serde_json advisory fix comes from main, not this diff). PASS.
### English-Only Policy
Comment, test name and doc comment are English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `tests/invariants/src/remote_ring_contract.rs:636` — the assertion could also require `> 0` in the condition to reject a wrong comparison operator. Optional; not blocking.

## 5. Final Verdict
**VERDICT: APPROVED**
