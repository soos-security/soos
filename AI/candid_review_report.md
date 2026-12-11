# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/intruder-alarm-phone` (GitHub #743, part 1c)
- **Base (merge-base)**: `cfddd8b` (origin/main merged in at `1f92cf7`)
- **Reviewed-Diff-Fingerprint**: `fcb6b71fd31a3ea935d22065ca08294c4cf2db452151cfd0769d246222c4355f`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_intruder_alarm.md`,
  `AI/auditor_constraints_intruder_alarm_1c.md`, `AI/walkthroughs/319_intruder_alarm_phone.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/{app.js,index.html,style.css}`,
  `crates/remote/src/{audit.rs,challenge.rs,intruder.rs,lib.rs,routes.rs,server.rs}`,
  `crates/remote/src/server/intruder_handlers.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/{intruder_challenge_tests.rs,intruder_followup_tests.rs,intruder_phone_tests.rs,setup_render_tests.rs}`,
  `scripts/setup.sh`, `tests/fixtures/setup/remote_carried_intruder{,_off}.toml`,
  `tests/invariants/src/{intruder_alarm_contract.rs,remote_direct_biometric_contract.rs,setup_deps_contract.rs}`

## 1. Executive Summary

Part 1c adds the phone arm (signed-in caller, no passkey), the phone disarm (fresh UV passkey of the
new purpose `IntruderDisarm`, its own pools, shared unlock lockout), an async transition lock that
serializes the engine and the phone routes, attributed audit lines, the class-only phone card, and
the 1b follow-ups F-1 to F-4. The code matches spec Part 1c (Revisions 4 and 4b) and auditor
constraints C1 to C29. No CRITICAL or MAJOR finding. The one MINOR doc cross-reference error is resolved (`9e03bde`).

Evidence run on this host (NixOS, `nix develop`):
- `cargo test -p soos-remote --all-features` on `intruder_phone_tests` (28/28),
  `intruder_challenge_tests` (4/4), `intruder_followup_tests` (7/7), `intruder_engine_tests`
  (29/29), `intruder_status_tests` (12/12), `setup_render_tests` (6/6): all green.
- `cargo clippy -p soos-remote --all-targets --all-features -- -D warnings`: clean.
- `soos-invariants` filtered on `ia1`, `rdb_s2`, `srd_ia`, `rng_installer`, `rmc_s50`: 25 pass;
  the 8 that fail all panic on `bash available` (no `/bin/bash` on NixOS), i.e. SRD-IA1–IA4 and the
  `rng_installer` bash tests. They run in CI. They were reviewed statically (see Logic), and the new
  `carried_value` grammar was exercised in isolation with bash (`4`, `10`, `1 # c` carried; `0`,
  `11`, `"3"`, `04`, `-1`, `1.0`, `"yes"`, `True` dropped). `bash -n scripts/setup.sh` passes.

## 2. Test Changes (mechanical listing, step 3)

Removed/changed assertion lines in the frozen patch:
- `tests/invariants/src/remote_direct_biometric_contract.rs` `test_rdb_s2_*`: `function disarmIntruder(`
  added to the named-credentials list, `getAssertion(options.body, true)` count 4 → 5, total
  `getAssertion(` 6 → 7 (message updated to "six call sites"). Owner-authorized on 2026-12-11 (commit
  `16b5e79`). Nothing else changed. The new count matches `app.js` (5 and 7, checked after the merge
  with main).
- `AI/architect_spec_intruder_alarm.md` lines 246–247 are spec text, not tests.

Other test-file changes:
- `crates/remote/tests/intruder_{phone,challenge,followup}_tests.rs`: new files (tester contract
  `1519cd2`). Since `1519cd2` only two edits: (a) `16b5e79` adds
  `rig.advance(ACTIVITY_PUSH_MIN_INTERVAL_MS + 10_000)` before the unchanged `silent_notices == 1`
  assertion in `test_ita25_trigger_reports_failure_when_our_ring_never_stops`. That matches the 1b
  60 s activity-push spacing; every assertion is unchanged, so this is not a weakening. (b) `5fb132f`
  appends `test_ita22_disarm_leaves_a_find_ring_alone` (C26, additive).
- `crates/remote/tests/common/intruder.rs`: additive double flags (`refuse_while_busy` default
  `false`; `IntruderSpec.{allow_funnel, allow_unlock, password_alerts, state_dir}` with defaults
  that reproduce the 1b config text and wiring byte for byte: `password_alerts = true`, then
  `ring = true`, alerts wired, state file in the temp dir).
- `tests/invariants/src/setup_deps_contract.rs`: new SRD-IA tests, plus an additive fixture-list
  extension in `test_rng_installer_ring_true_always_comes_with_rp_id` (2 names added, loop body
  unchanged).
- `tests/invariants/src/intruder_alarm_contract.rs`: new `ia1c` module (appended).
- `crates/remote/tests/setup_render_tests.rs`: additive `test_srd_ia_carried_renders_parse`.
- No `#[ignore]`, `should_panic`, tolerance or `mod tests` change. The merge `1f92cf7` touched none
  of these files (`git diff c8717cb 1f92cf7` empty on them).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Transition lock (C1): exactly three `transition.lock()` sites (`on_tick`, `on_attempt`,
  `set_armed_from_phone` with `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS)`). No callee re-locks
  (`sync_file`, `apply_outside`, `stop_owned`, `stop_and_wait_owned`, `trigger`, `detect_ring_end`).
  Order is always transition → `start_lock`. Tried: a ring route holding `start_lock` while the engine
  waits. Ring handlers never take `transition`, so there is no cycle → PASS.
