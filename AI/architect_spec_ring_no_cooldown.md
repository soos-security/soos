# Architect Spec — Drop the Ring Cooldown and Hourly Cap (GitHub #739)

- **Date**: 2026-12-10
- **Branch**: `feat/ring-no-cooldown` (GitHub-only issue, not registered in `BRANCH_TO_ISSUE`; the squash commit
  carries `Closes #739`)
- **Amends**: ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate" (rate limits),
  `AI/architect_spec_remote_ring.md` section 7 (gate) and 6.3 (`GET /api/ring`), matrix RNG8, RNG15 wording.

## 1. Owner decision (2026-12-10, chat)

Remove **both** the 10 s cooldown after any end (`RING_COOLDOWN_MS`, `429 ring_too_soon` with `retry_after_s`) and
the 12 starts per sliding hour (`MAX_RINGS_PER_HOUR`, `RING_HOURLY_WINDOW_S`, `429 ring_hourly_cap`). The owner
chose "cooldown + hourly cap" over "cooldown only". The test migration is implied by the request and recorded here.

**Kept unchanged**: one ring at a time (`409 already_ringing`, `409 ring_busy`); a fresh user-verified passkey
assertion of purpose `Ring` for every start, on the tailnet and over Funnel; the shared failed-passkey lockout
(`MAX_AUTH_FAILURES` 5 per `AUTH_FAILURE_WINDOW_MS`); the options limiter on challenge requests
(`MAX_OPTIONS_PER_WINDOW` 10 per `OPTIONS_WINDOW_MS` 60 s, which still bounds starts to about 10 per minute since
each start needs a fresh challenge); the kill switch; every restore guarantee; audit lines; the Funnel activity
notice (its own 1-per-minute merge in the push scheduler); the serialised start (`start_lock`).

**Threat note**: the limits bounded noise from a stolen-but-verified owner passkey (12 x 120 s per hour). Every
start still needs the owner's biometric-verified passkey, and a stop needs only an authenticated caller. Worst
case is now bounded by the options limiter (about 10 starts per minute), the 120 s maximum duration and the
one-ring-at-a-time rule; the owner accepts it. Stated plainly (plan evaluator finding 2): the options limiter is
a fixed 60 s window (up to 20 challenges across a window edge) and is not the real bound; someone holding a
user-verified assertion of the owner's passkey (in practice the owner's unlocked phone and biometrics) can now keep
the PC ringing continuously, one assertion per ring of at most 120 s, where before it was capped at 12 x 120 s per
hour. That same person can already unlock the PC remotely, which is worse; a stop needs no passkey.

## 2. Production changes (`crates/remote` only)

1. `src/lib.rs`: delete `RING_COOLDOWN_MS`, `MAX_RINGS_PER_HOUR`, `RING_HOURLY_WINDOW_S`.
2. `src/ring.rs`: delete `GateRefusal`, `RingGate` (and its `VecDeque`/`Mutex` imports if unused),
   `gate_refusal_body`, `RingRuntime::gate()` and the `gate` field. `status_document(enabled, phase, output)` loses
   its `since_last_end` parameter and the `retry_after_s` key; the document keeps every other key. `ceil_secs`
   stays (used for `remaining_s`). The `start_lock` comment says it serialises starts so two valid starts in flight
   resolve to one `200 ringing` and one `409 already_ringing`/`ring_busy`.
3. `src/server/ring_handlers.rs`: `precheck` keeps only `busy_response`; `run_start` no longer calls
   `record_start`; `ring_status` no longer reads `since_last_end`.
