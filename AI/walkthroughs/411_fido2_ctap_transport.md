# Walkthrough 411 — Physical security key: CTAP2 transport, enrolment, lock on removal

- **Date**: 2026-12-12
- **Issue**: GitHub #817 (second PR) — **Branch**: `feat/fido2-ctap-transport`
- **Decisions**: owner decisions of 2026-12-12 (keep the PIN blind relay; an unreadable sysfs
  never locks but reads `unknown` in the status)
- **ADR**: 2026-12-12 "Physical Security Key Transport and Enrolment"
- **Spec**: `AI/architect_spec_hwkey_transport.md`
- **Matrix criteria**: HWK18–HWK22 (HWK10 and HWK15 widened; HWK17 still pending hardware)

## 1. Context

PR 1 (walkthrough 410) delivered the pure key logic and an adapter seam with a mock. This PR
makes a real key talk to soos: a pure Rust CTAP2 transport over `/dev/hidrawN`, enrolment from
`soos-admin`, and the daemon's lock on removal. Unlocking with a key (the PIN relay through PAM
and the dispatcher modes) stays for PR 3.

## 2. Change

- **Transport** (`soos-hwkey-adapter::transport`, `ctap2`, `hid_authenticator`): CTAPHID INIT,
  CBOR requests built canonically with `ciborium` and decoded with a depth limit, keepalives
  counted, CANCEL at the deadline, every wait a `poll`; hang-up reads as a removed key.
- **PIN protocol** (`pin_protocol`): protocols 2 and 1 for enrolment, in the admin process,
  on `p256`, `sha2`, `hmac` and the `aes` block cipher; the PIN is zeroized and never shown.
- **Enrolment** (`enroll`, `soos-admin key enroll`): store limits and label first, then the
  key's PIN support and `credProtect`; the made credential must carry UP, UV and `credProtect`
  2; nothing is stored on any failure; only the key id, user and label are printed.
- **Removal** (`hidraw`, `removal_monitor`, `crates/daemon/src/hwkey.rs`): a stable device
  identity, a tri-state presence, a monitor that arms only on a verified and committed silent
  presence, and a daemon thread behind `[hwkey] lock_on_removal` that locks once through the
  walk-away lock action and writes `<socket_dir>/hwkey-status`.
- **Review minors**: `Challenge` is not `Clone`; `decide` takes a `CommittedUnlock`;
  `key purge`; `key list` shows `revoked, compromised`; zero-counter tests and the ADR wording.

## 3. Changed assertions (old → new)

- `crates/hwkey-adapter/tests/it/hidraw_tests.rs`, `test_hwk10_removal_poll`:
  `assert!(still_present(.., "hidraw4"))` and twice `assert!(!still_present(..))` became
  `assert_eq!(still_present(.., &armed), DeviceState::Present)` and twice
  `assert_eq!(.., DeviceState::Absent)` (the API is tri-state and takes the device identity;
  the same three outcomes are asserted, now exactly).
- `tests/invariants/src/hwkey_crate_contract.rs`, HWK15: "no daemon source names hwkey" became
  "only `hwkey.rs`, `main.rs`, `config.rs` and `lib.rs` of the daemon name it, and the single
  runner starts only behind `[hwkey] lock_on_removal`"; the daemon manifest joined the allowed
  consumers. The PAM checks are unchanged.
- `tests/invariants/src/daemon_docs_contract.rs`: `CONFIG_FILE_TABLES` gained
  `("HwkeyConfigFile", "hwkey")` (14 → 15 entries).

Helper-only changes (no assertion changed): `mode_tests::fido_proof` and
`mock_flow_tests::Flow::unlock` now return a `CommittedUnlock`.

## 4. Verification

`cargo test` of `soos-hwkey`, `soos-hwkey-adapter`, `soos-admin-cli`, `soos-daemon` and
`soos-invariants`; clippy with `-D warnings` on the touched crates; `cargo fmt --check`.

## 5. Only hardware can verify

A YubiKey and a Pico 2 with pico-fido: INIT, keepalive and cancel timing, PIN protocols 1 and 2
against real firmware, `credProtect` reporting, the sysfs identity across hotplug, the hidraw
`DeviceAllow` drop-in of the daemon unit, and the logind lock on removal (HWK17, PR 5).

## 6. Next

PR 3: PIN blind relay and `[hwkey] mode` (with MINOR-6, `SO_PEERCRED` on the relay). PR 4: the
plain stick I/O. PR 5: setup (including the `DeviceAllow=char-hidraw rw` drop-in), the
`soos-admin status` and GUI view of `hwkey-status`, and the hardware check.
