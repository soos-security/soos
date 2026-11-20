# Walkthrough 265 — Templates Bound to the Account, Explicit Enrollment Targets

- **Date**: 2026-11-20
- **Issue**: GitHub #488 (security review 2026-11-10, batch 11; tracking #477), findings #499
  `BSTO-01`, #547 `GUI-01`, #524 `ENRL-01`, #500 `BSTO-02`, #551 `GUI-06`, #620 `SETA-02`; no
  backlog id — **Branch**: `fix/enrollment-account-binding`
- **Matrix criteria**: EAB1–EAB11
- **ADR**: 2026-11-20 "Templates Bound to the Account Name; Explicit Enrollment Targets"
- **Spec / plan gate**: `AI/architect_spec_enrollment_account_binding.md`,
  `AI/plan_evaluator_report.md` (APPROVED)

## 1. Context & Objectives

Attack chain CH-LOCAL-06: a face bound to someone else's account authenticates as that
account, then reaches root through face `sudo`. The review found four ways to get there or to
damage the store:

- #499: templates were keyed by the numeric UID only, so an account created after an account
  deletion inherited the previous person's face when it reused the UID.
- #547: the GUI stored the template for a free-typed "Target UID" unrelated to the "Username"
  field, defaulting to the GUI's own UID (root in a root session), and replaced silently.
- #524 / #551: `soos-enroll --mock` and `soos-gui --mock --dev-store /var/lib/soos` could put a
  synthetic template under the production model id into the production store, replacing the
  real one.
- #500: template writes left no soos-specific record.
- #620: `setup.sh --user bob` captured whoever sat at the PC as `bob`.

## 2. Architect Design

- `soos-biometric-store`: `BiometricTemplate::account: Option<String>` inside the authenticated
  CBOR payload (serialized only when present, so legacy bytes are unchanged), `with_account`,
  `validate_account_name` (`MAX_ACCOUNT_NAME_LEN` = 256), `AccountBinding` +
  `classify_account_binding`, `TemplateAccount` + `BiometricStore::get_template_account`.
- `soos-daemon`: `account_binding` module (`AccountNameFn`, `system_account_name`,
  `check_template_account`, `ACCOUNT_LOOKUP_TIMEOUT_MS` = 250); dispatcher step 8b' between the
  model binding and the attempt reservation; presence compares the recorded name with the logind
  owner.
- `soos-enroll`: account bound at enroll/import, `AccountNotFound` in the production builders
  (`--mock` excepted), `list` account warnings, `MOCK_EMBEDDING_MODEL_ID` =
  `soos_mock_embedding`, `MockWouldReplaceTemplate`, `audit` module (journal native protocol).
- `soos-gui`: `enrollment_target` module (pure helpers), single username input, read-only
  resolution line, two-click replacement, `--dev-store` overlap refusal.
- `setup.sh`: `--enroll-other-user`.

## 3. Plan Evaluation

`VALIDATION_VERDICT: APPROVED` with four MINOR findings: F1 the #524 clap `requires_all` variant
would break the required CI distro jobs, replaced by the reserved mock model id; F2
`tests/physical/multi_user_test.sh` defaults to synthetic UIDs (owner question, script not
edited); F3 the dispatcher contract covers mismatch, missing account, lookup error and the
no-lookup path for unbound templates; F4 the GUI confirmation relies on the listed profiles
(accepted residual, documented).

## 4. Tester Contract

| Test | Criterion | Red evidence |
|---|---|---|
| `crates/biometric-store/tests/account_binding_tests.rs` (9 tests) | EAB1, EAB2 | E0432 unresolved `classify_account_binding`, `AccountBinding`, `TemplateAccount`, `MAX_ACCOUNT_NAME_LEN`; E0599 no `with_account`, `get_template_account`; E0609 no field `account` (exactly the specified API) |
| `crates/daemon/tests/template_account_binding_tests.rs` (7 tests) | EAB3 | unresolved module `soos_daemon::account_binding`, no `with_account_name_fn` |
| `crates/daemon/tests/presence_account_binding_tests.rs` (2 tests) | EAB4 | no `with_account` on `BiometricTemplate` |
| `crates/enrollment-cli/tests/account_binding_tests.rs` (7 tests) | EAB5, EAB6 | no `with_account_lookup`, `with_required_account`, `list_account_bindings`, `format_account_warnings`, `AccountNotFound` |
| `crates/enrollment-cli/tests/mock_template_isolation_tests.rs` (6 tests) | EAB7 | no `MOCK_EMBEDDING_MODEL_ID`, `with_mock_backends`, `MockWouldReplaceTemplate` |
| `crates/enrollment-cli/tests/template_audit_tests.rs` (7 tests) | EAB8 | unresolved module `soos_enrollment_cli::audit`, no `with_audit_sink` |
| `crates/gui/tests/enrollment_target_tests.rs` (9 tests) | EAB9, EAB10 | unresolved module `soos_gui::enrollment_target`, no `GuiStoreError::DevStoreOverlapsSystemStore` |
| `soos-invariants::setup_contract::test_seta02_*` (2 tests) | EAB11 | runtime: `the skip names the account` (the run enrolled `bob`), `a root start compares with the invoking user` |

