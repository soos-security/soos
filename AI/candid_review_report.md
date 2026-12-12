# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `feat/fido2-pin-relay-modes`
- **Base (merge-base)**: `8888c26e`
- **Reviewed-Diff-Fingerprint**: `c0e9639e2f8bea2464f84cc9d9fa1641c3cb2e2fe16e9774b6fd2d66cead38b8`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_hwkey_pin_relay.md`, `AI/walkthroughs/414_fido2_pin_relay_modes.md`,
  `Cargo.lock`, `Cargo.toml`, `Docs/{CTAP_PIN_CRATE,DAEMON,HWKEY_ADAPTER_CRATE,IPC_PROTOCOL,PAM_MODULE,README}.md`,
  `crates/admin-cli/{Cargo.toml,src/hwkey.rs,src/main.rs,tests/key_command_tests.rs}`,
  `crates/ctap-pin/{Cargo.toml,src/lib.rs,tests/it.rs}`,
  `crates/daemon/{Cargo.toml,src/account_binding.rs,src/config.rs,src/dispatcher.rs,src/hwkey.rs,src/hwkey_unlock.rs,src/lib.rs,src/main.rs}`,
  `crates/daemon/tests/{common/mod.rs,it/hwkey_removal_tests.rs,it/hwkey_unlock_tests.rs,it/main.rs}`,
  `crates/hwkey-adapter/{Cargo.toml,src/ctap2.rs,src/hid_authenticator.rs,src/hidraw.rs,src/lib.rs,src/mock.rs,src/pin_protocol.rs,src/relay.rs,src/removal_monitor.rs,src/transport.rs}`,
  `crates/hwkey-adapter/tests/it/{main.rs,relay_tests.rs,removal_monitor_tests.rs}`,
  `crates/hwkey/src/{lib.rs,mode.rs}`,
  `crates/pam/{Cargo.toml,src/config.rs,src/ipc.rs,src/lib.rs,tests/key_relay_tests.rs}`,
  `crates/protocol/{src/key_relay.rs,src/lib.rs,tests/key_relay_tests.rs}`,
  `tests/invariants/src/{hwkey_crate_contract.rs,hwkey_relay_contract.rs,lib.rs,pam_daemon_peer_contract.rs}`

## 1. Executive Summary

This is a re-review of the full diff against `main` after the follow-ups to the previous report.
That report had fingerprint `3e02c694…` and verdict CHANGES_REQUESTED, with MAJOR-1, MAJOR-2,
MINOR-1 to MINOR-5 and one suggestion. Every earlier finding is fixed.

- **Former MAJOR-1:** a new step 7a runs the key path's gates in every key mode before the key
  can be reached. They are the shadow password lock, one per-UID attempt reservation and the PAD
  back-off.
- **Former MAJOR-2:** two independent guards.
  - The PIN is asked only on stacks carrying the bare `key_pin` argument. No packaged stack and no
    generator emits it.
  - The daemon reads `getPinRetries` and never relays below `KEY_MIN_PIN_RETRIES = 3`.
- **Former MINOR-1:** the threat model is now stated honestly.
- **Former MINOR-2:** the deadline exception is owner-approved and recorded narrowly in
  `AGENTS.md` and ADR 2026-09-30.
- **Former MINOR-3:** concurrency is per account, and the device lock is never held across a PAM
  prompt.
- **Former MINOR-4:** the face success effects of `key_and_face` are deferred until the key
  decides.
- **Former MINOR-5:** a startup warning and a `soos-admin status` line.
- **Former suggestion:** `p256` now uses `arithmetic` only, so `ecdsa`, `rfc6979` and `signature`
  are gone from the PAM graph.

Two MINOR items remain, and neither blocks the merge.

Tests run (through the build lock, shared target):
- `cargo test --locked -p soos-ctap-pin -p soos-protocol -p soos-pam -p soos-hwkey-adapter
  --all-features`: all green.
- `soos-daemon --test it hwk`: 23 passed.
- `soos-invariants` filtered on `hwk`, `dpk`, `dal`, `pur`, `fil` and `pam`: 10, 4, 3, 24, 92
  and 116 passed.
- `cargo deny --locked check`: advisories, bans, licenses and sources all ok.
- `cargo tree -p soos-pam -e normal`: no tokio, hidraw, hwkey, hwkey-adapter, `getrandom`,
  `ecdsa` or `signature`.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed `assert`/`#[test]` lines against `main`: **none**. The only match is the replaced
  ADR 2026-09-30 paragraph in `AI/DECISIONS.md`, which is documentation. No `#[ignore]`,
  `should_panic`, tolerance or `mod tests` change.
