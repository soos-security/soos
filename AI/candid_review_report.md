# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/remote-unlock-unconfirmed`
- **Base (merge-base)**: `e9099d680`
- **Reviewed-Diff-Fingerprint**: `4e10e6e8ec3485214f421a21eff7d3ebdf2a611211ff11d25a2d681dcc151064`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/305_remote_unlock_unconfirmed.md, Docs/REMOTE_COMPANION.md, crates/remote/assets/app.js, crates/remote/src/server.rs, crates/remote/tests/server_tests.rs

## 1. Executive Summary
GitHub #612: an `UnlockSession` already written to the bus whose reply times out, or whose flow deadline passes after the send, now answers `202 unlock_unconfirmed` instead of `503 unavailable`. A logind refusal and any failure before the send stay `503`. The merge of origin/main is clean: DECISIONS.md adds only this branch's ADR line, the matrix adds only the RUU block plus the RMC25 row rewording. Gates re-run: server_tests and auth_server_tests (41 and 17 passed), clippy -D warnings clean, soos-invariants filtered run (75 passed). No findings.

## 2. Test Changes
- `test_rmc_unlock_flow_deadline` (server_tests.rs): 503 `unavailable` changed to 202 `unlock_unconfirmed` and the panic message updated. Justified: owner-approved RMC25 migration, ADR and matrix row amended in the same diff. The one-attempt assertion is kept.
- New `test_612_timed_out_unlock_call_is_unconfirmed_not_unavailable`: asserts 202, one attempt, 429 on retry (interval recorded), and 503 for `SourceError::Call`. It fails against a plausible wrong implementation (blanket 503, or a Call mapped to 202).
- No new ignore, should_panic or tolerance. No other assertion removed.

## 3. Deep Reasoning Audit
### Logic & Architecture
The `sent` flag is set after the interval is recorded and the audit line is emitted, immediately before the await of `unlock_session`. Deadline expiry before that point (gate wait, snapshot) stays 503, which is correct because nothing was sent. The Timeout arm and the deadline arm both yield the same 202. Tried: a hung snapshot gives 503 (not sent); a hung unlock call gives 202. PASS.
### PAM Concurrency & Deadlines
Not touched (no PAM crate change). The flow deadline is unchanged. PASS.
### Panic Safety & Fail-Closed
No unwrap or panic added. The new 202 does not authorize anything: the passkey and gate checks precede it, and the unlock is never reported as confirmed. The Funnel push notice is also sent on the unconfirmed path, so the owner is informed of a possible Internet unlock. PASS.
### Test Integrity & Anti-Weakening
See section 2. PASS.
### Memory, Bounds & Secrets
An AtomicBool on the stack; no new logging of identifiers (debug lines are constant text). PASS.
### Supply Chain & Automation
No change. PASS.
### English-Only Policy
All additions are in English. PASS.
### Client (app.js)
The unconfirmed branch is guarded by `unlockRequestedAt !== 0`, so a stream confirmation that arrives first is not overwritten by the waiting text. Other 202 results behave as before. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `crates/remote/assets/app.js:1199` — RUU2 cites manual review only; no automated test covers the unconfirmed branch of the page. Optional.

## 5. Final Verdict
**VERDICT: APPROVED**