Migrated existing tests: none. Fixture extension (no assertion changed): the setup harness
`STUB_ID` / `STUB_GETENT` stubs (`tests/invariants/src/setup_contract.rs`) gained a second
fake account `bob` (`id -u bob`, `getent passwd bob`) used only by the two new SETA-02 tests.

Generated asset: `Docs/assets/screenshots/gui-guided-enrollment.png` and
`Docs/assets/MANIFEST.toml` regenerated with `scripts/capture_readme_assets.sh` (the card now
shows "Account to enroll" and the read-only resolution line instead of the UID field); RAC1
compares against the regenerated file.

## 5. Auditor Constraints

| # | Constraint | Applies to | Verified by |
|---|---|---|---|
| A1 | No `unwrap`/`expect`/`panic!`/indexing in production code | every touched `src/` file | `cargo clippy --all-targets --all-features -D warnings` (workspace lints) |
| A2 | Every account lookup failure fails closed (`NoAccount` → `Unavailable`; `AccountNotFound` at enrollment) | `account_binding.rs`, `service.rs::account_for` | EAB3, EAB5 |
| A3 | The daemon lookup is bounded (blocking pool, 250 ms) and runs before the reservation and the camera | `dispatcher.rs` step 8b' | `test_bsto01_check_template_account_classifies_and_bounds_the_lookup` |
| A4 | No embedding, score, frame or key in logs or in the audit record; the daemon warning carries the UID only; `list` warnings name UIDs, never recorded names | `audit.rs`, `dispatcher.rs`, `format_account_warnings` | EAB6, EAB8 (`!first.contains("0.123")`) |
| A5 | Audit fields stay on one line (control characters replaced) and sending never fails or undoes the write | `audit.rs::single_line`, `emit` | `test_bsto02_record_format_and_escaping`, `test_bsto02_missing_socket_is_ignored` |
| A6 | The account name is authenticated (inside the AEAD plaintext) and validated at write and read | `template.rs` | EAB1 |
| A7 | `--dev-store` is refused before any directory is created or key opened; aliases (`.`, `..`, symlinks, bind mounts) are resolved, including a `..` after a missing component, and the check runs again on the created directory before the key is opened | `store_mode.rs::refuse_system_overlap`, `resolve_path` | EAB10 |
| A8 | Root is never an implicit GUI target | `enrollment_target.rs::default_enrollment_username` | EAB9 |
| A9 | `#![forbid(unsafe_code)]` kept; no new dependency | business crates | `test_business_crates_forbid_unsafe_code`, `Cargo.lock` unchanged |
| A10 | `setup.sh` stays strict bash without `eval`; the new option is documented in `--help` | `scripts/setup.sh` | `test_set_s1_*`, `test_set_help_documents_every_parsed_option` |

Clearance: CLEARED.

## 6. Implementation

- `crates/biometric-store/src/{template,store,lib}.rs`: account field, validation, binding rule,
  `get_template_account`.
- `crates/daemon/src/account_binding.rs` (new), `dispatcher.rs` (step 8b', default
  `system_account_name`, `with_account_name_fn`), `presence/worker.rs` (`select`).
- `crates/enrollment-cli/src/audit.rs` (new), `service.rs` (binding, mock rules, audit,
  `list_account_bindings`, builders reshaped so both camera paths share one production tail;
  `build_real_pipeline` helper), `error.rs` (`AccountNotFound`, `MockWouldReplaceTemplate`),
  `main.rs` (`list` warnings on stderr, `--mock` notice).
- `crates/gui/src/enrollment_target.rs` (new), `state.rs`, `app.rs` (card, `save_enrollment`,
  audit of the direct system-store write), `app/capture.rs`, `store_mode.rs`.
- `scripts/setup.sh`: `--enroll-other-user`, `session_user`, `enroll_other_user_refused`, plan
  and run skip lines, option forwarded to `--system-phase`.
