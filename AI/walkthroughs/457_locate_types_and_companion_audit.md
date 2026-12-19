# Walkthrough 457 — Pure locate types in `soos-locate-types` and extraction of `soos-companion-audit`

- **Date**: 2026-12-19
- **Issue**: GitHub #671 (split part), the next cut of `crates/remote/src`; owner decision of 2026-12-19 on LOC-S1
  — **Branch**: `chore/remote-extract-config-audit`
- **Spec**: `AI/architect_spec_extract_companion_audit.md`, applying `AI/architect_spec_split_remote_daemon.md`
  sections 4–6
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" and 2026-12-19 "Pure Locate Types in
  `soos-locate-types` and Extraction of `soos-companion-audit` From `soos-remote`" (the owner's LOC-S1 decision, and
  the open points decided under the owner's standing instruction for #671: the safest option, smallest change, no
  behaviour change)
- **Matrix criteria**: LOC-S11 and SPL24 (new); SPL1–SPL4 implemented for the new companion crate; LOC-S1, LOC-S3,
  LOC-S5, SPL22, SPL23 migrated

## 1. Context

Walkthrough 455 left `crates/remote/src` at 18,431 lines and found `config.rs` and `audit.rs` blocked by LOC-S1 (only
`soos-remote` may depend on `soos-locate`): they name `soos_locate::LocateMode` and `soos_locate::LocateOutcome`. The
owner decided: move the pure `soos-locate` types into a small I/O-free crate re-exported at the old paths, keep LOC-S1
for `soos-locate` itself, pin the new crate with an invariant, then move `config.rs` and/or `audit.rs` out.

## 2. The types crate

`crates/locate-types` (`soos-locate-types`, one file, `thiserror` only) defines `LocateMode`, `LocateError` and
`LocateOutcome`, moved verbatim from `crates/locate/src/lib.rs`. `soos-locate` re-exports the three
(`pub use soos_locate_types::{LocateError, LocateMode, LocateOutcome};`), so `soos_locate::LocateMode` and the other
former paths still resolve, and keeps `Fix`, `GateRefusal`, the gate, the source seam, the GeoClue2 adapter, the mock,
the constants and `impl From<GateRefusal> for LocateOutcome` (the orphan rule allows it there: `GateRefusal` is
local). Two adaptations, no behaviour change:

- `LocateOutcome::of(&Result<Fix, LocateError>)` became `of<T>(&Result<T, LocateError>)`, so the types crate never
  names the position type. The only caller (`server/locate_handlers.rs`) still passes `&Result<Fix, LocateError>`;
  the mapping is identical.
- The doc links to `LOCATE_DEADLINE_MS` and `LOCATE_MIN_INTERVAL_MS`, which stay in `soos-locate`, became plain code
  text.

## 3. Which companion file moved, and why one crate per domain

| Candidate | Lines | Verdict |
|---|---:|---|
| `audit.rs` | 1,017 | moved: its only outside reads are `PathClass`, `PasskeySetChange`, the intruder sources and now `soos_locate_types::LocateOutcome`; no crate constant, no `pub(crate)` item, no tokio |
| `config.rs` | 1,392 | kept: it reads about 30 crate constants, among them `BUILT_IN_ANDROID_CERT_FINGERPRINT`, the release-signing pin that two scripts, `Docs/RELEASING.md` 2.7 and the release-signing contracts read from `crates/remote/src/lib.rs`; the owner decided on 2026-12-19 to keep it in `soos-remote` and not to move the pin (section 10) |

The two files are different domains (the `remote.toml` file against the audit log lines), share no item and have
different dependency sets, so they would get one crate each; only the audit crate is created now.

## 4. What moved

