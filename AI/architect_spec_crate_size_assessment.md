# Architect Spec — Margin for `soos-remote` and Crate Size Assessment (GitHub #671)

Status: implemented on `chore/crate-size-assessment` (ADR 2026-12-12 "Offline History and Lock-Screen Resolution Join
the Tokio-Free Crates", ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`",
walkthrough 400). Parent specs: `AI/architect_spec_split_remote_daemon.md` (rules of section 5 apply unchanged) and
`AI/architect_spec_extract_push_core.md`.

## 1. Problem

After the push extraction (#802) `crates/remote/src` held 19,982 lines. Two features merged since (#803, #804) brought
it to 20,095 lines on `main` at `dfab112f`, above the 20,000-line threshold of `AGENTS.md` "Crate Granularity". The
ADR of the push extraction names the next cut: the NetworkManager-free part of `offline.rs`. `AGENTS.md` also says
`gui` and `admin-cli` "are assessed after" the `remote` and `daemon` splits; that assessment is still open.

## 2. Cut (part 1)

Two moves, each into the existing Tokio-free crate that already owns the neighbouring vocabulary. No new crate, no new
dependency edge.

| Target | Items | Reads |
|---|---|---|
| `soos-push-core::offline` | `ClockSample`, `NmReading`, `NetworkObservation`, `classify`, `nm_reads_allowed`, `RunMarker`, `previous_run_interval`, `TickOutcome`, `OfflineTracker` (and its private `OpenInterval`), `NetworkStoreFile`, `NetworkStoreError`, `NetworkStore` (and the private JSON shapes and `STORE_VERSION`), `OfflineState`, `OfflineUnavailableReason`, `NetworkMonitor`, `OfflineView` | `soos-companion-state`, `soos-web-crypto::RandomSource`, the notice vocabulary already there |
| `soos-push-core` root | `MAX_NETWORK_STORE_BYTES`, `MAX_OFFLINE_INTERVALS`, `OFFLINE_MIN_INTERVAL_MS`, `OFFLINE_UNMONITORED_RELEASE_TICKS` and the store-size relation | — |
| `soos-password-alerts::alerts` | `is_live`, `is_pushable` (the push trigger rule, reads `PUSH_MAX_ATTEMPT_AGE_MS`, already there), `canonical_program` (private), `resolve_lock_screen_programs`, `LockScreenHistory`, `reresolve_with_coverage`, `reresolve_lock_screen_programs`, `lock_screen_coverage` | `LockScreenCoverage` and `EXE_DELETED_SUFFIX`, already there |
| `soos-password-alerts` root | `MAX_LOCK_SCREEN_PROGRAMS`, `MAX_CANONICAL_HISTORY`, `MAX_TRUSTED_LOCK_SCREEN_EXES` | — |

Stays in `soos-remote`: the bus seam `NetworkSource` and its zbus client `ZbusNetworkSource`, the clock seam
`OfflineClock` and `SystemOfflineClock` (`nix` kernel clocks), `OfflineSettings`, the offline runtime (tokio, audit
events); the alerts runtime, the follower task and `LockScreenRefresh` (tokio `Instant`); `OFFLINE_TICK_MS`,
`LOCK_SCREEN_RERESOLVE_MS` and the relations that mix kept and moved bounds.

Adaptations at the boundary (no bound, message, file format or behaviour change):

- `OfflineView::store_failed` and `reresolve_with_coverage` were private; they become `pub` (the runtime and the
  follower call them), bounded by the SPL20 and SPL14 allow-lists.
- `NetworkStore` maps the `StateFileError` of `soos-companion-state` directly (`Insecure`/`TooLarge` to `Refused`,
  `Io` to `Io`) instead of going through the companion's `StoreError`. The state-file primitives return only these
  three variants, so the dead `Malformed` and `Busy` arms of the old mapping go, as in the push extraction.

## 3. Invariants touched

- No tokio, logging, spawn, socket, bus or clock read enters `soos-push-core` (SPL20); no tokio, logging, spawn,
  socket, bus or Web cryptography enters `soos-password-alerts` (SPL14).
- ROA-S2 unchanged: the bus literals, the two `call_method(` sites and the `nm_reads_allowed(` call before the first
  `"State"` read stay in `crates/remote/src/offline.rs`.
- Every former public path is kept by a re-export (spec rule 2); every moved constant is defined once (SPL7).

## 4. Contract (tests first)

- SPL20: the `offline` allow-list grows from 4 to 20 names; the single-source list gains the moved definitions;
  `PUSH_CORE_CONSTANTS` gains the four bounds.
- SPL14: the `alerts` allow-list grows from 16 to 23 names (`reresolve_with_coverage` is exempt from the re-export
  check, like `probe_line_is_root`); the single-source list gains the moved definitions;
  `PASSWORD_ALERTS_CONSTANTS` gains the three bounds.
- Planned Contract Migrations (same assertion, new owner): ROA-S3 reads `MAX_NETWORK_STORE_BYTES` and
  `MAX_OFFLINE_INTERVALS` in `crates/push-core/src/lib.rs`; RAC19 reads `OfflineState`, `NetworkMonitor` and
  `OfflineView` in `crates/push-core/src/offline.rs`.
- SPL21 (new): the assessment ADR exists, is accepted, gives a decision and a reopening trigger for each of the three
  crates, and `AGENTS.md` cites it.

## 5. Assessment (part 2)

Measured with the method of `AGENTS.md` (`wc -l` of every `*.rs`, comments, blank lines and in-source test modules
included; `src/` and the whole crate directory). The decision per crate is recorded in the ADR; no split is performed
in this branch.

## 6. Acceptance

`cargo test -p soos-remote --all-features` keeps its test count; `soos-push-core`, `soos-password-alerts`,
`soos-invariants` and `soos-test-fixtures` are green; `crates/remote/src` is at least 500 lines below 20,000.
