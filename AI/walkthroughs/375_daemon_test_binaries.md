# Walkthrough 375 — Consolidation of the `soos-daemon` Integration Test Binaries (PR 6 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 6 of the sequence in spec section 6 — **Branch**:
  `chore/daemon-test-binaries`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4 (test-binary consolidation) and 6
- **ADRs**: 2026-12-10 "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation" item (3) and owner
  answer Q1; 2026-12-12 "Daemon Test-Binary Allow-List" (the decisions of this PR)
- **Matrix criteria**: SPL16 verified for the daemon half; SPL6, SPL9, SPL10 annotated for PR 6

## 1. Context

Every file of `crates/daemon/tests/*.rs` was its own test binary, and each one linked the daemon library with
its whole dependency graph (tokio, `zbus`, ONNX Runtime, the camera stack, both stores). Owner answer Q1 handles
integration-test volume by consolidation instead of by the split threshold: one `tests/it` target per crate,
plus separate binaries only for suites that hold process-global state or that scripts and docs name as `--test`
targets. PR 5 (`soos-admission`) has merged, so no suite that moved there is consolidated twice.

## 2. What changed

- 104 suites moved with `git mv` from `crates/daemon/tests/<stem>.rs` to `crates/daemon/tests/it/<stem>.rs`.
  `tests/it/main.rs` declares them as `mod <stem>;` and includes the shared helpers once with
  `#[macro_use] #[path = "../common/mod.rs"] mod common;` (`#[macro_use]` keeps `test_clock!` in textual scope
  for the 15 suites that call it).
- Inside the moved files, two mechanical line kinds changed and nothing else:
  - `mod common;` became `use crate::common;` in the 22 suites that use the helpers;
  - `include_str!("../src/<file>.rs")` became `include_str!("../../src/<file>.rs")` in 7 calls of 4 suites
    (`daemon_followups_tests`, `graceful_shutdown_tests`, `shutdown_exit_bound_tests`,
    `template_model_binding_tests`): the same source files, one directory deeper.
  Five suites also had a doc comment naming another suite's path, re-pointed to `tests/it/`.
- 20 suites stay their own binaries (section 3). `tests/common/mod.rs` stays where it is: the two log-capture
  suites kept apart still declare `mod common;`.
- Path references re-pointed: 66 evidence paths in `AI/VERIFICATION_MATRIX.md`, `Docs/` pages (`DAEMON.md`,
  `ENROLLMENT_CLI.md`, `IPC_PROTOCOL.md`, `PACKAGING_AND_PROVISIONING.md`, `PROXIMITY_CRATE.md`, `VISION_CRATE.md`),
  `AI/MOCK_STRATEGY.md`, code comments in `crates/daemon/src/logging.rs`, `crates/vision/src/pipeline.rs` and
  `crates/daemon/tests/common/mod.rs`, and two invariants (`pam_response_expiry_contract` reads
  `crates/daemon/tests/it/wire_discriminator_tests.rs`; a doc comment of `lib.rs`). Historical specs, contracts and
  walkthroughs keep the paths they had when written.
- `Docs/DAEMON.md` gains section 9 "Integration Test Binaries" with the allow-list and the reason of each entry.

## 3. Allow-list (ADR 2026-12-12 "Daemon Test-Binary Allow-List")

