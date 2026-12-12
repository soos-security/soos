# Candid Review Report

- **Date**: 2026-12-12 (re-review after the rebase onto `c190719f`, PR #767, which added the `soos-intent` crate)
- **Target Branch**: `chore/extract-remote-pure-crates`
- **Base (merge-base)**: `c190719f`
- **Reviewed-Diff-Fingerprint**: `178a88ffc64eb635e13c70311a237212429a435bb962330b17799ad746620a9c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/356_extract_web_crypto.md`, `Cargo.lock`, `Cargo.toml`, `Docs/README.md`,
  `Docs/REMOTE_COMPANION.md`, `Docs/WEB_CRYPTO_CRATE.md`, `crates/remote/Cargo.toml`,
  `crates/remote/src/auth.rs`, `crates/remote/src/lib.rs`, `crates/remote/tests/common/passkey.rs`,
  `crates/remote/tests/common/push.rs`, `crates/web-crypto/Cargo.toml`,
  `crates/web-crypto/src/{lib,random,soft_authenticator,webauthn,webpush}.rs`,
  `crates/web-crypto/tests/{android_webauthn_tests,webauthn_tests,webpush_tests}.rs`, `deny.toml`,
  `tests/invariants/src/{android_twa,crate_split,intruder_alarm,remote_alerts,remote_battery,remote_camera,remote_companion,remote_cross_browser,remote_offline,remote_passkey,remote_push,remote_ring}_contract.rs`,
  `tests/invariants/src/lib.rs`

## 1. Executive Summary

PR 1 of section 6 of `AI/architect_spec_split_remote_daemon.md` (GitHub #671): the WebAuthn
verifier, the Web Push crypto and the CSPRNG seam move from `crates/remote` to the new business
crate `soos-web-crypto`. Reviewed with `git diff -M` against the originals: the move is a pure
move. `webauthn.rs` is a 100 % rename; `webpush.rs` changes one import line
(`crate::auth::RandomSource` -> `crate::random::RandomSource`); `random.rs` is the removed
`auth.rs` block verbatim; the 13 constants keep their values and docs and are re-exported from
`soos_remote`, as are `soos_remote::{webauthn, webpush}` and `soos_remote::auth::{RandomSource,
RandomError, system_random}`. The three moved test files change only their `use` lines; 18 test
functions (9 + 3 + 6), none removed. `soft_authenticator.rs` is a line-for-line union of the
fixtures removed from `tests/common/passkey.rs` and `tests/common/push.rs` (only `use` lines,
the `ua_keys` crate path and the lint allowances differ). No CRITICAL or MAJOR finding.

Rebase check (onto `c190719f`): `git range-diff` of the extraction commit before and after the
rebase shows only context changes (neighbouring `soos-intent` lines in `AI/ARCHITECTURE.md`,
`AI/DECISIONS.md`, `Cargo.toml`, `Docs/README.md` and the business-crate list); the commit's own
hunks are unchanged. `crates/web-crypto` and `crates/intent` are each registered exactly once in
the workspace members, `AGENTS.md`, `AI/ARCHITECTURE.md` tree, `Docs/README.md` and
`test_business_crates_forbid_unsafe_code` (both present); `Cargo.lock` holds one package entry
for each and `cargo metadata --locked` succeeds; `cargo fmt --check` is clean.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed `#[test]` / `#[tokio::test]` / `proptest!` / `#[should_panic]` lines: **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance, epsilon): **none**.
- Test files touched (21): the three renamed suites (use-line changes only), the two
  `tests/common` fixture files (fixtures moved to `soos_web_crypto::soft_authenticator` and
  re-exported via `pub use`, companion-specific fixtures kept unchanged), and the invariant
  contracts below.
- Removed or reshaped assertions, each a Planned Contract Migration (spec rule 6, SPL8):
  - RMC-S13 / RMC-S32: the per-manifest "takes X from the workspace" and "must not depend on
    forbidden crate" loops now run on both `crates/remote/Cargo.toml` and
    `crates/web-crypto/Cargo.toml`; every name previously asserted on remote is asserted on its
    new owner; the forbidden-crate checks run on both manifests (coverage grew).
  - RBS-S6: the exact remote dependency set swaps `ciborium`, `getrandom`, `hmac`, `aes-gcm` for
    `soos-web-crypto`; the dev-dependency allowlist adds `soos-web-crypto` only. SPL11
    additionally forbids remote from regaining the four moved crates.
  - RMC-S4: allowlist adds `soos-web-crypto`; a new leaf rule is asserted on the extracted crate.
  - RMC-S16: the single `getrandom::fill` site moves to `crates/web-crypto/src/random.rs`; the
    scan covers the whole family, so a second site in either crate still fails.
  - RMC-S21: `ends_with("/lib.rs")` narrowed to the exact remote path, required because the family
    now has two `lib.rs`; the property (literal defined once, in remote's lib.rs) is unchanged.
  - RMC-S23 / RMC-S36 / RMC-S37: path constants re-pointed to `crates/web-crypto/src/*`, same
    assertions.
  - Every `rust_files("crates/remote/src")` scan (android_twa, intruder_alarm, remote_alerts,
    remote_battery, remote_camera, remote_companion, remote_cross_browser, remote_offline,
    remote_passkey, remote_ring) now uses `remote_family_rust_files()`, which adds
    `crates/web-crypto/src`. No scan of `crates/remote/src` was left on the old helper (grep).
    The only exclusion is `soft_authenticator.rs`, the test-only fixture module, which lived in
    `tests/common/` (never scanned) before the move; SPL4 plants a forbidden pattern in an
    extracted crate and asserts the family scan catches it.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: a bound, message or behaviour change hidden in the move -> `git diff -M` shows only the
  one import line in `webpush.rs`; constants compared value by value. PASS.
- Tried: a moved `pub(crate)` item that remote still needs -> none in the moved modules; the
  re-exports keep every public path. PASS.
- Registration (AGENTS.md Crate Granularity): workspace member, `[workspace.dependencies]` entry,
  `Docs/WEB_CRYPTO_CRATE.md`, `Docs/README.md` index, AGENTS.md and AI/ARCHITECTURE.md trees,
  `#![forbid(unsafe_code)]`, entry in `test_business_crates_forbid_unsafe_code` (18 -> 19),
  `[lints] workspace = true`, ADR in `AI/DECISIONS.md`; SPL1 pins all of it. PASS.
- `--timings` evidence: walkthrough 356 section 5 records agent-box figures; owner-laptop figures
  are explicitly pending (SPL10 Partial). See MINOR below.

### PAM Concurrency & Deadlines
- No change to `crates/pam`, the daemon or any blocking path. N/A, PASS.

### Panic Safety & Fail-Closed
- Production modules unchanged; `random.rs` maps `getrandom` failure to `RandomError::Failed`
  exactly as before (fail-closed `503`). The panicking constructs and lint allowances of
  `soft_authenticator.rs` are compiled only under `#[cfg(feature = "soft-authenticator")]`. PASS.

### Test Integrity & Anti-Weakening
- Step 3 listing above; 18 tests moved, none dropped; fixture bodies identical (sorted line
  comparison of removed vs new). Contract migrations assert the same property on the new owner
  and widen directory scans to the family. PASS.
- Tried: test-only feature reaching production -> `default = []`; enabled only by
  `crates/web-crypto` `[dev-dependencies]` (self) and `crates/remote` `[dev-dependencies]`; the
  root `[workspace.dependencies]` entry has no features; resolver 2 keeps dev-dependency features
  out of normal builds; no packaging or release script passes `--all-features` (only
  `scripts/release_dry_run.sh` with an explicit `system-onnxruntime` feature). PASS (guard gap
  noted as MINOR).

### Memory, Bounds & Secrets
- `Zeroize` and redacted `Debug` of `VapidKey` and the secret-bearing types unchanged
  (byte-identical); RMC-S23/S37 still pin them at the new paths. No new logging (the crate has no
  `tracing`). PASS.

### Supply Chain & Automation
- No new external crate; `Cargo.lock` only adds the `soos-web-crypto` package and moves edges;
  `deny.toml` changes one skip reason text. `publish.workspace = true` keeps the private-crate
  licence exemption. PASS.

### English-Only Policy
- All added code, comments and documents are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/crate_split_contract.rs:198-201` — `member_manifests()` reads
  only `crates/*` and `tests/*`, so the SPL11 "soft-authenticator only from [dev-dependencies]"
  guard does not inspect the root `Cargo.toml`. A `features = ["soft-authenticator"]` added to the
  `soos-web-crypto` entry of `[workspace.dependencies]` (`Cargo.toml:144`) would flow into
  `soos-remote`'s normal dependency and the production binary without failing the guard. Not
  present today; add the root manifest's `[workspace.dependencies]` line to the check.
- **[MINOR]** `AI/DECISIONS.md:241`, `AI/walkthroughs/356_extract_web_crypto.md:4` — the branch is
  recorded as `chore/extract-web-crypto` (the spec's planned name) while the work is on
  `chore/extract-remote-pure-crates`. Align the records with the real branch (or rename it).
- **[MINOR]** AGENTS.md "Crate Granularity" requires the PR to state the `cargo build --timings`
  critical path before and after; only agent-box figures are recorded and the owner-laptop
  figures are pending (SPL10 Partial). Put the recorded figures in the PR description and track
  the owner measurement.
- **[MINOR]** Business-crate counts went stale in the rebase: the list now has 20 entries
  (`intent` from PR #767 and `web-crypto`), but `tests/invariants/src/lib.rs:662` says
  "(18 -> 19)" (should be 19 -> 20), and `AI/DECISIONS.md:241` ("grows to 19"),
  `AI/walkthroughs/356_extract_web_crypto.md:52` ("19 crates") and
  `.agents/skills/dev-workflow/references/project-facts.md:45` ("19 crates", `intent` missing from
  its history) need 20. `AI/ARCHITECTURE.md:330` lists `web-crypto` but not `intent` (drift
  inherited from PR #767). Documentation only; the invariant list itself is correct.
- **[SUGGESTION]** `.agents/skills/dev-workflow/references/project-facts.md:30` — "(GitHub #678)
  `soos-intruder`" lost its separator (comma) when "and" moved to the new last item.
- **[SUGGESTION]** `deny.toml` skip reasons still say "p256 0.14 via soos-remote"; p256 now also
  enters through `soos-web-crypto` (cosmetic).

## 5. Final Verdict

**VERDICT: APPROVED**
