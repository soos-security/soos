# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/remote-unlock-unconfirmed`
- **Base (merge-base)**: origin/main (merged in)
- **Reviewed-Diff-Fingerprint**: `1e1bbdd65972029a1f414d59c4023d06609e2a0ae9176cae7b55b01d2852c830`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/305_remote_unlock_unconfirmed.md, Docs/REMOTE_COMPANION.md, crates/remote/assets/app.js, crates/remote/src/server.rs, crates/remote/tests/server_tests.rs

## 1. Executive Summary
Round 2 (GitHub #612). Both round-1 findings are resolved: the app.js `unlock_unconfirmed` branch is now guarded by
`unlockRequestedAt !== 0`, so a stream-confirmed "Unlocked" text is no longer overwritten; the lazy-reconnect 202 is
honestly documented as a known fail-safe limit (ADR item 4). The merge conflicts kept main's rows; no stale or
duplicate RLW rows (RLW1-RLW8 single each). No new findings.

## 2. Test Changes (mechanical listing)
- `crates/remote/tests/server_tests.rs`: `test_rmc_unlock_flow_deadline` (RMC25) assertions changed from 503/"unavailable"
  to 202/"unlock_unconfirmed" (panic message text too). Justified: owner-approved contract migration recorded in the ADR,
  the RMC25 matrix row and the walkthrough; timing and single-attempt assertions unchanged. Not a weakening: the
  answer is stricter about what is known.
- New `test_612_timed_out_unlock_call_is_unconfirmed_not_unavailable`: asserts 202, one attempt, 429 on the next call
  (interval counted), and `SourceError::Call` still 503. Would fail against a plausible wrong implementation (always 503,
  or mapping every error to 202).
- No `#[ignore]`, no tolerance escape hatches, no removed asserts other than the migrated ones.

## 3. Deep Reasoning Audit
### Logic & Architecture
`sent` is set after the gate stamp and audit, immediately before `unlock_session`; a flow timeout before that point
(gate wait, snapshot) still yields 503, after it 202. Dropped-future cases: atomic survives as it lives outside the
timed future. `SourceError::Timeout` only maps to 202; `Call` and other errors stay 503. Scenario: lazy bus reconnect
timing out before the write answers 202 although nothing was sent: fails safe (nothing unlocks, page reports no
confirmation after UNLOCK_CONFIRM_UI_MS), documented in ADR item 4. PASS.
### PAM Concurrency & Deadlines
Not touched. Flow deadline unchanged. PASS.
### Panic Safety & Fail-Closed
No unwrap/expect added; the unconfirmed answer never unlocks anything and is not a success path in the PC; the Funnel
push on unconfirmed errs toward notifying the owner. PASS.
### Test Integrity & Anti-Weakening
See section 2. PASS.
### Memory, Bounds & Secrets
No new allocations; audit/push carry no secrets. PASS.
### Supply Chain & Automation
No Cargo, CI or scripts changes. PASS.
### English-Only Policy
All added text is English. PASS.

Verification run: `cargo test -p soos-remote --all-features` all green; clippy `-D warnings` clean;
`soos-invariants -- remote matrix_citations walkthrough adr`: 272 passed, 1 failed
(`test_set_u17_install_remote_uses_cargo_target_dir`, known host-only failure).
app.js: on a 202 `unlock_unconfirmed` after the confirmation timer already fired (unlockRequestedAt = 0) the text
"did not confirm" stays; correct.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `crates/remote/src/server.rs` unlock_flow — a `sent` flag set only after the lazy reconnect would remove the known limit; deferred, documented.

## 5. Final Verdict
**VERDICT: APPROVED**
