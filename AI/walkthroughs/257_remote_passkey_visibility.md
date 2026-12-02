# Walkthrough 257 — Passkey Changes and Remote Sessions Visible to the Owner

- **Date**: 2026-11-20
- **Issue**: GitHub #478, security review 2026-11-10 batch 1 (findings #566 `PPHN-01`, #567 `PPHN-02`, #569 `PPHY-01`, #585 `PUID-01`, #608 `RUNL-02`, #611 `RUNLB-01`; no backlog id) — **Branch**: `fix/remote-passkey-visibility`
- **Matrix criteria**: RPV1–RPV9
- **ADR**: "[2026-11-20] Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`" (amends 2026-10-06 Funnel/passkey item (10) and 2026-10-06 Remote Unlock item (4))

## 1. Context & Objectives

The review found that `soos-remote` makes a passkey a silent, durable key: one minute as the
user (an unlocked desk, or code that runs once) is enough to add a passkey through
`enroll-code` or a direct write of `remote-passkeys.json`; that passkey then signs in over
Funnel, unlocks the PC and opens the camera, survives a password change, and the owner is never
told. A shared or synced copy of the owner's passkey is indistinguishable from the owner. The
audit trail had no attribution (no path, no credential), refused unlocks, lockouts and remote
locks were logged at `debug` only, and an inherited `RUST_LOG` could drop every audit line.
All six findings are LOW on their own; together they feed the HIGH chains CH-REMOTE-01,
CH-REMOTE-02 and CH-LOCAL-01. The batch makes passkey changes and remote sessions visible.

## 2. Architect Design

Spec: `AI/architect_spec_remote_passkey_visibility.md`.

- **Fixed log filter** (`crates/remote/src/logging.rs`, new): `service_filter()` =
  `EnvFilter::new(SERVICE_LOG_DIRECTIVE)` (`info`), never the environment; `main.rs` uses it;
  `packaging/soos-remote.service` gains `UnsetEnvironment=RUST_LOG`.
- **Passkey-set watch** (`crates/remote/src/passkey_watch.rs`, new): `PasskeyWatch` compares the
  SHA-256 digests of the stored credential ids with `remote-passkeys-seen.json` (next to the
  store, `0600`, at most `MAX_PASSKEY_BASELINE_BYTES` = 1024, `{"version":1,"seen":[…]}`) on
  every fresh parse of the store (`CredentialStore::with_watch`), reports a
  `PasskeySetChange { added, removed }` once to its sink and rewrites the record. Missing record
  → created silently; unreadable record → every passkey counts as added.
- **Activity notice** (`push.rs`): `ActivityNotice { passkeys_added, passkeys_removed,
  funnel_unlocks }`, `activity_payload` (fixed vocabulary, `kind: "activity"`, topic
  `PUSH_ACTIVITY_TOPIC` = `soosactivity`), `PushRuntime::note_activity`, dispatcher step
  `send_activity` (first notice at once, then at most one per `ACTIVITY_PUSH_MIN_INTERVAL_MS`
  = 60 s, merged meanwhile; one attempt per device, no retry, outside the alert budget).
- **Server** (`server.rs`): the store is built with a watch whose sink writes
  `WARN passkey set changed` and notes the activity; `serve` observes the store once at start;
  `register_verify` re-reads it after a registration; an accepted Funnel unlock notes one
  `funnel_unlocks`; `unlock_flow`/`lock_flow` take the caller's `PathClass`; counted unlock
  refusals go through `fail_unlock` (refusal line behind an `AuditGate` of
  `UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS` = 5 s, lockout line on the transition); new route
  `GET|HEAD /api/passkeys` (`Route::Passkeys`, `PASSKEYS_PATH`, not Funnel-public).
- **Audit** (`audit.rs`): field sets `path`+`credential`, `path`, `added`+`removed`; attributed
  `remote login accepted`, `passkey registered`, `remote unlock requested`, new `camera view
  authorized`, `remote unlock refused`, `remote unlock locked out`, `remote lock requested`,
  `passkey set changed`. `credentials::credential_fingerprint` (8 hex of SHA-256(id)) is shared
  with `soos-remote passkeys list`.
- **Page** (`app.js`, `sw.js`): `PASSKEY_PROMPTS` names the action before every prompt (the
  pinned `PASSKEY_PROMPT_TEXT` ends each entry); a passkeys card built by `app.js` (no element id,
  so the pinned id set of `index.html` is unchanged) renders `/api/passkeys`; the service worker
  shows `kind: "activity"` under the tag `soos-activity`.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: `VALIDATION_VERDICT: APPROVED` with three MINOR findings: the
same-uid rewrite of the record is an accepted residual to document; the refusal lines are rate
gated; the Funnel-login and camera pushes of the batch plan are deferred as owner questions
because existing tests pin "no push" there. The evaluation also found that three batch items
would have needed an existing test to change (the `/api/auth/state` key set, the field-less
`camera view started` line, the no-push tests); the design avoids all three (new route, new
audit line, deferral).