| From | To | Change |
|---|---|---|
| `crates/locate/src/lib.rs`: `LocateMode`, `LocateError`, `LocateOutcome` | `crates/locate-types/src/lib.rs` | verbatim, except `LocateOutcome::of` generic and two doc links (section 2) |
| `crates/remote/src/audit.rs` | `crates/companion-audit/src/audit.rs` | rename; `use` lines only: `crate::identity::PathClass` → `soos_companion_identity::identity::PathClass`, `crate::passkey_watch::PasskeySetChange` → `soos_companion_credentials::passkey_watch::PasskeySetChange`, `soos_locate::LocateOutcome` → `soos_locate_types::LocateOutcome` |

The companion's `lib.rs` replaces `pub mod audit;` by `pub use soos_companion_audit::audit;`, so every caller
(`server.rs`, `alerts.rs`, `camera.rs`, `push.rs`, `intruder.rs`, `offline.rs`, the intruder, locate and ring handlers) and every
test compile unchanged. Each audit callsite keeps the literal target `soos_remote::audit`: the fixed service filter
and the journal lines are byte-for-byte the same. The `module_path!()` and `file!()` metadata now name the new crate;
the service's `tracing_subscriber::fmt` output never prints them.

## 5. Line counts

`wc -l` of every `*.rs`.

| | Before (`cf47be97`) | After |
|---|---:|---:|
| `crates/remote/src` | 18,431 | 17,415 |
| `crates/remote` (all `.rs`, tests included) | 72,469 | 71,453 |
| `crates/locate/src` | 760 | 646 |
| `crates/locate-types/src` | — | 139 |
| `crates/companion-audit/src` (no tests) | — | 1,033 |

The margin below the threshold is 2,585 lines.

## 6. Invariants

- New LOC-S11 `test_loc_s11_types_crate_has_no_io_dependency`: `thiserror` only, no feature, dev or build table, no
  file, environment, network, process, log, runtime or bus, one file with exactly the three enums and no coordinate
  type, `#![forbid(unsafe_code)]`, the re-export in `soos-locate` and no second definition there, crate page, README
  entry and matrix row.
- New SPL24 `test_spl24_companion_audit_owns_the_audit_lines`: the module re-export, the crate's single module and no
  constant, no audit callsite or target defined again in the family, every callsite keeps the target
  `soos_remote::audit`, no tokio, process, bus, `soos_remote::` (outside that target literal), `soos_locate::`, file,
  socket, spawn, environment or wall clock, exact `[dependencies]`, no test target, single dependent.
- SPL1–SPL4: `EXTRACTED`, `REMOTE_SOOS_DEPS`, `REMOTE_FAMILY_SRC_DIRS` and the SPL4 planted fixture gain the audit
  crate.
- Planned Contract Migrations (spec rule 6), each asserting the same property on the new owner:
  - LOC-S1: `soos-locate-types` joins the dependency set of `soos-locate`; the consumer scan matches the exact key
    `soos-locate` (a prefix match would count `soos-locate-types`); only `soos-remote` depends on `soos-locate`.
  - LOC-S3: the "no variant carries data" check reads `crates/locate-types/src/lib.rs`.
  - LOC-S5: the companion files that name the identifier `soos_locate` (word-bounded, section 11) are `config.rs`, `main.rs`, `server.rs` and
    `server/locate_handlers.rs` (the audit file left); the audit file is the only one naming `soos_locate_types`;
    `locate_request` takes `soos_locate_types::LocateOutcome`.
  - SPL22, SPL23: `soos-companion-audit` is admitted as a further dependent of `soos-companion-credentials` and
    `soos-companion-identity`.
  - IA1b: `crates/companion-audit/Cargo.toml` joins the consumers of `soos-intruder`.
  - RBS-S6, RMC-S4: `soos-companion-audit` is an allowed soos dependency of `crates/remote`, held to the same
    forbidden list as the other extracted crates.
  - The audit path (`crates/remote/src/audit.rs` → `crates/companion-audit/src/audit.rs`) in RCAT
    (`remote_reach_contract`), ROA-S3 (`remote_offline_contract`), RMC-S25 (`remote_alerts_contract`), RNG-S11
    (`remote_ring_contract`, `AUDIT_RS`), RLC-S3 (`remote_camera_contract`) and RMC-S37 (`remote_push_contract`).

  No assertion is removed or relaxed.