- Docs: `Docs/BIOMETRIC_STORE_CRATE.md` §3.7, `Docs/DAEMON.md` §3, `Docs/ENROLLMENT_CLI.md`
  (account binding, warnings, `userdel` procedure, audit record, `--mock`),
  `Docs/GUI_APPLICATION.md` §1b, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`.

Findings disposition:

| Finding | Disposition |
|---|---|
| #499 BSTO-01 | Fixed: binding, daemon and presence check, enrollment refusal, `list` flags, `userdel` procedure. Residuals in the ADR: same-name same-UID re-creation (caveat `G202-04`: no usable account-lifetime marker), unbound legacy templates until re-enrolled. |
| #547 GUI-01 | Fixed. |
| #524 ENRL-01 | Fixed by the reserved mock model id and the no-replacement rule; the clap `requires_all` variant is not used (CI distro jobs, ADR item 5). |
| #500 BSTO-02 | Hardening delivered (value-free journal record per write); the root attacker stays an accepted residual (`AI/ARCHITECTURE.md` "Threat Actors Considered"); no off-host alert. |
| #551 GUI-06 | Fixed. |
| #620 SETA-02 | Fixed (`--enroll-other-user`). |

## 7. Candid Review

Pending: run by an independent reviewer on the committed branch
(`./scripts/candid_subagent.sh --prepare`); not part of this commit.

## 8. Verification Results

Build environment: dedicated `CARGO_TARGET_DIR`, `CARGO_BUILD_JOBS=3`, `--test-threads=4`.

```bash
cargo fmt --all -- --check
cargo clippy --locked -p soos-biometric-store -p soos-daemon -p soos-enrollment-cli -p soos-gui -p soos-invariants --all-targets --all-features -- -D warnings
cargo test --locked -p soos-biometric-store -p soos-daemon -p soos-enrollment-cli -p soos-gui -p soos-invariants --all-targets --all-features -- --test-threads=4
./scripts/candid_review.sh
```

All green at commit time (pass counts in the PR body).

## 9. Known Limitations / Follow-ups

- Same-name same-UID account re-creation still matches a bound template; unbound legacy
  templates are accepted until re-enrolled (both in the ADR; `soos-enroll list` flags the
  latter).
- The GUI replacement confirmation relies on the listed profiles; the Polkit import argv keeps
  `--yes` (owner-pinned).
- `tests/physical/multi_user_test.sh` defaults to synthetic UIDs 10001/10002: in hardware mode
  `soos-enroll` now refuses them (`AccountNotFound`); the script is not changed here (owner
  question).
- No off-host notification of a template change (#500 deeper fix) and no daemon start-up scan
  for orphaned templates.

## 10. Candid Review Round 1 Follow-up

The first independent review (CHANGES_REQUESTED) found one blocking gap and three minor points;
all are addressed on the branch.

- **MAJOR, #551 GUI-06 bypass.** `resolve_path` canonicalized the longest existing prefix and
  returned the raw path when a prefix ending in `..` was reached first, so
  `<dir>/missing/../var/lib/soos` passed the overlap check; the recursive `DirBuilder` then
  created `missing` and the key was created in the system directory. `resolve_path` now walks the
  components left to right, canonicalizing each existing prefix and applying `..` to the resolved
  prefix (canonical, or a directory that will be created as a real directory), which is the walk
  the kernel performs once the directories exist. `resolve_gui_store` also runs
  `refuse_system_overlap` again after `create_private_dir`, on the now-existing directory (device
  and inode included), before `MasterKey::load_or_create`. Regression test
  `enrollment_target_tests::test_gui06_parent_dir_after_a_missing_component_is_refused` (failed
  before the fix with the key created in the system directory); the existing GUI-06 tests are
  unchanged.
- **MINOR, alias names.** The direct save path bound the typed name while the daemon compares
  `getpwuid_r(uid)`; `require_primary_name` now refuses the Save when the typed name is not the
  primary name of its UID (or the UID has no name), in every store mode. Test
  `test_gui01_alias_of_an_account_is_refused_before_binding`.
- **MINOR, hung NSS lookups.** A lookup that outlives the 250 ms timeout keeps its blocking-pool
  thread. `MAX_ACCOUNT_LOOKUPS_IN_FLIGHT` (4) slots are now taken before a lookup starts and
  released only when the lookup returns; when every slot is taken the check answers `NoAccount`
  (`Unavailable`) without starting a lookup. Test
  `crates/daemon/tests/account_lookup_cap_tests.rs` (own binary, so the process-wide cap is not
  shared).
- **SUGGESTION.** `Docs/DAEMON.md` now states the cap and that, under `PrivateNetwork=yes`, an
  NSS backend that needs the network (no local caching daemon) answers no lookup, so every bound
  template is `Unavailable`.

No existing test was modified.

