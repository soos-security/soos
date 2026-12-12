# Walkthrough 405 — Intruder alarm part 3: the `soos-lights` OpenRGB helper

- **Date**: 2026-12-12
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-lights`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 3 (§3.0 to §3.14) with Revisions 9 and 10
  and the round-3 reading note; audit `AI/auditor_constraints_intruder_alarm_3.md` (C1 to C37);
  red contract `695fd0e`
- **Matrix criteria**: ITA36 to ITA42; ADR 2026-12-12 "Intruder Alarm Lights Through OpenRGB in
  the New soos-lights Crate"
- **Number**: 404 is the last walkthrough on `main` (`404_setup_root_phase_retry.md`).

## 1. Context

Parts 1 to 2b ring the PC and flash a lock-screen vignette while the intruder alarm flashes. The
owner decided on 2026-12-12 that every RGB device the local OpenRGB server sees (his Legion 7 Gen 10
`048d:c197`, a G502 X PLUS, a Wooting 60HE v2, a Lightspeed receiver) flashes red too, and gets its
previous lighting back afterwards, from a separate user service so that `soos-remote` stays
`AF_UNIX`-only.

## 2. Change

- **`soos-intruder`** (C28): `alarm_signal::read_alarm_signal(dir, uid)` (`O_NOFOLLOW |
  O_NONBLOCK | O_CLOEXEC`, regular, owner, not group- or other-writable, bounded, `None` on any
  error) and `strobe::steps(reduced)` built from the strobe constants with a `const` sum check.
- **New crate `crates/lights` (`soos-lights`)**, lib plus bin, `#![forbid(unsafe_code)]`, the nine
  workspace dependencies of §3.1 (no `Cargo.lock` package added besides `soos-lights` itself):
  - `sdk::codec` (C1, C2, C7): a slice cursor that never indexes; every count is checked against
    its bound and the bytes left before any allocation; `matrix_len` is 0 or exactly `8 + 4·h·w`
    with `h·w` in `u64`; byte-exact encoders; no negative mode index; `SAVEMODE` absent.
  - `sdk::transport` (C3 to C5, C8): `TcpStream::connect_timeout(&endpoint.socket_addr(), …)` is
    the only connect site; an absolute reply deadline (never a zero read timeout), `Interrupted`
    retried, `Ok(0)`/reset/abort/broken pipe are `Closed`; a reply must carry the request's packet
    id and device index (a new `SdkError::Unexpected`); a `broken` flag after every desynchronizing
    error; an optional limit that clips every operation (the restore deadline).
  - `sdk::owner` (C9, C10): bounded reads of both tables, a missing `tcp6` is an empty table,
    strict field parsing, every LISTEN on the port owned by the expected uid.
  - `driver` (C11, C15, C16, C18): Direct then the first per-LED mode, Static then the first
    mode-colour mode, auto-saving modes last and always `steady`; absolute deadlines from one
    origin; the stop flag checked before every write; one reconnect, then `Dropped`.
  - `record` (C23 to C25): SHA-256 identities, in-house lowercase hex, the atomic 0600 write with
    unique temp names (pid, nanos, a process counter), bounded owner-checked reads, matching, and
    `replay_decision` with future-dated records dropped.
  - `overrides` (C29): the Revision 10 read rule and the XDG path rule.
  - `lifecycle` (C6, C9, C12 to C14, C17, C19 to C22, C26): see §3.
  - `cli` and the private `probe` module (C21, C27, C29 to C31): exit codes, `flock` on
    `soos-lights.lock`, a fixed-line panic hook, `probe list` (redacted capture only) and
    `probe flash` through the service's own activation.
- **Unit, NixOS, packaging** (C32 to C34): `packaging/soos-lights.service` (the §3.8 lines plus
  `RestrictNamespaces`, `LimitCORE=0`, `UnsetEnvironment=RUST_LOG`, `Documentation=`);
  `services.soos.lights.{enable,port,reduceMotion}` and the two OpenRGB warnings in
  `nix/module.nix`; `scripts/install.sh` installs the binary and the user unit (ExecStart rewritten,
  prefix validated, never enabled), `scripts/uninstall.sh` removes them, Arch and RPM ship them,
  Debian gets `dh_installsystemduser --no-enable`; `nix/package.nix` already installs every
  workspace binary.
