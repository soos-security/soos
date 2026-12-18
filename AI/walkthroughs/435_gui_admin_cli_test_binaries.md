# Walkthrough 435 — Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries

- **Date**: 2026-12-18
- **Issue**: GitHub #671, the next step named by ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`,
  `soos-gui` and `soos-admin-cli`" items (3) and (4) — **Branch**: `chore/gui-admin-test-binaries`
- **ADR**: 2026-12-18 "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries" (the
  decisions of this change); pattern of ADR 2026-12-12 "Consolidation of the `soos-remote` Integration Test
  Binaries Into One `tests/it` Target" (walkthrough 374) and ADR 2026-12-12 "Daemon Test-Binary Allow-List"
  (walkthrough 375)
- **Matrix criteria**: SPL16 extended to both crates; SPL6, SPL9, SPL10 annotated

## 1. Context

The crate size assessment kept `soos-gui` and `soos-admin-cli` whole and named their real build cost: one test
binary per integration test file, each linking the whole crate graph (for `gui`: `eframe`, ONNX Runtime, the
camera stack and both stores). This change groups them as PR 6 and PR 7 did for `soos-daemon` and `soos-remote`:
one `tests/it` target per crate, plus separate binaries only for suites that hold process-global state or that a
script names as a `--test` target. No production code moves.

## 2. What changed

- `git mv` of 42 suites `crates/gui/tests/<stem>.rs` → `crates/gui/tests/it/<stem>.rs` and 40 suites
  `crates/admin-cli/tests/<stem>.rs` → `crates/admin-cli/tests/it/<stem>.rs`. Each `tests/it/main.rs` declares them
  as `mod <stem>;` and includes the shared helpers once with `#[path = "../common/mod.rs"] mod common;`. No
  `[[test]]` table: Cargo's automatic discovery finds `tests/it/main.rs`.
- Shared helpers, one copy per target:
  - `crates/gui/tests/common/mod.rs` keeps `wait_until`, declares `pub mod stamps;` and includes
    `build_support/bindir.rs` (the build-script `SOOS_BINDIR` validation that `program_path_tests` checks) as
    `common::bindir`; it gains `#![allow(dead_code)]` with its reason.
  - new `crates/admin-cli/tests/common/mod.rs` includes the PAM fixture stamps `crates/pam/tests/common/stamps.rs`
    once as `common::stamps`.
- Mechanical edits inside the moved files, and nothing else:
  - `mod common;` → `use crate::common;` (4 `gui` suites: `daemon_pause_lifetime_tests`, `feature_control_tests`,
    `layout_tests`, `onboarding_audit_tests`);
  - `#[path = "common/stamps.rs"] mod stamps;` → `use crate::common::stamps;` (`ipc_camera_tests`,
    `ipc_camera_failure_tests`, `ipc_preview_freshness_tests`), dropped in `gcv_review_tests`, which never used
    it (the unused import would fail clippy);
  - `#[path = "../build_support/bindir.rs"] mod bindir;` → `use crate::common::bindir;` (`program_path_tests`);
  - `#[path = "../../pam/tests/common/stamps.rs"] mod stamps;` → `use crate::common::stamps;` (7 `admin-cli`
    suites: `cli_deadline_json_tests`, `test_pam_tests`, `test_pam_acceptance_tests`,
    `test_pam_exit_deadline_tests`, `test_pam_freshness_tests`, `test_pam_request_id_tests`, `wire_tag_tests`);
  - `include_str!("../src/…")` / `include_str!("../Cargo.toml")` → one `../` more (25 calls in 10 `gui` suites)
    and `include_str!("../../../packaging/…")` → `"../../../../packaging/…"` (4 calls in `gdm_hardening_tests`,
    `gdm_shared_rule_tests`, `gdm_shared_status_tests`): the same files, one directory deeper. `cargo fmt`
    rewrapped the two longer tuple lines of `motion_tests` this produced.
