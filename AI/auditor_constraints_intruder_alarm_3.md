## Audit Constraints — Issue #743, Part 3 (lights: `soos-lights`, OpenRGB)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` "Part 3 — Lights (`soos-lights`, OpenRGB)"
(§3.0 to §3.14), with Revisions 9 and 10 and the round-3 reading note (binding). Owner decisions
(binding): strobe every OpenRGB device through the local SDK server (owner host runs it with
`--server-host 127.0.0.1`); a separate user helper (`soos-remote` stays `AF_UNIX`-only); Static-only
devices pulse at 1 Hz (QL1); `scripts/setup.sh` never enables the unit by default (QL2).

Red contract: commit `695fd0e` and its stubs. Checked on 2026-12-12 with
`nix develop --command cargo test --locked -p soos-lights -p soos-intruder --all-features`:
the contract compiles with zero warnings and fails for the right reason:
- `lights_seam_tests`: 6 failing, 5 passing;
- `cli` 9/9, `codec` 38/47, `driver` 17/19, `lifecycle` 29/30, `overrides` 13/16, `owner` 11/12,
  `record` 18/20 and `transport` 13/14 failing;
- `signal_wiring` is killed by its own SIGTERM, because the stub registers no handler.

`Cargo.lock` gains only the `soos-lights` package entry; no third-party package is added. The
`proptest = "1"` dev-dependency follows the existing crates' convention.

### Facts re-verified in the OpenRGB 1.0rc3 sources (`/nix/store/n09krqvngbwpkar40marx95djx265dmz-source`)

- F-1. Header, packet ids, `OPENRGB_SDK_PROTOCOL_VERSION 5`, host `"0.0.0.0"` and port 6742:
  `NetworkProtocol.h:25-89`. The `MODE_FLAG_*` and `MODE_COLORS_*` values in `codec.rs` match
  `RGBController.h:40-73`.
- F-2. `ProcessRequest_ClientProtocolVersion` (`NetworkServer.cpp:1019`) stores
  `min(client value, 5)` per connection. `SetModeDescription` parses `UPDATEMODE` with that stored
  version. A connection that has not negotiated is parsed as **version 0**, without the brightness
  fields, which corrupts the server's mode. Every connection must therefore negotiate before its
  first change packet (C12).
- F-3. **Upstream off-by-one** in `SetModeDescription` (`RGBController.cpp:1386`):
  `if((size_t)mode_idx > modes.size()) return;` then `&modes[mode_idx]`. A `mode_idx` equal to
  `modes.size()` writes out of bounds in the root server. The client must never send it (C13).
- F-4. `SetColorDescription` ignores a count above `colors.size()`, and partially overwrites with a
  smaller count.
- F-5. `REQUEST_CONTROLLER_DATA` for an index ≥ the device count gets **no reply** (the request
  times out). `DEVICE_LIST_UPDATED` (100) is sent to **every** client connection when the list
  changes (`NetworkServer.cpp:99-107`). After a change, device **indices shift**.
- F-6. `UpdateLEDs` and `UpdateMode` only set flags. `DeviceCallThreadFunction` applies the mode,
  then the LEDs, in one pass, and merges pending updates (`RGBController.cpp:2051-2142`).
  `SetCustomMode` only changes the server's `active_mode` and writes no hardware.
- F-7. `UPDATEMODE` replaces the **whole** server-side mode record, flags and name included. The
  flash therefore leaves the flash mode (Direct with its brightness at the maximum) and the
  per-LED colour buffer modified on the server, whenever the previous mode was not that mode. That
  state is in memory only: `SAVEMODE` is never sent. This is a residual (R-3).

### Judgement of the tester's interpretations

The red commit does not number its 7 ambiguities. These are the interpretation choices found in the
test comments and assertions, and the verdict on each. "Ambiguity 4" in the brief, the signal reader
owner/mode check, is I-1.

