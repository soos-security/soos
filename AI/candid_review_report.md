# Candid Review Report

- **Date**: 2026-12-12 (re-review after fix commits c90d0f12 and 4ad07127)
- **Target Branch**: `fix/remote-security-p1-batch`
- **Base (merge-base)**: `10271fc8`
- **Reviewed-Diff-Fingerprint**: `d7bddc970260b10a08c0a5f325a50ac7c14f0dd7f0a5812809df24eb54132221`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/tester_contract_alerts.md,
  AI/walkthroughs/332_remote_config_path_pinning.md, AI/walkthroughs/345_remote_self_origin.md,
  AI/walkthroughs/346_alerts_ack_keep_history.md, AI/walkthroughs/347_remote_funnel_camera_pool.md,
  AI/walkthroughs/348_push_sender_ip_egress.md, AI/walkthroughs/349_remote_register_decode_bucket.md,
  AI/walkthroughs/350_remote_camera_view_attribution.md, Docs/GUI_APPLICATION.md,
  Docs/PACKAGING_AND_PROVISIONING.md, Docs/REMOTE_COMPANION.md, crates/remote/Cargo.toml,
  crates/remote/assets/app.js, crates/remote/assets/style.css, crates/remote/src/alerts.rs,
  crates/remote/src/audit.rs, crates/remote/src/auth.rs, crates/remote/src/camera.rs,
  crates/remote/src/camera_slot.rs, crates/remote/src/challenge.rs, crates/remote/src/identity.rs,
  crates/remote/src/lib.rs, crates/remote/src/main.rs, crates/remote/src/self_origin.rs,
  crates/remote/src/server.rs, crates/remote/tests/alerts_server_tests.rs,
  crates/remote/tests/alerts_tests.rs, crates/remote/tests/auth_server_tests.rs,
  crates/remote/tests/camera_challenge_tests.rs, crates/remote/tests/camera_server_tests.rs,
  crates/remote/tests/camera_slot_tests.rs, crates/remote/tests/common/harness.rs,
  crates/remote/tests/owner_reachability_tests.rs, crates/remote/tests/phone_command_tests.rs,
  crates/remote/tests/self_origin_tests.rs, crates/remote/tests/tailnet_caller_tests.rs,
  packaging/soos-push-sender@.service, scripts/install_remote.sh, scripts/setup.sh,
  tests/docker/push_sender_system_unit_test.sh, tests/docker/setup_root_preview_test.sh,
  tests/fixtures/mod.rs, AI/architect_spec_readme_capture.md, tests/invariants/src/intruder_alarm_contract.rs,
  tests/invariants/src/lib.rs, tests/invariants/src/push_sender_system_contract.rs,
  tests/invariants/src/remote_alerts_contract.rs,
  tests/invariants/src/remote_config_path_pinning_contract.rs,
  tests/invariants/src/remote_passkey_contract.rs, tests/invariants/src/remote_reach_contract.rs,
  tests/invariants/src/remote_tailnet_identity_contract.rs,
  tests/invariants/src/setup_deps_contract.rs, tests/invariants/src/setup_user_phase_contract.rs

## 1. Executive Summary

Seven grouped security-review fixes for `soos-remote` and the push sender: #601 (tailnet
self-origin refusal), #563 (acknowledged alerts kept listed 24 h), #614 (per-session Funnel
camera-view challenge pool), #605 (system push-sender egress IP filter), #584 (register-body
limiter bucket), #591 (attributed camera view audit lines), #533 (config path pinned through a
user-unit drop-in). The full diff was read against the owner decisions of 2026-12-10. The
search found no fail-open path, no unbounded structure, no logged secret or address, and no
unjustified test weakening. `crates/pam` is untouched. Two MINOR and two SUGGESTION items remain;
none blocks the merge.

## 1b. Delta Review of c90d0f12 (CI fix)

- **`tests/fixtures/mod.rs`**: both synthetic `/api/alerts` bodies gain `"acknowledged":[]`. This
  is the additive #563 key, so RAC9 matches `AlertsView` again. No assertion changes.
