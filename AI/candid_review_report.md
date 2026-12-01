# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/remote-tailnet-identity`
- **Base (merge-base)**: `cac8d60`
- **Reviewed head**: `7670b2e` (rebind of round 3 after the rebase onto `cac8d60`; round 3 reviewed `a4429ad`)
- **Reviewed-Diff-Fingerprint**: `d25262fceb3d9aa4f7fedb0f160565255ae93fa37bff94b48cfad6d649c44f3d`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_remote_tailnet_identity.md`,
  `AI/auditor_constraints_remote_tailnet_identity.md`,
  `AI/tester_contract_remote_tailnet_identity.md`,
  `AI/walkthroughs/258_remote_tailnet_identity.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/remote/assets/app.js`, `crates/remote/src/auth.rs`, `crates/remote/src/challenge.rs`,
  `crates/remote/src/identity.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/server.rs`,
  `crates/remote/tests/common/harness.rs`, `crates/remote/tests/tailnet_caller_tests.rs`,
  `tests/browser/specs/signin.spec.mjs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_tailnet_identity_contract.rs`
  (`AI/plan_evaluator_report.md` and this report are excluded from the fingerprint by the gate
  script.)

## 1. Executive Summary

**Rebind (2026-12-01).** The branch was rebased onto `cac8d60` (#657: macOS port docs, ADRs and
invariant tests, no runtime code). Mechanical proof that the rebase changed nothing in the
branch's own change set: the `+`/`-` lines of `git diff 0cd12be b089e65` (pre-rebase tip versus
its merge-base) and of `git diff cac8d60 7670b2e`, both excluding this report, are byte-identical
(1549 lines, 19 files, +1381/-168, same name-status list). `AI/DECISIONS.md` and
`AI/VERIFICATION_MATRIX.md` lose no line against `cac8d60`, and every added branch line occurs
exactly once in each file (only generic table header rows repeat). `cargo fmt --all --check`
passes. The round 3 analysis below therefore applies unchanged and is carried over; the
fingerprint is rebound to the new diff.

Fresh, context-free review of security review batch 2 (GitHub #479; findings #584 PTSN-03,
#616 RWEB-02, #583 PTSN-02, #601 RIDN-01, #605 RPSHB-01) after the branch was rebased onto
`3f7fbf5`. The previous fingerprint is void; this review was done from the frozen patch
`target/candid_diff.patch`, the batch issue and its five finding issues (including the
`G201-01` fix-design caveat), `AI/ARCHITECTURE.md` and `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`.
Scope is `crates/remote` (server, auth limiter, challenge store, identity, web app), its tests,
the invariant crate and documentation. No PAM, daemon, FFI, packaging, dependency or CI file is
touched.

- **#584 (PTSN-03) fixed.** `TailnetCaller` (position of the login in the deduplicated,
  bounded `allowed_logins`) keys the tailnet failure lockout and options window and binds the
  tailnet unlock and camera-view challenges. The register routes now use the caller's key
  instead of a literal shared key. The review's own regression test (two allowed logins, five
  failures of A, B unaffected) exists as `test_rti2_one_login_cannot_lock_another_out`.
- **#616 (RWEB-02) fixed.** `requestLogout` first runs `dropPushSubscription` (browser
  `unsubscribe()` started, PC record removed through `POST /api/push/unsubscribe` while the
  session is still valid), then the logout, then the sign-in screen in every case. It never
  calls `register()`, so a hung worker registration cannot hold the logout back.
- **#583 (PTSN-02) closed as an accepted residual** with the documentation fix the finding
  recommends (section 2a revocation list, section 8 wording), pinned by RTI6.
- **#601 (RIDN-01) and #605 (RPSHB-01) are documented, not fixed in code.** The rationale is
  valid under the project's test-immutability rule: the self-address refusal would make
  `X-Forwarded-For` an authorization input, which `test_rmc_s21_forwarded_for_is_read_only_by_client_hint`
  forbids (verified: the test fails if any file other than `identity::client_hint` names the
  header), and `IPAddressDeny=` changes the exact unit line set pinned by PSS1. Both need an
  owner-approved contract migration. The commits say `Refs #479`, not `Closes`, so the batch and
  those two findings stay open. See section 4.

