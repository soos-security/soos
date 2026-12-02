# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/face-service-scope-v2`
- **Base (merge-base)**: `5db968c` (origin/main)
- **Reviewed-Diff-Fingerprint**: `e7b68516b5ec76e3dc683b4fe288400c5c40bd7777e3bc01583f38527ee2d94a`
- **Audited Files**: AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/architect_spec_face_service_scope.md, AI/walkthroughs/276_face_service_scope.md,
  Docs/DAEMON.md, Docs/IPC_PROTOCOL.md, Docs/PAM_MODULE.md,
  crates/admin-cli/src/{args.rs,error.rs,gdm.rs,lib.rs,lost_mode.rs,main.rs},
  crates/admin-cli/tests/{gdm_flag_path_tests.rs,lost_mode_cli_tests.rs},
  crates/daemon/src/{account_binding.rs,config.rs,dispatcher.rs,lib.rs,lost_mode.rs,main.rs,
  presence/account.rs,presence/switch.rs},
  crates/daemon/tests/{auth_elevation_config_tests.rs,face_service_scope_tests.rs,
  presence_account_tests.rs,template_account_binding_tests.rs},
  crates/gui/src/onboarding.rs, crates/pam/src/config.rs, crates/pam/tests/config_tests.rs,
  crates/protocol/src/{lib.rs,service.rs,types.rs}, crates/protocol/tests/wire_exclusivity_tests.rs,
  tests/invariants/src/{daemon_docs_contract.rs,face_service_scope_contract.rs,lib.rs,
  setup_user_phase_contract.rs}

## 1. Executive Summary

This batch fixes two real security bugs (PAM-02 fail-open disable-flag probe, PAM-03 missing
alias coverage), adds two additive-only refusal mechanisms (PSTKB-01 shadow password lock,
PPHY-02 lost-mode latch), and ships a configurable-but-unchanged-default elevation policy
(DIPC-04). Every claim in the task brief was checked against the actual diff rather than the
supporting docs, and all nine specific verification points hold. The code compiles
(`cargo check -p soos-protocol -p soos-pam -p soos-admin-cli -p soos-daemon --all-features`,
clean) and the full test suites of `soos-protocol`, `soos-pam` and `soos-admin-cli` pass (this
sandbox could not link `soos-daemon`'s test binaries — an ONNX Runtime linker configuration gap
in this ephemeral worktree, not a defect: `cargo check -p soos-daemon` itself succeeded).

One MINOR finding: `crates/daemon/src/lost_mode.rs::authorize_lost_mode` (and
`LostModeDenied`) is dead code in the shipped binary — the dispatcher's `RequestKind::LostMode`
branch relies on the generic, pre-existing `verify_peer_credentials` check (Step 6) instead of
calling this dedicated function, even though the ADR/spec describe `authorize_lost_mode` as part
of "the authorization rule" this batch ships. The two rules are byte-identical today, so this is
not a live vulnerability, but it is unused production code with a misleading paper trail. No
CRITICAL or MAJOR finding. **Verdict: APPROVED**, with one MINOR action item recommended for a
fast follow-up (not required before merge).

## 2. Test Changes (mechanical listing, with justification)

Test files touched: `crates/admin-cli/tests/gdm_flag_path_tests.rs` (extended),
`crates/admin-cli/tests/lost_mode_cli_tests.rs` (new), `crates/daemon/tests/auth_elevation_config_tests.rs`
(new), `crates/daemon/tests/face_service_scope_tests.rs` (new),
`crates/daemon/tests/presence_account_tests.rs` (extended),
`crates/daemon/tests/template_account_binding_tests.rs` (one assertion changed),
`crates/pam/tests/config_tests.rs` (extended), `crates/protocol/src/service.rs` (new, inline
`#[cfg(test)]`), `crates/protocol/tests/wire_exclusivity_tests.rs` (one `prop_oneof!` arm added),
`tests/invariants/src/face_service_scope_contract.rs` (new), `tests/invariants/src/lib.rs`
(module registration), `tests/invariants/src/daemon_docs_contract.rs` and
`tests/invariants/src/setup_user_phase_contract.rs` (updated to the new source shape).

