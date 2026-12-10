# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `feat/ring-no-cooldown`
- **Base (merge-base)**: `010b044`
- **Reviewed-Diff-Fingerprint**: `9ed9291680328911eae87eae900fe0b38e27e6ded3cb6ce6c379fa607072d542`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_ring.md`, `AI/architect_spec_ring_no_cooldown.md`,
  `AI/auditor_constraints_remote_ring.md`, `AI/auditor_constraints_ring_no_cooldown.md`,
  `AI/walkthroughs/313_ring_no_cooldown.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/app.js`,
  `crates/remote/src/lib.rs`, `crates/remote/src/ring.rs`, `crates/remote/src/server/ring_handlers.rs`,
  `crates/remote/tests/ring_gate_tests.rs` (deleted), `crates/remote/tests/ring_routes_tests.rs`,
  `crates/remote/tests/ring_server_tests.rs`, `tests/invariants/src/remote_ring_contract.rs`

## 1. Executive Summary

GitHub #739 removes the find-my-PC ring cooldown (10 s, `429 ring_too_soon`, `retry_after_s`) and the hourly
cap (12 per sliding hour, `429 ring_hourly_cap`) from `soos-remote`. The production change is a pure
deletion: `RingGate`, `GateRefusal`, `gate_refusal_body`, the three constants, the `retry_after_s` status key
and the matching web-app texts. The pre-check is reduced to the busy check, which still runs twice (before the
body and again under `start_lock` after the passkey), so the one-ring-at-a-time guarantee and the T-10 race
protection remain. Every start still requires a fresh user-verified `Ring` passkey assertion, and the shared
lockout and options limiter are untouched. The owner decision and the authorized test migration are recorded in
issue #739, the ADR amendment and the walkthrough. No CRITICAL or MAJOR finding.

Verification run on this host (via `nix develop`): `cargo fmt --all -- --check` clean;
`cargo clippy --locked -p soos-remote -p soos-invariants --all-targets --all-features -- -D warnings` clean;
`ring_server_tests` 40/40, `ring_routes_tests` 16/16, `soos-invariants -- remote_ring` 18/18 pass.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- `crates/remote/tests/ring_gate_tests.rs` deleted: four `RingGate` unit tests (cooldown anchoring, hourly cap,
  refusals burn no budget, bounded history) plus `test_rng_remote_constants`. Justification: the type under test
  no longer exists (issue #739 acceptance line 1). The constants test is moved to `ring_routes_tests.rs`, keeping
  the `RING_SESSION_CHECK_MS`, `RING_RESTORE_DEADLINE_MS` and `watch_interval` assertions; only the removed
  constants' assertions are dropped.
- `ring_server_tests.rs`: `test_rng_cooldown_after_end_429`, `test_rng_timeout_end_starts_cooldown`,
  `test_rng_cooldown_not_shortened_by_stop`, `test_rng_hourly_cap_13th_start_429` replaced by
  `test_rng_restart_right_after_end_accepted` and `test_rng_thirteenth_start_in_an_hour_accepted` (issue #739
  acceptance line 2: "a start right after an end (and a 13th start in the hour) is accepted"). Both new tests
  count `Call::Snapshot` on the mock, so a stub that answers `200` without starting would fail.
- `test_rng_refused_start_does_not_burn_budget`, `test_rng_start_failed_counts_for_cooldown_not_hourly_cap`
  (renamed `..._then_immediate_start_accepted`), `test_rng_audit_lines`, `test_rng_funnel_start_pushes_activity_once`
  and `test_rng_start_gate_order`: cooldown waits and `429` expectations replaced by immediate acceptance or
  `409 already_ringing`; the funnel test keeps the same 27 s spacing (17 000 ms literal replaces
  `RING_COOLDOWN_MS + 7_000`). Audit test now asserts 2 requested / 2 started / 1 ended / at least 1 refused,
  which is stricter than before.
- T-10 `test_rng_two_concurrent_starts_cannot_bypass_the_cooldown` -> `test_rng_two_concurrent_starts_one_rings`:
  `end_instantly` removed and the refusal expectation changed from `429 ring_too_soon` to `409 already_ringing`
  or `409 ring_busy`. The kept `control.start_count() == 1` assertion still fails against an implementation
  without the post-passkey re-check under `start_lock`.
- `ring_routes_tests.rs`: `STATUS_KEYS` 12 -> 11 (drops `retry_after_s`), status assertions now require the key
  to be absent; new `test_rng_status_has_no_retry_after`.
- `tests/invariants/src/remote_ring_contract.rs`: `ring_too_soon` / `ring_hourly_cap` dropped from the
  required web-app vocabulary; F5 polling test migrated (keeps the `busy` polling guard, now also bans
  `retry_after_s` in `renderRing`/`ringState`); new `test_rng_no_cooldown_or_hourly_cap` bans the removed names
  in `crates/remote/src` and `app.js`.
- No new `#[ignore]`, `should_panic`, tolerance or epsilon escape hatch; no inline `mod tests` touched.