- `test_business_crates_forbid_unsafe_code` lists `companion-audit` and `locate-types` (`project-facts.md`: 44 → 46).

## 7. Tests

No test file changed outside `tests/invariants`; no suite moved (`log_filter_tests` checks the companion's own
service filter, every other suite that observes an audit line drives the server harness).

| Package | Result |
|---|---|
| `soos-locate` (`--all-features`, all targets) | 8 tests, all pass |
| `soos-locate-types`, `soos-companion-audit` | build, no tests (doctests: none) |
| `soos-remote` (`--all-features`, all targets) | 803 tests (lib 3, `it` 757, `log_filter_tests` 1, `process_guard_tests` 2, `ring_server_tests` 40), all pass, unchanged |
| `soos-invariants` (lib) | 1,610 tests (LOC-S11 and SPL24 new), all pass |

Checks: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`,
`cargo deny --locked check`, and `ORT_SKIP_DOWNLOAD=1 cargo check --target i686-unknown-linux-gnu` of the four touched
crates, all clean.

## 8. Build timings (SPL10)

Cold `cargo build --locked -p soos-remote --timings`, dev profile, `RUSTC_WRAPPER` empty, 16 threads, a separate
empty `CARGO_TARGET_DIR` per run; "before" is `cf47be97`, "after" this branch. Seconds.

| Run | Load average at start | Total | Critical path | `zbus` | `soos-locate` | `soos-remote` lib | `soos-remote` bin | `soos-companion-audit` | `soos-locate-types` |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|
| before | 3.4 | 15.6 | `zbus` → `soos-locate` → `soos-remote` lib → bin | 3.4 | 1.4 | 3.1 | 2.4 | — | — |
| after | 4.8 | 18.9 | same | 4.3 | 1.2 | 3.5 | 2.4 | 0.6 (ends at 10.8 s, before `zbus` at 13.0 s) | 0.1 |

The critical path is unchanged; both new crates build off it, before `zbus` ends. The "after" run had more
background load (another worktree's build): `zbus` alone took 0.9 s longer, so the totals do not compare. The gain is
a smaller unit to recompile on a companion change, and an audit change that recompiles a 1,033-line crate instead.

## 9. Documentation

`Docs/LOCATE_TYPES_CRATE.md` and `Docs/COMPANION_AUDIT_CRATE.md` (new), `Docs/README.md`, `Docs/LOCATE_CRATE.md`,
`Docs/COMPANION_IDENTITY_CRATE.md` (dependents, what stays), `Docs/REMOTE_COMPANION.md` (source-of-truth list),
`AGENTS.md` (tree and the "Crate Granularity" figures, refreshed with `wc -l`), `AI/ARCHITECTURE.md` (tree and
forbid-unsafe list), `project-facts.md` (crate map, forbid count), the parent spec section 6, the new spec, the ADR,
matrix SPL1–SPL4, SPL7 (no constant moved), SPL22, SPL23, SPL24, LOC-S1, LOC-S3, LOC-S5 and LOC-S11.

## 10. Owner decision on `config.rs`

The owner decided on 2026-12-19 that `config.rs` (1,392 lines) stays in `soos-remote`: the Android release pin
`BUILT_IN_ANDROID_CERT_FINGERPRINT` (and `ANDROID_APP_PACKAGE`) stays in `crates/remote/src/lib.rs`, where the
release scripts, `Docs/RELEASING.md` 2.7 and the release-signing and setup contracts read it. The next cut, when the
companion grows again, is the server core's route modules.

## 11. Review follow-up

LOC-S5 matches the identifier `soos_locate` with word boundaries (`names_soos_locate`), so `use soos_locate;` and
`use soos_locate as x;` still count while `soos_locate_types` does not; the planted cases are pinned by
`test_loc_s5_identifier_match_is_word_bounded`.
