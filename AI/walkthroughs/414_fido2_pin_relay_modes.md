# Walkthrough 414 — Physical security key: PIN blind relay and unlock modes

- **Date**: 2026-12-12
- **Issue**: GitHub #817 (third PR) — **Branch**: `feat/fido2-pin-relay-modes`
- **Decisions**: owner decisions of 2026-12-12 (blind relay, the PIN never crosses IPC;
  `key_only` is the key only; `fallback` only when the camera is unavailable; an unreadable sysfs
  does not lock)
- **ADR**: 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"
- **Spec**: `AI/architect_spec_hwkey_pin_relay.md`
- **Matrix criteria**: HWK23–HWK30 (HWK15 widened; HWK17 and the HWK27 echo restore still need
  the hardware check of PR 5)

## 1. Context

PR 2 (walkthrough 411) made a real key talk to soos: transport, enrolment and the lock on
removal. Unlocking with the key was left for this PR, because the PIN must reach the key without
ever crossing the daemon socket in clear or hashed form.

## 2. Change

- **`soos-ctap-pin`** (new pure crate): the platform math of PIN/UV auth protocols 1 and 2,
  moved out of `soos-hwkey-adapter::pin_protocol` (now thin wrappers) so `pam_soos.so` can link
  it without hidraw, Tokio or the key crates. Every temporary is zeroized.
- **Wire** (`soos-protocol::key_relay`, `Docs/IPC_PROTOCOL.md` §15): `KeyPinChallenge` (`0xB0`),
  `KeyPinHash` (`0xA2`), `KeyPinToken` (`0xB1`), `KeyPinParam` (`0xA3`), fixed size, strict tag,
  bound to the `Auth` request id.
- **PAM** (`ipc.rs`, `lib.rs`): the exchange body moved to
  `authenticate_before_with_conversation`; a `0xB0` frame starts `run_key_relay`: PIN prompt
  (echo off), ECDH and `pinHashEnc` in the module, `SO_PEERCRED` root check right before the hash
  is written, `pinUvAuthParam` from the decrypted token, then the usual final `Response` checks
  under a fresh clamped budget. Feedback: a touch prompt, then "Security key verified" or "not
  accepted".
- **Adapter** (`relay`, `mock`, `hidraw::open_verified`): the daemon side of the relay, the
  silent probe that picks the key holding the credential, the mock's real protocol-2
  authenticator side, and opening by identity.
- **Daemon** (`config.rs`, `hwkey_unlock.rs`, `dispatcher.rs`, `main.rs`): `[hwkey] mode`
  (strict); `key_only` stops after the gates (step 7b), `key_and_face` and `fallback` read the
  face answer; the relay runs in phase 1b with its own bounds; only a committed unlock proof
  reaches `soos_hwkey::decide`.
- **Review minors of PR 2**: probe backoff (MINOR-1), stop between probes (MINOR-2), PIN
  temporaries and the fixed PIN buffer (MINOR-3), open by identity (MINOR-4), root peer check
  (MINOR-6), echo restore on Ctrl-C in `key enroll`.

## 3. Test contract changes (old → new, no assertion weakened)

- DPK8 (`tests/invariants/src/pam_daemon_peer_contract.rs`): the checked function
  `pub fn authenticate_before_with_progress` → `pub fn authenticate_before_with_conversation`
  (same assertions: connect < `SO_PEERCRED` check < write, one check, check before the nonce).
- DAL20 (`tests/invariants/src/lib.rs`): the checked function as above, and the callback text
  `on_connected();` → `conversation.connected();` (same ordering assertion).
- HWK15 (`tests/invariants/src/hwkey_crate_contract.rs`): `DAEMON_HWKEY_FILES` gains
  `crates/daemon/src/hwkey_unlock.rs` and `crates/daemon/src/dispatcher.rs`; new assertions that
  the unlock is built only behind `mode != off` and that the dispatcher drops an `off` policy.
- `crates/ctap-pin/tests/it.rs` and `crates/hwkey-adapter/tests/it/relay_tests.rs`: lint allows
  only (`arithmetic_side_effects`, `cast_possible_truncation`, `panic_in_result_fn`).
- `crates/admin-cli/tests/key_command_tests.rs`: the lint allow list gains
  `arithmetic_side_effects` for the new HWK27 test.

## 4. Verification

`cargo test --locked` of `soos-ctap-pin`, `soos-protocol`, `soos-hwkey`, `soos-hwkey-adapter`,
`soos-pam` (with and without `test-daemon-uid`), `soos-admin-cli`, `soos-daemon` and
`soos-invariants`; clippy `-D warnings` on all targets; `cargo fmt --check`.

## 5. Left for later

- PR 4: plain-stick I/O. PR 5: setup Advanced mode (the hidraw `DeviceAllow` drop-in, without
  which every key mode refuses), `soos-admin status`, GUI, and the hardware check (YubiKey, Pico 2
  key): PIN relay, touch timing, echo restore on Ctrl-C, opening by identity.
- Known limits listed in item (8) of the ADR (face side effects before the key in
  `key_and_face`, no daemon-side key attempt limit, an unlock does not arm the removal lock,
  probe/unlock contention, `test-pam` cannot relay).
