# Walkthrough 430 — Extraction of `soos-companion-credentials` from `soos-remote`

- **Date**: 2026-12-17
- **Issue**: GitHub #671 (split part), the next cut of `crates/remote/src` after it passed the 20,000-line threshold
  again — **Branch**: `chore/remote-next-extraction`
- **Spec**: `AI/architect_spec_extract_companion_credentials.md`, applying `AI/architect_spec_split_remote_daemon.md`
  sections 4–6
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" and 2026-12-17 "Extraction of
  `soos-companion-credentials` From `soos-remote`" (the decisions of this change, taken under the owner's standing
  instruction for #671: the safest option, smallest change, no behaviour change)
- **Matrix criteria**: SPL22 (new); SPL1–SPL4 and SPL7 implemented for the new crate; SPL13 migrated (a new dependent
  of `soos-companion-state`, the moved `credentials.rs`)

## 1. Context

Locate-on-request (GitHub #679) and the features merged after it brought `crates/remote/src` to 20,452 lines at
`3c317dd0`, above the 20,000-line threshold of `AGENTS.md` "Crate Granularity". The architect phase measured every
module and looked for a cohesive, Tokio-free domain large enough to land clearly below the threshold (spec section 2):

- `config.rs` (1,405 lines) is the largest pure module, but `LoadedConfig` and `parse_config_with_android` read
  `soos_locate::LocateMode`, and LOC-S1 allows only `soos-remote` to depend on `soos-locate`. Moving it would need a
  relaxed location contract or a split of the parser that makes its private TOML shape public. Not taken.
- `intruder.rs` and `audit.rs` are runtime and logging code; the server core is one unit (risk R-D).
- `credentials.rs`, `passkey_watch.rs`, `enroll.rs` and `websession.rs` (1,396 lines together) are the owner's
  credentials: no tokio besides the monotonic `Instant`, no `pub(crate)` item, and their only links back to the
  companion were the CSPRNG seam and base64url, which `soos-web-crypto` already defines. Taken.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/credentials.rs` | `crates/companion-credentials/src/credentials.rs` | rename; `use` lines only: `crate::auth::RandomSource` and `crate::webauthn::{b64url_decode, b64url_encode}` become their `soos_web_crypto` paths, `MAX_CREDENTIAL_ID_BYTES` and `USER_HANDLE_BYTES` come from `soos_web_crypto` |
| `crates/remote/src/passkey_watch.rs` | `crates/companion-credentials/src/passkey_watch.rs` | rename; `crate::auth::RandomSource` becomes `soos_web_crypto::RandomSource` |
| `crates/remote/src/enroll.rs` | `crates/companion-credentials/src/enroll.rs` | rename; `crate::auth::{RandomError, RandomSource}` becomes `soos_web_crypto::{RandomError, RandomSource}` |
| `crates/remote/src/websession.rs` | `crates/companion-credentials/src/websession.rs` | rename; `crate::webauthn::{…}` becomes `soos_web_crypto::webauthn::{…}` |
| `crates/remote/src/lib.rs`: 16 bounds and 2 relations | `crates/companion-credentials/src/lib.rs` | verbatim with their doc lines; `soos_remote` re-exports them |

`git diff -M` shows the four files as renames (`credentials.rs` 10 changed lines, the other three 2 each). The
companion's `lib.rs` replaces the four `pub mod` lines by
`pub use soos_companion_credentials::{credentials, enroll, passkey_watch, websession};`, so `auth.rs`, `challenge.rs`,
`server.rs`, `audit.rs`, `phone.rs`, `main.rs` and every test compile unchanged. `p256` and `sha2` leave
`crates/remote/Cargo.toml` with the code that used them.

## 3. Line counts

| | Before (`3c317dd0`) | After |
|---|---:|---:|
| `crates/remote/src` | 20,452 | 19,028 |
| `crates/remote` (all `.rs`, tests included) | 74,597 | 73,173 |
| `crates/companion-credentials/src` | — | 1,465 |

The margin below the threshold is 972 lines. The ADR names the next cuts: `config.rs` once `LocateMode` has a home
outside `soos-locate` (an owner decision on LOC-S1), or the server core's route modules.

## 4. Invariants

- New SPL22 `test_spl22_companion_credentials_owns_the_owner_credentials`: the four module re-exports, the crate's four
  modules, single definitions in the family, no logging, spawn, socket, bus or wall clock and tokio for `Instant`
  only, its exact `[dependencies]`, `crates/remote` does not regain `p256` or `sha2`, and its single dependent.
- SPL1–SPL4 and SPL7: `EXTRACTED`, `REMOTE_SOOS_DEPS`, `REMOTE_FAMILY_SRC_DIRS`, the SPL4 planted fixture and
  `COMPANION_CREDENTIALS_CONSTANTS` (16 names) gain the new crate.
- Planned Contract Migrations (spec rule 6), each asserting the same property on the new owner: RBS-S6 (the key set
  loses `p256` and `sha2`, gains `soos-companion-credentials`); RMC-S4 (an allowed soos dependency of the companion,
  held to the same forbidden list as the other extracted crates); RMC-S13 (`p256`, `sha2` and `subtle` from the
  workspace asserted on `crates/companion-credentials`, `base64ct` and `subtle` still on `crates/remote`; the
  `cargo tree` check of the normal tree of `soos-remote` is unchanged and still finds `p256` and `sha2`); RMC-S17 (the
  cookie constants are read in `crates/companion-credentials/src/lib.rs`); the passkey source list of
  `remote_passkey_contract` and `CREDENTIALS` of `remote_direct_biometric_contract` (paths); SPL13 (the
  `FileStamp`/`StoreLock` re-export and the `StoreError` mapping are read in the moved `credentials.rs`, and the
  dependents of `soos-companion-state` admit `soos-companion-credentials`). No assertion is removed or relaxed.
- `test_business_crates_forbid_unsafe_code` lists `companion-credentials` (38 → 39 crates; `project-facts.md` follows,
  ITA48).

## 5. Tests

No test file moves or changes (`git diff -- crates/remote/tests` is empty): the passkey, enrolment and web-session
suites drive the server harness or share `tests/common/` with it (spec rule 4), and run unchanged against the
re-exports.

| Package | Result |
|---|---|
| `soos-remote` (`--all-features`, all targets) | 805 tests listed before and after (`cargo test -- --list`); all pass |
| `soos-companion-credentials` | 0 tests (its contract is SPL22; its code runs under the `soos-remote` suites) |
| `soos-invariants` | 1,467 tests (SPL22 new); on this NixOS host the same 107 setup, install and CI-script tests fail before and after (no `/bin/bash`), every other test passes |

## 6. Build timings (SPL10)

Cold `cargo build --locked -p soos-remote --timings` and `--all-targets --timings`, dev profile, `RUSTC_WRAPPER` empty
(no compiler cache), 24 threads, a separate empty `CARGO_TARGET_DIR` per run; "before" is `3c317dd0` in a detached
worktree, "after" this branch. Seconds.

| Run | Total | Critical path | `soos-remote` lib | `soos-remote` bin | `it` test binary | `soos-companion-credentials` |
|---|---:|---|---:|---:|---:|---:|
| `-p soos-remote`, before | 20.4 | `zbus` → `soos-locate` → `soos-remote` lib → bin | 3.1 | 2.5 | — | — |
| `-p soos-remote`, after | 19.4 | same | 2.8 | 2.5 | — | 0.5 (parallel with `zbus`) |
| `--all-targets`, before | 37.0 | `zbus` → `soos-locate` → `soos-remote` lib → `it` | 3.4 | 3.6 | 18.1 | — |
| `--all-targets`, after | 36.6 | same | 3.2 | 3.5 | 18.0 | 0.5 (parallel with `zbus`) |

The critical path is unchanged; the library unit is about 0.2–0.3 s shorter and the new crate builds off the path.
A move of 7 % of `crates/remote/src` is within run-to-run noise on this machine; the gain is the same as for the
earlier extractions: a smaller unit to recompile on a companion change, and a passkey-store change that recompiles a
1,465-line crate instead.

## 7. Documentation

`Docs/COMPANION_CREDENTIALS_CRATE.md` (new), `Docs/README.md`, `Docs/REMOTE_COMPANION.md` (source-of-truth list and the
`WEB_SESSION_EVICT_IDLE_MS` path), `AGENTS.md` (tree and the "Crate Granularity" figures), `AI/ARCHITECTURE.md` (tree
and forbid-unsafe list), `project-facts.md` (crate map, forbid count), the parent spec section 6, the new spec, the
ADR, matrix SPL1–SPL4, SPL7, SPL13 and SPL22.