- R4b-4 re-read: the route runs the same `sync_file` as the tick before deciding. A GUI write between
  ticks is audited `source=pc`, then the route answers `already_*` → PASS (test 37 variant green).
- Write before step: `write_state` runs only inside `spawn_blocking`. `Err` or `JoinError` →
  `NotSaved` with no step. The machine is stepped under the lock, so the next tick sees file and
  machine in agreement and never emits a field-less engine line → PASS.
- Phone disarm while ringing: `StopRing(Disarmed)` → `start_lock`, then stop and wait only when owner
  is `Intruder` and the phase is not `Idle`. `JoinError` gives `restored = false`. Then
  `clear_owner_if(Intruder)` and `RingEnded`, which is a no-op on a disarmed machine (`machine.rs:284`).
  A find ring is never touched (C26 test) → PASS.
- F-2 trigger: busy → stop and wait whatever the owner, clear the previous owner, audit pre-emption
  only for `Find`. `Err` always clears the `Intruder` owner. The machine always ends in
  `RingStarted`, `RingStartFailed` or the kill-switch step, never stuck `Triggered` → PASS.
- F-3: `sync_file` emits `disarmed source=file` only on an armed→disarmed flip with `file == None`.
  The machine starts disarmed, so a missing file at start-up emits nothing → PASS.
- Routes: answers are explicit `match` arms; a mismatched outcome → `503 unavailable`, never success
  (C7). `accepts_body` lists disarm only. Arm and options stay out (`413` before routing).
- Disarm gate order mirrors `ring_start`: steps 1–7 consume and count nothing; malformed or
  undecodable bodies → `shared.fail(key)`; `Rejected` → `record_failure` under the same `auth`
  guard; store and `persist_counter` errors not counted (C11).
- Pools: explicit `pool_of` arms (caller, authenticated, per session) and an explicit cap arm. Funnel
  `IntruderDisarm` with a non-session binding stays `None` (fail-closed) (C13).
- setup.sh F-1 (static): `CARRIED_KEYS` order; strict grammar; render writes `false` unless
  `FEATURE_VALUE[ring]` and `[password_alerts]` (resolved after CLI and prerequisites) are both
  `true`; the note appears only for a carried `true`. Managed classification accepts the rendered
  spelling, so SRD-IA1's second run is `already done` (render equal). The managed `cmp` re-renders,
  so an inconsistent managed file is rewritten to `false`. The note is appended through
  `features_summary` on every plan path → PASS.
- Card: fixed tables, `hasKey` lookups, bounded integers, singular text, `textContent` only, no id,
  stop through `/api/ring/stop`, buttons disabled in flight, no automatic retry → PASS.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. N/A → PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing in the new production Rust (grep: 0 hits; `unwrap_or` only).
  `now_us.saturating_div(1000)`.
- Every failure after the passkey (`Unavailable`, `NotSaved`) leaves the alarm armed (fail-safe,
  documented). A panic while the tokio mutex is held releases it on unwind (no poisoning) → PASS.

### Test Integrity & Anti-Weakening
- See section 2: only the owner-authorized `test_rdb_s2` count update and the tester's own `16b5e79`
  timing fix; both match the stated authorizations. The new tests fail against plausible wrong
  implementations: the `json_keys` exact sets, the double's recorded stops, line counts per actor,
  and the purpose-confusion matrix → PASS.

### Memory, Bounds & Secrets
- Body through `read_request_body` (bounded). The body and decoded buffers are dropped right after
  use. The lock wait is bounded at 11 s and `stop_and_wait` by `STOP_DEADLINE_MS`. The state-file
  write has no time bound (residual R2, documented).
- Audit lines carry only `path` and the 8-hex credential fingerprint from `Verified`. `debug!` lines
  name fixed kinds only. No account, path, uid or threshold is logged → PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml` or `.github/` change. `scripts/setup.sh` prints only normalized values via
  `printf '%s'`; dropped values are reported by name only → PASS.

### English-Only Policy
- All new code, comments, docs and strings are English. Walkthrough 319 is correctly numbered (317
  and 318 are the Android walkthroughs on main). No stray tool markup or merge-conflict markers in
  the docs (grep) → PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — RESOLVED in `9e03bde`]** `Docs/REMOTE_COMPANION.md:1952`: "section 2e, below" now reads
  "section 2e, above". The re-prepared diff differs from the reviewed one (`3c7a033a…`) only by this
  one word; no code changed.
- **[SUGGESTION]** `crates/remote/src/intruder.rs::set_armed_from_phone`: if the connection future
  is dropped between the successful `write_state` and the machine step (only at shutdown today), the
  next tick applies the change with the field-less engine line instead of the attributed one. The
  state stays consistent; no action needed.

## 5. Final Verdict

**VERDICT: APPROVED**
