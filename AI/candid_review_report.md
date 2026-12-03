# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-service-scope-v2`
- **Base (merge-base)**: `5339f10`
- **Reviewed-Diff-Fingerprint**: `915a5b32a22bdeebb060c4a6fc4e2861b0966923482e2b877d1fcecccaf836c8`
- **Review mode**: static only (no cargo build or test was run by the reviewer; the test results quoted in the request were taken as reported, not re-measured).
- **Audited Files**: `crates/protocol/src/{service.rs,types.rs,lib.rs}`, `crates/pam/src/config.rs`, `crates/daemon/src/{dispatcher.rs,lost_mode.rs,config.rs,account_binding.rs,main.rs,lib.rs,presence/account.rs,presence/switch.rs}`, `crates/admin-cli/src/{lost_mode.rs,gdm.rs,args.rs,main.rs,lib.rs,error.rs}`, `crates/gui/src/onboarding.rs`, `packaging/soos-daemon.service`, `nix/module.nix`, the new and changed tests under `crates/*/tests` and `tests/invariants`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `Docs/{DAEMON,IPC_PROTOCOL,PAM_MODULE}.md`, `AI/walkthroughs/277_face_service_scope.md`.

## 1. Executive Summary

The batch ships six changes: fail-closed disable-flag probing (PAM-02), alias canonicalisation of PAM service names (PAM-03), a shadow password-lock refusal on the `Auth` path (PSTKB-01), a lost-mode latch (PPHY-02), an `[auth] elevation` policy that defaults to `Allow` (DIPC-04), and the matching admin CLI changes.

I found no CRITICAL or MAJOR defect. The MAJOR finding of the earlier review (the latch deleted by systemd on a daemon restart) is fixed in commit a0fbc9a. `RuntimeDirectoryPreserve=yes` is present in `packaging/soos-daemon.service:43` and `nix/module.nix:204`, and an invariant test pins both. The stale-socket path was checked: `bind_socket` already removes a stale socket node, so a preserved `/run/soos` does not break a restart. Every new refusal returns `Unavailable` (PAM maps it to `PAM_IGNORE`), and none of the new code can turn an error into `Allow`. One test assertion changed (unbound template lookup count 0 to 1); it is documented and discussed below. The remaining items are minor or owner-policy questions.

## 2. Test Changes (mechanical listing)

Test files touched: `crates/admin-cli/tests/{gdm_flag_path_tests,lost_mode_cli_tests}.rs` (new content), `crates/daemon/tests/{auth_elevation_config_tests,face_service_scope_tests}.rs` (new), `crates/daemon/tests/{presence_account_tests,template_account_binding_tests}.rs` (extended or changed), `crates/pam/tests/config_tests.rs`, `crates/protocol/tests/wire_exclusivity_tests.rs`, `tests/invariants/src/{face_service_scope_contract,daemon_docs_contract,setup_user_phase_contract,lib}.rs`.

Removed or changed checks:
- `crates/daemon/tests/template_account_binding_tests.rs`: `test_bsto01_unbound_template_keeps_its_behaviour_without_lookup` now asserts `before + 1` lookups instead of `before`. This is a behaviour migration, not a deletion: step 8b''' resolves the owning account once for an unbound (pre-#499) template. It is justified in the file header, in `AI/architect_spec_face_service_scope.md` section 5 and in matrix row FSS6, and it still asserts an exact count (so a second lookup would fail it). It is a change to a previously immutable contract and is recorded as finding 2.
- `tests/invariants/src/setup_user_phase_contract.rs`: the literal check `flag_dir.join("disabled").exists()` was replaced by two checks (`vec!["disabled".to_string()]` and `service_flag_names(&self.service)` plus `flag_present(...)`). The new checks are no weaker: they pin the global flag name and the fail-closed probe. Justified by PAM-02.
- `tests/invariants/src/daemon_docs_contract.rs`: table count 10 to 11, adds `AuthConfigFile`. Additive.
- `crates/protocol/tests/wire_exclusivity_tests.rs`: adds `LostMode` to the strategy. Additive (the line gains a trailing comma).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none found in the added lines.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Latch lifetime across restart: PASS (see summary). I checked that `RuntimeDirectoryPreserve=yes` is the only unit change needed and that the socket guard and stale-socket handling still apply.
- Peer authorisation of `LostMode` (`dispatcher.rs:1136`): step 6 (`verify_peer_credentials`) already enforces root-or-own-UID before step 6d', so `authorize_lost_mode` is redundant but consistent. PASS.
- Step order for `Auth` (6b session policy, 6e lost mode, 6f elevation, 7 deadline, 8b''' password lock, 8c reservation): every refusal precedes the rate-limit reservation and any camera wake. PASS.
- Alias table: exact, case-sensitive; a name merely ending in `-i` is untouched. `service=` module argument override is documented in `Docs/PAM_MODULE.md`. PASS.
- Password lock: `Locked` is the only refusing state; `Undeterminable` never refuses, so NSS-only and homed accounts keep working. Scenario tried: duplicate shadow line, missing file, directory in place of the file, all `Undeterminable` (covered by tests). PASS. See finding 5 for the `*` marker.
- Elevation default: `DEFAULT_ELEVATION_POLICY = Allow`, unknown value is a hard config error naming the key and not the value. PASS.
- Scenario: any `soos`-group member arms the global latch for its own UID. FINDING 1 (owner-policy, non-blocking).

