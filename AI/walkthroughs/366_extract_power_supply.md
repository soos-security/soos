# Walkthrough 366 — Extraction of `soos-power-supply` from `soos-remote` (PR 4 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 4 of the sequence in spec section 6 — **Branch**: `chore/extract-power-supply`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answers Q5, Q7) and 2026-12-12 "Extraction
  of `soos-power-supply` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL1–SPL9 and SPL14 implemented for this PR; SPL10 partial (agent-box figures only); RBS2–RBS7
  re-pointed

## 1. Context

`soos-remote` is above the 20,000-line `src/` threshold of `AGENTS.md`. Wave A of the split moves the clean leaves out.
This PR moves the battery level's power-supply reader, a leaf that imports only constants of the companion, with no
behaviour change. It follows the pattern of PR 1 (`soos-web-crypto`, walkthrough 356).

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/battery.rs` | `crates/power-supply/src/battery.rs` | none (100 % rename) |
| 8 constants of `crates/remote/src/lib.rs` and their 3 pure compile-time relations | `crates/power-supply/src/lib.rs` | verbatim with their doc lines; `lib.rs` re-exports the constants |
| `crates/remote/tests/common/battery.rs` | `crates/power-supply/src/fake_sysfs.rs` (feature `fake-sysfs`) | module header (doc and lint allow-list of a test-only library module) and one import line (`soos_remote::battery` → `crate::battery`) |
| `crates/remote/tests/battery_tests.rs` | `crates/power-supply/tests/battery_tests.rs` | `use` lines only |

`soos_remote` keeps every moved path (`soos_remote::battery`, the 8 constants at the crate root), and
`crates/remote/tests/common/battery.rs` now re-exports `soos_power_supply::fake_sysfs`, so every test file that stays,
`battery_server_tests.rs` included, compiles unchanged. `BATTERY_SAMPLE_INTERVAL_MS < SSE_KEEPALIVE_MS` and
`BATTERY_READ_TIMEOUT_MS < RUNTIME_SHUTDOWN_TIMEOUT_MS` stay in `crates/remote/src/lib.rs`, with
`RUNTIME_SHUTDOWN_TIMEOUT_MS`.

`crates/remote/Cargo.toml` gains `soos-power-supply` (and, in `[dev-dependencies]` only, `soos-power-supply` with
`fake-sysfs`); it loses nothing, since every dependency is still used by the companion. The new crate depends on
`tokio`, `nix`, `serde` and, only under `fake-sysfs`, `tempfile`; no `zbus`, no logging, no soos crate. `Cargo.lock`
gains the package entry only (no new external crate).

## 3. Invariants

- `REMOTE_FAMILY_SRC_DIRS` (`tests/invariants/src/remote_companion_contract.rs`) gains `crates/power-supply/src`, and
  `REMOTE_FAMILY_TEST_ONLY_FILES` gains the test-only `fake_sysfs.rs` (fixtures that were in `tests/common/` and never
  scanned). Every family scan (RBS-S2, RBS-S3, RMC-S16, …) now reads the reader in its new place.
- `crate_split_contract`: the new crate joins `EXTRACTED` (SPL1–SPL3) and the SPL4 fixture (a pattern planted in
  `crates/power-supply/src` is caught; a planted `fake_sysfs.rs` is not production code); SPL7 is table-driven over
  every extracted crate's constants; `test_spl14_power_supply_owns_the_power_supply_reader` checks that the reader and
  its tests moved, the re-export, the absence of `zbus`/`tracing`/`httparse`/other soos crates, and that `fake-sysfs`
  is non-default, gated, backed by an optional `tempfile` and enabled only from `[dev-dependencies]`.
- Planned Contract Migrations (spec rule 6, ADR item (4)), each asserting the same property on the new owner: RBS-S1,
  RBS-S3, RBS-S6, RBS-S7 (`remote_battery_contract`) and RMC-S4 (`remote_companion_contract`). No assertion is
  removed or relaxed.
- `test_business_crates_forbid_unsafe_code` lists `power-supply`.
- `soos-test-fixtures::readme_fixture_tests` reads the `BatteryView` field list from
  `crates/power-supply/src/battery.rs` (path migration only; the assertion is unchanged).

## 4. Test counts (SPL6)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `ec63762`) and after:

| Test file | Before (`soos-remote`) | After |
|---|---:|---:|
| `battery_tests.rs` | 18 | 18 (`soos-power-supply`) |
| `battery_server_tests.rs` | 13 | 13 (`soos-remote`, unchanged file) |

Every other `soos-remote` test binary is unchanged; `soos-remote` loses one test binary.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared agent box, dev profile, the shared target directory already holding every dependency:
`cargo test --no-run -p soos-power-supply` builds the crate and its single test binary without `zbus` or the companion
server. The owner-laptop figures of spec rule 9 (`cargo build --timings --workspace --all-targets` critical path,
`cargo test --no-run -p soos-remote`, one-line rebuild of `server.rs`) are still to be recorded, as for PR 1.

## 6. TDD

Red: the extended SPL checks, the family scan and the migrated RBS contracts read `crates/power-supply` and cannot pass
without it. Green after the move, the facade re-exports, the matrix re-pointing and the documentation:
`cargo test --locked -p soos-power-supply --all-features`, `cargo test --locked -p soos-remote --all-features`,
`cargo test --locked -p soos-invariants --all-features` and `cargo clippy` of the three packages with `-D warnings`
pass.

## 7. Remaining

PRs 2, 3 and 5–10 of spec section 6. The owner-laptop timings of PRs 1 and 4 (SPL10). GitHub #671 stays open.
