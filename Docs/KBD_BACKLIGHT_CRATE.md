# UPower Keyboard Backlight Crate (`soos-kbd-backlight`)

`crates/kbd-backlight` (package `soos-kbd-backlight`, library only) is the UPower keyboard
backlight client of `soos-lights` (GitHub #743 Part 5; ADR 2026-12-13 "UPower Keyboard Backlight
Fallback of soos-lights in the New soos-kbd-backlight Crate"; architect spec
`AI/architect_spec_intruder_alarm.md` Part 5; audit `AI/auditor_constraints_intruder_alarm_5.md`;
matrix ITA55, ITA56 and ITA61; walkthrough 417). While the intruder alarm flashes, `soos-lights`
blinks every white keyboard backlight that UPower exposes through this crate (the behaviour, the
record and the restore are in `Docs/LIGHTS_CRATE.md`, section 11).

## Rules

- `#![forbid(unsafe_code)]`, workspace lints (`[lints] workspace = true`),
  `publish.workspace = true`, listed in `test_business_crates_forbid_unsafe_code`.
- `[dependencies]` is exactly `thiserror` and `nix`, both `{ workspace = true }` with no extra
  feature (`nix` 0.29 gives the bounded connect as safe functions; both were already locked).
  No Tokio, no async code, no `zbus` (it is Tokio-backed in this workspace and `soos-lights` is
  Tokio-free), no `rustbus`, no `dbus` (libdbus), no `busctl` subprocess.
