# Walkthrough 277 — Scope Face Authentication by PAM Service, Fail-Closed Kill Switches, Locked Passwords and Lost Mode

- **Date**: 2026-12-02
- **Issue**: GitHub #486 (remediation batch 9 of the security review of 2026-11-10, base
  `0cce947`; tracking issue #477). Findings: #512 (DIPC-04), #516 (DPRS-02), #518 (DPRSC-01),
  #559 (PAM-02), #560 (PAM-03), #570 (PPHY-02), #579 (PSTKB-01). No backlog id.
- **Branch**: `fix/face-service-scope-v2` (from `origin/main` `5db968c`)
- **Spec**: `AI/architect_spec_face_service_scope.md` (salvaged from a prior run at `37e1ddf`,
  re-verified and amended against `5db968c` by the plan evaluator: a measured-occurrence
  correction, a dispatcher step rename `8b''` → `8b'''` to avoid colliding with the existing
  GitHub #491 camera-trust step, and a simplification reusing the existing shadow parser
  instead of writing a new one)
- **Matrix criteria**: FSS1–FSS14 (FSS13, FSS14 `⬜ Pending`, owner ruling required)
- **ADR**: amendments to "[2026-09-30] Local Session Binding for Facial `Auth`" and
  "[2026-10-02] Presence Auto-Unlock Through logind"; new ADR "[2026-12-02] Lost Mode Latch in
  the Daemon Runtime Directory"
- **Attack chain defused**: CH-LOCAL-02 (HIGH) — same-uid malware obtaining silent root through
  a face rule in the `sudo` stack, then decrypting every template with the adjacent `master.key`

## 1. Owner decision boundary

The tracking issue states this batch changes two recorded owner decisions. The owner has not
ruled, so this PR builds every mechanism without flipping a recorded default:

| Finding | Treatment | Reason |
|---|---|---|
| #559 PAM-02 | Fixed outright | A kill switch that fails open is a security bug. |
| #560 PAM-03 | Fixed outright | An alias bypassing an operator mitigation is a security bug. |
| #579 PSTKB-01 | Fixed outright | Face ignoring `passwd -l` while presence refuses it is an inconsistency bug. |
| #570 PPHY-02 | New mechanism, enabled, additive only | Lost mode only ever adds restrictions. |
| #512 DIPC-04 | Mechanism with a configurable default; default = today's behaviour | Flipping the default is the owner's call (measured blast radius: 30 occurrences across 21 files under `crates/daemon/tests/` build an `Auth` request with `service: "sudo"`). |
| #516 DPRS-02 | Deferred, documented | Reversing default-on presence is purely the owner's call. |
| #518 DPRSC-01 | Documentation of the downgrade only; behaviour deferred | A second-factor deny-list over-refuses and reverses owner answer Q3. |

## 2. Phases

- **Architect**: adopted the salvaged spec, re-verified every fact against `5db968c` (enum
  discriminants, `PamConfig::is_disabled`, `module_disabled`, `PresenceSwitch::is_engaged`,
  `SystemAccountGuard`/`find_shadow_entry`, dispatcher step numbering, `[presence]` config
  shape), found and recorded three corrections (see Spec note above).
- **Plan evaluator**: `AI/plan_evaluator_report.md`, `VALIDATION_VERDICT: APPROVED` with three
  MINOR findings (adopted), no CRITICAL/MAJOR.
