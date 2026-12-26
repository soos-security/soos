# Architect Spec — Security Key PIN Blind Relay and Unlock Modes (PR 3 of #817)

- **Issue**: GitHub #817 — **Branch**: `feat/fido2-pin-relay-modes` — **Walkthrough**: 414
- **ADR**: 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes" (amends item (3)
  of ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal": the PAM
  dependency graph gains the pure `soos-ctap-pin`)
- **Matrix**: HWK23–HWK36 (HWK15 widened; HWK31–HWK36 from the candid review of 2026-12-13)
- **Owner decisions (2026-12-12)**: the PIN path is the blind relay (the PIN never crosses IPC in
  any form); `key_only` means the key only; `fallback` accepts the key only when the camera is
  unavailable, never after a face mismatch; an unreadable sysfs does not lock.

## 1. Scope

1. `soos-ctap-pin` (new pure crate): the platform math of PIN/UV auth protocols 1 and 2, moved
   out of `soos-hwkey-adapter::pin_protocol` (which keeps its API as wrappers) so that
   `pam_soos.so` links it without hidraw, Tokio or the key crates.
2. Four bounded tagged messages in `soos-protocol::key_relay` (`KeyPinChallenge` `0xB0`,
   `KeyPinHash` `0xA2`, `KeyPinToken` `0xB1`, `KeyPinParam` `0xA3`) and their strict decoders.
3. PAM: `AuthConversation` (`connected`, `key_pin`, `key_touch`),
   `authenticate_before_with_conversation` (the exchange body; `authenticate_before_with_progress`
   wraps it), `run_key_relay`, `send_key_pin_hash` (`SO_PEERCRED` root check right before the
   write), `relay_peer_uid`, `PamFeedback::key_pin` (`PAM_PROMPT_ECHO_OFF`).
4. Adapter: `relay` (`PinRelay`, `RelayOpener`, `HidrawRelayOpener`, `holds_credential`,
   `supports_relay`), the mock's real protocol-2 authenticator side, `hidraw::open_verified`.
5. Daemon: `[hwkey] mode` (strict), `hwkey_unlock::KeyUnlock` (relay driver, challenge book,
   verification, commit, `decide`), dispatcher step 7b (`key_only`) and phase 1b (relay).
6. Review minors of PR 2: MINOR-1 (probe backoff), MINOR-2 (stop between probes), MINOR-3 (PIN
   temporaries and fixed PIN buffer), MINOR-4 (open by identity), MINOR-6 (root peer check), and
   the echo restore on Ctrl-C of `key enroll`.

Out of scope: plain-stick I/O (PR 4); setup, GUI, `soos-admin status`, the hidraw drop-in and the
hardware check (PR 5).

## 2. Types

- `soos_ctap_pin::{Pin, SharedSecret, PlatformKey, PinProtocolError, relay_pin_hash,
  relay_pin_uv_auth_param, authenticate, hkdf_sha256_32, aes256_cbc_encrypt, aes256_cbc_decrypt}`.
- `soos_protocol::key_relay::{KeyPinChallenge, KeyPinHash, KeyPinToken, KeyPinParam, DaemonReply,
  decode_daemon_reply, decode_key_pin_hash, decode_key_pin_param, sec1_point, split_sec1_point}`;
  every message has `encode`, `continues(&request_id)`, a redacted `Debug` and zeroizes on drop.
- `pam_soos::ipc::{AuthConversation, authenticate_before_with_conversation, send_key_pin_hash,
  relay_peer_uid, IpcError::KeyRelay}`; `pam_soos::{KEY_PIN_PROMPT, KEY_TOUCH_MESSAGE}`.
- `soos_hwkey_adapter::{PinRelay, RelayOpener, HidrawRelayOpener, holds_credential,
  supports_relay, MAX_UNLOCK_DEVICES}`; `removal_monitor::{PROBE_BACKOFF_FIRST_MS,
  PROBE_BACKOFF_MAX_MS, MAX_PROBE_FAILURES}`; `RemovalMonitor::step_with_stop`.
