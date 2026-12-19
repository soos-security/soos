# Walkthrough 455 — Extraction of `soos-companion-identity` from `soos-remote`

- **Date**: 2026-12-19
- **Issue**: GitHub #671 (split part), the next cut of `crates/remote/src` before it passes the 20,000-line threshold
  again (owner decision 2026-12-19: extract now) — **Branch**: `chore/remote-extract-identity`
- **Spec**: `AI/architect_spec_extract_companion_identity.md`, applying `AI/architect_spec_split_remote_daemon.md`
  sections 4–6
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" and 2026-12-19 "Extraction of
  `soos-companion-identity` From `soos-remote`" (the decisions of this change, taken under the owner's standing
  instruction for #671: the safest option, smallest change, no behaviour change)
- **Matrix criteria**: SPL23 (new); SPL1–SPL4 and SPL7 implemented for the new crate; SPL22 migrated (a second
  dependent of `soos-companion-credentials`)

## 1. Context

At `fae93ead` `crates/remote/src` held 19,320 lines, 680 below the threshold of `AGENTS.md` "Crate Granularity".
ADR 2026-12-17 named two next cuts; neither can be taken without an owner decision:

- `config.rs` (1,422 lines) reads `soos_locate::LocateMode`, and LOC-S1 allows only `soos-remote` to depend on
  `soos-locate`. That owner decision was not taken.
- The server core's route modules are one unit with their harness (risk R-D).
- `audit.rs` (1,017 lines, Tokio-free) was measured next: `locate_request` names `soos_locate::LocateOutcome`, the same
  LOC-S1 blocker, and leaving that one function behind would need the private callsite machinery made public.
- `identity.rs` (393) and `challenge.rs` (431) are the request identity: pure checks and a bounded store, no tokio
  besides the monotonic `Instant`, no `pub(crate)` item. Their only links back to the companion were `TailscaleLogin`
  (a 35-line type in `config.rs`) and crate constants. Taken.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/identity.rs` | `crates/companion-identity/src/identity.rs` | rename; `crate::config::TailscaleLogin` becomes `crate::login::TailscaleLogin` |
| `crates/remote/src/challenge.rs` | `crates/companion-identity/src/challenge.rs` | rename; `CHALLENGE_BYTES` and `USER_HANDLE_BYTES` come from `soos_web_crypto` |
| `TailscaleLogin` of `crates/remote/src/config.rs` | `crates/companion-identity/src/login.rs` | verbatim, with its redacted `Debug`; `config.rs` re-exports it |
| `crates/remote/src/lib.rs`: 20 bounds and 1 relation | `crates/companion-identity/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them |
| `crates/remote/tests/it/identity_tests.rs`, `challenge_tests.rs` | `crates/companion-identity/tests/it/` | rename; `use` paths only (section 5) |

The companion's `lib.rs` replaces the two `pub mod` lines by `pub use soos_companion_identity::{challenge, identity};`,
so `auth.rs`, `config.rs`, `self_origin.rs`, `audit.rs`, `server.rs` and every remaining test compile unchanged.
`WEBAUTHN_TIMEOUT_MS == CHALLENGE_TTL_MS` stays in the companion (it mixes a kept and a moved bound).

## 3. Line counts

`wc -l` of every `*.rs`.

| | Before (`fae93ead`) | After |
|---|---:|---:|
| `crates/remote/src` | 19,320 | 18,431 |
| `crates/remote` (all `.rs`, tests included) | 74,427 | 72,469 |
| `crates/companion-identity/src` | — | 954 |
| `crates/companion-identity` (tests included) | — | 2,034 |

The margin below the threshold is 1,569 lines. The next cuts: `config.rs` and `audit.rs` once `LocateMode` and
`LocateOutcome` have a home outside `soos-locate` (one owner decision on LOC-S1 unblocks both), or the server core's
route modules.

## 4. Invariants

