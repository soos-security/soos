# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/intruder-lockers`
- **Base (merge-base)**: `a33874a6`
- **Reviewed-Diff-Fingerprint**: `9f1e3f4ca916e44735a96bda429b69ed38a89d0f4b421d6d1fc618f244235913`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_intruder_alarm.md`,
  `AI/auditor_constraints_intruder_alarm_4a.md`, `AI/walkthroughs/409_intruder_lockstatus_alarm.md`,
  `Cargo.lock`, `Docs/INTRUDER_CRATE.md`, `Docs/LIGHTS_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/intruder/src/lib.rs`, `crates/lights/src/sdk/owner.rs`,
  `crates/lights/tests/owner_tests.rs`, `crates/lockstatus/Cargo.toml`,
  `crates/lockstatus/src/{alarm,args,format,lib,main,poll}.rs`,
  `crates/lockstatus/tests/lockstatus_alarm_cli_tests.rs`,
  `crates/lockstatus/tests/lockstatus_alarm_tests.rs`,
  `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/lockscreen_adapters_contract.rs`

## 1. Executive Summary

GitHub #743 part 4, PR 4a: `soos-lockstatus` gains `--watch --alarm`, `--alarm-frame` (hyprlock
`reload_cmd`, 0.5 Hz blink) and `--alarm-svg`; `watch_with_keys` becomes a wrapper of
`watch_with_options` (ViewSource/WatchClock seams); `soos-lights` R-1 streams `/proc/net/tcp*`
with a 65,536-line cap; docs §6 and §13; matrix ITA43–ITA48; walkthrough 409.

The production code meets the spec (Part 4, Revision 11 + N1/N2) and C1–C38 on every point
checked. The working tree was clean at review time (no uncommitted change to
`AI/architect_spec_intruder_alarm.md`).

**One MAJOR finding blocks the merge:** the merge of `origin/main` (a5018fbf) added `locate` to
`business_crates` (now 32 entries), but `project-facts.md` still says `(31 crates`, so the PR's
own invariant `test_ia4_project_facts_forbid_unsafe_count_matches_the_list` fails at HEAD
(`left: 31, right: 32`). CI will fail.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/lights/tests/owner_tests.rs`, `crates/lockstatus/tests/lockstatus_alarm_cli_tests.rs` (new),
  `crates/lockstatus/tests/lockstatus_alarm_tests.rs` (new), `tests/invariants/src/{intruder_alarm_contract,lib,lockscreen_adapters_contract}.rs`,
  plus the in-file `#[cfg(test)] mod tests` of `crates/lights/src/sdk/owner.rs`.
- Removed or changed assertions:
  - `owner_tests.rs`: `assert_eq!(MAX_PROC_LINES, 4096)` → `65_536`, and the doc comment of
    `test_ita37_owner_check_refuses_over_long_input` (4096 → 65,536). Migration M3,
    owner-authorized, C36. The body of the over-long test is unchanged, and it passes.
  - `lockscreen_adapters_contract.rs`: the lockstatus allow-list gains `soos-intruder` (M1).
  - `intruder_alarm_contract.rs`: the `ia1b` consumer list gains `crates/lockstatus/Cargo.toml` (M2).
  - `tests/invariants/src/lib.rs`: the `(N -> M)` arrow comments are removed (comment only).
  All are justified by spec §4.7 and C36.
- Developer commits (88e68126, 34c53b40, e9352395, 1e92ccad): `git diff d639c965 1e92ccad -- '*tests*'`
  is empty. In `owner.rs` the in-file test module only grows: C30 reference proptest
  `test_ita48_streamed_check_equals_the_whole_text_reference` (a faithful copy of the PR #815
  algorithm, 512 cases, ≤ 64 matches) and the `#[ignore]` bench `bench_ita48_parse_time_at_the_line_cap`.
  The new `#[ignore]` is a non-gating timing bench, as §4.5.1 and C30 require, and is not an escape hatch.
- `check_tables` became `#[cfg(test)]`. The spec and C29 say "keeps its signature and its in-file
  test". Both still hold. Production now calls `check_streams` directly, so without the cfg the
  private function would be dead code and fail clippy `-D warnings`. It also still delegates to
  `check_listeners_from` (one implementation). **Acceptable.**
- The merge brought test changes from `origin/main` (locate, absence lock), outside this PR's scope.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `--alarm-frame` (C13–C15): one `unix_now_ms()` read is used for both `alarm_live` and
  `hyprlock_frame_on`, and `None` gives the off path. The code runs inside `catch_unwind` (the
  silent panic hook is installed first), and a panic falls back to the off path. It uses one
  `write_all` with no newline, exits 0 and writes nothing to stderr. It returns before `--once`,
  `Poller`, `shared_fetch` and motion-pref resolution, so there is no daemon contact, no sleep and
  no lock file. The only environment variable read is `XDG_RUNTIME_DIR`. The read is
  `runtime_dir_is_private` (lstat) followed by `read_alarm_signal` (`O_NOFOLLOW|O_NONBLOCK`,
  ≤ 257 B), so it never blocks: a FIFO is refused. PASS.
- Mode validation (C3/C4): `Args::validate` refuses `--alarm` without `--watch` and the paths
  without `--alarm-frame`. It is chained after `try_parse_from` into the one `usage_error(err, quiet)`,
  where `quiet` means the argv contains `--once` or `--alarm-frame` (exact match). Tried:
  `--alarm-frame … --alarm`, which is quiet with empty output, and `--alarm --alarm-svg on
  --frame-size 1x1`, which exits 2 with stderr. Both are covered by test 17. PASS.
- Paths (C5): the `value_parser` rejects empty values, values over 1024 bytes, and any
  `char::is_control` character (C0, DEL, C1/NEL). Non-UTF-8 input fails in clap's String parser. PASS.
- SVG (C17/C19): sides must be in `1..=8192`. The band is computed by the integer form with
  checked arithmetic and clamped to `min/2`, so `h-b` and `w-b` use `checked_sub` and cannot fail.
  Only integers and fixed text are printed. The worst-case size is pinned by test 7 (≤ 2048). PASS.
- `vignette_alpha` (C20) does the integer guard first and computes in f64, with a scoped
  `#[allow]` and a clamp. `StrobeCursor::at` (C21) uses `checked_add` for the period and
  `checked_rem`, and has a bounded loop. PASS.
- Watch loop (C8/C10): with the alarm off, every iteration makes one `keep_running` call, one
  `source.poll()` and a `sleep(delay)`, which is the old loop exactly. The alarm closure is never
  called (`watch_with_keys` passes `&|| false`, and the key tuple holds a constant `false`). With
  the alarm on, each iteration makes one `keep_running` call, then the poll and/or the read, then
  one comparison, so at most 1 line per tick. The deadlines use `saturating_add`, and the sleep is
  `min(next_poll, next_alarm).saturating_sub(clock.now_ms())`. Spin scenario tried: if a deadline
  passes during the poll, the sleep is 0, and the next iteration finds it due and acts on it. An
  idle iteration always sees `now < min deadline`, so it sleeps for a positive time. There are no
  extra daemon polls (the poll is gated by `next_poll`). PASS.
- GNOME exact keys (C7): `json_with_options` returns `json` / `json_with_remote_view` byte for byte
  unless `options.alarm` is set. PASS. `main.rs` keeps `WatchKeys::WithRemoteView` (C9), and the
  `rvi` invariant passes.
- R-1 (C27–C31): one reused `Vec` of up to 513 B is filled by `take(513).read_until`; a 512-byte
  line plus `\n` is accepted and 513 bytes is `TooLong`, also at EOF. Every line counts, the
  header included, and the header is never parsed. The first parse error is remembered while the
  read continues to EOF within the same bounds, so `TooLong` wins over `Malformed`. `tcp` is
  scanned before the `open_tcp6` closure runs, so `tcp6` is never opened after a bad `tcp`. Both
  tables share one `Vec` with capacity 64, and a 65th match is `TooLong`. `NotOwned`/`NoListener`
  are decided after both tables. `read_table` and `max_table_bytes` are removed. Peak is about
  8 KiB + 513 B + 512 B. PASS.
- Cross-crate consistency after the merge: **FINDING (MAJOR 1)**. The forbid-unsafe count is
  stale, see §4.

### PAM Concurrency & Deadlines
- No PAM code is touched. `--alarm-frame` is the synchronous hyprlock-path equivalent: it is
  bounded as above. The walkthrough records E-H4 at about 1 ms, against the 50 ms budget. PASS.

### Panic Safety & Fail-Closed
- There is no `unwrap`/`expect`/indexing in production (`lka12` passes). Every alarm error reads as
  not live (fail-off). `run_alarm_svg`'s unreachable `None` branch exits 2 with a message and does
  not panic. The alarm never touches authentication. PASS.

### Test Integrity & Anti-Weakening
- See §2. No contract test was changed by the developer. Results:
  `cargo test -p soos-lockstatus -p soos-lights --all-features` is all green (the C30 proptest and
  `test_ita37_owner_check_refuses_over_long_input` pass), and clippy `-D warnings` is clean on
  rustc 1.95. Filtered invariants: `lka12`, `ia1b`, `rvi`, `ia4` (3 of 4) and
  `test_business_crates_forbid_unsafe_code` pass. **`test_ia4_project_facts_forbid_unsafe_count_matches_the_list`
  FAILS at HEAD** (MAJOR 1). `test_srd_ia4_alarm_values_outside_the_grammar_are_dropped`
  (`setup_deps_contract`, "bash available") fails because of this host's environment; it is a
  pre-existing NixOS setup/installer failure and is not touched by this diff.

### Memory, Bounds & Secrets
- Every input is bounded: 9-byte size text, 1024-byte paths, a 2048-byte SVG, 144-byte JSON lines,
  and the R-1 bounds above. The new output carries one boolean and caller-supplied paths only:
  nothing biometric, no credential, no timestamp. `alarm.rs` is read-only (`ia4` test 27 passes). PASS.

### Supply Chain & Automation
- `Cargo.lock` gains only the internal `soos-intruder` edge, and there is no new third-party
  package. No workflow, script or hook changed. PASS.
- rustc 1.95 (local) vs 1.98.1 (CI): the constructs are `Option::is_none_or`, scoped
  `#[allow(…, reason)]`, `checked_div(2)` / `checked_rem` on non-zero constants, and
  `let _infallible = write!(…)`. None of them is known to trip a newer default clippy lint, but
  confirm on the CI toolchain.

### English-Only Policy
- Code, comments, docs, the matrix and the walkthrough are in English. Non-ASCII characters are
  typographic only (×, §, …). PASS.

### Documentation accuracy
- §13.1 states "at most one change per second per output" (C22), with the photosensitivity warning
  first. The §13.4 Start row says "about 2 s, at worst about 3 s" (C23), and the End row says
  about 1 s. §6 documents `--alarm`, the 144-byte bound, the 500 ms re-read and the byte-identical
  plain lines (C25). `Docs/LIGHTS_CRATE.md` gives 65,536 lines and about 9 KB (C26). Matrix:
  ITA43–45 and ITA48 are Verified, ITA46 is Partial (test 8 only, the widget is PR 4b), and ITA47
  is Pending. These statuses match the delivered scope. Walkthrough `409_` is unique and follows
  408. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `.agents/skills/dev-workflow/references/project-facts.md:56`: after the merge of
  `origin/main` (a5018fbf, GitHub #679 added `"locate"` to `business_crates`), the list has 32
  entries, but the file still says `(31 crates`. The PR's own invariant
  `intruder_alarm_contract::ia4::test_ia4_project_facts_forbid_unsafe_count_matches_the_list`
  fails (`left: 31, right: 32`), so the CI test job will fail. Fix (documentation only, no test
  change): `(32 crates`, and append `` `locate` since GitHub #679 `` to the list. Keep exactly one
  `(N crates` phrase (C35).
- **[MINOR]** `tests/invariants/src/lib.rs:696`: the merge reintroduced a `(30 -> 31)` arrow
  comment on the `locate` entry. This PR removed those comments because they race between
  branches. It is comment only and not asserted. Optionally drop the arrow so the list stays
  consistent.
- **[SUGGESTION]** `crates/lights/src/sdk/owner.rs`: `check_tables` is now `#[cfg(test)]`. This is
  acceptable (see §2), but a one-line note in walkthrough 409 would record the deviation from the
  spec's wording "keep check_tables".
- **[SUGGESTION]** Follow up on auditor P-1 (the `requires` gap on `--remote-view`,
  `--interval-ms` and `--format`) in a separate change, as the audit recommends.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