## 4. Tester Contract

New files only; no existing test was modified.

| Test | Criterion | Red evidence (against stubs) |
|---|---|---|
| `soos-remote::passkey_watch_tests::test_rpv_diff_passkey_sets_counts_added_and_removed` | RPV1 | `left: None, right: Some(PasskeySetChange { added: 1, removed: 0 })` |
| `soos-remote::passkey_watch_tests::test_rpv_credential_fingerprint_is_the_list_digest_prefix` | RPV1 | empty fingerprint |
| `soos-remote::passkey_watch_tests::test_rpv_baseline_path_is_next_to_the_store` | RPV2 | `InvalidCredentialsPath` |
| `soos-remote::passkey_watch_tests::test_rpv_missing_baseline_is_recorded_silently` | RPV2 | record file absent |
| `soos-remote::passkey_watch_tests::test_rpv_direct_store_edit_is_reported_once` | RPV2 | no notice |
| `soos-remote::passkey_watch_tests::test_rpv_change_while_stopped_and_removal_are_reported` | RPV2 | no notice |
| `soos-remote::passkey_watch_tests::test_rpv_unwatched_store_writes_no_baseline` | RPV2 | guard (green on the stub) |
| `soos-remote::passkey_watch_tests::test_rpv_unreadable_baseline_counts_every_passkey_as_added` | RPV3 | no notice |
| `soos-remote::passkey_watch_tests::test_rpv_baseline_symlink_is_not_followed` | RPV3 | no notice |
| `soos-remote::activity_push_tests::test_rpv_activity_constants` | RPV4 | compile error on the specified constants |
| `soos-remote::activity_push_tests::test_rpv_activity_payload_detailed_texts` | RPV4 | stub payload `{}` |
| `soos-remote::activity_push_tests::test_rpv_activity_payload_generic_text` | RPV4 | stub payload `{}` |
| `soos-remote::activity_push_tests::test_rpv_activity_notice_merge_saturates` | RPV4 | stub `is_empty` false for the empty notice |
| `soos-remote::activity_push_tests::test_rpv_activity_payload_never_names_the_camera` | RPV4 | guard (green on the stub) |
| `soos-remote::log_filter_tests::test_rpv_service_filter_ignores_rust_log` | RPV7 | `RUST_LOG=off` dropped `passkey set changed` |
| `soos-remote::passkey_visibility_server_tests::test_rpv_passkeys_route_lists_every_passkey` | RPV5 | `404` |
| `soos-remote::passkey_visibility_server_tests::test_rpv_passkeys_route_empty_and_unavailable` | RPV5 | `404` |
| `soos-remote::passkey_visibility_server_tests::test_rpv_audit_lines_carry_path_and_fingerprint` | RPV6 | `remote login accepted` without fields |
| `soos-remote::passkey_visibility_server_tests::test_rpv_unlock_refusals_and_lockout_are_audited` | RPV6 | no `remote unlock refused` line |
| `soos-remote::passkey_visibility_server_tests::test_rpv_direct_store_edit_pushes_one_notice` | RPV2, RPV4 | no activity call |
| `soos-remote::passkey_visibility_server_tests::test_rpv_registration_pushes_passkey_added` | RPV2, RPV4 | no activity call |
| `soos-remote::passkey_visibility_server_tests::test_rpv_change_while_stopped_is_reported_at_start` | RPV2 | no `passkey set changed` line |
| `soos-remote::passkey_visibility_server_tests::test_rpv_funnel_unlock_pushes_an_activity_notice` | RPV8 | no activity call |
| `soos-invariants::remote_passkey_visibility_contract::test_rpv_log_filter_is_fixed_in_code` | RPV7 | written with the implementation (static) |
| `soos-invariants::remote_passkey_visibility_contract::test_rpv_page_names_the_purpose_of_every_passkey_prompt` | RPV9 | static |
| `soos-invariants::remote_passkey_visibility_contract::test_rpv_page_lists_the_passkeys` | RPV5 | static |
| `soos-invariants::remote_passkey_visibility_contract::test_rpv_service_worker_knows_the_activity_notice` | RPV4 | static |
| `soos-invariants::remote_passkey_visibility_contract::test_rpv_docs_record_passkey_visibility` | RPV9 | failed until the docs, ADR, matrix and this walkthrough existed |

Migrated existing tests: **none**. The batch-3 migration exception (owner, 2026-11-20) does not
apply to this batch and was not used.

## 5. Auditor Constraints

1. No `unwrap`/`expect`/indexing/unchecked arithmetic in production (`passkey_watch.rs` uses
   `checked_*`, `as_chunks`, `get`-free patterns) — clippy `-D warnings` with the workspace lints.
2. The record is read with `read_owned_file` (`O_NOFOLLOW`, owner, `0600`-class mode, size
   bound) and written with `write_atomic` (exclusive `0600` temp, `fsync`, `rename`) after
   `check_parent_dir` — RPV3 tests (symlink, insecure mode, too large).
