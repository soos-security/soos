# Walkthrough 343 — `LockedHint` has one writer: the screen locker

- **Date**: 2026-12-11
- **Issue**: GitHub #706 (owner report of 2026-12-04; no backlog id) — **Branch**: `fix/daemon-lockedhint-after-unlock`
- **Matrix criteria**: LKH1–LKH4
- **ADR**: 2026-12-11 "`LockedHint` Belongs to the Screen Locker"

## 1. Context

The phone showed `Locked` while the PC was unlocked and in use. logind itself reported
`LockedHint=yes` for the open graphical session, so the companion was truthful; the stale value came
from the desktop. The reporter's stack is Hyprland with `hypridle` and a Quickshell (caelestia-shell
fork) locker built on `WlSessionLock`. Two programs write the hint there: the shell, when its lock
state changes, and the `hypridle` `unlock_cmd`, after it asks the shell to unlock. The shell log also
showed a second lock surface a few seconds after each remote unlock. logind keeps the value of the
last write, whatever the screen shows, so two racing writers can leave `true` on an open desktop.

While the hint is stuck, presence keeps scanning until it sees one unlock ignored, the companion shows
`Locked` and refuses a remote lock as `already_locked`, and a ring (#678) is not stopped by the unlock.

## 2. Decision

The owner decisions file of 2026-12-10 has no section for #706, so the safest option was taken under the
owner's standing instruction and recorded in the ADR:

- **Rejected**: a soos-side `SetLockedHint false` after a successful `UnlockSession`. logind accepts
  `UnlockSession` when it emits the `Unlock` signal, not when the locker obeys it, so soos would report an
  open desktop for a screen that may still be locked (the #539 class of false `Unlocked`), the presence
  "locker ignored" detection would never fire again, and a root daemon and an Internet-reachable companion
  would gain a write path to the lock state. Invariants PAU11 and RMC-S3 already forbid that literal.
- **Rejected**: cross-checking the hint against the compositor's session-lock state. It needs a
  per-compositor protocol client in privileged code and still cannot tell which of two stacked lock
  surfaces is current.
- **Chosen**: the hint has exactly one writer, the locker; the fix lives in the locker configuration,
  which the deployment guide now documents. A stuck `true` fails safe: nothing is unlocked by it.

## 3. Change

- `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5, new subsection "Lockers That Set `LockedHint` Themselves": the
  one-writer rule (write `true` once the lock is confirmed, `false` on every unlock path including the
  logind `Unlock` signal, target the `Display` session, a lock request while locked is a no-op, idle-daemon
  hooks never write the hint) and a `hypridle` example whose `lock_cmd` and `unlock_cmd` only forward to
  the locker.
- Same section, new subsection "`LockedHint` Stays `true` After an Unlock": the symptom, the consequences
  for presence, `soos-remote` and the ring, why soos never repairs the hint, and the procedure to find the
  faulty path with `sudo busctl --system monitor org.freedesktop.login1`.
- `Docs/REMOTE_COMPANION.md` troubleshooting: a row for a `Locked` status on an open desktop.
- `tests/invariants/src/locked_hint_owner_contract.rs` (new, rows LKH1–LKH4): no shipped program under
  `crates/`, `scripts/` or `packaging/` calls `SetLockedHint` (comments and the setup hint text excepted);
  the two subsections, the `hypridle` example without a hint write, the troubleshooting row and the ADR.

## 4. Tests

TDD red: LKH2–LKH4 failed before the documents existed; LKH1 already held and now guards the decision
across every shipped program, not only the daemon and the companion.

```sh
cargo test --locked -p soos-invariants --all-features lkh
cargo test --locked -p soos-invariants --all-features
```

## 5. Remaining

The exact unlock path that left the hint stuck on the reporter's machine is not identified: the locker is
outside this repository. The documented bus-monitor procedure is how to find it; the locker or its hooks
are then corrected by the one-writer rule. The inverse stuck state (#539) is not changed here.

Update (2026-12-15): GitHub #706 is closed. The owner's host was fixed on the locker side by the
one-writer rule: the `hypridle` `unlock_cmd` that wrote `SetLockedHint b false` was removed, and the
quickshell mono-lock scene is now the single writer (it sets the hint when the `Display` session's active
state changes and handles logind's `Unlock` signal). A live check on 2026-12-15 showed `LockedHint=no`
with the session unlocked. The exact unlock path was never traced; removing the double writer resolved
it. ADR 2026-12-11 item (5) records the outcome.
