# Walkthrough 349 — Malformed tailnet register bodies get a bucket of their own (PTSN-03 rest)

- **Date**: 2026-12-11
- **Issue**: GitHub #584 (review finding PTSN-03, tracking #477) — **Branch**:
  `fix/remote-register-decode-bucket`
- **Owner decisions** (2026-12-10): Q1 a) separate bucket, assertion migration authorized; Q2 a)
  per-login keys accepted as the residual until #601; Q3 a) the shared enrollment-code counter is
  acceptable (fail-closed); Q4 a) no local limiter reset for now
- **Matrix criteria**: RTI2 (updated), RTI10, RTI11; ADR 2026-12-11 "Malformed Tailnet Register
  Bodies Count on a Register Bucket of Their Own; Per-Login Keys Accepted as the PTSN-03 Residual"
- **Number**: 349, free on `main` and unused by every open pull request.

## 1. Context

#479 (walkthrough 258) gave every allowed tailnet login its own limiter key and challenge pools.
Two parts of PTSN-03 remained: devices sharing one login still share its key, and a malformed
register body still counted on the caller's unlock lockout, because an existing test pinned that
shared counting. Five malformed `register/options` bodies, for instance from a buggy enrollment
page, therefore locked the owner's tailnet unlock and camera view for five minutes.

## 2. Change

- **`auth.rs`**: `LimitKey::TailnetRegister(TailnetCaller)`, one failure bucket per allowed login,
  stored like `LimitKey::Tailnet` (bounded by `MAX_ALLOWED_LOGINS`, never purged), `Debug` redacted.
- **`server.rs`**: `RequestContext::register_body_key` (the caller's register bucket, or the unlock
  key should a non-tailnet caller ever reach the route). `register_options` and `register_verify`
  refuse with `429 rate_limited` when either the unlock key or the register bucket is locked; a
  counted body refusal (`BodyError::Malformed`) and a decode error count on the register bucket.
  Every other register failure (wrong enrollment code, rejected client data, attestation or
  challenge) still counts on the unlock key, unchanged.

## 3. Tests (written first)

- New, `tailnet_caller_tests.rs`: `test_rti10_register_body_key_is_its_own_bucket` (store level,
  both directions, redacted `Debug`), `test_rti10_malformed_register_bodies_never_lock_the_unlock`
  (five malformed options bodies lock the owner's register routes only; unlock options and an unlock
  succeed; a second login can still register; the bucket reopens after the window),
  `test_rti10_unlock_lockout_still_refuses_register` (no way around the unlock lockout).
- Migrated with the owner's authorization (Q1): `test_rti2_register_failures_count_on_the_callers_key`
  now expects the sixth malformed body to answer `429` and the owner's unlock options to stay `200`;
  `test_rmc_interleaved_registrations_on_an_empty_store` expects the register route, not the unlock,
  to lock after five malformed bodies, and now also proves the `409 registration_conflict` was not
  counted on the unlock key (four counted unlock failures leave it open, the fifth locks it).
- New invariant `test_rti11_register_bucket_documentation_adr_and_walkthrough`.

Red: before the change the new tests did not compile (`LimitKey::TailnetRegister` missing) and the
migrated assertions failed (the malformed bodies locked the unlock key).

## 4. Security notes

- No new unbounded state: one extra window per allowed login (at most `MAX_ALLOWED_LOGINS`).
- The bucket only splits what was one counter; both register routes still check the unlock lockout
  before reading a body, so the change never lets a locked caller register.
- No secret, code or body content is logged; `Debug` of the new key is redacted.

## 5. Residuals accepted by the owner

Devices sharing one login share its keys and pools (reconsidered after #601); the enrollment-code
counter stays global per code file; no `soos-admin` limiter reset. `Docs/REMOTE_COMPANION.md`
section 2b states them. The PR closes #584.
