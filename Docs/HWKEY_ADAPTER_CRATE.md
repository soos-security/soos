# `soos-hwkey-adapter` — physical security key adapter

`crates/hwkey-adapter` (`soos-hwkey-adapter`) connects the pure `soos-hwkey` logic to the
system: the authenticator seam, FIDO device discovery through hidraw, and the credential store
file. ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal" (GitHub #817).

- Pure Rust: no libfido2, no hidapi, no udev library, no FFI and no `unsafe`
  (`#![forbid(unsafe_code)]`). hidraw is plain file I/O and FIDO devices are recognised from the
  report descriptor sysfs exposes, so no ioctl is needed.
- No logging. Errors are fixed English reason classes without a path, credential id or key.
- Consumer: `soos-admin-cli` (`key list | revoke`); the daemon is wired in the next slice;
  `soos-pam` never depends on it.

## Modules

| Module | What it holds |
|---|---|
| `authenticator` | `Authenticator::get_assertion(&AssertionRequest, deadline)`: one bounded CTAP2 `authenticatorGetAssertion`. The PIN is never an input: only the opaque `PinUvAuthParam` computed by the PIN holder (protocol 1: 16 bytes, protocol 2: 32 bytes). CTAP status bytes map to `AuthenticatorError` (`PinInvalid`, `PinBlocked`, `UserActionTimeout`, `NoCredentials`, `DeviceRemoved`, `Timeout`, …). |
| `mock` | `MockAuthenticator` (feature `mock`, enabled only from `[dev-dependencies]`): a deterministic software key with a PIN retry counter that blocks at zero, a touch script, a signature counter, unplugging, flag tampering and counter rewind. |
| `ctaphid` | CTAPHID framing over 64-byte HID reports: `encode_message`, `Reassembler` (channel, sequence and size checks, keepalive with "touch needed", device errors); messages at most 7609 bytes. |
| `hidraw` | `discover(/sys/class/hidraw)`: FIDO nodes (usage page `0xF1D0`, usage `0x01`), at most 256 entries and 4 KiB descriptors; `still_present`, the removal poll (an unreadable sysfs reads as present: a missed lock is the behaviour without the feature). |
| `store_file` | `CredentialStoreFile`: `/var/lib/soos/hwkey/credentials`, root-owned `0600` in a `0700` directory; symlinks refused (`O_NOFOLLOW`), foreign or too open entries refused; `update` takes an exclusive `flock` within 2 s, applies the change, writes a temporary file (`create_new`, `sync_all`), renames it and syncs the directory; nothing is written when the change is refused. |
| `random` | `key_id`, `nonce`, `pad_secret` from `getrandom`. |

## `soos-admin key`

| Command | Effect |
|---|---|
| `soos-admin key list [--format json]` | Key id, user, label, kind (`fido2` / `stick`) and status (`active`, `revoked`, `compromised`). Never a credential id, public key, pad or counter. |
| `soos-admin key revoke <key-id>` | Revokes the key for ever (a lost or stolen key); it stays listed as `revoked`. |

Both are root only. `soos-admin key enroll` needs the hardware transport and comes with it.

## Next slice: the hidraw transport

A `HidrawAuthenticator` implements `Authenticator` over `/dev/hidrawN`: `CTAPHID_INIT` on the
broadcast channel, CBOR `authenticatorGetAssertion` and `authenticatorMakeCredential`
(`credProtect` 2, ES256), keepalive handling, `CTAPHID_CANCEL` and return at the deadline,
non-blocking reads polled under the deadline. PIN/UV auth protocol 2 adds the `cbc` and `hkdf`
RustCrypto crates through the `deny.toml` review.

## Tests

`crates/hwkey-adapter/tests/it` (one binary): `mock_flow_tests` (HWK8: every mode end to end,
wrong PIN and PIN blocked, no PIN, no touch, a key lying about its flags, counter rewind,
replayed answer, revoked key, unplugged, late or foreign key, silent presence and removal lock
once, redacted `Debug`), `ctaphid_tests` (HWK9), `hidraw_tests` (HWK10, a sysfs-shaped temporary
tree), `store_file_tests` (HWK11). `crates/admin-cli/tests/key_command_tests.rs` (HWK12).
