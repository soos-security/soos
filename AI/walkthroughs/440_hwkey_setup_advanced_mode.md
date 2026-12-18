# Walkthrough 440 — Physical security key: setup Advanced mode and the last review MINORs

- **Date**: 2026-12-18
- **Issue**: GitHub #817 (fifth PR, second part) — **Branch**: `feat/hwkey-setup`
- **ADR**: 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment
  of the second part
- **Matrix criteria**: HWU1–HWU6 (HWK17 and HWP8 stay pending: owner hardware check)

## 1. Context

The first part of PR 5 (#863) shipped the review follow-ups of PRs 3 and 4, the two sandbox
drop-ins in `packaging/hwkey/` (installed by nothing yet) and the `Key Removal Lock:` status line.
Its review left three MINORs: the stick rotation lock keyed on the key id (an enrolment of a new
key id on a volume did not serialise with an unlock of that volume), the `ReadWritePaths` of the
stick drop-in possibly narrower, and a race between `prune_stick_locks` and a waiter in
`lock_named`. This part fixes or decides them and adds the setup Advanced mode option. The GUI
row is deferred to keep the change reviewable.

## 2. Change

- **Rotation lock keyed on the volume**: `CredentialStoreFile::stick_lock(&VolumeId)` locks
  `.stick-lock-<stick_lock_tag>`, the hex SHA-256 of `"soos-hwkey-stick-lock-v1\0"` and the UUID
  (the file name never carries the UUID). `unlock_with_stick` and `enroll_stick` lock the volume,
  so they serialise for one stick whatever key id each side has. The daemon's in-process claim
  stays per key id. `prune_stick_locks` keeps the locks of every volume of the store
  (`CredentialStore::stick_volumes`, any status) and removes the rest, including the per-key-id
  files of the first part.
- **Inode re-check**: `lock_named` compares, after its `flock`, the path's `dev`/`ino` with the
  locked file; when the prune unlinked the file meanwhile, it lets go and opens the path again
  (within the same deadline).
- **`ReadWritePaths` kept**: a per-user list would need every account with an enrolled stick,
  which setup does not know (sticks are enrolled later for any account), and rewriting a systemd
  drop-in from `soos-admin key enroll-stick` would widen that command. The daemon's writes are
  already confined by code to the pad file at the root of the enrolled filesystem.
- **Writer**: `soos-admin key-unlock <mode> [--plain-stick on|off] [--config]` writes a managed
  `[hwkey]` block (only non-default keys; `lock_on_removal` never written), validates with
  `KeyMode::parse` and `KeyPolicy::new`, keeps the plain stick when `--plain-stick` is absent,
  and prints `drop-ins: fido2=on|off stick=on|off` from the resulting file.
- **Setup**: `--key-unlock <mode>` and `--key-plain-stick on|off`, after the absence lock step and
  in `--only-phase presence`. `phase_key_unlock` backs up `daemon.toml` and both drop-ins,
  journals `key_unlock_written`, runs soos-admin, checks the file, installs or removes each
  drop-in from soos-admin's line, reloads systemd, restarts the daemon and waits for it; any
  failure restores the three files. It prints the enrolment commands and the plain-stick warning;
  it never asks for a PIN. `uninstall.sh` removes the drop-ins that carry the packaged marker.
- **Wizard**: Advanced mode only. `key_unlock` is the wizard's first choice question (keep, then
  the four names); `key_plain_stick` is asked only after `key_and_face`. `KEY_UNLOCK_MODES` mirrors
  `KeyMode::ALL` (the crate keeps light dependencies, STW12), pinned by HWU6.

## 3. Tests

- `crates/hwkey-adapter/tests/it/stick_tests.rs`: HWU1 (volume lock against enrolment and
  unlock, fixed-form name), HWU2 (a waiter whose file was unlinked locks the path's file); HWP3
  migrated to volume-named locks with a planted per-key-id file (`3` removed instead of `2`).
- `crates/admin-cli/tests/it/key_unlock_config_tests.rs`: HWU3.
- `tests/invariants/src/setup_contract.rs`: HWU4 (harness runs of `setup.sh` with a fake
  `soos-admin key-unlock`, failure restores, options, `--only-phase presence`, static order).
- `crates/setup-tui/tests/it/key_unlock_tests.rs`: HWU5; STW3 and STW14 counts migrated.
- `tests/invariants/src/hwkey_setup_contract.rs`: HWU6.

## 4. Remaining

- The `soos-gui` row with the key mode and the removal lock state (enums only).
- The owner hardware check (HWK17, HWP8): a real FIDO2 key through the PIN relay with the FIDO2
  drop-in installed by setup, and a FAT stick automounted by udisks2 under `/run/media`.
