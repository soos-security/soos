# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/remote-unlock-unconfirmed`
- **Base (merge-base)**: `356419f`
- **Reviewed-Diff-Fingerprint**: `de67c10639ba10c874666271bed9ee784ae5eb0d994f029424b86fa4c1eada62`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/305_remote_unlock_unconfirmed.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/app.js`, `crates/remote/src/server.rs`, `crates/remote/tests/server_tests.rs`

## 1. Executive Summary

`unlock_flow` now answers `202 unlock_unconfirmed` when a timeout hits after the "about to send" flag. The server logic
is sound for the common case (hung or late reply). One real defect in the page (stale "waiting" text overwriting
"Unlocked") and one edge case (a pre-write connect timeout reported as sent) are found. Gate: `cargo test -p soos-remote`
green, clippy clean, invariants (`remote matrix_citations walkthrough adr`) 272 passed, 1 failed
(`test_set_u17_install_remote_uses_cargo_target_dir`, host-only, pre-existing).

## 2. Test Changes (mechanical listing)

- `crates/remote/tests/server_tests.rs`: `test_rmc_unlock_flow_deadline` (RMC25): only `assert_eq!(r.status, 503)` and
  `r.result() == "unavailable"` became `202` / `"unlock_unconfirmed"` plus the panic message and doc comment. The
  timing, single-attempt and no-retry assertions are unchanged. Justified by the owner ruling recorded in the new ADR
  (2026-12-10) and the RMC25 row. PASS.
- New `test_612_timed_out_unlock_call_is_unconfirmed_not_unavailable`: asserts 202, one attempt, 429 on the next call,
  and `503` for `SourceError::Call`. It would fail against a naive "all errors 202" or "all errors 503"
  implementation. No `#[ignore]`, tolerance or `should_panic` added.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Flag placement: set after the gate interval check, fresh read, session selection, `locked` check, kill switch,
  `*gate = Some(..)` and the audit line, immediately before the await. Correct. PASS.
- Outer timeout while the gate mutex is held: the flow future is dropped, the guard is released, and the interval was
  already recorded before the flag, so the semantics are unchanged (and previously identical). PASS.
- Timeout before write: `ZbusSessionSource::call` obtains `self.connection()` first, which can lazily reconnect via
  `connect_system_bus` (1000 ms) and return `SourceError::Timeout` before anything is written; the outer deadline can
  likewise fire during that connect (snapshot 1500 + call 500 = 2000 leaves no slack). Both are reported `202
  unlock_unconfirmed` and push a Funnel notice though nothing was sent. The connection is normally cached by the
  immediately preceding snapshot, so this is narrow and fails safe (no unlock occurs; the page times out after 5 s).
  FINDING (MINOR).
- Funnel push on unconfirmed: reasonable (owner hears of a possible Internet unlock). It reuses `funnel_unlocks`, so
  the notice text says an unlock happened; acceptable but see the minor finding on false alarms. PASS.
- A transport failure after the write (`BusUnavailable` from a broken connection) still answers 503 although logind
  may have executed the call. Outside the stated scope (Timeout only); noted as SUGGESTION.

### PAM Concurrency & Deadlines
Not touched (`crates/pam` unchanged). The deadline `UNLOCK_FLOW_DEADLINE_MS` is unchanged. PASS.

### Panic Safety & Fail-Closed
No `unwrap`/`expect`/indexing added. The unconfirmed path never unlocks anything; it only changes the response. PASS.

### Test Integrity & Anti-Weakening
See section 2. PASS.

### Memory, Bounds & Secrets
Log lines are constant `debug!` strings, no login/session id. The audit line is unchanged and still emitted exactly once
per attempt. PASS.

### Supply Chain & Automation
No dependency, workflow or script change. PASS.

### English-Only Policy
All added text is English. PASS.

### Page (`app.js`)
- The unconfirmed branch keeps `unlockRequestedAt` and the 5 s confirmation timer, consistent with `render`/`confirmUnlock`.
- FINDING (MAJOR): the `unlock_unconfirmed` branch writes the "waiting" text unconditionally. In the main scenario this
  fix targets (call executed, reply late), the status stream reaches "unlocked" within milliseconds, `confirmUnlock()`
  sets "Unlocked" and zeroes `unlockRequestedAt`, and the 202 then arrives at 0.5 to 2 s and overwrites it with "Unlock
  sent, waiting for the desktop to confirm…", which nothing ever clears. The wrong message sticks for the exact
  outcome the change exists to report correctly.

### Documentation / Matrix / Walkthrough
API table, RMC25 row, RUU1-RUU2 and walkthrough 305 are consistent with the code. RUU2 cites "manual review" for the
page, so the page behavior has no automated check (SUGGESTION). The branch is one commit behind `origin/main`
(merge-base `356419f`, main `4de9e0e`); rebase before the push.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `crates/remote/assets/app.js:1199-1201` — guard the unconfirmed branch with `unlockRequestedAt !== 0`
  (only show the waiting text if the stream has not already confirmed); otherwise the final "Unlocked" text is
  overwritten.
- **[MINOR]** `crates/remote/src/server.rs:2675` (flag set) with `crates/remote/src/logind.rs:169-175,217` — a
  `connect_system_bus` timeout (or the 2 s outer deadline firing during the connect) happens before the call is written
  but is reported as sent. Either make the connect outcome distinguishable (for example map a pre-write timeout to
  `BusUnavailable`) or document the limitation in the ADR.
- **[SUGGESTION]** `crates/remote/src/server.rs:2690-2697` — a post-write transport error still answers 503; consider
  whether it should be unconfirmed too.
- **[SUGGESTION]** Add an automated check for the page branch (RUU2 is manual).

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
