# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `test/bsto01-serialize`
- **Base (merge-base)**: `fca806c7`
- **Reviewed-Diff-Fingerprint**: `b49ffe3ec90470a33f3733e7b83b680903f6b4c75e5e08f98654174ddbc8d344`
- **Audited Files**: crates/daemon/tests/template_account_binding_tests.rs

## 1. Executive Summary

The change is test-only: 13 added lines and no removed line. It adds
`static SERIAL: tokio::sync::Mutex<()>` and takes it as the first statement of each of the six
async `test_bsto01_*` tests, which removes intra-binary contention on state that is shared
across the process. No assertion, production file or contract changes. **VERDICT: APPROVED.**

## 2. Test Changes

- **Mechanical listing:** the frozen patch contains no `-` line at all. Every added line is the
  `SERIAL` static with its doc comment, or a `let _serial = SERIAL.lock().await;` line.
- **Escape hatches** (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- **Assertions:** every one of them is untouched, including `before + 1`, the 250 + 300 ms
  elapsed bound, and the `Bound`/`Mismatch`/`NoAccount`/`Unbound` classes.

## 3. Deep Reasoning Audit

### Logic & Architecture

The explanation is plausible, based on `crates/daemon/src/account_binding.rs`:
- **Shared slot pool.** `check_template_account`, `lookup_account_name` and
  `check_password_lock` all draw from the process-wide `ACCOUNT_LOOKUPS_IN_FLIGHT` pool
  (`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT = 4`).
- **Slot outlives the timeout.** The slot is moved into the `spawn_blocking` task, so it is
  held until the lookup itself returns, not until the 250 ms timeout. `lookup_slow` therefore
  keeps one slot for about 650 ms after its caller has given up.
- **How the count is lost.** For an unbound template, `check_password_lock` does the single
  counted lookup. An exhausted pool returns `Undeterminable` without calling `lookup`, and a
  late blocking task increments the counter after the assertion. Both give `before + 0`, which
  is the observed failure. `Undeterminable` still lets `Auth` proceed, so the verdict
  assertion passed while the count assertion failed, consistent with the report.
- **The other failure.** The current-account test runs a bound lookup in
  `check_template_account`. When the slot is missed or the lookup times out, it fails closed to
  `NoAccount`, then `Unavailable` instead of `Allow`, which matches its one-off failure.
- **Effect of serialising.** At most one test of this binary competes for the pool. The only
  leftover is the slow lookup's detached slot (1 of 4) for about 400 ms after its test, which
  cannot exhaust the pool.
- **What it does not fix.** Load from other test binaries can still delay the blocking pool.
  Those run in separate processes and do not share the pool or the counter, so only a heavily
  loaded machine could still stretch a lookup past 250 ms. That residual risk is inherent to
  the bound under test and is acceptable. → PASS

### PAM Concurrency & Deadlines
- No production change. → PASS

### Panic Safety & Fail-Closed
- **No deadlock:** `tokio::sync::Mutex` is runtime-agnostic. Each `#[tokio::test]` owns its own
  runtime, and the multi-thread test holding the guard across awaits is fine. No test takes the
  lock twice, and the sync test `test_bsto01_production_wiring_…` does not take it.
- **No poisoning:** a failing test drops the guard during unwind, and `tokio::sync::Mutex` does
  not poison, so one failure cannot cascade into the others. → PASS

### Test Integrity & Anti-Weakening
- No assertion changed. Serialisation only removes interference between this file's own tests,
  and every bound remains asserted. The `tests/invariants/src/crate_split_contract.rs` SPL16
  allow-list (`DAEMON_SEPARATE_TEST_BINARIES`) still names `template_account_binding_tests` as a
  separate binary, and the change keeps it one. → PASS

### Memory, Bounds & Secrets
- Not affected. → PASS

### Supply Chain & Automation
- No manifest or CI change. `tokio` is already a dev and runtime dependency of `soos-daemon`.
  → PASS

### English-Only Policy
- The doc comment is in English. → PASS

Verification: `cargo test --locked -p soos-daemon --all-features --test
template_account_binding_tests` gives 7 passed (run with the shared target, under the build
lock).

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/tests/template_account_binding_tests.rs`: the doc comment could
  also name the late-increment mechanism (a lookup that starts after its timeout still counts,
  but after the assertion), so that a future reader does not remove the serialisation.

## 5. Final Verdict

**VERDICT: APPROVED**
