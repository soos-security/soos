# Walkthrough 410 — Physical security key foundation: ADR, pure crate, adapter seam

- **Date**: 2026-12-12
- **Issue**: GitHub #817 (first PR) — **Branch**: `feat/fido2-key-unlock`
- **Decisions**: owner request of 2026-12-12 (the issue); no owner answers to the open points,
  decided as the safest option and flagged for confirmation in the ADR (items (4) and (11))
- **ADR**: 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal"
- **Spec**: `AI/architect_spec_hwkey.md`
- **Matrix criteria**: HWK1–HWK17 (HWK17 pending hardware)
- **Number**: 401–409 were claimed by parallel branches, so this walkthrough is 410.

## 1. Context

The owner wants a physical key that unlocks when plugged in and confirmed (PIN and touch) and
locks when removed: real FIDO2 keys (YubiKey, Nitrokey, a Pico 2 with pico-fido) and, as a
convenience, a plain USB stick allowed only with the face. Four modes, revocation through
`soos-admin key`, the password always working, off by default.

The whole issue crosses three security boundaries (hardware I/O in the root daemon, the PIN
path through the PAM module, the dispatcher's decision), so it is split. This first PR fixes the
architecture in an ADR and delivers the parts every later slice builds on, without wiring
anything into an authentication path.

## 2. Change

- **ADR**: pure Rust CTAP2 over hidraw in the root daemon, no libfido2 FFI and no third-party
  CTAP crate (no `unsafe`, no C library, no new supply chain); the PAM module only learns the
  daemon's verdict and never depends on the key crates; the PIN never crosses the IPC socket
  (blind relay of PIN/UV auth protocol 2, owner confirmation requested); ES256 only,
  relying party `pam://soos`, `credProtect` 2; single-use challenges; root-only `0600` store
  with permanent revocation; lock on removal by bounded sysfs polling through the dedicated
  `lock_session` of #814; the plain stick's clone warning and its face-only rule; the plan.
- **`crates/hwkey`** (`soos-hwkey`, pure, `#![forbid(unsafe_code)]`, dependencies `p256`,
  `sha2`, `subtle`): `ids`, `record` (store rules and canonical codec), `challenge`, `assertion`
  (`verify_unlock`, `verify_presence`), `pad` (rotating pad, clone detection), `mode`
  (`KeyPolicy`, `decide`), `removal` (`RemovalWatch`). One test binary, `tests/it`.
- **`crates/hwkey-adapter`** (`soos-hwkey-adapter`, `#![forbid(unsafe_code)]`): the
  `Authenticator` seam, `MockAuthenticator` (feature `mock`, dev-dependencies only), CTAPHID
  framing, FIDO discovery through sysfs and the removal poll, the store file (`0700`/`0600`,
  `O_NOFOLLOW`, atomic write under a `flock` taken within 2 s), the random source. One test
  binary, `tests/it`.
- **`soos-admin key list | revoke`** (root only; never prints a credential id, key or counter).
- **Invariants**: `hwkey_crate_contract` (HWK13–HWK16); both crates join
  `test_business_crates_forbid_unsafe_code` (32 → 34); `lexing_contract` refuses both crates in
  the resolved PAM graph.
- **Docs**: `Docs/HWKEY_CRATE.md`, `Docs/HWKEY_ADAPTER_CRATE.md` (indexed in `Docs/README.md`),
  workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`, project facts, `AI/MOCK_STRATEGY.md`.

## 3. TDD record

1. The crate tests (`crates/hwkey/tests/it`, `crates/hwkey-adapter/tests/it`) were written
   against the specified API before the modules existed. They were not compiled separately in
   the red state: the first build already included the implementation.
2. Implementation: the first green run passed every assertion except one of the new
   adapter tests, `test_hwk11_errors_carry_no_path`, whose first draft looked for any `/` in the
   message and so matched the `/` of "I/O"; the draft was corrected to compare the exact
   message before the commit (a new test, never part of an earlier contract). Clippy then asked
   for `as_chunks` and `contains`.
3. `soos-admin key` and its contract test, then the invariant contract and the docs.

## 4. Assertions changed (old → new)

No existing assertion was changed or weakened. Additions to existing invariant tests:

- `tests::test_business_crates_forbid_unsafe_code`: the list gains `hwkey` and
  `hwkey-adapter` (32 → 34); the assertion is unchanged.
- `lexing_contract::test_fil_pam_dependency_graph_has_no_async_runtime`: one more assertion,
  `PAM_FORBIDDEN_HWKEY_PACKAGES` (`soos-hwkey`, `soos-hwkey-adapter`) absent from the resolved
  PAM graph; the existing assertions are unchanged.

## 5. Design notes

- `KeyFactor` can only come from a verified proof or be absent, and a `PresenceProof` (silent
  assertion, no touch, no PIN) has no `factor()`: a presence check can arm the removal lock but
  can never reach the unlock decision.
- The plain stick's pad rotation is two-phase so an interrupted stick write never locks the
  owner out; a pad that was pending and then abandoned is retired, so it can only come back
  from a copy.
- `soos-web-crypto::webauthn::verify_assertion` is not reused: it verifies a browser ceremony
  (`clientDataJSON`, user handle) and would bring the Web Push stack into the daemon.
- `cargo build --timings`: both crates are leaves off the critical path (the pure crate builds
  only RustCrypto crates the workspace already compiles; `soos-admin-cli` gains two small
  dependencies). The critical path, through `soos-daemon` and `soos-remote`, is unchanged.

## 6. What only hardware or CI can verify

- A real YubiKey and a Pico 2 with pico-fido (HWK17): needs the hidraw transport of PR 2.
- The sysfs report descriptors of real keys (the tests use a YubiKey-shaped descriptor).

## 7. Remaining on #817 (plan)

1. **PR 2**: the hidraw CTAP2 transport implementing `Authenticator` (`CTAPHID_INIT`, keepalive,
   cancel at the deadline, `makeCredential` with `credProtect` 2 and ES256, `getAssertion`),
   `soos-admin key enroll`, and the daemon's presence and removal runner wired to
   `lock_session` behind `[hwkey] lock_on_removal` (off by default).
2. **PR 3**: the PIN blind relay (protocol messages, PAM conversation prompt; owner confirmation
   of ADR item (4)) and the dispatcher modes behind `[hwkey] mode`, refusals to `PAM_IGNORE`.
3. **PR 4**: the plain stick (filesystem identified by UUID, bounded `O_NOFOLLOW` reads, the
   clone warning in setup).
4. **PR 5**: setup Advanced mode, `soos-admin status` and GUI state, the hardware check.
