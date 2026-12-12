# Walkthrough 395 — Extraction of `soos-push-core` from `soos-remote`

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), the re-assessment of `push.rs` and `offline.rs` planned after PR 9 by spec
  section 6 — **Branch**: `chore/split-remote-push`
- **Spec**: `AI/architect_spec_extract_push_core.md`, applying `AI/architect_spec_split_remote_daemon.md` sections 4–6
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" and 2026-12-12 "Extraction of `soos-push-core` From
  `soos-remote`" (the decisions of this change)
- **Matrix criteria**: SPL20 (new); SPL1–SPL4 and SPL7 implemented for the new crate; SPL13 and SPL14 migrated (a new
  dependent of `soos-companion-state` and of `soos-password-alerts`)

## 1. Context

After PR 9 `crates/remote/src` held 21,604 lines, above the 20,000-line threshold of `AGENTS.md` "Crate Granularity".
The split spec had kept `push.rs` and `offline.rs` in the companion because of risk R-A: they reached the server core
through the `server::UnixClock` alias and used the `pub(crate)` state-file primitives of `credentials`. PR 8 moved the
alias and the primitives to `soos-companion-state` and PR 9 moved the attempt enums to `soos-password-alerts`, so the
Tokio-free part of `push.rs` no longer needs any companion module. That is the clean cut this change takes.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/push.rs`: the store (with `subscription_line`), the scheduler, the payloads and the activity and alarm notices, the transport seam, the view types and `PushSettings`, the three route-body schemas | `crates/push-core/src/push.rs` | module doc rewritten; imports from `soos_web_crypto`, `soos_companion_state`, `soos_password_alerts` and `soos_push_protocol` instead of `crate::…`; `SecretText` (and its field), `PushView::unavailable` and `PushStore::upsert_ref` become `pub`; the route-body fields become `pub`; `from_store_error` takes `StateFileError` directly; bodies otherwise unchanged |
| `crates/remote/src/config.rs`: `PushPreviews` | `crates/push-core/src/push.rs` | verbatim |
| `crates/remote/src/offline.rs`: `OfflineReason`, `OfflineInterval`, `OfflineNotice`, `duration_label` and its four unit constants | `crates/push-core/src/offline.rs` | module doc written; `OfflineInterval::new` becomes `pub` (the tracker calls it) |
| `crates/remote/src/lib.rs`: `MAX_PUSH_SUBSCRIPTIONS`, `MAX_PUSH_STORE_BYTES`, `PUSH_COALESCE_MS`, `PUSH_MIN_INTERVAL_MS`, `PUSH_MAX_PER_HOUR` and their two compile-time relations | `crates/push-core/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them |

`soos_remote::push`, `soos_remote::offline` and `soos_remote::config` re-export every moved public item at its former
path, so `main.rs`, `server.rs`, `intruder.rs`, `server/ring_handlers.rs` and every test compile unchanged.

What stays in `soos-remote`: in `push.rs` the Unix-socket client of `soos-push-sender` (`UnixPushTransport`), the
store-lock retry loop (`with_store_lock`, `spawn_blocking`), `PushRuntime` with its route handlers, the dispatcher and
its retry and carry state, and the audit events; in `offline.rs` the reading classifier, the run marker, the tracker,
the `remote-network.json` store, the NetworkManager poller (`zbus`) and the runtime.

