# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `chore/remote-extract-identity`
- **Base (merge-base)**: `fae93ead`
- **Reviewed-Diff-Fingerprint**: `03836682df59db5740c07a3e73cf09a5bbc5007dde3b5d3cace53fb4edbedd56`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_extract_companion_identity.md`, `AI/architect_spec_split_remote_daemon.md`, `AI/walkthroughs/455_extract_companion_identity.md`, `Cargo.lock`, `Cargo.toml`, `Docs/COMPANION_IDENTITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `crates/companion-identity/Cargo.toml`, `crates/companion-identity/src/{lib,login,identity,challenge}.rs`, `crates/companion-identity/tests/it/{main,identity_tests,challenge_tests}.rs`, `crates/remote/Cargo.toml`, `crates/remote/src/{config,lib}.rs`, `crates/remote/tests/it/main.rs`, `tests/invariants/src/{crate_split_contract,intruder_alarm_contract,lib,remote_battery_contract,remote_companion_contract,remote_passkey_contract}.rs`

## 1. Executive Summary

Pure code move of the request identity of `soos-remote` (`identity.rs`, `challenge.rs`,
`TailscaleLogin`, 20 bounds) into the new crate `soos-companion-identity` (GitHub #671). With
rename detection (`git diff -M`) `identity.rs` differs from `fae93ead:crates/remote/src/identity.rs`
by one `use` line (`crate::config::TailscaleLogin` -> `crate::login::TailscaleLogin`) and
`challenge.rs` only by its import block (`CHALLENGE_BYTES`, `USER_HANDLE_BYTES` now imported from
`soos_web_crypto`, where `soos-remote` already re-exported them from). `TailscaleLogin` (struct,
`parse`, `as_str`, redacted `Debug`) is byte-identical to the removed definition, and `config.rs`
re-exports it instead of duplicating it. All 20 constants keep their values and expressions; the
compile-time relation `MAX_LOGIN_CHALLENGES_PER_HINT < MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`
moved with them. No behaviour change, no visibility widening (all moved items were already `pub`;
no `pub(crate)` item had to be opened). Only documentation-comment inaccuracies were found.

## 2. Test Changes

Mechanical listing of the frozen patch (no rename detection) shows the full deletion of
`crates/remote/tests/it/{identity_tests,challenge_tests}.rs`; with `git diff -M` both files are
renames (98 % / 95 % similarity) whose only hunks are `use` lines (`soos_remote::...` ->
`soos_companion_identity::...`, `soos_web_crypto::CHALLENGE_BYTES`,
`soos_companion_credentials::MAX_WEB_SESSIONS`). Test count unchanged: 18 + 2 `#[test]` before
and after; the new `it` target runs 20 tests, all green. No new `#[ignore]`, `should_panic`,
tolerance or `cfg(any())`. The `-const _: () = assert!(...)` hit is the compile-time relation,
re-added verbatim in `crates/companion-identity/src/lib.rs`.

Invariant migrations (old -> new), each a path/location migration that keeps the property:
- RBS-S6 (`remote_battery_contract.rs`): allowed new dependency list + `soos-companion-identity`; required because `soos-remote` gains that dependency; no external dependency added or removed.
- RMC-S4 (`remote_companion_contract.rs`): allowed `soos-*` deps of `soos-remote` + `soos-companion-identity`; the extracted-manifest forbidden-dependency scan now also covers the new crate (strengthened).
- RMC family dirs: `REMOTE_FAMILY_SRC_DIRS` 9 -> 10 (scans now include the new crate); `remote_sources()` path `crates/remote/src/identity.rs` -> `crates/companion-identity/src/identity.rs`.
- RMC-S21 (`remote_passkey_contract.rs`): the single `"x-forwarded-for"` literal and definition are now asserted in `crates/companion-identity/src/lib.rs`; a new branch asserts the companion's `lib.rs` has zero literals and exactly one name use (the re-export). Same property, stricter.
- Passkey sources / IA1c: `crates/remote/src/challenge.rs` -> `crates/companion-identity/src/challenge.rs` (path only).
- SPL22: the "only soos-remote depends on soos-companion-credentials" check now also exempts `crates/companion-identity/Cargo.toml`; required because the Funnel pool bounds are `MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS` and `MAX_WEB_SESSIONS` is single-sourced in `soos-companion-credentials`. Documented as a planned migration in the ADR. Relaxation is scoped to one named manifest.
- SPL1-4/SPL7: arrays extended (`EXTRACTED` 10 -> 11, `REMOTE_SOOS_DEPS` 13 -> 14, SPL4 fixture plant + expected list, SPL7 `COMPANION_IDENTITY_CONSTANTS`).
- SPL23 (new): modules moved and re-exported, no re-definition in the family, no logging/fs/socket/spawn/wall clock, tokio used only for `Instant`, exact dependency list, single `tests/it`, only `soos-remote` depends on the crate.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: a constant whose value drifted in the move -> compared each of the 20 removed lines with the added ones: identical values and expressions. PASS.
- Tried: `TailscaleLogin` left in `config.rs` as well (two types, `!=` across crates) -> removed, re-exported; SPL23 asserts no `struct TailscaleLogin` elsewhere in the family. PASS.
- Tried: cycle -> new crate depends on `soos-companion-credentials` and `soos-web-crypto`, neither depends on `soos-remote` or the new crate; only `soos-remote` depends on it (SPL23 last loop). PASS.
- `WEBAUTHN_TIMEOUT_MS == CHALLENGE_TTL_MS` relation stays in `soos-remote` reading the re-export. PASS.
- AGENTS.md figures checked with `wc -l`: `crates/remote/src` 18,431, total 72,469; `crates/companion-identity/src` 954, total 2,034; margin 1,569. Accurate.
- Duplicate ADR title check prints nothing; matrix IDs unique (SPL23 new). PASS.
- FINDING (MINOR): two dependency comments say the audit lines moved, which is false (`audit.rs` stays, per spec and Docs).

### PAM Concurrency & Deadlines
- No `crates/pam` change. N/A, PASS.

### Panic Safety & Fail-Closed
- Funnel detection, host checks, tailnet caller, client hint and challenge single-use / `subtle::ConstantTimeEq` comparison are unchanged (only import lines differ). No new `unwrap`/`expect`/indexing in production (`lib.rs`, `login.rs` are constants and the verbatim copy). PASS.

### Test Integrity & Anti-Weakening
- See section 2; moved assertions identical, count identical; the one relaxation (SPL22) is required and narrowly scoped. PASS.
- Ran (`CARGO_TARGET_DIR=/home/willi363/projet/soos-wf/target`, sources touched): `cargo test --locked -p soos-companion-identity` 20 passed; `cargo test --locked -p soos-remote --all-features --test it -- identity challenge auth` 62 passed; `cargo test --locked -p soos-invariants --lib -- spl rmc rbs ia1c` 113 passed.

### Memory, Bounds & Secrets
- Redacted `Debug` of `TailscaleLogin` and the challenge types kept; nothing logs (SPL23 forbids `tracing`). Bounds unchanged. PASS.

### Supply Chain & Automation
- No new external crate; `Cargo.lock` adds only the new workspace member. The new crate uses the workspace `tokio` feature set (unified anyway with `soos-remote`), while its manifest comment says "`time` only"; the code itself only imports `tokio::time::Instant` (pinned by SPL23). No CI/script change. PASS.

### English-Only Policy
- All new text English. PASS.

## 4. Detailed Findings & Action Items

Re-review after commit `cd7ad4b0` ("correct the companion-identity dependency comments"): the
commit touches only `#` comment lines of `Cargo.toml` (214-215), `crates/remote/Cargo.toml` (43)
and `crates/companion-identity/Cargo.toml` (tokio comment); no key, value or code changed. Both
earlier items are resolved:

- **[RESOLVED, was MINOR]** `Cargo.toml:214`, `crates/remote/Cargo.toml:43` now name the challenge store instead of the audit lines, matching the spec and `Docs/COMPANION_IDENTITY_CRATE.md`.
- **[RESOLVED, was SUGGESTION]** `crates/companion-identity/Cargo.toml` tokio comment now states that only `tokio::time::Instant` is used (pinned by SPL23) and that the workspace feature set applies (which has no `process`).

No open findings.

## 5. Final Verdict

**VERDICT: APPROVED**