4. `assets/app.js`: drop `ring_too_soon` and `ring_hourly_cap` from `RING_REASONS`; `ringState` loses the
   "Ready again in" branch; the start button is disabled only by `!caps.webauthn || view.reachable === false`;
   polling runs only while `busy` (the #708 fix stays meaningful: nothing can keep the button disabled after an end).
   The service worker cache version is bumped if `sw.js` pins one.
5. `soos-ring` is untouched: `RingControl::since_last_end` stays (supervisor contract and its own tests); it simply
   has no consumer in `soos-remote` any more.

## 3. Test contract

Removed (they assert the removed limits; owner-authorized):
- `crates/remote/tests/ring_gate_tests.rs`: `test_rng_gate_cooldown_is_anchored_on_the_end`,
  `test_rng_gate_hourly_cap_13th_start_is_refused`, `test_rng_gate_refusals_burn_no_budget`,
  `test_rng_gate_history_is_bounded`; `test_rng_remote_constants` keeps its other assertions (moved to an existing
  ring test file if the gate file is deleted).
- `ring_server_tests`: `test_rng_cooldown_after_end_429`, `test_rng_timeout_end_starts_cooldown`,
  `test_rng_cooldown_not_shortened_by_stop`, `test_rng_hourly_cap_13th_start_429`.

Migrated (same purpose, without the limits):
- `test_rng_refused_start_does_not_burn_budget` -> after 15 `already_ringing` refusals and the end of the ring, a
  start is accepted at once (no budget exists to burn).
- `test_rng_audit_lines`: the refusal after the stop becomes `already_ringing` (start a second ring, then a
  refused third) so `ring refused` is still logged.
- `test_rng_start_failed_counts_for_cooldown_not_hourly_cap` -> `test_rng_start_failed_then_immediate_start_accepted`.
- `test_rng_two_concurrent_starts_cannot_bypass_the_cooldown` (T-10) -> `test_rng_two_concurrent_starts_one_rings`:
  exactly one `200 ringing`, the other `409 already_ringing` or `ring_busy`, one supervisor start.
- `full_cycle` and every other spacing that used the removed constants (plan evaluator finding 1:
  `ring_server_tests.rs` lines ~80, ~390 before the `413` body check, ~575, ~675, ~1129, ~1265 in the Funnel
  activity test, and the imports at ~47-48): advance only what the test still needs, at least
  `OPTIONS_WINDOW_MS / MAX_OPTIONS_PER_WINDOW` plus a 100 ms margin where the options limiter matters; the file
  must compile without the removed constants.
- `test_rng_remote_constants` keeps `RING_SESSION_CHECK_MS`, `RING_RESTORE_DEADLINE_MS` and the `watch_interval`
  assertion, moved to `ring_routes_tests.rs` (or kept in a renamed file) when `ring_gate_tests.rs` is deleted.
- `ring_routes_tests`: the key list loses `retry_after_s`; `test_rng_get_status_while_ringing_and_after_cooldown`
  -> `..._and_after_end` (idle right after the end, no `retry_after_s` key).
- Invariant `remote_ring_contract`: the vocabulary list drops `ring_too_soon` and `ring_hourly_cap`;
  `test_rng_f5_card_keeps_polling_until_the_cooldown_ends` -> `test_rng_f5_card_polls_while_busy_and_never_disables_after_an_end`
  (the polling condition names `busy`; `renderRing` and `ringState` contain no `retry_after_s`).

New:
- `test_rng_restart_right_after_end_accepted` (timeout end, then stop end: an immediate start is `200 ringing`).
- `test_rng_thirteenth_start_in_an_hour_accepted` (13 short rings spaced only by the options limiter, each spacing
  with a 100 ms margin past `OPTIONS_WINDOW_MS / MAX_OPTIONS_PER_WINDOW`, all ring; finding 3).
- `test_rng_status_has_no_retry_after` (`GET /api/ring` after an end: no `retry_after_s` key).
- Invariant `test_rng_no_cooldown_or_hourly_cap` (on `strip_comments` output, `crates/remote/src` only, never
  `crates/ring` where `since_last_end` stays; finding 4): `crates/remote/src` contains none of `RING_COOLDOWN_MS`,
  `MAX_RINGS_PER_HOUR`, `ring_too_soon`, `ring_hourly_cap`; `app.js` contains neither code nor `retry_after_s`
  inside the ring card functions.

## 4. Docs

ADR amendment (2026-12-10) under the 2026-12-03 entry, with the plain threat statement of section 1;
`AI/architect_spec_remote_ring.md` amendment notes at sections 6.3 and 7 and at the cooldown/cap mentions (around
lines 327-328, 399, 440, 455-457, 468); `AI/auditor_constraints_remote_ring.md` constraints 21, 23 and 25 (note:
superseded by #739); no new "cooldown" wording in camera sources or `server.rs` (`remote_camera_contract` bans it); `Docs/REMOTE_COMPANION.md` section 2m "Find my PC" (Limits bullet) and the HTTP surface row of
`POST /api/ring/start` and `GET /api/ring`; `.claude/skills/dev-workflow/references/project-facts.md` ring row
(drop the two constants); `AGENTS.md`-level docs untouched; matrix RNG8 (and RNG15 wording); walkthrough 313 (312 was taken by #736).

## 5. Plan evaluation

APPROVED with five MINOR/INFO findings, folded in above (sections 1, 3, 4); finding 5 (a possibly unused
`tokio::time::Instant` import in `ring_handlers.rs`) is left to clippy `-D warnings`.
