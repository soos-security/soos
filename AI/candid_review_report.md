# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/enrollment-account-binding`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `9105e22c188b42354d812e5adb7557b957cccba64c504263ef3f9e00e5a0ef14`
- **Review round**: 1 (security review batch 11, GitHub #488: #499, #547, #524, #500, #551, #620)
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_enrollment_account_binding.md, AI/walkthroughs/265_enrollment_account_binding.md, Docs/BIOMETRIC_STORE_CRATE.md, Docs/DAEMON.md, Docs/DISTRIBUTION_DEPLOYMENT.md, Docs/ENROLLMENT_CLI.md, Docs/GUI_APPLICATION.md, Docs/PACKAGING_AND_PROVISIONING.md, Docs/assets/MANIFEST.toml, Docs/assets/screenshots/gui-guided-enrollment.png, crates/biometric-store/src/lib.rs, crates/biometric-store/src/store.rs, crates/biometric-store/src/template.rs, crates/biometric-store/tests/account_binding_tests.rs, crates/daemon/src/account_binding.rs, crates/daemon/src/dispatcher.rs, crates/daemon/src/lib.rs, crates/daemon/src/presence/worker.rs, crates/daemon/tests/presence_account_binding_tests.rs, crates/daemon/tests/template_account_binding_tests.rs, crates/enrollment-cli/src/audit.rs, crates/enrollment-cli/src/error.rs, crates/enrollment-cli/src/lib.rs, crates/enrollment-cli/src/main.rs, crates/enrollment-cli/src/service.rs, crates/enrollment-cli/tests/account_binding_tests.rs, crates/enrollment-cli/tests/mock_template_isolation_tests.rs, crates/enrollment-cli/tests/template_audit_tests.rs, crates/gui/src/app.rs, crates/gui/src/app/capture.rs, crates/gui/src/enrollment_target.rs, crates/gui/src/lib.rs, crates/gui/src/state.rs, crates/gui/src/store_mode.rs, crates/gui/tests/enrollment_target_tests.rs, scripts/setup.sh, tests/invariants/src/setup_contract.rs

## 1. Executive Summary

The branch binds templates to the account name (inside the AEAD-authenticated CBOR payload),
checks the binding in the daemon request path and in the presence worker, refuses enrollment of
a UID without an account, flags orphaned and unbound templates in `soos-enroll list`, makes the
GUI username the only enrollment target input, tags `--mock` templates with a reserved model id,
emits a value-free journal record per template write, refuses a `--dev-store` overlapping the
system store, and gates setup enrollment of another account behind `--enroll-other-user`.

Five of the six findings are fixed with tests that fail without the fix. The #551 (GUI-06) fix
is bypassable: a `--dev-store` path with a `..` component after a non-existent component passes
the overlap check, and the recursive directory creation then resolves it into the system
directory, where the GUI creates or opens the system master key. This was reproduced with a
throwaway probe test (removed afterwards). One MAJOR finding, so the verdict is
CHANGES_REQUESTED.

Local runs with the lane build environment: `cargo test -p soos-biometric-store -p
soos-enrollment-cli -p soos-gui` green, `cargo test -p soos-daemon --test
template_account_binding_tests --test presence_account_binding_tests` green (7 + 2), `cargo test
-p soos-invariants setup_contract` green (37), `cargo clippy` on the four crates with
`-D warnings` clean, `cargo fmt --check` clean.

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:

- Test files touched: `crates/biometric-store/tests/account_binding_tests.rs` (new),
  `crates/daemon/tests/presence_account_binding_tests.rs` (new),
  `crates/daemon/tests/template_account_binding_tests.rs` (new),
  `crates/enrollment-cli/tests/account_binding_tests.rs` (new),
  `crates/enrollment-cli/tests/mock_template_isolation_tests.rs` (new),
  `crates/enrollment-cli/tests/template_audit_tests.rs` (new),
  `crates/gui/tests/enrollment_target_tests.rs` (new), `tests/invariants/src/setup_contract.rs`
  (modified).
- Removed or changed assertions (`^-` lines with `assert`, `#[test]`, `proptest!`,
  `should_panic`): none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: one setup-only line in `crates/biometric-store/src/template.rs`
  `metadata_tests` (`account: None,` added to a `TemplateWire` literal, required by the new
  field; no assertion touched).
- `tests/invariants/src/setup_contract.rs`: additive only (a `bob` entry in the `id` and
  `getent` stubs, two new SETA-02 tests). No existing assertion changed.

No test was weakened. The batch-3 default-migration exception is not used by this branch.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Daemon (#499): the account check runs on `Ok(Some(template))` before the attempt reservation
  and the camera; `Mismatch`, `NoAccount`, a lookup error, a timeout and a failed task all give
  `Unavailable`. An unbound legacy template keeps its behaviour, which is the documented
  residual (ADR 2026-11-20 item 3). The regression named by the finding (template for `alice`,
  UID resolving to `bob`) is `test_bsto01_template_of_another_account_is_unavailable`. PASS.
- Presence (#499): a recorded name differing from the logind session owner drops the session
  before `check_account`. Tested (no unlock, no wake, no inference, no attempt). PASS.
- Caveat `G202-04`: no home-inode or shadow last-change marker is used; the same-name same-UID
  re-creation residual is written in the ADR, `Docs/BIOMETRIC_STORE_CRATE.md` and the
  walkthrough, with the `delete` before `userdel` procedure. PASS.
- Backward compatibility: `account` is `skip_serializing_if = None` and `serde(default)`; the
  existing `TemplateWire` has no `deny_unknown_fields`, so an older binary still reads a bound
  template. `TemplateAccount::from_cbor` skips the embedding through serde without storing it.
  PASS.
- CLI (#524): mock templates use `soos_mock_embedding`; the production daemon is wired with
  `with_expected_embedding_model` (`crates/daemon/src/main.rs`), so such a template is
  `Foreign`. A mock enroll refuses to replace a non-mock template even with `--yes`. The
  check-then-write window is a root-only race; accepted. PASS.
- GUI (#547): the UID is resolved from the name at Save time (cache bypassed), root is never an
  implicit default, a listed template is replaced only on a second explicit click. The Polkit
  path relying on the listed profiles is documented. PASS, with MINOR item 2 below.
- GUI (#551): **FINDING** (item 1).
- Setup (#620): `enroll_other_user_refused` compares the target with `id -un` (user half) or the
  invoking user (root start and `--system-phase`), is evaluated in both the plan and the run,
  and `--enroll-other-user` is forwarded to the system phase. A root start without an invoking
  user is refused unless the option is given (fail-safe). PASS.
- Audit (#500): one record per successful enroll, import and delete (delete only when a file was
  removed), and for the GUI direct system-store write; value-free; journal fields escaped onto
  one line. Root suppression stays an accepted residual with a written rationale. PASS.

### PAM Concurrency & Deadlines

`crates/pam` is not touched. The daemon lookup is bounded by 250 ms on the blocking pool. The
abandoned blocking task outlives the timeout when NSS hangs (MINOR item 3). PASS for PAM.

### Panic Safety & Fail-Closed

No new `unwrap`/`expect`/`panic!`/indexing in production paths of the daemon, store, CLI or GUI
(the GUI `to_str().unwrap_or(...)` is a non-panicking fallback). No error reaches `Allow` or
`PAM_SUCCESS`: every account-binding failure answers `Unavailable`. PASS.

### Test Integrity & Anti-Weakening

Section 2. The new tests would fail against plausible wrong implementations (binding ignored,
lookup error treated as match, mock id not applied, record emitted on a refused write, default
target root). The GUI-06 test set misses the `missing/../system` alias (item 1). FINDING via
item 1.

### Memory, Bounds & Secrets

Account names are bounded (256 bytes) and validated; templates stay size-bounded before
decryption; the audit record has no field able to hold an embedding or score; `list` warnings
never print the recorded name; `Debug` of the template prints the account name, not the
embedding. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. The `scripts/setup.sh` change is a local
argument and comparison; no new download or privilege. PASS.

### English-Only Policy

All added code, comments, docs and test text are English. No owner-host material and no private
review material in the diff; findings are referred to by public issue numbers and IDs only.
PASS.

## 4. Detailed Findings & Action Items

1. **[MAJOR]** `crates/gui/src/store_mode.rs:184` — `resolve_path` returns the raw, unresolved
   path as soon as the walk reaches a prefix whose `file_name()` is `None` (a prefix ending in
   `..`) while no shorter prefix could be canonicalized. A `--dev-store` such as
   `<tmp>/missing/../var/lib/soos` therefore passes `refuse_system_overlap` (component-wise
   `starts_with` fails on the raw path and `same_directory` fails because `metadata` returns
   `ENOENT`); `create_private_dir` (recursive `DirBuilder`) then creates `missing` and the path
   resolves into the system directory, where `MasterKey::load_or_create` creates or opens the
   system key and the GUI writes into the system template directory while showing the
   "NOT used by PAM" banner. Reproduced with a temporary probe test against
   `resolve_gui_store` (system dir `<tmp>/var/lib/soos`, candidate
   `<tmp>/missing/../var/lib/soos`): not refused, `master.key` created in the system directory.
   This defeats the #551 (GUI-06) fix for the very aliases the finding names.
   Required correction: refuse (or lexically normalize before any filesystem access) a
   `--dev-store` containing `.` or `..` components, and re-check the overlap by device and inode
   on the now-existing directory after `create_private_dir` and before opening the key; add a
   regression test with a `..` after a non-existent component (and assert no key is created in
   the system directory). Never weaken the existing GUI-06 tests.
2. **[MINOR]** `crates/gui/src/app.rs:1708` — the GUI direct system-store path binds the name
   typed and resolved with `getpwnam_r`, while the daemon compares with `getpwuid_r(uid)` (and
   the Polkit import path binds `getpwuid_r`). For a UID shared by two account names (an alias
   on the same UID, or a duplicated passwd entry) the template is recorded under the alias and
   then always refused (`Mismatch`). Fail-closed, but inconsistent between the two GUI save
   paths. Suggest binding the `getpwuid_r` name of the resolved UID (or refusing when it differs
   from the typed name).
3. **[MINOR]** `crates/daemon/src/account_binding.rs:46` — on a hung NSS backend the
   `spawn_blocking` task keeps running after the 250 ms timeout; each request with a bound
   template then parks one more blocking-pool thread, and this happens before the attempt
   reservation, so the per-UID quota does not throttle it. Suggest a single-flight or a small
   cap on in-flight lookups (refuse with `Unavailable` when the cap is reached).
4. **[SUGGESTION]** Document in `Docs/DAEMON.md` that the daemon unit runs with
   `PrivateNetwork=yes`, so an NSS module that needs the network (direct LDAP without a local
   cache daemon) makes every bound template answer `Unavailable`; a local caching daemon reached
   over `AF_UNIX` keeps working.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
