# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/remote-test-binaries`
- **Base (merge-base)**: `856f38ad` (third review: after the rebase onto #777 and the matrix repair `39f71aea`; earlier reports `d60aebb6` APPROVED on base `db22d690`, `dacb6f74` CHANGES_REQUESTED)
- **Reviewed-Diff-Fingerprint**: `e09a699188ec946fc35707a468c031a8b546689d18a44b3d48abf227226f9359`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/374_remote_test_binaries.md`,
  `Docs/DEVELOPMENT_WORKFLOW.md`, `.agents/skills/dev-workflow/references/project-facts.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/RING_CRATE.md`,
  `crates/remote/tests/common/mod.rs` (new), `crates/remote/tests/it/main.rs` (new), the 65 files renamed from
  `crates/remote/tests/<stem>.rs` to `crates/remote/tests/it/<stem>.rs`, `tests/invariants/src/crate_split_contract.rs`.

## 0. Rebase Re-Review (2026-12-12)

The branch was rebased onto `origin/main` after #777 (`soos-admission`, SPL15). Checked for rebase damage:

- `tests/invariants/src/crate_split_contract.rs`: the branch's `+`/`-` lines against `origin/main` are identical to
  the SPL16 hunk reviewed in `d60aebb6`; main's `test_spl15_admission_is_tokio_free` is present once; no duplicate or
  lost function. PASS.
- Every other file except `AI/VERIFICATION_MATRIX.md`: hunks identical to the previously reviewed diff. PASS.
- `dfab9ccc` (`.agents/skills/dev-workflow/references/project-facts.md`): business crate count 25 → 26, which matches
  the 26 entries of `test_business_crates_forbid_unsafe_code`. PASS.
- `AI/VERIFICATION_MATRIX.md` (repaired in `39f71aea`, which touches only this file): every SPL id SPL1–SPL19
  appears exactly once; against `origin/main` the diff is 42 rows: the 38 re-pointed rows (identical to the diff
  reviewed in `d60aebb6`) plus SPL6, SPL9, SPL10 and SPL16. SPL6/SPL9/SPL10 keep main's text including the PR 5
  (#777) notes, with only the PR 7 note appended and PR 7 added to the status; SPL16 is the branch's row. PASS.
- The untracked `crate_split_contract.rs.orig` backup is gone; the frozen patch holds only tracked branch changes.
  PASS.

## 1. Executive Summary

PR 7 of the GitHub #671 split plan (spec `AI/architect_spec_split_remote_daemon.md` section 4, owner answer Q1):
65 of the 68 `soos-remote` integration test files become modules of one `tests/it` target; `process_guard_tests`,
`log_filter_tests` and `ring_server_tests` stay separate binaries, exactly the spec's closed allow-list. The shared
helpers of `tests/common/` are compiled once through `tests/common/mod.rs`. New invariants SPL16 pin the layout.
No production code, manifest, feature or `Cargo.lock` change.

The move is test-neutral: every moved file is byte-identical to its original once the helper-include lines
(`#[path = "common/<x>.rs"] mod <x>;` → `use crate::common::<x>;`) and blank lines are ignored (checked
mechanically for all 65 files). No assertion, test body, attribute or `#[ignore]` changed; the test-attribute count
over `crates/remote/tests` is identical before and after. The move is clean, and the rebase damage found in the previous review (duplicated SPL rows) is repaired. No CRITICAL or MAJOR finding; MINOR/SUGGESTION items only.

## 2. Test Changes (mechanical listing)

- `git diff -M --summary origin/main...HEAD`: 29 files are 100 % renames, 36 are 97–99 % renames; the only changed
  lines across all 65 (aggregated with `sort | uniq -c`) are 101 removed `#[path = "common/<x>.rs"]` + `mod <x>;`
  pairs, 82 added `use crate::common::<x>;` lines, and 19 removed blank lines. The 19 dropped includes were helper
  modules a file never used itself (they supplied siblings to other helpers, now provided by `common`).
- Body identity: for each of the 65 files, `origin/main:<stem>.rs` and `HEAD:it/<stem>.rs` with `#[path`,
  `mod x;`, `use crate::common` and blank lines filtered out hash identically (sha1, no difference).
- Count: `#[test]` / `#[tokio::test]` / `proptest!` / `#[ignore]` occurrences under `crates/remote/tests`: 750 on
  `origin/main`, 750 on `HEAD`. `it/main.rs` declares 65 suites + `common`; `tests/it/` holds exactly 65 suite files.
- Frozen patch greps: removed `assert`/`#[test]` lines are the delete side of the full-file renames (the patch is
  produced without rename detection) and are matched by identical added lines; the two `tolerance` hits (lines 29571
  and 36220 of the patch) are pre-existing helper/comment text of moved files; no new `#[ignore]`, `#[cfg(any())]`
  or `should_panic`; no inline `mod tests` change.
- Helper files `tests/common/*.rs` are unchanged; the three separate suites are unchanged.
- New tests: `test_spl16_test_binaries_match_the_allow_list` and `test_spl16_layout_check_catches_planted_departures`
  (an undeclared suite, a new top-level binary, a second directory target, a private `#[path]` copy, an undeclared
  helper, a declared suite without its file, a `[[test]]` table are each detected on in-memory fixtures).