- **`scripts/setup.sh`**: a mismatched or unreadable user-manager environment now calls
  `companion_skip_manager`, which prints a `[WARN]` with the reason and skips the companion
  phase only. Before, it called `companion_skip`, which failed preflight with exit 2 when
  companion options were given. This matches owner decision #533 Q2 a ("skip the companion phase
  with an explicit message, fail closed"). Nothing of the companion is written: there is no
  `install_remote.sh`, no enable and no restart. The drop-in match check in
  `run_companion_phase` is unchanged. The manager is still queried only on the paths that would
  run the companion.
- **`tests/docker/setup_root_preview_test.sh`**: the emulated `systemctl --user` answers
  `show-environment` with the test user's own HOME, as a real user manager does. This is a
  harness change only, and the case still runs the companion.
- **CPP4 test change**: CPP4 was introduced on this branch, so no contract from main is
  affected.
  - Its exit-2 assertions become exit 0. The test now asserts:
    - `[WARN]` and the "user manager" reason;
    - `Phone companion: skipped (`;
    - no `remote.toml` in either location;
    - no `install_remote.sh`, enable or restart;
    - the system phase ran (`uid=0 install.sh`).
  - The whole-tree snapshot equality is replaced by these companion-specific checks. This is a
    direct consequence of the decision, because the system phase now legitimately writes.
  - The unreadable cases (query fails, no absolute HOME) moved to a new test that is stricter:
    it also passes `--camera-view on`, checks that no camera section or `daemon.toml` is written
    and that preflight did not fail, and proves that a run with no companion work never queries
    the manager.
- **Docs**: the ADR, matrix, provisioning doc, walkthrough 332 and spec F-6 are updated
  consistently.
- No other test changed. No finding.

## 1c. Delta Review of 4ad07127 (Docker harness)

`tests/docker/setup_root_preview_test.sh`: the stubbed `install_remote.sh` now writes
`soos-remote.service.d/soos-config-path.conf` through a temporary file, `chmod 0644` and `mv`. The
content is byte-equal to `render_dropin` / `render_remote_dropin`: the same two comment lines,
`[Service]`, an empty `ExecStart=`, then `<HOME>/.local/bin/soos-remote --config
<conf>/soos/remote.toml`. With this, case A1 passes setup's unchanged drop-in match check. The
change is to the harness only: no assertion and no production code changed. No finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

The listing covers removed or changed assertions (`grep '^-.*assert'` over the frozen patch),
plus doc-comment and constant edits in test files.

