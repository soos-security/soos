# Walkthrough 292 — Find My PC: ring the PC from the phone

- **Date**: 2026-12-04
- **Issue**: GitHub #678, PR 1 of 2 (GitHub-only feature issue, backlog section "Find My PC From the Phone",
  sub-issues #678.1 to #678.3 delivered, #678.4 is PR 2) — **Branch**: `feat/remote-ring`
- **Matrix criteria**: RNG1 to RNG18 (RNG14 and RNG17 partly CI-only, RNG18 pending hardware evidence)

PR 1 says `Refs #678`; only PR 2 closes the issue. The branch is deliberately not registered in `BRANCH_TO_ISSUE`
of `scripts/sync_issue.py` (no backlog id); `python3 scripts/sync_issue.py --check` passes.

## 1. Context & Objectives

The owner wants to find a lost or misplaced PC from the phone: the PC plays one alarm at a forced volume, then puts
the audio level back. Owner decisions on the issue: [2026-12-03 15:42 (volume 100 % by default, Funnel allowed with the
unlock requirements, lock-screen notice)](https://github.com/soos-security/soos/issues/678#issuecomment-7383586106);
[amendment of 15:50 (internal speaker preferred over a Bluetooth, USB or HDMI default, never the headphone jack's
ports)](https://github.com/soos-security/soos/issues/678#issuecomment-7383810857);
[answers to the architect questions of 16:07 (Funnel ring push notice, `ring = true` written by setup, wire
vocabulary)](https://github.com/soos-security/soos/issues/678#issuecomment-7384298247). ADR 2026-12-03 "Find-My-PC
Ring in `soos-remote` Through the New `soos-ring` Crate" records them.

PR 1 scope: the `soos-ring` crate, the `soos-remote` routes and gates, the web app card and tour step, the
installers, the Android tour step, the docs. PR 2 scope: the lock-screen notice (`soos-lockstatus`,
`soos-lock-widget`, through the supervisor's `RingObserver` hook) and the Android app ring button (#357).

## 2. Architect Design

Spec: `AI/architect_spec_remote_ring.md` (revisions 1 to 4, sections 20 to 20.6). New leaf crate `soos-ring`
(`crates/ring`, `Docs/RING_CRATE.md`): `#![forbid(unsafe_code)]`, no Tokio, one supervisor thread that alone owns
the sink, the snapshot and the deadline. `soos-remote` gains config key `ring` (needs `rp_id`), four routes
(`GET /api/ring`, `POST /api/auth/ring/options`, `POST /api/ring/start`, `POST /api/ring/stop`), the `Ring`
challenge purpose with its own pools, the rate gate (10 s cooldown anchored on the end, 12 starts per hour, shared
failed-passkey lockout), the unlock-edge watcher, `finish_ring` inside `serve`, audit lines and the Funnel activity
push `funnel_rings`. Wire names: `ring_too_soon` and `retry_after_s` (the word "cooldown" is forbidden in `app.js` by
the camera contract M13).

## 3. Plan Evaluation

`AI/plan_evaluator_report.md` ended APPROVED after revision 4 (three non-blocking notes applied by the coordinator:
README wording, the upgrade note only for a managed file without `ring`, corrected line references). Earlier rounds
forced a per-site resolved value for the eighth config element in the setup contracts and moved the final abort
check inside the phase-mutex critical section (a stop cannot be lost at the `Ringing` boundary).

## 4. Tester Contract

Tests by theme, all `test_rng_*`: `crates/ring/tests` (request, tone, clock, tools, pipewire, pulse, routing,
restore file, machine, supervisor), `crates/remote/tests/ring_{config,gate,routes,server}_tests.rs`, the ring pools
in `challenge_tests.rs`, the notice in `activity_push_tests.rs`, `tests/invariants/src/remote_ring_contract.rs` and
`setup_deps_contract.rs::test_rng_installer_*`. Contract migrations (every one only adds a key, field, pool or step
to an exact contract; nothing was weakened):

- Section 20: `ActivityNotice.funnel_rings` and the exact wire key set; the eighth config element `ring` in the three
  setup fixtures, `setup_user_phase_contract.rs` (10 sites) and `setup_deps_contract.rs` (all sites; the two `false`
  cases are the `escapedkey` row and SRD5); README RDM10 to RDM12 (the key must now be a code span); dependency
  allow-lists for `soos-ring`; `test_business_crates_forbid_unsafe_code`; web tour 8 to 9 steps.
- Section 20.4: `ring: RingConfig::default()` in ten `RemoteConfig` literals.
- Section 20.5: restore test directories at mode 0700 (the production check is unchanged and strict); wire names
  `ring_too_soon` and `retry_after_s`; `remote_direct_biometric_contract` counts the ring as the third user
  verification site and scans `server/ring_handlers.rs`; `android_tour_contract` 11 steps and
  `TourControllerTest.kt` (11 steps, 9 shared); `test_rng_stop_does_not_push` uses a 120 s ring; the setup summary
  sentence avoids the shell word `make`.
- Section 20.6: three regression tests in `crates/ring/tests/candid_regression_tests.rs` (RNG16).

## 5. Auditor Constraints

`AI/auditor_constraints_remote_ring.md`. Highlights and where they are met: tools only by fixed absolute root-owned
path with a cleared environment (`tools.rs`, RNG4); every parser bounded and fail-closed, duplicate names or ids
dropped (RNG5); no volume, duration, device name or tool output in logs, audit lines, bodies or push payloads
(RNG12, RNG13); cooldown and hourly cap re-checked under one lock after the passkey await (constraint 21,
`test_rng_two_concurrent_starts_cannot_bypass_the_cooldown`); restore record written before the first change
(RNG3); stop needs no passkey but an authenticated caller (RNG7).

## 6. Implementation

New: `crates/ring/**`, `crates/remote/src/ring.rs`, `crates/remote/src/server/ring_handlers.rs`,
`Docs/RING_CRATE.md`. Changed: `crates/remote/src/{server,routes,challenge,auth,audit,push,config,main,lib}.rs`,
the web assets, `scripts/setup.sh` (writes `ring = true` whenever it writes `remote.toml`; `--ring off` and an
explicit `false` are kept; the upgrade of an existing managed file adds `ring = true` and says so),
`scripts/install_remote.sh` (commented template), the Android tour step (`Tour.kt`, `TourCard.kt`, `strings.xml`),
README, `Docs/REMOTE_COMPANION.md` section 2m (and section 9 moved out of "out of scope"), `AGENTS.md`,
`AI/ARCHITECTURE.md`, `AI/DECISIONS.md`.
Documented limits: with headphones plugged into the PC the ring plays in them (the jack and the speakers are two
ports of one output and ports are never touched); the PulseAudio adapter is covered by recorded outputs only.

## 7. Candid Review

`AI/candid_review_report.md`, final verdict APPROVED at 79cf86d, no CRITICAL, MAJOR or open MINOR finding. First round
found three MINOR supervisor defects, fixed in 79cf86d with regression tests from cadb01b (RNG16):

1. A `Start` still queued when its caller timed out could ring later, unwatched: fixed by the abandon claim checked
   before the first change (`test_rng_abandoned_queued_start_never_rings`).
2. An unbounded backlog of stale output probes: concurrent probes now run the tools once
   (`test_rng_concurrent_probes_run_the_tools_at_most_once`).
3. A leftover Pulse record was discarded because the backend hint was missing: `adopt_leftover_file` now prefers the
   record's backend (`test_rng_leftover_record_is_restored_through_its_own_backend`).

Two non-blocking SUGGESTIONs stay open as residual risks (section 9).

## 8. Verification Results

All on the NixOS host through `nix develop`, umask 022:

- Developer gate under umask 022: 741 tests passed.
- `cargo test --locked -p soos-ring --all-features`: all green (re-run in Phase 6).
- `cargo test --locked -p soos-remote --all-features rng`: every ring test binary green, 0 failed (re-run in
  Phase 6; per-binary counts were not recorded).
- `soos-invariants` differential against `main`: 80 failures versus 75 before the change; the 5 extra are the
  `setup_deps_contract::test_rng_installer_*` tests that run `setup.sh` and need `/usr/bin/bash` (absent on NixOS, a
  known host limitation). They pass under a bash emulation and are authoritative in CI. `matrix_citations` passes.
- Flake runs of the ring tests were done by the developer before the review (results as reported by the coordinator).
- CI-only on this host: the five setup harness tests, the Android unit test `TourControllerTest.kt`, `cargo deny`.
- Matrix: RNG1 to RNG13, RNG15, RNG16 verified; RNG14 and RNG17 implemented with CI-only parts; RNG18 pending.

## 9. Known Limitations / Follow-ups

- **R1** (pending hardware evidence, RNG18): a distribution `wpctl` under the unit's `MemoryDenyWriteExecute`.
- **R9** (pending hardware evidence, RNG18): a ring while a live Bluetooth or HDMI output is the default must play on
  the internal speaker and restore the original level.
- SUGGESTION: the unlock-edge watcher cannot tell its own ring from a later one
  (`crates/remote/src/server/ring_handlers.rs:449`); safe today because of the 10 s cooldown, a generation number
  returned by `start` and checked by `stop` would make it structural.
- SUGGESTION: `reachable` mirrors `enabled` (`crates/remote/src/server/ring_handlers.rs:96`), so an enabled ring whose
  supervisor could not be wired shows a button that always answers 503.
- Headphone jack limitation and unverified PulseAudio against a live server (section 6).
- **PR 2**: lock-screen notice through `soos-lockstatus` and `soos-lock-widget` (`RingObserver`), Android app ring
  button (#357). That PR closes #678.