3. No credential id, public key, user handle, login, address or session id in logs or in
   `/api/passkeys` — RPV5, RPV6 tests plus the unchanged `test_rmc_auth_never_logs_secrets` and
   `test_rmc_unlock_is_audited_without_identity`.
4. Audit field values from a fixed vocabulary only (`tailnet`/`funnel`, 8 hex, counts).
5. Refusal lines bounded (one per 5 s), lockout line once per transition — RPV6.
6. The activity notice is bounded (one pending notice, saturating counts, one attempt per
   device, 60 s spacing) and carries counts only — RPV4, RPV8.
7. Baseline I/O never changes an authentication decision or a response (errors ignored).
8. No new dependency, no `unsafe` (`#![forbid(unsafe_code)]` unchanged).
9. No existing test modified; the M14 "no camera push" contract kept.
10. Page code uses `setText` and `createElement` only, no new element id, no `innerHTML`.

Clearance: CLEARED.

## 6. Implementation

Files: `crates/remote/src/{logging.rs (new), passkey_watch.rs (new), lib.rs, audit.rs,
credentials.rs, config.rs, push.rs, routes.rs, server.rs, main.rs}`,
`crates/remote/assets/{app.js, sw.js}`, `packaging/soos-remote.service`, the four new test files,
`tests/invariants/src/{lib.rs, remote_passkey_visibility_contract.rs (new)}`,
`Docs/REMOTE_COMPANION.md` (sections 2, 2a, 2d, 6, 8, 9), `AI/DECISIONS.md`,
`AI/VERIFICATION_MATRIX.md`, the spec and the plan report.

Notable decisions:

- The passkey list is a new route instead of a new key of `/api/auth/state`, whose key set is
  pinned by `auth_server_tests::test_rmc_funnel_login_issues_a_host_cookie_session`.
- `camera view started` stays field-less (pinned by `camera_server_tests::test_rlc_camera_audit_lines`);
  the camera attribution is the new `camera view authorized` line at the accepted assertion.
- The prompt-table key is `cameraView`: the top-level declaration check of
  `remote_cross_browser_contract::test_rxb_s5_user_messages_are_fixed_strings` reads a `camera:`
  key as a use of the later `let camera`.
- A change is detected at the next request that reads the store (every Funnel request, the
  passkey list, the passkey routes), at start and right after a registration; there is no
  timer.

## 7. Candid Review

Not run in this phase: an independent reviewer runs `./scripts/candid_subagent.sh --prepare`
on the committed branch next (fresh context, fingerprint-bound report).

## 8. Verification Results

Environment: per-worktree target directory, `CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=3`,
`--test-threads=4`, `LIBONNXRUNTIME_NO_PKG_CONFIG=1`.

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked -p soos-remote -p soos-invariants --all-targets --all-features -- -D warnings`: clean.
- `cargo test --locked -p soos-remote --all-features --all-targets`: every binary green (new: 9 + 5 + 1 + 8 tests).
- `cargo test --locked -p soos-invariants --all-features`: green (5 new tests).
- `./scripts/candid_review.sh` (layer 1): green.

## 9. Known Limitations / Follow-ups

Deferred, with their rationale (also in the PR body):

- **Funnel-login and camera-start notices** (batch plan item): owner questions. Existing tests
  pin "no push" for a camera view (owner decision M14 of 2026-10-07:
  `test_rlc_no_push_on_camera_view`, `test_remote_camera_sends_no_push`) and after a Funnel login
  (`android_push_tests::test_ran_worker_resubscribe_shape_is_accepted`); adding them needs an
  owner-approved migration of those tests.
- **`enroll-code` step-up** (existing-passkey assertion or polkit confirmation): not done. Code
  of the owner's uid can write `remote-passkeys.json` and the enrollment code file directly, so a
  CLI or polkit gate does not stop the attacker of #569/#585 until the store leaves the owner's
  control (dedicated service uid, L effort, follow-up of #585). Detection (the watch, the notices,
  the list) is the control delivered.
- **Same-uid suppression**: a writer that rewrites both the store and `remote-passkeys-seen.json`
  stays silent (documented in `Docs/REMOTE_COMPANION.md` section 8).
- **#566** (accepted residual, ADR 2026-10-06): synced/shared passkeys remain accepted;
  attribution (fingerprint, path), Funnel unlock notices and the sharing warning are delivered;
  `last_used_unix_s` and an opt-in `require_device_bound` are not (store-format change, not in
  the batch plan).
- **#567**: the purpose is named in the page and the QR relay is documented; the phone's own
  prompt still names only the site (platform limit).
- **#585**: detection delivered; the dedicated-uid layout, `install_remote.sh --uninstall`
  wiping the stores and the VAPID-key variant remain open.
- **#608**: refusals, lockouts and locks are audited; denials before the counted checks (CSRF,
  `unlock_disabled`, no body) stay at `debug`.
