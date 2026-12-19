# Architect Spec — Extraction of `soos-companion-identity` From `soos-remote` (GitHub #671)

Status: implemented on `chore/remote-extract-identity` (ADR 2026-12-19 "Extraction of `soos-companion-identity` From
`soos-remote`", walkthrough 455). Parent spec: `AI/architect_spec_split_remote_daemon.md` (rules of section 5 apply
unchanged). Owner decision 2026-12-19: do the next extraction now; the open points were decided under the owner's
standing instruction for #671: the safest option, smallest change, no behaviour change.

## 1. Problem

At `fae93ead` `crates/remote/src` holds 19,320 lines (`wc -l` of every `*.rs`), 680 below the 20,000-line threshold
of `AGENTS.md` "Crate Granularity". The next feature of the companion would pass it again.

## 2. Candidates measured

| Candidate | `src/` lines | Verdict |
|---|---:|---|
| `config.rs` (`remote.toml` parsing), first cut named by ADR 2026-12-17 | 1,422 | rejected: still blocked on the owner decision that ADR names: `LoadedConfig` and `parse_config_with_android` read `soos_locate::LocateMode`, and LOC-S1 allows only `soos-remote` to depend on `soos-locate` |
| `server.rs` route modules, second cut named by ADR 2026-12-17 | — | rejected: risk R-D of the parent spec (one unit with its harness) |
| `audit.rs` | 1,017 | rejected: `locate_request` names `soos_locate::LocateOutcome` (the same LOC-S1 blocker) and the intruder lines name `soos_intruder`; keeping `locate_request` behind would need the private callsite machinery made public |
| `intruder.rs`, `push.rs`, `alerts.rs`, `offline.rs` | 748–1,442 | rejected: tokio runtime glue (tasks, channels, timers) |
| `identity.rs` + `challenge.rs` + `TailscaleLogin` of `config.rs` | 824 + ~35 + 20 constants | **chosen** |

`auth.rs` (920) stays: it holds the limiter semaphores and the passkey ceremonies and reads the credential store, the
verifier and the web sessions; moving it would pull the authorization core with it.

## 3. Cut

The new business crate `crates/companion-identity` (`soos-companion-identity`) takes:

| Module | Lines | Reads (outside the module) |
|---|---:|---|
| `identity` (host, identity and Funnel checks, tailnet caller, client hint) | 393 | `login`, the header constants, `thiserror` |
| `challenge` (bounded, single-use WebAuthn challenge store) | 431 | `identity`, the challenge bounds, `soos-web-crypto` (`CHALLENGE_BYTES`, `USER_HANDLE_BYTES`), `subtle`, tokio `Instant` |
| `login` (`TailscaleLogin`, moved verbatim out of `config.rs`) | ~40 | `MAX_LOGIN_LEN` |
| Constants (crate root) | — | the 20 bounds they read (`MAX_ALLOWED_LOGINS` with them, a factor of `MAX_PENDING_TAILNET_CHALLENGES`) and the relation `MAX_LOGIN_CHALLENGES_PER_HINT < MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`; `MAX_WEB_SESSIONS` from `soos-companion-credentials` |

No item of the two modules is `pub(crate)`, so no visibility changes; only `use` lines change. `soos_remote`
re-exports `identity`, `challenge` and the 20 bounds at their former paths, `config` re-exports `TailscaleLogin`.
Stays in `soos-remote`: `auth.rs`, `config.rs`, `self_origin.rs`, `audit.rs`, the server, and
`WEBAUTHN_TIMEOUT_MS == CHALLENGE_TTL_MS`.

## 4. Invariants touched

- Business crate: `#![forbid(unsafe_code)]`, listed in `test_business_crates_forbid_unsafe_code`.
- No logging, spawn, file, socket, bus, `soos-locate` or wall clock in the crate; tokio for `Instant` only (SPL23).
- `TailscaleLogin` keeps its redacted `Debug` (RC-5); every comparison of challenge bytes stays constant time; every
  bound unchanged; re-exports keep every former public path (spec rule 2).

## 5. Contract (tests first)

- SPL1–SPL4, SPL7: the new crate joins `EXTRACTED`, `REMOTE_SOOS_DEPS`, the family scan (with a planted fixture) and
  `COMPANION_IDENTITY_CONSTANTS`.
- SPL23 (new): module re-exports, the crate's three modules, single definitions, forbidden constructs, exact
  dependencies, the moved suites in its single `tests/it` target, single dependent.
- Planned Contract Migrations (same property, new owner): RBS-S6 and RMC-S4 (a new allowed soos dependency of the
  companion), RMC-S21 (`FORWARDED_FOR_HEADER` defined once in `crates/companion-identity/src/lib.rs`, the companion's
  `lib.rs` only re-exports it), SPL22 (`soos-companion-identity` is a second dependent of
  `soos-companion-credentials`), the passkey source list of `remote_passkey_contract`, `remote_sources` of
  `remote_companion_contract` and `CHALLENGE` of `intruder_alarm_contract` (paths), the matrix citations of RMC3,
  RMC4, RMC26, RMC37 and RNG7 (package qualifier).

## 6. Acceptance

`identity_tests` and `challenge_tests` (20 tests) pass in `soos-companion-identity` with their assertions unchanged;
`soos-remote` keeps every other test (803); `cargo test -p soos-invariants` is green; `crates/remote/src` is about
18,430 lines.
