# `soos-lights` Crate — Intruder Alarm Lights (OpenRGB)

> **Photosensitivity warning** (a photosensitivity risk for everyone in the room). While the
> intruder alarm flashes, `soos-lights` strobes the room lighting red about 4 times per second:
> 3 flashes of 60 ms within each 760 ms period, an 8.3 Hz burst. That exceeds the WCAG 2.3.1
> threshold of three flashes per second, and unlike the lock-screen vignette it reaches everyone
> in the room. `SOOS_REDUCE_MOTION=1` (or `--reduce-motion`, or the NixOS option
> `services.soos.lights.reduceMotion`) gives a 1 Hz pulse instead; `lights.toml` can set `pulse`
> or `steady` for one device (section 6). A device whose flash mode auto-saves to its firmware is
> always held steady red (section 5, the auto-save rule).

## 1. Purpose

`soos-lights` (`crates/lights`, package `soos-lights`, library plus the binary `soos-lights`) is
the third light of the intruder alarm (GitHub #743 part 3, ADR 2026-12-12 "Intruder Alarm Lights
Through OpenRGB in the New soos-lights Crate", matrix ITA36 to ITA42, architect spec
`AI/architect_spec_intruder_alarm.md` Part 3, audit `AI/auditor_constraints_intruder_alarm_3.md`).

While the alarm signal `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (signal v2, written by
`soos-remote`) is live, every device of the local OpenRGB SDK server flashes red in step with the
screen vignette. When the flash ends (an unlock, a disarm, the expiry 35 s after the last
heartbeat, `SIGTERM`, a crash), every device gets its previous mode and colours back.

It is a separate small user service, so `soos-remote` stays `AF_UNIX`-only. The crate is
`#![forbid(unsafe_code)]` (library and binary), has no Tokio and no async code, and its
dependencies are exactly the workspace crates `soos-intruder`, `serde`, `serde_json`,
`thiserror`, `signal-hook`, `sha2`, `nix`, `libc` and `toml` (no new `Cargo.lock` package).
Dependencies point one way (`soos-lights → soos-intruder`); nothing depends on `soos-lights`.

## 2. Modules

| Module | Role |
|---|---|
| `sdk::codec` | the 16-byte header, the seven request encoders, the bounded controller and mode-record parser |
| `sdk::transport` | the blocking loopback `TcpStream` connection, deadlines, reply matching |
| `sdk::owner` | the listener-owner check over `/proc/net/tcp` and `/proc/net/tcp6` |
| `driver` | the per-device plan, the step schedule, one driver thread per device |
| `record` | identity hashes, the restore record, matching, the replay rule |
| `overrides` | the optional `lights.toml` |
| `lifecycle` | activation, deactivation and restore, crash replay, the service loop |
| `cli` | arguments, exit codes, the single-instance lock, the panic hook |
| `probe` (private) | `soos-lights probe list` and `probe flash` (P1) |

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

1. **Startup recovery.** A restore record left by a crash is replayed (section 7).
2. **Idle.** Every 250 ms the signal is read (`read_alarm_signal`, bounded and owner-checked) and
   judged by `AlarmSignal::is_live`. No OpenRGB connection is held while idle. A kept record is
   retried every 5 s while idle, for at most one hour.
3. **Activation** (not live → live): owner check, connect, negotiate, name, count, read every
   controller, choose each device's plan, snapshot every usable device, **write the restore
   record before the first change** (a failed write touches nothing), then `SETCUSTOMMODE` for
   the custom-mode devices and one driver thread per driven device. A kept record is carried
   forward: its entries replace the fresh snapshots of the same devices, so a failed restore
   followed by a new alarm still returns the original lighting.
4. **Flash.** The drivers strobe from one shared origin with absolute deadlines; a late driver
   skips to the current step (no catch-up burst). The heartbeat of the signal keeps the flash
   without restarting it.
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
- **No device-rate measurement.** OpenRGB applies `UPDATEMODE` and `UPDATELEDS` asynchronously in
  a per-device thread that merges pending updates. A device slower than 60 ms per frame shows the
  merged, degraded pattern; the owner can choose `pulse` or `steady` for it (section 6).
- Logs carry fixed texts and decimal device indexes only (`light device skipped 3`); never a
  name, vendor, serial, location, mode or zone name, a hash or a server value.

## 6. `lights.toml` (optional)

`$XDG_CONFIG_HOME/soos/lights.toml` (an absolute `XDG_CONFIG_HOME`, else
`$HOME/.config/soos/lights.toml`), read once at start; a change needs a service restart:

```toml
[devices]
# id_stable (64 lowercase hex, location-free, printed by `soos-lights probe list`) = "strobe" | "pulse" | "steady"
"3f1c…" = "pulse"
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
- Reads use `O_NOFOLLOW | O_NONBLOCK`, check the owner and `mode & 0o077 == 0`, and stop at 2 MiB.
- **Single instance.** The service and `probe flash` hold `flock` on
  `$XDG_RUNTIME_DIR/soos-lights.lock`; a second instance exits 78.
- **Known limit:** the record lives on the runtime tmpfs; a reboot or a logout during a flash
  loses it. A device whose firmware persists its mode can then come back red or black until
  OpenRGB or the user sets it again.

## 8. Command line and unit

`soos-lights [--port 1..65535] [--ipv6] [--server-uid U] [--reduce-motion]`, each flag at most
once. `--reduce-motion` wins; else `SOOS_REDUCE_MOTION=1` reduces and `0` (or any other value)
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
- NixOS: `services.soos.lights.{enable,port,reduceMotion}` (`Docs/NIXOS.md`, section
  "soos-lights").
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
  hardware models and layouts.
- `probe flash --device N --pattern strobe|pulse|steady [--seconds S] [server flags]` runs one
  device through the service's own path (owner check, record before the change, signals,
  identity-verified restore, auto-save rule) and prints only the restore counts. It refuses while
  a restore record exists, and takes the single-instance lock.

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
| L5 | Flash wear | `SAVEMODE` is never sent; auto-saving modes are held steady |
| L6 | Network exposure | Loopback-only in code; `--server-host 127.0.0.1` recommended; `soos-remote` stays `AF_UNIX` |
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
