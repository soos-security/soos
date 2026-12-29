# `soos-hwkey-adapter` — physical security key adapter

`crates/hwkey-adapter` (`soos-hwkey-adapter`) connects the pure `soos-hwkey` logic to the
system: the authenticator seam, FIDO device discovery through hidraw, and the credential store
file, the CTAP2 transport over hidraw, enrolment and the removal monitor. ADR 2026-12-12
"Physical Security Key Unlock (FIDO2) and Lock on Removal" and ADR 2026-12-12
"Physical Security Key Transport and Enrolment" (GitHub #817); the plain-stick I/O follows
ADR 2026-12-18 "Physical Security Key Plain-Stick I/O" (GitHub #817 PR 4).

- Pure Rust: no libfido2, no hidapi, no udev library, no FFI and no `unsafe`
  (`#![forbid(unsafe_code)]`). hidraw is plain file I/O waited on with `poll` (nix), and FIDO
  devices are recognised from the report descriptor sysfs exposes, so no ioctl is needed.
- CBOR through `ciborium` (recursion limit 16, trailing bytes refused); PIN/UV auth protocols 1
  and 2 from the pure crate `soos-ctap-pin` (`Docs/CTAP_PIN_CRATE.md`, shared with the PIN blind
  relay of `pam_soos.so` since GitHub #817 PR 3; `pin_protocol` keeps its API as thin wrappers
  adding `getrandom`).
- No logging. Errors are fixed English reason classes without a path, credential id or key.
- Consumers: `soos-admin-cli` (`key enroll | enroll-stick | list | revoke | purge`) and `soos-daemon` (lock on
  removal behind `[hwkey] lock_on_removal`, and the unlock modes behind `[hwkey] mode`, ADR
  2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"); `soos-pam` never depends
  on it.

## Modules

| Module | What it holds |
|---|---|
| `authenticator` | `Authenticator::get_assertion(&AssertionRequest, deadline)`: one bounded CTAP2 `authenticatorGetAssertion`. The PIN is never an input: only the opaque `PinUvAuthParam` computed by the PIN holder (protocol 1: 16 bytes, protocol 2: 32 bytes). CTAP status bytes map to `AuthenticatorError` (`PinInvalid`, `PinBlocked`, `UserActionTimeout`, `NoCredentials`, `Unproven`, `NoPinRelay`, `DeviceRemoved`, `Timeout`, …). |
| `mock` | `MockAuthenticator` (feature `mock`, enabled only from `[dev-dependencies]`): a deterministic software key with a PIN retry counter that blocks at zero, a touch script, a signature counter, unplugging, flag tampering and counter rewind. |
| `ctaphid` | CTAPHID framing over 64-byte HID reports: `encode_message`, `Reassembler` (channel, sequence and size checks, keepalive with "touch needed", device errors); messages at most 7609 bytes. |
| `hidraw` | `scan` / `discover(/sys/class/hidraw)`: FIDO nodes (usage page `0xF1D0`, usage `0x01`), at most 256 entries and 4 KiB descriptors, each with its `DeviceIdentity` (the canonical path of `hidrawN/device`, which ends with the never-reused HID instance name, so a new device on the same `hidrawN` is a different key); `still_present(class_dir, &identity) -> DeviceState`: `Present`, `Absent`, or `Unknown` when sysfs cannot be read or the scan was incomplete (`Unknown` never locks). |
| `transport` | `HidDevice` (one 64-byte report in or out under a deadline), `HidrawDevice` (`/dev/hidrawN` opened non-blocking with `O_NOFOLLOW`, a character device only, every wait a `poll`; hang-up or a zero-byte read is `DeviceRemoved`), `CtapHidChannel` (`CTAPHID_INIT` with a random nonce on the broadcast channel, CBOR request and answer, keepalive counted, `CTAPHID_CANCEL` sent at the deadline). |
| `ctap2` | Canonical CBOR of `authenticatorGetInfo`, `authenticatorMakeCredential` (rp `pam://soos`, ES256 only, `credProtect` 2, non-resident), `authenticatorGetAssertion` (allow list, `up`, PIN param) and `authenticatorClientPIN` (key agreement, PIN token with permissions); bounded decoding that checks the `rpIdHash`, the attested credential and the allow list. Attestation is not verified (the trust is the root enrolment act). |
| `pin_protocol` | Wrappers over `soos-ctap-pin`: `Pin` (4–63 bytes, zeroized, redacted; `from_bytes` for a fixed buffer), `PlatformKey` (fresh P-256 ECDH key from `getrandom`), `SharedSecret` (protocol 1: SHA-256 of the shared point, zero IV, 16-byte param; protocol 2: HKDF keys, random IV, 32-byte param), `authenticate`. Every temporary (the PIN hash, `Z`, protocol-1 `SHA-256(Z)`, CBC blocks) is zeroized in `soos-ctap-pin`. |
| `relay` | The daemon side of the PIN blind relay (GitHub #817 PR 3): `PinRelay` (`relay_info`, `key_agreement`, `relay_pin_token` forwarding the PAM module's platform point and `pinHashEnc` in `getPinUvAuthTokenUsingPinWithPermissions` with permission `ga`, or `getPinToken`), `supports_relay` (PIN set and protocol 2), `holds_credential` (silent assertion over a fresh `Purpose::Presence` challenge, verified against the stored public key with `verify_presence`; anything that does not verify is `Unproven`; costs no PIN retry, stores no counter; GitHub #928), `first_holding` (the first device that passes it, at most `MAX_UNLOCK_DEVICES` = 4, one opened at a time; when none does, an `Unproven` device is reported before any other error), `RelayOpener` / `HidrawRelayOpener` (`first_holding` over the scanned nodes, each opened by identity). A device that only echoes an enrolled credential id is passed over before its info, retry count or key-agreement point is read. **Remaining limit**: a device that can forward the probe to the genuine key (placed inline between it and the computer, for example) passes it and can still answer with its own key-agreement point; CTAP2 does not authenticate that point. The mock implements the real authenticator side of protocol 2. |
| `hid_authenticator` | `HidAuthenticator<D: HidDevice>`: `Authenticator` and `CredentialMaker` over a CTAPHID channel, including the PIN token flow. |
| `enroll` | `CredentialMaker` seam and `enroll(store, request, maker, pin, deadline, before_touch)`: store limits and label checked first, then a key with a PIN, PIN support and `credProtect`; the made credential must carry UP, UV and `credProtect` 2, and the key must then prove it by one verified silent assertion (`holds_credential`; `NoSilentAnswer` otherwise); nothing is stored on any failure. `KeyUse::of(&info)`: `Unlock`, or `LockOnRemovalOnly` for a key without PIN protocol 2, which `enroll` accepts and the caller must announce (GitHub #931). |
| `removal_monitor` | `RemovalMonitor::step(now_ms) -> StepReport`: disarmed and enabled, it probes each new FIDO device with a silent `getAssertion` (no touch, no PIN, 1.5 s) per user with an enrolled key, verifies the presence proof and commits its counter before arming; only a probe that completed is remembered, a failed one (open error, timeout, busy key) is retried after 1 s, doubling up to 30 s, at most 5 times (review MINOR-1); `step_with_stop` checks a stop request between two probes (review MINOR-2); devices are opened by identity: the opened descriptor's device number must match sysfs `hidrawN/dev` and `hidrawN/device` must still resolve to the scanned identity (`hidraw::open_verified`, review MINOR-4); armed, it polls `still_present` and returns one `RemovalAction::Lock` per removal; a revoked armed key disarms. `RemovalStatus` (`disarmed`, `present`, `absent`, `unknown`) is what the daemon writes to its status file. |
| `stick` | Plain-stick I/O (#817 PR 4). `StickLocator::locate(&VolumeId)`: the `/dev/disk/by-uuid/<uuid>` link (must be a symbolic link; its target name `[A-Za-z0-9._:-]{1,64}`) names the block device, `/sys/class/block/<name>/dev` (at most 32 bytes) gives `major:minor`, and `/proc/self/mountinfo` (at most 1 MiB and 8192 lines, `\NNN` escapes decoded) gives the mounts of that device whose root is `/` (at most `MAX_STICK_MOUNTS` = 16); unplugged or unmounted is `NotPresent`. Nothing is ever mounted: the desktop automounter or the owner mounts the stick. Each `StickMount` read or write opens the mount point once (`O_DIRECTORY | O_NOFOLLOW`, its device checked) and works relative to that descriptor: `read_pad` checks `.soos-hwkey-pad` with `fstatat` (`AT_SYMLINK_NOFOLLOW`) before opening it (a link is `Symlink`, a FIFO or device node `WrongType`, never opened), opens it with `O_NOFOLLOW` through `/proc/self/fd/<fd>/` (no `unsafe`), requires the same inode, a regular file on the volume's device (`WrongDevice` otherwise) and at most 256 bytes, into a zeroized buffer; `write_pad` `unlinkat`s a stale `.soos-hwkey-pad.tmp`, creates it `create_new` + `O_NOFOLLOW` `0600` on the same device, `sync_all`, `renameat`, syncs the directory and reads the pad back. `CredentialStoreFile::stick_lock` is an exclusive `flock` on `.stick-lock` (at most 2 s, `Busy` otherwise) that `unlock_with_stick` and `enroll_stick` hold from the pad read to the commit, in the thread doing the I/O, so two rotations never interleave even when a timed-out request's thread is still writing. `unlock_with_stick(store, locator, user, next)`: the first mounted bound stick of the user; its pad must carry the record's key id; the verification is persisted under the store lock whatever it says (a detected copy stays detected), the next pad is written and read back, and only then `commit_stick` returns the `CommittedStick` (only for this call's own rotation) (`StickOutcome::{NotPlugged, Unlocked, Refused}`). `enroll_stick`: store rules and volume checked first, pad generation 0 written and read back, then the record; if the store then refuses, the stick's previous pad file is put back. **#817 PR 5**: `StickLocator::system()` also checks, on the opened mount point, that it is the root of a mount found in the table (`..` on another device or itself, and the `mnt_id` of `/proc/self/fdinfo/<fd>` equal to the table line's id), else `NotMountRoot`; the listed mounts are tried in table order and the first that passes is used, because the stick drop-in makes systemd list the stick twice with the hidden mount first, and the table is read again while the descriptor is open and must still list that id with the stick's device and root `/` (GitHub #930); `StickLocator::new` (tests) skips it unless `with_mount_root_check()`. `unlock_with_stick(store, locator, user, next, claim)` locates the stick first (none mounted is `NotPlugged` without asking anything), then asks `claim(&key_id)` (the daemon's per-stick guard, held until it returns; `None` is `StickRefusal::Busy`), then takes the rotation lock of that stick's volume (shared with `enroll_stick`). |
| `store_file` | `CredentialStoreFile`: `/var/lib/soos/hwkey/credentials`, root-owned `0600` in a `0700` directory; symlinks refused (`O_NOFOLLOW`), foreign or too open entries refused; `update` takes an exclusive `flock` within 2 s, applies the change, writes a temporary file (`create_new`, `sync_all`), renames it and syncs the directory; nothing is written when the change is refused. `stick_lock(&VolumeId)` is the rotation lock of one plain stick volume (`stick_lock_name`: `.stick-lock-` and `stick_lock_tag`, the hex SHA-256 of `"soos-hwkey-stick-lock-v1\0"` and the UUID, so the name never carries the UUID; waited for at most 2 s, `with_stick_lock_timeout` for tests; one per stick since #817 PR 5, so a hung stick never holds back another one, and keyed on the volume since its second part, so an enrolment of a new key id serialises with a rotation of the same volume); `prune_stick_locks` (run by `soos-admin key purge`) keeps the lock of every volume still in the store (`CredentialStore::stick_volumes`, any status) and removes the others, the single `.stick-lock` of PR 4 and the per-key-id files of the first part of PR 5, never one somebody holds. Every lock (`lock_named`) re-checks after its `flock` that the path still names the locked inode and opens the path again otherwise, so a waiter never keeps a file the prune unlinked. |
| `random` | `key_id`, `nonce`, `pad_secret` from `getrandom`. |

## `soos-admin key`

| Command | Effect |
|---|---|
| `soos-admin key enroll --user <u> --label <l> [--device hidrawN]` | Enrols the plugged-in FIDO2 key: needs a terminal, asks the key's PIN without echo, then a touch. PIN/UV auth protocol 2 (or 1) runs in the admin process. **Unlocking needs PIN protocol 2**: a key without it is enrolled for lock on removal only, after a warning printed before the touch (do not touch the key to stop). Prints only the key id, user and label. |
| `soos-admin key enroll-stick --user <u> --label <l> --uuid <fs-uuid> --accept-copy-risk` | Enrols a mounted plain USB stick (convenience mode) found by its filesystem UUID (`lsblk -o NAME,UUID,MOUNTPOINT`). Always prints the warning first: a plain stick can be copied (`dd`), a copy is detected only after the genuine stick was used again, so it unlocks **only together with the face** (`[hwkey] mode = "key_and_face"` and `plain_stick = true`), never alone. Refused without `--accept-copy-risk`. Prints only the key id, user and label, never the pad. |
| `soos-admin key list [--format json]` | Key id, user, label, kind (`fido2` / `stick`) and status (`active` or `revoked`, with `compromised` added when a copy was detected, for example `revoked, compromised`). Never a credential id, public key, pad or counter. |
| `soos-admin key revoke <key-id>` | Revokes the key for ever (a lost or stolen key); it stays listed as `revoked`. |
| `soos-admin key purge` | Removes every revoked key from the store, so they stop counting towards its limit, then the rotation lock files of plain sticks no longer in the store. |

All are root only. `soos-admin status` prints the lock-on-removal state (`Key Removal Lock:`) from
the daemon's `/run/soos/hwkey-status`: `off`, `on, disarmed`, `on, armed (key present)`, `on, armed
(key removed ...)` or `on, key state unknown (sysfs unreadable; never locks)`.

The daemon's sandbox needs two drop-ins, shipped in `packaging/hwkey/` (#817 PR 5) and installed by
the setup Advanced mode (`scripts/setup.sh --key-unlock <mode> [--key-plain-stick on|off]`, through
`soos-admin key-unlock`; `Docs/DAEMON.md` section 8c) only while the matching option is on:
`hwkey-fido2.conf` (`DeviceAllow=char-hidraw rw`; the unit keeps `DevicePolicy=closed`; for `[hwkey]
mode` other than `off` or `lock_on_removal = true`) as
`/etc/systemd/system/soos-daemon.service.d/50-soos-hwkey-fido2.conf`, and `hwkey-stick.conf`
(`ReadWritePaths=-/run/media -/media`; `ProtectSystem=strict` stays; for `plain_stick = true`) as
`50-soos-hwkey-stick.conf`. Without setup, copy them by hand and run `systemctl daemon-reload` and
`systemctl restart soos-daemon`; without the first no key opens and the removal monitor never arms,
without the second a stick mounted before the daemon started cannot be rotated (refused, never
accepted).

To build a key yourself from a Raspberry Pi Pico 2 and the pico-fido firmware, and to use it
with these commands, see [Build Your Own FIDO2 Security Key](DIY_SECURITY_KEY.md) (GitHub #818).

## Tests

`crates/hwkey-adapter/tests/it` (one binary): `mock_flow_tests` (HWK8: every mode end to end,
wrong PIN and PIN blocked, no PIN, no touch, a key lying about its flags, counter rewind,
replayed answer, revoked key, unplugged, late or foreign key, silent presence and removal lock
once, redacted `Debug`), `ctaphid_tests` (HWK9), `hidraw_tests` (HWK10, a sysfs-shaped temporary
tree), `store_file_tests` (HWK11), `transport_tests` (HWK18), `enroll_tests` (HWK19) and
`removal_monitor_tests` (HWK20, HWK26), `stick_tests` (HWS3–HWS6, a fake by-uuid, sysfs and
mountinfo view pointing at a real directory so the device check runs on real `st_dev` values)
and `relay_tests` (HWK25, HWK46–HWK47) against `fake_key::SoftCtap`, a software CTAP2 key behind a
scripted `FakeHid` (INIT, keepalives, silence, foreign channels, raw answers, removal).
`crates/admin-cli/tests/it/key_command_tests.rs` (HWK12, HWK21, HWS7);
`crates/daemon/tests/it/hwkey_removal_tests.rs` (HWK22, HWK26),
`crates/daemon/tests/it/hwkey_unlock_tests.rs` (HWK29, HWK48, HWS8–HWS9), `crates/pam/tests/key_relay_tests.rs`
(HWK28), `crates/protocol/tests/key_relay_tests.rs` (HWK24), `crates/ctap-pin/tests/it.rs`
(HWK23).
