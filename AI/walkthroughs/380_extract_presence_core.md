# Walkthrough 380 — Extraction of `soos-presence-core` from `soos-daemon` (PR 10 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 10 of the sequence in spec section 6 — **Branch**:
  `chore/extract-presence-core`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation" (owner answers Q4, Q7)
  and 2026-12-12 "Extraction of `soos-presence-core` From `soos-daemon`" (the decisions of this PR)
- **Matrix criteria**: SPL17 verified; SPL1–SPL9 and SPL16 implemented for this PR; SPL10 partial (agent-box data
  point only); FSS5, PTV1 and PTV2 re-pointed

## 1. Context

PRs 5 and 6 extracted the admission logic and consolidated the daemon's integration tests. The presence state is the
other part of the daemon that needs neither Tokio, `zbus` nor ONNX Runtime, but its tests linked the whole daemon
stack and its functions returned `DaemonError` (finding D-C of the spec). Owner answer Q4 approved a crate of its own
with its own error type and the mechanical migration of the clock seams. This PR moves it, with no behaviour change.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/daemon/src/presence/display.rs` | `crates/presence-core/src/display.rs` | none (100 % rename) |
| `crates/daemon/src/presence/{period,tracker}.rs` | `crates/presence-core/src/` | the `use` lines of `SessionId`, `LogindSessionState` and `SkipReason` |
| `crates/daemon/src/presence/account.rs` | `crates/presence-core/src/account.rs` | `DaemonError` → `PresenceError` (realtime clock seam) and the clock call `crate::clock::nanos_from_clock` |
| `crates/daemon/src/presence/config.rs` | `crates/presence-core/src/config.rs` | `DaemonError` → `PresenceError` (same messages); `PRESENCE_MIN_FACE_RATIO_OFF` is the literal `0.0`, pinned to `soos_vision::MIN_FACE_RATIO_OFF` at compile time in the daemon |
| the constants, `PresenceSettle`, `presence_settle_window`, `reconnect_backoff` of `crates/daemon/src/presence/mod.rs` | `crates/presence-core/src/lib.rs` | verbatim, with the crate doc and `PresenceError` |
| `SessionId`, `LogindSessionState` of `presence/logind.rs` | `crates/presence-core/src/session_state.rs` | verbatim |
| `SkipReason` of `presence/worker.rs` | `crates/presence-core/src/skip_reason.rs` | verbatim |
| the body of `soos_daemon::pipeline::current_monotonic_nanos_from_clock` | `crates/presence-core/src/clock.rs` (`nanos_from_clock`) | `DaemonError::Clock` → `PresenceError::Clock`, same messages; the daemon function delegates |
| `crates/daemon/tests/presence_account_tests.rs`, `crates/daemon/tests/it/presence_followups_pam_conf_tests.rs` | `crates/presence-core/tests/it/` | `use` lines and the Q4 clock-seam type |

In the daemon, `presence/mod.rs` re-exports the five modules (`pub use soos_presence_core::{account, config, display,
period, tracker};`), every constant and `PresenceError`; `logind.rs` re-exports the session types and `worker.rs`
`SkipReason`; `error.rs` gains `From<PresenceError> for DaemonError` (`Clock` → `Clock`, `Config` → `Config`).
`crates/daemon/Cargo.toml` gains `soos-presence-core` and loses nothing. `Cargo.lock` gains the package entry only.

What stays, and why: the logind adapter (`zbus`) and the worker (Tokio, face pipeline), as the spec says; and, as a
*decision taken* in the ADR, `presence/switch.rs` and `lost_mode.rs`, which the spec listed for the core:
`LostMode::arm` returns `DaemonError`, which `dispatcher.rs` stores as is, so moving the latch needs a one-line
`.into()` in `dispatcher.rs`; an open pull request changes that file, so this PR leaves it alone. The kill switch reads
the latch and stays with it, and `presence_display_tests` (it imports `PresenceSwitch`) stays in the daemon. They move
in a follow-up of GitHub #671.

## 3. Invariants

- `remote_companion_contract`: `DAEMON_FAMILY_SRC_DIRS` gains `crates/presence-core/src`; new
  `PRESENCE_FAMILY_SRC_DIRS` and `presence_family_rust_files()` (the daemon's presence directory plus the core).
- `crate_split_contract`: `soos-presence-core` joins `EXTRACTED` (SPL1–SPL3; edges `soos-admission`, `soos-policy`);
  SPL2 allows it as the second dependent of `soos-admission` and as a dependency of the daemon only; SPL4 fails a scan
  of `crates/daemon/src/presence` that misses the core and plants a pattern in `crates/presence-core/src`; SPL7 checks
  the presence constants are defined once, in `crates/presence-core/src/lib.rs`, and that `presence/mod.rs` defines
  none; SPL16 drops `presence_account_tests` from the daemon allow-list (20 → 19); the layout checker accepts a crate
  without `tests/common/` when its `tests/it/main.rs` declares no `common` module (and a planted dangling `mod common;`
  is reported); the new `test_spl17_presence_core_has_no_bus_or_runtime` checks the moved modules and re-exports, what
  stays, the session types and `SkipReason`, the dependency tables and code (no Tokio, `zbus`, ONNX Runtime, camera,
  store, `DaemonError` or `soos_daemon`), the `PresenceError` messages and their mapping, the clock delegation, the
  compile-time pin of `PRESENCE_MIN_FACE_RATIO_OFF`, the moved suites and the core's test layout.
- Path and scan migrations, each asserting the same property on the new owner: PAU (`presence_unlock_contract`: four
  presence-directory scans, the bus address, kill-switch directory and `account.rs` reads; the forbid-unsafe first-line
  check now also covers `crates/presence-core/src/lib.rs`), PDC, PFU, PTV, IWP11, PFP1 (two new known readers of
  `presence.disable`: the core `lib.rs` and `skip_reason.rs`), SRP, the presence calibration constant source, the GDM
  follow-up stream-start scan, the vision-threshold and embedding-model scans; setup-only paths of
  `soos-admin-cli::feature_switch_tests` and `soos-gui::feature_control_tests`.
- `test_business_crates_forbid_unsafe_code` lists `presence-core`. No assertion is removed or relaxed.
- Docs: `Docs/PRESENCE_CORE_CRATE.md` (new), `Docs/DAEMON.md` (source of truth, presence paths, section 9),
  `Docs/ADMISSION_CRATE.md`, `Docs/README.md`, the trees of `AGENTS.md` and `AI/ARCHITECTURE.md` (and its
  forbid-unsafe list), `project-facts.md`, two path comments of `scripts/setup.sh`.

## 4. Test counts (SPL6, SPL16)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `89be36d9`) and after:

| Suite | Before (`soos-daemon`) | After |
|---|---:|---:|
| `presence_account_tests` | 62 (own binary) | 62 (`soos-presence-core` `tests/it`) |
| `presence_followups_pam_conf_tests` | 11 (`tests/it`) | 11 (`soos-presence-core` `tests/it`) |
| `soos-daemon` integration tests | 1,011 | 938 (`tests/it` 856, 19 separate binaries 82) |
| `soos-daemon` lib unit tests | 14 | 14 |

1,011 integration tests before, 938 + 73 = 1,011 after, same names. The daemon has 20 integration test binaries
(`tests/it` plus 19), `soos-presence-core` one.

Test changes outside the moved files, all of owner answer Q4 (clock seams and `DaemonError` matches become
`PresenceError` with the same variants and messages, no assertion weakened):
`presence_logging_tests::fixed_now`, `presence_candid_review_tests::guard_tree::now` and the local `realtime` of
`presence_worker_tests` (the account guard's realtime seam); the two `PresenceConfig::validate` matches of
`presence_config_tests::test_pau_presence_validate_names_the_key_and_is_called_by_daemon_validate`. Path-only changes:
`feature_switch_tests` (admin-cli) and `feature_control_tests` (GUI) read the presence constants from the core.

## 5. Build timings (SPL10, secondary data point)

On the shared agent box, dev profile, with every dependency already built: after touching the core's sources,
`cargo test --locked -p soos-presence-core --all-features` rebuilds and runs its 73 tests in about 2.1 s; its
dependency graph (`cargo tree -e normal,dev`) contains no ONNX Runtime, Tokio or `zbus`. The same suites in
`soos-daemon` linked the whole daemon stack. The owner-laptop figures of spec rule 9 are still to be recorded, as for
PRs 1–8.

## 6. TDD

Red: the extended SPL1–SPL4, SPL7, SPL16 checks, the new SPL17 check and the migrated paths read
`crates/presence-core` and cannot pass without it. Green after the move, the facade re-exports, the matrix
re-pointing and the documentation: `cargo test --locked -p soos-presence-core --all-features`, `cargo test --locked
-p soos-daemon --all-features`, the two touched admin-cli and GUI suites, `cargo test --locked -p soos-invariants
--all-features`, `cargo fmt --all -- --check` and `cargo clippy` of the touched packages with `-D warnings` pass. The
full workspace gate runs in CI (owner decision: speed mode).

## 7. Remaining

The move of `presence/switch.rs`, `lost_mode.rs` and `presence_display_tests` (with the one-line `.into()` in
`dispatcher.rs`) once the open change of `dispatcher.rs` has merged; PR 9 of spec section 6
(`soos-password-alerts`), not on `main` yet (PR 8, `soos-companion-state`, merged as #783); the owner-laptop timings (SPL10). GitHub #671
stays open.
