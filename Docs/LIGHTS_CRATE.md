# `soos-lights` Crate — Intruder Alarm Lights (OpenRGB)

> **Photosensitivity warning** (a photosensitivity risk for everyone in the room). While the
> intruder alarm flashes, `soos-lights` strobes the room lighting red with its own table
> `LIGHTS_STROBE_STEPS`: a 300 ms cycle inside a burst (3 flashes of 150 ms, 150 ms apart, the
> third ending at 750 ms, then 750 ms dark, a 1.5 s period), at most three flashes in any one second. That is at the WCAG
> 2.3.1 general limit for the commanded signal; a device whose saving base cannot be blackened
> (`color_mode` NONE or RANDOM, section 5) can still show extra visible transitions, and unlike
> the lock-screen vignette it is a large saturated-red flash that reaches everyone in the room.
> `SOOS_REDUCE_MOTION=1` (or `--reduce-motion`, or the NixOS option
> `services.soos.lights.reduceMotion`) gives a 1 Hz pulse instead; `lights.toml` can set `pulse`
> or `steady` for one device (section 6). A device whose flash mode auto-saves to its firmware is
> always held steady red (section 5, the auto-save rule). A white keyboard backlight that UPower
> exposes blinks with the same table (section 11); the keyboard light is dimmer than the RGB
> lights and the same warning covers it.

## 1. Purpose

`soos-lights` (`crates/lights`, package `soos-lights`, library plus the binary `soos-lights`) is
the third light of the intruder alarm (GitHub #743 part 3, ADR 2026-12-12 "Intruder Alarm Lights
Through OpenRGB in the New soos-lights Crate", matrix ITA36 to ITA42, architect spec
`AI/architect_spec_intruder_alarm.md` Part 3, audit `AI/auditor_constraints_intruder_alarm_3.md`;
host tuning in Part 3b: matrix ITA49 to ITA54, audit `AI/auditor_constraints_intruder_alarm_3b.md`,
walkthrough 411).

While the alarm signal `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (signal v2, written by
`soos-remote`) is live, every device of the local OpenRGB SDK server flashes red in step with the
screen vignette. When the flash ends (an unlock, a disarm, the expiry 35 s after the last
heartbeat, `SIGTERM`, a crash), every device gets its previous mode and colours back.

It is a separate small user service, so `soos-remote` opens no IP socket (`AF_UNIX AF_NETLINK`; `AF_NETLINK` only for `getifaddrs`, GitHub #898). The crate is
`#![forbid(unsafe_code)]` (library and binary), has no Tokio and no async code, and its
dependencies are exactly the workspace crates `soos-intruder`, `serde`, `serde_json`,
`thiserror`, `signal-hook`, `sha2`, `nix`, `libc` and `toml` (no new `Cargo.lock` package), plus
`soos-kbd-backlight` since Part 5 (the Tokio-free UPower keyboard backlight client,
`Docs/KBD_BACKLIGHT_CRATE.md`). Dependencies point one way
(`soos-lights → {soos-intruder, soos-kbd-backlight}`); nothing depends on `soos-lights`.

Since GitHub #743 Part 5 (ADR 2026-12-13 "UPower Keyboard Backlight Fallback of soos-lights in
the New soos-kbd-backlight Crate", matrix ITA55 to ITA61, audit
`AI/auditor_constraints_intruder_alarm_5.md`, walkthrough 417) it also blinks the white keyboard
backlights that UPower exposes, beside the OpenRGB devices or alone when there is no OpenRGB
server (section 11).

## 2. Modules

| Module | Role |
|---|---|
| `sdk::codec` | the 16-byte header, the seven request encoders, the bounded controller and mode-record parser |
| `sdk::transport` | the blocking loopback `TcpStream` connection, deadlines, reply matching |
| `sdk::owner` | the listener-owner check over `/proc/net/tcp` and `/proc/net/tcp6` |
| `driver` | the per-device plan, the lights strobe table `LIGHTS_STROBE_STEPS`, the step schedule, one driver thread per device |
| `base` | pure: the base-off of a saving base (`base_off`, `BASE_OFF_SETTLE_MS`, `BASE_COPY_FILE_NAME`) |
| `after` | pure: the after-alarm state of a device OpenRGB cannot read (`is_unreadable`, `after_state`, `snapshot_for_restore`, the `probe list` lines) |
| `record` | identity hashes, the restore record and the record files by name, matching, the replay rule |
| `overrides` | the optional `lights.toml` |
| `lifecycle` | activation, deactivation and restore, crash replay, the service loop |
| `kbd` | the UPower keyboard backlight fallback: the decision, one driver per backlight, the start, the restore, the replay, `probe_lines` and `flash_one` (Part 5) |
| `kbd_record` | the durable keyboard record `lights-kbd.json` (Part 5) |
| `cli` | arguments, exit codes, the single-instance lock, the panic hook |
| `probe` (private) | `soos-lights probe list`, `probe flash` (P1), `probe kbd-list` and `probe kbd-flash` (Part 5) |

## 3. The OpenRGB SDK subset

Wire facts from the OpenRGB 1.0rc3 sources (`NetworkProtocol.h`, `NetworkServer.cpp`,
`RGBController.cpp`):

| Id | Packet | Data |
|---|---|---|
| 40 | `REQUEST_PROTOCOL_VERSION` | `u32` client maximum 4; reply `u32` |
| 50 | `SET_CLIENT_NAME` | `soos-lights` and its NUL; no reply |
| 0 | `REQUEST_CONTROLLER_COUNT` | none; reply `u32` (at most 32) |
| 1 | `REQUEST_CONTROLLER_DATA` | `u32` protocol; reply the controller description |
| 1101 | `RGBCONTROLLER_UPDATEMODE` | `u32` size, `i32` mode index, mode record; no reply |
| 1100 | `RGBCONTROLLER_SETCUSTOMMODE` | none; no reply |
| 1050 | `RGBCONTROLLER_UPDATELEDS` | `u32` size, `u16` count, colours `r, g, b, 0`; no reply |

