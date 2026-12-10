# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/pam-suspend-deadline`
- **Base (merge-base)**: `46d0661`
- **Reviewed-Diff-Fingerprint**: `770d865780ac4da6aa18900398610ccbc329f27edae613d288b0cba3e7439722`
- **Audited Files**: AI/VERIFICATION_MATRIX.md, AI/walkthroughs/309_pam_suspend_deadline.md, Docs/PAM_MODULE.md, crates/pam/src/ipc.rs, crates/pam/tests/suspend_deadline_tests.rs

## 1. Executive Summary
GitHub #561 (PAM-04): the exchange now also records CLOCK_BOOTTIME at start and refuses a verdict (`IpcError::Timeout`, so `PAM_IGNORE`) when more boot time than the budget elapsed, or the boot clock is unreadable or backwards. The change is small, fail-closed and consistent with the issue. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)
- Test files touched: `crates/pam/tests/suspend_deadline_tests.rs` (new). No removed or changed assertions, no `#[ignore]`, `should_panic`, tolerance or epsilon additions, no inline test modules.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Scenario: legitimate exchange near the budget edge. Boot start is read just before `Instant::now()` (microseconds earlier) and the check runs after `remaining()`, so boot elapsed can exceed the budget by microseconds only when the exchange already used almost the whole budget. CLOCK_BOOTTIME and CLOCK_MONOTONIC tick at the same (NTP-slewed) rate, so there is no drift beyond that. Result is a fail-closed `PAM_IGNORE` in a case that is a timeout anyway. PASS (see suggestion 1).
- Scenario: suspend shorter than the remaining budget is not detected; the verdict is then still within the original budget (at most 5 s), same bound as before. PASS.
- `notify_event` / `send_event` (ipc.rs:643) never reads a verdict and does not call the new check; unaffected. `lib.rs:348` shares one deadline start with the exchange, so the budget reference is identical. PASS.
### PAM Concurrency & Deadlines
- No new blocking call, no thread or async. `clock_gettime` is non-blocking. PASS.
### Panic Safety & Fail-Closed
- No unwrap/expect/indexing in production. `unwrap_or(u64::MAX)` on the budget conversion is fine (saturates to "never refuse by size", only reachable for absurd budgets clamped to 5000 ms). `checked_sub` handles backwards clock. Every error path is `Timeout` → `PAM_IGNORE`; no path to success. PASS.
- 32-bit: `u64::try_from(tv_sec/tv_nsec)` mirrors `monotonic_nanos`; `libc::CLOCK_BOOTTIME` is defined for all linux targets in libc (i686, armv7 included). PASS (not cross-compiled locally).
### Test Integrity & Anti-Weakening
- Boundary tests (equal to budget accepted, +1 ns refused, 0, backwards, unreadable start) would fail against `>=`, missing-zero or missing-checked_sub variants. The include_str ordering test pins the textual order of the call, freshness and return, which is adequate as a regression pin but is source-text based (suggestion 2). PASS.
### Memory, Bounds & Secrets
- One `unsafe` with `// SAFETY:` in an adapter crate; no allocation, no logging. PASS.
### Supply Chain & Automation
- No Cargo, CI or script changes. PASS.
### English-Only Policy
- PASS.

Gates run: `cargo test --locked --no-fail-fast -p soos-pam --all-features` green; `cargo clippy --locked -p soos-pam --all-targets --all-features -- -D warnings` clean; `cargo test -p soos-invariants -- pam matrix_citations walkthrough` 137 passed.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `crates/pam/src/ipc.rs:229-263` — start-time boot read precedes `Instant::now()`; reading boot after the Instant would make the skew strictly favour acceptance. Optional.
- **[SUGGESTION]** `crates/pam/tests/suspend_deadline_tests.rs:64-79` — the ordering test uses first-occurrence text search and does not prove the three strings sit in the same function; acceptable, could anchor on the function body.
- **[SUGGESTION]** `Docs/PAM_MODULE.md:145` — could note that a suspend shorter than the remaining budget is not detected (bounded by `timeout_ms`).

## 5. Final Verdict
**VERDICT: APPROVED**
