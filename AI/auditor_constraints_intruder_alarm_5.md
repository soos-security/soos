## Audit Constraints — Issue #743, Part 5 (UPower keyboard backlight fallback)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` "Part 5 — UPower keyboard backlight
fallback", revision 3 (§5.0–§5.15, plan evaluation APPROVED, owner ruling QK1 of 2026-12-13).
Scope: the new crate `soos-kbd-backlight` and the `soos-lights` side (decision, driver, record,
restore, replay, probes, CLI flag, `lights.toml` table, NixOS option).

Red contract: commit `29a29f54`. Checked on 2026-12-13 in the worktree `soos-upower` with
`nix develop --command cargo test --locked -p <crate> --all-features --no-fail-fast`
(`CARGO_TARGET_DIR` shared with the main checkout). Zero warnings. It compiles and fails on its
assertions:
- `soos-kbd-backlight` `tests/it`: 69 failing, 6 passing. The passing ones pass vacuously on the
  stubs: the two "never panic" properties, `truncated`/`inflated` → `Err`, EOF → `Closed` and the
  path refusals. They become real guards once the reader exists.
- `soos-lights` `kbd_tests`: 72 failing, 6 passing. The passing ones are vacuous too: the
  no-connection guards of `off`/`None`, `kbd-flash` argument errors (today an unknown subcommand
  already gives 78), the binary refusals, and a file without the table.
- Migrated suites fail only because `--keyboard-backlight` is still an unknown flag (78): 1 test
  in `cli_tests`, 1 in `developer_tests`, 4 in `probe_tests`, 1 in `review_tests`. Every other
  pre-existing `soos-lights` suite is green.
- `soos-invariants` filter `kbd`: 5 failing (connect site, five members, pinned socket in
  `cli.rs`/`probe.rs`, NixOS option, docs), 6 passing (manifest, dependency set, listener gate,
  forbid list, the reverse-dependency rule, the socket literal).
- `Cargo.lock` gains only the two workspace member edges. No third-party package is added
  (`nix` 0.29, `thiserror` 2 and `proptest` 1 are already locked). `cargo-deny` is not available
  in the dev shell, so CI runs the deny check.

Nothing in this audit ran against the real system bus, and nothing played sound. Every socket
was in a temporary directory.

### Facts verified for this audit

- A-1. nix 0.29: `sys::socket::sockopt::SendTimeout` is available under the `socket` feature,
  and `sys::time::TimeVal` is not feature-gated. `socket()` returns an `OwnedFd`.
  `setsockopt(&fd, SendTimeout, &tv)` and `connect(fd.as_raw_fd(), &UnixAddr)` are safe
  functions. `UnixStream::from(OwnedFd)` is safe. The bounded connect therefore needs no
  `unsafe`, and `#![forbid(unsafe_code)]` holds with the workspace `nix` features
  (`socket`, `fs`, `user`) unchanged.
- A-2. A `SO_SNDTIMEO`/`SO_RCVTIMEO` of `{0, 0}` means *no timeout* in Linux. `std`'s
  `set_read_timeout(Some(Duration::ZERO))` returns `InvalidInput`. A `TimeVal` built by
  truncating a sub-microsecond remainder is therefore an **unbounded** connect (constraint 8).
- A-3. Linux `unix_stream_connect` with a full backlog sleeps at most `SO_SNDTIMEO`, then
  retries once with a zero timeout and returns `EAGAIN`. A signal interrupts it with `EINTR`.
  Socket calls with a timeout are not restarted after a handler, even with `SA_RESTART`
  (signal(7)). `signal_hook::flag` (SIGTERM/SIGINT) can therefore produce `EINTR` on the connect
  and `Interrupted` on reads and writes.
- A-4. The system bus default policy allows any uid to send **signals** to our unique name. It
  denies method calls and unrequested replies (`send_requested_reply`). `dbus-daemon` and
  `dbus-broker` validate every message they forward. The hostile-header cases of K4 are
  therefore defence in depth. The real cross-uid input is well-formed signals of up to the bus
  `max_message_size`. An attacker can learn the unique names of our new connections from
  `NameOwnerChanged`, and so can aim a signal at a restore connection. This is accepted under
  K11/K1: the record keeps the entry and the idle-tick replay retries.