- `DEVICE_LIST_UPDATED` (100) is skipped while a reply is awaited (at most 16 per wait). Seen by
  a driver, it stops that driver: the indices may have shifted.
- `SAVEMODE` is never sent and its id never appears in the code: nothing is written to device
  flash memory by `soos-lights` (but see the auto-save rule, section 5).
- The leading `u32` size of `UPDATELEDS` and `UPDATEMODE` always equals the header's
  `data_size`; OpenRGB closes the connection otherwise.
- The protocol is `min(server, 4)`; below 3 (no brightness fields) the activation is refused with
  one WARN. Every connection negotiates before its first change packet (an unnegotiated
  connection is parsed as version 0 by the server).
- A mode index at or above the device's mode count is never sent (upstream
  `SetModeDescription` checks `>` instead of `>=` and would write out of bounds in the root
  server), and a negative index is never encoded.

**Bounds**, checked before any allocation (a count is also checked against the bytes left):
1 MiB per packet (refused from the header alone), 32 controllers, 1024 bytes per string (NUL
included), 128 modes, 64 zones, 64 segments per zone, 16 381 matrix cells (the most a `u16`
`matrix_len` can frame; `matrix_len` is 0 or exactly `8 + 4·h·w`), 4096 LEDs, 4096 colours.
Trailing bytes, a string without its NUL, a size field that disagrees with the header, a
negative or out-of-range active mode and a colour count other than the LED count are refused.
A refusal skips one device; nothing panics (property tests against a hostile server).

**Transport.** `std::net::TcpStream` to `127.0.0.1` or `::1` only (`loopback_addr`; the CLI has
`--port` and `--ipv6`, no host). Connect 500 ms, socket timeouts 1 s, `TCP_NODELAY`. A request
with a reply has one absolute 2 s deadline from the send, over the header, the body and every
skipped packet. A reply must carry the request's packet id (and device index for controller
data). After any transport or framing error the connection is discarded.

**Listener owner.** Before the first request of every connection the main thread opens
(activation, its one reconnect, restore and replay), every TCP LISTEN entry on the port in both
`/proc/net/tcp` and `/proc/net/tcp6` must belong to `--server-uid` (default 0, root), and at
least one must be on `127.0.0.1`, `0.0.0.0`, `::1`, `::` or their v4-mapped forms. A missing
`tcp6` (IPv6 disabled) is an empty table. This proves that no other local user owns a listener on
the port when the tables were read; it cannot authenticate a root process, and a race between the
check and the connect remains (R-2). The fixed WARN texts tell the refusals apart
(`openrgb server not owned by the expected user`, `… not listening`, `openrgb listener table too
long`, `… malformed`, `… unreadable`).

## 4. Behaviour

1. **Startup recovery.** A restore record left by a crash is replayed (section 7), then the
   durable base copy (section 7, "Base copy").
2. **Idle.** Every 250 ms the signal is read (`read_alarm_signal`, bounded and owner-checked) and
   judged by `AlarmSignal::is_live`. No OpenRGB connection is held while idle. A kept record is
   retried every 5 s while idle, for at most one hour; a base copy with entries left is retried
   while idle with a back-off (5 s, doubling up to 5 min, reset after an alarm; an unchanged
   owner-check WARN logged once; a failed replay of one entry at most once per process).
3. **Activation** (not live → live): owner check, connect, negotiate, name, count, read every
   controller, choose each device's plan, snapshot every usable device as it will be restored
   (its after-alarm state, section 5), carry a stale base copy, **write the restore record before
   the first change** (a failed write touches nothing), write the base copy, send the base-off of
   the saving bases, one confirm and the 300 ms settle (only after a base-off), then
   `SETCUSTOMMODE` for the custom-mode devices and one driver thread per driven device. A kept
   record is carried forward: its entries replace the fresh snapshots of the same devices, so a
   failed restore followed by a new alarm still returns the original lighting.
4. **Flash.** The drivers strobe with `LIGHTS_STROBE_STEPS` from one shared origin with absolute
   deadlines (the origin is `DRIVER_START_LEAD_MS`, 25 ms, after the spawn, so every driver's
   connection setup ends before the first boundary and all devices share one grid); a late driver skips to the current step (no catch-up burst). The heartbeat of the
   signal keeps the flash without restarting it.
5. **Deactivation** (live → not live, `SIGTERM`, `SIGINT`): stop every driver, join each within
   1 s (a driver still negotiating is awaited inside its device's restore and never written
   over), restore every device in parallel within 5 s, delete the record when all are restored,
   else rewrite it with the unresolved devices only.
6. **Panic.** The loop runs under `catch_unwind`; a caught panic restores from memory and exits
   1. A driver panic only ends that driver; its device is restored with the others. A
   process-wide panic hook prints one fixed line (no payload).

A forged or stale signal flashes for at most 35 s after its `refreshed_unix_ms`.

## 5. Devices and patterns

| Device offers | Plan | Default pattern |
|---|---|---|
| A per-LED mode (`HAS_PER_LED_COLOR` and `MODE_COLORS_PER_LED`), `Direct` preferred | `UPDATEMODE` once (brightness at its maximum when the mode has one), then `UPDATELEDS` all red or all black per step | strobe |
| Only a mode-specific colour mode, `Static` preferred | each step is an `UPDATEMODE` with its colours red or black | 1 Hz pulse (owner decision QL1) |
| No qualifying mode but LEDs | `SETCUSTOMMODE`, one re-read, then the active mode if it qualifies | as above, else skipped |
| No LED (a wireless receiver) | skipped | — |

