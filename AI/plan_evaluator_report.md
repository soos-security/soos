# Plan Evaluation Report (re-evaluation of revision 2)
- **Date**: 2026-12-10
- **Issue**: Intruder alarm (GitHub #743), delivered as parts 1a, 1b and 1c
- **Branch**: `feat/intruder-alarm` (1a is proposed on `fix/remote-journalctl-nixos`)
- **Base commit**: `def56b0`
- **Plan**: `AI/architect_spec_intruder_alarm.md`, revision 2 (1124 lines). The owner answers of 2026-12-10 are binding. The owner confirmed on 2026-12-10 that the Q4 authorization covers M2.

## 1. Coverage Matrix

| Acceptance line (issue #743 + owner answers) | Spec element (revision 2) | Status |
|---|---|---|
| journalctl from fixed root-owned candidates (Q4) | §1a.2, test 1, M1, M2, ITA1 | OK |
| NixOS stable lock-screen path (Q3) | §1a.4 `lockScreenPrograms`, invariant `ia1a`, ITA3 | OK (test design: R1) |
| Trust survives a locker upgrade (F3) | §1a.3 re-resolution every 10 s with history, tests 2 and 3, ITA2 | OK (R2, R3) |
| One typo gives one lock-screen attempt (E1, F6) | §1a.5 test 4 (three lines, 6 orders, an untrusted variant), ITA4 | OK (R4) |
| Threshold 3, range 1..=10 | §1b.2, §1b.3, tests 1 and 14 | OK |
| Lock screen only; faillock counts | §1b.6 sink filter, tests 15 and 16 | OK |
| Partial count expires after 10 min (Q1) | §1b.5 expiry rule (monotonic, `>=` 600 000, checked before counting), test 8, ITA7 | OK |
| Unlock resets; inert states are visible (F7) | §1b.5 `lock_state_not_reported`, tests 3, 4 and 25 | OK |
| 100 % for 30 s; re-arm | §1b.2, tests 5, 15 and 18 | OK |
| Takes over a find ring (Q5) | §1b.6 preemption under `start_lock`, tests 21 and 23 | OK (R5) |
| Arm allowed under the kill switch and inert (Q7) | §1b.5 kill switch tracked in every state, §1c.2, tests 7, 19 and 34 | OK |
| GUI switch; refused as root | §1b.9, tests 31–33 | OK |
| Push; generic previews never name the alarm (Q8) | §1b.8, test 28 | OK |
| Phone arm (signed in) and disarm (UV passkey, own purpose) | §1c.2, §1c.3, tests 34–36 | OK |
| Stop by any authenticated caller keeps the alarm armed | §1b.6, test 22 | OK |
| Strobe seam | §1b.4, test 13 (vectors now correct: 300 ms is off) | OK |
| ADR and docs | §A, §1a.7, §1b.13 | OK |

## 2. Facts Verified Against Code (revision 2 claims)

| Claim | Location | Result |
|---|---|---|
| `resolve_lock_screen_programs` runs once in `setup`; coverage is re-evaluated per follower start | `alerts.rs:945`, `:1444` | match |
| `run_follower(runtime, source, context)` with `&context` passed to `run_lines` | `alerts.rs:1385–1431`, `server.rs:1141` | match (the raw configured list is **not** available there today; see R2) |
| `MAX_LOCK_SCREEN_PROGRAMS` = 4, so the trusted list is ≤ 16 | `lib.rs:413` | match |
| `JOURNAL_IDLE_TICK_MS` = 2000 (bounds how fast a re-resolution is reached) | `lib.rs:427` | the actual interval is 10–12 s |
| `PAIR_WINDOW_US` = 2 s, `ANCHOR_WINDOW_US` = 1 h | `lib.rs:392`, `:394` | match |
| `journal_tests.rs:103` pins `JOURNALCTL_PATH == "/usr/bin/journalctl"` | `crates/remote/tests/journal_tests.rs:103` | match (kept by the design) |
| ADR 2026-12-02 "Journal Follower Scope … Canonical Lock-Screen Paths" | `AI/DECISIONS.md:176` | exists |
| `ActivityNotice` is built with exhaustive literals in tests | `activity_push_tests.rs:34`, `:141` | match (`AlarmNotice` kept separate) |
| `read_user_file_bounded`, `FeatureRunner`, `FeatureExecutor::execute` | `onboarding.rs:836`, `feature_control.rs:1067`, `:869` | match |
| Panic strategy is `unwind` in release, so the restart wrapper is live code | `Cargo.toml:187` | match |
| Comments are stripped in the invariant code (`code_of`) | `remote_alerts_contract.rs:40` | match; but `JOURNALCTL_PATH` contains the substring `PATH` (R6) |
| No nix in CI; no `nix eval` precedent in `tests/invariants` | `.github/workflows/*`, grep | confirmed (R1) |

## 3. Pillar Analysis

- **Pillar 1, architecture and threat model.**
  - Scenario: a same-uid process re-points a user-owned symlink listed in `lock_screen_programs` every 10 s to make a forged-line binary trusted. It stays in the accepted T2 class (nuisance only). `line_trust` gives no trust to other source classes, and lines from other uids are never read (`scoped_follow_args`). PASS.
  - The Nix name regex (`builtins.match`, a full-string match) blocks path traversal under `/etc/soos/lock-screen/`. PASS.
- **Pillar 2, deadlines and concurrency.**
  - All owner changes happen under `start_lock`, and the end is detected through an owner change. PASS.
  - The third end test (`since_last_end` "smaller than at start") is wrong but redundant (R5).
  - Re-resolution runs filesystem syscalls on the Tokio task (at most 4 `canonicalize` plus 12 `metadata`), the same pattern as today's `setup`. Accepted.
- **Pillar 3, fail-closed and panic safety.**
  - Engine panic restart (the architect's F16 choice), judged on its merits: **acceptable**.
    - The panic strategy is `unwind`, so the wrapper is real.
    - The machine is pure, and its `step` cannot panic under clippy `panic = "deny"` and the proptest.
    - The armed state persists in the file.
    - A ring left running is caught by the owner/Idle end detection.
    - Ending `serve` instead would also silence lock, alerts and the ring, which is worse.
    - One gap: a deterministic panic loops forever at 1 Hz while the status still says `watching: true` (R7).
- **Pillar 4, dependencies.** M3 (forbid list 17 → 18) and M4 (RMC-S4 gains `soos-intruder`) are listed and justified. PASS.
- **Pillar 5, confidentiality.** Unchanged from revision 1, PASS. The status carries a count only.
- **Pillar 6, test integrity.**
  - M1 and M2 are within the owner authorization.
  - Test 4 (fixture) may pass against today's `Correlator`. That is acceptable as a characterization and regression test, but label it so (R4).
  - The `nix eval` test cannot run in CI (R1).

## 4. Findings

Every revision-1 finding F1–F16 is resolved as the resolution table states. The findings below are what remains. **None is CRITICAL or MAJOR.** R1–R4 and R6 concern part 1a and should be folded in before its Phase 2.

1. **[MINOR] R1 (1a): the `nix eval` test design.**
   - A `cargo test` that shells out to `nix` always skips in CI (no nix there), so it can never fail at the gate.
   - The value `lockScreenPrograms.quickshell = /bin/sh` is a path literal. Pure evaluation (the `nix eval --expr` default without `--impure`, and flakes) forbids it, or would copy it into the store. On the owner's host that makes the test fail for reasons unrelated to the module.
   - Required:
     - use a **string** (`"/run/current-system/sw/bin/sh"`);
     - state the exact command (`nix eval --impure --expr` with `builtins.getFlake`, or better a flake `checks` output run by `nix flake check`);
     - record its run as host evidence (E4).
   - The static invariant `ia1a` stays the CI gate.
2. **[MINOR] R2 (1a): name the data flow of the re-resolution.**
   - `TrustContext` holds only the **resolved** list. `run_follower` must also receive the configured raw list, for example from `AlertSettings.lock_screen_programs` (a `pub(crate)` signature change; caller `server.rs:1141`).
   - The `LockScreenHistory` must live across follower restarts inside the `run_follower` loop.
   - The re-resolution must run **before** the line that triggers it is processed, so that test 3 has a sharp boundary.
   - State that the effective interval is 10–12 s, because the idle tick is 2 s.
3. **[MINOR] R3 (1a): define coverage when the current target is gone but a remembered one still exists** (for example, the option was removed but the old store path is not yet collected). Recommended: `Monitored` only while some **configured entry's current** target exists, so a removed option is shown. Add the case to test 2.
4. **[MINOR] R4 (1a): label test 4 as a characterization and regression test.** It may pass on today's `Correlator`. That is allowed only if it is declared, because the TDD rule asks for red tests.
5. **[MINOR] R5 (1b): fix or drop the `since_last_end` end test.** "Smaller than at start" misses a new end when the previous end was recent: X = 0.5 s at start, a new end, then observed 1 s later = 1 s > X. Either compare with `X + elapsed since start`, or rely on the owner check and the `Idle` check only (they suffice; test 23 covers it).
6. **[MINOR] R6 (1a, M1): make the needles of the added assertion exact.** "No `PATH` read" must be a needle such as `var_os("PATH")` or `var("PATH")`, because `JOURNALCTL_PATH` contains `PATH`. "No `which`" must be the quoted literal `"which"`. The code is comment-stripped, but a bare `which` is a fragile needle.
7. **[MINOR] R7 (1b): bound the panic-restart loop.** After N consecutive panics within a window (for example 5 in 60 s), show the status reason `engine_failed` (plus a card and GUI sentence), or end `serve` so that `Restart=on-failure` restarts the unit. Until then the alarm looks `watching` while it is dead.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

Approved with 7 MINOR findings. R1–R4 and R6 must be folded into part 1a before its tests are written (Phase 2). R5 and R7 can be folded in before Phase 2 of part 1b.
