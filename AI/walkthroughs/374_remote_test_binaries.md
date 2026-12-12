# Walkthrough 374 — One `tests/it` target for the `soos-remote` integration tests (PR 7 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 7 of the sequence in spec section 6 — **Branch**: `chore/remote-test-binaries-slice`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` section 4 ("Test-binary consolidation"), sections 5–6
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" item (4), owner answer Q1; 2026-12-12
  "Consolidation of the `soos-remote` Integration Test Binaries Into One `tests/it` Target" (the decisions of this PR)
- **Matrix criteria**: SPL16 implemented for `soos-remote`; SPL6, SPL9 and SPL10 annotated for PR 7; 38 rows re-pointed

## 1. Context

Every file in `crates/remote/tests/` was its own crate: 68 test binaries, each linking the `soos-remote` library and
its dependency graph (tokio, zbus, the RustCrypto stack). Owner answer Q1 handles test volume through test-binary
consolidation and test-name filters instead of the line threshold. PRs 1–4 (the wave A extractions) are merged, so the
files that stay in `soos-remote` are consolidated once.

## 2. What changed

- 65 files moved from `crates/remote/tests/<stem>.rs` to `crates/remote/tests/it/<stem>.rs` (`git diff -M` shows
  renames). `tests/it/main.rs` declares each as `mod <stem>;` and includes the helpers once with
  `#[path = "../common/mod.rs"] mod common;`.
- Inside the moved files the only change is the helper includes: `#[path = "common/<name>.rs"] mod <name>;` became
  `use crate::common::<name>;` (82 includes), and the 19 other includes a file never used itself were dropped (they only
  supplied sibling modules to other helpers, which `common` now holds). Test bodies, attributes and assertions are
  byte-identical.
- New `crates/remote/tests/common/mod.rs` declares the 8 helper files once and states the lint allow-list the helpers
  used to inherit from each including suite (with its reason). The helper files themselves do not move or change.
- Separate binaries, unchanged files (the spec's closed allow-list): `process_guard_tests.rs` (`RLIMIT_CORE` and the
  dumpable flag of its own process), `log_filter_tests.rs` (`RUST_LOG`), `ring_server_tests.rs` (real
  `RingSupervisor` threads polled in wall-clock time). They still include the helpers with `#[path]`.
- No production file, manifest, feature or `Cargo.lock` change; no `[[test]]` table (Cargo discovers `tests/it/main.rs`).
- Docs: `Docs/DEVELOPMENT_WORKFLOW.md` section 11 gains the filter for one suite of the consolidated target
  (`cargo test --locked -p soos-remote --all-features --test it -- server_tests::`); prose paths in
  `Docs/PACKAGING_AND_PROVISIONING.md` and `Docs/RING_CRATE.md` point at `tests/it/`.
- Matrix: package-qualified citations (`soos-remote::server_tests::…`) resolve by file stem and stay; the 38 rows that
  cite a moved file by path (RMCLM-1–RMCLM-5, RNG1, BRV8, RSC1–RSC3, RUU1, ITA1, ITA2, ITA4–ITA6, ITA8–ITA16,
  ITA20–ITA22, ITA24, ITA25, ITA27, ITA28, AKH1–AKH6) are re-pointed with an italic annotation; their criterion text
  is unchanged.

## 3. Test counts (SPL6)

`cargo test --locked -p soos-remote --all-features --tests -- --list`, before (`origin/main` `83418cc`) and after:
748 tests in both. The two name lists are equal once every test `t` of a moved `<stem>.rs` is renamed `<stem>::t`
(checked with `diff`, no difference). After: `tests/it` 703, `ring_server_tests` 40, `process_guard_tests` 2,
`log_filter_tests` 1, library unit tests 2.

