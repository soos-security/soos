# Architect Spec — Extraction of `soos-companion-credentials` From `soos-remote` (GitHub #671)

Status: implemented on `chore/remote-next-extraction` (ADR 2026-12-17 "Extraction of `soos-companion-credentials`
From `soos-remote`", walkthrough 430). Parent spec: `AI/architect_spec_split_remote_daemon.md` (rules of section 5
apply unchanged). Decided under the owner's standing instruction for #671: the safest option, smallest change, no
behaviour change.

## 1. Problem

At `3c317dd0` `crates/remote/src` holds 20,452 lines (`wc -l` of every `*.rs`), above the 20,000-line threshold of
`AGENTS.md` "Crate Granularity". The target is clearly below it, about 19,000 lines, so the next feature does not
reopen the split.

## 2. Candidates measured

| Candidate | `src/` lines | Verdict |
|---|---:|---|
| `config.rs` (`remote.toml` parsing) with `identity::is_valid_host_name` | ~1,420 + ~30 constants | rejected: `LoadedConfig` and `parse_config_with_android` read `soos_locate::LocateMode`, and LOC-S1 allows only `soos-remote` to depend on `soos-locate`; splitting the parser would widen its private TOML shape to a public API |
| `intruder.rs` | 1,184 | rejected: the tokio runtime of the alarm (tasks, channels, timers), not a pure domain |
| `audit.rs` | 1,017 | rejected: its whole purpose is emitting `tracing` events; it names `identity::PathClass` |
| `server.rs` route modules | — | rejected: risk R-D of the parent spec (one unit with its harness) |
| `credentials.rs` + `passkey_watch.rs` + `enroll.rs` + `websession.rs` | 1,396 + 16 constants | **chosen** |

## 3. Cut

The new business crate `crates/companion-credentials` (`soos-companion-credentials`) takes four modules whole:

| Module | Lines | Reads (outside the module) |
|---|---:|---|
| `credentials` (passkey store file and cache) | 571 | `soos-companion-state`, `soos-web-crypto` (CSPRNG seam, base64url, `MAX_CREDENTIAL_ID_BYTES`, `USER_HANDLE_BYTES`), `passkey_watch`, `p256`, `sha2` |
| `passkey_watch` (passkey-set baseline watch) | 227 | `soos-companion-state`, `soos-web-crypto` (CSPRNG seam) |
| `enroll` (one-time enrolment code and code file) | 269 | `soos-companion-state`, `soos-web-crypto` (CSPRNG seam), `sha2` |
| `websession` (Funnel web sessions) | 329 | `soos-web-crypto` (base64url), `sha2`, `subtle`, tokio `Instant`, `nix` kernel clocks |
| Constants (crate root) | — | the 16 bounds they read and their two relations |

No item of the four modules is `pub(crate)`, so no visibility changes; only `use` lines change. `soos_remote`
re-exports the four modules and the 16 bounds at their former paths. Stays in `soos-remote`: `auth.rs`,
`challenge.rs`, the server, `main.rs` (`enroll-code`, `phone`), `audit.rs`, and the relations that mix kept and moved
bounds.

## 4. Invariants touched

- Business crate: `#![forbid(unsafe_code)]`, listed in `test_business_crates_forbid_unsafe_code`.
- No logging, spawn, socket, bus or wall clock in the crate; tokio for `Instant` only (SPL22).
- The secret-bearing types keep their redacted or absent `Debug`; nothing logs; file formats, the cookie and every
  bound unchanged; re-exports keep every former public path (spec rule 2).
- `p256` and `sha2` leave `crates/remote/Cargo.toml`; the normal tree of `soos-remote` still contains both.

## 5. Contract (tests first)

- SPL1–SPL4, SPL7: the new crate joins `EXTRACTED`, `REMOTE_SOOS_DEPS`, the family scan (with a planted fixture) and
  `COMPANION_CREDENTIALS_CONSTANTS`.
- SPL22 (new): module re-exports, the crate's four modules, single definitions, forbidden constructs, exact
  dependencies, `p256`/`sha2` not regained by `crates/remote`, single dependent.
- Planned Contract Migrations (same property, new owner): RBS-S6, RMC-S4, RMC-S13, RMC-S17, the passkey source list,
  `remote_direct_biometric_contract::CREDENTIALS`, SPL13 (re-export, mapping, dependents).

## 6. Acceptance

`cargo test -p soos-remote --all-features` keeps its test count (805); `cargo test -p soos-invariants` is green apart
from the known host-only failures; `crates/remote/src` is about 19,000 lines.