The spec listed eight separate binaries. A scan of every suite for process-global state (environment, working
directory, global `tracing` subscriber, panic hook, signals, `setrlimit`/`prctl`, `mlockall`, process-wide
statics of the library, and the suites' own "kept in its own test binary" notes) added twelve:

| Suite | Tests | Reason |
|---|---|---|
| `core_dump_protection_tests` (spec) | 2 | `RLIMIT_CORE`, dumpable flag |
| `hardening_tests` (spec) | 5 | `mlockall`/`munlockall` of the process |
| `swap_protection_tests` (spec) | 6 | same |
| `status_memory_locked_tests` (spec) | 3 | same |
| `presence_account_tests` (spec) | 62 | spec allow-list; moves with PR 10 |
| `pad_nonface_pipeline_real_model_tests` (spec) | 1 | `--test` target of `tests/docker/system_onnxruntime_test.sh` |
| `system_onnxruntime_startup_tests` (spec) | 1 | same |
| `pcx_wire_routing_tests` (spec) | 1 | `--test` target of `Docs/DEVELOPMENT_WORKFLOW.md` |
| `panic_hook_tests` | 1 | installs and removes the process panic hook |
| `panic_hook_build_policy_tests` | 3 | same |
| `pad_evidence_tests` | 6 | global `tracing` subscriber (`try_init`) |
| `pipeline_integration_tests` | 17 | same |
| `presence_logging_tests` | 9 | thread-local log capture; documented as needing a process where every test installs a subscriber |
| `presence_period_logging_tests` | 1 | same (its module doc says so) |
| `account_lookup_cap_tests` | 1 | fills the process-wide `ACCOUNT_LOOKUPS_IN_FLIGHT` cap; its module doc says it is its own binary for that reason |
| `template_account_binding_tests` | 7 | its `lookup_slow` helper holds one of the 4 `ACCOUNT_LOOKUPS_IN_FLIGHT` slots for about 650 ms; in a shared process concurrent lookups of other suites could hit the cap and fail closed (`NoAccount`) |
| `pad_wiring_tests` | 2 | ONNX Runtime sessions, documented as making timing-sensitive dispatcher tests flaky in one process |
| `pad_startup_validation_tests` | 7 | same |
| `pad_ensemble_wiring_tests` | 6 | same |
| `pad_v1se_real_model_tests` | 3 | same |

Statics declared inside a test file (`static FAST_LOOKUPS`, the `test_clock!` offsets, …) stay private to their
module, so they do not need a separate process. The 2026-12-12 notes about load-sensitive daemon tests
(`test_blocking_tasks_drain_is_bounded_by_budget`, `test_lks_pam_short_deadline_maps_to_not_recognized`,
`face_quality_gate_tests`, `graceful_shutdown_tests`, the backoff symlink test) were checked: all of them are in
`tests/it` and passed in the three runs below.

## 4. Test counts (SPL6, SPL16)

`--list --format terse` of every test binary before (at `856f38ad`) and after, each name prefixed with its file
stem before (the binary name) and with its module path after: the two sorted lists of **1,011** integration tests
are identical (same names, same per-suite counts). `tests/it` holds 867 of them (866 run, 1 ignored as before),
the 20 separate binaries 144. Library and binary unit tests are untouched.

Runs on the agent machine (16 threads, 15 GiB):

| Run | Command | Result |
|---|---|---|
| 1 | `cargo test --locked -p soos-daemon --all-features` (every target) | 1,023 passed, 0 failed, 2 ignored |
| 2 | `cargo test --locked -p soos-daemon --all-features --test it` (before that suite left `tests/it`) | 873 passed, 0 failed, 1 ignored, 16.8 s |
| 3 | same | 873 passed, 0 failed, 1 ignored, 16.8 s |
| 4 | run 1 again after `template_account_binding_tests` returned to its own binary (review finding) | 1,023 passed, 0 failed, 2 ignored; `tests/it` 866 passed, 1 ignored; integration total 1,011 |

## 5. Build timings (SPL10)

`cargo test --no-run --locked -p soos-daemon --all-features`, dev profile, shared target directory, after
touching every `.rs` file of the worktree (so the daemon library, its workspace dependencies and every test target
rebuild), measured inside the build lock, two rounds alternating the two trees:

| Tree | Test binaries | Round 1 | Round 2 |
|---|---|---|---|
| `origin/main` (`856f38ad`) | 124 + 2 unit | 244 s (cold for that path) | 274 s |
| this branch | 21 + 2 unit | 89 s | 67 s |

Round 2 is the comparable one: about 4× faster, from 103 fewer links against the full daemon graph. The
`cargo build --timings` critical path of the workspace is not affected by this PR (no crate moves); the
owner-laptop figures of SPL10 remain to be recorded with the other split PRs.

## 6. TDD

- **Red**: `test_spl16_daemon_test_binaries_match_the_allow_list` fails on the old layout (124 top-level suites,
  no `tests/it/main.rs`); `test_spl16_layout_check_catches_planted_departures` plants each departure (undeclared
  suite, new top-level binary, second directory target, private `#[path]` helper copy, undeclared helper, declared
  suite without its file, `[[test]]` table) in a fixture and requires a report for each.
- **Green**: the moves of section 2.
- The layout checker is the one written for the `soos-remote` half (PR #778, merged first); this PR reuses its
  single copy of the helpers and adds the daemon allow-list and `test_spl16_daemon_test_binaries_match_the_allow_list`
  next to the `soos-remote` test.
- SPL15's check that the admission tests left the daemon now also covers `crates/daemon/tests/it/`.

## 7. Remaining

- SPL16 is complete: PR 7 (`soos-remote` test binaries, #778) is merged.
- PR 8–10 of the spec (`soos-companion-state`, `soos-password-alerts`, `soos-presence-core`).
- Owner-laptop SPL10 figures for every split PR.
