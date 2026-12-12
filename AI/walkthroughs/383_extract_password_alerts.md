# Walkthrough 383 — Extraction of `soos-password-alerts` from `soos-remote` (PR 9 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 9 of the sequence in spec section 6 — **Branch**:
  `chore/extract-password-alerts`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answer Q7) and 2026-12-12 "Extraction of
  `soos-password-alerts` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL1–SPL9 and the `soos-password-alerts` part of SPL14 implemented for this PR; SPL13 migrated
  (second dependent of `soos-companion-state`); SPL10 partial (agent-box figures only)

## 1. Context

PR 8 moved the state-file primitives and the `UnixClock`/`BoxFuture` aliases out of `soos-remote`, so the
failed-password alerts can now leave it too. The journal parser, the classifier, the correlator and the alert history
are pure, bounded code with their own large test suites; they are the biggest self-contained domain left in the
companion apart from the server core, `push.rs` and `offline.rs`.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/journal.rs`: argument vectors, `parse_entry` and its visitor, `classify_entry` and the trust allow-lists, `JournalSource`/`JournalLines`/`LineRead`/`JournalError`, `BoundedLineReader` | `crates/password-alerts/src/journal.rs` | module doc rewritten; `use crate::{…}` drops `JOURNAL_PROBE_TIMEOUT_MS`, the process imports leave; `probe_line_is_root` (private, used by the adapter's probe) becomes `pub`; one doc link becomes plain text; bodies unchanged (`git diff -C` shows the file as a copy of the old one) |
| `crates/remote/src/alerts.rs` up to the "Runtime shared with `server.rs`" divider: `Correlator`, `Attempt`, `AlertBook`, `AlertsEpoch`, `AlertRecord`, `AlertsView` and its state types, `AlertSettings`, `read_ack_file`, `write_ack_file`, `AckFileError` | `crates/password-alerts/src/alerts.rs` | module doc rewritten; imports from `soos_web_crypto` (CSPRNG seam) and `soos_companion_state` instead of `crate::auth` and `crate::server`; `AlertBook::view_with` (private, used by the runtime) becomes `pub` with a doc line; bodies unchanged |
| 17 constants of `crates/remote/src/lib.rs` (listed in the ADR) | `crates/password-alerts/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them in one `pub use soos_password_alerts::{…};` |

What stays in `soos-remote` (verbatim):

- `crates/remote/src/journal.rs`: `JOURNALCTL_PATH`, `JOURNALCTL_CANDIDATES`, `resolve_journalctl`, `JournalctlSource`
  with `spawn_journalctl` and `ChildLines` (the only process spawn of the companion and the only use of tokio's
  `process` feature, RMC-S24 and RMC-S27), plus the re-exports of every moved public item and of `BoxFuture`.
- `crates/remote/src/alerts.rs`: `is_live`/`is_pushable` (the Web Push trigger rule), `AlertsRuntime`, the follower
  task, the lock-screen resolution (`resolve_lock_screen_programs`, `reresolve_lock_screen_programs`,
  `lock_screen_coverage`, `LockScreenHistory`), plus the re-exports of every moved public item. The runtime emits the
  fixed-text audit events of `audit.rs`; moving it would have required `tracing` or a new audit seam in the crate
  (ADR item 2).
- The bounds only the adapter, the runtime or the routes read (`JOURNAL_PROBE_TIMEOUT_MS`, the follower timings, the
  lock-screen bounds, the alert route headers and rate bounds) and every compile-time relation between bounds.

`crates/remote/Cargo.toml` gains `soos-password-alerts` and loses nothing. The new crate takes `tokio` (workspace
features, no `process`), `nix`, `serde`, `serde_json`, `zeroize`, `thiserror`, `soos-companion-state` and
`soos-web-crypto` from the workspace; `Cargo.lock` gains the package entry only.

## 3. Invariants