- **Docs** (C35): `Docs/LIGHTS_CRATE.md` (new, photosensitivity warning first, residuals R-1 to
  R-6), `Docs/REMOTE_COMPANION.md` §2n, `Docs/NIXOS.md` §5b "soos-lights", `Docs/INTRUDER_CRATE.md`,
  `Docs/README.md`, the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`, the project-facts
  crate map, the ADR and matrix rows ITA36 to ITA42.

## 3. Design points worth knowing

- **Write confirmation (deviation from C15's "no extra wait").** OpenRGB answers neither
  `UPDATELEDS` nor `UPDATEMODE` and closes the connection on a refused one. Without a reply, the
  close is only seen on a later write, after frames were lost, and the contract test
  `test_ita39_closed_connection_reconnects_once_then_continues` (all six red frames must reach the
  server around one reconnect) failed 5 times out of 5 with a non-blocking peek. Each frame is
  therefore followed by a `REQUEST_PROTOCOL_VERSION` round trip with the same client maximum (the
  server keeps the negotiated version); a step counts as sent only once confirmed, so a failed
  step is retried on the new connection. The reply also surfaces `DEVICE_LIST_UPDATED`
  deterministically (C15). It measures nothing and never changes a pattern; a stalled server only
  delays its own device, which then joins at the current step. Side effect: OpenRGB 1.0rc3 calls
  `ClientInfoChanged()` for every `REQUEST_PROTOCOL_VERSION`, so each confirmation also notifies
  the server's client-list listeners (about 8 times per second per strobing device).
- **C16 versus the contract.** C16 asks for `Plan::Skip` when a mode-colour mode has
  `colors_max == 0`; the pinned test `test_ita38_plan_custom_mode_only_without_qualifying_mode`
  expects a `ModeColor` plan for such a mode (`fixtures::mode` leaves `colors_max` at 0). The mode
  is driven, and an empty colour vector gets `max(colors_min, 1)` entries, capped at `colors_max`
  only when it is not 0.
- **C11 narrows QL1**: a Static-only device whose Static mode auto-saves stays steady red instead
  of pulsing (one write at the start, one at the restore), with one INFO line. The owner is to be
  informed; the ADR records it.
- **C13 is applied strictly**: when any check of the stored mode fails (index, parse, name, LED
  count), nothing at all is written to that device and it stays in the record.
- **C26b without a separate replay at activation (deviation)**: C26b asks for one bounded replay
  first; matched kept entries replace the fresh
  snapshots (the device is about to flash anyway, so a replay first would be undone at once);
  unmatched kept entries stay in the new record; `written_unix_ms` keeps the oldest time. A kept
  record with another port or protocol, or outside its age window, is not carried.
- **Candid review follow-ups**: a header refusal, short read or deadline now always marks the
  connection broken, so the listing reconnects once (C5, C6); a full-identity match must be
  unique on both sides; each driver connection re-reads its device before its first change
  (identity, mode index below the mode count, mode name, LED count), and a `DEVICE_LIST_UPDATED`
  skipped during that negotiation or re-read triggers one more re-read, then a drop; the RPM lists
  the binary and the unit in `%files`.
- **Restores** run in scoped threads, all I/O clipped to the 5 s deadline, after one owner check
  in the calling thread; a device whose driver has not ended by the deadline is not touched.
- **Activation retry**: a refused server or an old protocol waits for the next activation edge
  (one WARN); an unavailable server or a failed record write is retried every 5 s while the signal
  stays live.

## 4. Verification

- `cargo test --locked -p soos-intruder --all-features`: all pass (lights seam 11 of 11).
- `cargo test --locked -p soos-lights --all-features`: all pass — cli 9, codec 47, driver 19,
  lifecycle 30, overrides 16, owner 12, record 20, transport 14, signal wiring 1, developer 11, unit
  1. The contract tests are unchanged (`git diff 695fd0e -- crates/lights/tests crates/intruder/tests`
  shows only the new `developer_tests.rs`).
- Developer-added tests (additive, as the audit asks): C4 `test_ita37_reply_with_another_id_or_device_is_refused`,
  C10 `test_ita37_missing_tcp6_is_an_empty_table`, C11 `test_ita38_auto_saving_mode_color_device_held_steady`,
  C13 `test_ita40_replay_never_sends_mode_index_at_mode_count`, C14
  `test_ita40_device_shuffle_mid_flash_restores_each_device_by_identity`, C19
  `test_ita40_driver_in_negotiation_is_awaited_before_the_restore`, C25
  `test_ita40_future_dated_record_dropped`, C26 `test_ita40_kept_record_carried_into_the_next_activation`,
  C27 `test_ita42_second_instance_exits_78`, C34 `lights_contract::test_lights_setup_never_enables_the_unit`.
- `cargo clippy --locked -p soos-lights -p soos-intruder -p soos-invariants --all-targets
  --all-features -- -D warnings`: clean; `cargo fmt --all -- --check`: clean;
  `grep -rnE '\.unwrap\(|\.expect\(|panic!|unreachable!' crates/lights/src`: nothing.
- Invariants (`-- lights intruder maintainer forbid packaging nix matrix walkthrough decision
  docs readme`): every lights invariant passes; the one remaining failure,
  `packaging_ownership_contract::test_install_build_as_root_drops_to_invoking_user_or_refuses`,
  fails identically with the `main` version of `scripts/install.sh` (pre-existing on this NixOS
  host).
- **Flakiness run (C36)**: `cargo test --locked -p soos-lights --all-features` ran 20 times in a row: 20 of 20 green; then 5 times under CPU load (`nproc` × `yes > /dev/null`, no other build): 5 of 5 green. `/proc/net/tcp` grew from 185 to about 650 lines (`TIME_WAIT` of the earlier runs) and stayed there, well below `MAX_PROC_LINES` (R-1). No timing assertion failed, so nothing goes back to the tester. After the candid review follow-ups, 10 more consecutive runs: 10 of 10 green.
- **NixOS module** (C33), evaluated from a copy of the tree without `target/` and `.git/`
  (walkthrough 315), with `services.soos.enable`, `services.soos.lights.enable`,
  `reduceMotion = true`: with `services.hardware.openrgb.enable` and the stock unit, `warnings` is
  the listener warning; with the `--server-host 127.0.0.1` override, `warnings` is empty; with
  OpenRGB disabled, it is the server warning. `ExecStart` is
  `<soos>/bin/soos-lights --port 6742` and the environment carries `SOOS_REDUCE_MOTION=1` only when
  `reduceMotion` is true. `/etc/nixos` was not touched.
- **Build timings**: `cargo build --locked --timings -p soos-lights` after `cargo clean -p soos-lights -p soos-intruder`, with every third-party dependency already built: `Finished` in 2.05 s for both crates (dev profile). `soos-lights` is a leaf binary: it depends only on `soos-intruder` and third-party crates the workspace already builds, and nothing depends on it, so it runs in parallel with the long chains (`soos-remote`, `soos-daemon`, `soos-gui`) and the workspace critical path is unchanged before and after. A full workspace `--timings` build before and after was not run on this 16 GB host (one heavy build at a time).

## 5. Still owed (host evidence)

- **P1** (§3.9, coordinator on the owner's host after a rebuild): `soos-lights probe list`, the
  visual strobe and pulse check per device and the resulting `lights.toml`, `systemd-analyze
  --user security soos-lights`, a deliberate non-loopback connect, the observed OpenRGB listener
  before and after `--server-host 127.0.0.1`, and `AUTOMATIC_SAVE` per device (E12). Committing
  any `--capture --redact` fixture needs the owner's recorded approval.
- E13 (a real alarm with every device in step and the exact lighting back), E14 (`kill -9` during
  a flash, then restore by the restart) and E15 (`systemctl --user stop` during a flash).
- Recommended follow-up from the audit (R-1): revisit `MAX_PROC_LINES` (4096) with a streaming
  parse; a busy host can exceed it and the lights then never start.
