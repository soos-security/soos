# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-elevation-default`
- **Base (merge-base)**: `origin/main` merge-base (see `--prepare`)
- **Reviewed-Diff-Fingerprint**: `f0f504e906f2fe4db0a78fa97eb4bfd268dd54717161b0e2a725b210a4abe99a`
- **Audited Files**: AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/279_face_elevation_default.md, Docs/DAEMON.md, Docs/NETWORK_LOCK.md, Docs/NIXOS.md, README.md, crates/daemon/src/config.rs, crates/daemon/src/dispatcher.rs, crates/gui/src/onboarding.rs, 24 files under crates/daemon/tests/ (including auth_elevation_config_tests.rs and face_service_scope_tests.rs), tests/invariants/src/face_service_scope_contract.rs, tests/physical/screensaver_test.md

## 0. Merge of `main` (2026-12-04)

`main` advanced past this branch's base. Two conflicts, both resolved without touching reviewed
code: `AI/DECISIONS.md`, where both sides append an ADR to the register (kept both, chronological),
and `AI/candid_review_report.md`, the rolling single-branch review file (kept this branch's). The
merge moved the merge-base, so the fingerprint above was recomputed; no reviewed source, test or
packaging file changed as a result, and the findings and verdict below stand.

## 1. Executive Summary

The change flips `DEFAULT_ELEVATION_POLICY`, `ElevationPolicy::default()` and `AuthConfig::default()` to `Deny`. Dispatcher step 6f (unchanged logic) then refuses every `Auth` whose canonical service is `sudo`, `su`, `runuser`, `polkit-1` or an alias. The refusal happens before the deadline check, rate-limit reservation, camera wake and pipeline, and it returns `Unavailable`/`PolicyRefused`. I found no path under the default config where an elevation-service `Auth` reaches the camera or the match. Test fixtures moved from `sudo` to `swaylock`, and the tests that pinned the old default were rewritten to pin the new one. No assertion is weakened (one small gap is noted under MINOR). Two stale documentation statements remain (MINOR). No production defect found.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: 24 daemon test files, `auth_elevation_config_tests.rs`, `face_service_scope_tests.rs`, `tests/invariants/src/face_service_scope_contract.rs`.
- Removed/changed assertions (4 hits):
  - `assert_eq!(DEFAULT_ELEVATION_POLICY, Allow)` became `Deny`, plus a new check that `ElevationPolicy::default()` equals the constant. This is a specification change justified by the owner ruling (ADR 2026-12-03). It is strengthened, not weakened.
  - `config.auth.elevation == Allow` changed twice (default config, and empty `[auth]`) to `Deny`. Same justification.
  - `assert_eq!(resp.reason_class, ReasonClass::FaceMatch)` was removed from the old `test_dipc04_allow_default_lets_sudo_through`. That test was replaced by `test_dipc04_explicit_allow_lets_every_elevation_service_through`, which asserts both verdict and reason for all 7 names. The new `test_dipc04_documented_toml_example_reenables_sudo` asserts only the verdict (see MINOR 2).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests` changes: none.
- Fixture changes: 34 `service: "sudo"` lines became `swaylock`. This is necessary because `sudo` would now be refused before the pipeline, so tests that expect a match or a different refusal would pass or fail for the wrong reason. I checked that the remaining `"sudo"` occurrences in `crates/daemon/tests/` are unaffected. `event_gate_tests.rs` tests a pure helper. `password_failed_evidence_offload_tests.rs:162` is an `Event`, not an `Auth` request, so step 6f does not apply.
- The invariants test is retargeted to `Deny`, and a new assertion pins `#[default]\n    Deny,`. Justified and stronger than before.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: request `service` is an alias (`sudo-i`, `su-l`, `runuser-l`). `is_elevation_service` canonicalises through the single shared table in `crates/protocol/src/service.rs`, so aliases are refused. PASS.
- Scenario: case variants or whitespace (`SUDO`, `sudo `). These are not matched, which is by design (exact, case-sensitive, like `/etc/pam.d` names). PAM passes the real service name. A client can only affect its own verdict. Residual risk is documented in the ADR. PASS.
- Scenario: other request kinds. Step 6f is gated on `RequestKind::Auth`. `Status`, `LockState`, `LostMode` and `PreviewFrame` return before it and never run the match. Presence is not an `Auth` and is documented as out of scope (FSS13/FSS14). PASS.
- Scenario: ordering. Step 6f is before step 7 (deadline), the rate-limit reservation and every camera or pipeline step (`dispatcher.rs` around 1300 versus the 8x stages and `notify_activity`). Nothing before 6f wakes the camera for Auth. Session policy (6b) and lost mode (6e) only refuse. PASS.
- Scenario: wiring. `main.rs:183` applies `config.auth` through `with_auth_config`. Without an `[auth]` table, `DaemonConfig::default()` gives `Deny` via `AuthConfig::default()` (manual impl using the constant). Config parse (`config.rs:953`) only overrides when the key is present. Unknown values are still a hard error. PASS.
- Scenario: `ElevationPolicy::default()`, the constant and `AuthConfig::default()` could drift apart. Tests and the invariant pin all three. PASS.

### PAM Concurrency & Deadlines
No change in `crates/pam`. The refusal makes PAM fall through to `PAM_IGNORE` via `PolicyRefused`, as before. PASS.

### Panic Safety & Fail-Closed
No new `unwrap`/`expect` in production. The new branch returns `Unavailable` and never `Allow`. The only way to the old behaviour is an explicit `elevation = "allow"` written by the owner. PASS.

### Test Integrity & Anti-Weakening
See section 2. The new tests loop over all 7 names for refusal and for opt-in, and also check that `swaylock`, `gdm-password` and `login` still match. A plausible wrong implementation (alias not handled, default left at Allow, `Deny` ignored) would fail them. PASS, with MINOR 2.

### Memory, Bounds & Secrets
The log line adds a static hint string, with `uid` and `service` fields as before (no frame, embedding or credential data). PASS.

### Supply Chain & Automation
No `Cargo.*`, `.github/`, `scripts/` or hook changes. PASS.

### English-Only Policy
All added text is English. A few em dashes in docs match the existing style. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/VERIFICATION_MATRIX.md:3506` (FSS12 row) — the description still says "the shipped elevation default stays `Allow`" while the referenced test is now `test_dipc04_elevation_default_is_deny`. Change the prose to "stays `Deny`".
- **[MINOR]** `crates/daemon/tests/face_service_scope_tests.rs` (`test_dipc04_documented_toml_example_reenables_sudo`) — asserts only `Verdict::Allow`, where the replaced test also asserted `ReasonClass::FaceMatch`. The sibling test covers the reason for the opt-in path, so there is no coverage loss, but restoring the assertion keeps the contract tight.
- **[MINOR]** `AI/architect_spec_face_service_scope.md:430` and `:539` (not touched by this diff) — still state the default is `"allow"`. Add a one-line "superseded by ADR 2026-12-03" note or update, to avoid misleading a fresh agent.
- **[SUGGESTION]** Any fix above changes the diff fingerprint, so a new `--prepare` and a refreshed fingerprint are needed before the push.

## 5. Final Verdict
**VERDICT: APPROVED**

## Post-review note

The three MINOR findings (matrix FSS12 prose, FaceMatch assertion in the TOML opt-in test, stale default in the architect spec) were fixed in commit a05f882 after this review; the fingerprint above is of the final diff and the verdict is unchanged.
