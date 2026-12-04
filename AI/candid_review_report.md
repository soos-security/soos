# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `fix/presence-lost-mode-v2`
- **Base (merge-base)**: `origin/main` merge-base
- **Reviewed-Diff-Fingerprint**: `5c762d12d1dab838e3e427aba48698c7cdd248f07f0f2cb0e70aaa0005e2ecef`
- **Audited Files**: 46 files (biometric-store presence marker, daemon consensus absence arm and worker, vision scene, enrollment-cli presence commands, remote lost mode client/route/UI, gui onboarding, scripts/setup.sh, invariants tests, docs)

## 1. Executive Summary
Adds a per-user presence opt-in marker, an "absence seen" arm gated on usable lighting, and a remote lost-mode arm route (passkey with user verification, arm-only). No fail-open path, no new unwrap/expect in production code, no secret logging found.

## 2. Test Changes
- `tests/invariants/src/remote_direct_biometric_contract.rs`: counts of `getAssertion(..., true)` call sites changed 2 to 3 and 4 to 5, and `requestLostMode` added to the loop. Justified: the new lost-mode call site is intentionally added and uses the registered-credentials form; the contract still pins exact counts (not weakened).
- `remote_brand_contract.rs`, `remote_motion_contract.rs`: route lists extended by the new route; no assertion removed.
- No `#[ignore]`, `should_panic`, tolerance or epsilon escape hatches added.

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: pre-existing enrollment without marker (keeps presence, per ADR), covered lens/dark room arming absence (rejected by mean-luma and block-spread checks), single missed detection arming (needs 3 consecutive), stale arm across lock periods (pruned by (session, epoch)). PASS.
### PAM Concurrency & Deadlines
No crates/pam change. PASS.
### Panic Safety & Fail-Closed
Marker read: any entry or non-NotFound error means off. Scene stats uses checked/get access, unusable on conversion failure. Lost mode reply: only Allow maps to success, all else refused. PASS.
### Test Integrity & Anti-Weakening
See section 2. PASS.
### Memory, Bounds & Secrets
Marker 0600, create_new, O_NOFOLLOW, fsync dir. Lost-mode reply length bounded by MAX_MESSAGE_SIZE, reply bound to request id and fresh, daemon peer must be root, flow deadline bounded. Audit logs only credential hash. Fixed 64-cell arrays. PASS.
### Supply Chain & Automation
scripts/setup.sh: bounded read of authselect.conf, symlink refused, advisory only. PASS.
### English-Only Policy
All added text English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** Deleting a user's template does not remove the `<uid>.presence-off` marker; harmless (fails closed) but leaves a stale file.

## 5. Final Verdict
**VERDICT: APPROVED**