| File (before: `crates/remote/tests/`) | Tests, before = after | After |
|---|---:|---|
| `activity_push_tests.rs` | 10 | `tests/it/activity_push_tests.rs` (module `activity_push_tests`) |
| `alerts_server_tests.rs` | 24 | `tests/it/alerts_server_tests.rs` (module `alerts_server_tests`) |
| `alerts_tests.rs` | 19 | `tests/it/alerts_tests.rs` (module `alerts_tests`) |
| `android_app_tests.rs` | 22 | `tests/it/android_app_tests.rs` (module `android_app_tests`) |
| `android_assets_tests.rs` | 5 | `tests/it/android_assets_tests.rs` (module `android_assets_tests`) |
| `android_push_tests.rs` | 5 | `tests/it/android_push_tests.rs` (module `android_push_tests`) |
| `auth_capacity_tests.rs` | 8 | `tests/it/auth_capacity_tests.rs` (module `auth_capacity_tests`) |
| `auth_server_tests.rs` | 21 | `tests/it/auth_server_tests.rs` (module `auth_server_tests`) |
| `auth_store_tests.rs` | 8 | `tests/it/auth_store_tests.rs` (module `auth_store_tests`) |
| `battery_config_tests.rs` | 1 | `tests/it/battery_config_tests.rs` (module `battery_config_tests`) |
| `battery_routes_tests.rs` | 1 | `tests/it/battery_routes_tests.rs` (module `battery_routes_tests`) |
| `battery_server_tests.rs` | 13 | `tests/it/battery_server_tests.rs` (module `battery_server_tests`) |
| `camera_challenge_tests.rs` | 1 | `tests/it/camera_challenge_tests.rs` (module `camera_challenge_tests`) |
| `camera_config_tests.rs` | 2 | `tests/it/camera_config_tests.rs` (module `camera_config_tests`) |
| `camera_ipc_tests.rs` | 11 | `tests/it/camera_ipc_tests.rs` (module `camera_ipc_tests`) |
| `camera_routes_tests.rs` | 2 | `tests/it/camera_routes_tests.rs` (module `camera_routes_tests`) |
| `camera_server_tests.rs` | 16 | `tests/it/camera_server_tests.rs` (module `camera_server_tests`) |
| `camera_slot_tests.rs` | 8 | `tests/it/camera_slot_tests.rs` (module `camera_slot_tests`) |
| `challenge_tests.rs` | 2 | `tests/it/challenge_tests.rs` (module `challenge_tests`) |
| `config_permission_tests.rs` | 7 | `tests/it/config_permission_tests.rs` (module `config_permission_tests`) |
| `config_tests.rs` | 33 | `tests/it/config_tests.rs` (module `config_tests`) |
| `credentials_tests.rs` | 7 | `tests/it/credentials_tests.rs` (module `credentials_tests`) |
| `direct_biometric_tests.rs` | 12 | `tests/it/direct_biometric_tests.rs` (module `direct_biometric_tests`) |
| `enroll_tests.rs` | 2 | `tests/it/enroll_tests.rs` (module `enroll_tests`) |
| `identity_tests.rs` | 18 | `tests/it/identity_tests.rs` (module `identity_tests`) |
| `intruder_challenge_tests.rs` | 4 | `tests/it/intruder_challenge_tests.rs` (module `intruder_challenge_tests`) |
| `intruder_config_tests.rs` | 8 | `tests/it/intruder_config_tests.rs` (module `intruder_config_tests`) |
| `intruder_engine_tests.rs` | 29 | `tests/it/intruder_engine_tests.rs` (module `intruder_engine_tests`) |
| `intruder_followup_tests.rs` | 7 | `tests/it/intruder_followup_tests.rs` (module `intruder_followup_tests`) |
| `intruder_light_tests.rs` | 19 | `tests/it/intruder_light_tests.rs` (module `intruder_light_tests`) |
| `intruder_phone_tests.rs` | 28 | `tests/it/intruder_phone_tests.rs` (module `intruder_phone_tests`) |
| `intruder_push_tests.rs` | 7 | `tests/it/intruder_push_tests.rs` (module `intruder_push_tests`) |
| `intruder_status_tests.rs` | 12 | `tests/it/intruder_status_tests.rs` (module `intruder_status_tests`) |
| `journal_process_tests.rs` | 2 | `tests/it/journal_process_tests.rs` (module `journal_process_tests`) |
| `journal_resolver_tests.rs` | 7 | `tests/it/journal_resolver_tests.rs` (module `journal_resolver_tests`) |
| `journal_scope_tests.rs` | 10 | `tests/it/journal_scope_tests.rs` (module `journal_scope_tests`) |
| `journal_tests.rs` | 14 | `tests/it/journal_tests.rs` (module `journal_tests`) |
| `lock_screen_reresolve_tests.rs` | 9 | `tests/it/lock_screen_reresolve_tests.rs` (module `lock_screen_reresolve_tests`) |
| `lock_screen_typo_fixture_tests.rs` | 4 | `tests/it/lock_screen_typo_fixture_tests.rs` (module `lock_screen_typo_fixture_tests`) |
| `log_filter_tests.rs` | 1 | separate binary, unchanged file |
| `logind_error_name_tests.rs` | 3 | `tests/it/logind_error_name_tests.rs` (module `logind_error_name_tests`) |
| `lost_mode_ipc_tests.rs` | 3 | `tests/it/lost_mode_ipc_tests.rs` (module `lost_mode_ipc_tests`) |
| `lost_mode_server_tests.rs` | 9 | `tests/it/lost_mode_server_tests.rs` (module `lost_mode_server_tests`) |
| `offline_server_tests.rs` | 10 | `tests/it/offline_server_tests.rs` (module `offline_server_tests`) |
| `offline_tests.rs` | 23 | `tests/it/offline_tests.rs` (module `offline_tests`) |
| `owner_reachability_tests.rs` | 11 | `tests/it/owner_reachability_tests.rs` (module `owner_reachability_tests`) |
| `passkey_visibility_server_tests.rs` | 8 | `tests/it/passkey_visibility_server_tests.rs` (module `passkey_visibility_server_tests`) |
| `passkey_watch_tests.rs` | 9 | `tests/it/passkey_watch_tests.rs` (module `passkey_watch_tests`) |
| `phone_command_tests.rs` | 19 | `tests/it/phone_command_tests.rs` (module `phone_command_tests`) |
| `process_guard_tests.rs` | 2 | separate binary, unchanged file |
| `push_server_tests.rs` | 25 | `tests/it/push_server_tests.rs` (module `push_server_tests`) |
| `push_system_socket_tests.rs` | 7 | `tests/it/push_system_socket_tests.rs` (module `push_system_socket_tests`) |
| `push_tests.rs` | 8 | `tests/it/push_tests.rs` (module `push_tests`) |
| `remote_reach_tests.rs` | 9 | `tests/it/remote_reach_tests.rs` (module `remote_reach_tests`) |
| `reveal_asset_tests.rs` | 3 | `tests/it/reveal_asset_tests.rs` (module `reveal_asset_tests`) |
| `ring_config_tests.rs` | 5 | `tests/it/ring_config_tests.rs` (module `ring_config_tests`) |
| `ring_routes_tests.rs` | 16 | `tests/it/ring_routes_tests.rs` (module `ring_routes_tests`) |
| `ring_server_tests.rs` | 40 | separate binary, unchanged file |
| `routes_tests.rs` | 16 | `tests/it/routes_tests.rs` (module `routes_tests`) |
| `self_origin_tests.rs` | 8 | `tests/it/self_origin_tests.rs` (module `self_origin_tests`) |
| `server_tests.rs` | 41 | `tests/it/server_tests.rs` (module `server_tests`) |
| `session_cap_tests.rs` | 3 | `tests/it/session_cap_tests.rs` (module `session_cap_tests`) |
| `session_tests.rs` | 10 | `tests/it/session_tests.rs` (module `session_tests`) |
| `setup_render_tests.rs` | 7 | `tests/it/setup_render_tests.rs` (module `setup_render_tests`) |
| `socket_tests.rs` | 9 | `tests/it/socket_tests.rs` (module `socket_tests`) |
| `tailnet_caller_tests.rs` | 10 | `tests/it/tailnet_caller_tests.rs` (module `tailnet_caller_tests`) |
| `tailnet_session_tests.rs` | 8 | `tests/it/tailnet_session_tests.rs` (module `tailnet_session_tests`) |
| `websession_suspend_tests.rs` | 5 | `tests/it/websession_suspend_tests.rs` (module `websession_suspend_tests`) |