**The only removed/changed assertion in the whole diff** is in
`crates/daemon/tests/template_account_binding_tests.rs::test_bsto01_unbound_template_keeps_its_behaviour_without_lookup`:
```
-        before,
-        "a template without an account name never triggers a lookup"
+        before + 1,
+        "a template without an account name now triggers exactly one lookup, for the \
+         PSTKB-01 password-lock check; the binding check itself still triggers none"
```
Judged independently (not taking the file's own comment on faith): `check_password_lock`
(`crates/daemon/src/account_binding.rs`) resolves the owning account with exactly one
`spawn_blocking` lookup when `recorded` is `None` (unbound template), then classifies it — it
cannot regress to 0 lookups without disabling the new PSTKB-01 refusal entirely, and it cannot
legitimately reach 2 without a redundant second lookup. `before + 1` is therefore a narrow,
falsifiable migration: an implementation that forgets to call `check_password_lock` on this path
fails the test (would read `before`, not `before + 1`), and an implementation that double-looks-up
also fails it (would read `before + 2`). This is a legitimate contract migration, not a
weakening — confirmed by reading `account_binding.rs` directly rather than trusting the file's
own comment.

No other assertion was removed, no `#[ignore]`, `#[should_panic]`, tolerance/epsilon relaxation,
or `cfg(any())` escape hatch was introduced anywhere in the diff (`grep` over the full patch for
these patterns returned nothing outside this one file). All `unwrap()`/`expect()`/`panic!()`
additions found in the diff are confined to `#[cfg(test)]` modules or `tests/*.rs` integration
files, consistent with the project's existing `#[allow(clippy::unwrap_used, ...)]` convention.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Traced the full `Auth` request path in `crates/daemon/src/dispatcher.rs`: Step 6d'
  (`LostMode` request, returns early) → Step 6b (local-session policy) → Step 6c (preview) →
  Step 6e (lost-mode refusal for `Auth`) → Step 6f (elevation refusal for `Auth`) → Step 7
  (deadline) → ... → Step 8b''' (password-lock refusal) → Step 8c (rate-limit reservation). All
  three new refusals (lost mode, elevation, password lock) run strictly before the rate-limit
  reservation and any camera wake, as claimed. PASS.
- `ElevationPolicy`/`AuthConfig` wiring: `crates/daemon/src/main.rs` passes `config.auth` into
  `ConnectionDispatcher::with_auth_config`; `crates/daemon/src/config.rs` parses `[auth] elevation`
  as a hard error on any value other than `"allow"`/`"deny"` (case-insensitive), never a silent
  fallback. PASS.
- `LostMode` production wiring: `main.rs` builds `LostMode::new(config.socket.socket_dir.clone())`,
  wires it into the dispatcher (`with_lost_mode`) and into `PresenceSwitch::with_runtime_dir`, so
  the same latch stops both `Auth` and presence from one `arm()`. PASS.
- Scenario tried: what if `[auth] elevation` is present but set to whitespace or an empty string?
  `parse_elevation_policy("")` falls through both `eq_ignore_ascii_case` branches to `None`, which
  the caller turns into `DaemonError::Config` — confirmed by
  `test_dipc04_unknown_value_is_a_hard_error` including `""` in its table. PASS.
- Scenario tried: does arming lost mode for UID `0` (root) make sense? `authorize_lost_mode(0, 0)`
  is accepted (root arms for root) and is exercised by `authorize_root_arms_for_anyone`; harmless
  since root already has every privilege. PASS.

### PAM Concurrency & Deadlines
- `crates/pam/src/config.rs::flag_present` is synchronous, uses only `std::fs::symlink_metadata`
  (no network, no socket), and is called before any socket activity, consistent with
  `Docs/PAM_MODULE.md`'s claim that disable flags are "checked before any socket activity". No
  new blocking call lacks a bound; no Tokio/async introduced in `crates/pam`. PASS.
- `crates/admin-cli/src/gdm.rs::flag_present` (the duplicated copy) is likewise synchronous, zero
  I/O beyond one `symlink_metadata` call. PASS.

### Panic Safety & Fail-Closed
- **PAM-02 direction, verified against the actual boolean logic** (task point 1): in all four
  places (`pam::config::flag_present`, `daemon::presence::switch::PresenceSwitch::is_engaged`,
  `daemon::lost_mode::LostMode::is_engaged`, `admin_cli::gdm::flag_present`) the pattern is
  `Ok(_) => true` / `Err(err) if err.kind() == NotFound => false` / `Err(err) => true` (or the
  equivalent `err.kind() != NotFound`). This is fail-closed: every stat error other than
  `NotFound` (EACCES, ELOOP, ENOTDIR, EIO, a symlink loop) is treated as "flag present" →
  disables/engages/arms the latch. I checked this is not accidentally inverted (`== NotFound =>
  true` would be fail-open) in all four sites; it is not. Confirmed further by the real-filesystem
  test fixtures (`test_flag_present_true_on_symlink_loop`, `..._on_permission_denied_parent`,
  `..._when_parent_is_a_regular_file`), which exercise actual EACCES/ELOOP/ENOTDIR conditions, not
  mocked results. PASS.
- **DIPC-04 default** (task point 2): `pub const DEFAULT_ELEVATION_POLICY: ElevationPolicy =
  ElevationPolicy::Allow;` in `crates/daemon/src/config.rs`, `#[default]` on the `Allow` variant,
  and pinned textually by the new invariant test
  `face_service_scope_contract::test_dipc04_elevation_default_is_still_allow` and functionally by
  `auth_elevation_config_tests::test_dipc04_default_is_allow`. Not flipped anywhere in the diff.
  PASS.
- No new `.unwrap()`/`.expect()`/`panic!()` in production code: verified by grepping the full
  patch for these patterns and confirming every hit falls inside a `#[cfg(test)]` module, a
  `tests/*.rs` file, or `tests/invariants` (which carries its own project-standard
  `#![allow(clippy::unwrap_used, ...)]` module attribute). PASS.
- No path from an error/timeout/missing-latch condition to `Allow` on the biometric `Auth` path:
  the lost-mode, elevation and password-lock checks only ever produce `Unavailable`/
  `PolicyRefused` or let the request fall through to the existing pipeline; `PasswordLock::
  Undeterminable` explicitly never refuses (by design, to keep NSS-only/`systemd-homed` accounts
  working) but also never grants anything beyond what the existing pipeline would already grant.
  PASS.

### Test Integrity & Anti-Weakening
- See §2. Only one assertion changed project-wide, and it is a legitimate, narrow,
  falsifiable migration (`before + 1`, not a loosened range).
- New tests are not vacuous: `test_pstkb01_not_locked_password_lets_auth_proceed` and
  `test_pstkb01_undeterminable_password_lock_does_not_refuse` prove the `Locked` refusal in
  `test_pstkb01_locked_password_refuses_auth` is not "always refuse"; `test_dipc04_allow_default_lets_sudo_through`
  and `test_dipc04_deny_does_not_affect_non_elevation_services` prove the `Deny` refusal in
  `test_dipc04_deny_refuses_sudo` is not "always refuse" either. PASS.

### Memory, Bounds & Secrets
- **Secret handling** (task point 7): `flag_present`'s diagnostic log line
  (`crates/pam/src/config.rs`) interpolates only `path.display()` (always a fixed name under
  `PamConfig::flag_dir`/`DEFAULT_FLAG_DIR`, never caller-controlled) and `err.kind()`; no payload
  or secret value. `SystemAccountGuard::password_lock` (`crates/daemon/src/presence/account.rs`)
  returns only the `PasswordLock` enum (`Locked`/`NotLocked`/`Undeterminable`); the underlying
  `ShadowEntry::password_locked` field is a `bool`, never the hash string. Directly verified by
  reading the struct definition, and by the new test
  `presence_account_tests::test_pstkb01_password_lock_never_leaks_the_hash`, which asserts the
  `Debug` output of the returned value never contains the test's planted hash substring. PASS.
- No new unbounded allocation: `password_lock` reuses the existing bounded `read_source(...,
  MAX_SHADOW_BYTES)` / `find_shadow_entry(..., MAX_SHADOW_LINES)` machinery. PASS.

### Supply Chain & Automation
- `crates/admin-cli/Cargo.toml` (not itself touched by this diff) still lists `soos-pam` only
  under `[dev-dependencies]`, never `[dependencies]`; no dependency on `soos-daemon` anywhere.
  Confirmed by reading the file directly rather than trusting the architect spec's claim. PASS
  (task point 8).
- No `Cargo.toml`/`deny.toml`/`.github/` changes in this diff; no new external crate introduced.
  N/A for the rest of this pillar.

### English-Only Policy
- All new code, comments, docs and test names are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/lost_mode.rs:109` (`authorize_lost_mode`) and its error type
  `LostModeDenied` are dead code in the shipped daemon binary. The dispatcher's
  `RequestKind::LostMode` branch (`crates/daemon/src/dispatcher.rs:1107` and the
  `handle_lost_mode_request` method at `:1685`) never calls `authorize_lost_mode`; it relies
  instead on the generic `verify_peer_credentials` check already run at Step 6
  (`crates/daemon/src/peercred.rs:51-63`), which happens to enforce the identical `peer.uid == 0
  || peer.uid == requested_uid` rule. Functionally this is correct today — the comment at
  dispatcher.rs:1689 ("exactly `authorize_lost_mode`'s own rule, so it is not re-checked here") is
  accurate as a statement about current behaviour. But `authorize_lost_mode` is unit-tested and
  documented in the ADR ("#570 ships... the authorization rule...") as if it is the enforcement
  point, when in fact it is never invoked outside its own tests
  (`grep -rn "authorize_lost_mode" crates/ tests/` outside test files returns only its
  definition and one doc comment). This is a latent drift risk: if `verify_peer_credentials`'s
  rule is ever changed for reasons unrelated to lost mode (e.g. a future request kind needs a
  different trust rule and the generic check is loosened or restructured), `LostMode` would
  silently inherit the new rule instead of being independently governed by its own dedicated,
  reviewed function, and nothing in the test suite would catch the divergence because
  `authorize_lost_mode`'s tests never touch the dispatcher.
  **Required follow-up (not blocking this merge):** either (a) call `authorize_lost_mode` from
  `handle_lost_mode_request` (or from the Step 6d' branch) instead of relying solely on the
  generic check, so the dedicated function is load-bearing and the dispatcher test suite exercises
  it end-to-end, or (b) delete `authorize_lost_mode`/`LostModeDenied` and amend the ADR/spec text
  so they no longer describe a standalone "authorization rule" that does not exist in the running
  path.

- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs::handle_lost_mode_request` answers a
  successful arm with `Verdict::Allow` / `ReasonClass::PolicyRefused` — an unusual pairing (the
  comment at the call site acknowledges this: "`Verdict::Allow` here means 'the latch is now
  armed', not a biometric match"). No PAM client ever sends `RequestKind::LostMode` (confirmed:
  `grep -rn "RequestKind::LostMode" crates/ --include=*.rs` outside tests shows only the
  dispatcher's own receiving code — no production sender exists yet, since `soos-admin
  lost-mode arm` writes the flag file directly rather than going over the socket, and the phone
  companion route is explicitly out of scope per the ADR), so this does not currently create a
  dual-use hazard for `pam_soos.so`. A future `soos-remote` client consuming this response should
  not match on `Verdict::Allow` alone without also checking `ReasonClass::PolicyRefused` and the
  request kind it sent; worth a one-line note in `Docs/IPC_PROTOCOL.md` when that client is built
  (already partially covered by the existing table row added in this diff).

## 5. Final Verdict

No CRITICAL or MAJOR finding. The two real security bugs (PAM-02, PAM-03) are fixed correctly
and fail closed in all four implementations; the two new refusal mechanisms (PSTKB-01, PPHY-02)
are additive-only and correctly wired into production (`main.rs`); the configurable elevation
policy (DIPC-04) ships with its default unchanged (`Allow`), exactly as the task brief requires;
none of the three findings needing an owner ruling (#512's default, #516, #518's behavioural
half) were silently resolved — all three are documentation/mechanism-only in this diff, verified
against `AI/DECISIONS.md`'s actual added text rather than taken on faith; the protocol enum
additions (`RequestKind::LostMode = 4`, `ReasonClass::PolicyRefused = 13`) are pure additions with
no struct field touched; `soos-admin-cli` gained no real dependency on `soos-pam` or
`soos-daemon`; and no test was weakened. The one dead-code finding (MINOR) does not affect
shipped behaviour and does not block this merge.

**VERDICT: APPROVED**