- A-5. The existing OpenRGB driver (`driver.rs::drive_once`) sleeps to the end of the step in one
  call, up to 750 ms, although `STOP_POLL_MS` is 100. It stays within `DRIVER_JOIN_MS`, so this
  is not a violation, but the keyboard driver must not copy it (§5.4 promises ≤ 100 ms + one
  call; constraint 18).
- A-6. `FakeClock` (`kbd_tests.rs`) keys a late wake by the **exact** deadline value passed to
  `sleep_until_ms`. A driver that sleeps in `min(boundary, now + STOP_POLL_MS)` slices still
  passes `150` as the last slice's deadline, so chunked sleeps are compatible. A driver that
  never passes the boundary value itself (for example only `now + 100`) breaks
  `test_ita58_l3_late_wake_skips_to_the_current_step`.
- A-7. Worked through on the real clock with a correct implementation:
  `test_ita58_l4_slow_writes_switch_strobe_to_pulse` gives 8 writes in the 2–6 s window
  (2200, 2550, 3000, 3500, 4000, 4500, 5000, 5500 ms). A slow strobe that never switched gives
  6. The threshold ≥ 7 has a margin of one on each side.
  `test_ita58_l5_stalled_backlight_never_delays_another` needs the transition at origin + 750 ms
  to land within 1600 ms of `start()` returning; with `DRIVER_START_LEAD_MS` = 25 the margin
  is about 800 ms.
- A-8. `test_ita58_l5_stop_checked_before_reconnect_and_retry` passes only if the fake bus
  applies the scripted `SetBrightness` delay **before the injected error reply too**. Without
  that, the error arrives at about 450 ms, before the stop (about 550 ms), and the driver
  rightly reconnects. This is the FakeBus `errors`-map ambiguity; ruled in constraint 13.
- A-9. `prop_ita55_k2_paths_replies_round_trip` can generate duplicate names, and expects them
  back verbatim. The wire reader must not deduplicate or refuse duplicates; the deduplication
  belongs to `soos-lights` (constraint 21).

### Rulings on the tester's resolved ambiguities

| # | Ambiguity | Ruling |
|---|---|---|
| T1 | Wire API names (`wire::{Call, Expect, Body, encode_call, read_reply, next_serial}`, `pub mod wire`) | Accepted. The generic `read_reply<R: Read>` is the right seam for the counting reader. The production client wraps the stream in a deadline reader (constraint 7) and never calls `read_reply` on a raw stream without a timeout. |
| T2 | `write_all_until(&UnixStream, &[u8], Instant)` | Accepted. It is the only write path of the crate (constraint 7). |
| T3 | SASL edge cases (`LongLine` 513 B, `NoCrlfThenClose`, `Silent`, budget) | Accepted. `OK <guid>\n` followed by a close must be `Auth`, not `Closed`: decide `Auth` on a bare `\n` and on EOF in the middle of a line (constraint 9). |
| T4 | Real-time gap ≥ 95 ms (`test_ita58_l3_writes_at_least_100_ms_apart`) | Accepted with constraints 13 and 18. The 5 ms tolerance absorbs the millisecond truncation of `SystemClock::now_ms` and the read latency of the fake. It holds only if the fake receives with blocking reads and timestamps at once, and if the driver measures the gap on the injected clock immediately before the write. |
| T5 | Slow-EC window ≥ 7 writes in 2–6 s | Accepted (A-7): deterministic for any implementation that follows §5.4. 350 ms against 100 ms and 30 ms against 100 ms leave ≥ 3× margins on the slow/fast decision. |
| T6 | Log index format `"<fixed text> <index>"` | Accepted. It matches the existing lights log lines. The index is a `usize` below `MAX_BACKLIGHTS`, so `"… 0"` substring matches cannot collide (constraint 25). |
| T7 | FakeBus `errors` map: 1-based, counted per member across every connection; a failed `SetBrightness` changes nothing | Accepted, with one addition required by A-8: the scripted delays apply before **every** answer, error answers included (constraint 13). |

Determinism gate: the developer runs `kbd_tests` and `tests/it` **10 times** each, in full and
not filtered, so other tests load the machine. Every run must pass. A single failure of a
real-time test is a production or fake-bus bug, never a reason to change a bound.

