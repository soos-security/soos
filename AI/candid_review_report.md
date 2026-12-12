# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/eye-state-timeline-flake`
- **Base (merge-base)**: `bf440886` (rebased; the changed lines are identical to the diff first reviewed on `6eadd038`)
- **Reviewed-Diff-Fingerprint**: `aa73325657f83a9fbb3dbb1f72a963cdd276bce862eb3cc719307242bf47899c`
- **Audited Files**: `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_eye_state_timeline_clock.md`, `AI/walkthroughs/406_eye_state_timeline_clock.md`,
  `Docs/INFERENCE_ORT_CRATE.md`, `crates/inference-ort/src/mock.rs`,
  `crates/inference-ort/tests/eye_state_tests.rs`

## 1. Executive Summary

The change removes real sleeps from `test_dbi18_timeline_mock` by giving `MockEyeStateEstimator` a
private time source (`TimelineClock::Wall` / `TimelineClock::Manual`), a `new_manual_timeline`
constructor and a saturating `advance`. The default `new_timeline` behaviour is equivalent to the
previous one, no existing assertion was removed or changed, the mock is test-only by use, and the
new code adds no `unwrap`/`expect` and no unchecked arithmetic. One MINOR finding: one assertion of
the new wall-clock test cannot fail. `cargo test -p soos-inference-ort --all-features` passes
(through the shared build lock).

## 2. Test Changes (mechanical listing)

- Test file touched: `crates/inference-ort/tests/eye_state_tests.rs` only. No inline test module touched.
- Removed/changed check lines (`^-` with `assert`/`#[test]`): **none**. The only removed lines are the
  `new_timeline(...)` constructor and the four `std::thread::sleep(...)` calls of
  `test_dbi18_timeline_mock`, replaced one-for-one by `new_manual_timeline(...)` with the same phases
  and `mock.advance(...)` with the same durations (200, 150, 50, 200 ms). Every `assert_eq!`, expected
  value and message is unchanged.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- Meaning preserved and strengthened: with virtual time the elapsed values are exactly 200 ms
  (CLOSED, in 150..300), 350 ms (OPEN), 400 ms (OPEN, last phase holds), and 200 ms after `restart`
  (CLOSED). The old test could only assert these approximately; no condition was relaxed.
- Added: `test_dbi18_manual_timeline_starts_at_the_first_call`, `test_dbi18_wall_timeline_follows_wall_time`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Default behaviour: old code stored `Instant::now()` at the first call and measured `start.elapsed()`.
  New code stores `epoch.elapsed()` at the first call (epoch = construction) and measures
  `now - start` with the same epoch, which is the same interval. `restart` still clears `started`, so
  the next call re-anchors on either clock. `new_constant` gets a `Wall` clock that is never read
  (constant path returns before `clock.now()`). PASS.
- Phase boundary: `elapsed_ms < phase_end`, so 149 ms is OPEN and 150 ms is CLOSED; the new manual
  test pins that exact boundary. PASS.
- `advance` on a wall-clock or constant mock is a no-op, as documented. PASS.
- Consumers: only `crates/daemon/tests/it/presence_intent_tests.rs` uses the mock outside the crate,
  through `new_timeline`, which is unchanged; the walkthrough justifies keeping it on wall time.
  `soos-invariants` only checks that `AI/MOCK_STRATEGY.md` names `MockEyeStateEstimator` (still true). PASS.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. Not applicable. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing added in `src/`. A poisoned manual-clock mutex maps to
  `InferenceError::EyeStateFailed` (fail-closed), never to a value; `advance` ignores a poisoned
  lock. Arithmetic: `Duration::saturating_add` in `advance`, `saturating_sub` for the elapsed time,
  `u64::try_from(..).unwrap_or(u64::MAX)` (pre-existing pattern), `saturating_add` on phase ends. PASS.

### Test Integrity & Anti-Weakening
- Scenario: a wrong implementation that counts time advanced before the first call (origin at the
  clock's zero) would answer CLOSED on the first call of `test_dbi18_manual_timeline_starts_at_the_first_call`
  (expected OPEN): caught.
- Scenario: an off-by-one boundary (`<=`) would answer OPEN at 150 ms: caught.
- Scenario: a `new_timeline` silently switched to a frozen manual clock would answer OPEN after the
  5 ms sleep in `test_dbi18_wall_timeline_follows_wall_time`: caught (lower bound only, so it cannot flake).
- Scenario: `advance` wrongly moving a wall-clock timeline: **not caught** — see MINOR finding 1.

### Memory, Bounds & Secrets
- No new allocation beyond a `Mutex<Duration>`; nothing logged; no frames, embeddings or scores
  printed. PASS.
- Production reachability: `mock` is a pre-existing public module of `soos-inference-ort`; no
  production `src/` in any crate references `MockEyeStateEstimator`, `new_manual_timeline` or
  `advance` of the mock (grep of `crates/` and `tests/`: only `inference-ort` itself, its tests, the
  daemon integration tests and an invariant doc check). The diff adds no new production path. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
- Code, comments, docs, walkthrough and spec are in English; no non-ASCII French characters in the
  patch. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/inference-ort/tests/eye_state_tests.rs` (`test_dbi18_wall_timeline_follows_wall_time`,
  the assertion "advance never moves a wall-clock timeline") — the timeline is
  `[(1, OPEN), (3_600_000, CLOSED)]`, and the last phase holds, so after any time (advanced or not)
  the answer is CLOSED. The assertion would pass even if `advance` moved a wall-clock timeline by
  7 200 s. To make it bite, end the timeline with a distinguishable phase, e.g.
  `[(1, OPEN), (3_600_000, CLOSED), (1, OPEN)]`, so a wrongly applied 7 200 s advance would answer
  OPEN. Not blocking: the no-op is trivially visible in `advance`'s `if let TimelineClock::Manual`.
- **[SUGGESTION]** Same test: the first call's value is discarded (`let _ = ...`); asserting `OPEN`
  there is deterministic (elapsed is zero at the first call) and documents the origin.

## 5. Final Verdict

**VERDICT: APPROVED**