- `REMOTE_FAMILY_SRC_DIRS` gains `crates/password-alerts/src`, so every family scan (RMC-S24's single-spawn check,
  RMC-S43's acknowledged-identifier scan, the CSPRNG and `tracing` scans) reads the moved code; the SPL4 fixture plants
  a pattern in `crates/password-alerts/src/planted.rs` and expects it caught.
- SPL1–SPL3 cover the crate through the `EXTRACTED` table (`soos_deps: soos-companion-state, soos-web-crypto`);
  `REMOTE_SOOS_DEPS` gains `soos-password-alerts`; SPL7 gains `PASSWORD_ALERTS_CONSTANTS` (17 names).
- SPL14, new part: `test_spl14_password_alerts_owns_the_journal_parser_and_alert_history` requires exactly the
  allow-listed top-level `pub` items per module (30 in `journal`, 16 in `alerts`), exactly the two modules, every moved
  item re-exported at its former `soos_remote::journal`/`alerts` path, no moved item defined again in the family, no
  `tracing`, spawn, socket, `zbus` or Web cryptography in the crate, `tokio::` only as `tokio::io::`,
  `soos_web_crypto` only for its CSPRNG seam, the exact `[dependencies]`, and that only `soos-remote` depends on it.
  `test_spl14_top_level_public_names_parser` pins the collector.
- Planned Contract Migrations (spec rule 6), same property on the new owner, nothing removed or relaxed: RBS-S6 and
  RMC-S4 (the new soos dependency of `crates/remote`; the new crate held to the RMC-S4 forbidden list), SPL13 (the
  dependents of `soos-companion-state` admit `soos-password-alerts`, as planned by the spec graph), RMC-S25 (over the
  two moved and the two kept files), RMC-S28, RMC-S31 and RMC-S43 (the type definitions are read in
  `crates/password-alerts/src/`; RMC-S31 also keeps its `BufReader` and `serde_json::Value` bans on the adapter).
  RAC9 (`tests/fixtures/tests/readme_fixture_tests.rs`) reads `AlertsView` and `AlertRecord` from
  `crates/password-alerts/src/alerts.rs`: path only, the assertions are unchanged.
  RMC-S24, RMC-S27 and RJA11 are unchanged because the adapter stayed.
- `test_business_crates_forbid_unsafe_code` lists `password-alerts` (27 → 28 crates).

## 4. Tests (SPL6)

No test file moves or changes (`git diff origin/main -- crates/remote/tests` is empty). Spec rule 4 moves a test file
only when all its imports are inside the new crate; every candidate imports something that stays:

| Suite | Stays because it imports |
|---|---|
| `journal_tests` | `JOURNALCTL_PATH`, the shared `tests/common/journal.rs` fixture |
| `alerts_tests` | the route and runtime constants (`ACTION_ALERTS_ACK`, the alert headers, the follower timings) |
| `journal_scope_tests` | `is_live`, `is_pushable`, the lock-screen resolution, `JOURNAL_LAG_MAX_MS` |
| `journal_process_tests`, `journal_resolver_tests` | `JournalctlSource`, `resolve_journalctl` |
| `lock_screen_typo_fixture_tests`, `lock_screen_reresolve_tests`, `alerts_server_tests` | the shared fixture, the server |

| Package | Before | After |
|---|---:|---:|
| `soos-remote` (`cargo test -p soos-remote --all-features`, all targets) | 749 | 749 |
| `soos-password-alerts` | — | 0 (its contract is SPL14; its code is exercised by the `soos-remote` suites through the re-exports) |

The new SPL14 test, the SPL1–SPL4 and SPL7 rows of the new crate and the migrated RMC-S25/S28/S31/S43 paths fail on
`origin/main` (the crate does not exist) and pass on this branch.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared agent box, dev profile, shared target directory: `cargo check -p soos-password-alerts` builds
the crate (about 1,940 lines of `src/`) in about 6 s including `soos-web-crypto`, without `zbus` or tokio's `process`.
The `soos-remote` library loses about 1,870 lines of `src/` (23,360 → 21,490). The owner-laptop figures of spec rule 9
are still to be recorded, as for PRs 1–8.

## 6. TDD

1. Architect: spec section 4 row 9; this PR decides the open point (ADR item 2): the runtime, the follower and the
   lock-screen resolution stay with the audit events, so no seam is added and no signature changes.
2. Tester: the SPL14 part, the `EXTRACTED`, `REMOTE_SOOS_DEPS`, SPL4 fixture and SPL7 rows, the RBS-S6, RMC-S4, SPL13
   and RMC-S25/S28/S31/S43 migrations; red on `origin/main`.
3. Auditor: no `unwrap`/`expect` added; no logging; the parser bounds, the `Zeroizing` buffers, the open flags and
   mode of the acknowledgement file, the atomic write and the `journalctl` spawn (`env_clear`, `kill_on_drop`, closed
   stdin and stderr, fixed root-owned candidates) are byte-identical; the two widened items are read-only helpers
   bounded by the SPL14 allow-list; no new attack surface.
4. Developer: the move, the re-exports, the two visibility changes and the registration.

## 7. Commands

```sh
cargo fmt --all -- --check
cargo clippy --locked -p soos-password-alerts -p soos-remote -p soos-invariants --all-targets --all-features -- -D warnings
cargo test --locked -p soos-remote -p soos-password-alerts --all-features
cargo test --locked -p soos-invariants --all-features
```

The full workspace gate runs in CI.
