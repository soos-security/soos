# Walkthrough 356 — Extraction of `soos-web-crypto` from `soos-remote` (PR 1 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 1 of the sequence in spec section 6 — **Branch**: `chore/extract-web-crypto`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answers Q5, Q7) and 2026-12-12 "Extraction
  of `soos-web-crypto` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL11 verified; SPL1–SPL9 implemented for this PR; SPL10 partial (agent-box figures only);
  RMC30, RMC31, RMC38 and RAN10 re-pointed

## 1. Context

`soos-remote` holds about 26,000 lines of `src/` and is above the 20,000-line split threshold of `AGENTS.md`. Wave A
of the split moves the pure leaves out first. This PR moves the most generic-heavy one: the WebAuthn verifier, the
Web Push cryptography and the CSPRNG seam, with no behaviour change.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/webauthn.rs` | `crates/web-crypto/src/webauthn.rs` | none (100 % rename) |
| `crates/remote/src/webpush.rs` | `crates/web-crypto/src/webpush.rs` | one import line (`crate::auth::RandomSource` → `crate::random::RandomSource`) |
| `RandomSource`, `RandomError`, `system_random` in `crates/remote/src/auth.rs` | `crates/web-crypto/src/random.rs` | verbatim; `auth.rs` re-exports them |
| 13 constants of `crates/remote/src/lib.rs` | `crates/web-crypto/src/lib.rs` | verbatim with their doc lines; `lib.rs` re-exports them |
| generic part of `crates/remote/tests/common/passkey.rs` and the phone side of `tests/common/push.rs` | `crates/web-crypto/src/soft_authenticator.rs` (feature `soft-authenticator`) | verbatim; `decrypt_json` names `serde_json::Value` (the module already imports CBOR's `Value`) and `ua_keys` calls `crate::webpush` |
| `crates/remote/tests/{webauthn_tests,android_webauthn_tests,webpush_tests}.rs` | `crates/web-crypto/tests/` | `use` lines only |

`soos_remote` keeps every moved path (`soos_remote::webauthn`, `soos_remote::webpush`,
`soos_remote::auth::{RandomSource, RandomError, system_random}`, the 13 constants at the crate root), so the 67 test
files that stay compile unchanged. The compile-time relations of `crates/remote/src/lib.rs` that use the moved
constants (for example `MAX_AUTH_BODY_BYTES` against the WebAuthn bounds) stay there.

`crates/remote/Cargo.toml` loses `ciborium`, `getrandom`, `hmac` and `aes-gcm` and gains `soos-web-crypto` (and, in
`[dev-dependencies]` only, `soos-web-crypto` with `soft-authenticator`). The new crate depends on `p256`, `sha2`,
`ciborium`, `getrandom`, `base64ct`, `subtle`, `hmac`, `aes-gcm`, `zeroize`, `serde`, `serde_json`, `thiserror` and
`soos-push-protocol`; no Tokio, no `zbus`. `Cargo.lock` gains the package entry only (no new external crate).

## 3. Invariants

- `remote_family_rust_files()` (`tests/invariants/src/remote_companion_contract.rs`) replaces every directory scan of
  `crates/remote/src` in ten invariant modules (spec rule 5). It reads `crates/remote/src` and
  `crates/web-crypto/src`, leaving out only the test-only `soft_authenticator.rs` (fixtures, never scanned before the
  move either).
- `crate_split_contract` gains SPL1 (registration), SPL2 (dependency edges, read from the manifests), SPL3 (no adapter
  dependency), SPL4 (no direct scan of `crates/remote/src` left; a pattern planted in a fixture tree of the extracted
  crate is caught), SPL7 (constants single-sourced and re-exported) and SPL11 (the crate owns the web cryptography,
  `getrandom::fill` only in `random.rs`, the four departed dependencies absent from every table of
  `crates/remote/Cargo.toml`, `soft-authenticator` only in `[dev-dependencies]`).
- Planned Contract Migrations (spec rule 6, ADR 2026-12-12 item (5)), each asserting the same property on the new
  owner: RBS-S6, RMC-S4, RMC-S13, RMC-S16, RMC-S23, RMC-S32, RMC-S36, RMC-S37. RMC-S21 now matches the companion's
  `lib.rs` by its full path, because the family has two `lib.rs` files; its assertions are unchanged.
- `test_business_crates_forbid_unsafe_code` lists `web-crypto` (19 crates).

## 4. Test counts (SPL6)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `2d5e3e4`) and after:

| Test file | Before (`soos-remote`) | After (`soos-web-crypto`) |
|---|---:|---:|
| `webauthn_tests.rs` | 9 | 9 |
| `android_webauthn_tests.rs` | 3 | 3 |
| `webpush_tests.rs` | 6 | 6 |
| `soos-remote` total | 800 | 782 |
| `soos-remote` + `soos-web-crypto` | 800 | 800 (782 + 18) |

Every other `soos-remote` test binary lists the same number of tests before and after.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared 2-core agent box, dev profile, sources touched before each run, the shared target directory
already holding every dependency (so these are the workspace-crate costs only). The owner-laptop figures of spec rule 9
(`cargo build --timings --workspace --all-targets` critical path, one-line rebuild of `server.rs`) are still to be
recorded.

| Measure | Before | After |
|---|---:|---:|
| `cargo test --no-run -p soos-remote` wall time | 108 s | 94 s |
| `soos-remote` test binaries | 73 | 70 |
| `cargo test --no-run -p soos-web-crypto` wall time | — | 2 s |

## 6. TDD

Red: the new SPL checks read `crates/web-crypto` and cannot pass without it. After the move and before the contract
migrations, `cargo test --locked -p soos-invariants` failed 12 tests (the passkey and Web Push contracts on the old
paths and manifests, the docs index, and the matrix citations of the moved tests). Green after the migrations listed
in section 3, the matrix re-pointing and the `Docs/README.md` entry. `cargo test --locked -p soos-web-crypto
--all-features`, `cargo test --locked -p soos-remote --all-features`, `cargo test --locked -p soos-invariants
--all-features` and `cargo clippy` of the three packages with `-D warnings` pass.

## 7. Remaining

PRs 2–10 of spec section 6. The owner-laptop timings of this PR (SPL10). GitHub #671 stays open.
