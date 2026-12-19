# `soos-companion-audit` Crate — Audit Lines of the Remote Companion

## 1. Purpose

`soos-companion-audit` (`crates/companion-audit`) holds the fixed-text audit lines of the remote companion
`soos-remote` (`Docs/REMOTE_COMPANION.md`): the passkey ceremonies, remote lock and unlock, failed-password alerts,
Web Push, the live camera view, the offline history, find-my-PC ring, locate-on-request and the intruder alarm. It is
the audit extraction of the split of `soos-remote` (GitHub #671, spec `AI/architect_spec_split_remote_daemon.md`
sections 4 to 6 and `AI/architect_spec_extract_companion_audit.md`, ADR 2026-12-10 "Split of `soos-remote` Into
Domain Crates", ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and Extraction of `soos-companion-audit`
From `soos-remote`", matrix SPL1–SPL4 and SPL24). It brought `crates/remote/src` from 18,431 to 17,415 lines.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no file, no socket, no bus, no task or process spawn, no
runtime (no `tokio` dependency; its soos dependencies bring `tokio` in transitively, never used here). Only
`soos-remote` depends on it (SPL2, SPL24).

## 2. Module and public API

| Module | Items | Moved from |
|---|---|---|
| `audit` | one `pub fn` per audit line (`login_accepted`, `passkey_registered`, `unlock_requested`, `lock_requested`, `passkey_set_changed`, `web_sessions_revoked`, `alerts_active`, `push_subscription_added`, `camera_view_started`, `ring_requested`, `locate_request`, `intruder_alarm_armed`, …) | `crates/remote/src/audit.rs` |

The module moved whole (spec rule 1): only its `use` lines changed (`crate::identity::PathClass` became
`soos_companion_identity::identity::PathClass`, `crate::passkey_watch::PasskeySetChange` became
`soos_companion_credentials::passkey_watch::PasskeySetChange`, and `soos_locate::LocateOutcome` became
`soos_locate_types::LocateOutcome`). No message, level, field, visibility or behaviour changed.

Each line is dispatched to the current subscriber through its own static callsite (not a `tracing` macro, whose
interest is cached process-wide). Every callsite keeps the target `soos_remote::audit`, the target the service filter
and the journal show (SPL24 pins it); only the `module_path` and `file` metadata, which the service's
`tracing_subscriber::fmt` output never prints, now name this crate.

## 3. What stays in `soos-remote`

`remote.toml` parsing (`config.rs`), the service filter (`logging.rs`) and every caller of the audit lines. The audit
suites stay too: `log_filter_tests` checks the companion's own service filter, and the server suites check the lines
through the harness; no pure suite of the module exists, so none moved.

## 4. Compatibility with `soos-remote`

`soos-remote` keeps the former public path through one re-export (spec rule 2): `soos_remote::audit` is the moved
module. Log target, messages, fields, wire formats, configuration keys and behaviour are unchanged.

## 5. Dependencies

`tracing` (callsites and metadata) from `[workspace.dependencies]`; `soos-companion-identity` (`PathClass`),
`soos-companion-credentials` (`PasskeySetChange`), `soos-intruder` (`ArmSource`, `ThresholdSource`) and
`soos-locate-types` (`LocateOutcome`, never `soos-locate`: LOC-S1, `Docs/LOCATE_TYPES_CRATE.md`). No feature, no
dev-dependency, no integration test target.

```sh
cargo check --locked -p soos-companion-audit
cargo test --locked -p soos-remote --all-features
cargo test --locked -p soos-invariants --all-features crate_split
```
