# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #488 — security review 2026-11-10 batch 11 (findings #499, #547, #524, #500, #551, #620; no `AI/BACKLOG.md` id)
- **Branch**: `fix/enrollment-account-binding`
- **Base commit**: `0cce947`
- **Spec**: `AI/architect_spec_enrollment_account_binding.md`

## 1. Coverage Matrix

| Acceptance line / regression test named by the finding | Spec element | Status |
|---|---|---|
| #499: store the account name in the template, compare with `getpwuid(uid)` at use, `Unavailable` on mismatch | `BiometricTemplate::account`, `classify_account_binding`, dispatcher step 8b', presence `select` | Covered |
| #499: dispatcher test, template of `alice` under a UID that resolves to `bob` → `Unavailable`, no match | `with_account_name_fn` + daemon contract test | Covered |
| #499: refuse UIDs without passwd entry at enrollment | `AccountNotFound`, `with_required_account` in production builders | Covered |
| #499: flag orphaned templates in `soos-enroll list` | `list_account_bindings`, `format_account_warnings` | Covered |
| #499 caveat `G202-04`: no home inode, no shadow last-change | name only, residual in ADR | Covered (residual recorded) |
| #547: username the only input, resolved at Save, UID read-only | `resolve_enrollment_target`, card change | Covered |
| #547: never default to UID 0 | `default_enrollment_username` over `resolve_default_target_uid` | Covered |
| #547: confirm before replacing another template | `replacement_needs_confirmation` + Replace button | Covered |
| #547: regression test with injected lookup | `crates/gui/tests` pure helper tests | Covered |
| #524: mock templates never in the production store as a usable template; no loss of the real template | `MOCK_EMBEDDING_MODEL_ID`, `MockWouldReplaceTemplate` | Covered (alternative to clap `requires`, see F1) |
| #500: value-free audit record for every template write | `audit.rs`, emitted by enroll/import/delete and the GUI system-store path | Covered (hardening; root stays out of scope) |
| #551: `--dev-store` equal to / containing the system store refused | `DevStoreOverlapsSystemStore` | Covered |
| #620: skip enrollment of another account unless explicitly requested | `--enroll-other-user` | Covered |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Template file and AAD keyed by UID only | `crates/biometric-store/src/store.rs:212`, `crypto.rs:307` | yes | ✔ |
| `TemplateWire` has no account field; serde ignores unknown fields | `template.rs:150` (no `deny_unknown_fields`) | yes | ✔ |
| `TemplateMetadata` built by struct literal in tests | `crates/biometric-store/tests/bounded_read_tests.rs:134,183` | yes → must stay unchanged | ✔ (spec keeps it) |
| `EnrolledUserSummary` built by struct literal in tests | `crates/enrollment-cli/tests/cli_hygiene_tests.rs:107` | yes → must stay unchanged | ✔ (warnings on stderr) |
| Template lookup before reservation | `crates/daemon/src/dispatcher.rs:917`, reservation 8c after 8b | yes | ✔ |
| Presence has the logind session user name | `presence/worker.rs:493` | `state.user_name` | ✔ |
| `import_helper_args(uid)` pinned with `--uid` and `--yes` | `crates/gui/tests/import_privacy_tests.rs:61` (owner-approved) | yes → unchanged | ✔ |
| `PrivilegedAction::ImportTemplate { uid, embedding }` built in tests | `crates/gui/tests/responsiveness_tests.rs:299` | yes → unchanged | ✔ |
| CI distro jobs run `soos-enroll --mock enroll` into `/var/lib/soos/biometrics` | `tests/distro/*_test.sh` step 5 | yes | ✔ (drives F1) |
| Daemon unit allows AF_UNIX only, `ProtectHome=yes` | `packaging/soos-daemon.service:48,55` | yes; `getpwuid_r` needs no network family | ✔ |
| Setup harness `id -un` answers `alice` in the user half, `SUDO_USER=alice` for root | `tests/invariants/src/setup_contract.rs` `STUB_ID`, `STUB_SUDO` | yes | ✔ |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: an unprivileged user rewrites the account name in a template to
  match their own account. Excluded: the name is inside the AEAD payload (key is root-only);
  any change fails authentication and the store returns `CorruptFile`.
- Failure scenario considered: an account deleted and re-created with the **same name** and the
  same UID inherits the template. Not excluded by a name binding (caveat `G202-04`): there is
  no stable, visible account-lifetime marker (home inode hidden by `ProtectHome`, shadow field
  changes at each password change). Recorded as a residual with the documented procedure
  (`soos-enroll delete` before `userdel`) and the `list` warning. MINOR.
- Result: PASS with residual.

### Pillar 2 — PAM deadline & concurrency
- Failure scenario considered: a slow NSS backend (LDAP) blocks a Tokio worker during the
  account lookup. The spec runs it on the blocking pool under `ACCOUNT_LOOKUP_TIMEOUT_MS`
  (250 ms) and fails closed on timeout; the PAM module is untouched.
- Result: PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: lookup error treated as "no check". The spec maps every lookup
  failure to `NoAccount` → `Unavailable`. A test must cover the error path (see F3).
- Result: PASS (with F3).

### Pillar 4 — Dependencies
- No new crate: `nix` (`user` feature, already in the workspace), std `UnixDatagram` for the
  journal record. PASS.

### Pillar 5 — Data confidentiality
- Failure scenario considered: the audit record leaks an embedding or a score. The record type
  holds no embedding field; a test must assert that a template's values never appear. PASS.

### Pillar 6 — Test integrity
- Failure scenario considered: binding requires changes to existing tests (synthetic UIDs in
  enrollment-cli tests, `TemplateMetadata` literals, pinned import argv, distro `--mock` flow).
  The spec avoids every one: library constructors keep `require_account = false`, metadata and
  argv stay unchanged, mock templates stay accepted by `--mock verify`.
- The setup harness needs a second fake account (`bob`) in its `id`/`getent` stubs: fixture
  extension only, no assertion changes. MINOR, to be listed in the walkthrough.
- Result: PASS.

## 4. Findings

- **[MINOR] F1** — #524 recommends clap `requires_all = ["biometrics_dir", "key_file"]` on
  `--mock` plus a refusal of the default paths. That would break the required CI jobs
  (`package-deploy`, `distro-deploy`) whose existing scripts run `soos-enroll --mock enroll`
  against the store of a disposable container (an existing test contract). The spec's
  alternative (reserved mock model id refused by the daemon, no replacement of a real
  template) removes the impact (lost real template, synthetic template accepted by PAM)
  without changing those tests. Required plan change: record the rationale in the ADR and the
  PR body.
- **[MINOR] F2** — `tests/physical/multi_user_test.sh` defaults to synthetic UIDs 10001/10002.
  In mock mode the spec keeps them working (account not required); in hardware mode
  `soos-enroll` now refuses a UID without an account. The script is a manual test and must not
  be edited here: raise it as an owner question.
- **[MINOR] F3** — the dispatcher contract must cover the three refusal inputs (mismatch,
  `Ok(None)`, `Err`) and prove that an unbound template never calls the lookup.
- **[MINOR] F4** — the GUI replacement confirmation relies on the listed profiles; the Polkit
  path always passes `--yes` (owner-pinned argv), so a template created after the last refresh
  could still be replaced without the GUI prompt. Accept as residual (the import is audited);
  document it.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