- **DPK8 / DAL20 / HWK15** are unchanged since the previous review: structural retargets to
  `authenticate_before_with_conversation` and `conversation.connected();`. HWK15's allow-list grew
  from 4 to 6 files, with added assertions. Each keeps its meaning.
- **HWK29** (new on this branch, changed by the follow-up; `test_hwk29_wrong_pin_and_blocked_key_never_unlock`):
  - The wrong-PIN loop now expects the key to stop at `KEY_MIN_PIN_RETRIES - 1` instead of 0.
  - This change is required by the MAJOR-2 acceptance (never relay below the floor), so it is not
    a weakening.
  - The test now also asserts that the right PIN below the floor is **not challenged** and is
    `Deny/PolicyRefused`.
  - It keeps the original property: a key forced to 0 retries still refuses the right PIN.
  - Net effect: the test is strengthened.
- **New:** HWK31 (retry floor), HWK32 (the `key_pin` opt-in), HWK33 (a locked account in all
  three modes, including `fallback` after a camera swap), HWK34 (per-account ceremonies), HWK35
  (deferred face effects) and HWK36 (startup warning and status line).
  `crates/daemon/tests/common/mod.rs` gains only harness setup.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Step 7a coverage.** Step 7a (`dispatcher.rs`, `key_path_gates`) runs after gates 5a to 7
  (wire, `SO_PEERCRED`, lock-state, lost mode, local session, proximity, elevation, deadline). It
  runs before 7b (`key_only`) and before all of step 8, so it precedes 8b'' (camera change) and
  every `CameraUnavailable` that `fallback` can turn into a key path. It covers:
  - 8b''' (the shadow lock, where `Undeterminable` never refuses, as before);
  - 8c (the per-UID attempt reservation);
  - 8c-1 (the PAD back-off).

  The refusal verdicts mirror those of the face path. The face-only gates (8b foreign template,
  8b' template account, camera trust) do not apply to the key: the credential store is keyed by
  the current account name, and the camera is irrelevant to it. Without a pipeline, 7a fails
  closed. Each mode was traced: `key_only`, `key_and_face` (face then key), and `fallback` (8b'',
  camera not ready, and camera changed during the consensus). Locked or rate-limited accounts
  never reach `KeyUnlock::run`. PASS.
- **Reservation.** 7a sets `attempt_reserved`, and 8c then skips its own `record_attempt`, so
  exactly one attempt is counted per request (no double count). A reservation is never released;
  that matches the existing semantics, where a request that ends early still counts, so nothing
  leaks.
  - Side effect: in key modes, 8b and 8b' refusals now cost an attempt, which they did not before.
  - `off` never enters 7a.

  Acceptable.
- **`off` is still byte-identical.** 7a, 7b, the empty answer and the `face_success` deferral are
  all gated on `hwkey_unlock.is_some()` or on the mode being `KeyAndFace`. The only change on the
  `off` path is a `face_success: None` field. PASS.
- **MINOR-4 deferral.**
  - In `key_and_face`, a face `Allow` keeps its `ScanGuard` (no dead-man record, no `Recognized`)
    and hands it to Phase 1b.
  - A key `Allow` then records the dead-man success and finishes the scan as `Recognized`. Any
    other verdict finishes it as `NotRecognized`.
  - `RelayAborted`, or a missing relay, drops the guard; it is abandoned and reads `Idle`. Every
    path settles the scan exactly once.
  - Dead-man success for a key `Allow` in `key_only`/`fallback` is consistent: it is an owner
    authentication.

  PASS.
- **MINOR-3 per-account concurrency.**
  - `enter()` checks and inserts the UID under one `std::sync::Mutex`. Poison is recovered with
    `into_inner`, so there is no panic.
  - The `InFlight` guard removes the UID on every exit, including drop on cancellation. The
    `MAX_KEY_CEREMONIES` cap of 16 is checked in the same critical section.
  - Two same-UID requests cannot both enter. Another account is never blocked by an open PIN
    prompt.
  - The device mutex is taken only around each `spawn_blocking` key phase, with a bounded wait,
    and released before every socket write or read to PAM.
  - Two accounts sharing one key can invalidate each other's token (CTAP resets the token on a
    new `getPinUvAuthToken`). The loser fails closed.

  PASS.

### PAM Concurrency & Deadlines

- **The `key_pin` gate.** `if !config.key_pin { return Err(IpcError::KeyRelay) }` runs right
  after the challenge is validated and **before** `conversation.key_pin()`. There is no prompt and
  no retry, and the result is `PAM_IGNORE`. The parser accepts only the exact bare token `key_pin`,
  and the default is `false` (pinned by HWK32).
- **Packaged stacks.** The Debian `soos` and `soos-notify`, Fedora `system-auth` and
  `password-auth`, and Arch `system-auth` and `system-auth.snippet` files contain no `key_pin`. No
  installer, setup or generated PAM line in `crates/` or `scripts/` emits it. `Docs/PAM_MODULE.md`
  forbids it on swaylock and swaylock-plugin.
- **The `AGENTS.md` amendment is narrow.**
  - It names one exception (the security key PIN prompt, a PAM conversation call), records the
    owner approval of 2026-12-13, and states that a fresh clamped `timeout_ms` budget covers every
    later socket step, that the daemon caps its wait for the PIN hash at 60 s, and that "everything
    else stays bounded".
  - The rest of the immutable PAM line is unchanged.
  - ADR 2026-09-30 carries a matching amendment paragraph, and ADR 2026-12-12 item (4)
    cross-references it.

  PASS.

### Panic Safety & Fail-Closed

- No new `unwrap`/`expect`/`panic!`/indexing in production code. `InFlight::drop` and `enter`
  recover from a poisoned lock.
- A low retry count gives `Deny/PolicyRefused` without a challenge. A `getPinRetries` decode
  failure (missing, out of range, not an integer) is an `AuthenticatorError`, so the key path
  stops; the retry floor fails closed.
- `candid_review.sh` audits 1 to 7 are all OK.

### Test Integrity & Anti-Weakening

See §2. HWK29 is the only changed assertion. It follows from the new acceptance line and is
stricter overall.

### Memory, Bounds & Secrets

- **Retry floor.** `read_pin_retries` runs on the opened key inside the bounded open phase, before
  the key agreement and therefore before any PIN is asked. The PAM side cannot influence it.
  - Bypass scenarios tried:
    - PAM skipping the challenge: the daemon refuses any other first frame.
    - The same account twice: blocked by `in_flight`.
    - A key that omits `pinRetries`: protocol error, fail closed.
  - Residual: the read is not atomic with the PIN attempt. It happens up to 60 s before
    `relay_pin_token` and in another device-lock section. Concurrent ceremonies of several accounts
    sharing one key, or a browser using the key meanwhile, can each pass the check at 3 and then
    spend one retry. **MINOR-A.**
- **Threat model.** It is now stated in `key_relay.rs`, `hwkey_unlock.rs`, the IPC and CTAP docs
  and the ADR: a compromised root daemon can substitute the key-agreement point. The risk is
  accepted on the ground that root can read PAM memory anyway. PASS.
- Nothing PIN-derived is logged. The new logs are enum or constant only (`min_retries`, UID).

### Supply Chain & Automation

- `soos-ctap-pin` now uses `p256` with `default-features = false` and `arithmetic`. The PAM graph
  no longer has `ecdsa`, `rfc6979`, `signature`, `sha2` 0.11 or `hmac` 0.13.
- `cargo deny` passes.
- No scripts or CI changed.

### English-Only Policy

All additions are English (audit 7 OK).

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/hwkey_unlock.rs` (phase 1 `read_pin_retries`, then phase 3
  `relay_pin_token`), MINOR-A: the retry floor is checked once, up to `KEY_PIN_ENTRY_TIMEOUT_MS`
  before the PIN attempt, and under a different device-lock section.
  - Concurrent ceremonies of N accounts sharing one key, or another FIDO client using the key in
    that window, can take the key below `KEY_MIN_PIN_RETRIES` (by at most one retry per concurrent
    ceremony).
  - Suggested fix: re-read `getPinRetries` inside the phase-3 device lock, immediately before
    `relay_pin_token`, and refuse below the floor.
  - Low impact: it needs root-enrolled credentials of several accounts on one key, or the owner's
    own concurrent use, and it fails closed.
- **[MINOR]** `crates/daemon/src/dispatcher.rs` step 7a: in key modes the attempt is now reserved
  before 8b and 8b', so a foreign-model or foreign-account template refusal now costs an attempt
  in the face path, which it did not in `off`. This is a stricter, fail-safe change, but it is not
  mentioned in the ADR or `Docs/DAEMON.md`; record it.

## 5. Final Verdict

All earlier CRITICAL and MAJOR findings are resolved, and no new CRITICAL or MAJOR defect was
found. The two remaining MINOR items can be handled in a follow-up.

**VERDICT: APPROVED**
