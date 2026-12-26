# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `test/umask-independent-fixtures`
- **Base (merge-base)**: `58ce053b`
- **Reviewed-Diff-Fingerprint**: `70164860bab88a402e47b161c6711414ddd164be51e42134e931e2d83e1ee48b`
- **Audited Files**: `AI/walkthroughs/490_umask_independent_fixtures.md`; `crates/biometric-store/tests/{crud,encryption,metadata}_tests.rs`; `crates/enrollment-cli/tests/{debug_vision,import}_tests.rs`; `crates/remote/tests/common/{camera,harness,passkey,ring}.rs`; `crates/remote/tests/it/{alerts_server,android_app,android_push,battery_server,config,credentials,enroll,lock_screen_reresolve,offline_server,passkey_visibility_server,passkey_watch,push_receipt,push_server,push,server,tap_notice}_tests.rs`

## 1. Executive Summary

Second review. The first one (fingerprint `f14b4b66…`) approved the change with four MINOR findings and one SUGGESTION. All five are resolved, and I found no new defect in the code. One MINOR finding remains: the walkthrough states test results that no complete log supports yet for this version.

Both main claims still hold: no assertion changed, and no production code of the three crates creates a file or directory with a umask-dependent mode and then refuses it.

Not checked:

- No build or test was run. For this version nothing shows yet that it compiles or passes: `after002.log` was incomplete when read, and `after022.log` belongs to the previous version (`0700` helper).
- There is no log of the unchanged tests under `umask 022`. That they passed is supported only by the green CI run of `58ce053b` on `main`.
- `cargo fmt`, `clippy` and the workspace gate.
- Other crates under `umask 002`.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- 25 test files touched. The grep for removed or changed checks returns one line, an import in `server_tests.rs`: not an assertion.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): none. Inline test modules: none touched.
- `tempdir()` / `TempDir::new()` to `tempdir_0755()`: under `umask 022` the mode is the one these fixtures already had, so CI tests the same conditions as before.
- `encryption_tests`, `metadata_tests`, `import_tests`: the store creates its own directory (`0700`). An existing `0755` directory stays covered by `crud_tests` and `directory_validation_tests.rs:82`.
- `config_tests`, `android_app_tests`: configuration files written with an explicit `0644`, the mode `umask 022` gave. Same bytes.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Can `0755` be refused where `0700` was not? `validate_store_dir`, `open_pinned_report_dir`, `check_parent_dir` and `check_config_dir` test `0o022` only. The checks that need `0o077` on a directory (ring restore file, `XDG_RUNTIME_DIR`) use separate directories set to `0700` by their fixtures: PASS.
- `tempfile` 3.27.0 passes the mode to `mkdir`, so the result is `0755` under `002` and `022` (and `0700` under `077`, also accepted): PASS.
- No reference to the old helper name is left in the three crates; every file that calls the new one defines or imports it: PASS (by reading).
- Production code that creates then refuses: unchanged since the first review, which read every creation site of the three crates and of `soos-companion-state`: PASS.

### PAM Concurrency & Deadlines

Not applicable: no PAM code.

### Panic Safety & Fail-Closed

Not applicable: no production code. The refusals of group-writable directories are unchanged.

### Test Integrity & Anti-Weakening

- First finding 1 (lost `0755` acceptance): the stores and the `debug-vision` report are again exercised in a `0755` directory, so tightening a check to `0o077` would fail tests: RESOLVED.
- Refusal tests that `umask 002` satisfied through the directory mode alone (symlink output, existing report, lock file) reach the intended check: PASS.
- Explicit refusal tests for group-writable directories are untouched: PASS.

### Memory, Bounds & Secrets

Not applicable to production code. A `0755` temp directory holds only synthetic keys and passkeys, in files that stay `0600`, as in CI today.

### Supply Chain & Automation

Not applicable: no manifest, script or workflow change.

### English-Only Policy

PASS.

### Walkthrough accuracy

- Finding 2 (dangling "Walkthrough 488"): now names the branch, which does cover `soos-invariants`: RESOLVED.
- Finding 3: `lock_screen_reresolve_tests.rs:298` uses the helper, and the sentence is limited to the passkey, push and offline stores. Every remaining plain `tempdir()` in the `soos-remote` tests was checked: none holds one of these stores without an explicit mode. Leaving `alerts_tests.rs:1374` is right: `read_ack_file` and `write_ack_file` do not check the directory: RESOLVED.
- Finding 4 (suites or tests) and the suggestion (tap notice store): reworded correctly: RESOLVED.
- Failure counts (5 + 6 + 79 = 90) match `before002.log`: PASS.
- Section 4, test results: FINDING 1.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/walkthroughs/490_umask_independent_fixtures.md`, section 4 — It says that the three crates pass under `umask 002` and `umask 022`. The complete logs that showed this are of the previous version. Required before the commit: both runs finish on this version with only `test_camera_device_path_uses_stable_by_id` failing. If so, the text is right as it stands; if not, fix the cause and review again.

## 5. Final Verdict

**VERDICT: APPROVED**
