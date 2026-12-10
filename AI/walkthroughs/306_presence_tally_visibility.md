# Walkthrough 306 — Presence faillock guard and the daemon's private mounts

- **Date**: 2026-12-10
- **Issue**: GitHub #642 (review finding XFSR-01, tracking #477; no backlog id) — **Branch**: `fix/presence-tally-visibility`
- **Matrix criteria**: PTV1, PTV2, PTV3; ADR 2026-12-10 "Presence Faillock Guard: Privatised Tally Directories and Shared-Directory Tally Owner"

## 1. Context

Before a presence unlock the daemon re-implements `pam_faillock`'s check by reading `<dir>/<user>`. The unit runs with
`PrivateTmp=yes` and `ProtectHome=yes`, so a `faillock.conf` `dir` under `/var/tmp` (to survive reboots) or `/home` is
an empty private directory for the daemon: the guard saw "no tally" and presence could unlock a faillocked account.
Separately, in a root-owned sticky shared directory the tally file was read without an owner check.

## 2. Change

- `crates/daemon/src/presence/account.rs`: `PRIVATE_MOUNT_PREFIXES` and `tally_dir_state` (refuses a `dir` under a
  privatised prefix; classifies `Absent`, `Private`, `SharedSticky`); in a shared sticky directory the tally must be
  owned by root or the user, as `pam_faillock` leaves it (`read_tally_records_owned_by`). `read_tally_records` keeps its behaviour.
- `with_private_mount_prefixes`: test hook; three guard fixtures that build trees under `/tmp` pass an empty list
  (owner-approved, no assertion changed).
- `Docs/DAEMON.md` documents both rules.

## 3. Tests

PTV1 and PTV2 in `presence_account_tests.rs`; PTV3 (`tests/invariants/src/presence_tally_visibility_contract.rs`) ties the
prefix list to the unit file.

Candid review round 1 (CHANGES_REQUESTED): requiring root alone refused every legitimate tally, which
`pam_faillock` `fchown`s to the user; the rule is now root or the user.

## 4. Verification

- `cargo test -p soos-daemon --no-default-features --features system-onnxruntime --no-fail-fast`: all green.
- `cargo clippy -p soos-daemon ... --lib --bins -D warnings`: clean.
