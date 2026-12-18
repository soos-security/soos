# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/remote-device-bound-auth`
- **Base (merge-base)**: `fddb111f`
- **Reviewed-Diff-Fingerprint**: `d73ac307c02013bad12d8cc8d428c8d8a5fa78bbe80707a841894e0ff4a8584f`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/437_remote_device_bound_auth.md`, `Docs/COMPANION_CREDENTIALS_CRATE.md`, `Docs/REMOTE_COMPANION.md`, `crates/companion-credentials/src/credentials.rs`, `crates/companion-credentials/src/credentials/device_bound.rs`, `crates/remote/assets/app.js`, `crates/remote/src/auth.rs`, `crates/remote/src/config.rs`, `crates/remote/src/main.rs`, `crates/remote/src/server.rs`, `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`, `crates/remote/tests/it/device_bound_tests.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/phone_command_tests.rs`, `crates/web-crypto/src/webauthn.rs`, `crates/web-crypto/tests/webauthn_tests.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_device_bound_contract.rs`

## 1. Executive Summary

GitHub #354 Part 1 adds an opt-in `device_bound_actions = ["unlock", "camera"]` key to
`remote.toml`. When an action is listed, a verified UV assertion from a backup-eligible (synced)
passkey is answered `403 device_bound_required` on `POST /api/unlock` or `POST /api/camera/start`,
after the full assertion check. The challenge is consumed, one limiter failure is recorded, and
neither logind nor the camera slot is reached. The pure policy lives in
`soos-companion-credentials::credentials::device_bound`. A new `assertion_backup_eligible` in
`soos-web-crypto` reads the BE flag at use time, and `passkeys list` gains a `kind=` column.

No CRITICAL or MAJOR defect was found. One MINOR finding and two informational notes are
recorded.

Local evidence (build lock, shared target):
- `soos-web-crypto` all tests green, including `test_rdb_assertion_backup_eligible_reads_the_be_flag`.
- `soos-companion-credentials` green.
- `soos-remote --test it device_bound`: 9 of 9 passed.
- `soos-remote --test it phone_command`: 20 of 20 passed, including DBA8.
- `soos-invariants --lib -- device_bound spl22 remote_`: 273 passed.
- clippy `-D warnings` on the three crates: clean. `cargo fmt --check`: clean.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `crates/remote/tests/common/{camera.rs, harness.rs}` (one new optional
`device_bound` option, applied only when `Some`; the default `None` keeps every existing test on
the policy off), `crates/remote/tests/it/{device_bound_tests.rs (new), main.rs,
phone_command_tests.rs (one new test)}`, `crates/web-crypto/tests/webauthn_tests.rs` (one new
test), `tests/invariants/src/{lib.rs, remote_device_bound_contract.rs (new)}`.

Removed or changed lines matching assertions: only the two `use` lines of `auth.rs` and
`webauthn_tests.rs`, re-wrapped to import `assertion_backup_eligible`. No assertion was removed
or weakened. There is no `#[ignore]`, `should_panic` or tolerance.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Tried: a synced credential reaching logind with `unlock` listed.**
  - `unlock_flow` (the only caller of `unlock_session`, `server.rs:3109`) is called only from
    `unlock_route` after the `Ok(_) if device_bound_refused` arm has returned.
  - The decision is computed under the same `auth` mutex guard and from the same `checked` value
    as the assertion verification. The policy is immutable after start-up (`with_device_bound`
    at construction), so there is no TOCTOU between the check, the limiter and the decision.
  - Result: PASS.
- **Tried: Funnel versus tailnet.** The gate does not depend on `ctx.class`. DBA3 and DBA5
  exercise both paths, a Funnel web session included. PASS.
- **Tried: error paths turning into success.**
  - `Err(Rejected)` and `Err(Store)` keep their earlier answers.
  - A refusal never calls `persist_counter`, `unlock_flow`, `camera.reserve`, or the token
    generation.
  - `camera.reserve` has a single call site (`server.rs:3567`), after the refusal arm. PASS.
- **Tried: BE parsing.**
  - `assertion_backup_eligible` returns `None` unless the data is exactly 37 bytes. That matches
    `verify_assertion`, which already refuses any other length and refuses the `AT` and `ED`
    flags (`webauthn.rs:423-432`). An assertion carrying extensions or attested data therefore
    never reaches the policy.
  - `None` is never device-bound (`is_device_bound` requires `Some(false)`).
  - `verify_assertion` also refuses a BE value that differs from the stored record, so the
    two-source read is redundant but strictly fail-closed.
  - Result: PASS.
- **Tried: no device-bound credential registered.** Every assertion is refused (DBA5); the
  policy never opens a route. PASS.
