# Walkthrough 439 — Physical security key: sandbox drop-ins and review follow-ups

- **Date**: 2026-12-18
- **Issue**: GitHub #817 (fifth PR, first part) — **Branch**: `feat/hwkey-setup-status`
- **ADR**: 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups" (amends
  item (8) of ADR 2026-12-18 "Physical Security Key Plain-Stick I/O")
- **Matrix criteria**: HWP1–HWP8 (HWP8 pending: hardware and the setup part)

## 1. Context

PRs 1–4 delivered the pure logic, the FIDO2 transport and lock on removal, the PIN blind relay
with the unlock modes, and the plain stick. PR 5 was scoped as setup Advanced mode, the systemd
drop-ins, visibility, the open review follow-ups and the hardware rows. That is too large for
one reviewable change, so it is split: this part ships the follow-ups, the drop-in files, the
`soos-admin status` line and the matrix rows; the next part ships the setup question, the
installation of the drop-ins and the GUI row.

## 2. Change

- **One claim per stick** (review of PR 4): the daemon's global `stick_busy` mutex is replaced
  by a set of claimed key ids. `unlock_with_stick` gained a `claim` callback: it locates the
  stick first (nothing mounted means `NotPlugged`, the FIDO2 relay runs), claims that stick
  (`StickClaim`, released when the blocking thread ends; `None` is `StickRefusal::Busy`), then
  takes that stick's own `flock` (`.stick-lock-<key id hex>`). A hung stick holds back only
  itself. `soos-admin key purge` prunes lock files of sticks no longer in the store.
- **Mount root check** (review of PR 4): `StickLocator::system()` checks on the opened mount
  point that `..` leaves the device and that `/proc/self/fdinfo/<fd>` names the mount found in
  the table (`StickIoError::NotMountRoot` otherwise).
- **`confirm_stick_written` is test support only**: behind `cfg(test)` or the `test-support`
  feature of `soos-hwkey`, enabled from `[dev-dependencies]` only.
- **PIN retries read again** (review MINOR-1 of PR 3): in phase 3, under the key lock, right
  before the PIN hash reaches the key.
- **Foreign templates in key modes** (review MINOR-2 of PR 3): documented in the ADR and
  `Docs/DAEMON.md`.
- **Drop-ins**: `packaging/hwkey/hwkey-fido2.conf` (`DeviceAllow=char-hidraw rw`) and
  `packaging/hwkey/hwkey-stick.conf` (`ReadWritePaths=-/run/media -/media`); the base unit is
  unchanged.
- **Visibility**: `soos-admin status` prints `Key Removal Lock:` from `/run/soos/hwkey-status`.
- **PR 2 follow-ups**: already fixed in PR 3 (checked on main); the real-key PIN check is HWP8.

## 3. Tests

- `crates/hwkey-adapter/tests/it/stick_tests.rs`: HWP1 (per-stick lock, claim after locate,
  bounded lock wait), HWP2 (mount root check, positive on the namespace root), HWP3 (prune).
- `crates/admin-cli/tests/it/key_command_tests.rs`: HWP3 (purge prunes), HWP4 (status line).
- `crates/daemon/tests/it/hwkey_unlock_tests.rs`: HWP5 (a real 1 s timeout while the stick's lock
  is held, a retry refused, FIDO2 not held back, the late rotation completes without a false
  copy), HWP6 (retries dropped during the PIN entry: no PIN sent, no retry spent).
- `tests/invariants/src/hwkey_sandbox_contract.rs`: HWP7.

Test contract changes (no assertion weakened): HWS10 now looks for `store.stick_lock(&key_id)`
instead of `store.stick_lock()` (same order before the pad read) and splits on
`pub fn unlock_with_stick<G>(` (the new type parameter); HWK14 allows exactly the
`test-support` feature in the pure crate and checks that no normal dependency enables it. Setup
only: the stick tests pass `stick_lock(&key_id)` and a claim that always succeeds; the HWK29
harness has `connection_timeout_ms` and `stick_lock_timeout` options with the old defaults.

## 4. Remaining (next part of PR 5)

- `scripts/setup.sh` and the `soos-setup` wizard: the key question in the Advanced mode only (off
  by default, plain-stick copy warning), the `soos-admin key enroll` / `enroll-stick` commands
  printed, the drop-ins installed and removed with backup and restore, answers-file keys.
- The GUI row of the key mode and the removal state.
- The hardware check (HWK17, HWP8), by the owner.