## 4. Build timings (SPL10, secondary data point)

Shared agent box (16 threads, dev profile, shared target directory holding every dependency), after touching every
`.rs` file of the worktree, cargo's own `Finished` figure:

| | Before | After |
|---|---:|---:|
| `soos-remote` integration test binaries | 68 | 4 |
| `cargo test --no-run --locked -p soos-remote --all-features` | 32.6 s | 15.4 s |

The whole `cargo test --locked -p soos-remote --all-features` run passes; the `it` binary runs its 703 tests in about
17 s. The owner-laptop figures of spec rule 9 (`cargo build --timings` critical path, one-line rebuild of `server.rs`)
are still to be recorded, as for PRs 1–4.

## 5. Invariants

- `crate_split_contract::test_spl16_test_binaries_match_the_allow_list`: `crates/remote/tests/*.rs` is exactly the
  allow-list; `tests/it/main.rs` is the only directory target and declares exactly the `tests/it/*.rs` files (an
  undeclared file would silently never compile); `tests/common/mod.rs` declares exactly the helper files; no suite in
  `tests/it` includes a private helper copy with `#[path]`; the manifest keeps automatic test discovery.
- `crate_split_contract::test_spl16_layout_check_catches_planted_departures`: an undeclared suite, a new top-level
  binary, a second directory target, a private helper copy, an undeclared helper, a declared suite without its file
  and a `[[test]]` table are each reported on an in-memory fixture.
- No other invariant reads a moved path: `remote_passkey_contract` reads `tests/common/harness.rs`, which stays.

## 6. TDD

Red: the SPL16 check cannot pass on the `origin/main` layout (65 extra top-level binaries, no `tests/it/main.rs`);
the fixture test fixes the departures it must catch. Green after the move:
`cargo fmt --all -- --check`, `cargo clippy --locked -p soos-remote -p soos-invariants --all-targets --all-features --
-D warnings`, `cargo test --locked -p soos-remote --all-features` and `cargo test --locked -p soos-invariants
--all-features` pass. No test assertion changed.

## 7. Remaining

PR 6 (daemon test consolidation, which extends SPL16 to `soos-daemon`), PRs 5 and 8–10 of spec section 6, and the
owner-laptop timings (SPL10). GitHub #671 stays open.
