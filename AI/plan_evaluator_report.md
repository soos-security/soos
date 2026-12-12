# Plan Evaluation Report
- **Date**: 2026-12-12
- **Issue**: Intruder alarm Part 4: vignette for other lockers and small follow-ups (GitHub #743 part 4; no backlog id), **re-evaluation of Revision 11 (Part 4)**
- **Branch**: `feat/intruder-lockers` (HEAD `df9d673` = `origin/main` after #815; the spec uncommitted)
- **Base commit**: `df9d6737`
- **Scope**: only "Part 4" of `AI/architect_spec_intruder_alarm.md` (§4.0–§4.14 and the "Revision 11 (Part 4)" table). Owner defaults: hyprlock 0.5 Hz blink (Q4-1); swaylock-plugin host checks pending (Q4-2).

## 1. Coverage Matrix

| Acceptance line (spec §2.9, Part S, the #815 review notes) | Spec element | Status |
|---|---|---|
| `soos-lockstatus` `alarm` field in `--watch` (v2 reader rule) | §4.2.2, §4.2.3 (`ViewSource`, `WatchClock`), tests 2, 9, 10, 16, 17; ITA43 | Covered (one bullet of test 10 cannot run as written, N1) |
| `soos-lock-widget` vignette, CPU prototyped | §4.3; F4-d; tests 18–24, 28, 30, 31; ITA46–47 recorded 🟡 | Covered |
| hyprlock approximation | §4.4, `--alarm-frame`, `--alarm-svg`; tests 5–7, 11–15, 29; ITA44–45; drift documented | Covered |
| R-1: 65,536 lines, streamed, ≤ 64 listeners | §4.5.1, M3, test 32, ITA48: unconditional in 4a | Covered |
| Forbid-unsafe count and arrows | §4.5.2 (31, `lights` named), test 26: unconditional in 4a | Covered |
| No input taken; fail-off on every error | §4.3.1, §4.2.4, §4.3.4, §4.14 | Covered |
| GNOME contract unchanged | opt-in `--alarm` | Covered |
| Docs §13 after §12, WCAG 2.3.1 note | §4.11, test 29, §4.4.4 | Covered |

## 2. Facts Verified Against Code (delta from the first pass; every earlier "Yes" still holds)

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| §4.0: #815 merged as `df9d673` without the review fixes | `git log`; `owner.rs:11`; `tests/invariants/src/lib.rs:693`; `project-facts.md:56` | as cited | Yes |
| Header counts toward `MAX_PROC_LINES` today | `owner.rs:108-116` (`table.lines()` counted, header included; `lines > MAX` ⇒ `TooLong`) | as cited | Yes |
| Today the bounds are checked before any parse (`TooLong` wins over `Malformed`) | `owner.rs:108-125` | as cited | Yes |
| `check_tables(Option<&str>, Option<&str>, …)` used by `test_ita37_missing_tcp6_is_an_empty_table` | `owner.rs:184-192, 200-230` | kept by §4.5.1 item 3 | Yes |
| `test_ita37_owner_check_refuses_over_long_input` | `owner_tests.rs:278-292` | see the walkthrough in §3 Pillar 6 | Passes by construction |
| `Docs/LIGHTS_CRATE.md:266` "Above 4096 lines"; the ITA37 row has no line count | as cited | as cited | Yes |
| `soos-lights` already has `proptest` as a dev-dependency | `crates/lights/Cargo.toml` | `proptest = "1"` | Yes |
| `watch_with_keys(poller: &mut Poller, …)` sleeps with `std::thread::sleep` | `poll.rs:139-176` | concrete `Poller`, real sleep | Relevant to N1 |

## 3. Pillar Analysis

### Pillar 1: Architecture & threat model
- Failure scenario: a planted symlink, a FIFO or a 0755 runtime directory reaches an adapter. `alarm_live` checks the runtime directory with `runtime_dir_is_private`, then reads through `read_alarm_signal`, and returns `false`. Adapters never write the signal or any frame file (test 27). V10–V16 are unchanged.
- Result: PASS.

### Pillar 2: PAM deadline & concurrency
- Failure scenario: `--alarm-frame` stalls hyprlock's main loop. It makes no daemon contact and one bounded read, within a 50 ms budget (E-H4). PAM is untouched.
- Result: PASS.

### Pillar 3: Panic safety & fail-off
- Failure scenario: the streamed owner check meets a bad line on a huge table. The parse error is remembered and the reader keeps counting within the bounds, so the result is `TooLong`. On a short table the result is `Malformed`. Both are fail-off before any request.
- Result: PASS (the cross-table order is unspecified, N2, and both outcomes are fail-off).

### Pillar 4: Dependencies
- Failure scenario: a new dev-dependency trips `test_lka12_dependency_allow_lists`. Test 4 is now an exhaustive loop, so the lockstatus dev-dependencies stay `{tempfile}`. Test 32's proptest uses the existing `soos-lights` dev-dependency.
- Result: PASS.

### Pillar 5: Data confidentiality
- No secret or biometric data on any new path. stdout carries only a path or an SVG. stderr stays empty for the locker modes.
- Result: PASS.

### Pillar 6: Test integrity
- **F2 walkthrough** against §4.5.1 (with M3, `MAX_PROC_LINES = 65,536`):
  1. Case 1, over-long line. `tcp` holds the header, `ok` and `ok + 512 spaces`. The third line is longer than 512 bytes, so `take(513).read_until` returns 513 bytes without `\n`. The line bound is passed, so the result is `TooLong`. Expected: `TooLong`. ✓
  2. Case 2, too many lines. `tcp` holds the header and `ok`, which is valid and on the port. `tcp6` holds the header and `MAX_PROC_LINES` (65,536) lines built with `v4_line`, so 65,537 lines in all.
     - Each v4-format line fails the 32-character address check of `tcp6`. The first failure is remembered as `Malformed` and is not returned.
     - Counting continues. At line 65,537, `count > MAX_PROC_LINES`, so the result is `TooLong`. Expected: `TooLong`. ✓
  3. The test's source is unchanged: it builds `many` from the constant, so only M3's constant assertion changes.
  4. A table of exactly `MAX_PROC_LINES` lines is accepted, as today's `lines > MAX` rule does.
  5. The 64-listener cap counts both tables in one vector, so the 65th match gives `TooLong`.
  6. `check_tables` keeps its `Option<&str>` signature: a missing `tcp6` is an empty table and a missing `tcp` is `Io`.
  7. Test 32 covers each of these rules: the exact boundary (65,536 accepted, 65,537 `TooLong`), precedence (malformed first entry on a long table gives `TooLong`, on a short table `Malformed`), the cap across both tables (32 + 32 accepted, 65 `TooLong`), a 513-byte line, a table without a final newline, and a one-byte-per-read reader property.
- **F4**: `ViewSource` is additive. `Poller` implements it by delegating to `poll`, and `watch`, `watch_with_keys` and `WatchKeys` keep their signatures and tests. Test 10 scripts the views and delays (1000, 2000, 4000… ms) on a fake clock and checks the exact poll times with and without `alarm`, so it is deterministic and would catch an extra daemon poll or a sleep longer than 500 ms. One bullet remains unimplementable (N1).
- F3, F6, F7, F8, F10 and F11 are resolved as stated in the revision table:
  - test 4 is an exhaustive loop;
  - test 23 now fails a vignette painted over the widget;
  - test 8 states the saturation rule;
  - test 3 says "by rounding" and bounds every side pair up to 2000;
  - test 17 gives the exact argv;
  - test 31 includes the 8-output case.
- Result: PASS with one MINOR finding (N1).

## 4. Findings

Resolution of the first pass: F1–F12 are all resolved (§4.0, §4.5.1, §4.5.2, §4.6 tests 3, 4, 8, 10, 17, 23, 31, 32, §4.4.4, §4.11, ITA46–48).

- **N1 [MINOR] Test 10's last bullet cannot run as written, and the production loop loses its existing coverage.** "With `alarm` off … the lines equal those of `watch_with_keys` on the same script": `watch_with_keys` takes a concrete `&mut Poller` and sleeps with `std::thread::sleep`, so it cannot be fed a scripted `ViewSource` or a fake clock. Also, `main.rs` moves to `watch_with_options`, so the existing `test_lka5_watch_*` and `test_rvi_*` loop tests would only exercise a function production no longer calls. "Test 9 proves it byte for byte" covers the line format, not the loop. Required change: make `watch_with_keys` (same signature) a thin wrapper, `watch_with_options(poller, out, keep_running, WatchOptions { remote_view: keys == WithRemoteView, alarm: false }, &|| false, &mut RealClock::new())`. The existing watch tests then cover the production loop unchanged. In test 10, compare the alarm-off lines with the expected `json` / `json_with_remote_view` strings of the scripted views, not with a `watch_with_keys` run.
- **N2 [MINOR] Precedence across the two tables is unspecified.** Today a `Malformed` in `tcp` is returned before `tcp6` is read. §4.5.1 says the remembered `Malformed` is returned "only when EOF is reached within every bound" but does not say whether that is per table or over both. Either outcome is fail-off and no existing test depends on it. State "per table, `tcp` first (as today)" so test 32 and the property test have a single oracle.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

No CRITICAL or MAJOR finding remains. N1 and N2 are MINOR wording changes that the tester-agent can apply when writing tests 10 and 32, without another evaluation pass.