- **Tried: policy off.**
  - `DeviceBoundPolicy::default()` is all-false, and `refused_by` is `false`, so
    `device_bound_refused || Rejected` reduces to the earlier condition.
  - Absent key, empty list and `["camera"]` for unlock all behave as before (DBA5 loop). PASS.
- **Tried: configuration strictness.**
  - `FileConfig` keeps `deny_unknown_fields`, so a typo of the key refuses start-up.
  - Entries must be exactly `unlock` or `camera`, once each; the error carries only the index.
  - The two-read start-up check (`loaded.remote == config`) still guards against a change in
    between.
  - Result: PASS.

### PAM Concurrency & Deadlines
Not affected: no change in `crates/pam` or the daemon. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`, `expect` or indexing in the new production code: `authenticator_data.get(32)`,
  slice-free matching, and `const fn` helpers. PASS.
- Every unknown, unreadable or mismatched state maps to a refusal. PASS.

### Test Integrity & Anti-Weakening
- The new tests would fail against plausible wrong implementations:
  - refusing before the assertion check, so the challenge is not consumed and no failure counted (DBA4 counts lockout);
  - a gate on one path only (DBA3, tailnet plus Funnel session);
  - a policy that opens when no device-bound credential exists (DBA5);
  - a policy that changes behaviour when off (DBA5 loop);
  - camera reservation on refusal (DBA7);
  - a length-tolerant BE reader (DBA1 checks every length from 0 to 79).
- The harness option defaults to not applied, so existing suites are untouched.

### Memory, Bounds & Secrets
- The new log lines are two fixed `debug!` strings, with no credential id, hash, key or flag
  value.
- `passkeys list` prints only the kind label, and DBA8 asserts that no id or public key appears.
- The configuration error does not echo the entry. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml` or `.github/` change. PASS.

### English-Only Policy
Code, comments, the web app strings, docs, the ADR and walkthrough 437 are in English. PASS.

## 4. Detailed Findings & Action Items

### Re-review after the rebase and the fix commit `b682b431`

- **Rebase check.** The branch is rebased onto `fddb111f`. `git range-diff` reports the feature
  commit `d66ad0b0` → `13bb02ed` as identical (`=`), so the feature diff reviewed above is
  unchanged.
- **Renames RDB → DBA.** The renames in `b682b431` were checked mechanically: each touched test
  file at `13bb02ed`, with `RDB`/`rdb` replaced by `DBA`/`dba`, equals its `b682b431` version.
  - The only exceptions are the new DBA9 test, and one comment in `tests/invariants/src/lib.rs`
    that correctly keeps the pre-existing `RDB3-RDB6, RDB9` rows of the other feature
    ("remote direct biometric").
  - No assertion was changed or removed.
  - The matrix now holds DBA1–DBA9, DBA-S1–S3 and DBA-H1–H4, next to the untouched RDB1–RDB10
    rows of the other feature.
- **[RESOLVED, was MINOR]** `crates/remote/src/server.rs:2526` and `:3530`: the device-bound
  refusal arm now calls `persist_counter(&verified)` before answering `403
  device_bound_required`.
  - A store error answers `store_error_response`, like the success path. It is still a refusal:
    no `unlock_flow`, no reservation, no token.
  - `test_dba9_refusal_still_stores_the_sign_counter` checks the stored counter after an unlock
    refusal (0 → 5) and a camera refusal (5 → 9).
  - It also checks that a later lower counter (7) is rejected as a regression
    (`passkey_rejected`), with logind never called and no camera stream built.
  - It would fail against the previous code. PASS.
- **[SUGGESTION]** `crates/remote/src/server.rs:2530`: when `persist_counter` fails on the unlock
  refusal, the route returns before `audit::unlock_locked_out`.
  - The lockout itself is already recorded in the limiter; only that audit line is skipped, in
    this rare store-error case.
  - Moving the audit call before the persistence would keep it.
- **[INFO]** The design notes from the first review still apply: the BE flag is self-asserted
  under attestation `none` (recorded in the ADR), and refusals are counted on the shared unlock
  limiter key (intended, DBA4).

Evidence for the delta (build lock, shared target):
- `soos-remote --test it device_bound`: 10 of 10 passed.
- `soos-remote --test it phone_command`: 20 of 20 passed.
- `soos-web-crypto` `dba`: 1 of 1 passed.
- `soos-invariants --lib -- remote_ matrix device_bound`: 324 passed.
- clippy `-D warnings` on `soos-remote`: clean. `cargo fmt --check`: clean.

## 5. Final Verdict

**VERDICT: APPROVED**
