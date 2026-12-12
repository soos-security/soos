# Architect Spec — Physical Security Key Transport, Enrolment and Lock on Removal (PR 2 of #817)

- **Issue**: GitHub #817 — **Branch**: `feat/fido2-ctap-transport` — **Walkthrough**: 411
- **ADR**: 2026-12-12 "Physical Security Key Transport and Enrolment" (amends items (8) and (9)
  of ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal")
- **Matrix**: HWK18–HWK22 (HWK10 and HWK15 widened)
- **Owner decisions (2026-12-12)**: keep the PIN blind relay; an unreadable sysfs never locks, the
  key counts as present and the state is `unknown` in the status.

## 1. Scope

1. A pure Rust CTAPHID transport over hidraw (`transport`, `ctap2`, `hid_authenticator`).
2. PIN/UV auth protocols 1 and 2 for enrolment in the admin process (`pin_protocol`).
3. `soos-admin key enroll` and `soos-admin key purge`; `key list` shows revoked and compromised.
4. The daemon's lock on removal behind `[hwkey] lock_on_removal` (off by default).
5. Review minors of PR 1: MINOR-1 (zero counter), MINOR-2 (tri-state presence), MINOR-3
   (device identity), MINOR-4 (`Challenge` not `Clone`, committed unlock), MINOR-5 (purge),
   MINOR-7 (listing).

Out of scope: PIN relay and `[hwkey] mode` (PR 3), plain-stick I/O (PR 4), setup, status
display, GUI and hardware (PR 5).

## 2. Pure crate (`soos-hwkey`)

| Item | Rule |
|---|---|
| `Challenge` | `Debug, PartialEq, Eq` only (no `Clone`). |
| `CommittedUnlock { key_id, user }` | Returned only by `CredentialStore::commit_unlock(&UnlockProof)`; the only source of a FIDO2 `KeyFactor` (`factor()`). `UnlockProof::factor` is removed. |
| `CredentialStore::purge_revoked() -> usize` | Removes revoked records, keeps active ones. |
| `CredentialStore::can_enroll(user, label)` | `Full`, `TooManyForUser` or `DuplicateLabel` before any key is touched. |
| `DeviceState { Present, Absent, Unknown }` | `RemovalWatch::observe_state`; anything but `Absent` restarts the streak; `observe(bool)` delegates. `armed_key()`, `enabled()`. |

## 3. Adapter (`soos-hwkey-adapter`)

| Module | Types | Bounds |
|---|---|---|
| `transport` | `HidDevice`, `HidrawDevice`, `CtapHidChannel` | 64-byte reports; every wait a `poll` under the deadline; INIT nonce 8 bytes, answer ≥ 17 bytes; ≤ 4096 reports per message; CANCEL ≤ 100 ms |
| `ctap2` | request encoders, `AuthenticatorInfo`, `MadeCredential`, decoders | CBOR depth ≤ 16, no trailing bytes, rpIdHash checked, credential id ≤ 255 bytes, allow list enforced |
| `pin_protocol` | `Pin`, `PlatformKey`, `SharedSecret`, `authenticate` | PIN 4..=63 bytes, no NUL, zeroized; CBC on whole blocks only |
| `hid_authenticator` | `HidAuthenticator<D>` | implements `Authenticator` and `CredentialMaker` |
| `enroll` | `CredentialMaker`, `EnrollRequest`, `EnrollError`, `enroll` | nothing stored on any error; credential must carry UP, UV, `credProtect` 2 |
| `hidraw` | `DeviceIdentity`, `Scan`, `scan`, `still_present -> DeviceState` | identity path ≤ 1024 bytes; `Unknown` when sysfs fails |
| `removal_monitor` | `DeviceOpener`, `HidrawOpener`, `RemovalMonitor`, `RemovalStatus`, `ArmChange`, `StepReport` | poll 500 ms; probe 1.5 s; ≤ 16 probed devices; challenge TTL 5 s |

No logging, no `unsafe`, no ioctl; error values carry no path, credential id or key.

## 4. Admin CLI

`key enroll --user --label [--device hidrawN] [--dir]`: root, then a terminal, then names,
`check_enroll`, `choose_device`, PIN without echo (≤ 256 bytes read), open (3 s), enrol (60 s),
touch prompt; prints key id, label and user only. `key purge [--dir]`: root; prints the count.
`KeyRow { status: active|revoked, compromised: bool }`, `status_text()`.

## 5. Daemon

`[hwkey] lock_on_removal` (`HwkeySettings`, `deny_unknown_fields`, in `KNOWN_DAEMON_KEYS`).
`crates/daemon/src/hwkey.rs`: `RemovalStepper`, `spawn_removal_runner(stepper, locker, interval,
status_dir)`, `RemovalRunner::stop(budget)`, `encode_status`, `write_status` (`0640`, atomic,
`O_NOFOLLOW`), `remove_status`. One lock request per `Lock` step through a channel of 1 to an
async task calling `SessionLocker::lock_seat_sessions` under 3 s. Logs carry enums only. The
unit keeps `DevicePolicy=closed`; the hidraw drop-in is written by setup (PR 5).

## 6. Invariants affected

HWK15 (consumers widened to the daemon, restricted to four daemon files and one opt-in runner);
PXY21 untouched (the daemon module imports `SessionLocker` through the crate root re-export);
the daemon docs contract maps `HwkeyConfigFile` to `[hwkey]`.