### PAM Concurrency & Deadlines
- `crates/pam` gained only `symlink_metadata` calls and one syslog line; no Tokio, threads or new blocking I/O beyond what the old `exists()` did. `crates/protocol` is a pure dependency. PASS.
- The new probe list is longer by at most two stats. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`, `expect`, indexing or `panic!` in the new production code (`service.rs`, `config.rs` PAM part, `lost_mode.rs`, dispatcher additions). Test code is `#[cfg(test)]` with explicit `allow`. PASS.
- `flag_present`: every stat error other than `NotFound` counts as present, and in PAM that means `PAM_IGNORE` (face disabled), which is fail-closed. `/etc/soos` is installed 0755 (`scripts/install.sh:1127`), so unprivileged PAM hosts (lock screens) can still traverse it and the fail-closed rule does not turn off face for them in the normal install. PASS.
- Scenario: error to `Allow`. The only new `Verdict::Allow` is the `LostMode` acknowledgement (finding 4); the PAM client sends only `Auth`. PASS with a suggestion.
- Lost-mode `arm` error: answered `Unavailable/InternalError`, completion error propagated; never a success. PASS.

### Test Integrity & Anti-Weakening
- Step 3 listing reviewed (section 2). One migrated assertion, documented (finding 2). New tests cover refusal paths and assert the verdict and reason class (`Unavailable`/`PolicyRefused`), and the default `Allow` behaviour is pinned by a test that would fail if the default flipped. PASS with finding 2.
- Mocks: password-lock and account-name lookups are injected function pointers; they do not mask a model contract. PASS.

### Memory, Bounds & Secrets
- Shadow reading reuses `read_source` (`MAX_SHADOW_BYTES`) and `find_shadow_entry` (`MAX_SHADOW_LINES`), `O_NOFOLLOW`; the hash is never copied (test pins the Debug output). PASS.
- Lookup slots: the legacy-template lookup reuses `LookupSlot` and `ACCOUNT_LOOKUP_TIMEOUT_MS`. PASS.
- Latch file created with `create_new` (`O_EXCL`, does not follow a pre-planted symlink) and mode 0640 (effective 0600 under the unit's `UMask=0077`); readability by `root:soos` relies on directory traverse only, which `status` uses. PASS.
- Logs: uid, service name and counts only; no credentials, frames or embeddings. Service name is wire-validated and logged through `%` display only after validation. PASS.
- Blocking `/etc/shadow` read on a Tokio worker: finding 3.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` change. Unit file and Nix module each gain one directive. PASS.

### English-Only Policy
- Code, comments, docs and walkthrough are English. One stale marker: finding 6. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR, owner-policy]** `crates/daemon/src/dispatcher.rs:1136` with `crates/daemon/src/lost_mode.rs:593` — the latch is global but any peer that can reach the socket (group `soos`) may arm it by declaring its own UID, and only root can clear it. A non-root `soos` member can therefore suspend face authentication and presence unlock for every user of the machine until root clears it or the machine reboots. The result is a denial of the convenience path, never an authentication bypass, and the fallback is the password; spec section 6 accepts it. No client in the repository sends this request (the CLI creates the file directly as root), so the exposure is a raw-socket one. Not blocking; recommend the owner confirms the policy, or restricts the request to root until a client exists.
2. **[MINOR]** `crates/daemon/tests/template_account_binding_tests.rs` (assertion `before + 1`) — a previously immutable contract assertion was migrated. It is documented and exact, and the behaviour change (one extra account lookup for unbound templates, bounded by the existing timeout and slot pool) comes from the spec. No backlog acceptance line was changed; the matrix row FSS6 records it. Not blocking; the owner should be aware that this changes a tester-era test.
3. **[MINOR]** `crates/daemon/src/account_binding.rs:53-70` — `classify(...)` (a synchronous `/etc/shadow` read, bounded by `MAX_SHADOW_BYTES`) runs directly on the async worker, not in `spawn_blocking`. It is a small bounded read and runs only after the earlier checks, but a slow filesystem would stall one worker. Consider `spawn_blocking` under the same slot pool.
4. **[SUGGESTION]** `crates/daemon/src/dispatcher.rs:1767` — the `LostMode` acknowledgement uses `Verdict::Allow` with `ReasonClass::PolicyRefused`. Today only the PAM `Auth` client calls `is_allow()` and it never sends `LostMode`, but an `Allow` verdict that is not a biometric match is a standing hazard for a future client. A dedicated verdict or reason would remove the ambiguity.
5. **[MINOR, owner-policy]** `crates/daemon/src/presence/account.rs` (`password_lock`) — a `*` password field counts as `Locked`, so an account with no password login (key-only or externally authenticated) is refused face on `Auth`. This matches the documented intent and the tests, and `passwd -l` uses `!`; the owner should confirm that `*` is meant to be refused.
6. **[MINOR]** `AI/DECISIONS.md` (new 2026-12-02 ADR) still says "walkthrough TBD" while `AI/walkthroughs/277_face_service_scope.md` is part of this diff. Replace the marker with the walkthrough number.

## 5. Final Verdict

No finding is a defect that must be fixed in this PR. Items 1 and 5 are owner-policy questions; items 2, 3, 4 and 6 are non-blocking.

What I could not verify (static review only): that the new and changed tests pass or fail as claimed, that the CI build with `--all-features` links, that `RuntimeDirectoryPreserve=yes` behaves as expected under a real systemd restart (only the unit text and the invariant test were read), and whether other components (for example the remote companion's unlock path) are meant to honour the latch, since the diff and the docs only claim it for `Auth` and presence.

**VERDICT: APPROVED**
