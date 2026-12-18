# Walkthrough 441 — Physical security key: GUI row and the setup review MINORs

- **Date**: 2026-12-18
- **Issue**: GitHub #817 (last code piece) — **Branch**: `feat/hwkey-gui-row`
- **ADR**: 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment
  of the last code piece
- **Matrix criteria**: HWG1–HWG4, HWU7–HWU10, ABL14, HWK37–HWK40 (HWK17 and HWP8 stay pending: owner hardware
  check)

## 1. Context

PR #864 shipped the setup Advanced mode option of the security key unlock and deferred the GUI
row. Its review left three MINORs on `scripts/setup.sh` (an administrator's own drop-in could be
overwritten or removed; a failed restore was reported as "restored"; the owner was not told that
the face stops unlocking in `key_only` and `key_and_face` until a key is enrolled) and one
suggestion for the wizard. The absence lock step of PR #859 had the same failed-restore pattern.

## 2. Change

- **GUI rows** (`crates/gui/src/hwkey_status.rs`): `Key Unlock:` from `[hwkey] mode` and
  `Key Removal Lock:` from the daemon's `/run/soos/hwkey-status` (live state first) or
  `[hwkey] lock_on_removal`, under the proximity rows of the Live Inspection card. The module maps
  names and the one-line record to display enums, validates nothing, and shows "unknown" for
  anything it does not recognise or cannot read. It reads `daemon.toml` through the reader the
  GUI already uses (`soos-camera-v4l`) and the status file with its own bounded read
  (`O_NOFOLLOW | O_NONBLOCK`, regular file, 64 bytes), at most every 2 s. No new dependency: the
  GUI depends on neither `soos-hwkey` nor `soos-admin-cli`. The rows are hidden while both
  settings are off and nothing is published; the README capture never reads.
- **Foreign drop-ins**: `key_dropin_foreign` checks the packaged marker line
  `# soos-daemon drop-in: ` (as `scripts/uninstall.sh`). `phase_key_unlock` checks both names
  before `soos-admin` runs and reports `[SKIP] key unlock: not applied` with the reason;
  `key_dropin_apply` checks again and returns 3, which undoes the step and reports the same.
- **Failed restore**: `key_unlock_abort` and the new `absence_lock_abort` drop the journal entry
  (and the key step's backups) only when the restore worked. Otherwise the FAIL line says
  `NOT restored: the rollback retries it; check …`, and the kept entry makes the rollback of the
  failed phase retry the restore.
- **Notes**: `key_unlock_notes` warns, for every mode but `fallback`, that the face alone no
  longer unlocks and presence auto-unlock is off in the mode (the absence lock still locks), that
  until a key is enrolled only the password unlocks, and that the password keeps working.
- **Key modes gate presence auto-unlock** (candid review MAJOR): the presence worker started on
  `[presence] enabled` alone and never read `[hwkey]`, so in `key_only` and `key_and_face` a
  matched face still unlocked the session through logind, bypassing the key. The gap predates
  this branch (#817 PR 3 gated only the PAM path). The pure decision
  `soos_hwkey::KeyMode::allows_presence_unlock` (`off`, `fallback`: yes; `key_only`,
  `key_and_face`: no) is read by the worker (`with_key_mode`, wired from `config.hwkey.mode` in
  `main.rs`) twice: a tick with a locked session is skipped with `key_mode_requires_key` before the
  template read and any camera wake, and the single `UnlockSession` call is preceded by the same
  check (`ScanOutcome::KeyModeRefused`). Logged once with the mode name. The absence lock and the
  walk-away lock are unchanged. The GUI labels now say `no presence unlock`.
- **Status file group**: `soos_daemon::hwkey::write_status` gives `hwkey-status` the group of
  the runtime directory before the rename, exactly as the proximity status file does
  (`root:soos 0640` in production; a failed re-grouping keeps the creator's group). Without it the
  file kept the root group and the GUI read `unknown (no access)`.
- **Wizard**: `check_consistency` refuses `key_plain_stick = true` unless `key_unlock` is
  `key_and_face` (`KEY_UNLOCK_WITH_FACE`); `soos-admin key-unlock` stays the authority.

## 3. Tests

- `crates/gui/tests/it/hwkey_status_tests.rs`: HWG1 (config mapping), HWG2 (bounded status
  read), HWG3 (rows, enums only, hidden while off), HWG4 (throttled poll).
- `tests/invariants/src/setup_contract.rs`: HWU7 (foreign drop-in untouched, marked one
  replaced), HWU8 and ABL14 (failed restore reported and retried by the rollback), HWU9 (the
  warning). The harness gained `STUB_DROP_BACKUPS`: the fake `soos-admin` and
  `soos-daemon --check-config` remove setup's `daemon.toml` backups so the restore must fail.
  The fake `soos-admin key-unlock` now checks `STUB_KEY_UNLOCK_RC` after parsing its arguments
  (same outcome for every call setup makes). No pre-existing assertion was migrated.
- `crates/setup-tui/tests/it/key_unlock_tests.rs`: HWU10.
- `crates/daemon/tests/it/hwkey_removal_tests.rs`: HWK37 (mirrors PXY43).
- `crates/hwkey/tests/it/mode_tests.rs`: HWK38; `crates/daemon/tests/it/presence_key_mode_tests.rs`:
  HWK39; `tests/invariants/src/hwkey_setup_contract.rs`: HWK40.
- Migrated on this branch (both suites are new here): HWU9 now expects the corrected warning
  (`the face alone no longer unlocks and presence auto-unlock is off in this mode`, `until a key is
  enrolled for alice only the password unlocks`) instead of `presence unlock included`, which
  described a gate that did not exist; HWG3 expects the new `key_only` / `key_and_face` labels.

## 4. Remaining

- The owner hardware check (HWK17, HWP8).