- New SPL23 `test_spl23_companion_identity_owns_the_request_identity`: the module and `TailscaleLogin` re-exports, the
  crate's three modules, single definitions in the family, no logging, spawn, file, socket, bus, `soos-locate` or wall
  clock and tokio for `Instant` only, its exact `[dependencies]`, the moved suites in its single `tests/it` target
  (and gone from the companion's), and its single dependent.
- SPL1–SPL4 and SPL7: `EXTRACTED`, `REMOTE_SOOS_DEPS`, `REMOTE_FAMILY_SRC_DIRS`, the SPL4 planted fixture and
  `COMPANION_IDENTITY_CONSTANTS` (20 names) gain the new crate.
- Planned Contract Migrations (spec rule 6), each asserting the same property on the new owner: RBS-S6 and RMC-S4 (an
  allowed soos dependency of the companion, held to the same forbidden list); RMC-S21 (`FORWARDED_FOR_HEADER` and its
  literal defined once in `crates/companion-identity/src/lib.rs`, the companion's `lib.rs` re-exports it and holds no
  literal; `client_hint` is still its only reader in `identity.rs`, `forwarded_source` in `self_origin.rs`); SPL22
  (`soos-companion-identity` admitted as a second dependent of `soos-companion-credentials`); paths in the passkey
  source list (`remote_passkey_contract`), `remote_sources` (`remote_companion_contract`) and `CHALLENGE`
  (`intruder_alarm_contract`); the matrix citations of RMC3, RMC4, RMC26, RMC37 and RNG7 now name the package
  `soos-companion-identity`. No assertion is removed or relaxed.
- `test_business_crates_forbid_unsafe_code` lists `companion-identity` (43 → 44 crates; `project-facts.md` follows,
  ITA48).

## 5. Tests

The two moved suites keep every assertion; only these `use` paths changed (old → new):

| Old | New |
|---|---|
| `soos_remote::config::TailscaleLogin` | `soos_companion_identity::login::TailscaleLogin` |
| `soos_remote::identity::…` | `soos_companion_identity::identity::…` |
| `soos_remote::challenge::…` | `soos_companion_identity::challenge::…` |
| `soos_remote::{FORWARDED_*, FUNNEL_*, MAX_HOST_LEN, MAX_LOGIN_LEN, MAX_PENDING_*}` | `soos_companion_identity::{…}` |
| `soos_remote::CHALLENGE_BYTES` | `soos_web_crypto::CHALLENGE_BYTES` |
| `soos_remote::MAX_WEB_SESSIONS` | `soos_companion_credentials::MAX_WEB_SESSIONS` |

The two `mod` lines left `crates/remote/tests/it/main.rs`; `crates/companion-identity/tests/it/main.rs` declares them,
so the test names keep their `<old_file_stem>::<test name>` form.

| Package | Result |
|---|---|
| `soos-companion-identity` (`--all-features`) | 20 tests (`identity_tests` 18, `challenge_tests` 2), all pass |
| `soos-remote` (`--all-features`, all targets) | 803 tests (823 before, minus the 20 moved), all pass |
| `soos-invariants` | 1,608 tests (SPL23 new), all pass |

## 6. Build timings (SPL10)

Cold `cargo build --locked -p soos-remote --timings`, dev profile, `RUSTC_WRAPPER` empty (no compiler cache), 16
threads, a separate empty `CARGO_TARGET_DIR` per run; "before" is `fae93ead`, "after" this branch. Seconds.

| Run | Total | Critical path | `zbus` | `soos-locate` | `soos-remote` lib | `soos-remote` bin | `soos-companion-identity` |
|---|---:|---|---:|---:|---:|---:|---:|
| before | 14.9 | `zbus` → `soos-locate` → `soos-remote` lib → bin | 2.4 | 0.4 | 2.1 | 3.9 | — |
| after | 20.5 | same | 5.6 | 0.5 | 2.2 | 4.0 | 1.6 (ends at 13.6 s, before `zbus` at 14.3 s) |

The critical path is unchanged and the new crate builds off it, in parallel with `zbus`. The "after" run was taken
under heavier background load (a desktop file indexer scanning the new target directory): every dependency took
about twice as long (`zbus` 2.4 → 5.6 s), so the totals do not compare; the `soos-remote` library unit stayed at
about 2.2 s under that load. As for the earlier extractions, the gain is a smaller unit to recompile on a companion
change, and an identity or challenge change that recompiles a 954-line crate instead.

## 7. Documentation

`Docs/COMPANION_IDENTITY_CRATE.md` (new), `Docs/README.md`, `Docs/REMOTE_COMPANION.md` (source-of-truth list),
`AGENTS.md` (tree and the "Crate Granularity" figures), `AI/ARCHITECTURE.md` (tree and forbid-unsafe list),
`project-facts.md` (crate map, forbid count), the parent spec section 6, the new spec, the ADR, matrix SPL1–SPL4,
SPL7, SPL22, SPL23 and the RMC3, RMC4, RMC26, RMC37 and RNG7 citations.