No CRITICAL or MAJOR finding. Verdict: APPROVED.

## 2. Test Changes (mechanical listing from step 3)

```
test files touched:
  crates/remote/tests/common/harness.rs
  crates/remote/tests/tailnet_caller_tests.rs              (new)
  tests/browser/specs/signin.spec.mjs                      (additions only)
  tests/invariants/src/lib.rs                              (one new `mod` line + doc)
  tests/invariants/src/remote_tailnet_identity_contract.rs (new)
removed/changed assertions:                                none
new escape hatches (ignore/should_panic/tolerance/epsilon): none
inline `mod tests` added/removed:                          none
```

Every removed line under a test path (full scan of `-` lines in test files): exactly one,
`crates/remote/tests/common/harness.rs`:
`allowed_logins: vec![TailscaleLogin::parse(LOGIN).unwrap()],`, replaced by
`once(LOGIN).chain(options.extra_logins ...)`. With the default `extra_logins: vec![]` the
resulting list is identical, so every existing harness test gets the same configuration.
Setup-only, additive (`Options.extra_logins`, `Via::TailnetAs`). No assertion is removed,
weakened or moved. No `#[cfg(test)]` module in `crates/remote/src` changed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- *Can one allowed login still lock another out?* Lockout, options window and both tailnet
  challenge pools are keyed by `TailnetCaller`; `register_options`/`register_verify` use
  `ctx.unlock_key()`. `unlock_key()` now branches on `self.tailnet` (`Some` exactly for
  `Caller::Tailnet`), so a Funnel request can never get a tailnet key. PASS.