- **Auto-save rule** (flash wear, L5; audit C11). Modes without `MODE_FLAG_AUTOMATIC_SAVE` are
  preferred. When only an auto-saving mode qualifies, the device is held **steady** red: one write
  at the start and one at the restore, whatever its default or override. A Static-only device
  whose Static mode auto-saves therefore stays steady instead of pulsing (a narrowing of QL1). One
  INFO line names its index.
- `steady` sends one red frame and nothing until the end.
- **Write confirmation.** OpenRGB answers neither `UPDATELEDS` nor `UPDATEMODE` and closes the
  connection on a refused one; a dead connection is otherwise seen only on a later write, after
  frames were lost. Each frame is therefore followed by a `REQUEST_PROTOCOL_VERSION` round trip
  (the same client maximum, so the negotiated version stays). The reply proves the server took
  the frame; it measures nothing and never changes a pattern. OpenRGB 1.0rc3 calls
  `ClientInfoChanged()` for each such request, so every confirmation also notifies the server's
  client-list listeners. Before its first change, each driver connection re-reads its device and
  stops when the index no longer names it (identity, mode index and name, LED count).
- **Server guard.** A timeout, an error or a closed connection gives one reconnect and a retry of
  the current step; a second failure drops the device for this activation (it is still
  restored). One device never delays another (one thread and one connection each, at most 32).
- **Lights rhythm** (Part 3b, owner host tuning 2026-12-12). `pattern_steps(Strobe, false)` is
  the lights table `LIGHTS_STROBE_STEPS` = `[(on,150),(off,150),(on,150),(off,150),(on,150),
  (off,750)]` (`LIGHTS_STROBE_PERIOD_MS` = 1500, const-asserted), owned by `soos-lights`. The
  lock-screen vignette keeps `soos_intruder::strobe` (60 ms ×3 + 400 ms, 760 ms) unchanged; the
  reduced and pulse tables stay the shared `soos_intruder::strobe::steps(true)` (1 Hz).
- **Transitions only.** A driver sends exactly one frame per step boundary of its table and
  nothing else: no keep-alive, no resend timer, ever (a continuous resend during a strobe
  backlogs in OpenRGB). Every step of both tables changes state, so each frame is a transition.
- **No device-rate measurement.** OpenRGB applies `UPDATEMODE` and `UPDATELEDS` asynchronously in
  a per-device thread that merges pending updates. A device slower than 150 ms per frame shows the
  merged, degraded pattern; the owner can choose `pulse` or `steady` for it (section 6).
- Logs carry fixed texts and decimal device indexes only (`light device skipped 3`); never a
  name, vendor, serial, location, mode or zone name, a hash, a path or a server value.

### Saving base modes (base-off)

A device whose active mode has `MODE_FLAG_AUTOMATIC_SAVE` (the Legion 7 Gen 10 keyboard:
`Static`, per-LED) falls back to that saved base between updates and on all-black frames, so a
strobe in its non-saving `Direct` mode glitched (base, black, red). `base::base_off(c, plan)` is
`Some` when the plan is per-LED or mode-colour on another mode than the active one, the active
mode auto-saves, its `color_mode` is per-LED (`UPDATELEDS` with every LED black, then
`UPDATEMODE` of the active mode as read) or mode-specific (`UPDATEMODE` with its colours set to
0), and its colours are not already black. At the alarm start, after the restore record and the
base copy are on disk, each such device gets that base-off once on the activation connection
(one attempt; a failure is one INFO `light base-off failed` and the device still strobes and is
restored). When a `DEVICE_LIST_UPDATED` was seen on the activation connection, no base-off is
sent (the indexes may name other devices). After the base-offs, one `REQUEST_PROTOCOL_VERSION`
round trip and a `BASE_OFF_SETTLE_MS` (300 ms) sleep on the injected clock let OpenRGB apply the
black base before the drivers start (it merges updates asynchronously in a per-controller
thread, so a driver `UPDATEMODE(Direct)` could otherwise swallow it). The device then strobes in
its non-saving mode with transitions only, and the restore writes its real base back.

- **Two saving steps per activation** (C11 now reads "never a saving mode repeatedly"): one
  base-off at the start and one restore at the end, at most 2 packets each (a per-LED
  `UPDATELEDS` in a saving mode may itself save), plus at most one restore retry. The count does
  not depend on the alarm length or the heartbeat; a signal that flaps adds two saving steps per
  live period. The base-off is never sent by a driver, a reconnect, the heartbeat or a timer.
  The idle replays (startup, the 5 s retry, the base copy) add at most one restore attempt per
  saving device and process, and none once a restore of it was sent and did not verify; later
  passes only read the device (R6-1, WARN `light saving restore not repeated`).
- **No copy, no black base.** Without a written base copy (no state directory, a refused copy or
  directory, a write error) no base-off is sent in that activation, with one WARN `light base
  copy not written: base-off skipped` (none when no state directory exists): the strobe still
  runs, glitchier on such a device, and the restore is exact.
- **Limit:** a saving base whose `color_mode` is NONE or RANDOM cannot be blackened; no base-off
  is sent and the base can still show between frames.

### Devices OpenRGB cannot read