- Guard: `test_spl16_gui_test_binaries_match_the_allow_list` and
  `test_spl16_admin_cli_test_binaries_match_the_allow_list` in `tests/invariants/src/crate_split_contract.rs`, with
  the closed lists `GUI_SEPARATE_TEST_BINARIES` and `ADMIN_CLI_SEPARATE_TEST_BINARIES`.
- Docs: `Docs/GUI_APPLICATION.md` section 4 describes the target and the allow-list, `Docs/DEVELOPMENT_WORKFLOW.md`
  section 11 shows the `--test it -- <stem>::` filter for the four consolidated crates, `AGENTS.md` "Crate
  Granularity" records that the grouping is done.

### Allow-list (separate binaries)

Every suite was read for process-global state: environment, working directory, signal handlers and masks,
`setrlimit`/`prctl`, `mlockall`, the panic hook, a global `tracing` subscriber, process-wide statics of the
library, executables written and run by the suite, and `--test` targets named by scripts or docs.

| Crate | Suite | Tests | Reason |
|---|---|---|---|
| `soos-gui` | `process_guard_tests` | 4 | lowers `RLIMIT_CORE` and clears the dumpable flag of its process |
| `soos-gui` | `camera_status_tests` | 10 | `soos_gui::logging::init` installs the process-global `tracing` subscriber (`try_init`); `test_logging_init_is_idempotent` asserts the first call does, which in a shared process would leak the subscriber to every suite and depend on test order (same reason as the daemon's `pad_evidence_tests`) |
| `soos-gui` | `readme_snapshots` | 9 | `readme-capture` harness with its own `tests/readme_capture/` helpers; `--test readme_snapshots` of `scripts/capture_readme_assets.sh`, pinned by `readme_assets_contract` |
| `soos-admin-cli` | `remote_serve_check_tests` | 10 | writes executable `tailscale` stubs and runs them; a child forked by another suite while a stub is open for writing would make its exec fail with `ETXTBSY` (its `SPAWN_LOCK` serializes only its own tests) |

Checked and consolidated: `ir_emitter_command_tests` (blocks signals on its own test thread only and checks the
mask is restored), `status_memory_locked_tests` (reads a mock daemon's `memory_locked`, never calls `mlockall`),
`lock_eyes_row_tests` (writes `#!/bin/sh` files only for the `PATH` lookup, never runs them),
`network_lock_shell_tests` (runs the two `tests/*.sh` scripts, which are not cargo targets, by their path under
`CARGO_MANIFEST_DIR`), and the `gui` suites that import `soos-inference-ort` (mocks and types only, no ONNX Runtime
session).

## 3. Contract and path migrations (old → new)

Each asserts the same property on the same file at its new path; no assertion is removed or relaxed.

| Where | Old | New |
|---|---|---|
| `tests/invariants/src/lib.rs` STO-07 `test_matrix_gdm_references_resolve_to_real_tests` | `crates/admin-cli/tests/{gdm_tests,gdm_stack_order_tests}.rs` | `crates/admin-cli/tests/it/{…}.rs` |
| `tests/invariants/src/gdm_hardening_flaky_tests_contract.rs` `DEADLINE_TESTS` | `crates/admin-cli/tests/cli_deadline_json_tests.rs` | `crates/admin-cli/tests/it/cli_deadline_json_tests.rs` |
| `tests/invariants/src/arch_faillock_ci_contract.rs` module doc (AFC7, AFC8) | `crates/gui/tests/program_path_tests.rs` | `crates/gui/tests/it/program_path_tests.rs` |
| SPL16 layout checker `test_layout_violations` | every `mod` of `tests/common/mod.rs` must be a file of `tests/common/` | a `#[path = "../../…"]` include from outside the tests directory is left out of that comparison; a `#[path]` inside it is still reported; planted cases added to `test_spl16_layout_check_catches_planted_departures` |

Unchanged and still green: PRE7 (`pam_response_expiry_contract`, walks `crates/admin-cli/tests` recursively),
`readme_assets_contract` (`--test readme_snapshots`), `ui_motion_spec_contract` (file name `motion_tests.rs`).

Matrix rows re-pointed to `tests/it/` (64, each with an italic annotation): ISE1, PVR4, PVR5, AFC7, CDX6, CVF1–CVF3,
CDF2, GCV1–GCV3, GCV5, GCV15–GCV18, GCV21, VCO4, VCO5, UIM9, EAB9, FSS2, FSS4, FSS9, FSS14, BRV6, GDP1, ITA17,
ITA34, ITA70, GRR1–GRR7, GRR9, GLP1–GLP6, GPA1–GPA6, PXY20, PXY30, PXY34–PXY37, PXY42, ABL7, HWK12, HWK21, HWK27,
HWK36, LEY5. Prose paths re-pointed: `AI/MOCK_STRATEGY.md`, `Docs/GUI_APPLICATION.md`, `Docs/UI_MOTION.md`,
`Docs/NETWORK_LOCK.md`, `Docs/HWKEY_ADAPTER_CRATE.md`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/BLUEZ_PAIRING_CRATE.md`,
the doc comments of `crates/gui/build_support/bindir.rs` and `crates/daemon/tests/it/face_service_scope_tests.rs`,
and the headers of `crates/admin-cli/tests/network_lock_{install,uninstall_script}_test.sh`. Historical specs,
contracts, audits and walkthroughs keep the paths they were written with.

## 4. Test counts (SPL6, SPL16)

`cargo test --locked -p <crate> --all-features -- --list --format terse` before (at `f55919da`) and after; each
integration test name prefixed with its file stem before (the binary name) and with its module path after. The
sorted lists are identical.

| Crate | Before | After |
|---|---|---|
| `soos-gui` integration tests | 441 in 45 binaries | 441: `tests/it` 418, `camera_status_tests` 10, `process_guard_tests` 4, `readme_snapshots` 9 |
| `soos-gui` all tests listed (with unit tests) | 451 | 451 |
| `soos-admin-cli` integration tests | 392 in 41 binaries | 392: `tests/it` 382, `remote_serve_check_tests` 10 |
| `soos-admin-cli` all tests listed (with unit tests) | 464 | 464 |

`cargo test --locked -p soos-gui --all-features` and `-p soos-admin-cli` pass with these counts, 0 failed.

## 5. Build timings (SPL10)

Agent box (16 threads), dev profile, shared target directory, `sccache` and `mold` in the shell environment,
inside the build lock, warm dependencies.

| Measure | Tree | `soos-gui` | `soos-admin-cli` |
|---|---|---|---|
| `cargo test --no-run` after touching every test file and `src/lib.rs` | `origin/main` | 15.4 s | 4.3 s |
| same | this branch | 2.1 s | 1.5 s |
| `cargo test --no-run` after `cargo clean -p <crate>`, round 1 / round 2 | `origin/main` | 17.4 s / 37.8 s | 4.8 s / 6.5 s |
| same | this branch (camera suite still in `tests/it` for this pair) | 7.4 s / 7.7 s | 5.1 s / 3.6 s |

The touch measure is the iteration loop: `gui` links 4 binaries instead of 45. After a crate clean the crate's
own compilation dominates; the `admin-cli` difference is within the noise of a shared box. No crate moves, so the
workspace `cargo build --timings` critical path is unchanged; the owner-laptop figures of SPL10 remain to be
recorded with the other #671 changes.

## 6. TDD

- **Red** (by construction, not run separately): the two new SPL16 tests report the old layout (no
  `tests/it/main.rs`, 45 and 41 top-level suites), and the old checker reports the planted external include (the
  `#[path]` module of `tests/common/mod.rs` was an undeclared-helper mismatch).
- **Green**: the moves of section 2.
- `cargo test --locked -p soos-invariants --all-features --lib -- spl16 spl19 spl21 matrix gdm_hardening_flaky
  arch_faillock pre_pam readme ui_motion`: 121 passed.

## 7. Remaining

- Owner-laptop timings (SPL10).
- A suite of the allow-list moves into `tests/it` only with evidence that it does not disturb the other suites
  and an amendment of the ADR.
