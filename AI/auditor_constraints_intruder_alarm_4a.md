## Audit Constraints — Issue #743, Part 4, PR 4a (`soos-lockstatus` alarm output, hyprlock blink, R-1)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` "Part 4 — Vignette for other lockers and small
follow-ups", PR 4a scope only (§4.0–§4.2, §4.4, §4.5, §4.6 tests 1–17, 25–27, 29, 32, §4.7 M1–M3,
§4.8 V10–V15, §4.9–§4.12), with Revision 11 and the round-2 rows N1/N2 (binding). PR 4b (§4.3, tests
18–24, 28, 30, 31) is out of scope.

Red contract: commit `d639c965` and its stubs. Checked on 2026-12-12 with
`nix develop --command cargo test --locked -p soos-lockstatus -p soos-lights --all-features --no-fail-fast`
(local rustc 1.95): zero warnings; it compiles and fails on its assertions:
- `lockstatus_alarm_tests`: 24 failing, 2 passing (`test_ita43_alarm_constants`, and
  `test_ita45_vignette_band_px_is_at_most_half_the_shorter_side`, which a stub returning 0
  satisfies; the value test next to it fails);
- `lockstatus_alarm_cli_tests`: 8 failing, 2 passing (the two regression tests of test 17);
- `owner_tests` (`soos-lights`): 6 failing (M3 constant, line cap, per-table precedence with the
  spy, listener cap, readers, proptest), 4 new tests passing on today's code (they are regression
  guards of behaviour that `check_listeners` already has);
