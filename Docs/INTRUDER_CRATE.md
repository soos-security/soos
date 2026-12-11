# `soos-intruder` Crate — Intruder Alarm

## 1. Purpose

`soos-intruder` (`crates/intruder`) holds the domain logic of the intruder alarm (GitHub #743, ADR 2026-12-10
"Intruder Alarm: Local Lock-Screen Trigger of the Ring Through the New `soos-intruder` Crate", matrix ITA5 to
ITA20, architect spec `AI/architect_spec_intruder_alarm.md` Part 1b, user-facing description
`Docs/REMOTE_COMPANION.md` section "Intruder alarm (`intruder_alarm`)").

When the owner has armed the alarm, the PC rings at 100 % for 30 s at the `threshold`-th failed password on the lock
screen while the session is locked. The crate decides *when*; `soos-remote` feeds it and plays the ring through
`soos-ring`, and `soos-gui` arms and disarms it.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no Tokio, no soos dependency, no clock and no I/O outside
the state file module. Its four normal dependencies are `serde`, `serde_json`, `thiserror` and `libc` (flag
constants only: `O_NOFOLLOW`, `O_CLOEXEC`, `O_NONBLOCK`, `O_DIRECTORY`, `ELOOP`, `ENXIO`; no `libc` function is
called). Only `soos-remote` and `soos-gui` depend on it (`ia1b` invariants).

## 2. Modules

| Module | Role |
|---|---|
| `lib` | the constants of spec §1b.2 (`MIN_THRESHOLD` 1, `DEFAULT_THRESHOLD` 3, `MAX_THRESHOLD` 10, `ALARM_VOLUME_PERCENT` 100, `ALARM_DURATION_S` 30, `PARTIAL_COUNT_EXPIRY_MS` 600 000, `STATE_FILE_NAME`, `STATE_FILE_VERSION` 1, `MAX_STATE_FILE_BYTES` 256, the strobe timing) and `Threshold` (checked `1..=10`) |
| `machine` | `IntruderMachine`: the pure, total state machine of spec §1b.5 (inputs, phases, stop causes, ignore reasons) |
| `state_file` | the armed-state file `remote-intruder-alarm.json` next to `remote.toml`: `read_state`, `stamp`, `write_state`, `state_path_next_to` |
| `strobe` | `strobe_on(elapsed)`: the timing seam of the later light adapters (PR 2 and PR 3); no light code here |

## 3. The machine

`IntruderMachine::step(Input) -> Step` never panics, never allocates and does no I/O. Two clocks enter it:

- `now_us`, the wall clock (unix µs), only compared with journal times through the *floor*: a failure at or before
  the floor is `BeforeFloor` (a late or replayed line). A backward wall clock lowers the floor (clock rule); a
  lock-screen failure's own `now_us` never moves it, so a late line stays late.
- `mono_ms`, a monotonic reading (the engine's `tokio::time::Instant`, suspend excluded), only for the Q1 expiry: a
  partial count expires after exactly `PARTIAL_COUNT_EXPIRY_MS` without a new counted failure, checked before a
  failure is counted. A wall clock step never expires a count.

An armed, watching failure is judged in this order: expiry, kill switch (`Ignored(KillSwitch)`), floor
(`BeforeFloor`), lock (`NotLocked` unless logind said locked), then counting (`Counted{count}` or, at the threshold,
`Fired` with the action `StartRing`). While a ring is triggered or playing, failures are `Busy` (D3); `RingEnded` or
`RingStartFailed` re-arm (count 0, floor moved).

An observed unlock (an "unlocked" logind read after a "locked" one, or with a ring in flight) resets the count, moves
the floor and stops a ring (`StopRing(Unlocked)`). A first "unlocked" read after an unknown state only records the
observation: a failure judged right after it is `NotLocked` and raises `lock_state_not_reported()` (F7, a locker
that never sets `LockedHint`), cleared by the next "locked" read. Disarm, the kill switch (tracked in every state,
disarmed included) and a vanished session stop a ring with their own cause.

## 4. The state file

`remote-intruder-alarm.json` sits next to `remote.toml` (`state_path_next_to`). Content:
`{"v":1,"armed":<bool>,"changed_unix_ms":<u64>,"by":"pc"|"phone"}`, unknown fields refused.

- `read_state(path, uid)` opens with `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` (a FIFO planted at the path never blocks
  the caller), then checks on the open descriptor: a regular file, owned by `uid`, `mode & 0o077 == 0`, at most
  256 bytes; it reads through `take(257)` and refuses `v != 1`. Missing is `Ok(None)`; every refusal is a typed
  `StateFileError` with a fixed text (never a path, a uid or the content).
- `write_state(path, uid, armed, by, now)` refuses a parent directory that is not owned by `uid` or is group- or
  other-writable (`UnsafeDir`, nothing created), creates a uniquely named 0600 temp file with `O_EXCL | O_NOFOLLOW`,
  checks its owner and mode, writes the compact document, fsyncs, renames over the path (a symbolic link there is
  replaced, never followed) and fsyncs the directory. On any error the temp file is removed.
- Missing or unreadable means disarmed. The writers are `soos-gui` (`by: pc`) and `soos-remote` (`by: phone`, Part
  1c); the last rename wins.

## 5. Consumers

- `soos-remote` (`src/intruder.rs`): the engine that feeds the machine from the alerts live sink, the state file
  (read every second), the kill switch and logind, and that starts and stops the ring; the status route
  `GET|HEAD /api/intruder-alarm`.
- `soos-gui` (`src/intruder_switch.rs`): the "Intruder alarm" switch, which writes only the state file and never as
  root.

## 6. Tests

`crates/intruder/tests/`: `machine_tests.rs` (the transition table, the expiry, the clock rule, the kill switch, the
F7 flag and a proptest over any input sequence), `state_file_tests.rs` (round trip, refusals including a symbolic
link, a FIFO without blocking, a wrong owner, open modes, the size bound, malformed documents, a 0600 write, an unsafe
directory, no temp file left) and `strobe_tests.rs`. Run them with `cargo test --locked -p soos-intruder`.
