# Walkthrough 411 — Intruder alarm part 3b: a clean strobe on every device, and devices OpenRGB cannot read

- **Date**: 2026-12-12
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `fix/lights-onboard-restore`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 3b (revision 6, §3b.0 to §3b.12, binding);
  audit `AI/auditor_constraints_intruder_alarm_3b.md` (C3b-1 to C3b-23); red contract `f3af4540`
- **Matrix criteria**: ITA51, ITA52, ITA54 (verified); ITA49, ITA50, ITA53 (implemented, host
  evidence E16 to E18 owed after deployment); ITA38 gains one sentence
- **Number**: the spec reserved 410, but `origin/main` already carries
  `410_fido2_key_foundation.md` (#822, merged after the spec was written), so this walkthrough is
  411; the ADR amendment and the matrix rows say 411.

## 1. Context

The owner ran the Part 3 strobe on the host (OpenRGB 1.0rc3, four devices) and found three
problems: the Legion 7 Gen 10 keyboard glitched on every blink (its active `Static` mode
auto-saves and the firmware falls back to that saved base between updates), 60 ms was too fast
for it, and the G502 X PLUS and the Wooting 60HE came back dark after the alarm (OpenRGB reports
an unwritten device as mode 0 with every colour black, so the "snapshot" was not their lighting).
The owner's prototypes settled the fix: blacken the saved base once, send only the transitions,
use 150 ms flashes with a 750 ms pause, and put unreadable devices back to white.

## 2. Change (`soos-lights` only)

- **Lights rhythm** (`driver.rs`): `LIGHTS_STROBE_STEPS` = on 150, off 150, on 150, off 150, on 150, off 750 ms (1.5 s,
  const-asserted); `pattern_steps(Strobe, false)` returns it, the reduced and pulse tables stay
  `soos_intruder::strobe::steps(true)`. `soos-intruder`, `soos-lockstatus`, the vignette and their
  tests are unchanged (`git diff --stat f3af4540 -- crates/intruder crates/lockstatus` is empty).
  `pick` became `pick_among(.., &[false, true])`, unchanged behaviour; the white mode uses
  `&[false]`. The driver code was not otherwise touched: one frame per step boundary, no resend.
- **White after-state** (`after.rs`, pure): `is_unreadable`, `after_state`, `snapshot_for_restore`
  (white entry bounded by `MAX_LEDS` before the allocation, brightness at its maximum only with
  `HAS_BRIGHTNESS`), and the four `probe list` line constants.
- **Base-off** (`base.rs`, pure): `base_off` returns `Some` only for an auto-saving active mode
  other than the plan's, per-LED (black `UPDATELEDS` of `leds.len() <= MAX_LEDS`) or
  mode-specific (colours 0), not already black.
- **Activation order** (`lifecycle.rs::activate_with`, C3b-1): list, after-state snapshots, carry
  of the base copy, the kept runtime record (C26b), the runtime record written, the base copy
  written, `take_list_updated()` (a list update skips every base-off), the base-offs on the
  activation connection (one attempt, an error is INFO plus the index), one `confirm()` and
  `sleep_until_ms(now + BASE_OFF_SETTLE_MS)` on the injected clock on the activating thread (only
  when a base-off packet was written; a confirm error skips the sleep), the custom-mode path, the
  drivers (origin after the settle, `DRIVER_START_LEAD_MS` = 25 ms ahead, see section 4). Nothing after the first base-off write returns early or uses
  `?` (C3b-3). The base-off exists only there: never in `driver.rs`, a reconnect, the heartbeat or
  the idle tick (C3b-4).
- **Base copy** (`lifecycle.rs` copy helpers, `record.rs`): `write_record_file`,
  `read_record_file` and `delete_record_file` take the file name; `write_record`,
  `read_record` and `delete_record` delegate with `RECORD_FILE_NAME` (the runtime record keeps its
  stricter `& 0o077` directory check first). The writer encodes first, checks the directory (real
  directory, owner, `& 0o022 == 0`), creates `.{name}.{pid}.{nanos}.{n}.tmp` with `create_new`,
  0600, `O_NOFOLLOW | O_CLOEXEC`, writes, `sync_all`, renames, then syncs the directory
  (`O_DIRECTORY | O_NOFOLLOW`); the temp is removed on any error. `ensure_state_dir` walks the
  components (absolute path only, `..` refused), creates each missing one alone with
  `DirBuilder::mode(0o700)` (an `AlreadyExists` is accepted only for a real directory), refuses a
  link anywhere, then checks `soos` itself. `read_copy` checks the directory before the file; a
  refusal is one `WARN_BASE_COPY_REFUSED` per unchanged refusal and the file is never rewritten,
  renamed over or deleted. `write_copy` keeps unmatched entries verbatim, replaces the entries of
  the devices that get a base-off now, and refuses to merge a copy of another port or protocol.
  `recover_base_copy` replays entries in the exact base-off state through `restore_device`, drops
  entries of devices in another state, keeps absent ones, and remembers failed replays so each is
  tried at most once per process; it runs at startup after the runtime record and on the idle tick
  every `RESTORE_RETRY_MS` while entries remain. `Activation::deactivate` removes the restored
  entries it manages (planned base-offs, sent or not, and carried entries) and deletes an empty
  file.
- **CLI**: `cli.rs` and `probe.rs` resolve `overrides::state_dir` from `XDG_STATE_HOME`/`HOME` (the
  only two readers). `probe flash`: `--pattern` optional, the lock first, the pending record check,
  then `lights.toml` (refused: exit 78 before any connection), `Scope::One(u32, Option<Pattern>)`
  filtered after the overrides are resolved on the full listing. `probe list` prints the
  after-alarm line and, for a saving base, the base-off line; it stays read-only.
- **Logs**: fixed `pub const` texts plus at most the device index (`light base-off failed 0`,
  `light saving base replayed 0`, `light lighting unreadable: white after the alarm 2`, ...);
  never a path, name, serial, location, colour or mode name.

## 3. Test migrations (§3b.8, owner-authorized 2026-12-12)

Applied by the tester in `f3af4540`; this change keeps them as they are:

| Test | Follows from |
|---|---|
| `driver_tests.rs` pattern table test, step-position test, `test_ita38_strobe_frames_follow_steps_with_injected_clock`, the two `deadlines.contains(&150)` negations, `test_ita38_late_wake_skips_to_current_step`, `test_ita39_closed_connection_reconnects_once_then_continues`, `test_ita39_stalled_device_does_not_delay_another`, `test_ita38_two_devices_stay_in_step` | decision 2 (lights rhythm): expectations recomputed from `LIGHTS_STROBE_STEPS` |
| `lifecycle_tests.rs` Wooting frame count (≥ 5 per 1.5 s), two-Wooting gap `< 400` | decision 2 |
| `lifecycle_tests.rs:499`, `:563-568`, `:800` (`driver_frames`), the `flashing` helper (waits for a red frame) | decision 3 (base-off): the base-off black frame of the synthetic Legion is not a driver frame |
| `tests/common/mod.rs` `options()`, `developer_tests.rs` `raw_options()` (`state_dir` = the per-test temporary directory) | the new `Options.state_dir` field |
| `test_ita38_pattern_steps_from_intruder` (doc comment only) | decision 2 (annotation, not a migration) |

The auditor accepted two tester corrections (fake server delays only the negotiation reply of a
stalled connection; grid `boundaries(.., 3301)`), see the audit's judgement items 1 and 2.

## 4. Verification

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked -p soos-lights -p soos-intruder -p soos-invariants --all-targets
  --all-features -- -D warnings`: clean (local rustc 1.95; CI uses 1.98.1).
- `cargo test --locked -p soos-lights --all-features`: every target green (after 10, base 7,
  base copy 10, host capture 4, probe 5, driver 22, lifecycle 30, developer 11, overrides 17,
  record 20, cli 9, codec 47, owner 21, transport 14, signal wiring 1, unit 2).
- `cargo test --locked -p soos-intruder --all-features`: green, unchanged.
- `cargo test --locked -p soos-invariants --all-features -- lights intruder ia1b forbid maintainer
  matrix walkthrough decision`: 158 passed.
- **C3b-22 determinism**: 10 consecutive sequential runs of each real-time target
  (`cargo test --locked -p soos-lights --all-features --test <name>`), no parallel build:

  | Target | Passes (after the fix below) |
  |---|---|
  | `host_capture_tests` | 10/10 (9/10 before the fix) |
  | `base_copy_tests` | 10/10 |
  | `probe_tests` | 10/10 |
  | `driver_tests` | 10/10 |
  | `lifecycle_tests` | 10/10 |
  | `developer_tests` | 10/10 |

  The first series found one failure in 10 of `test_ita50_activation_on_the_host_captures`
  (device 0 frame 144 ms after the first driver frame, 6 ms before the 150 ms boundary). Root
  cause, a production timing bug: the shared driver origin was taken at spawn time, so each
  device's first frame was late by its own connection setup (connect, negotiate, re-read of a
  4.5 KB controller, mode switch) while every later frame sat on the absolute grid; the grid
  anchored at the first frame therefore looked shifted. Fix: `DRIVER_START_LEAD_MS` (25 ms), the
  origin is set that far ahead, a ready driver sends step 0 at once and every later frame of every
  device lands on one grid. No test changed. The series above is the rerun after the fix.

- Checklist greps: no `unwrap`/`expect`/`panic!`/`todo!`/`unreachable!` in `crates/lights/src`;
  `grep -n base_off crates/lights/src/driver.rs` empty; `XDG_STATE_HOME` read only in `cli.rs` and
  `probe.rs`; `git diff f3af4540 -- crates/lights/tests` empty (no test, fixture or fake-server
  change).

## 5. Candid review findings and fixes

The candid review (`dd9b5033`, APPROVED with findings) raised four points, fixed before the PR.
Findings 1 and 2 are pinned first by new failing tests in `crates/lights/tests/review_tests.rs`
(added, no existing test changed; both failed before the fix for the reason they describe):

1. **`probe flash` matched the base copy on the selected device only** (C3b-12). With two
   identical devices sharing `id_stable` and a copy holding only twin B's entry, the unique
   `id_stable` fallback bound B's entry to the flashed twin A: B's real base was dropped from the
   copy (or carried and restored onto A). Fix: the carry in `activate_with` and `write_copy` run
   `match_record` on the full listing (`all_listed`) and only then keep the driven devices.
   Test: `test_ita54_probe_flash_matches_the_copy_on_the_full_listing`.
2. **The idle copy replay retried every 5 s forever**: with OpenRGB down it logged
   `openrgb server not listening` every 5 s, and an absent device cost a connect and an
   enumeration every 5 s. Fix: the delay starts at `RESTORE_RETRY_MS`, doubles after each replay
   that leaves entries, is capped at `COPY_RETRY_MAX_MS` (5 min) and resets after a
   deactivation; the replay's owner check logs its WARN once per change of the refusal
   (`owner_ok_quiet`). A failed saving write is still attempted at most once per entry per
   process. Test: `test_ita54_copy_replay_backs_off_and_warns_once` (11 s: one WARN, at most two
   connections).
3. **Photosensitivity wording** added up to 1650 ms ("3 flashes in 900 ms, then 750 ms dark").
   The cycle is three 150 ms flashes 150 ms apart, the third ending at 750 ms, then 750 ms dark,
   a 1.5 s period; reworded in `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md`,
   `Docs/REMOTE_COMPANION.md`, `nix/module.nix`, the ADR amendment and the matrix.
4. **`DRIVER_START_LEAD_MS` comment** softened: 25 ms makes it very likely, not guaranteed, that
   every driver has finished its setup before the first boundary.

After the fixes: fmt clean, clippy `-D warnings` on `soos-lights` clean, `cargo test -p
soos-lights` green (review_tests 2/2), and a new 10-run series: `lifecycle_tests` 10/10, `probe_tests` 10/10, `base_copy_tests` 10/10.

## 6. Host evidence owed (owner)

- **E16**: `soos-lights probe list` prints the white line for the G502 and the Wooting, the
  current line for the Legion and the receiver, and the saving-base line for the Legion only.
- **E17**: `soos-lights probe flash --device N` on each device: a clean 150/750 rhythm on the
  Legion without a `pulse` entry; the G502 and the Wooting end white; the Legion ends on its own
  white `Static` base. If the Legion's restore is not clean on the host, that is a production fix
  of `restore_device` (§3b.3 "Restore"), not a test change.
- **E18**: the lock-screen vignette still strobes at 760 ms.

## 7. Follow-ups (not in this change)

- Blink white-only keyboard backlights through UPower `KbdBacklight` when OpenRGB has no keyboard
  (owner decision 6, own issue).
- The auditor's pre-existing findings: (1) `create_temp` named every temp after
  `RECORD_FILE_NAME` — fixed here because C3b-8 requires the target name; (2) `write_record` never
  synced the directory — now synced as a side effect of the delegation to `write_record_file`
  (harmless on tmpfs); (3) the runtime record's pending retry (`RESTORE_RETRY_MS`, up to
  `RESTORE_MAX_AGE_S`) can rewrite a saving mode on each tick while a restore keeps failing
  verification (the Part 3 C11 posture) — unchanged here, the base copy replay is bounded to one
  attempt per entry per process; a follow-up should bound the pending retry the same way.
