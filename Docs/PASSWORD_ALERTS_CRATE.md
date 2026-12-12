# `soos-password-alerts` Crate — Failed-Password Alerts of the Remote Companion

## 1. Purpose

`soos-password-alerts` (`crates/password-alerts`) holds the pure part of the failed-password alerts of the remote
companion `soos-remote` (`Docs/REMOTE_COMPANION.md` section 2c): the bounded parser and the trust classifier of
`journalctl --output=json` lines, the follower seam, the bounded and wiped line reader, the attempt correlator, the
bounded alert history with its acknowledgement and the `0600` acknowledgement marker file; since ADR 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates", also
the Web Push trigger rule and the lock-screen resolution. It is PR 9 of the split of
`soos-remote` (GitHub #671, spec `AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR 2026-12-10 "Split of
`soos-remote` Into Domain Crates", ADR 2026-12-12 "Extraction of `soos-password-alerts` From `soos-remote`", matrix
SPL1–SPL10 and SPL14).

It is a leaf business crate: `#![forbid(unsafe_code)]`, no logging (RMC-S25), no process spawn, no socket, no `zbus`.
Tokio is used only for the `AsyncRead` of the line reader; tokio's `process` feature stays in `soos-remote` alone
(RMC-S27). Only `soos-remote` and `soos-push-core` (the attempt enums of the push alert summary, since the push
extraction) depend on it (SPL2, SPL14).

## 2. Modules and public API (closed top-level allow-list, SPL14)

| Module | Items | Moved from |
|---|---|---|
| `journal` | `probe_args`, `follow_args`, `scoped_follow_args`, `FollowStart`; `parse_entry`, `JournalEntry`, `JournalCursor`, `EntryError`; `classify_entry`, `exe_for_comparison`, `TrustContext`, `OwnerLogin`, `Signal`, `SourceClass`, `AccountClass`, `HelperSide` and the program and service allow-lists (`UNIX_CHKPWD_PATHS`, `SETUID_AUTH_PROGRAMS`, `FOREIGN_UID_AUTH_PROGRAMS`, `LOCK_SCREEN_SERVICES`, `SUDO_SERVICES`, `LOGIN_SERVICES`, `EXE_DELETED_SUFFIX`); the seam `JournalSource`, `JournalLines`, `LineRead`, `JournalError`, `BoxFuture` (re-exported from `soos-companion-state`); `BoundedLineReader`; `probe_line_is_root` | `crates/remote/src/journal.rs` |
| `alerts` | `Correlator`, `Attempt`, `AttemptKind`; `AlertBook`, `AlertsEpoch`, `AlertRecord`, `BookError`, `Recorded`; `AlertsView`, `AlertsState`, `UnavailableReason`, `LockScreenCoverage`, `AlertSettings`; `read_ack_file`, `write_ack_file`, `AckFileError`; the push trigger rule `is_live`, `is_pushable`; the lock-screen resolution `resolve_lock_screen_programs`, `LockScreenHistory`, `reresolve_with_coverage`, `reresolve_lock_screen_programs`, `lock_screen_coverage` | `crates/remote/src/alerts.rs` |
| crate root | the 20 bounds the moved code reads: `MAX_JOURNAL_LINE_BYTES`, `MAX_MESSAGE_BYTES`, `MAX_FIELD_BYTES`, `MAX_CURSOR_LEN`, `JOURNAL_READ_CHUNK_BYTES`, `HISTORY_REBUILD_WINDOW_S`, `PAIR_WINDOW_US`, `ANCHOR_WINDOW_US`, `MAX_PENDING_CHECKS`, `MAX_RECENT_FAILURES`, `MAX_ALERT_HISTORY`, `MAX_ACKNOWLEDGED_ALERTS`, `ACKNOWLEDGED_ALERTS_RETENTION_S`, `ALERT_COALESCE_WINDOW_US`, `MAX_ALERTS_ACK_FILE_BYTES`, `ALERTS_EPOCH_HEX_LEN`, `PUSH_MAX_ATTEMPT_AGE_MS`; and the lock-screen bounds `MAX_LOCK_SCREEN_PROGRAMS`, `MAX_CANONICAL_HISTORY`, `MAX_TRUSTED_LOCK_SCREEN_EXES` | `crates/remote/src/lib.rs` |

The code is the moved code (spec rule 1); only `use` paths, module doc comments and two visibilities changed
(section 3).

## 3. Changes made by the move

- **What stays in `soos-remote`.** The effectful glue keeps its module paths: in `crates/remote/src/journal.rs` the
  `journalctl` child adapter (`JOURNALCTL_PATH`, `JOURNALCTL_CANDIDATES`, `resolve_journalctl`, `JournalctlSource`, the
  only process the companion spawns, RMC-S24), and in `crates/remote/src/alerts.rs` the alerts runtime shared with the
  server and the follower task with its lock-screen re-resolution timer (`LockScreenRefresh`), which emit the
  fixed-text audit events of `audit.rs`. Moving the runtime would have required a new audit seam, or `tracing` in this
  crate; keeping it is the smaller change. The lock-screen resolution and the push trigger rule (`is_live`,
  `is_pushable`), which read no clock, log nothing and use no tokio, joined this crate later (ADR 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates").
- **Visibility.** `AlertBook::view_with` (called by the runtime), `probe_line_is_root` (called by the adapter's
  probe, moved next to the private field reader it uses) and `reresolve_with_coverage` (called by the follower's
  re-resolution timer) were private; they are `pub`, bounded by the SPL14 allow-list.
- **Constants.** Each moved bound is defined once in `crates/password-alerts/src/lib.rs`; `soos-remote` re-exports it.
  The compile-time relations between moved and kept bounds stay in `crates/remote/src/lib.rs`.

## 4. Compatibility with `soos-remote`

`soos-remote` keeps every former public path through re-exports (spec rule 2): `soos_remote::journal::*` and
`soos_remote::alerts::*` re-export each moved item, `soos_remote::journal::BoxFuture` keeps its re-export from
`soos-companion-state` (SPL13), and the crate root re-exports the 20 bounds.

## 5. Tests

No test moved: every candidate suite (`journal_tests`, `alerts_tests`, `journal_scope_tests`,
`journal_process_tests`, `lock_screen_typo_fixture_tests`) imports items that stay in `soos-remote` (the adapter, route
constants) or the shared `tests/common/journal.rs` fixture used by the
server suites, so the suites stay in `crates/remote/tests/it/` unchanged, with the same test count (spec rule 4). The
suites of the lock-screen resolution and the push rule (`lock_screen_reresolve_tests`, `journal_scope_tests`,
`push_tests`) also stay: they reach them through the `soos_remote::alerts` re-exports and share the companion's test
fixtures. The crate's own contract is SPL14.

```sh
cargo test --locked -p soos-remote --all-features --test it journal
cargo test --locked -p soos-remote --all-features --test it alerts
cargo test --locked -p soos-invariants --all-features crate_split
cargo test --locked -p soos-invariants --all-features remote_alerts
```

## 6. Dependencies

`tokio` (workspace features, no `process`), `nix` (open flags), `serde`, `serde_json`, `zeroize` and `thiserror` from
`[workspace.dependencies]`; `soos-companion-state` (`write_atomic`, `BoxFuture`) and `soos-web-crypto` (its CSPRNG seam
only: `RandomSource`, `RandomError`, `system_random`). No feature, no dev-dependency.