OpenRGB 1.0rc3 reports a controller that no client has written as mode 0 with every colour
black (`RGBController.h:330` `active_mode = 0`; `SetupColors` zero-fills `colors`). Logitech
HID++ 2.0 devices with per-key lighting (the G502 X PLUS) list `Direct` first while their onboard
effect keeps running, and the Wooting keyboards have `Direct` as their only mode while their
onboard profile shows; writing that "snapshot" back turned them dark. `after::is_unreadable(c)`
is true when the active mode is per-LED (flag and colour mode), the device has LEDs and every
colour is black (low 24 bits). Such a device still strobes; after the alarm it is set to **white**
(`AFTER_WHITE`) in a non-saving per-LED mode chosen by flags (`Direct` preferred, never an
auto-saving mode, never an owner-supplied name), brightness at its maximum, with one INFO
`light lighting unreadable: white after the alarm`. When every per-LED mode auto-saves it is
`LeftDark`: the snapshot as read (its strobe-off frame) is written once at the restore, with one
WARN. Readable devices are restored exactly as captured. For the onboard profile, replug or
power-cycle the device. Limits: a device genuinely set to per-LED black comes back white (a false
positive); a driver that lists a non-per-LED mode first (the Lightspeed receiver: `Off` active,
restored as `Off`) or reports non-zero defaults is not detected (false negatives). A device that
is both (a saving per-LED base already black) gets no base-off and its after-state applies.

## 6. `lights.toml` (optional)

`$XDG_CONFIG_HOME/soos/lights.toml` (an absolute `XDG_CONFIG_HOME`, else
`$HOME/.config/soos/lights.toml`), read once at start; a change needs a service restart:

```toml
[devices]
# id_stable (64 lowercase hex, location-free, printed by `soos-lights probe list`) = "strobe" | "pulse" | "steady"
# The default strobe suits every tested device; an entry is only for a personal preference.
"3f1c…" = "steady"
```

- Keys are the location-free `id_stable` hash (SHA-256 of name, vendor and serial), so an entry
  survives a re-plug that changes `HID: /dev/hidrawN`. An entry applies only when its hash is
  unique among the connected devices; two devices sharing it both use the defaults, with one WARN
  `light override ambiguous`. A hash that matches no connected device is ignored silently.
- `strobe` on a mode-colour device is a `pulse`.
- Read rule: no symbolic link, a regular file owned by the user, not group- or other-writable
  (0600 and 0644 are both accepted), at most 16 KiB. A missing file means no override.
- **Exit 78** on a refused file, malformed TOML, an unknown top-level key, a key that is not 64
  lowercase hex characters, a value other than the three, or more than 32 entries.

## 7. Restore record

`$XDG_RUNTIME_DIR/soos-lights-restore.json`, written 0600 atomically before the first change
(temp file with a unique name, `O_EXCL | O_NOFOLLOW`, `fsync`, rename; the runtime directory must
be owned by the user with no group or other access):

```json
{"v":1,"written_unix_ms":…,"port":6742,"protocol":4,"devices":[{"id":"<64 hex>","id_stable":"<64 hex>","mode_index":n,"mode":"<lowercase hex of the mode record>","colors":[…]}]}
```

- `id` is SHA-256 of `name ‖ 0 ‖ vendor ‖ 0 ‖ location ‖ 0 ‖ serial`, `id_stable` the same
  without the location; no raw name or serial is stored. An index is never an identity.