No test was weakened. No Contract Migration is needed.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Cargo target discovery: `tests/it/main.rs` is auto-discovered as target `it`; `tests/it/*.rs` are not targets;
  no `[[test]]`/`autotests` in `crates/remote/Cargo.toml` (unchanged, and SPL16 pins it). PASS.
- Module path breakage: scanned the moved files for `include_str!`/`include_bytes!`/`file!()`/relative `"tests/…"`
  paths and crate-only inner attributes; none (only `#![allow]` and an inner `#![proptest_config]` inside a
  `proptest!` block, both valid in a module). PASS.
- Helper siblings: helpers refer to each other as `super::<x>`, which `common/mod.rs` provides, and the separate
  suites keep their own `#[path]` includes. `dead_code` is allowed in each helper as before. PASS.
- Proptest regression files: none exist for moved suites (only the stale pre-existing
  `http_tests.proptest-regressions`); new ones would land next to `tests/it/<stem>.rs`. PASS.
- Matrix: residue after normalizing `tests/it/` → `tests/` and the italic annotation is only SPL6, SPL9, SPL10,
  SPL16 text; criterion text of the 38 re-pointed rows is unchanged; no remaining `crates/remote/tests/<moved>.rs`
  citation in the matrix, scripts or CI. PASS (see MINOR 2 for stale comments).

### PAM Concurrency & Deadlines
- No file under `crates/pam` touched. N/A — PASS.

### Panic Safety & Fail-Closed
- Test-only and documentation change; no production path. `common/mod.rs` restates the lint allow-list the helpers
  inherited from each including suite, with a `reason`. PASS.

### Test Integrity & Anti-Weakening
- Process-global state in the 65 merged suites (now one process, run concurrently): scanned for
  `std::env::set_var`/`remove_var`, `set_current_dir`, `set_global_default`/`.init()`/`try_init`, `setrlimit`,
  `prctl`, signal handlers, `umask`, `set*uid`, process-wide `static` `OnceLock`/`LazyLock`/`Mutex`/atomics,
  `lazy_static`, `std::process::exit`: none. Every log-capture test installs a thread-scoped subscriber with
  `tracing::subscriber::set_default` (alerts_server, auth_server, battery_server, camera_server, direct_biometric,
  lost_mode_server, passkey_visibility_server, push_server, remote_reach, server, common/ring). The one
  `thread_local!` (`server_tests.rs:480`) is per-thread by construction. `phone_command_tests` spawns the
  `soos-remote` binary with per-child `.env(...)` only. Fixed `/run/user/1000` and `/tmp/...` strings are parse
  inputs, never touched on disk. PASS.
- Separation correctness: `process_guard_tests` (lowers `RLIMIT_CORE`, clears dumpable), `log_filter_tests`
  (`RUST_LOG`) and `ring_server_tests` (wall-clock `RingSupervisor`) are the suites with process-global or timing
  coupling; the moved ring/intruder suites drive `RingSupervisor::spawn_with_clock` with a `ManualClock`
  (`common/ring.rs:310-319`), so they are not wall-clock bound. PASS.
- SPL16 can fail against a plausible wrong layout (planted-departure fixture). PASS with MINOR 3.

### Memory, Bounds & Secrets
- No production code, no new logging, no secret material. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- All new text (module docs, invariants, ADR, walkthrough, matrix annotations) is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/VERIFICATION_MATRIX.md` SPL6 and SPL9 status cells — missing comma in "… walkthrough 366) PR 5
  (`soos-admission` …" after the merge. Cosmetic.
- **[MINOR]** `AI/DECISIONS.md:254`, `AI/walkthroughs/374_remote_test_binaries.md:4` — both record the branch as
  `chore/remote-test-binaries-slice`; the reviewed branch is `chore/remote-test-binaries`. Correct the name.
- **[MINOR]** Stale prose paths to moved files in comments: `tests/invariants/src/readme_contract.rs:677`,
  `tests/invariants/src/setup_user_phase_contract.rs:1729`, `tests/invariants/src/setup_deps_contract.rs:2102`
  (`crates/remote/tests/setup_render_tests.rs`), `tests/invariants/src/remote_config_path_pinning_contract.rs:16`
  (`phone_command_tests.rs`), `tests/invariants/src/remote_tailnet_identity_contract.rs:15`
  (`tailnet_caller_tests.rs`); the "Include with `#[path = …]`" module docs of `crates/remote/tests/common/*.rs`
  (e.g. `battery.rs:8`, `harness.rs:8`) now describe only the separate-binary usage. Doc-only; re-point in a
  follow-up.
- **[MINOR]** `tests/invariants/src/crate_split_contract.rs:984` — `file_module_declarations` ignores attributes,
  so `#[cfg(any())] mod foo_tests;` (or any cfg that is false in CI) in `tests/it/main.rs` would satisfy SPL16 while
  silently compiling the suite out; and the `contains("#[path = \"../common/mod.rs\"]\nmod common;")` check at
  line 1072 is newline-exact. Suggest rejecting any attribute other than that `#[path]` on `mod` lines of
  `it/main.rs`, with a planted case. The current `main.rs` carries no such attribute.
- **[SUGGESTION]** The 703 tests now share one process; the log-capture tests rely on thread-scoped dispatchers,
  whose callsite-interest cache is process-wide. Before merge, run `cargo test -p soos-remote --test it` a few
  times to surface any cross-suite flake; per spec section 6 a flaky suite returns to its own binary.

## 5. Final Verdict

**VERDICT: APPROVED**