- `soos_daemon::hwkey_unlock::{KeyUnlock, KeyOpener, SystemKeyOpener, RelayKey, KeyRelayStart,
  RelayAborted, face_outcome, KEY_PIN_ENTRY_TIMEOUT_MS, KEY_OPEN_TIMEOUT_MS,
  KEY_UNLOCK_CHALLENGE_TTL_MS}`; `HwkeySettings::mode`; `ConnectionDispatcher::with_hwkey_unlock`.

## 3. Invariants

- Off by default and byte-identical: no `KeyUnlock` is built for `mode = off`, the dispatcher
  drops an `off` policy, and the PAM module starts the relay only on a frame ending with `0xB0`.
- The PIN never leaves `pam_soos.so`; the daemon sees `pinHashEnc` and the encrypted token only.
- The PIN hash is written only after `verify_daemon_peer(stream, 0)` on the same socket (the
  `test-daemon-uid` feature alone relaxes root).
- Every PAM socket step has a deadline: the challenge under the request budget, every step after
  the PIN prompt under a fresh clamped `timeout_ms` budget. The PIN prompt is human time.
- Only a committed unlock proof reaches `decide`; every refusal or error is a non-`Allow`
  verdict; the PAM module returns `PAM_SUCCESS` only on `Allow`.
- No PIN, hash, token, param, nonce, credential id or user name is logged.

## 4. Tests (red first)

HWK23 (`crates/ctap-pin/tests/it.rs`), HWK24 (`crates/protocol/tests/key_relay_tests.rs`), HWK25
(`crates/hwkey-adapter/tests/it/relay_tests.rs`), HWK26 (`removal_monitor_tests`,
`hwkey_removal_tests`), HWK27 (`key_command_tests`), HWK28 (`crates/pam/tests/key_relay_tests.rs`),
HWK29 (`crates/daemon/tests/it/hwkey_unlock_tests.rs`), HWK30
(`tests/invariants/src/hwkey_relay_contract.rs`).

## 5. Revision after the candid review (2026-12-13)

- Step 7a `key_path_gates` for every key mode: shadow password lock, one attempt reservation
  (8c skips its own), presentation-attack back-off; without a pipeline nothing is authorized.
- `PamConfig::key_pin` (bare `key_pin` argument, off by default) gates the PIN prompt.
- `PinRelay::read_pin_retries` (`clientPIN.getPinRetries`); `KEY_MIN_PIN_RETRIES` = 3 and
  `KEY_MODE_MIN_TIMEOUT_MS` = 5000 in `soos-hwkey`.
- `KeyUnlock`: per-account in-flight set (`MAX_KEY_CEREMONIES` = 16) and a bounded key I/O lock
  never held across a PAM exchange.
- `ResponseOutput::face_success` / `ProcessedOutput::face_success`: the deferred lock-screen
  scan of `key_and_face`, settled in phase 1b with the dead-man record.
- `DaemonConfig::key_mode_timeout_too_short`, the startup warning, and
  `soos_admin_cli::hwkey::key_unlock_summary` for `soos-admin status`.
- `soos-ctap-pin` depends on `p256` with `arithmetic` only.

## 6. Revision after the audit of 2026-12-24 (GitHub #928, finding F-004)

ADR 2026-12-26 "Verified Key Before the PIN Relay"; branch `fix/pin-relay-verified-key`; matrix
HWK46–HWK49; walkthrough 502.

- `holds_credential(key, &CredentialStore, &UserName, deadline)` replaces the allow-list form: a
  `ChallengeBook` challenge (`Purpose::Presence`), then `verify_presence`. No unverified form is
  left.
- `first_holding(candidates, store, user, deadline)`: the selection loop, separate from hidraw so
  that it is tested.
- `RelayOpener::open_holding` and `soos_daemon::hwkey_unlock::KeyOpener::open_holding` take the
  store and the user instead of an allow list.
- `AuthenticatorError::Unproven`: `Deny` / `PolicyRefused` in the daemon, `PAM_IGNORE` as every
  refusal.
