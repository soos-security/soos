# Walkthrough 519 — A plain stick listed twice, and security keys that cannot unlock

- **Date**: 2026-12-29
- **Issues**: #930, #931 (audit of 2026-12-24, findings F-021 and F-022) — **Branch**: `fix/hwkey-stick-and-protocol`
- **ADR**: 2026-12-29 "Physical Key Checks Follow What the Unlock Uses"
- **Matrix criteria**: HWP9 to HWP11, HWK50 to HWK54 (new)

## 1. Problem

- **Plain stick (#930)**: the drop-in that setup installs makes systemd bind `/run/media` or `/media` onto
  itself. The stick is then listed twice in the mount table of the daemon, the hidden mount first. The daemon
  kept only the first line and refused the mount it really opened: the stick never unlocked.
- **Security key (#931)**: `soos-admin key enroll` accepted a key with PIN protocol 1 only and printed
  `[OK]`. The PIN relay of the unlock needs protocol 2, so that key never unlocked and nothing said why.

## 2. Design

- **Every listed mount is tried**: `StickLocator::locate` keeps up to 16 lines of the stick's device whose root
  is `/`. The mount point is opened only when the pad is read or written, after the per-stick claim as
  before, so a stick that hangs still blocks nothing else. The first mount that passes every check is used.
- **The opened mount is checked against a fresh table**: the device, `..` and mount id checks are unchanged.
  The table is then read again while the descriptor is open, and must still list that id with the stick's device
  and root `/`. Linux gives the id of an unmounted filesystem to the next mount; an open descriptor prevents
  that. A bind mount of a directory of the stick, another filesystem on the same path, or a mount that is gone
  is refused.
- **Two places**: a first mount point that is missing or hidden (a home directory under `ProtectHome=yes`)
  is passed over. When no mount passes, the error is the one of the first line.
- **`KeyUse`** says what a key can do, by the rule the daemon applies (`supports_relay`). A key that only
  serves lock on removal is still enrolled. The warning is printed before the touch, which is the
  confirmation: without a touch nothing is stored. Its last line is a `[WARN]`, never `[OK]`.
- **Silent answer**: before the record is stored, the key answers one silent assertion that is verified
  against the new credential (`holds_credential`, the probe of the unlock). A key that refuses it, for example
  because it always asks for its PIN, is not enrolled.
- **Journal**: the daemon reports `NoPinRelay`, a fixed text, instead of "key protocol error". The answer to the
  PAM module is unchanged (`Unavailable` / `InternalError`).

## 3. Tests

The tests were written first. HWP9, HWP10 and HWK53 failed on the old code (the refusal of a wrong device or
root already passed), HWK50 to HWK52 did not compile without the new types. HWP10 makes the real mounts in a private user and mount namespace; it skips
itself with a message where unprivileged namespaces are forbidden. No existing test was edited.

`test_hwk19_enroll_with_pin_protocol_1` still "unlocks" by a call that the daemon never makes. It stays as it is;
HWK53 is the test of the real path.

## 4. Limits

- No real key, no real stick and no installed daemon were used: HWP8, HWP11 and HWK54 are pending.
- Which commercial keys offer only PIN protocol 1 is not known.
- A key whose counter does not increase on a silent assertion was already refused by every unlock since #928.
  It is now refused at enrolment.
- With two enrolled keys plugged in, the unlock uses the first one found. If that one serves lock on removal only,
  the unlock fails until it is unplugged.
- A key enrolled before this change is not marked: only the journal names the reason at its next unlock.