Every removed assertion targets the removed behaviour and is authorized by the owner decision in #739 ("The
test migration this implies is authorized by that request"). No unrelated assertion was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Two concurrent valid starts: both pass the early pre-check; the second takes `start_lock` after the first
  `control.start` returned, re-runs `busy_response` on phase `Ringing`, gets `409`. PASS.
- Start right after a stop: `wait_idle` guarantees the supervisor restored the sink before `Idle`, so the next
  snapshot captures the restored volume, not the ring volume. PASS (asserted by `rig.restored()` in the tests).
- Start after a failed restore: refused by the supervisor itself (`restore_pending`), independent of the removed
  gate. PASS.
- Consumers of the removed API: no remaining reference to `RingGate`, `gate()`, `gate_refusal_body` or the
  constants in `crates/` or `tests/` (grep). `status_document` has one caller, updated. PASS.
- Stale wording: see findings 1 and 2.

### PAM Concurrency & Deadlines
- No file under `crates/pam` touched. N/A, PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in production; the change only deletes code. A ring start never grants
  authentication; no path to `Allow` or `PAM_SUCCESS` involved. PASS.

### Test Integrity & Anti-Weakening
- See section 2; migrations are authorized and each new test can fail against a plausible wrong
  implementation (missing snapshot, missing re-check, leftover `retry_after_s`). PASS.

### Memory, Bounds & Secrets
- Removing the `VecDeque` history removes a bounded structure; nothing new is allocated. Abuse surface: unlimited
  rings now require one user-verified passkey assertion each (at most 120 s per ring), the options limiter
  bounds challenge issuance and the failed-passkey lockout is shared; the residual risk is documented in the ADR
  amendment and `Docs/REMOTE_COMPANION.md`. No secrets in logs; audit lines unchanged. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. N/A, PASS.

### English-Only Policy
- All added code, comments, docs and walkthrough text are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in a530695]** `crates/remote/src/server/ring_handlers.rs` (doc comment of `run_start`) now
  says "the busy check is evaluated again"; previously it still named the removed gate.
- **[SUGGESTION, RESOLVED in a530695]** `AI/architect_spec_remote_ring.md` lines 468, 655, 734, 788 and 805 now
  carry the "[Gate, cooldown and hourly cap removed 2026-12-10, GitHub #739]" marker.
- **[SUGGESTION]** `crates/remote/tests/ring_server_tests.rs` T-10 accepts either `already_ringing` or
  `ring_busy`; with the start awaited under the lock the phase is deterministically `Ringing`, so the assertion
  could be exact. The decisive `start_count() == 1` check remains, so this is not a weakening.

Re-review of the delta (previous fingerprint `65ef2e8a...`): commit a530695 changes only the `run_start` doc
comment and five spec annotations; no code, test or logic change. Re-verified line by line against the old patch.

## 5. Final Verdict

**VERDICT: APPROVED**