- **Restore per device:** connect and negotiate (the record's protocol, or nothing is written),
  re-read the device at its index and compare the full identity; on a mismatch, enumerate and
  match by identity, then by `id_stable` when unique in both sets (a shuffle after
  `DEVICE_LIST_UPDATED`, a re-plug). A device already in its snapshot state is left alone. The
  stored mode must parse, its index must be below the mode count, its name must match the
  device's mode at that index, and per-LED colours must match the LED count; otherwise nothing is
  written and the device stays in the record. Then `UPDATEMODE`, `UPDATELEDS` for a per-LED mode,
  and a re-read of the active mode; one retry, then WARN `light device restore unverified`.
- **Replay at startup** (and every 5 s while idle): only within one hour of `written_unix_ms`,
  on the same port, with the same negotiated protocol; older, or dated more than an hour in the
  future, is dropped with a WARN. A vanished device is skipped.
- **Bounded saving retry (Part 6, R6-1).** A device whose restored mode is saving (the
  `MODE_FLAG_AUTOMATIC_SAVE` flag of the device's mode as read, or of the stored mode) gets at
  most one restore attempt from the idle replays of one process (startup, the 5 s retry, the base
  copy), and none once any restore of it, the activation's own restore included, sent its
  `UPDATEMODE` and did not verify. An attempt starts when the first `UPDATEMODE` send returned
  `Ok`; a failure before it (server down, negotiation, enumeration, device absent, a refused
  stored mode) spends nothing. A spent device logs WARN `light device restore unverified <index>`
  (when the re-read mismatched) then WARN `light saving restore not repeated <index>`, once per
  spent attempt; after that the idle passes only read it: it is resolved silently when it shows
  its snapshot, else kept with no write. While every unresolved entry is held, the retry backs
  off read-only (5 s doubling to 300 s, about 17 passes in the record's hour). Non-saving
  restores and saving restores that failed before any write keep the 5 s retry. An activation's
  own restore always writes (it is that activation's step of the C11 budget) and feeds the
  memory: a failure after a write spends the device, a verified restore clears it. The memory is
  per process, never persisted, keyed by the identity hash, and holds at most 64 devices; one
  more saturates it (every saving restore of the idle replays is then held, WARN `light saving
  restore memory full` once per process). The base copy keeps a spent entry with no write
  whatever the device shows. Residual R-9.
- **Panicked restore (GitHub #836).** `restore_device` has no panic path; as defence in depth, a
  restore thread that panics is classified when it is joined (`panicked_verdict`). A saving entry
  (its stored mode auto-saves, or the restore had read the device's mode as saving before the
  panic, which is always before any write) counts as a spent attempt: WARN `light saving restore
  not repeated <index>` (the index when known) and the idle replays of the process only read it.
  Any other entry stays `Failed` with the 5 s retry. Activations still always write, and
  `RESTORE_MAX_AGE_S` is unchanged. A doc-hidden test seam (`restore_pass_for_test`) runs the
  production join and memory update with an injected restore; the service never calls it.
- Reads use `O_NOFOLLOW | O_NONBLOCK`, check the owner and `mode & 0o077 == 0`, and stop at 2 MiB.
- **Content (Part 3b).** Each entry is the device's after-alarm state computed before any write:
  the snapshot as read for a readable device (for a saving base, its **real base**, read before
  the base-off), white in a non-saving per-LED mode for a device OpenRGB cannot read (section 5).
  The format is unchanged. A record written by a pre-3b build within the last hour can still
  replay black once.
- **Single instance.** The service and `probe flash` hold `flock` on
  `$XDG_RUNTIME_DIR/soos-lights.lock`; a second instance exits 78.
- **Known limit:** the record lives on the runtime tmpfs; a reboot or a logout during a flash
  loses it. A device whose firmware persists its mode can then come back red or black until
  OpenRGB or the user sets it again, except a saving base, which the base copy keeps.

### Base copy (`lights-base.json`)

A reboot or a power loss after a base-off would leave a saving base black for good (the runtime
record is on tmpfs). The base-off devices' real bases are therefore also kept in
`<state_dir>/lights-base.json` (`BASE_COPY_FILE_NAME`), where `state_dir` is
`$XDG_STATE_HOME/soos` for an absolute `XDG_STATE_HOME`, else `$HOME/.local/state/soos` for an
absolute `HOME` (`overrides::state_dir`, resolved once at start by the service and by
`probe flash`; neither: no copy and no base-off).

- **Directory.** Created only when a copy is about to be written: each missing component alone
  with mode 0700 (never `create_dir_all`; `..` and a relative path are refused); an existing
  component must be a real directory (not a symbolic link); `soos` itself must be owned by the
  user with no group or other write bit. Any failure: no copy, no base-off (WARN).
- **File.** The restore record codec and bounds, written like the runtime record (temp
  `O_EXCL | O_NOFOLLOW` 0600, `fsync`, rename) plus an `fsync` of the directory; reads refuse a
  link, another owner, group or other access and more than 2 MiB. A refused copy (WARN `light base
  copy refused`, once per unchanged refusal) is never replayed, carried, rewritten or deleted.
- **Content.** Only the base-off devices' real bases (an entry for the same device replaces the
  older one), on the activation's port and protocol. Entries are matched with `match_record`
  (full identity, else a unique `id_stable`) against every listed device, also for
  `probe flash` (a twin's entry is never bound to the flashed device), so `HID: /dev/hidraw3` becoming `/dev/hidraw7`
  after a reboot still matches; an unmatched entry is kept as it is.
- **Carry.** At activation, an entry whose device reads exactly its base-off state (the entry's
  active mode index, that mode auto-saving with the entry's mode name, colours all black)
  replaces that device's fresh entry in the runtime record, and stays in the copy; the device
  gets no new base-off. A kept runtime record, applied after, wins.
- **Replay** at startup (after the runtime record) and on the idle tick while entries remain:
  the same condition replays the entry through the restore path (one INFO `light saving base
  replayed`); a device in any other state drops its entry with no write; an absent device, an
  unreachable server, another port or protocol keep it.
- **Removal.** After a restore, each entry of the activation whose device was restored is
  removed; the file is deleted when empty.


## 8. Command line and unit

`soos-lights [--port 1..65535] [--ipv6] [--server-uid U] [--reduce-motion]
[--keyboard-backlight auto|on|off]`, each flag at most once (`--keyboard-backlight` is
case-sensitive and wins over `lights.toml`, section 11). `--reduce-motion` wins; else `SOOS_REDUCE_MOTION=1` reduces and `0` (or any other value)
does not. Exit codes: 0 after `SIGTERM` or `SIGINT` (once restored), 78 for a bad argument, an
unusable `$XDG_RUNTIME_DIR` (unset, relative, missing, another owner, group or other access), a
refused `lights.toml` or a held lock, 1 after a caught internal error (once restored).

`packaging/soos-lights.service` is a user unit: `Restart=on-failure`, `RestartSec=2`,
`RestartPreventExitStatus=78`, `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`,
`IPAddressDeny=any` with `IPAddressAllow=localhost`, the seccomp filter `@system-service`,
`MemoryDenyWriteExecute`, `RestrictNamespaces`, `LimitCORE=0`, `UMask=0077`. It adds no device
access (OpenRGB owns hidraw; the crate contains no device path) and no namespace sandboxing (a user
manager needs user namespaces for it, GitHub #593/#596). The loopback address in code is the
primary network control; `IPAddressAllow`/`IPAddressDeny` need cgroup BPF, which a user manager
may not attach (R-5; the P1 record says which settings the owner's host enforces).

- `scripts/install.sh` installs the binary to `<prefix>/bin` and the unit to
  `<prefix>/lib/systemd/user` with `ExecStart=` rewritten to the installed binary, **disabled**
  (owner decision QL2): turn it on with `systemctl --user enable --now soos-lights.service`.
  `scripts/setup.sh` never turns it on. The Arch, RPM and Debian packages ship it the same way
  (Debian: `dh_installsystemduser --no-enable`). `scripts/uninstall.sh` removes both and prints
  `systemctl --user disable soos-lights.service` for users who turned it on.
- NixOS: `services.soos.lights.{enable,port,reduceMotion,keyboardBacklight}` (`Docs/NIXOS.md`,
  section "soos-lights"). `keyboardBacklight` other than `"auto"` appends
  `--keyboard-backlight <value>` to `ExecStart`; the packaged unit carries no flag (`auto`).
- **Uninstall leftover.** The base copy is user-owned state under the user's home;
  `scripts/uninstall.sh`, the packages and `services.soos.lights.enable = false` leave it
  (harmless: only `soos-lights` reads it). Once every device shows its normal lighting, remove it
  with `rm -f "${XDG_STATE_HOME:-$HOME/.local/state}/soos/lights-base.json"` (and `rmdir` the
  `soos` directory when empty). The keyboard record `lights-kbd.json` (section 11) is left the
  same way: once every keyboard backlight shows its normal level, remove it with
  `rm -f "${XDG_STATE_HOME:-$HOME/.local/state}/soos/lights-kbd.json"`. The unit has no
  `ProtectHome` and `UMask=0077`; if hardening
  later adds `ProtectHome`, the unit needs `ReadWritePaths=%S/soos`.
- **OpenRGB host binding.** OpenRGB's default host is `0.0.0.0`, all interfaces. Run it with
  `--server-host 127.0.0.1`, or make sure the firewall does not open the port. Anyone who can reach
  the port can drive the lights; that is a property of OpenRGB.

## 9. `soos-lights probe` (P1)

Interactive, never run by the unit:

- `probe list [server flags] [--capture DIR --redact]` prints the protocol and every device:
  index, type, product name, mode names and flags, LED count, zone names, `id` and `id_stable`
  (never a serial or a location). `--capture` saves each controller description with its serial
  and location blanked (`create_new`, 0600, no link followed); without `--redact` it is refused.
  Committing captures as fixtures needs the owner's recorded approval: they still disclose the
  hardware models and layouts. After each `id_stable` line, one after-alarm line:
  `  after the alarm: restored to its current state`, or `  after the alarm: lighting not
  readable by OpenRGB: set to white after the alarm (replug or power-cycle the device for its
  onboard profile)`, or the `left dark` variant; and, for a saving base, `  saving base: set to
  black at the alarm start and restored at the end`. `probe list` writes nothing, takes no lock
  and never reads or writes the base copy.
- `probe flash --device N [--pattern strobe|pulse|steady] [--seconds S] [server flags]` runs one
  device through the service's own path (owner check, record and base copy before the change,
  base-off, signals, identity-verified restore, auto-save rule) and prints only the restore
  counts. It takes the single-instance lock first, refuses while a restore record exists, and
  reads `lights.toml` as the service does (a refused file exits 78 before any connection). Without
  `--pattern` the device gets its `lights.toml` pattern under the service's uniqueness rule,
  applied on the full listing; `--pattern` given wins.

- `probe kbd-list [run flags]` (Part 5) connects to the pinned system bus and prints
  `upower keyboard backlights: N`, then per backlight `kbd K: max M, level L (<LED name>)` (the
  LED name element only; it passed the `[A-Za-z0-9_]` path validation, so it carries no terminal
  escape) — or `kbd K: unreadable (<LED name>)` when its maximum or level cannot be read — and
  one of `  during the alarm: blinks with the lights rhythm`,
  `  during the alarm: left to OpenRGB (an OpenRGB laptop controller is driven)` (mode `auto`
  and the OpenRGB listing, through the owner check, has a non-skipped type-19 device; an
  unreachable server counts as none) or `  during the alarm: disabled (keyboard_backlight mode
  off)`. It prints `upower unavailable` or `system bus unavailable` and exits 1 when the bus or
  UPower does not answer, else exits 0 (also with 0 backlights). It writes nothing.
- `probe kbd-flash --kbd K [--pattern strobe|pulse|steady] [--seconds S] [run flags]` (S in
  1–600, default 10) runs one keyboard backlight through the service path with the mode forced
  on: instance lock, record before the change, signal flags, verified restore on a fresh bus
  connection (as the service; the listing connection may have idled for the whole flash), record
  deleted.
  Without `--pattern` the `lights.toml` keyboard pattern applies, else the strobe. A missing or
  non-numeric `--kbd`, a bad `--pattern` or `--seconds`, or any file at the record name
  (`keyboard backlight record present: probe kbd-flash refused`) exits 78 **before any bus
  connection**; an index past the listing exits 78 with nothing written.

The P1 visual check per device (strobe, then pulse), the `systemd-analyze --user security
soos-lights` lines, the IP-filter result, the observed OpenRGB listener and the `AUTOMATIC_SAVE`
behaviour of each device are recorded in the walkthrough of the P1 run (host evidence E12).

## 10. Threat model and residual risks

| # | Threat | Handling |
|---|---|---|
| L1 | Any local process can drive the lights through OpenRGB | Accepted: a property of OpenRGB |
| L2 | A forged signal file (same uid) | At most 35 s of flashing per write |
| L3 | A hostile local server (another user on the port) | Listener-owner check; a bounded, defensive codec: garbage only skips a device |
| L4 | Lights left red after a crash | Restore record replay at start, within one hour |
| L5 | Flash wear | `SAVEMODE` is never sent; auto-saving modes are held steady; two saving steps per activation and at most one idle restore attempt per saving device and process |
| L6 | Network exposure | Loopback-only in code; `--server-host 127.0.0.1` recommended; `soos-remote` opens no IP socket (`AF_UNIX AF_NETLINK`) |
| L7 | Privacy | Indexes and fixed texts in logs; hashes in the record |
| L8 | Photosensitivity | See the warning at the top |

- **R-1.** `/proc/net/tcp` lists every connection of the network namespace, `TIME_WAIT`
  included. Above 65,536 lines per table, header included (a host with more TCP sockets of one
  family than that), the check refuses the server (fail-off, WARN `openrgb listener table too
  long`). The tables are streamed (GitHub #743 part 4): one reused line buffer of at most 513
  bytes, an 8 KiB reader and at most 64 kept LISTEN matches on the port across both tables, so one
  check peaks at about 9 KB whatever the table size (it was about 4.2 MB with whole-table reads).
  Within a table `TooLong` wins over `Malformed` (a parse error is remembered and the table is read
  to its end within the same bounds); `tcp` is checked before `tcp6` is opened.
- **R-2.** The listener check and the connect race; driver connections run no check. An
  impostor that wins against a stopped root server gets colour frames and mode records and can
  make devices be skipped, nothing more than any local SDK client.
- **R-3.** After a restore, the server's copy of the flash mode (brightness at its maximum) and
  its per-LED buffer stay modified in OpenRGB's memory when the previous mode was another mode;
  nothing reaches the hardware or flash.
- **R-4.** Any local user can bind the port on another address (`[::1]:6742` beside a
  `127.0.0.1` server) and so turn the lights off (fail-off, by the ownership rule).
- **R-5.** A user manager may not enforce `IPAddressAllow`/`IPAddressDeny`; a pathological slow
  server can stretch an activation to about 70 s, so a stop can wait that long (after
  `TimeoutStopSec`, the replay at the next start restores).
- **R-6.** Restore verification compares the server's active mode only; the hardware write is
  asynchronous.
- **R-7 (Part 3b).** When the base copy is unavailable (no state directory, a `$HOME/.local` or
  `$HOME/.local/state` that is a symbolic link, a refused or deleted copy) before its replay, a
  saving base left black after a reboot during the alarm stays black: the owner sets the colour
  again in the OpenRGB GUI or the vendor tool (a replug does not help a saved base). Without a
  copy no base-off is sent, so this only follows a copy lost after it was written.
- **R-8 (Part 3b).** A record written by a pre-3b build within the last hour can replay an
  unreadable device black once; a saving base with `color_mode` NONE or RANDOM gets no base-off
  and can show between frames.
- **R-9 (Part 6).** The memory of spent saving restores is per process: a unit restart
  (`Restart=on-failure`, systemd's default start limit of 5 starts in 10 s) or a new login gives
  one more attempt each (at most 5 in a crash loop before systemd stops the unit). A held device
  keeps what the failed restore left, most often the last alarm frame in its non-saving mode
  (`Direct`, red or black), or the right mode with partial colours when `UPDATEMODE` went through
  and `UPDATELEDS` did not, until the owner sets the lighting once (OpenRGB GUI or vendor tool),
  the next alarm's restore, or the next start. After a reboot the next start replays the base
  copy (the runtime record is on tmpfs and is gone; the firmware shows the flashed black
  base-off). After a logout without a reboot the device does not read its base-off state, so the
  copy entry is dropped and the owner sets the lighting (as R-7). Verification compares the mode
  only: a restore whose mode verified but whose per-LED colours were lost counts as restored and
  is not looked at again.

## 11. Keyboard backlight through UPower (Part 5)

While the alarm flashes, `soos-lights` blinks every white keyboard backlight that UPower exposes
(`org.freedesktop.UPower.KbdBacklight`, through `soos-kbd-backlight` on the pinned system bus
`/run/dbus/system_bus_socket`) and puts its previous level back afterwards. The owner's words:
"make it blink anyway if OpenRGB isn't supported".

### Decision (owner ruling QK1 of 2026-12-13: both keyboards blink)

| Mode | OpenRGB drives a laptop-type device (type 19) | Otherwise (no OpenRGB, type-5 keyboards, mice …) |
|---|---|---|
| `auto` (default) | not blinked: INFO `keyboard backlight left to openrgb laptop` | blinks |
| `on` | blinks (the double-drive risk is accepted) | blinks |
| `off` | never blinked | never blinked |

- A laptop controller of OpenRGB (Asus TUF, `DEVICE_TYPE_LAPTOP` = 19) writes the very
  `*kbd_backlight` LED UPower exposes, so `auto` leaves that LED to OpenRGB. An OpenRGB keyboard of
  type 5 (an external Wooting, the Legion's ITE keyboard) never suppresses the UPower blink. Only
  driven devices count: a skipped type-19 device does not.
- Switches: `lights.toml` `[keyboard_backlight]` with `mode = "auto" | "on" | "off"` and an
  optional `pattern = "strobe" | "pulse" | "steady"` (unknown keys are `Malformed`, bad values
  `BadValue`, both exit 78; a file without the table means `auto` and the strobe);
  `--keyboard-backlight auto|on|off` wins over the file; NixOS
  `services.soos.lights.keyboardBacklight`.
- `off` opens a bus connection only to replay an existing `lights-kbd.json` (below); without a
  record it opens none.
- The keyboard is tried once per live period, after the OpenRGB attempt of the same loop tick,
  whatever that attempt gave. UPower absent, no backlight or a bus error gives one INFO
  (`upower unavailable` or `no keyboard backlight`) and no retry until the next live period; the
  OpenRGB side is not affected. The start (connect, enumerate, capture, record) is bounded to
  `KBD_START_DEADLINE_MS` (2 s) on the loop thread.
- **Hand-over.** When a retried OpenRGB activation starts driving a type-19 device while the
  keyboard blinks in `auto`, the keyboard is restored at once (the same INFO) and not restarted
  in that live period. The overlap is at most `DRIVER_JOIN_MS` + `KBD_RESTORE_DEADLINE_MS` (4 s)
  from the return of the OpenRGB activation. When that restore leaves an entry, its replay waits
  until the OpenRGB activation ends (R6-2).

### Pattern and rate bounds

- On = the backlight's `GetMaxBrightness`, off = 0, with the lights table `LIGHTS_STROBE_STEPS`
  (`pulse` or reduced motion: 500/500; `steady`: one write of max). One driver thread and one bus
  connection per backlight (at most 8), its own origin (not phase-locked with the OpenRGB
  devices).
- Transitions only: a write at a step boundary only when the level changes, no keep-alive; a
  late wake goes to the current step. Two write starts are never closer than
  `KBD_MIN_WRITE_GAP_MS` (100 ms). At most 6 writes per 1.5 s period. Every wait goes through the
  injected clock, to the exact boundary or gap end, in slices of at most 100 ms, so a stop ends
  a driver within 100 ms plus one call (500 ms).
- **Slow EC.** `SetBrightness` is synchronous in `upowerd`. Three consecutive round trips over
  `KBD_SLOW_CALL_MS` (100 ms) while strobing switch that backlight to the 1 Hz pulse for the rest
  of the activation (one INFO `keyboard backlight slow: pulse` with its index).
- **Errors.** A call error or timeout gives one reconnect and one retry of the then-current level
  (after the gap); a second failure drops the backlight (INFO `keyboard backlight dropped`), which
  is still restored at the end. `Denied` gives one WARN `keyboard backlight not allowed` and no
  retry. The stop flag is checked before every call, reconnect and retry.

### Record, restore and replay

- **Record before the first write.** `lights-kbd.json` in the state directory
  (`$XDG_STATE_HOME/soos`, else `$HOME/.local/state/soos`), 0600, written atomically with the
  helpers of the base copy (`record.rs` `write_bytes_file` / `read_bytes_file`), holds each
  handled backlight's object path, captured level and maximum (at most 8 entries, 16 KiB). It
  covers a crash **and** a reboot: `systemd-backlight` saves the level at shutdown, so a reboot
  during the blink brings the keyboard back at 0 or at its maximum. No state directory, or an
  unusable one: WARN `keyboard backlight record not written: not blinked`, and the keyboard is not
  touched.
- **Carry.** At the next activation an existing entry replaces the fresh level only when its path
  and maximum match, the record is at most seven days old, and the fresh level is 0 or the maximum
  (a blink level left by a crash); entries of backlights not handled now are kept unchanged.
  The record has one date (`written_unix_ms`, no per-entry date): when it carries or keeps an
  entry, the rewritten record keeps the older date, so later alarms never renew the seven-day
  bound of an old entry. A backlight captured fresh in the same rewrite inherits that older date,
  so after a crash its entry can be dropped by the replay before seven days have passed since its
  own capture (at worst it is then left at 0 or its maximum, residual K5).
- **Restore** (expiry, `SIGTERM`/`SIGINT`, the hand-over, the panic path): stop, bounded join
  (a driver still inside a call is awaited, never written over), then per backlight in parallel
  within `KBD_RESTORE_DEADLINE_MS` (3 s) on a fresh connection: read; equal → nothing written;
  else set the captured level and read back, one retry, then WARN
  `keyboard backlight restore unverified`. `Denied` keeps the entry with one WARN. Restored
  entries leave the record; the file is deleted when empty. Stop time is at most 6 s (OpenRGB)
  plus 4 s (keyboard), within the user manager's default `TimeoutStopSec`.
- **Replay** at startup and on the idle tick while the file exists (back-off `RESTORE_RETRY_MS`
  doubling to `COPY_RETRY_MAX_MS`), never while a keyboard activation runs, whatever the mode
  (a crash under `on` is still undone after a switch to `off`). The replay waits while an
  OpenRGB activation drives a laptop-type device and runs at the first idle tick after it ends
  (R6-2, Part 6), after that activation's restore, so UPower is the last writer: older than seven days (or dated
  that far in the future) or refused (link, owner, mode, size, content) → deleted, WARN
  `keyboard backlight record dropped`; UPower unavailable or the path absent → kept; maximum
  changed → dropped; current level equal → dropped; current level 0 or the maximum → the entry's
  level is written, verified and dropped (INFO `keyboard backlight replayed`); any other level
  (the user set it since) → dropped. A `Denied` replay keeps the entry with one WARN per service
  run.
- **Captured level wins.** A level changed during the alarm (a hotkey, a desktop power manager
  dimming on idle) is overwritten by the restore with the captured level, as the OpenRGB restore
  does.
- **Known false positives.** A user who sets exactly 0 or the maximum between a reboot and the
  service start gets the pre-alarm level back from the replay; a user who sets exactly 0 or the
  maximum after a crash, before the next alarm and before the replay ran, gets the pre-alarm level
  back at the end of that alarm (the carry).

### Residual risks

- **K5.** The keyboard stays off or at its maximum after a crash or reboot only when the record
  was deleted or UPower stays absent for over seven days.
- **K8.** A type-5 OpenRGB controller that writes the same sysfs LED would double-drive it (none
  is known in OpenRGB 1.0rc3); OpenRGB cannot be matched to UPower's `NativePath`, so
  `mode = "off"` is the escape. The keyboard record replay no longer overlaps an OpenRGB
  activation that drives a laptop device: it waits for its end (R6-2).
- **K9.** Desktop power managers may change the level during the alarm and some desktops show an
  on-screen display for each change; the restore writes the captured level.
- **K11.** Any local uid may send our bus connections signals; a flood can stop the blink or
  delay the restore (the record and the replay cover it; `Docs/KBD_BACKLIGHT_CRATE.md`).
- Logs carry fixed texts and the backlight index only; the record holds UPower object paths (LED
  names) and levels, 0600 in the user's state directory.