## Audit Constraints — Issue #743, Part 5

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| 1 | **Classification from the fixed header only.** Read the 16 bytes into a stack array. Endianness byte `l` or `B`, else `Protocol`. Read body length (4..8) and field-array length (12..16) in that endianness, and compute `total = 16 + pad8(fields) + body` in `u64` with `checked_*` (i686). For any type other than 2 and 3: if `skipped + total > MAX_SKIPPED_BYTES`, return `Protocol` **before reading on**. Otherwise discard `total − 16` bytes through one `[u8; DISCARD_BUFFER_BYTES]` stack buffer and add `total` to `skipped`. Never look at the version, flags, serial or fields of these messages. | `kbd-backlight/src/wire.rs::read_reply` | K4 skip-cap, oversized-single, near-`u32::MAX`, hostile-header tests; `Counting::max_request` |
| 2 | **Replies only are parsed.** Version 1, else `Protocol`. A field array over `MAX_HEADER_FIELDS_BYTES` is `Protocol` before any read or allocation. Read the fields into a buffer of at most 4096 bytes. `REPLY_SERIAL` (`u`) is mandatory, and an `ERROR` also needs `ERROR_NAME` (`s`); either missing is `Protocol`. Known codes are type-checked (`PATH` `o`, `INTERFACE`/`MEMBER`/`ERROR_NAME`/`DESTINATION`/`SENDER` `s`, `REPLY_SERIAL` `u`, `SIGNATURE` `g`). `UNIX_FDS` is `Protocol`. An unknown code is skipped only when its variant signature is exactly one basic type character (`y b n q i u x t d h s o g`; `s`/`o`/`g` bounded as in constraint 4), else `Protocol`. | `wire.rs` | K2 field, signature, `UNIX_FDS`, unknown-field and version tests |
| 3 | **Matching.** With `REPLY_SERIAL == serial`: `total > MAX_MESSAGE_BYTES` is `Protocol` before the body is read. The body buffer is allocated only after that check and never above `MAX_MESSAGE_BYTES`. The `SIGNATURE` must equal the expected one exactly: `i`, `s`, `ao`, or absent/empty with `body == 0` for `Empty`. The body must be consumed exactly, and trailing bytes are `Protocol`. An `ERROR` maps by name, and its body is discarded unparsed. With another serial, the rest is discarded by streaming and the whole `total` is counted against `MAX_SKIPPED_BYTES`. | `wire.rs::read_reply` | K2, K4 stray, matched-over-64-KiB tests |
| 4 | **Bounded parsing, no panic.** Use `get()` / `checked_*` for every offset. Alignment is relative to the message start, with the field array at 16 and the body at the padded header end. Strings and paths: length at most `MAX_NAME_BYTES`, a NUL at exactly `len`, no interior NUL, valid UTF-8. `ao`: array length at most the remaining body; at the 9th element return `Protocol` without growing further; each element passes the D-Bus object-path syntax (the client then applies `BacklightPath::parse` to the whole list, all or nothing). No `with_capacity`, `vec![0; n]` or `resize` sized from a peer length before its cap check. | `wire.rs` | K2 properties (they pass vacuously today; they must pass on the implementation); review grep `with_capacity\|resize\|vec!\[` in `crates/kbd-backlight/src` |
| 5 | **Error mapping** exactly as in §5.2 (exact string compare). The error name and message text never leave the crate. `KbdError` stays payload-free, `Copy`. | `wire.rs` | `test_ita55_k2_error_names_map_to_their_variant` |
| 6 | **Encoding.** Exactly the five calls of §5.2, flags `0x02` (`NO_AUTO_START`) on every call, serial from 1 that wraps to 1 and is never 0, field order `PATH, INTERFACE, MEMBER, DESTINATION[, SIGNATURE]`, 8-aligned fields, padding to 8, then the body. `SetBrightness` outside `0..=MAX_LEVEL` is `Protocol` with nothing encoded or sent. No `AddMatch` or any other bus method. | `wire.rs::encode_call`, `next_serial` | K1; invariant `test_ita56_kbd_external_auth_and_five_members_only` |
| 7 | **Deadlines on every read and write.** A deadline reader (production) recomputes `remaining = until − now` before each `read`. When it is zero, return `Timeout` without a syscall. Otherwise call `set_read_timeout(Some(remaining))`, never `ZERO`. `WouldBlock`/`TimedOut` → `Timeout`. `Interrupted` → loop with a recomputed remainder. `Ok(0)` → `Closed`. Any other error → `Closed`. `write_all_until` loops over partial writes with `set_write_timeout(remaining)` before each write; zero remaining → `Timeout` with nothing written; `Ok(0)`, `EPIPE` and `ECONNRESET` → `Closed`. The per-call deadline is `min(now + CALL_TIMEOUT_MS, set_deadline)`, absolute, and covers the write, every skipped message and the reply. | `wire.rs::write_all_until`, `client.rs` | K4 silent, trickle, passed-deadline, blocked-write, write-within, `set_deadline` tests |
| 8 | **Bounded connect.** `socket(AF_UNIX, SOCK_STREAM, SOCK_CLOEXEC)`, then `setsockopt(SendTimeout, tv)` where `tv` is the remaining connect budget **rounded up to at least 1 µs** (A-2), then the single `connect` call. Errno map: `EAGAIN`/`EINPROGRESS`/`ETIMEDOUT` → `Timeout`; `EINTR` → retry while time remains, else `Timeout`; `ENOENT`, `ECONNREFUSED` and every other errno (including a `UnixAddr::new` failure) → `BusUnavailable`. Then `UnixStream::from(OwnedFd)`. No `UnixStream::connect` anywhere. No identifier ending in `connect(` other than that call in non-test sources (the invariant matches the text `connect(`; `reconnect` helpers belong in `soos-lights`). | `client.rs::UPowerKbd::connect` | `test_ita56_k4_full_backlog_connect_times_out`, missing/refused socket tests; invariant `test_ita56_kbd_only_connect_site_sets_send_timeout_first` |
| 9 | **SASL.** Send NUL, then `AUTH EXTERNAL <hex of the ASCII decimal uid>\r\n`. Read the answer byte by byte under the connect deadline, at most `MAX_SASL_LINE_BYTES` including CRLF. These are all `Auth`, with no `BEGIN` sent: a `\n` not preceded by `\r`, EOF in a line, more than 512 bytes, any line other than `OK ` + exactly 32 hex digits. Then send `BEGIN\r\n` and `Hello` (serial 1) under the same deadline `min(CONNECT_TIMEOUT_MS, budget)`. The `Hello` reply (`s`, at most 255 bytes) is discarded, not logged. Never `NEGOTIATE_UNIX_FD` or another mechanism. | `sasl.rs`, `client.rs::connect` | K3 (all seven tests); invariant (EXTERNAL only) |
| 10 | **Poisoning.** After `Timeout`, `Protocol` or `Closed`, the connection is unusable: every later call returns `Closed` at once with no I/O. Error replies (`ServiceUnavailable`, `NoSuchObject`, `Denied`, `Failed`) leave the stream in sync and usable. | `client.rs` | `test_ita56_k4_silent_reply_times_out_then_closed`, garbage/close/skip-cap tests |
| 11 | **Values and enumeration.** `GetMaxBrightness` must be in `1..=MAX_LEVEL` and `GetBrightness` in `0..=MAX_LEVEL`, else `Protocol`. `backlights()`: an empty `ao` is empty with no legacy call. On `NoSuchObject` (UnknownMethod) the legacy `GetMaxBrightness` answer gives `[legacy]`, and its `NoSuchObject` gives `[]`; any other error propagates. An invalid path refuses the whole list (`Protocol`). | `client.rs` | K5 |
| 12 | **Crate hygiene.** `#![forbid(unsafe_code)]`. `[dependencies]` is exactly `thiserror` and `nix`, both `{ workspace = true }`, with no extra feature. `[features]` is exactly `fake-bus = []`. One socket literal, `/run/dbus/system_bus_socket`, in `lib.rs`. No environment read, no `/sys/` or `/dev/`. `UnixListener` only in the feature-gated `fake_bus.rs`. Workspace lints apply to `fake_bus.rs` too (no `unwrap`/`expect`; a poisoned mutex is handled). | `crates/kbd-backlight` | `kbd_backlight_contract.rs` (11 tests) |
| 13 | **Fake bus semantics** (`src/fake_bus.rs`). Bind only `dir/bus`. Receive with **blocking reads** (no sleep-polling) and take `CallRecord.at` immediately after the full message is read, before any scripted delay or contended work. Scripted delays (`delays_ms`, `path_delays_ms`) apply before **every** answer, error answers included (A-8). `errors` is counted 1-based per member across connections at read time. A failed `SetBrightness` changes nothing. With `present: false`, `Hello` answers and UPower calls get `ServiceUnknown`. Parse client input with bounds (it is lint-checked source). `Drop` returns in bounded time: raise a stop flag, wake or poll the accept, and keep sleeps in slices of 20 ms or less that check the flag (or detach the connection threads); never block on a thread sleeping a 2–3 s scripted delay. | `kbd-backlight/src/fake_bus.rs` | L3–L9 behaviour; the 10× determinism gate |
| 14 | **The fake never reaches production.** No non-test source of `soos-lights` names `fake_bus`. Only `[dev-dependencies]` enables `fake-bus`. Production code paths take the socket from `KbdOptions.bus_socket`, which only `cli.rs` and `probe.rs` (`kbd-list`, `kbd-flash`) set to `SYSTEM_BUS_SOCKET`. `probe flash` and `probe list` keep `bus_socket: None`. | `crates/lights/src` | `grep -rn fake_bus crates/lights/src` empty; invariant `test_ita61_kbd_lights_assigns_the_pinned_socket_in_cli_and_probe_only` |
| 15 | **Loop wiring.** The keyboard start is attempted once per live period. It must not depend on the OpenRGB branch: blocked, waiting for `next_activation`, failed this tick, or succeeded. Do not let the existing `continue` skip it. The verdict comes from `active.openrgb.drives_laptop()` after the OpenRGB attempt of the same tick. Hand-over: on each live tick with `kbd` running, mode `Auto` and `openrgb` driving a laptop, deactivate the keyboard and log one INFO. The "tried" flag stays set, so the keyboard does not restart in that live period. The flag resets on live → not-live. Never run the keyboard replay while a keyboard activation exists. | `lights/src/lifecycle.rs::run_loop` | L7 (`handover`, type 5, unreachable, skipped laptop), L8 (one INFO, no retry), L12 |
| 16 | **Every end path restores.** On stop, on expiry and on hand-over, call `request_stop` on both activations first, then the OpenRGB `deactivate`, then the keyboard `deactivate`. `run()`'s panic path must see the keyboard activation too: keep it outside the `catch_unwind` closure, as `active` is today, and restore each activation in its own `catch_unwind`. Exit codes are unchanged. | `lifecycle.rs::run`, `run_loop` | L6 loop-stop, L12 staleness, `test_ita57_l1_activation_request_stop_stops_the_drivers` |
| 17 | **`Drop for KbdActivation`** raises the stop flag of every driver (defence in depth: a dropped activation never keeps blinking). No blocking I/O in `Drop`; the restore stays in `deactivate`. | `lights/src/kbd.rs` | Review |
| 18 | **Driver timing.** Every wait goes through the injected `Clock::sleep_until_ms`, never `thread::sleep`. The target is `min(next_event, now + STOP_POLL_MS)`, where `next_event` is the exact step boundary or gap end (A-6). Check the stop flag after every sleep and before every call, reconnect and retry. Measure the write gap on the injected clock from `now_ms()` read immediately before the write. Allowing the next start at `last + KBD_MIN_WRITE_GAP_MS + 1` is recommended (`SystemClock` truncates to ms; still within "≥ 100 ms"). Write on transitions only; a late wake goes to the current step with no catch-up. Steady: one write of max, then stop-poll sleeps only. Slow-call measurement uses `Instant` around `set_brightness` only. Downgrade only while strobing, once, with one INFO and the index, keeping the same origin. | `kbd.rs::run_kbd_driver` | L3 (5 tests), L4 (3), L5 stop-before-retry; 10× gate |
| 19 | **Driver errors.** A call error or timeout gets one reconnect and one retry of the then-current level (the retry respects the gap). A second failure → `Dropped` (one INFO + index). `Denied` → `Denied` outcome with one WARN + index and no retry. The driver never writes the record, and never writes outside `0..=spec.max`. | `kbd.rs::run_kbd_driver` | L5 (6 tests) |
| 20 | **Thread and connection bound.** At most `MAX_BACKLIGHTS` driver threads, each with its own `UPowerKbd`. At most 16 threads and connections during a restore. Start, replay, probe listing and hand-over run on the calling thread. No thread is spawned per retry or per tick. A driver thread panic is contained: its `JoinHandle` error is ignored and its backlight is still restored. | `kbd.rs::KbdActivation` | L6 panicking driver; review |
| 21 | **Start.** The whole start runs under `KBD_START_DEADLINE_MS`: connect budget `min(CONNECT_TIMEOUT_MS, remaining)`, and `set_deadline(start + 2000)` on every call. A repeated path in the listing is skipped (keep the first; the wire reader returns it verbatim, A-9). A backlight not captured by the deadline is skipped with an INFO. Every bus failure at start (`BusUnavailable`, `Timeout`, `Auth`, `ServiceUnavailable`, `Protocol`, `Closed`) gives exactly one INFO `upower unavailable` per live period. Zero handled backlights → INFO `no keyboard backlight`, no record. `state_dir` `None` or unusable → WARN `…record not written: not blinked`, no write. Carry follows §5.5 exactly. Unhandled old entries are kept only when the old record parsed and is within `KBD_RECORD_MAX_AGE_S` (constraint 23). If the merged entries would exceed `MAX_BACKLIGHTS`, write no record and do not blink (WARN record not written; the old file stays). A refused or unparsable old record is never used for the carry. The record is durable (constraint 24) **before** any driver thread exists. | `kbd.rs::KbdActivation::start` | L3 durable-before-write, L8 start bound, L9 carry, unlisted, state-dir tests |
| 22 | **Restore.** One fresh connection per backlight, with `set_deadline(restore_start + KBD_RESTORE_DEADLINE_MS)`. Wait for that backlight's driver to end, and never write while it may still be inside a call. Then read; if equal, there is nothing to write; else set the captured level (clamped to `0..=max`) and read back, with one retry and then WARN `restore unverified` + index. `Denied` keeps the entry with one WARN. Exactly one thread updates `lights-kbd.json`, after all restore threads end or the deadline passes: restored entries are removed and the file is deleted when empty. `deactivate` returns within `DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS` plus scheduling slack. | `kbd.rs::KbdActivation::deactivate` | L6 (5 tests), L9 denied at restore, L5 dropped-still-restored |
| 23 | **Replay.** It runs only when `bus_socket` is `Some` **and** `read_kbd_record` returned a record, so the file is checked before any connect and `off` without a record opens zero connections. One connection under `KBD_START_DEADLINE_MS`. Follow the §5.5 table exactly. The age comes from `written_unix_ms` against `now_unix_ms`. A record dated more than `KBD_RECORD_MAX_AGE_S` in the future is also dropped with WARN, so a forged future date cannot pin an entry forever. A refused file (symlink, mode, owner, oversize, unparsable) is never followed or trusted: WARN, and only the name may be unlinked. The `Denied` WARN is logged once per service run (`KbdReplayState`). | `kbd.rs::recover_kbd_record`, `lifecycle.rs` back-off | L9 replay table (8 tests), symlink, L7 `off` with/without record, L10 |
| 24 | **File I/O reuses the Part 3b helpers.** Add `write_bytes_file` / `read_bytes_file` to `record.rs`, and make the existing `RestoreRecord` functions call them with no behaviour change (the Part 3/3b suites stay green unmodified). Write: `plain_name`, `check_owned_dir`, a temp file created `O_EXCL \| O_NOFOLLOW \| O_CLOEXEC` with mode 0600 at creation, `write_all`, `sync_all`, `rename`, directory sync, temp removed on any error. Read: `O_NOFOLLOW \| O_NONBLOCK \| O_CLOEXEC`, `fstat` regular / owner `uid` / `mode & 0o077 == 0` / `len ≤ max`, `take(max + 1)`, and the length checked again after the read (`TooLarge`). The directory is created through the existing `ensure_state_dir`. `parse_kbd_record`: size first, then `serde_json` with `deny_unknown_fields`, then every §5.5 bound. `encode_kbd_record` applies the same bounds. | `record.rs`, `kbd_record.rs` | L9 record format/bounds/0600/link/mode/owner tests; `record_tests`, `base_copy_tests` unchanged |
| 25 | **Logs.** Only the `pub const` texts of `kbd.rs`, optionally followed by `" {index}"` (`usize`). Never a path, LED name, level, maximum, uid, bus error name or text. `probe kbd-list` prints the LED suffix to **stdout** only, and only after `BacklightPath` validation (`[A-Za-z0-9_]`: no terminal escapes). | `kbd.rs`, `probe.rs` | L5–L9 log assertions; the invariant log-keyword audit; review |
| 26 | **CLI and probes.** `--keyboard-backlight` is parsed in `parse_run_flags`: a missing, bad (case-sensitive) or duplicate value gives 78. Every probe subcommand accepts it (the migrated probe tests depend on it). `kbd-flash` checks its arguments (`--kbd` present and numeric, `--seconds` in `1..=600`, `--pattern` valid) **and** the record (any file at the record name, even a refused one, refuses with 78 and the fixed WARN) **before** `UPowerKbd::connect`. It also takes the instance lock, sets the signal flags, restores on every path including a panic (`catch_unwind`), and refuses an index ≥ N with 78 and nothing written. | `cli.rs`, `probe.rs`, `kbd.rs::flash_one` | L2 CLI tests, L11 binary tests, migrated `cli/developer/probe/review` tests |
| 27 | **`lights.toml`.** `[keyboard_backlight]` is a serde struct with `deny_unknown_fields`. Values are lowercase strings matched exactly. A non-table value or an unknown key → `Malformed`; a bad value → `BadValue` (both 78). A file without the table is unchanged in meaning. | `overrides.rs::parse_overrides` | L2 TOML tests; `overrides_tests` unchanged |
| 28 | **NixOS.** `services.soos.lights.keyboardBacklight` is `lib.types.enum [ "auto" "on" "off" ]`, default `"auto"`. `--keyboard-backlight <v>` is appended to `ExecStart` only when the value is not `"auto"`. No other interpolation is added, and the unit hardening and `packaging/soos-lights.service` are unchanged. | `nix/module.nix` | Invariant `test_ita61_kbd_nix_option_and_unchanged_unit` |
| 29 | **Supply chain.** No new third-party package (`Cargo.lock` diff = workspace member edges only). `proptest = "1"` resolves to the locked version. The self dev-dependency follows the `soos-locate` precedent. CI `cargo deny --locked check` must pass; add no `skip` entry. `soos-lights` stays Tokio-free (`test_lights_dependency_set_is_exact`). | Manifests, `Cargo.lock` | Invariants; CI deny job |
| 30 | **Tests never touch the real bus.** No test passes `SYSTEM_BUS_SOCKET` or `/run/dbus/system_bus_socket` to a client. No binary test runs `probe kbd-list`, or `kbd-flash` with valid arguments. Binary service runs keep `--keyboard-backlight off` with a temporary `XDG_STATE_HOME`. The developer adds no test that breaks these rules. Owner rule: nothing run on this host may play sound, and the keyboard path plays none. | All test files | `grep -rn "system_bus_socket\|SYSTEM_BUS_SOCKET" crates/*/tests tests/` (invariant fixtures excepted); review |
| 31 | **No test change.** Every constraint above is satisfiable with the contract of `29a29f54` as written. None of its 78 + 75 + 11 tests may be modified, weakened or deleted. A real-time test that fails is fixed in production code or in the fake bus. | Phase 4 | Diff review of `tests/` |