- `[features]` is exactly `fake-bus = []`: the scripted fake bus of the tests. Only
  `[dev-dependencies]` enable it (the crate's own integration tests through a self
  dev-dependency, and `soos-lights`'s tests); no production build contains it.
- Only `soos-lights` depends on it. Dependencies point one way:
  `soos-lights → soos-kbd-backlight → {thiserror, nix}`.
- One socket path literal: the pinned system bus `/run/dbus/system_bus_socket`
  (`SYSTEM_BUS_SOCKET`). No `DBUS_SYSTEM_BUS_ADDRESS` or other environment read, no `/sys` or
  `/dev` path. In `soos-lights`, only `cli.rs` (the service) and `probe.rs` (`probe kbd-list`,
  `probe kbd-flash`) set `bus_socket: Some(SYSTEM_BUS_SOCKET)`; `probe list` and `probe flash`
  keep the keyboard path disabled.
- Nothing logs or prints. `KbdError` carries no payload: a bus error name or message never
  leaves the crate.

## UPower facts (UPower 1.91.3, read on the owner's host)

- Interface `org.freedesktop.UPower.KbdBacklight`: `GetMaxBrightness() -> i`,
  `GetBrightness() -> i`, `SetBrightness(i)`; signals `BrightnessChanged(i)` and
  `BrightnessChangedWithSource(i, s)` (never subscribed).
- `EnumerateKbdBacklights() -> ao` on `/org/freedesktop/UPower` (interface
  `org.freedesktop.UPower`) lists the objects `/org/freedesktop/UPower/KbdBacklight/<led name>`.
  An older UPower answers `UnknownMethod`; the client then uses the legacy object
  `/org/freedesktop/UPower/KbdBacklight` when its `GetMaxBrightness` answers. On the owner's
  host the answer is an empty `ao` (the Legion keyboard is RGB, driven by OpenRGB).
- No polkit action exists for the keyboard backlight (the installed policy declares only
  `org.freedesktop.UPower.enable-charging-limit`): any local caller the bus policy admits may set
  the level (threat K1). An `AccessDenied` from another build maps to `Denied`, which the driver
  treats fail-safe (nothing changed, one WARN).
- Bus policy: only root may own `org.freedesktop.UPower`; the default context may send to the
  `KbdBacklight` interface. The default system bus policy also lets **any local uid send unicast
  signals** to our connection, up to the bus `max_message_size` (threat K11).

## API

| Item | Role |
|---|---|
| `KbdBus` | The seam `soos-lights` drives: `backlights()`, `max_brightness(p)`, `brightness(p)`, `set_brightness(p, level)`. |
| `UPowerKbd::connect(socket, uid, budget)` | One connection: bounded connect, SASL `EXTERNAL`, `Hello`, all within `min(CONNECT_TIMEOUT_MS, budget)`. |
| `UPowerKbd::set_deadline(until)` | Caps every later call at `min(CALL_TIMEOUT_MS, until - now)` (the start and restore deadlines of `soos-lights`). |
| `BacklightPath` | A validated object path: `KBD_PATH_PREFIX` itself or `KBD_PATH_PREFIX/<[A-Za-z0-9_]+>`, at most 255 bytes; `suffix()` is the LED name element (printed by `probe kbd-list` only). |
| `KbdError` | `BusUnavailable`, `Auth`, `Timeout`, `ServiceUnavailable`, `NoSuchObject`, `Denied`, `Failed`, `Protocol`, `Closed`. |
| `wire` | `encode_call`, `next_serial`, `read_reply` (generic over `Read`), `write_all_until`. |
| `fake_bus` (feature `fake-bus`) | `FakeBus::with(dir, FakeUpower)`: a scripted bus at `dir/bus` for the tests. |

## The D-Bus subset

- **SASL.** One NUL byte, `AUTH EXTERNAL <hex of the ASCII decimal uid>` (uid 1000 →
  `31303030`), then only `OK <32 hex>\r\n` is accepted, read byte by byte under the connect
  deadline, at most 512 bytes CRLF included; anything else (a bare `\n`, an end of stream in a
  line, `REJECTED`, `ERROR`) is `Auth`, with no `BEGIN` sent. Then `BEGIN`. Never
  `NEGOTIATE_UNIX_FD`, never another mechanism.
- **Calls.** Exactly five members: `Hello`, `EnumerateKbdBacklights`, `GetMaxBrightness`,
  `GetBrightness`, `SetBrightness`. Little-endian, flags `NO_AUTO_START` (soos never starts
  `upowerd` by bus activation), serials from 1 that wrap to 1 and are never 0, header fields
  `PATH`, `INTERFACE`, `MEMBER`, `DESTINATION` and `SIGNATURE` only with a body, each 8-aligned.
  `SetBrightness` outside `0..=MAX_LEVEL` is `Protocol` with nothing sent. No `AddMatch`.
- **Reader.** Every message is classified from its 16-byte fixed header alone. Anything other
  than `METHOD_RETURN` or `ERROR` (a signal, a call to us, an unknown type) is discarded whole by
  streaming through one 4 KiB stack buffer, unparsed, and counted against
  `MAX_SKIPPED_BYTES` (1 MiB per call; over it the call is `Protocol`, decided before reading on).
  Replies are parsed under their bounds: version 1, a field array of at most 4 KiB read into a
  stack buffer, known fields type-checked, `UNIX_FDS` refused, an unknown field skipped only with
  one basic-type signature, strings and paths at most 255 bytes, NUL-terminated, valid UTF-8.
  A reply with another serial is a stray reply, discarded and counted. The matched reply is the
  only message kept in memory, at most `MAX_MESSAGE_BYTES` (64 KiB, refused before its body is
  read); its signature must be exactly `i`, `s`, `ao` (at most 8 object paths) or none, and the
  body must be consumed exactly.
- **Errors.** `ServiceUnknown`, `NameHasNoOwner` → `ServiceUnavailable`; `UnknownObject`,
  `UnknownMethod`, `UnknownInterface` → `NoSuchObject`; `AccessDenied`, `AuthFailed`,
  `InteractiveAuthorizationRequired` → `Denied`; any other name → `Failed`.
- **Values.** `GetMaxBrightness` in `1..=65535` and `GetBrightness` in `0..=65535`, else
  `Protocol`.

## Bounds and deadlines

| Item | Bound |
|---|---|
| Connect, SASL and `Hello` together | `min(CONNECT_TIMEOUT_MS, budget)` (500 ms) |
| The connect itself | `socket(AF_UNIX, SOCK_STREAM, SOCK_CLOEXEC)`, `SO_SNDTIMEO` set to the remaining budget rounded up to at least 1 µs (a zero `timeval` means "no timeout" to Linux), then the single `connect`: a full listen backlog waits at most that long. `EAGAIN`, `EINPROGRESS`, `ETIMEDOUT` → `Timeout`; `EINTR` → retried on a fresh socket while time remains; any other errno → `BusUnavailable`. `UnixStream::connect` (no timeout) is never used. |
| One call | `min(now + CALL_TIMEOUT_MS, set_deadline)` (500 ms), absolute: the write, every skipped message and the reply |
| Every read and write | the read or write timeout set to the time left before the absolute deadline before each syscall; a zero remainder is `Timeout` with no syscall; an interrupted read or write is retried with a recomputed remainder |
| Matched reply / header fields / skipped bytes per call | 64 KiB / 4 KiB / 1 MiB |
| SASL line / names / paths | 512 B / 255 B / 8 paths |

A `Timeout`, `Protocol` or `Closed` leaves the connection unusable: every later call returns
`Closed` at once with no I/O, and the caller reconnects. An error reply keeps the stream in sync.

## Fake bus (feature `fake-bus`)

`FakeBus::with(dir, FakeUpower)` binds a `UnixListener` at `dir/bus` (the only listener of the
crate), accepts any `AUTH EXTERNAL`, answers `Hello`, and serves a script: UPower present or not
(`ServiceUnknown`), the enumeration (`Supported` or `UnknownMethod`), backlights
`(suffix, max, level)`, delays per member or per backlight, injected error names per call number
(1-based, counted per member across connections; a failed `SetBrightness` changes nothing) or per
backlight, `level_after_set`, unsolicited signals before a reply, garbage or a close after N calls.
It records every call (`at`, connection, member, path, argument, and whether a watched file
existed) and counts connections. It receives with blocking reads and timestamps a call as soon as
it is read; the scripted delays apply before every answer, error answers included; its sleeps are
20 ms slices that check the stop flag, so dropping it never waits for a delay. Tests never pass
`SYSTEM_BUS_SOCKET` to a client: every socket lives in a temporary directory.

## Threat model

| # | Threat | Handling |
|---|---|---|
| K1 | Any local process can already set the keyboard level through UPower (no polkit action) | Accepted: a property of UPower; soos adds nothing |
| K3 | A bus peer impersonating UPower | Only root may own `org.freedesktop.UPower`; the bus forwards only requested replies; values are bounded and clamped by `soos-lights`; the worst case is a wrong level, restored by the record |
| K4 | Hostile or broken bus data, a stalled `upowerd` or bus | Bounded reader (sizes checked before any allocation, property-tested), bounded connect (`SO_SNDTIMEO`), absolute deadlines on every read and write, `NO_AUTO_START`, no fd passing; a failure drops one backlight, never the OpenRGB drivers |
| K11 | A cross-uid signal flood (the default policy lets any uid send us signals) | Unsolicited messages are streamed without allocation, bounded by the call deadline and 1 MiB; the worst case is a timed-out call: the blink may skip steps, and a flooded restore leaves the entry in the record for the replay (seven-day bound). Accepted because of K1 |
