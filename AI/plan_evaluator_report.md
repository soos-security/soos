# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #478 — security review 2026-11-10 batch 1, passkey changes and remote sessions visible to the owner (findings #566, #567, #569, #585, #608, #611; no `AI/BACKLOG.md` id)
- **Branch**: `fix/remote-passkey-visibility`
- **Base commit**: `0cce947`
- **Spec**: `AI/architect_spec_remote_passkey_visibility.md`

## 1. Coverage Matrix

| Acceptance line (batch "What to change" / finding regression test) | Spec element | Status |
|---|---|---|
| Push on any change of the credential set seen at store load, direct edits included (#569, #585) | §2.2 `PasskeyWatch` + §2.4 activity push | Covered |
| List passkeys with creation time and fingerprint, authenticated (#569) | §2.5 `GET /api/passkeys` | Covered (separate route: the `/api/auth/state` key set is pinned by an existing test) |
| Fingerprint and path class on the audit lines (#566) | §2.3 | Covered (`camera view started` stays field-less, pinned; a new `camera view authorized` line carries the fields) |
| Inherited `RUST_LOG` cannot silence audit events (#611) | §2.1 | Covered (code + unit) |
| Push on Funnel login, unlock, camera start (#566, #567) | §2.4 Funnel unlock only | Partly; login and camera deferred as owner questions (existing tests pin "no push") |
| Refused unlocks, lockouts, remote locks audited; unlock line has a path (#608) | §2.3 | Covered |
| `enroll-code` step-up (#569) | §5 | Deferred with rationale |
| Purpose named before each prompt (#567) | §2.6 + docs | Covered |
| Docs: sharing grants unlock and camera (#566), QR relay (#567), same-uid persistence (#569, #585) | §7 | Covered |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Log filter reads `RUST_LOG` | `crates/remote/src/main.rs:142` | `EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))` | Yes |
| Unit sets no environment | `packaging/soos-remote.service` | no `Environment=`/`UnsetEnvironment=` | Yes |
| Audit events have only `message` | `crates/remote/src/audit.rs` `FIELDS` | `&["message"]` | Yes |
| `emit` drops a disabled event | `audit.rs::emit` | `if !dispatch.enabled(meta) { return; }` | Yes |
| Unlock refusals are `debug!` or silent | `server.rs::unlock_route` | `debug!("unlock refused: passkey assertion rejected")`, lockout `429` silent | Yes |
| Accepted lock has no audit | `server.rs::lock_flow` | no `audit::` call | Yes |
| Store reload on stamp change | `credentials.rs::CredentialStore::load` | `fresh = !matches!(cache, Some((cached, _)) if *cached == stamp)` | Yes |
| `MAX_PASSKEYS` | `crates/remote/src/lib.rs` | 4 | Yes |
| Auth-state key set pinned | `auth_server_tests::test_rmc_funnel_login_issues_a_host_cookie_session` | `["authenticated","enrollment","mode","passkeys","unlock_enabled"]` | Yes |
| Camera audit lines carry no field | `camera_server_tests::test_rlc_camera_audit_lines` | `line.trim_end().ends_with(message)` | Yes |
| No camera push (M14) | `camera_server_tests::test_rlc_no_push_on_camera_view`, `remote_camera_contract::test_remote_camera_sends_no_push` | spy count 0; no `"camera"` in `sw.js` | Yes |
| Funnel login with a subscription sends nothing | `android_push_tests::test_ran_worker_resubscribe_shape_is_accepted` | `assert_eq!(t.count(), 0, "subscribing sends nothing")` after `h.session(IP_A)` | Yes |
| Topic rule | `soos_push_protocol::MAX_TOPIC_LEN` | 32, base64url | `soosactivity` fits |
| Edition | root `Cargo.toml` | 2021 (`std::env::set_var` is safe) | Yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: a same-uid writer edits both `remote-passkeys.json` and the new
  baseline file, so no notice fires.
- Result: FINDING (MINOR, accepted residual). The baseline is a file of the desktop uid like
  every other trust anchor (PUID-01). It defeats a writer that does not know about it and every
  registration through the server; the docs must state the residual and name the dedicated-uid
  layout as the structural follow-up.

### Pillar 2 — PAM deadline & concurrency
- Not touched (no change under `crates/pam` or the daemon). The new synchronous baseline read
  and write run inside the auth mutex on the current-thread runtime only on a fresh store
  parse (a stamp change), one file of at most 1 KiB: same accepted bound as `store_update`.
- Result: PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: a malformed baseline makes `observe` fail and the request with it.
- Result: PASS. Baseline errors never surface to a request; a malformed file counts every
  passkey as added (fails towards notifying). Authentication decisions are untouched.

### Pillar 4 — Dependencies
- No new crate; `tracing-subscriber` `EnvFilter` is already used. Result: PASS.

### Pillar 5 — Data confidentiality
- Failure scenario considered: the new audit fields or `/api/passkeys` leak the credential id.
- Result: PASS with a constraint: only `credential_fingerprint` (8 hex of SHA-256(id), already
  printed by `passkeys list`) and fixed words. The existing log-secret tests
  (`test_rmc_auth_never_logs_secrets`, `test_rmc_unlock_is_audited_without_identity`) keep
  running unchanged and must stay green; the new route must not return transports, counters,
  keys or the handle (the tester asserts the exact key set).

### Pillar 6 — Test integrity
- Failure scenario considered: the plan needs to edit an existing test (auth-state keys,
  camera audit lines, no-push tests).
- Result: PASS. The plan avoids all three by a new route, a new audit line and deferring the
  two pushes. No existing test is changed. Power check: the watch tests must fail for an
  implementation that notifies on every load (exactly-once assertion), that notifies on a
  missing baseline (zero-notice assertion), or that only reacts to `register_verify` (direct
  file edit case); the `RUST_LOG` test must fail with today's `try_from_default_env`.

## 4. Findings

- **[MINOR]** A same-uid rewrite of the baseline suppresses the notice — document it as a residual (§8) and keep the dedicated-uid layout as the follow-up.
- **[MINOR]** Unlock refusal lines could flood the journal under a probing attacker — the spec rate-gates them (5 s) and fires the lockout line on the transition only. Keep.
- **[MINOR]** Funnel-login and camera pushes are part of the batch plan but contradict pinned tests — correctly deferred as owner questions; the PR body must say so.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