### Pre-existing violations found (not introduced by this change)

- A-5: `driver.rs::drive_once` sleeps a whole step (up to 750 ms) in one call, against the
  `STOP_POLL_MS` (100) wording. It is bounded by `DRIVER_JOIN_MS` (1000), so there is no safety
  impact. Not to be fixed here and not to be copied by the keyboard driver.
- None in the new stubs: the panic, `unsafe` and print greps of the auditor checklist are empty
  for `crates/kbd-backlight/src`, `crates/lights/src/kbd.rs` and
  `crates/lights/src/kbd_record.rs`.

### Residual risks (accepted by the spec, recorded)

- K11: any local uid can flood or oversize-signal our connections, which can stop the blink or
  delay a restore. The 0600 record and the idle-tick replay (7-day bound) cover it. K1 makes
  the attack pointless, because UPower `SetBrightness` is open to every local caller anyway.
- K8: a type-5 OpenRGB controller that writes the same sysfs LED would double-drive it.
  `mode = "off"` is the escape.
- Carry and replay false positive (§5.5, F13): a user who set exactly 0 or max between a crash
  and the next alarm or replay gets the pre-alarm level back.

### Clearance: CLEARED

Phase 4 may start. No test needs to change. The developer must satisfy constraints 1–31 and run
the 10× determinism gate on `kbd_tests` and `soos-kbd-backlight` `tests/it` before the full
workspace gate.