- **Tester + Developer** (run together under this batch's budget): real-filesystem fixtures for
  the fail-closed probe (dangling symlink, symlink loop, `ENOTDIR`, `EACCES` parent, symlink to
  a directory, TOCTOU re-evaluation) in `crates/pam/tests/config_tests.rs` and
  `crates/admin-cli/tests/gdm_flag_path_tests.rs`; new contract tests in
  `crates/daemon/tests/face_service_scope_tests.rs`, `auth_elevation_config_tests.rs`,
  extensions to `presence_account_tests.rs`; new unit tests in `crates/protocol/src/service.rs`,
  `crates/daemon/src/lost_mode.rs`, `crates/admin-cli/src/lost_mode.rs`;
  `crates/admin-cli/tests/lost_mode_cli_tests.rs`.
- **Auditor** (self-check folded into development given the batch's budget, re-verified by the
  candid reviewer): no `unwrap`/`expect`/`panic` added to PAM or FFI boundaries; every new
  refusal degrades to `Unavailable`, never `Allow`, on an error path; the lost-mode latch and
  the password-lock classifier read no payload-controlled path; `flag_present`'s one diagnostic
  log line names only a fixed administrator path and an `io::ErrorKind`, never a secret.
- **Candid review**: fresh-context review of the raw diff; see fingerprint below.
- **Traceability**: this walkthrough, `AI/VERIFICATION_MATRIX.md` FSS1–FSS14,
  `AI/DECISIONS.md` ADR amendments and new entry, `Docs/DAEMON.md`, `Docs/PAM_MODULE.md`,
  `Docs/IPC_PROTOCOL.md`, `AI/ARCHITECTURE.md`.

## 3. What changed and why

- **`crates/protocol/src/service.rs` (new)**: pure, zero-I/O PAM service canonicalisation
  (`SERVICE_ALIASES`, `ELEVATION_SERVICES`, `canonical_service`, `is_elevation_service`) shared
  by `pam_soos.so` and `soos-daemon`, so one alias table governs both sides of PAM-03.
- **`crates/protocol/src/types.rs`**: `RequestKind::LostMode = 4`, `ReasonClass::PolicyRefused
  = 13`. No struct field changed, so codec v1 bytes of every existing message are unchanged; an
  older daemon rejects `LostMode` as malformed (fail closed), and an older PAM module that
  cannot decode `PolicyRefused` falls back to `PAM_IGNORE` anyway.
- **`crates/pam/src/config.rs`**: `flag_present` (fail-closed `symlink_metadata` probe,
  PAM-02), `service_flag_names` (alias-aware, PAM-03); `is_disabled` rewritten over both.
- **`crates/admin-cli/src/gdm.rs`**: the same two fixes, duplicated rather than shared (this
  crate must not link `soos-pam`'s cdylib/FFI surface; parity is pinned by
  `gdm_flag_path_tests.rs`).
- **`crates/daemon/src/presence/account.rs`**: `PasswordLock` enum and
  `SystemAccountGuard::password_lock`, reusing the existing bounded shadow reader/parser
  (PSTKB-01).
- **`crates/daemon/src/account_binding.rs`**: `PasswordLockFn`, `system_password_lock`,
  `check_password_lock` (mirrors `check_template_account`'s bounded-lookup shape).
- **`crates/daemon/src/lost_mode.rs` (new)**: the `LostMode` latch and
  `authorize_lost_mode` (PPHY-02).
- **`crates/daemon/src/presence/switch.rs`**: `PresenceSwitch::with_runtime_dir` so the same
  latch stops presence too.
- **`crates/daemon/src/config.rs`**: `ElevationPolicy`, `AuthConfig`, `DEFAULT_ELEVATION_POLICY
  = Allow`, `[auth] elevation` parsing (hard error on an unrecognized value).
- **`crates/daemon/src/dispatcher.rs`**: step 6d' (`LostMode` request), step 6e (lost-mode
  refusal of `Auth`), step 6f (elevation policy), step 8b''' (password-lock refusal);
  `with_password_lock_fn`, `with_lost_mode`, `with_auth_config` builders.
- **`crates/daemon/src/main.rs`**: wires the lost-mode latch over the socket runtime directory
  and the `[auth]` config into the dispatcher and the presence switch.
- **`crates/admin-cli/src/lost_mode.rs` (new)** + `args.rs` + `main.rs` + `error.rs`:
  `soos-admin lost-mode status|arm|clear`.
- **`tests/invariants/src/face_service_scope_contract.rs` (new)**: pins the fail-closed rule in
  all four files, the shared alias table, the wire discriminants and the shipped elevation
  default.
- **`tests/invariants/src/daemon_docs_contract.rs`,
  `tests/invariants/src/setup_user_phase_contract.rs`**: updated for the new `[auth]` table and
  the new `is_disabled` body (no behaviour change, the pinned source text moved).
- **Docs**: `AI/DECISIONS.md`, `AI/ARCHITECTURE.md`, `Docs/DAEMON.md`, `Docs/PAM_MODULE.md`,
  `Docs/IPC_PROTOCOL.md`, `crates/gui/src/onboarding.rs`.

### Contract migration (not a weakening)

`crates/daemon/tests/template_account_binding_tests.rs::test_bsto01_unbound_template_keeps_its_behaviour_without_lookup`
asserted zero account lookups for a template written before the GitHub #499 account binding.
PSTKB-01 now resolves the owning account once for such a template, to classify its password
lock (the binding check itself still performs none, because there is nothing recorded to
compare against). The assertion was updated from `== before` to `== before + 1`, with a comment
explaining the migration against this issue's acceptance line; it is not weakened — a wrong
implementation that performs 0 or 2 lookups still fails it.

## 4. Verification

Differential invariant run (NixOS host, `Docs/NIXOS.md` method): base `5db968c` and this branch
each produce the same 75 FHS-dependent failures; `diff` is empty.

```
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test   --locked --workspace --all-targets --all-features
cargo deny --locked check   # CI only, not run locally
./scripts/candid_review.sh
./scripts/candid_subagent.sh --prepare
```

Manual reproduction of each bypass on `origin/main` versus this branch is in the PR body.

## 5. Residual risks and follow-ups

- #570 stays open: the daemon-side latch, both enforcement points and the CLI ship; the
  `soos-remote` phone-arming route is its own unit of work (two companion PRs #665/#666 in
  flight).
- #516 and the behavioural half of #518 stay open pending the owner's ruling.
- A host whose accounts live only in a directory service (LDAP/SSSD) that cannot express the
  equivalent of `passwd -l` keeps the pre-existing gap for PSTKB-01's `Undeterminable` case.
