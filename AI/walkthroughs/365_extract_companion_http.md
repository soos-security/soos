# Walkthrough 365 — Extraction of `soos-companion-http` from `soos-remote` (PR 3 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 3 of the sequence in spec section 6 — **Branch**: `chore/extract-companion-http`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answer Q7) and 2026-12-12 "Extraction of
  `soos-companion-http` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL1–SPL9 implemented for this PR; SPL14 partial (the `soos-companion-http` part verified);
  SPL10 partial (agent-box figures only); RMC5, RMC6, RMC29 and RSH10 re-pointed

## 1. Context

`soos-remote` is above the 20,000-line `src/` threshold of `AGENTS.md`. Wave A of the split moves its pure leaves out
first; PR 1 moved the web cryptography (`soos-web-crypto`, walkthrough 356). This PR moves the bounded HTTP/1.1
framing, a clean leaf that imports nothing of the companion besides ten constants, with no behaviour change.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/http.rs` | `crates/companion-http/src/http.rs` | none (100 % rename; `use crate::{…}` now names the new crate root) |
| 10 constants of `crates/remote/src/lib.rs` | `crates/companion-http/src/lib.rs` | verbatim with their doc lines; `lib.rs` re-exports them |
| `crates/remote/tests/http_tests.rs` | `crates/companion-http/tests/http_tests.rs` | `use` lines only (`soos_remote` → `soos_companion_http`, one line re-wrapped by `rustfmt`) |

The ten constants are `MAX_REQUEST_HEAD_BYTES`, `MAX_HEADERS`, `MAX_PATH_LEN`, `RESPONSE_WRITE_TIMEOUT_MS`,
`MAX_AUTH_BODY_BYTES`, `BODY_READ_TIMEOUT_MS`, `MAX_BODY_CHUNKS`, `MAX_CHUNK_SIZE_DIGITS`, `CAMERA_STREAM_BOUNDARY` and
`CAMERA_STREAM_CONTENT_TYPE`. `soos_remote` keeps every moved path (`soos_remote::http` and the ten constants at the
crate root), so every other test file and every module of the companion (`server`, `routes`, `camera`, the ring and
intruder handlers) compile unchanged. The compile-time relations of `crates/remote/src/lib.rs` over the moved
constants stay there.

`crates/remote/Cargo.toml` loses `httparse` and gains `soos-companion-http`. The new crate depends on `tokio` (the
workspace entry, never `process`), `httparse`, `zeroize` and `thiserror`; `[dev-dependencies]` add `tokio` with
`test-util` and `proptest`. `Cargo.lock` gains the package entry only (no new external crate).

## 3. Invariants

- `REMOTE_FAMILY_SRC_DIRS` (`tests/invariants/src/remote_companion_contract.rs`) gains `crates/companion-http/src`, so
  every directory scan of the companion still reads `http.rs` (spec rule 5).
- Path migrations (spec rule 3): the readers of `http.rs` in `remote_security_hardening_contract`,
  `remote_cross_browser_contract`, `remote_android_contract`, `remote_motion_contract` and `remote_camera_contract`
  now read `crates/companion-http/src/http.rs`, the §2.2 module list of `remote_sources()` requires it there, and
  RAN-S5 reads the pinned CSP from `crates/companion-http/tests/http_tests.rs`; their assertions are unchanged.
- Planned Contract Migrations (spec rule 6, ADR item (4)), each asserting the same property on the new owner: RBS-S6
  (`httparse` out of the companion's key set, `soos-companion-http` in), RMC-S4 (allowed soos dependency; the new
  crate is held to the same forbidden list) and the `httparse` workspace pin of
  `test_rmc_manifest_inherits_workspace_keys_and_test_util` (asserted on the new manifest, and absent from every table
  of `crates/remote/Cargo.toml`).
- `crate_split_contract`: the crate joins SPL1–SPL4; SPL7 now checks every extracted crate's moved constants
  (`MOVED_CONSTANTS`); SPL14 is added for this crate's part (the module owned by the new crate and re-exported by the
  companion, `httparse::` used only in `http.rs` and declared by no other manifest, no companion module, `tracing`,
  `zbus` or `tokio::process` in it).
- `test_business_crates_forbid_unsafe_code` lists `companion-http` (21 crates).

## 4. Test counts (SPL6)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `ec63762`) and after:

| Test file | Before (`soos-remote`) | After (`soos-companion-http`) |
|---|---:|---:|
| `http_tests.rs` | 22 | 22 |
| `soos-remote` total | 782 | 760 |
| `soos-remote` + `soos-companion-http` | 782 | 782 (760 + 22) |

Every other `soos-remote` test binary lists the same number of tests before and after.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared 2-core agent box, dev profile, the shared target directory already holding every dependency
(so these are the workspace-crate costs only). The owner-laptop figures of spec rule 9 are still to be recorded.

| Measure | Before | After |
|---|---:|---:|
| `soos-remote` test binaries | 72 | 71 |
| `cargo test --no-run -p soos-companion-http` wall time (sources touched) | — | 1.2 s |

## 6. TDD

Red: the SPL1–SPL4, SPL7 and SPL14 checks name `crates/companion-http` and cannot pass without it. After the move and
the first migrations, `cargo test --locked -p soos-invariants` still failed 8 tests: seven `remote_companion_contract`
tests through the §2.2 module list of `remote_sources()` (which required `crates/remote/src/http.rs`) and RAN-S5
through `HTTP_TESTS` (the CSP pinned in `http_tests.rs`). Both are path pins, migrated to the new paths with their
assertions unchanged (spec rule 3). Green after that: `cargo test --locked -p soos-companion-http --all-features`,
`cargo test --locked -p soos-remote --all-features`, `cargo test --locked -p soos-invariants --all-features` and
`cargo clippy` of the three packages with `--all-targets --all-features -- -D warnings` pass.

## 7. Remaining

PRs 2 and 4–10 of spec section 6 (PR 2 `soos-preview-jpeg` and PR 4 `soos-power-supply` are independent of this one).
The owner-laptop timings of PRs 1 and 3 (SPL10). GitHub #671 stays open.