- *Can a challenge issued to login A be redeemed by login B?* `ChallengeBinding::matches`
  compares `Tailnet(a) == Tailnet(b)`; a mismatched take removes the entry and yields
  `Mismatch` -> `passkey_rejected` (RTI3 proves it end to end with a valid owner assertion over
  A's challenge: 403 and no unlock). PASS.
- *Pool bounds.* Per caller `MAX_PENDING_CHALLENGES` (4), per pool
  `MAX_PENDING_TAILNET_CHALLENGES` = 4 x `MAX_ALLOWED_LOGINS` (32), never evicting; `in_pool`
  also counts legacy unbound entries, so the total is a true upper bound. The caller binding is
  refused on Funnel and for Register (`pool_of` returns `None` -> `Mismatch`, RTI1). PASS.
- *Position stability.* `allowed_logins` is deduplicated at load (`config.rs`) and never
  reloaded at runtime, and `TailnetCaller::of` uses the same equality as `authorize`, so the
  position is stable and always resolves; the `403 forbidden` branch is unreachable fail-closed
  defence. `u8::try_from` cannot truncate (`MAX_ALLOWED_LOGINS` = 8). PASS.
- *Residual inside one login.* The RIDN-01 local attacker is stamped with the owner's own login,
  so it still shares the owner's key; this is stated in the ADR and Docs and is the #601 gap,
  not a defect of this fix.
- *Sign-out ordering.* The PC unsubscribe is posted while the session is still valid (Funnel
  push routes need a session), before `LOGOUT_PATH`; every rejection is caught; `showLogin` is in
  `.finally`. With no cached registration, `getRegistration()` (inside `.then`, so a missing
  method is caught) is used instead of `register()`. PASS.
- *Scope.* The diff is limited to the batch. The #601/#605 deferral is discussed in section 4.

### PAM Concurrency & Deadlines

Not applicable: `crates/pam` is untouched; no blocking call is added to any PAM path. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`/`expect`/`panic!`/indexing added in production code (every `+` line with
  `unwrap(`/`expect(` is under `tests/`). PASS.
- No path from an error to an allow: an unresolved tailnet caller is refused `403` before
  routing; a mismatched challenge is rejected; pool exhaustion stays `429`. No PAM return code
  is involved. PASS.

### Test Integrity & Anti-Weakening

- Mechanical listing in section 2: zero removed or changed assertions.
- Would the new tests fail without the fix? On the old code `LimitKey::Tailnet` is a unit
  variant and `TailnetCaller`/`ChallengeBinding::Tailnet` do not exist, so the suite does not
  compile (red). Against plausible wrong implementations: a constant `TailnetCaller` -> RTI1
  equality and RTI2/RTI3 fail; a per-caller limiter with unbound challenges -> RTI3
  `too_many_challenges` and the cross-login `passkey_rejected` fail; register routes left on a
  shared key -> `test_rti2_register_failures_count_on_the_callers_key` fails; awaiting the
  browser `unsubscribe()` or calling `register()` at sign-out -> the RTI4 static check and RTI5b
  fail.
- RTI2 also checks that the owner's own failures neither extend nor lift A's lockout and that
  the lockout ends with its window. PASS.

### Memory, Bounds & Secrets

- `TailnetCaller`, `LimitKey::Tailnet` and `ChallengeBinding::Tailnet` have a redacted `Debug`
  (asserted by RTI1); the only new log line is `debug!("tailnet caller not resolved")`, with no
  login. PASS.
- Limiter maps gain at most `MAX_ALLOWED_LOGINS` non-anonymous keys; the challenge store bound
  grows by a fixed constant. No unbounded allocation. PASS.
- No frames, embeddings, credentials or push keys are logged; the push endpoint is sent only to
  the same-origin unsubscribe route that already receives it. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy

All code, comments, docs, commit messages and test names are English. No host-specific data:
the only addresses are generic ranges (`100.64.0.0/10`, `100.100.100.100`, `127.0.0.53`) and
the logins are synthetic `example.com` values; nothing from `target/security-review/`. PASS.

### Tests run by the reviewer (CARGO_BUILD_JOBS=3, --test-threads=4)

- `cargo test -p soos-remote`: every suite green, 0 failures (including `tailnet_caller_tests`
  7/7 and `auth_server_tests` 17/17).
- `cargo test -p soos-invariants`: 929 passed, 0 failed (RTI4, RTI6-RTI9 and RMC-S21, RMO-S9,
  PSS1 included).
- `cargo fmt --all -- --check` and `cargo clippy -p soos-remote -p soos-invariants
  --all-targets -- -D warnings`: clean.
- Browser bench `tests/browser/specs/signin.spec.mjs`: not executed in this review environment
  (the Playwright 1.64 browser builds are not installed locally; nothing was downloaded). The
  spec was read in full and is additive; it runs in the browser CI job.

## 4. Detailed Findings & Action Items

- **[MINOR]** Batch scope, `Docs/REMOTE_COMPANION.md` section 2 and `AI/DECISIONS.md` ADR
  2026-11-20 items (4)-(5): the batch's "refuse self-originated tailnet requests" and
  "`IPAddressDeny=` in the push-sender units" items are not implemented, so chains
  CH-REMOTE-03 / CH-LOCAL-07 are documented but not broken by this PR. The written rationale
  (RMC-S21 and PSS1 are pinned contracts that only an owner-approved migration may change) is
  correct and the issue's definition of done accepts a written rationale, so this does not
  block. Required follow-up: keep #479, #601 and #605 open after the merge (no closing keyword in
  the PR body) and raise the two owner decisions. A self-address check, if approved, must follow
  `G201-01` (host interface addresses read at request time, IPv4 and IPv6, fail closed).
- **[MINOR]** `crates/remote/src/challenge.rs` store doc versus
  `AI/architect_spec_remote_tailnet_identity.md` section 2 "Bounds": the code doc states
  `5 x MAX_PENDING_CHALLENGES + 2 x MAX_PENDING_TAILNET_CHALLENGES + ...`, the spec `3 x ...`.
  The code doc is the conservative (correct) bound because the legacy unbound tailnet pools still
  exist; the spec text is slightly off. Documentation only.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md` row RTI5 claims a local pass on three engines;
  this review could not reproduce it locally. Confirm with the browser CI job before merge.
- **[SUGGESTION]** `crates/remote/assets/app.js::dropPushSubscription`: the awaited
  `POST /api/push/unsubscribe` has no timeout of its own (bounded like the logout request, as the
  ADR states, because RMO-S9 pins the timer set). Acceptable; noted for a later motion-contract
  revision.

## 5. Final Verdict

**VERDICT: APPROVED**