The one non-mechanical change is the store-error mapping. Before, `from_store_error` took `impl Into<StoreError>` (the
companion's credential-store error) and mapped `Insecure`/`TooLarge` to `Refused`, `Malformed` to `Malformed`, `Busy`
to `Locked` and the rest to `Io`. Its only inputs were the `StateFileError` values of the state-file primitives (`Io`,
`Insecure`, `TooLarge`), so it now matches `StateFileError` directly: `Insecure`/`TooLarge` to `Refused`, `Io` to `Io`.
Every reachable outcome is the same; the two unreachable arms go.

## 3. Line counts

| | Before | After |
|---|---:|---:|
| `crates/remote/src` | 21,604 | 19,982 |
| `crates/remote` (all `.rs`, tests included) | 71,812 | 70,190 |
| `crates/push-core/src` | — | 1,744 |

`crates/remote/src` is below the threshold by only about 20 lines. The ADR names the next cut (the NetworkManager-free
part of `offline.rs`, about 260 lines, or the route modules of the server core).

## 4. Invariants

- New SPL20 `test_spl20_push_core_owns_the_tokio_free_push_domain`: the closed top-level API of each module, the
  re-exports at the former paths, single definitions in the family, no tokio, `tracing`, spawn, socket, bus or clock
  in the crate, its exact `[dependencies]` and its single dependent.
- SPL1–SPL4 and SPL7: `EXTRACTED`, `REMOTE_SOOS_DEPS`, `REMOTE_FAMILY_SRC_DIRS`, the SPL4 planted fixture and
  `PUSH_CORE_CONSTANTS` gain the new crate.
- Planned Contract Migrations (spec rule 6), each asserting the same property on the new owner: RBS-S6 (key set gains
  `soos-push-core`); RMC-S4 (`soos-push-core` is an allowed soos dependency of the companion and is held to the same
  forbidden list as the other extracted crates); SPL13 and SPL14 (the dependents of `soos-companion-state` and `soos-password-alerts` admit
  `soos-push-core`); RMC-S36 and RMC-S37 (hygiene and no logging over both halves of `push.rs`, the no-`Debug` check of
  `PushSubscription`/`PushStoreFile` reads the new file); ROA-S3 (both halves of `offline.rs` and `push.rs`); PFR5,
  RAN-S8 and LPR5 (`PUSH_RS` points at `crates/push-core/src/push.rs`); M14 (both halves); the RAC fixture tests read
  `PushView`, `OfflineReason` and `OfflineInterval` from the new files. POT4, PFR1–PFR4 and the other ROA checks read
  code that stayed and are unchanged. No assertion is removed or relaxed.
- `test_business_crates_forbid_unsafe_code` lists `push-core` (29 → 30 crates).

## 5. Tests

No test file moves or changes (`git diff -- crates/remote/tests` is empty): every push and offline suite drives the
runtime or the server harness, or shares `tests/common/push.rs` with them (spec rule 4), and the `#798` freshness
tests (`push_padding_tests`, PFR1–PFR5) run unchanged against the re-exports.

| Package | Result |
|---|---|
| `soos-remote` (`--all-features`, all targets) | 753 passed (lib 2, `it` 708, `log_filter_tests` 1, `process_guard_tests` 2, `ring_server_tests` 40); unchanged, no test file touched |
| `soos-push-core` | 0 tests (its contract is SPL20; its code runs under the `soos-remote` suites) |
| `soos-invariants` | 1,341 passed (SPL20 new) |
| `soos-test-fixtures` | 19 passed (`readme_fixture_tests` 7, with the migrated RAC paths) |

## 6. Build timings (SPL10)

Not measured as a `cargo build --timings` critical path: the shared agent box runs one heavy build at a time under a
lock and its target directory is shared and warm, so a critical-path figure would not be comparable with the owner's
laptop figures of spec rule 9. Section 7 records the `cargo check` time of the new crate.

## 7. Results

On the agent box (dev profile, shared target directory, through the build lock): `cargo fmt --all -- --check` clean;
`cargo clippy -p soos-push-core -p soos-remote -p soos-invariants -p soos-test-fixtures --all-targets --all-features
-- -D warnings` clean; the test command of section 9 green (section 5). The first run, before the fixes, failed three
contracts as intended: SPL1 (the crate page cited GitHub #671 across a line break), RMC-S4 (the companion's soos
allow-list did not name `soos-push-core` yet; migrated like PR 9) and SPL20 (`credentials.rs` keeps its own private
`parse_store`, so that needle was too broad and was dropped from the new test before it ever passed). After touching
the sources, `cargo check -p soos-push-core` takes about 0.5 s and `cargo check -p soos-remote --lib` about 1 s on the
warm shared target; these are not critical-path figures (section 6).

## 8. TDD

1. Architect: `AI/architect_spec_extract_push_core.md` (the cut of section 2 and the boundary adaptations).
2. Tester: SPL20, the SPL1–SPL4/SPL7 rows of the new crate and the path migrations; red before the move (the crate
   does not exist).
3. Auditor: no `unwrap`/`expect` added; no logging; the store bounds, the `Zeroizing` buffers, the owner-checked atomic
   write and its lock, the payload vocabulary and the plaintext bound are byte-identical; the widened items are bounded
   by the SPL20 allow-list; `SecretText` and the secret-bearing store types still have no `Debug`.
4. Developer: the move, the re-exports, the visibility changes and the registration.

## 9. Commands

```sh
cargo fmt --all -- --check
cargo clippy --locked -p soos-push-core -p soos-remote -p soos-invariants -p soos-test-fixtures --all-targets --all-features -- -D warnings
cargo test --locked -p soos-push-core -p soos-remote -p soos-invariants -p soos-test-fixtures --all-features
```

The full workspace gate runs in CI.
