# Walkthrough 417 — Intruder alarm Part 5: the UPower keyboard backlight blinks too

- **Date**: 2026-12-13
- **Issue**: GitHub #743 follow-up (Part 3b §3b.0 item 6) — **Branch**: `feat/lights-upower-keyboard`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 5 (revision 3, §5.0 to §5.15, binding;
  plan evaluation APPROVED); audit `AI/auditor_constraints_intruder_alarm_5.md` (constraints 1 to
  31, CLEARED); red contract `29a29f54`
- **ADR**: 2026-12-13 "UPower Keyboard Backlight Fallback of soos-lights in the New
  soos-kbd-backlight Crate"; pointer line appended to ADR 2026-12-12 "Intruder Alarm Lights
  Through OpenRGB"
- **Matrix criteria**: ITA55, ITA56, ITA61 (verified); ITA57 to ITA60 (implemented, host evidence
  E-K1 probe done, its live-signal part owed by the owner, E-K2 to E-K4 pending a laptop with a white UPower backlight, QK2)
- **Number**: 416 went to PR 4b (`416_intruder_lock_widget_vignette.md`, #831, now on
  `origin/main`); 417 is free there.

## 1. Context

The owner's decision of 2026-12-12: "make it blink anyway if OpenRGB isn't supported". A white
keyboard backlight that OpenRGB does not drive now blinks through UPower
(`org.freedesktop.UPower.KbdBacklight`) while the alarm flashes, and gets its previous level back.
Owner ruling QK1 (2026-12-13): **both keyboards blink**. In `auto` only a driven OpenRGB
laptop-type device (type 19, the Asus TUF controller that writes the very `asus::kbd_backlight`
LED UPower exposes) suppresses the UPower blink; an OpenRGB keyboard of type 5 (the Wooting, the
Legion's ITE keyboard) never does.

## 2. The crate decision

A new small adapter crate `crates/kbd-backlight` (package `soos-kbd-backlight`, library only,
`#![forbid(unsafe_code)]`, `thiserror` and `nix`, both already locked) instead of a module of
`soos-lights`: the D-Bus wire subset is a protocol and the UPower object model a platform adapter
(AGENTS.md "Crate Granularity"). Not `zbus`: in this workspace it is declared with the `tokio`
feature, and resolver 2 unifies features, so it would put Tokio into the Tokio-free
`soos-lights`. `rustbus` (a new external tree), `dbus` (libdbus FFI), a `busctl` subprocess
(up to 6.7 spawns per second, `PATH`-dependent on NixOS) and hosting in `soos-remote` (past the
size threshold, and the restore would depend on another service) were rejected. `nix` gives the
bounded connect (`socket`, `setsockopt(SO_SNDTIMEO)`, `connect`) as safe functions.

## 3. Host facts (§5.0, read on the owner's host)

UPower 1.91.3: `GetMaxBrightness`, `GetBrightness`, `SetBrightness(i)` on
`/org/freedesktop/UPower/KbdBacklight/<led>`; `EnumerateKbdBacklights` answers `ao 0` (UPower
present, no keyboard backlight: the Legion keyboard is RGB). No polkit action for the keyboard
backlight. Only root may own `org.freedesktop.UPower`. The default system bus policy lets any uid
send unicast signals to our connection (threat K11). `systemd-backlight` saves a `*kbd_backlight`
level at shutdown, so a reboot during the blink comes back at 0 or the maximum (hence the durable
record and the replay).

## 4. Change

- **`soos-kbd-backlight`** (`Docs/KBD_BACKLIGHT_CRATE.md`):
  - `wire.rs`: the five calls byte-exact with `NO_AUTO_START`, serials that wrap to 1; the reader
    classifies every message from the 16-byte fixed header (`u64` checked arithmetic), streams
    every non-reply and every stray reply through one 4 KiB stack buffer against the 1 MiB skip
    cap (decided before reading on), parses replies only (version 1, field array ≤ 4 KiB in a
    stack buffer, known fields type-checked, `UNIX_FDS` refused, unknown fields only with one
    basic type, strings ≤ 255 B), allocates the matched body only after the 64 KiB check, and
    maps error names by exact compare. `write_all_until` sets the write timeout before each write.
  - `sasl.rs`: `AUTH EXTERNAL <hex of the decimal uid>`, the `OK <32 hex>` line read byte by byte
    under the connect deadline (≤ 512 B; a bare `\n` or an end of stream in a line is `Auth`).
  - `client.rs`: the bounded connect (`SO_SNDTIMEO` = the remaining budget rounded up to at least
    1 µs, because a zero `timeval` means no timeout; `EINTR` retried on a fresh socket), a
    deadline reader that recomputes the remainder before each `read`, `Hello`, absolute per-call
    deadlines `min(now + 500 ms, set_deadline)`, poisoning after `Timeout`, `Protocol` or
    `Closed`, the value bounds and the legacy enumeration fallback.
  - `fake_bus.rs` (feature `fake-bus`, dev-only): blocking reads, the call timestamped as soon as
    it is read, scripted delays before every answer (errors included, A-8), 20 ms stop slices,
    detached connection threads, so a drop never waits for a 2–3 s delay.
- **`soos-lights`** (`Docs/LIGHTS_CRATE.md` section 11):
  - `kbd.rs`: the decision (`drives_laptop`, `kbd_wanted`, `resolve_mode`); `run_kbd_driver`
    (transitions only; every wait through the injected clock to the exact boundary or gap end,
    `min(next_event, now + 100 ms)`; the next start not before `last + 101 ms` on the injected
    clock, read right before the write; slow-EC switch to the pulse after three round trips over
    100 ms measured with `Instant`; one reconnect and retry, then dropped; `Denied` fail-safe);
    `KbdActivation::start` (2 s bound, repeated paths skipped, capture, carry, the record durable
    before any driver thread); `deactivate` (stop, bounded join, one fresh connection per
    backlight in parallel within 3 s, read first, set and verify with one retry, one writer of the
    record); `recover_kbd_record` (the §5.5 table, one `Denied` WARN per run); `probe_lines`,
    `flash_one`; `Drop` raises the stop flag.
  - `kbd_record.rs`: `lights-kbd.json` (≤ 8 entries, ≤ 16 KiB, unique valid paths, level in
    `0..=max`), over the new `record.rs` helpers `write_bytes_file` / `read_bytes_file`, which
    `write_record_file` / `read_record_file` now call (no behaviour change; `record_tests` and
    `base_copy_tests` pass unmodified).
  - `lifecycle.rs`: `Found.device_type`, `Activation::drives_laptop` (driven devices only) and
    `request_stop`; the loop keeps `Active { openrgb, kbd }`, tries the keyboard once per live
    period after the OpenRGB attempt of the same tick (before the existing `continue`), hands
    over to an OpenRGB laptop controller, ends both activations with both stop flags first, and
    replays the keyboard record at startup and on the idle tick with the base copy's back-off;
    `run`'s panic path restores both, each in its own `catch_unwind`.
  - `cli.rs` / `probe.rs` / `overrides.rs`: `--keyboard-backlight auto|on|off` (78 on a missing,
    bad or duplicate value), the pinned `SYSTEM_BUS_SOCKET` (service, `probe kbd-list`,
    `probe kbd-flash` only), `probe kbd-list` and `probe kbd-flash` (arguments and any file at
    the record name checked before any bus connection), the `[keyboard_backlight]` table.
- **NixOS** (`nix/module.nix`): `services.soos.lights.keyboardBacklight`
  (`lib.types.enum [ "auto" "on" "off" ]`, default `"auto"`) appends `--keyboard-backlight <v>`
  only when not `"auto"`; the OpenRGB-disabled warning now says that without the server only a
  UPower keyboard backlight blinks. `packaging/soos-lights.service` is unchanged.
- **Docs**: `Docs/KBD_BACKLIGHT_CRATE.md` (new), `Docs/LIGHTS_CRATE.md` (banner, dependencies,
  modules, command line, uninstall leftover `lights-kbd.json`, the two probes, section 11),
  `Docs/NIXOS.md`, `Docs/REMOTE_COMPANION.md` (room lights), the AGENTS.md and
  `AI/ARCHITECTURE.md` trees, the project-facts crate map, the ADR, the matrix.

## 5. Migrations (spec §5.10, in the red contract `29a29f54`, unchanged here)

`test_lights_dependency_set_is_exact` gains `soos-kbd-backlight`;
`test_business_crates_forbid_unsafe_code` gains `kbd-backlight` (project facts: 37 crates); the
test `Options` literals gain `kbd: KbdOptions::default()` (keyboard path disabled); the four
binary spawn helpers pass `--keyboard-backlight off` (their temporary `XDG_STATE_HOME` has no
record, so no connection); the `RunArgs` literal of `test_ita42_cli_defaults` gains
`keyboard_backlight: None`. No test was modified, weakened or deleted in Phase 4.

## 6. Verification

- `soos-kbd-backlight` `tests/it`: 75/75; `soos-lights` `kbd_tests`: 78/78. The determinism gate
  of the audit: each binary run **10 times, unfiltered**, every run green (75 × 10, 78 × 10).
- Every other `soos-lights` suite green (`cli`, `developer`, `probe`, `review` with their
  migrations; `record_tests` and `base_copy_tests` unchanged after the helper refactor).
- `soos-invariants` filters `kbd` and `lights`: green.
- Nothing in this work touched the real system bus or played a sound: every bus is the fake in a
  temporary directory, and no test runs `probe kbd-list` or `probe kbd-flash` with valid
  arguments.

## 7. Build timings (AGENTS.md "Crate Granularity")

`cargo build --locked --timings -p soos-lights`, dev profile, each in a fresh target directory
(no release build; `origin/main` `336bd88a` from `git archive` vs this branch), same host:

| | Units | Wall | Critical path |
|---|---|---|---|
| Before | 67 | 7.68 s | `proc-macro2` → `syn` → `serde_derive` → `serde` → `toml_edit` → `toml` → `soos-lights` lib (0.96 s) → bin |
| After | 68 | 7.75 s | the same chain; `soos-lights` lib 1.22 s |

`soos-kbd-backlight` builds in 0.26 s in parallel (it starts at 3.6 s, off the critical path).
The path is unchanged; the lib grows by about 0.26 s with the new modules. The whole-workspace
critical path is not affected (a leaf library with two locked dependencies).

## 8. Host evidence

- **E-K1** (owner's host), two parts:
  - **Probe, done 2026-12-13** by the orchestrating session with the branch build
    (`target/debug/soos-lights probe kbd-list`, read-only on the system bus, nothing written,
    nothing audible): printed `upower keyboard backlights: 0` and exited 0, as specified for this
    host (UPower 1.91.3, no `KbdBacklight` object; the Legion keyboard is RGB through OpenRGB).
  - **Live signal, owed (owner)**: a hand-written live signal file (as E5, never the siren)
    flashes the OpenRGB devices as before and logs one INFO `no keyboard backlight`. It drives the
    owner's lights, so it waits for the owner.
- **E-K2 to E-K4** (pending, QK2): a laptop with a white UPower backlight — the visible 150/750
  blink and the restore, `kill -9` during the blink then the replay, a reboot during the blink
  then the replay after `systemd-backlight`.

## 9. Residuals

K5 (record deleted or UPower absent over seven days), K8 (a type-5 controller writing the same
LED would double-drive; `mode = "off"` is the escape), K9 (desktop power managers and OSDs), K11
(cross-uid signal flood; the record and the replay cover it), and the documented carry and replay
false positives (a user level of exactly 0 or the maximum).

## 10. Candid review follow-ups (review `5510daa8`)

- `flash_one` restored over the probe's listing connection, which can idle for the whole flash
  (up to 600 s); it now restores on a fresh connection under `KBD_RESTORE_DEADLINE_MS`, as the
  service path (C22). New test `test_ita60_l11_flash_one_restores_over_a_fresh_connection` (the
  fake closes every connection at its fifth call, so the listing connection is gone): red before
  the fix, green after.
- The single record date: kept (the format has no per-entry date and `KbdRecordEntry` is
  `deny_unknown_fields`); a fresh entry written beside a carried or kept one inherits the older
  date. Documented in `Docs/LIGHTS_CRATE.md` section 11 and the ADR.
- The `kbd K: unreadable (<LED name>)` line of `probe kbd-list` is documented in section 9; the
  `KbdDriverOutcome::Denied` doc comment now says that any denied write returns it.
- `kbd_tests` (now 79 tests) rerun 10 times unfiltered after the fix.