| # | Interpretation in the contract | Verdict |
|---|---|---|
| I-1 | `read_alarm_signal` also refuses a group- or other-writable file (0620, 0602, 0666); §3.6 names only the owner | **Accepted.** Fail-off, and `write_alarm_signal` always writes 0600. The rule matches the doc comment ("not group- or other-writable"). Group- or other-*readable* is not refused; no test needs it |
| I-2 | A controller with 0 modes is a codec refusal (no valid active mode) | Accepted. It cannot be driven and is never touched |
| I-3 | `matrix_len == 8` with `h = w = 0` is an empty matrix | Accepted: `8 + 4·0`, which is what the server emits |
| I-4 | `MAX_PROC_LINES` counts the header line (4096 entries plus the header are refused) | Accepted as the contract, but see R-1: it is a false-refusal risk on busy hosts |
| I-5 | Any malformed line in either proc table refuses the check | Accepted (fail-closed) |
| I-6 | `WARN_OVERRIDE_AMBIGUOUS` only when an override entry matches two or more devices; identical devices without an entry warn nothing | Accepted |
| I-7 | Restore verify: exactly one retry (`UPDATEMODE` ×2), then WARN and keep | Accepted |
| I-8 | The record read requires `mode & 0o077 == 0` (0644 → `InsecureMode`), while `lights.toml` accepts 0644 | Accepted: the record is the helper's own 0600 file |
| I-9 | `steady` sends one red frame and nothing else (no black frame, no repeat after a reconnect) | Accepted |
| I-10 | The §3.11 test 1 "P1 fixtures" are replaced by synthetic devices modelled on the driver sources | Accepted for Phase 2. Real P1 captures are added only `--redact`ed and only with the owner's recorded approval (C30) |
| I-11 | `step_position` before the origin is step 0 | Accepted |

