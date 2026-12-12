# Walkthrough 373 — Extraction of `soos-admission` from `soos-daemon` (PR 5 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 5 of the sequence in spec section 6 — **Branch**:
  `chore/extract-admission-slice`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation" (owner answers Q2, Q6,
  Q7) and 2026-12-12 "Extraction of `soos-admission` From `soos-daemon`" (the decisions of this PR)
- **Matrix criteria**: SPL1–SPL9 implemented for this PR, SPL15 verified; SPL10 partial (agent-box data point only);
  DAL1, DAL2, DAL4, DAL7–DAL10, DAL17 and DAL18 re-pointed

## 1. Context

The daemon's `src/` is below the 20,000-line threshold, but every one of its integration test binaries links ONNX
Runtime, the camera, both stores and `zbus`. The admission group is the daemon's clean leaf: it imports only
`PeerCredentials` and `DaemonError::Config` from the rest of the crate and never touches Tokio. This PR moves it into
the Tokio-free crate `soos-admission`, with no behaviour change. It is the first daemon extraction and follows the
pattern of PRs 1–4 (`soos-web-crypto`, `soos-preview-jpeg`, `soos-companion-http`, `soos-power-supply`).

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/daemon/src/{event_gate,log_throttle,peer_origin,preview_peer,session,subordinate_ids}.rs` | `crates/admission/src/` | none (100 % renames) |
| `crates/daemon/src/session_policy.rs` | `crates/admission/src/session_policy.rs` | `non_empty` and `is_valid_session_id` raised from `pub(crate)` to `pub` (the daemon's presence logind adapter calls them) |
| `crates/daemon/src/limits.rs` | `crates/admission/src/limits.rs` | `validate` returns `AdmissionConfigError` instead of `DaemonError` (same six messages), one import and one doc paragraph |
| the `PeerCredentials` struct of `crates/daemon/src/peercred.rs` | `crates/admission/src/peercred.rs` | verbatim, with a module doc |
| `crates/daemon/tests/{event_gate,subordinate_ids,session_followups}_tests.rs` | `crates/admission/tests/` | `use` lines only |

New: `crates/admission/src/lib.rs` (module list and `AdmissionConfigError`), `crates/admission/Cargo.toml`,
`crates/admission/tests/admission_config_error_tests.rs` (the six configuration messages, byte for byte) and
`Docs/ADMISSION_CRATE.md`.

In the daemon, `lib.rs` replaces each `pub mod <module>;` by `pub use soos_admission::<module>;` on the same line,
`peercred.rs` re-exports `PeerCredentials` and keeps `get_peer_credentials` and `verify_peer_credentials`, and
`error.rs` gains `From<AdmissionConfigError> for DaemonError` (`DaemonError::Config(message)`). Every module and test
that stays compiles unchanged. `crates/daemon/Cargo.toml` gains `soos-admission` and loses nothing. `Cargo.lock` gains
the package entry only (no new external crate). `mod mlock` and its single `unsafe` exception stay (DUS1–DUS3).

## 3. Invariants

- `remote_companion_contract` gains `DAEMON_FAMILY_SRC_DIRS` (`crates/daemon/src`, `crates/admission/src`) and
  `daemon_family_rust_files()`. Every directory scan of `crates/daemon/src` now covers the family: PAU
  (`presence_unlock_contract`, five scans), PDC (`presence_defaults_contract`), DUS2 (`daemon_unsafe_contract`),
  `vision_threshold_contract`, `embedding_model_docs_contract` and `install_gdm_followups_contract`.
- `crate_split_contract`: `soos-admission` joins `EXTRACTED` (SPL1–SPL3, edges `soos-policy` and `soos-protocol`),
  which now records each crate's family; SPL2 also checks that the daemon depends on it and no other member does;
  SPL4 fails any invariant module that scans `crates/daemon/src` without the family and plants a pattern in
  `crates/admission/src` for the fixture; SPL7 checks that each constant of `crates/admission/src` is defined once in
  the daemon family; the new `test_spl15_admission_is_tokio_free` checks the modules, the re-exports, the moved test
  files, the absence of Tokio, `nix`, `zbus`, camera, model and store crates, `PeerCredentials` and the two functions
  that stay, `mod mlock`, and the `AdmissionConfigError` mapping.
- Path migrations, each asserting the same property on the new file: `remote_security_hardening_contract` (`limits.rs`,
  `session_policy.rs`), `daemon_docs_contract` (`session.rs`) and RLC-S7 in `remote_camera_contract` (`preview_peer.rs`;
  `pub mod preview_peer;` is now asserted on the admission crate, and the daemon's re-export is asserted too).
- `test_business_crates_forbid_unsafe_code` lists `admission`. No assertion is removed or relaxed.
- Docs: `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/README.md`, the trees of `AGENTS.md` and `AI/ARCHITECTURE.md`
  (and its forbid-unsafe list), the crate map and constants of `project-facts.md`.

## 4. Test counts (SPL6)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `83418cc`) and after:

| Test target | Before (`soos-daemon`) | After |
|---|---:|---:|
| `peer_origin::tests` (unit tests) | 20 | 20 (`soos-admission` lib) |
| `event_gate_tests.rs` | 8 | 8 (`soos-admission`) |
| `session_followups_tests.rs` | 6 | 6 (`soos-admission`) |
| `subordinate_ids_tests.rs` | 6 | 6 (`soos-admission`) |
| `soos-daemon` lib unit tests | 32 | 12 (`dead_man` 2, `lost_mode` 10, unchanged) |
| `admission_config_error_tests.rs` | — | 2 (new, SPL15) |

Every other `soos-daemon` test binary is unchanged; `soos-daemon` loses three test binaries.

## 5. Build timings (SPL10, secondary data point)

On the shared agent box, dev profile, with every dependency already built: `cargo test --locked -p soos-admission
--all-features` builds the crate and its four test targets without ONNX Runtime, the camera, the stores, Tokio or
`zbus`, and runs in seconds, where the same tests in `soos-daemon` linked the whole daemon stack. The owner-laptop
figures of spec rule 9 (`cargo build --timings --workspace --all-targets` critical path, `cargo test --no-run -p
soos-daemon`, one-line rebuild of `dispatcher.rs`) are still to be recorded, as for PRs 1–4.

## 6. TDD

Red: the extended SPL1–SPL4, SPL7 checks, the new SPL15 check, the family scans and the migrated paths read
`crates/admission` and cannot pass without it. Green after the move, the facade re-exports, the matrix re-pointing and
the documentation: `cargo test --locked -p soos-admission --all-features`, the affected `soos-daemon` suites,
`cargo test --locked -p soos-invariants --all-features` and `cargo clippy` of the three packages with `-D warnings`
pass. The full workspace gate runs in CI (owner decision: speed mode).

## 7. Remaining

PRs 6–10 of spec section 6 (daemon and remote test-binary consolidation, `soos-companion-state`,
`soos-password-alerts`, `soos-presence-core`); the owner-laptop timings of PRs 1–5 (SPL10). GitHub #671 stays open.
