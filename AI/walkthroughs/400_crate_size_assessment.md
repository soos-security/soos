# Walkthrough 400 — Margin for `soos-remote` and Crate Size Assessment

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (crate granularity) — **Branch**: `chore/crate-size-assessment`
- **Spec**: `AI/architect_spec_crate_size_assessment.md`, applying `AI/architect_spec_split_remote_daemon.md` section 5
- **ADRs**: 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates" (part 1) and 2026-12-12
  "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`" (part 2)
- **Matrix criteria**: SPL21 (new); SPL7, SPL14 and SPL20 extended; SPL10 (cold-build timings, agent box)

## 1. Context

The push extraction (walkthrough 395) left `crates/remote/src` at 19,982 lines, about 20 below the 20,000-line
threshold of `AGENTS.md` "Crate Granularity". Two features merged since (#803, #804) and `main` at `dfab112f` held
20,095 lines, above it. The push-core ADR named the next cut, the NetworkManager-free part of `offline.rs`. `AGENTS.md`
also still said that `gui` and `admin-cli` "are assessed after" the `remote` and `daemon` splits.

## 2. Part 1: what moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/offline.rs`: `ClockSample`, `NmReading`, `NetworkObservation`, `classify`, `nm_reads_allowed`, `RunMarker`, `previous_run_interval`, `TickOutcome`, `OfflineTracker`, `NetworkStoreFile`, `NetworkStoreError`, `NetworkStore` (with `STORE_VERSION` and the private JSON shapes), `OfflineState`, `OfflineUnavailableReason`, `NetworkMonitor`, `OfflineView` | `crates/push-core/src/offline.rs` | module doc rewritten; imports from `soos_companion_state` and `soos_web_crypto` instead of `crate::…`; `OfflineView::store_failed` becomes `pub`; `from_store_error` takes `StateFileError` directly; bodies otherwise unchanged |
| `crates/remote/src/lib.rs`: `MAX_NETWORK_STORE_BYTES`, `MAX_OFFLINE_INTERVALS`, `OFFLINE_MIN_INTERVAL_MS`, `OFFLINE_UNMONITORED_RELEASE_TICKS` and the store-size relation | `crates/push-core/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them |
| `crates/remote/src/alerts.rs`: `is_live`, `is_pushable`, `canonical_program`, `resolve_lock_screen_programs`, `LockScreenHistory`, `reresolve_with_coverage`, `reresolve_lock_screen_programs`, `lock_screen_coverage` | `crates/password-alerts/src/alerts.rs` | `reresolve_with_coverage` becomes `pub` (the follower calls it); `EXE_DELETED_SUFFIX` read from the crate's own `journal` module; bodies otherwise unchanged |
| `crates/remote/src/lib.rs`: `MAX_LOCK_SCREEN_PROGRAMS`, `MAX_CANONICAL_HISTORY`, `MAX_TRUSTED_LOCK_SCREEN_EXES` | `crates/password-alerts/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them |

`soos_remote::offline`, `soos_remote::alerts` and the crate root re-export every moved public item at its former path,
so `main.rs`, `server.rs`, `config.rs` and every test compile unchanged.

What stays in `soos-remote`: in `offline.rs` the bus seam `NetworkSource` and its zbus client (all bus literals, both
`call_method(` sites and the `nm_reads_allowed(` gate, ROA-S2), the clock seam and `SystemOfflineClock` (`nix` kernel
clocks), `OfflineSettings` and the runtime with its audit events; in `alerts.rs` the alerts runtime, the follower task
and `LockScreenRefresh` (tokio `Instant`). `OFFLINE_TICK_MS` and `LOCK_SCREEN_RERESOLVE_MS` stay with them.

The one non-mechanical change is the network store's error mapping, the same as the push store's in walkthrough 395.
Before, `from_store_error` took `impl Into<StoreError>` and mapped `Insecure`/`TooLarge` to `Refused`, `Malformed` to
`Malformed`, `Busy` to `Locked` and the rest to `Io`. Its only inputs are the `StateFileError` values of the state-file
primitives (`Io`, `Insecure`, `TooLarge`; `From<StateFileError> for StoreError` maps them one to one), so it now
matches `StateFileError` directly: `Insecure`/`TooLarge` to `Refused`, `Io` to `Io`. `Locked` still comes only from
`try_lock_file` returning `Ok(None)`, and `Malformed` only from the JSON checks.

No new crate: an offline-history crate was the alternative the push-core ADR named, but `soos-push-core` already owns
the notice vocabulary these items feed, and the alerts crate already owns `LockScreenCoverage` and the push age bound.
Neither move adds a dependency edge.

Other candidates looked at and left: `passkey_watch.rs` (227 lines, std only) would need `MAX_PASSKEYS`, which the
credential store also reads, and has no natural owner among the extracted crates; `routes.rs` and `identity.rs` read
companion types (`AssetId`, `ViewToken`, `TailscaleLogin`); `intruder.rs` and the rest of `push.rs` and `alerts.rs` are
tokio glue.

## 3. Line counts

Method of `AGENTS.md`: `wc -l` of every `*.rs` (comments, blank lines and in-source test modules included), for `src/`
and for the whole crate directory.

| | Before (`dfab112f`) | After |
|---|---:|---:|
| `crates/remote/src` | 20,095 | 19,498 |
| `crates/remote` (all `.rs`) | 70,862 | 70,265 |
| `crates/push-core/src` | 1,744 | 2,248 |
| `crates/password-alerts/src` | 1,938 | 2,103 |

`crates/remote/src` is 502 lines below the threshold.

## 4. Part 2: assessment

| Crate | `src/` | total | Largest `src/` modules | Integration test binaries | Commits touching `src/` since 2026-11-12 |
|---|---:|---:|---|---:|---:|
| `soos-daemon` | 12,732 | 50,763 | `dispatcher.rs` 2,603, `config.rs` 1,406, `presence/worker.rs` 1,193, `pipeline.rs` 859, `consensus.rs` 714 | 20 (`tests/it` plus 19 process-global suites) | 32 |
| `soos-gui` | 15,775 | 30,888 | `app.rs` 2,713, `widgets.rs` 1,544, `reveal.rs` 1,270, `feature_control.rs` 1,249, `onboarding.rs` 985, `motion.rs` 829 | 43 (one per file) | 19 |
| `soos-admin-cli` | 10,983 | 22,467 | `gdm.rs` 2,277 (about 960 of them in-source tests), `pam_stack.rs` 1,110 (about 490 tests), `pam_check.rs` 1,101, `network_lock.rs` 1,021, `ir_emitter.rs` 739 | 39 (one per file) | 8 |

Decisions (ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`"): no crate split now
for any of the three; the next build-cost step for `gui` and `admin-cli` is grouping their per-file integration test
binaries into one `tests/it` target each, as PR 6 and PR 7 did for `daemon` and `remote`. Each decision has a reopening
trigger and a named first candidate with its dependency direction (see the ADR).

## 5. Build timings (SPL10)

Two cold pairs of `cargo build --locked --workspace --timings` (dev profile, `RUSTC_WRAPPER` empty so no compiler
cache, `clang` + `mold` linker, 16 threads, separate empty `CARGO_TARGET_DIR`s under `soos-wf/`, through the build
lock, directories deleted afterwards). "Before" is `dfab112f`, "after" this branch. Seconds; `lib` is the library
unit, `bin` the binary unit.

| Run | Total | `soos-remote` lib / bin | `soos-daemon` lib / bin | `soos-gui` lib / bin | `soos-admin-cli` lib / bin | `soos-push-core` | `soos-password-alerts` | Last unit |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| 1 before | 58.3 | 7.3 / 6.1 | 8.3 / 5.3 | 4.5 / 5.7 | 5.0 / 1.0 | 2.3 | 0.9 | `soos-remote` bin |
| 1 after | 82.3 | 13.2 / 15.2 | 9.1 / 5.2 | 8.8 / 9.1 | 5.0 / 4.4 | 2.2 | 1.4 | `soos-remote` bin |
| 2 after | 86.6 | 10.1 / 24.1 | 11.3 / 18.1 | 7.6 / 17.6 | 5.5 / 4.2 | 3.7 | 1.9 | `soos-remote` bin |
| 2 before | 236.4 | 8.0 / 5.7 | 7.6 / 1.3 | 12.9 / 0.5 | 4.1 / 10.9 | 3.3 | 6.1 | `soos-daemon` bin, behind `ort-sys` (164.8 s, prebuilt-binary fetch) |

These figures do not measure the change. The agent box was shared: a stray `soos-setup --setup-script stub.sh` test
process of another worktree held one core at 100% for the whole session and the load average was 11 to 18 when the
second pair started; untouched crates moved as much as the touched ones (`soos-gui` lib 4.5 to 12.9 s), and run 2
"before" spent 165 s fetching the ONNX Runtime binaries. What they do show, in every run where the network was not the
bottleneck: the critical path ends on the `soos-remote` binary, through `soos-ring` and the `soos-remote` library, and
the four application crates each cost 4 to 13 s of library build on one core, far from the single-crate wall that
motivated #671. A move of about 600 lines (3% of `crates/remote/src`) is below this noise; owner-laptop figures, if
wanted, stay a SPL10 item.

## 6. Invariants

- SPL20: the `offline` allow-list grows from 4 to 20 names; the single-source list gains the moved definitions;
  `PUSH_CORE_CONSTANTS` gains the four offline bounds (SPL7).
- SPL14: the `alerts` allow-list grows from 16 to 23 names (`reresolve_with_coverage`, formerly private, is exempt from
  the re-export check like `probe_line_is_root`); the single-source list gains the moved definitions;
  `PASSWORD_ALERTS_CONSTANTS` gains the three lock-screen bounds (SPL7).
- New SPL21 `test_spl21_crate_size_assessment_is_recorded`: the assessment ADR is accepted and gives, per crate, the
  `src/` line count, a decision and a reopening trigger; `AGENTS.md` cites it and no longer leaves `gui` and
  `admin-cli` to be assessed later.
- Planned Contract Migrations (same assertion, new owner): ROA-S3 reads `MAX_NETWORK_STORE_BYTES` and
  `MAX_OFFLINE_INTERVALS` in `crates/push-core/src/lib.rs` (old: `crates/remote/src/lib.rs`); RAC19 reads
  `OfflineState`, `NetworkMonitor` and `OfflineView` in `crates/push-core/src/offline.rs` (old:
  `crates/remote/src/offline.rs`). No assertion is removed or relaxed. ROA-S2 is unchanged and still passes: the bus
  code did not move.

## 7. Tests

No test file under `crates/remote/tests` changes: the offline, lock-screen and push suites (`offline_tests`,
`lock_screen_reresolve_tests`, `journal_scope_tests`, `push_tests`) reach the moved items through the re-exports.

| Package | Result |
|---|---|
| `soos-remote` (`--all-features`, all targets) | 762 passed (lib 3, `it` 716, `log_filter_tests` 1, `process_guard_tests` 2, `ring_server_tests` 40); no test file touched |
| `soos-push-core`, `soos-password-alerts` | 0 tests of their own (contracts SPL20 and SPL14; their code runs under the `soos-remote` suites) |
| `soos-invariants` | 1,349 passed (SPL21 new, SPL7, SPL14 and SPL20 extended, ROA-S3 migrated) |
| `soos-test-fixtures` | 19 passed (`readme_fixture_tests` 7, RAC19 migrated) |

`cargo fmt --all -- --check` is clean and `cargo clippy` over the same packages with `--all-targets --all-features -- -D
warnings` is clean (agent box, shared target, through the build lock).

## 8. TDD

1. Architect: `AI/architect_spec_crate_size_assessment.md` (the cut of section 2, the boundary adaptations, the
   assessment method).
2. Tester: the SPL14, SPL20 and SPL7 extensions and the two path migrations fail before the move (the items are not
   in the new owners yet); SPL21 fails before the ADR and the `AGENTS.md` update.
3. Auditor: no `unwrap`/`expect` added; no logging, tokio, spawn, socket, bus or clock enters either crate; the store
   bounds, the owner-checked atomic write and its lock, the JSON shape and its checks, the lock-screen bounds and the
   `canonicalize`/`metadata` calls are byte-identical; the two widened items are bounded by the allow-lists.
4. Developer: the moves, the re-exports, the two visibility changes.

## 9. Commands

```sh
cargo fmt --all -- --check
cargo clippy --locked -p soos-push-core -p soos-password-alerts -p soos-remote -p soos-invariants -p soos-test-fixtures --all-targets --all-features -- -D warnings
cargo test --locked -p soos-push-core -p soos-password-alerts -p soos-remote -p soos-invariants -p soos-test-fixtures --all-features
```

The full workspace gate runs in CI.