### Audit Constraints — Issue #743 part 3

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| **Codec and transport (hostile or garbled server)** ||||
| C1 | Zero `unwrap`/`expect`/`panic!`/`unreachable!`/indexing/unchecked arithmetic in `crates/lights/src` (workspace lints). All parsing is done by a slice cursor that returns `Truncated` and never indexes. Size math uses `checked_*` in `u64`/`usize`, including `matrix_len == 8 + 4·h·w` with `h·w` checked. | `src/sdk/codec.rs` (all), the whole crate | `cargo clippy -D warnings`; `grep -rnE '\.unwrap\(|\.expect\(|panic!|unreachable!' crates/lights/src` = 0; proptests (test 2) |
| C2 | Every count and length is checked against its bound **and** against the bytes left (`count × min_elem_size ≤ remaining`) before any `Vec::with_capacity` or allocation. `data_size > MAX_PACKET_BYTES` is refused from the header alone, before any body read. | `codec::parse_controller`, `parse_mode_record`, `Header::decode`, `transport` reply read | `test_ita36_*_bound`, `test_ita37_oversized_reply_refused_before_reading`, proptests |
| C3 | Reply wait: one absolute deadline of `REPLY_TIMEOUT_MS` from the send, covering header, body and skipped packets. Each read's timeout is the remaining time, and a remaining time of zero is `Timeout`: never `set_read_timeout(Some(ZERO))`, which is EINVAL. `TimedOut` and `WouldBlock` map to `Timeout`. `Ok(0)`, `ConnectionReset`, `ConnectionAborted` and `BrokenPipe` map to `Closed`. `Interrupted` is retried within the deadline. | `transport::Connection` (private read helper) | `test_ita37_silent_*`, `trickling_*`, `closed_connection_is_closed_error` |
| C4 | Reply matching: the reply's `packet_id` must equal the request's id, and for controller data its `device_index` must equal the request's. Only id 100 is skipped, at most `MAX_SKIPPED_PACKETS`; its body is read and discarded, but only when `data_size ≤ MAX_PACKET_BYTES`, within the same deadline. Any other unexpected id is a refusal, never a skip. | `transport::Connection` | review, plus a developer-added unit test (additive) |
| C5 | After any transport or framing error (`Timeout`, `Closed`, `Io`, `TooManyUnsolicited`, `TooLarge`, `BadMagic`, or a failed or partial `write_all`), the connection is **discarded**: the stream is desynchronized. A body that was fully read but failed to parse (a codec refusal of a complete packet) leaves the stream in sync, and the connection may continue (the garbled-device path). | `transport`, `lifecycle::activate`, `driver::run_driver` | `test_ita39_garbled_device_skipped_others_continue`; review |
| C6 | Activation control connection: after a transport error while listing, do at most **one** reconnect (owner check plus negotiate) to read the remaining controllers, or proceed with the controllers already read. The activation's I/O stays bounded by `CONNECT_TIMEOUT_MS + REPLY_TIMEOUT_MS × (2 + MAX_CONTROLLERS)` per connection attempt. There are no unbounded loops. | `lifecycle::activate` | review; `test_ita39_garbled_device_skipped_others_continue` |
| C7 | Encoders are byte-exact. The leading `u32` size of `UPDATELEDS` and `UPDATEMODE` equals the header's `data_size`. Every string is encoded with its NUL. `SAVEMODE` (1102) never appears in code. | `codec::encode_*` | tests 1; invariant `test_lights_no_device_node_and_no_savemode` |
| **Loopback and listener owner** ||||
| C8 | The only connect site is `TcpStream::connect_timeout(&loopback_addr(port, ipv6), 500 ms)`. `loopback_addr` returns `SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST) | IpAddr::V6(Ipv6Addr::LOCALHOST), port)`. Never a name, a `ToSocketAddrs` or a string. `TCP_NODELAY` and the 1000 ms read and write timeouts are set right after the connect. | `transport::loopback_addr`, `Connection::connect` | `test_ita37_loopback_address_builder_both_families`; invariant `test_lights_transport_is_loopback_only_in_code` |
| C9 | The owner check runs **before the first request of every connection opened by the main thread**: activation, the reconnect of C6, every restore and every replay attempt. It is not run on driver connections: the pinned `DriverSpec` carries no uid, which is residual R-2. A refusal on activation is `ActivationError::ServerRefused` with exactly one WARN `WARN_SERVER_NOT_OWNED` for `NotOwned`. `NoListener`, `TooLong`, `Malformed` and `Io` each get their own fixed WARN text, so a false refusal (R-1) can be diagnosed. | `lifecycle::activate`, the restore and replay paths, `owner::check_server_owner` | `test_ita37_listener_owner_refusal_before_any_request`; review |
| C10 | Proc tables: read each file through `take(MAX_PROC_LINES × (MAX_PROC_LINE_BYTES + 1) + 1)` and parse line by line. A **missing `/proc/net/tcp6`** (`ENOENT`: IPv6 disabled with `ipv6.disable=1`) counts as an empty table, not `Io`. Fields are split on ASCII whitespace; `uid` is the 8th field; `st` must be `0A`; the port is the 4 upper-case hex digits after the last `:`. The local address is compared exactly against the six forms of §3.3, in the kernel's host-order (little-endian) spelling. | `owner::check_server_owner`, `check_listeners` | test 5 (`owner_tests`); plus a developer-added unit test for the missing-`tcp6` case through an internal `fn` that takes `Option<&str>` (additive) |
| **Mode choice, flash and device safety** ||||
| C11 | **Flash-memory wear (L5)**. A flash mode carrying `MODE_FLAG_AUTOMATIC_SAVE` is never driven by repeated writes. Per-LED choice: prefer `Direct` without the flag, then the first per-LED mode without it. If only auto-saving per-LED modes qualify, or the mode-colour mode auto-saves, the device runs `Pattern::Steady` whatever its default or override: one write at the start and one at the restore. Write one INFO line, a fixed text plus the index. Why: OpenRGB applies each `UPDATEMODE` and `UPDATELEDS` to the hardware, and under Part 2b the flash can last hours (2 writes/s on a mode-colour device is about 7 200 flash writes per hour). No current test has an auto-saving flash mode (the Legion's auto-saving `Static` is never chosen), so this is test-compatible. It narrows QL1 for auto-saving Static-only devices only: record it in the walkthrough and the ADR, and tell the owner. | `driver::choose_plan`, `driver::effective_pattern` (or the lifecycle call site), `Docs/LIGHTS_CRATE.md` | all driver tests stay green; a developer-added test with an auto-saving Static-only device: one red `UPDATEMODE`, then nothing (additive) |
| C12 | Every connection (control, driver, reconnect, restore, replay, probe) sends `REQUEST_PROTOCOL_VERSION` and `SET_CLIENT_NAME` before any other packet (F-2). A driver or restore connection whose negotiated version differs from the activation's or the record's `protocol` sends no change and treats the device as failed. | `transport::Connection::negotiate`, `driver::run_driver`, restore and replay | `test_ita37_negotiate_sends_version_then_name`; `test_ita40_activation_writes_record_before_first_change` (packet order); review |
| C13 | **Never send `UPDATEMODE` with a mode index ≥ the `modes.len()` of the controller as last read on that server** (F-3, upstream root-server OOB). Restore and replay re-read the controller first and also require: the stored mode record parses under the record's protocol; its name equals the current mode's name at that index; and the colours length equals the current LED count. Otherwise the `UPDATELEDS` step is skipped, the device counts as failed and stays in the record. A negative index is never encoded. | restore in `lifecycle` (deactivate, panic path, `recover_once`), `record::match_record` callers | developer-added replay test with a record `mode_index == modes.len()`: no `UPDATEMODE`, record kept (additive) |
| C14 | **Never apply a snapshot to the wrong device.** Before any restore write (deactivation, panic path, replay), re-read the controller at the snapshot's index and compare its full identity hash. On a mismatch, enumerate (count plus each controller) and match with `record::match_record`: full identity, then `id_stable` only when unique in both sets. Index shift after `DEVICE_LIST_UPDATED` (F-5) is the case this covers. | `Activation::deactivate`, panic path, `recover_once` | developer-added lifecycle test: `server.set_devices` swaps two devices mid-flash; each is restored to its own snapshot (additive) |
| C15 | Drivers watch their own socket for `DEVICE_LIST_UPDATED` between steps, with a non-blocking read or peek and no extra wait. On seeing it (after their first change packet), they stop writing and return `Dropped`. The device is restored through C14. A `ModeColor` driver must never keep sending `UPDATEMODE` to an index that may now be another device. | `driver::run_driver` | review; existing driver tests stay green (their unsolicited packets arrive only before the negotiation reply) |
| C16 | The `ModeColor` frame sets every entry of the mode's colour vector to red or black. If the vector is empty, use `max(colors_min, 1)` entries, capped at `colors_max` and `MAX_COLORS`. If `colors_max == 0`, the plan is `Skip`. Only the colours change (and brightness on the `PerLed` path); every other field is copied as parsed. | `driver::choose_plan`, the frame builders | `test_ita38_mode_color_device_pulses_through_update_mode`; `test_ita38_plan_direct_preferred_with_max_brightness` |
| C17 | A `CustomMode` device is in the snapshot and the record **before** `SETCUSTOMMODE`, which changes the server's `active_mode`. It is restored at the end even when it is then skipped after the re-read. | `lifecycle::activate`, deactivate | `test_ita38_skip_and_custom_mode_paths` (record before `SETCUSTOMMODE`); review |
| **Threads, stop and restore on every end path** ||||
| C18 | At most `MAX_CONTROLLERS` driver threads, one connection each. A driver checks the stop flag **before every write** and after every blocking step (connect, negotiate, sleep), and never writes after it has observed stop. Each sleep is at most the current step (≤ 500 ms) or `STOP_POLL_MS` for `steady`, so a driver normally ends within `DRIVER_JOIN_MS`. | `driver::run_driver` | `test_ita38_*` deadlines; `test_ita40_stop_flag_restores_then_returns_zero` |
| C19 | Bounded join without blocking forever: completion is signalled through a channel or flag waited with a timeout. **A device is restored only after its driver has returned.** A driver still inside a negotiation (up to `REPLY_TIMEOUT_MS`) when `DRIVER_JOIN_MS` expires is awaited inside that device's restore thread, within `RESTORE_DEADLINE_MS`. A panicked driver (join `Err`) counts as ended. No driver or restore thread outlives its phase into a new activation. | `Activation::deactivate` | `test_ita40_driver_panic_restores_all_devices`; developer-added test: negotiation delayed 1.8 s, stop at 100 ms, so no change packet after the restore (additive) |
| C20 | Restore threads run in parallel, and every I/O in them is clipped to the remaining overall `RESTORE_DEADLINE_MS`. No write after the deadline. The main thread waits at most the deadline plus a small margin, then joins only finished threads. | `Activation::deactivate`, restore helper | `test_ita40_expiry_restores_and_deletes_record`; `Running::stop` bound in the lifecycle tests |
| C21 | Panic paths. `run` wraps its loop in `catch_unwind(AssertUnwindSafe(..))`. On a caught panic it restores from the in-memory snapshot and returns 1. A process-wide panic hook prints a fixed line without the payload: no server strings can reach journald (C27). The release profile stays `panic = "unwind"` (already pinned). | `lifecycle::run`, `cli::main_with` | `test_ita40_driver_panic_restores_all_devices`; review |
| C22 | SIGTERM and SIGINT only raise the `Arc<AtomicBool>` (`signal_hook::flag::register`); nothing else runs in the handler. The idle loop observes the flag within `SIGNAL_POLL_MS`. A stop seen during or right after an activation deactivates (restores) before return 0. | `lifecycle::install_signal_flag`, `run` | `signal_wiring.rs`; `test_ita40_binary_runs_with_valid_config_and_exits_0_on_sigterm` |
| **Restore record** ||||
| C23 | Write: validate the directory (`symlink_metadata` or an `O_DIRECTORY | O_NOFOLLOW` fstat: owned by `uid`, `mode & 0o077 == 0`). The temp name is unique per attempt (`.<name>.<pid>.<nanos>.<n>.tmp`, as `soos-intruder`'s `create_temp`), `create_new` plus `O_NOFOLLOW | O_CLOEXEC`, mode 0600 at creation. Then write, `sync_all`, rename, and remove the temp on every error. A fixed temp name is forbidden: a SIGKILL would wedge every later activation. | `record::write_record` | `test_ita40_record_file_write_read_delete` (no temp left), `test_ita40_record_symlink_never_followed`, `test_ita40_record_write_failure_touches_no_device` |
| C24 | Read: `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, then fstat (regular, owner, `mode & 0o077 == 0`), read through `take(MAX_RECORD_BYTES + 1)`. Parse: `v == 1`; at most 32 devices; at most `MAX_LEDS` colours; hashes of exactly 64 lowercase hex; `mode` of even length, lowercase hex, length bounded before `from_hex`. No panic on any input. | `record::read_record`, `parse_record`, `from_hex` | test 10; `prop_ita40_parse_record_never_panics` |
| C25 | Replay rule. Besides §3.5, a record with `written_unix_ms > now + RESTORE_MAX_AGE_S` (future-dated: forged or clock jump) is `Drop` with a WARN. The retry loop is also bounded on the monotonic clock: at most `RESTORE_MAX_AGE_S` of retries per record per process. The retry runs every `RESTORE_RETRY_MS` **while idle**, not only at startup. | `record::replay_decision`, `lifecycle::run` | `test_ita40_replay_decision` (unchanged cases); developer-added future-dated case (additive) |
| C26 | Kept-record integrity. (a) After a partial restore, atomically rewrite the record with **only the unresolved devices**, so a later retry never reverts a device the user has changed since. (b) An activation that finds a kept record first tries one bounded replay. Entries still unresolved are **carried forward**: the in-memory snapshot and the new record keep the old entry for that identity instead of a fresh snapshot of the alarmed state, and `written_unix_ms` stays the oldest carried time. (c) Delete the record only when every device is restored. | `Activation::deactivate`, `lifecycle::activate`, `run` | `test_ita40_failed_restore_keeps_record_and_retries`; developer-added test: failed restore, then a new alarm, then success, so the original colours come back (additive) |
| C27 | Single instance. `main_with` (service) and `probe flash` take an exclusive `flock` (`nix::fcntl::Flock`, `LOCK_EX | LOCK_NB`) on `$XDG_RUNTIME_DIR/soos-lights.lock` (`O_NOFOLLOW | O_CLOEXEC`, 0600) for the process lifetime. A held lock exits 78 with a fixed WARN, so two writers never clobber one record. `probe flash` also refuses while a restore record exists. | `cli::main_with`, probe | developer-added cli test: a second binary in the same runtime dir exits 78 (additive) |
| **Signal, configuration, CLI** ||||
| C28 | `read_alarm_signal`: `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`; fstat regular, owner `uid`, `mode & 0o022 == 0`; `take(MAX_ALARM_SIGNAL_BYTES + 1)`; then `parse_alarm_signal`; `None` on every error. Liveness only through `AlarmSignal::is_live(now)` with the wall clock; a time before the epoch is "not live". `steps(false)` is built from the strobe constants with a `const` assertion that the sum is `STROBE_PERIOD_MS`. | `crates/intruder/src/alarm_signal.rs::read_alarm_signal`, `strobe.rs::steps` | `lights_seam_tests` (11) |
| C29 | `lights.toml`: path `$XDG_CONFIG_HOME/soos/lights.toml`, else `$HOME/.config/...`. A relative `XDG_CONFIG_HOME` is ignored, as the XDG specification requires. With neither variable set, there are no overrides. Read rule and every exit-78 case as Revision 10. `toml` deserialization uses `deny_unknown_fields`, and `[devices]` values are matched exactly. Exit codes: 78 for bad arguments, an unusable `$XDG_RUNTIME_DIR` (unset, relative, missing, wrong owner, `mode & 0o077 != 0`), a refused `lights.toml` or a held lock; 0 after a signal; 1 after a caught internal error, once the restore is done. A `SOOS_REDUCE_MOTION` value other than `1` or `0` is treated as unset. Duplicate flags are `Invalid`. | `cli::parse_args`, `main_with`, `overrides::read_overrides` | `cli_tests`, `overrides_tests` |
| **Privacy and probe** ||||
| C30 | Logs (`Log` sink, `StderrLog`, panic hook) carry fixed texts and decimal device indexes only. They never carry a name, vendor, description, serial, location, mode or zone name, a hash, an `io::Error` with a path, or a codec value. `probe list` (interactive stdout, never the `Log` sink) may print the index, type, product name, mode and zone names, flags, LED count and the two hashes. It never prints a serial or location. `--capture` without `--redact` is refused: there is no unredacted capture path. Captured files are created `create_new` 0600 with `O_NOFOLLOW`. P1 fixtures are committed only redacted and with the owner's recorded approval. | `lifecycle`, `driver`, the probe module | `assert_private` in the lifecycle tests; review of the probe |
| C31 | `probe flash` goes through the same owner check, negotiation, record write before the change, SIGINT/SIGTERM flag, identity-verified restore and the C11 auto-save rule as the service. `probe` is never in a unit. | probe module | review; invariant `test_lights_user_unit_lines` (no `probe`) |
| **Unit, NixOS, packaging, docs** ||||
| C32 | `packaging/soos-lights.service` carries every §3.8 line. It also carries, additively and as in `soos-remote.service` (#593/#596): `RestrictNamespaces=yes`, `LimitCORE=0`, `UnsetEnvironment=RUST_LOG` and `Documentation=`. No `Private*`, `Protect*` or `DeviceAllow`. No `PrivateNetwork`: it would make the owner check meaningless. The NixOS unit carries the same set. | `packaging/soos-lights.service`, `nix/module.nix` | invariants `test_lights_user_unit_lines`, `test_lights_nix_module_option_and_warnings` |
| C33 | NixOS: `services.soos.lights.{enable (default false), port (types.port, 6742), reduceMotion (default false)}`, inside the existing `mkIf cfg.enable`. `port` goes to `ExecStart` as `--port`. `reduceMotion` sets `Environment=SOOS_REDUCE_MOTION=1` only when true. The warnings are computed only under `cfg.lights.enable`, and both read through `lib.attrByPath` with safe defaults (`false` and `""`), so evaluation never fails when the openrgb module or unit is absent. The `ExecStart` is flattened with `lib.toList` and `lib.concatStringsSep " "`. The warning text says that without `--server-host` OpenRGB listens on every interface. The soos module never defines `systemd.services.openrgb`. Validate on the owner's `/etc/nixos` flake (P1/E4), never with `nix eval`/`nix build` and `getFlake`/`path:` on the soos repository root. | `nix/module.nix` | invariant `test_lights_nix_module_option_and_warnings`; P1 evaluation record |
| C34 | Installed disabled (QL2). `install.sh` installs the binary to `TARGET_BIN_DIR` and the user unit into a directory the user manager searches. Its `ExecStart` is rewritten to the absolute installed binary, and the prefix is validated like `push_sender_prefix_ok`. Root-owned 0644. No `enable`, preset or `wants` link, including through a loop variable or unit list. `scripts/setup.sh` never enables it. Arch and RPM ship the unit under the user unit directory without `%systemd_user_post` or a preset that enables it. `uninstall.sh` removes both, and documents `systemctl --user disable soos-lights` for users who enabled it. | `scripts/install.sh`, `scripts/setup.sh`, `scripts/uninstall.sh`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec` | invariant `test_lights_install_uninstall_and_packaging_lists`; `grep -n 'soos-lights' scripts/setup.sh` = no enable; developer-added invariant line for `setup.sh` (additive) |
| C35 | Photosensitivity (L8). `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md` "soos-lights", the `reduceMotion` option description and `Docs/REMOTE_COMPANION.md` §2n each put a warning **at the top of the section**. It says: room lighting strobes about 4 flashes per second (3 flashes of 60 ms within 760 ms, an 8.3 Hz burst), which exceeds the WCAG 2.3.1 three-flash threshold and reaches everyone in the room; `SOOS_REDUCE_MOTION=1` / `reduceMotion` gives 1 Hz; `lights.toml` `pulse`/`steady` per device; and the C11 auto-save rule. The docs also record residuals R-1 to R-6, plus the P1 results on which unit settings the user manager enforces. | docs | invariant `test_lights_docs_and_workspace_trees` (`photosensitiv`); review |
| **Test determinism (Phase 4 obligation)** ||||
| C36 | Several tests time real I/O and sleeps:<br>- driver: `two_devices_stay_in_step` (−5/+45 ms) and `stalled_device_does_not_delay_another` (on the grid within 45 ms);<br>- lifecycle: `overrides_pulse_and_steady`, `failing_device_*`, `heartbeat_*` (max gap under 600 ms), `override_survives_location_change` and `strobe_override_on_mode_color_device_is_pulse`;<br>- transport: silent and trickle (1900–2600 ms);<br>- cli: SIGTERM.<br>Before the commit, the developer runs `cargo test --locked -p soos-lights --all-features` **20 times in a row**, plus **5 times under CPU load** (`nproc` × `yes > /dev/null`, never a second cargo build). Report the pass counts in the walkthrough. If a timing assertion fails, **stop and report to the coordinator for a tester revision**; never widen or skip a test. Watch for TIME_WAIT accumulating past `MAX_PROC_LINES` between runs (`wc -l /proc/net/tcp`), see R-1. | `crates/lights/tests/*` | walkthrough evidence |
| C37 | Lints and gate. `#![forbid(unsafe_code)]` stays in `lib.rs` and `main.rs`. Any `print!` is only in the probe or `main_with`, under a scoped `#[allow(clippy::print_stdout, reason = …)]`. Dependencies stay exactly the nine of §3.1. Full gate once before the commit; per-crate while iterating. | crate | invariants `test_lights_crate_registered_and_forbids_unsafe`, `test_lights_dependency_set_is_exact`; `cargo deny --locked check` |

### What the listener-owner check proves (for the docs)

- **Proves:** when `/proc/net/tcp` and `/proc/net/tcp6` were read, every TCP LISTEN socket on the port
  in this network namespace, on any address, had been created by `expected_server_uid`, and at least
  one sat on loopback or the wildcard. `SO_REUSEPORT` groups need the same uid, so another user
  cannot join a root listener.
- **Does not prove:**
  - that the process is OpenRGB (any root listener passes; root is out of scope);
  - that the connection that follows reaches it (TOCTOU, R-2).

### Residual risks (documented, not blocking)

- R-1. **`MAX_PROC_LINES` = 4096 false refusal.** `/proc/net/tcp` also lists `TIME_WAIT` and every
  connection in the namespace. A busy host, or repeated test runs, can exceed 4096 lines, and the
  lights then never start (fail-off; the distinct WARN of C9 shows it). The line count is pinned by
  `test_ita37_owner_check_refuses_over_long_input`. A streaming parse makes a much larger bound
  (for example 65 536) cheap. **Recommended follow-up:** an architect/tester revision of the bound.
  It is not required for this PR.
- R-2. **TOCTOU between check and connect.** It is wider for driver connections and reconnects,
  which run no check (C9). An impostor that wins the race against a stopped root server receives
  colour frames and mode records, and can make devices be skipped. It cannot do anything a local
  SDK client cannot already do (L1). C13 keeps soos-lights from being the vector for the upstream
  OOB (F-3).
- R-3. Server-side state after a restore (F-7). The flash mode's record (brightness at max) and the
  per-LED colour buffer stay modified in the OpenRGB server's memory when the previous mode was
  another mode. There is no hardware effect and nothing is persisted (`SAVEMODE` is never sent).
  Restoring them would add `UPDATEMODE` packets, which `test_ita40_restore_verify_mismatch_*` (×2)
  pins.
- R-4. Local denial of service. Any local user can bind the port on another address, for example
  `[::1]:6742` next to the owner's `127.0.0.1` server, and the ownership rule then refuses the
  server (fail-off of an alarm feature). This is accepted by the Revision 9 rule; document it.
- R-5. In a user manager, `IPAddressAllow`/`IPAddressDeny` are not enforced (no cgroup BPF; systemd
  logs a notice). The loopback address in code (C8) is the control; P1 records what the host
  enforces. A pathological slow server can stretch an activation to about 70 s (C6), so SIGTERM can
  wait that long. After `TimeoutStopSec`, SIGKILL leads to the replay at the next start.
- R-6. Restore verification compares the server's `active_mode` only (F-6: the hardware write is
  asynchronous). It does not prove the device shows the restored lighting.

### Pre-existing / upstream findings (not introduced by this change)

- OpenRGB 1.0rc3 `RGBController::SetModeDescription` off-by-one (`>` instead of `>=`; F-3). This is
  an upstream bug reachable by any local SDK client. Worth an upstream report. C13 keeps soos from
  triggering it.
- Spec drift: §3.11 test 1 names "the P1 fixtures", which do not exist before P1 (I-10).

### Clearance: CLEARED

The red contract is sound and compiles. No contract test has to change for the developer to satisfy
C1–C37: every constraint is compatible with the pinned assertions, or is checked by review or by an
**additive** developer test. Two items go back to the coordinator:
- C11 changes the behaviour of auto-saving Static-only devices (steady instead of the 1 Hz pulse).
  It goes in the ADR and the walkthrough, and the owner is informed.
- R-1 is a recommended architect/tester follow-up on `MAX_PROC_LINES`.

Any timing failure in the C36 flakiness run returns the work to the tester, not to the developer.