| Test | Change | Justification |
|---|---|---|
| `auth_server_tests::test_rmc_interleaved_registrations_on_an_empty_store` | Four malformed register bodies no longer pre-empt the unlock lockout. The sixth register request is now `429` and unlock stays open. The unlock lockout is then proven separately: five unlock failures give `429`. | Owner-authorised #584 Q1. The new form is stricter because it checks both buckets. |
| `tailnet_caller_tests::test_rti2_register_failures_count_on_the_callers_key` | After five malformed register bodies, `unlock_options` goes from `429` to `200`. Register is now `429`. The other login is still `200`. | Owner-authorised #584 Q1 (direct consequence). |
| `camera_challenge_tests::test_rlc_camera_view_challenge_pool` | A fifth Funnel camera challenge from a *second* session is no longer `PoolFull`. The same session's fifth is still refused. Pending count goes from 4 to 5. | Owner-authorised #614 Q1 (per-session share, 16 in total = Q2 a). |
| `camera_server_tests::test_rlc_camera_audit_lines` | `started` and `ended` must now end with exactly `path="tailnet" credential="<8hex>"` instead of carrying no field. `refused` still carries no field. The secret scan is kept. | Owner decision #591 Q4 a. Stricter (exact suffix). |
| `camera_slot_tests` (several) | `reserve(…)` gains an `attribution()` argument. Expected outcomes are unchanged. | Signature change from #591; assertions unchanged. |
| `remote_alerts_contract::test_rmc_s43_*` (RMC75) | Old rule: no `acknowledged` identifier anywhere, and app.js and CSS must not mention it. New rule: the identifier appears only in `alerts.rs` and is never a record flag, and app.js and CSS must render the list. The test is renamed. | Owner decision #563 Q1 a / Q2 a (RMC75 rule reversed, authorised). The "not a flag" and "`AlertRecord` has no such field" checks are kept. |
| `alerts_server_tests::VIEW_KEYS`, `disabled_view` | The exact key set gains `acknowledged`, with a record-key check for its entries. | Additive contract consequence of #563. |
| `remote_passkey_contract::test_rmc_s21_*` | The X-Forwarded-For reader allowlist is extended to `self_origin::forwarded_source`. | Consequence of #601 Q1 a. The new branch adds refuse-only constraints: the result type is `Result<(), OriginError>`; no `Caller`, `authorize` or `LimitKey` is named; only the constant is used, never the literal. Every earlier assertion is kept. |
| `push_sender_system_contract::SERVICE_LINES` (PSS1) | The exact line set grows from 47 to 49 lines (`IPAddressDeny=`, `IPAddressAllow=`). | Owner-authorised #605 Q2 a. |
| `push_sender_system_contract::test_pss20_*` (new) | Asserts that the legacy user unit is *absent*. | Matches the retirement already on main (#752). Stricter than #605 Q4 a ("document it as unprotected"). |
| `intruder_alarm_contract::ia1c` | The store-size doc formula changes from `8×…+3×…` to `7×…+4×…`. | Direct consequence of #614: one pool moves from authenticated to per-session. |
| `setup_user_phase_contract` CPP4 (branch-new tests, changed by c90d0f12) | Exit 2 becomes exit 0 with only the companion skipped; the unreadable cases move to a new, stricter test | #533 Q2 a | Yes (see 1b) |
| `setup_user_phase_contract::is_read_only_call`, `setup_deps_contract` stubs | `systemctl --user show-environment` is classified as read-only. The stubs answer it, and the stub installer writes the drop-in. | Harness setup for #533; no assertion removed. |

No new escape hatches were added (`#[ignore]`, `should_panic` or tolerances). No inline test
module was touched. No unrelated assertion was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **#601 routing order** (`server.rs:1722`): the self-origin check runs after `check_host` and
  `classify_request`. It runs before `TailnetCaller` resolution, permits, the limiter and every
  route dispatch. One connection carries one request, so keep-alive cannot skip the check.
  Scenarios tried:
  - A repeated header: `Malformed`, 403.
  - A comma-separated list: 403, and the interface list is never enumerated.
  - An IPv4-mapped (`::ffff:`) self address: canonicalised, then refused.
  - `::1`, `127.x`, `0.0.0.0` and `::`: refused without enumeration.
  - A peer address: passes.
  - No header (a direct client of the `0600` socket): passes.

  Funnel requests are unchanged. PASS.
- **#563**: `ack` moves records instead of deleting them. After a restart, replayed attempts
  from before the marker are rebuilt into `acknowledged` and never become unacknowledged
  again. The marker is unchanged, and the totals exclude the list. PASS.
- **#614**: `(Funnel, CameraView, WebSession)` moves to `Pool::PerSession`. The total is
  `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` = 16, and a full pool refuses without evicting.
  PASS.
- **#584**: `register_body_key` uses a separate `LimitKey::TailnetRegister`. The register routes
  still honour the unlock key's lockout and options budget. The register bucket cannot lock
  unlock or camera view. PASS.
- **#591**: the attribution travels from the reservation to the ticket and on to `ViewGuard`.
  `set_shown` emits `started` once, and `Drop` emits `ended` only for a view that was shown.
  PASS.
- **#533**: the drop-in resets `ExecStart` and pins `<bin> --config <remote.toml>`; `--config`
  is a global clap argument.
  - Setup starts or restarts the unit only when the installed drop-in matches setup's own
    rendering byte for byte.
  - When the user manager's HOME or XDG_CONFIG_HOME differs from setup's own, or cannot be
    read, setup skips only the companion phase and prints a `[WARN]` (c90d0f12, #533 Q2 a).

  PASS.
- **#601 is only partly delivered**: the "web session on state-changing tailnet routes" half of
  owner remedy Q1 a / Q2 a is deferred to #751 (ADR item (4)). The commit says `Refs #601`, not
  `Closes`. See MINOR-1.

### PAM Concurrency & Deadlines
`crates/pam` is not in the diff. N/A, PASS.

### Panic Safety & Fail-Closed
- **`self_origin.rs`**: no `unwrap`, `expect` or indexing; `trim_ows` uses
  `get(..).unwrap_or_default()`, and the mutex tolerates poisoning.
  - An enumeration failure, or more than 1024 addresses, gives `503`.
  - A failure is never cached.
  - A clock step backwards forces a re-read, never a stale cache hit.

  PASS.
- **`alerts.rs::view`** now takes the inner lock mutably in order to expire old entries. A
  poisoned mutex still gives `unavailable`. PASS.
- **`setup.sh check_manager_environment`**: each of these skips the companion phase only, with a
  `[WARN]`: a `systemctl` failure, a HOME that is not absolute, oversized output (SIGPIPE under
  `pipefail`), or a mismatch. PASS.
- **`run_companion_phase`**: a drop-in that is missing, a symbolic link or different calls
  `companion_failed` before any `try-restart` or enable. PASS.

### Test Integrity & Anti-Weakening
Section 2 maps every changed assertion to an owner decision or to a direct consequence of a
fix.

The new tests can fail against plausible wrong implementations:
- RSO2 checks that a list header never triggers enumeration.
- RSO4 checks that failures are not cached.
- CPP5 rejects a drop-in that names another configuration.
- ROR14 checks that sessions are isolated.

No test runs a real `systemctl`, `sudo`, `pkexec` or `tailscale`:
- `remote_config_path_pinning_contract` runs the real `install_remote.sh` with stub `cargo` and
  `systemctl` first on `PATH`, after `env_clear`, with a temporary HOME.
- `install_remote.sh` itself calls neither `sudo` nor `tailscale`.
- The setup harness stubs `show-environment`.
- RSO5 calls the real `getifaddrs`, which is read-only.

PASS.

### Memory, Bounds & Secrets
- **Self-address list**: capped at `MAX_SELF_ADDRESSES` in both the source and the cache.
  Header parsing allocates nothing.
- **Acknowledged list**: capped at `MAX_ACKNOWLEDGED_ALERTS` = 32 (`bound_acknowledged` runs
  after every push), with a 24 h expiry.
- **Per-session camera pool**: 4 per session, 16 in total.
- **`TailnetRegister` windows**: one per allowed login, so bounded by the configuration.
- **Logs**:
  - `tailnet origin refused` logs only the error variant, never the address.
  - The `Debug` output of `ViewAttribution` and of `LimitKey::TailnetRegister` is redacted.
  - Audit lines carry only the 8-hex prefix of SHA-256(credential id).
  - The new `configuration loaded` INFO line logs file paths, which are not secrets.

PASS.

### Supply Chain & Automation
- **Dependencies**: the only change enables the `net` feature of the existing `nix` dependency.
  No new crate.
- **Shell safety**: both scripts check the drop-in paths against `^/[A-Za-z0-9._/@+-]+$` before
  any build or write, so no `%` specifier, `$`, space or quote can reach `ExecStart=`.
- **Drop-in writes**: written through a temporary file and `mv`. A symbolic-link directory or
  file is refused, and uninstall removes the drop-in.
- **Variable scope**: `resolve_companion` declares `local path`.

PASS.

### English-Only Policy
All code, comments, docs, ADRs, walkthroughs and commit messages added by the diff are in
English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/server.rs:1722` / `AI/DECISIONS.md:229` — #601 implements only
  the self-origin half of owner remedy Q1 a. The mandatory web session on state-changing tailnet
  routes (Q2 a) is deferred to #751. The ADR gives the reason: it needs a tailnet login flow and a
  test migration that the owner has not yet authorised. The commit correctly uses `Refs #601`.
  Keep #601 open until #751 lands, and tell the owner about the split.
- **[MINOR]** `crates/remote/src/server.rs:2479,2587` — a successful registration does not clear
  the `TailnetRegister` failure window. Earlier malformed bodies keep counting until the window
  expires. This fails closed and affects only the register routes, so it is acceptable.
- **[SUGGESTION]** `packaging/soos-push-sender@.service:52` — `IPAddressAllow=` cannot filter by
  port. Allowing `100.100.100.100/32` (owner list, #605 Q3 a) therefore also lets the sender reach
  any other Quad100 service, not only DNS on port 53. Consider adding this to the residual
  paragraph of `Docs/REMOTE_COMPANION.md` §2d.
- **[SUGGESTION]** `crates/remote/src/self_origin.rs:182` — `getifaddrs` runs under a
  `std::sync::Mutex` inside an async handler, at most once a second. That is cheap now. If
  interface counts grow, moving it to `spawn_blocking` would keep the call off the async runtime's
  worker threads.

## 5. Final Verdict

**VERDICT: APPROVED**
