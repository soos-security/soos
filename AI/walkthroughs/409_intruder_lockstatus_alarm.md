# Walkthrough 409 — Intruder alarm part 4a: the `soos-lockstatus` alarm output and the hyprlock blink

- **Date**: 2026-12-12
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-lockers`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 4 (§4.0 to §4.14, PR 4a scope) with
  Revision 11 and the evaluator round-2 rows N1 and N2; audit
  `AI/auditor_constraints_intruder_alarm_4a.md` (C1 to C38); red contract `d639c965`
- **Matrix criteria**: ITA43, ITA44, ITA45, ITA48 (verified); ITA46 (partial: test 8 only) and
  ITA47 (pending) belong to PR 4b
- **Number**: 408 is the last walkthrough on `origin/main` (`408_presence_absence_lock.md`).

## 1. Context

Parts 1 to 3 ring the PC, flash the quickshell vignette and strobe the room lights while the
intruder alarm flashes. Other lockers showed nothing. PR 4a gives every other adapter one reader
of the signal (`soos-lockstatus`), approximates the vignette on hyprlock (which reloads images in
whole seconds, so the strobe is impossible there) and carries two review fixes of #815.

## 2. Change

- **`soos_lockstatus::alarm`** (new dependency `soos-intruder`, migrations M1 and M2):
  `alarm_live` checks `runtime_dir_is_private`, then `read_alarm_signal`, then `is_live` (no copy
  of the rule; C15); `vignette_band_px` in the integer form `(min · 18 + 50) / 100` with checked
  arithmetic and the defensive `min / 2` clamp (C19); `vignette_alpha` compares integers first and
  computes in `f64` with a scoped, justified narrowing (C20); `hyprlock_frame_on` and
  `StrobeCursor::at` use `checked_rem` over a checked table sum and saturate their edges (C21);
  `parse_frame_size` checks the length and byte class before any conversion (C6); `alarm_svg`
  writes only integers and the fixed colour and alpha text (C17).
- **`--watch --alarm`**: `json_with_options` appends `"alarm"` only when asked (C7).
  `watch_with_options` calls `keep_running` once per iteration, polls the daemon only when its
  delay has elapsed, reads the signal every 500 ms, compares one key tuple per iteration (at most
  one line) and sleeps until the earlier deadline (saturating arithmetic; C10). With the alarm off
  every iteration polls once and sleeps the source's delay, so `watch_with_keys` is now a thin
  wrapper (`WatchOptions::from(WatchKeys)`, `RealClock`, an alarm closure never called) and the
  existing `lockstatus_poll_tests` keep exercising the production loop (N1, C8). `main.rs` keeps
  the literal `WatchKeys::WithRemoteView` and converts it (C9).
- **`--alarm-frame` and `--alarm-svg`**: the `mode` group gains both. `Args::validate` refuses
  `--alarm` outside `--watch` and the frame paths outside `--alarm-frame`, because clap does not
  enforce `requires` that targets a boolean flag (auditor A-1, ruling #2; C3). Every usage error
  goes through the one `usage_error`, quiet when `--once` or `--alarm-frame` is in argv (C4).
  Paths are validated during parsing: non-empty, at most 1024 bytes, no `char::is_control`
  (C0, DEL and C1; C5). `run_alarm_frame` clones the off path, reads the clock once inside
  `catch_unwind`, writes the chosen path with one `write_all` and exits 0; it never touches the
  daemon, the lock file or stderr (C13, C14). `run_alarm_svg` prints the document and a newline.
- **`soos-lights` R-1** (migration M3): `MAX_PROC_LINES` 65,536; `scan_table` streams a table
  through `take(513).read_until` into one reused buffer, counts every line (header included),
  returns `TooLong` at once, remembers the first parse error and returns `Malformed` at the end of
  the table; one `Vec::with_capacity(64)` of matches spans both tables; `tcp6` is opened by a
  closure only after `tcp` passed (N2, C27 to C29). `check_listeners` and the test-only
  `check_tables` delegate to `check_listeners_from`; `read_table` and `max_table_bytes` are gone.
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §6 (`--alarm`), §12.3 (pointer), new §13 (warning first,
  reader, the planned widget, the hyprlock set-up and block, the limits table);
  `Docs/LIGHTS_CRATE.md` R-1; `Docs/INTRUDER_CRATE.md` and the crate doc comment (consumers);
  `Docs/REMOTE_COMPANION.md` (other lockers); project-facts ("(31 crates", `lights` named, the
  `lockstatus` row); ADR amendment and note; matrix ITA43 to ITA48.

## 3. Corrections to the spec (auditor C23, A-7, A-8)

The spec's hyprlock "Start ≤ 2 s" row was optimistic: a reload that lands in the last ε ms of an
off half pushes the next reload into the following off half, so the vignette can appear only at
the third reload, ≤ 1 s + 2 × (1 s + ε), about **3 s at worst**. The doc and the spec table now say
"about 2 s, at worst about 3 s". The WCAG row says "at most one change per second per output"
(several outputs blink on separate timers).

## 4. Evidence

- `cargo test --locked -p soos-lockstatus -p soos-lights -p soos-intruder --all-features`: green
  (the 26 + 10 new lockstatus tests, the 10 new owner tests, every pre-existing suite).
- C38: `lockstatus_alarm_cli_tests` run 10 times in a row: 10 of 10 green.
- C30: in-file developer test `test_ita48_streamed_check_equals_the_whole_text_reference`
  compares the streamed check with a copy of the PR #815 whole-text algorithm (65,536 lines, no
  listener cap) over 512 generated table pairs with at most 64 matches.
- Parse-time bench (`cargo test -p soos-lights --release --lib -- --ignored --nocapture bench`):
  a 65,536-line `tcp6` table (11,393,187 bytes) takes about **7.7 ms** per check on the
  developer host, once per connection, never per strobe step.
- E-H4 (C16): 100 runs of `soos-lockstatus --alarm-frame --on-path /on --off-path /off` with a
  private `XDG_RUNTIME_DIR` and no signal, debug build: maximum **1.02 ms**, median 0.65 ms
  (budget 50 ms).
- Pending owner device checks: E-L1 (`--watch --alarm` with the §12.3 dry signal), E-H1 (hyprlock
  0.9.5 blink with the §13.3 block, drift frequency over 60 s, password field), E-H2 (scaled
  output `size`), E-H3 (empty `path =`).

## 5. Gate

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked -p soos-lockstatus -p soos-lights -p soos-intruder -p soos-invariants
  --all-targets --all-features -- -D warnings`: clean.
- Invariants (`-- intruder lights lockstatus rvi lka forbid maintainer matrix walkthrough
  decision`): green except the setup and installer contracts that fail on this NixOS host before
  this change as well (compared by name).

## 6. Follow-ups

- PR 4b: the `soos-lock-widget` vignette (§4.3, tests 18 to 24, 28, 30, 31; ITA46, ITA47).
- Auditor P-1: `--remote-view`, `--interval-ms` and `--format` are still accepted silently with
  the wrong mode (clap `requires` on a boolean target); apply the `Args::validate` pattern in a
  separate change after checking the shipped configurations.
- Q4-1: a steady hyprlock variant (`--steady`) if the owner asks for one.

Note (candid review): `check_tables` in `crates/lights/src/sdk/owner.rs` is now `#[cfg(test)]`; it keeps its signature and its in-file test and still delegates to `check_listeners_from`, while production calls the streamed `check_streams` directly (without the cfg it would be dead code under clippy `-D warnings`). After merging main (#679 added `locate`), project-facts says "(32 crates" and names `locate`.