- every pre-existing `soos-lockstatus` and `soos-lights` suite stays green;
- `soos-invariants` `ia4`: tests 26, 27 and 29 fail (recorded in the tester's run); test 25 passes
  (the constant lines already exist in the stub).

`Cargo.lock` gains only the `soos-intruder` edge of `soos-lockstatus`; no third-party package is
added (`serde`, `serde_json`, `libc` are already locked). No new dev-dependency.

### Facts verified for this audit

- A-1. **clap 4.6.6 does not enforce `requires = "<flag>"` when the target is a `bool`
  (`ArgAction::SetTrue`) flag.** The implicit `false` default counts as present. Verified with a
  scratch crate pinned to `clap = "=4.6.6"`. The current shape and the spec's shape both parse
  `--once --remote-view`, `--once --alarm`, `--alarm-frame --alarm` and
  `--alarm-svg on --alarm` as **Ok**. `--alarm` alone fails only because the `mode` group is
  required. `conflicts_with_all = ["once", "alarm_frame", "alarm_svg"]` on `--alarm` gives
  `ArgumentConflict` for the three bad combinations and keeps `--watch --alarm` Ok. `requires`
  pointing at an `Option<…>` argument with no default (`--frame-size`, `--on-path`, `--off-path`)
  **is** enforced. This is the tester's ambiguity #2 (ruling below).
- A-2. `IDLE_TEXT` is `""`. Without a daemon, `soos-lockstatus --once` prints nothing. The
  `["--once", "--alarm"]` case of `test_ita43_alarm_flag_usage_errors` therefore passes even if
  the check is missing. The other two argv in that test (`--alarm --alarm-svg …` exit 2, and
  `--alarm-frame … --alarm` with empty stdout) do detect a missing check.
- A-3. `test_rvi_unlocked_indicator_and_watch_key_are_wired_and_documented`
  (`tests/invariants/src/lock_state_contract.rs:413`) requires `crates/lockstatus/src/main.rs` to
  contain the text `WatchKeys::WithRemoteView`. §4.2.3 says `main.rs` calls `watch_with_options`
  for every `--watch`. Done naively, that removes the token and breaks an immutable invariant (C9).
- A-4. The existing `scripted_watch` helper (`crates/lockstatus/tests/lockstatus_poll_tests.rs:286`)
  changes the mock daemon's behaviour **once per `keep_running` call**. It assumes exactly one
  `keep_running` call per daemon poll. The N1 wrapper must keep that 1:1 ratio when the alarm
  is off (C8).
- A-5. `soos_intruder::alarm_signal::read_alarm_signal` opens the file with
  `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`. It then checks the opened descriptor (regular file,
  owner = `uid`, `mode & 0o022 == 0`) and reads at most 257 bytes. A FIFO opens without blocking
  and is refused by `is_file()` before any read. `runtime_dir_is_private` uses `symlink_metadata`,
  requires an absolute path, and refuses any group or other bit. The alarm read is therefore one
  `lstat`, one `open`, one `fstat` and one read of at most 257 bytes, all on tmpfs, with no
  daemon contact.
- A-6. hyprlock 0.9.5 (spec F4-c). `reload_cmd` runs through `spawnSync` on the main loop. The
  timer is re-planted after the callback, so reloads are at least 1 s apart and the blink can only
  get slower. Its output is used as an image path, never parsed as configuration.
- A-7. **Start latency on hyprlock is up to about 3 s, not 2 s** (§4.4.4 "Start" row). A reload
  that lands in the last ε ms of an off half (ε = command time + loop latency) moves the next
  reload into the first ε ms of the following off half. The vignette then appears at the third
  reload: ≤ 1 s + 2 × (1 s + ε) ≈ 3 s + 3ε. "End" is about 1 s + ε.
- A-8. With one `image` block per output, each output changes at most once per second. Several
  out-of-phase outputs show more state changes in total, at most one per output per second
  (relevant to the WCAG 2.3.1 wording, C22).

### Rulings on the tester's ambiguities

The tester's report was not available to this audit. Ambiguity #2 was named by the coordinator. The
others below are the ones visible in the contract. They are judged on the contract as written.

- **#2 — clap `requires = "watch"` lets an invalid combination exit 0. Upheld: an explicit check
  is mandatory** (A-1). Without it, `--alarm --alarm-svg on --frame-size 1x1` prints an SVG and
  exits 0, against §4.2.6 and test 17. The same gap affects `--on-path`/`--off-path` outside
  `--alarm-frame`. C3 fixes both. No test changes: test 17 and test 14 already pin the required
  outcomes.
- `["--once", "--alarm"]` in test 17 cannot fail without a daemon (A-2). This is a weak case, not a
  wrong one. It stays, and C3 and C4 require one shared validation path so the strong cases cover
  it.
- The test 32 proptest is close to tautological once `check_listeners` delegates to
  `check_listeners_from` (both sides run the same code). Its real value is the one-byte-per-read
  chunking. The semantics are pinned by the fixed `test_ita37_*` and `test_ita48_*` vectors. It is
  accepted as is; C30 adds an additive developer reference test.
- Test 4 requires `a > 0` for every `depth < band`. This is stricter than the spec's "in
  `[0, 0.85]`" but implied by its formula (`0.85 · 0.5 / band > 0`). Accepted.
- Test 7 bans `https:`, `<image` and `<foreignObject` in addition to the spec's list. This is
  stricter and consistent with §4.4.2. Accepted.
- Test 26 requires **exactly one** `(N crates` in project-facts. The developer must not add a
  second phrase of that shape anywhere in that file (C35).

### Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| **CLI and quiet rules** ||||
| C1 | `ArgGroup` `mode` = exactly one of `--once`, `--watch`, `--alarm-frame`, `--alarm-svg` (required). `--alarm-svg` takes a `value_enum` `on`/`off` | `crates/lockstatus/src/args.rs::Args` | tests 14, 15, 17 |
| C2 | `--alarm-frame` requires both `--on-path` and `--off-path` (`requires_all`, or `required_if_eq`, on the `Option<String>` targets, which clap enforces). `--alarm-svg` requires `--frame-size` | `args.rs` | test 14 (missing path), test 15 (`--alarm-svg on` → 2) |
| C3 | **Explicit mode checks (ruling #2).** `--alarm` is refused unless `--watch` is given, and `--on-path`/`--off-path` are refused unless `--alarm-frame` is given. Use `conflicts_with_all` against the other three modes (A-1) or one post-parse `fn validate(&Args) -> Result<(), clap::Error>` built with `Args::command().error(…)`. Do **not** rely on `requires = "watch"` / `requires = "alarm_frame"` alone. `--frame-size` keeps `requires = "alarm_svg"` (enforced: an `Option` target) | `args.rs`, `main.rs` | test 17 (`--alarm --alarm-svg …` → 2 + stderr; `--alarm-frame … --alarm` → empty, 0), review |
| C4 | Every usage error, from clap parsing **or** from C3's validation, goes through the one existing `usage_error(err, quiet)`. `quiet` = the raw argv contains `--once` **or** `--alarm-frame` (exact element match, as today). Quiet: nothing on stdout or stderr, exit 0. Otherwise clap's message on stderr, exit 2. Help and version keep today's behaviour | `main.rs::main`, `main.rs::usage_error` | tests 14, 15, 17 |
| C5 | Path values are validated **during parsing** (a clap `value_parser`), so a bad path is a quiet usage error and never reaches the output: non-empty, at most `MAX_FRAME_PATH_BYTES` bytes (`str::len`, not chars), valid UTF-8 (a `String` parser; non-UTF-8 `OsString` → error), and no `char::is_control` character. That rejects C0, DEL **and** C1 (U+0080–U+009F, including U+0085 NEL): stricter than the spec's "ASCII control", so the output is always one printable line. `~` and spaces are kept verbatim | `args.rs` (or `alarm.rs`) path parser | test 14 (`\n`, `\x1b`, empty, 1025 B), test 11 (1024 B with `~` verbatim) |
| C6 | `--frame-size` is parsed by `alarm::parse_frame_size` as a clap `value_parser`: an invalid size is a reported usage error (exit 2). The parser accepts only `[1-9][0-9]*x[1-9][0-9]*`, at most 9 bytes, each side `1..=MAX_FRAME_DIM`. Length and byte class are checked **before** any integer conversion; the conversion uses `u32::from_str` or `checked_mul`/`checked_add` (no overflow, no `as`) | `alarm.rs::parse_frame_size`, `args.rs` | tests 6, 15 |
| **`--watch --alarm`** ||||
| C7 | `json_with_options` is built from `json` / `json_with_remote_view` (same keys, same order) and appends `,"alarm":true|false` before the closing brace only when `options.alarm`. With `options.alarm == false` the output is **byte-identical** to `json` / `json_with_remote_view` whatever `alarm` is (the GNOME extension's exact three-key contract, ADR 2026-10-17 item 4) | `format.rs::json_with_options` | test 9 |
| C8 | **N1 wrapper.** `watch_with_keys` keeps its signature and becomes `watch_with_options(poller, out, keep_running, WatchOptions { remote_view: keys == WithRemoteView, alarm: false }, &\|\| false, &mut RealClock::new())`. With the alarm off: exactly one `keep_running()` call before each daemon poll (A-4), the alarm closure is never called, and the sleep after a poll is the poller's delay. The key tuple of a line is today's tuple with the alarm value appended (constant `false` when off) | `poll.rs::watch_with_keys`, `poll.rs::watch_with_options` | `lockstatus_poll_tests` (`scripted_watch`, unchanged), test 10 alarm-off cases |
| C9 | `main.rs` keeps the literal `WatchKeys::WithRemoteView` (A-3). For example, it builds a `WatchKeys` from `--remote-view` and converts it into `WatchOptions` (a `From`/helper next to `WatchOptions`), then calls `watch_with_options` with the real `Poller`, `RealClock`, `output_closed` and an alarm closure. Do not edit the invariant | `main.rs::run_watch` | `test_rvi_unlocked_indicator_and_watch_key_are_wired_and_documented` |
| C10 | **Watch cadence.** Each iteration does three things in order. (1) Call `keep_running()` (with the alarm on, once per iteration, so a closed stdout is seen within 500 ms). (2) Do the daemon poll if `now >= next_poll`, then the alarm read if `options.alarm && now >= next_alarm`; both happen **before** the one line comparison, so a tick that does both writes at most one line. (3) Sleep `min(next_poll, next_alarm) - now`. Deadlines use `saturating_add` and the sleep uses `saturating_sub`. `next_poll = clock.now_ms() after the poll + delay_ms`, with `delay_ms` from `Duration::as_millis` via `u64::try_from(…).unwrap_or(u64::MAX)` (no extra daemon traffic). `next_alarm = read time + ALARM_WATCH_POLL_MS`. The first iteration polls and reads (alarm read at time 0). An iteration that neither polls, reads nor sleeps a non-zero duration is impossible, so the loop never spins. The first write error is returned at once, and nothing is polled after it | `poll.rs::watch_with_options` | test 10 (all six tests), test 16 |
| C11 | The alarm value is `alarm::alarm_live(runtime_dir, current_uid(), unix_now_ms())`, evaluated inside the closure at every read. `runtime_dir` is read once from `XDG_RUNTIME_DIR` at start. It never depends on the daemon or on `available`, and never touches the coordination lock file | `main.rs::run_watch`, `alarm.rs::alarm_live` | tests 2, 9, 16 |
| C12 | `RealClock::now_ms` uses `Instant` (monotonic) and saturates (`unwrap_or(u64::MAX)`, as in the stub). `RealClock::sleep` is the only `thread::sleep` in the loop. No `unwrap`/`expect`/`as` truncation | `poll.rs::RealClock` | `test_lka12_no_panic_or_print_macro_in_production_code`, clippy |
| **`--alarm-frame` (runs on hyprlock's main loop)** ||||
| C13 | `--alarm-frame` does exactly this: parse; clone the off path (for the panic fallback); `catch_unwind` around `hyprlock_frame_on(alarm_live(XDG_RUNTIME_DIR, current_uid(), now), now)` with `now = unix_now_ms()` taken **once** and used for both (`None` → off); then one `write_all` of the chosen path, **no newline**, on a locked stdout; ignore the write result; exit 0. A panic prints the off path | `main.rs` (a `run_alarm_frame` fn) | tests 11–13 |
| C14 | On the `--alarm-frame` path: no daemon contact (`shared_fetch`, `Poller`, `connect`, `UnixStream`), no `sleep`, no `poll(2)`, no file opened for writing, no lock file, no environment read other than `XDG_RUNTIME_DIR`, and nothing written to stderr (the silent panic hook stays installed first). `SOOS_REDUCE_MOTION` and `--reduce-motion` have no effect (§4.2.4) | `main.rs::run_alarm_frame` | test 11 (runtime directory stays empty, stderr empty), tests 13–14, review grep of the function body |
| C15 | Fail-off everywhere: no runtime directory, relative or non-private directory, missing/symlinked/FIFO/foreign/oversized/v1/bad-JSON file, a clock before the epoch, any panic → the off path. The read goes through `soos_intruder::alarm_signal::read_alarm_signal` (no copy of the open flags or of `is_live`), called only from `alarm.rs`. `runtime_dir_is_private` is checked first | `alarm.rs::alarm_live` | tests 2, 13, invariant `test_ia4_lock_adapters_never_write_the_signal` |
| C16 | The 50 ms budget (`ALARM_FRAME_EXIT_BUDGET_MS`) is a documented target. It is measured on the host (E-H4: maximum over 100 runs, recorded in the walkthrough), not asserted in CI (test 11 bounds at 1 s) | walkthrough | E-H4 |
| **`--alarm-svg` and geometry** ||||
| C17 | `alarm_svg` returns `None` unless both sides are in `1..=MAX_FRAME_DIM`. It writes only integers formatted with `{}` (no float in the document; alpha `0.85` and colour `#ff0000` as fixed text derived from `VIGNETTE_EDGE_ALPHA`/`VIGNETTE_RGB`). `H-B` and `W-B` use `checked_sub` (or `saturating_sub`; B ≤ min/2 makes them exact). Output is the exact golden text of §4.4.2, joined with `\n` and without a trailing newline | `alarm.rs::alarm_svg` | test 7 |
| C18 | The CLI prints `alarm_svg(…)` + `"\n"` with one `write_all` on a locked stdout and exits 0. It writes no file (the user redirects stdout). `None` (unreachable after C6) prints nothing and exits 2 with a message, never a panic | `main.rs` | test 15 |
| C19 | `vignette_band_px` is exact for every `min ≤ 8192`. Allowed forms: the integer form `(min * 18 + 50) / 100` with checked arithmetic (equal to `round(min · 0.18f32)` on that range, because exact products are multiples of 0.02 and the f32 error is < 1e-4), or `f32::round` with a scoped `#[allow(clippy::cast_…, reason = "…")]` and a `min(min / 2)` clamp. Either way, 0 when a side is 0, and no unscoped `as` | `alarm.rs::vignette_band_px` | test 3 |
| C20 | `vignette_alpha` compares integers first: `band == 0 \|\| depth >= band` → exactly `0.0`. Otherwise `VIGNETTE_EDGE_ALPHA * (1 - (depth + 0.5) / band)`, computed so the result is finite, `> 0`, `≤ 0.85` and non-increasing (`depth < band ≤ u32::MAX`; convert with `f64::from`/`f32` via a scoped, justified cast, then clamp to `[0, VIGNETTE_EDGE_ALPHA]`) | `alarm.rs::vignette_alpha` | test 4 (exhaustive) |
| C21 | `StrobeCursor::at`: the period is the `checked_add` sum of `strobe_steps(reduced)` (a zero or overflowing period gives `{ on: false, next_edge_ms: u64::MAX }`, never a panic or a division by zero). `elapsed = now.saturating_sub(origin) % period` uses `checked_rem`. The step walk is a bounded loop over the table. `next_edge = now.saturating_add(step_end - elapsed)`. `hyprlock_frame_on` uses `% HYPRLOCK_BLINK_PERIOD_MS` (a non-zero constant, const-asserted ≥ 1000) | `alarm.rs::StrobeCursor::at`, `hyprlock_frame_on` | tests 5, 8 (saturation cases) |
| **Documentation (PR 4a)** ||||
| C22 | `Docs/LOCKSCREEN_WIDGET.md` §13: the photosensitivity warning comes first (13.1). The hyprlock blink is described as **at most one change per second per output** (about 0.5 Hz, below the WCAG 2.3.1 three-flashes-per-second threshold). Several outputs blink on separate timers (A-8). Do not claim the strobe ×3 is safe: §12 and the widget are above the threshold by default, `SOOS_REDUCE_MOTION=1` gives the 1 Hz pulse | `Docs/LOCKSCREEN_WIDGET.md` §13 | test 29, candid review |
| C23 | Limits table (13.4) accuracy. "Start after the signal is written" on hyprlock says **about 2 s, at worst about 3 s** (A-7; correct the spec's "≤ 2 s"). "End" says about 1 s (next reload). "Flash pattern" keeps the drift sentence (1 s + command time; periodic 2 s phases; never faster). "If the soos command fails" keeps "the last frame stays" (V12). The `Image.cpp`/`Background.cpp`/`Timer.cpp`/`MiscFunctions.cpp` line citations of F4-c are kept with the version `0.9.5` | doc §13.3, §13.4 | test 29, review |
| C24 | The 13.3 block quotes nothing that the shell would mangle. Use the spec's `~/.config/hypr/…` paths (the shell expands a word-initial `~`). State that a path containing spaces must be quoted inside `reload_cmd`. State that the paths are printed verbatim, never expanded by `soos-lockstatus`. `packaging/lockscreen/hyprlock-soos.conf` is untouched | doc §13.3 | test 29 |
| C25 | §6 documents `--alarm` (opt-in, after `remote_view`, independent of `available`, at most 144 bytes per line, 500 ms re-read, no extra daemon poll) and says that plain `--watch` / `--watch --remote-view` are unchanged byte for byte. The GNOME extension (`packaging/gnome-shell/`) is **not** touched in this PR | doc §6 | review, `git diff --stat` |
| C26 | §4.11 doc targets: `Docs/INTRUDER_CRATE.md` and the "Consumers" doc comment of `crates/intruder/src/lib.rs` list `soos-remote`, `soos-gui`, `soos-lights`, `soos-lockstatus`; `Docs/LIGHTS_CRATE.md:266` says "Above 65,536 lines", streamed, about 9 KB peak; project-facts' `lockstatus` row names the two alarm modes; ADR amendment lines of §4.12 | listed files | review |
| **R-1 streamed `/proc/net/tcp` reader** ||||
| C27 | `check_listeners_from` streams each table: `BufReader` (≤ 8 KiB, or the caller's `BufRead`), one reused `Vec<u8>` line buffer cleared per line, filled by `(&mut reader).take(MAX_PROC_LINE_BYTES + 1).read_until(b'\n', …)`. A read of 0 bytes ends the table. A line is the bytes without its final `\n`. No whole-table buffer, no `String` per line, no `lines()` collection | `crates/lights/src/sdk/owner.rs::check_listeners_from` | review, test 32 (one-byte reader) |
| C28 | Bounds and precedence, per table, `tcp` first (N2). Every line counts, the header and blank lines included. A count above `MAX_PROC_LINES` (65,536) → `TooLong` at once. A line longer than `MAX_PROC_LINE_BYTES` after removing the `\n` (`take` returned 513 bytes with no newline) → `TooLong` at once, including at EOF. The header is counted and length-checked, never parsed. A trim-empty line is skipped. A parse failure (non-UTF-8 via `str::from_utf8`, or a `parse_entry` error) is **remembered** (the first one), and reading continues to EOF with the same bounds. At EOF, a remembered `Malformed` is returned **before the next table is opened or read**. An I/O error → `Io` at once | `owner.rs::check_listeners_from` | `test_ita48_owner_check_too_long_wins_over_malformed`, `…_precedence_is_per_table_tcp_first` (spy), `…_line_cap_counts_the_header`, `…_line_length_edge`, `test_ita37_owner_check_refuses_over_long_input` (unchanged) |
| C29 | The matches are kept in one `Vec<(bool, u32)>` across both tables, created with `Vec::with_capacity(MAX_PORT_LISTENERS)`. A 65th LISTEN match on the port → `TooLong`. Ownership (`NotOwned`) and `NoListener` are decided **only after both tables are read within bounds**, as today, so a `tcp6` `TooLong`/`Malformed` still beats a foreign `tcp` listener. `check_listeners(&str, &str, …)` and `check_tables` delegate to `check_listeners_from` (one implementation; `check_tables` keeps its signature and its in-file test). `read_table` and `max_table_bytes` are removed. `check_server_owner` opens `/proc/net/tcp` (`NotFound` or any error → `Io`) and `/proc/net/tcp6` (`NotFound` → `None`, other errors → `Io`) and streams them | `owner.rs` | `…_listener_cap_spans_both_tables`, `…_from_readers_matches_the_text_check`, `test_ita37_missing_tcp6_is_an_empty_table`, `test_ita37_owner_check_real_proc_tables` |
| C30 | Additive developer test (recommended, not gating): an in-file `#[cfg(test)]` reference copy of the **old** whole-text algorithm (with 65,536 lines, no listener cap), compared with the streamed check on the proptest generator restricted to ≤ 64 matches. This removes the tautology of test 32's proptest. Plus the `#[ignore]` parse-time bench of a 65,536-line table required by §4.5.1, with its number in the walkthrough | `owner.rs` tests | developer test, walkthrough |
| C31 | Peak memory of one check ≤ 8 KiB + 513 B + 64 × 8 B (no allocation that grows with the table). Stated in `Docs/LIGHTS_CRATE.md` | `owner.rs` | review |
| **Crate hygiene, invariants, migrations** ||||
| C32 | `#![forbid(unsafe_code)]` stays in `crates/lockstatus/src/lib.rs` and `main.rs`. No `unwrap`/`expect`/`panic!`/print macro in production code. Output through `write_all` only. `stderr` is written only in `main.rs` and never on the `--once`/`--alarm-frame` paths. No `std::net`, no new `"/run/soos` literal | `crates/lockstatus/src/**` | `test_lka12_*` |
| C33 | `alarm.rs` is read-only: no `.write(true)`, `.create(`, `File::create`, `fs::write`. `read_alarm_signal(` is called only in `alarm.rs`, and `write_alarm_signal(` nowhere in `crates/lockstatus/src` or `crates/lock-widget/src` | `alarm.rs` | `test_ia4_lock_adapters_never_write_the_signal` |
| C34 | The three `VIGNETTE_*` constant lines keep their exact text, once each (`tests/invariants` reads them) | `alarm.rs` | `test_ia4_vignette_constants_match_the_quickshell_snippet` |
| C35 | project-facts: "(31 crates" and "`lights` since GitHub #743" appended to that list. **No other `(N crates` phrase** anywhere in that file | `.agents/skills/dev-workflow/references/project-facts.md` | `test_ia4_project_facts_forbid_unsafe_count_matches_the_list` |
| C36 | Migrations M1 (lka12 allow-list gains `soos-intruder`), M2 (ia1b consumers gain `crates/lockstatus/Cargo.toml`) and M3 (`MAX_PROC_LINES` 4096 → 65,536, doc comment only on the over-long test), plus the comment-only arrow removal, are **justified and accepted**. M1/M2: one source of truth for `is_live` and `steps`, designated in §2.2/§2.9, with no new third-party package. M3: review finding R-1, with memory kept bounded by C27–C31, and owner-authorized. No other existing test or invariant may change. `soos-lock-widget`'s direct dependency set stays `{soos-lockstatus, smithay-client-toolkit, clap}` | `tests/invariants/**`, `crates/lights/tests/owner_tests.rs` | `git diff d639c965 -- '*tests*'` must be empty after the developer phase |
| C37 | Gates on the CI toolchain (1.98.1) as well as local 1.95. Per crate while iterating (`-p soos-lockstatus`, `-p soos-lights`, `-p soos-invariants` filtered `ia4`/`lka12`/`ia1b`/`rvi`), then the full workspace gate once. `cargo deny --locked check` stays clean | — | `./save.sh` / CI |
| C38 | Flakiness: run `lockstatus_alarm_cli_tests` 10 times in a row (tests 12, 13 and 16 use wall time; test 12 relies on a 4.5 s window over a 2 s period). Any timing failure goes back to the tester, not into a weaker test | — | walkthrough note |

### Threat review (V10–V15) — results

- **V11/V13 (planted file, slow command):** handled by A-5 and C13–C15. The read is bounded and
  never blocks (FIFO refused, `O_NONBLOCK`, ≤ 257 B). There is no daemon contact and no lock file.
- **V14 (injection into hyprlock):** the printed text is a path only (A-6), validated by C5. A
  same-user process that edits `hyprlock.conf` already controls `reload_cmd`, so it is outside
  this trust boundary.
- **Output writes:** `--alarm-frame` and `--alarm-svg` write no file at all, so there is no
  symlink-following question on outputs. `--alarm-svg` output is redirected by the user's own
  shell.
- **Privacy:** the only new output is one boolean (`alarm`) and two caller-supplied paths. There
  is no logging in `soos-lockstatus`, and nothing biometric, no credential and no timestamp is
  emitted.
- **GNOME extension:** unaffected. The key appears only with `--alarm` (C7), and the extension
  never passes it.

### Pre-existing violations found (not introduced by this change)

- P-1. Because of A-1, `--remote-view` and `--interval-ms` (`requires = "watch"`) and `--format`
  (`requires = "once"`) are accepted silently with the wrong mode today. Example:
  `--once --remote-view` exits 0. The RVI9 assertion `run(None, ["--remote-view"])` fails only
  because no mode is given. Harmless (the flag is ignored). Recommended follow-up: apply the C3
  pattern to these flags in a separate change, because exit-code changes for existing argv must
  be checked against the shipped configurations (`hyprlock-soos.conf`, the GNOME extension, the
  GUI).
- P-2. `--once --help` (and, after this PR, `--alarm-frame --help`) prints help on stdout. Under
  hyprlock it becomes label text or an invalid image path (hyprlock keeps the last frame). It is
  cosmetic and left as is.

### Clearance: CLEARED

The red contract compiles with zero warnings and fails for the right reasons. No contract test has
to change. Every constraint C1–C38 can be met under the pinned assertions, or is checked by an
invariant, by review, or by an **additive** developer test. Ambiguity #2 is resolved by C3 and C4
(explicit mode checks through the shared quiet usage-error path). Items for the coordinator:

- C9: `main.rs` must keep `WatchKeys::WithRemoteView` (an immutable invariant would otherwise
  break). The spec's "`main.rs` calls `watch_with_options` for every `--watch`" still holds through
  a `WatchKeys` → `WatchOptions` conversion.
- C23: the spec's hyprlock "Start ≤ 2 s" row is optimistic. The worst case is about 3 s (A-7).
  Fix it in the doc and in the walkthrough. E-H1 can record what is observed.
- P-1: a follow-up issue for the pre-existing clap `requires` gap on `--remote-view`,
  `--interval-ms` and `--format`.
