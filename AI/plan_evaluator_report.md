# Plan Evaluation Report
- **Date**: 2026-12-10
- **Issue**: GitHub #739 — Drop the ring cooldown and hourly cap (spec `AI/architect_spec_ring_no_cooldown.md`)
- **Branch**: `feat/ring-no-cooldown`
- **Base commit**: `010b044`

## 1. Coverage Matrix
| Requirement (owner decision 2026-12-10) | Spec element | Status |
|---|---|---|
| Remove 10 s cooldown (`429 ring_too_soon`) | Section 2 items 1-4 | Covered |
| Remove 12/h cap (`429 ring_hourly_cap`) | Section 2 items 1-4 | Covered |
| Kept protections (one at a time, passkey per start, lockout, options limiter, kill switch, restore, audit) | Section 1 "Kept" + tests `test_rng_second_start_while_ringing_409`, lockout and restore tests untouched | Covered |
| Every removed/migrated test listed | Section 3 | Partial (finding 1) |

## 2. Facts Verified Against Code
| Fact | Location | Actual | Match |
|---|---|---|---|
| Consumers of the 3 constants | `lib.rs:674-678`, `ring.rs:21`, `ring_gate_tests.rs`, `ring_server_tests.rs:47-48` | as spec | Yes |
| `gate()` / `record_start` callers | `ring_handlers.rs:276,322` only | as spec | Yes |
| `status_document` callers | `ring_handlers.rs:99,115` only (no test calls it) | as spec | Yes |
| `since_last_end` in remote | `ring_handlers.rs:103`, `ring.rs`, fake in `tests/common/ring.rs:144` | trait impl in fake stays valid | Yes |
| Other consumers (crates/, tests/, Docs/, AI/, .agents/, android/, tests/browser/) | `app.js` 2117-2191, `remote_ring_contract.rs:511-512,613-636`, `REMOTE_COMPANION.md:1797,2152`, matrix RNG8/RNG15, `project-facts.md:90`, `AI/auditor_constraints_remote_ring.md` rows 21/23/25, `architect_spec_remote_ring.md` | No consumer in android/ or tests/browser/. `sw.js` pins no cache version (comment-only edit) | Yes |
| `retry_after_s` in push | `tests/common/push.rs`, push sender | separate, untouched by spec | Yes |
| Options limiter | `OPTIONS_WINDOW_MS` 60000, `MAX_OPTIONS_PER_WINDOW` 10, fixed window (`roll`, `reached` = count >= max) | | Yes |

## 3. Pillar Analysis
### Pillar 1 — Architecture and threat model
- Scenario: stolen verified passkey. Before: at most 12 x 120 s per hour (24 min of noise). After: restart immediately at each end, so continuous ringing, needing one assertion per 120 s, far below the options limiter. Result: FINDING (finding 2, wording only; owner accepted).
### Pillar 2 — PAM deadline and concurrency
- Not touched (crates/remote only). PASS.
### Pillar 3 — Fail-closed
- Scenario: two concurrent valid starts. Both pass the pre-check (Idle), `start_lock` serialises, the second re-runs `precheck`, sees `Ringing`, gets `409 already_ringing`. If the re-check were deleted the supervisor would still refuse, but `ScriptedControl::start_count` would be 2, so the replacement T-10 (`start_count == 1`, results `[200 ringing, 409 ...]`) has power. PASS. The `busy_response` mapping (Starting -> `ring_busy`) keeps the "or ring_busy" arm valid.
### Pillar 4 — Dependencies
- None added. PASS.
### Pillar 5 — Data confidentiality
- Audit lines unchanged; `test_rng_audit_lines` migration still logs `ring refused` via `already_ringing`. PASS.
### Pillar 6 — Test integrity
- Removals are owner-authorized and each maps to a removed behaviour. Kept protections stay covered (409 busy, lockout, restore-pending, options limiter). FINDINGS 1, 3.

## 4. Findings
1. **[MINOR, must fix in spec before Phase 2]** Migration list is incomplete. `ring_server_tests.rs` also uses the removed constants at line 390 (`advance(RING_COOLDOWN_MS + 1_000)` before the `body_too_large` check), line 1265 (`advance(RING_COOLDOWN_MS + 7_000)` in the Funnel activity test), lines 80, 575, 675, 1129 (`full_cycle`/spacings), the imports at 47-48, and `test_rng_pre_commit_failures_leave_no_cooldown` (rename to `..._leave_no_budget_burned` or keep, it only uses the options spacing). Without migrating the first two the file does not compile. List them (390: drop the advance; 1265: keep a spacing that preserves the ACTIVITY_PUSH 60 s merge semantics by checking the `rig.step` values, not by cooldown). `test_rng_remote_constants` keeps `RING_SESSION_CHECK_MS`, `RING_RESTORE_DEADLINE_MS` and the `watch_interval` assert; if `ring_gate_tests.rs` is deleted move them, do not drop them.
2. **[MINOR]** Threat note in section 1 says the worst case is "bounded" by about 10 starts per minute. The limiter is a fixed window (up to 20 across a boundary) and is not the real bound; the real bound on noise is now "continuous", since one start per at most 120 s is needed. State this plainly in the ADR amendment (owner accepted it; the record must not understate it). Stop remains available to any authenticated caller, and the kill switch and per-start passkey are the remaining brakes.
3. **[MINOR]** New test `test_rng_thirteenth_start_in_an_hour_accepted`: spacing `OPTIONS_WINDOW_MS / MAX_OPTIONS_PER_WINDOW` (6 s) puts 10 challenges exactly 54 s apart then the 11th at 60 s, on the fixed-window edge; it is correct only if `roll` rolls at elapsed >= 60 s. Add a margin (+100 ms as `test_rng_pre_commit_failures_leave_no_cooldown` does) so it cannot flake or fail on the boundary.
4. **[MINOR]** Docs to amend also include `AI/auditor_constraints_remote_ring.md` rows 21, 23, 25 and `AI/architect_spec_remote_ring.md` lines 327-328, 399, 440, 455-457, 468 (amendment note only, historical records). New invariant `test_rng_no_cooldown_or_hourly_cap` must run on `strip_comments` output (the new `start_lock` comment and ADR text mention the terms) and must not touch `crates/ring` (`since_last_end` stays there). `remote_camera_contract` bans "cooldown" only in camera sources and `server.rs`; verify `ring_handlers.rs` wording does not land in a scanned file.
5. **[INFO]** Dead code check: after removal `Instant` (tokio) may become unused in `ring_handlers.rs`, and `RingControl::since_last_end` has no remote consumer (trait method, no warning). Run clippy `-D warnings` per crate.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
(no CRITICAL or MAJOR finding; findings 1-4 are to be folded into the spec/test list before Phase 2.)
