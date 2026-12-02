# Walkthrough 274 — Supply-Chain and Repository Hygiene (Code Part)

- **Date**: 2026-12-02
- **Issue**: GitHub #493 (security review 2026-11-10, batch 16; tracking #477); findings #617
  `SECR-01`, #555 `INFR-03` (part), #621 `SETAB-01`, #506 `CISC-03`. No backlog id —
  **Branch**: `chore/repo-hygiene` (from `origin/main` `5ee31f3`)
- **Spec**: `AI/architect_spec_repo_hygiene.md`; plan gate `AI/plan_evaluator_report.md` (APPROVED)
- **Matrix criteria**: RH1–RH10 verified
- **ADR**: "[2026-12-02] Supply-Chain and Repository Hygiene, Code Part"

## 1. Context

Batch 16 grouped seven supply-chain items. The owner decision of 2026-12-02 limits this delivery
to the four code items: the stale repository URLs, model hashes compiled into the binary, a clean
cargo environment for the build that root installs, and the secret scan of the soos-remote
state. `RUSTSEC-2026-0387` was already fixed on `main` (#652). Server-side required checks on
`main` (needs the organisation owner) and signed tags as the update channel (needs the owner's
signing key) are deferred and recorded in the ADR.

## 2. Phases

- **Architect**: four independent items; for the models, a `pinned` module in
  `soos-inference-ort` (compiled `(id, sha256)` allow-list, not byte equality, so the opt-in
  #212 member keeps working) plus `filename` / table-key checks and a 64 KiB manifest bound; for
  setup, an ancestor `.cargo/config*` preflight and a sanitised `as_build_user`.
- **Plan gate**: APPROVED with two MINOR notes (custom `CARGO_HOME`/`RUSTUP_HOME` of a non-root
  operator no longer reach the build; the ancestor check is point-in-time). Verified against real
  cargo that an empty `RUSTC_WRAPPER` overrides a configured `build.rustc-wrapper`.
- **Tester**: `crates/inference-ort/tests/pinned_manifest_tests.rs` (RH3–RH5),
  `tests/invariants/src/repo_hygiene_contract.rs` (RH1, RH2, RH6, RH7, RH10), two setup-harness
  tests appended to `tests/invariants/src/setup_contract.rs` (RH8, RH9). Secret-shaped test
  strings are assembled at run time so the committed tests do not trip the scan.
- **Auditor** (constraints): no `unwrap`/`expect`/indexing in `pinned.rs` or the manifest read;
  refusal messages carry the model id and a fixed reason only; the manifest read is bounded with
  `take(MAX + 1)`; the setup refusal quotes the path with `printf %q` and counts a symlinked
  config as present; no new dependency; no existing assertion changed except the URL literal
  migration below.
- **Developer**: first invariant run found three conflicts with immutable contracts, all fixed in
  production code and in the not-yet-committed new tests of this branch:
  - SORT-S4 requires the literal `ModelRegistry::new(` after the CPU provider check in the daemon,
    `soos-enroll` and `soos-gui`: the planned `new_pinned` constructor became
    `registry.verify_pinned()?` called right after `ModelRegistry::new` and before
    `verify_integrity` (RH2 and RH5 follow that API).
  - PVA2 forbids any runtime crate source from naming the opt-in models file: `pinned.rs` embeds
    only `models/manifest.toml` and pins the opt-in member as a constant, kept equal to the file
    by RH3 (a test, not runtime code).
  - SDP3/SCN7/SCN12 (setup scanners): `env "${drop[@]}"` and a `sed` call became a subshell with
    `unset` and a bash newline test; `Docs/INFERENCE_ORT_CRATE.md` lists `pinned.rs` in its
    module tree (GitHub #250 contract).

- **Candid review, round 1**: CHANGES_REQUESTED. MAJOR: the first VAPID pattern matched a
  placeholder already in the history (`AI/architect_spec_remote_web_push.md`), so the daily
  `--history` scan would fail; the pattern now requires 43 base64url characters
  (`secret_scan.sh --history HEAD` exits 0). MINOR: the own-`~/.cargo` exception compared a
  physical path with an unresolved one and skipped the check for checkouts outside the home; it
  is now resolved with `cd -P` and checked on every run. MINOR: RH8 lacked the parent-directory
  and own-config cases. These were revisions of this branch's own, not yet committed, RH6/RH8
  contracts (loop back to the tester phase): RH6 uses a real-shaped value and adds the
  placeholder case; RH8 gains the parent and own-config cases. The suggestion (operator's
  `ORT_*`/`CC`/`CFLAGS` variables) is listed as a residual in the ADR.

## 3. What Changed

1. **URLs** (#617): 19 locations outside `AI/` (crate metadata, web-app footer, five unit
   `Documentation=` lines, PKGBUILD, Debian, RPM, `build_arch.sh`, `sync_issue.py`,
   `pr_loop.sh`, `save.sh`) now name `soos-security/soos`. Contract migration: the five
   invariants and one `soos-remote` test that pinned the old literal assert the canonical URL with
   the same exact-string checks.
2. **Compiled hashes** (#555, part): `soos_inference_ort::pinned::{pinned_model_hashes,
   check_manifest_pinned}`, `ModelRegistry::verify_pinned`, `InferenceError::ManifestNotPinned`,
   `manifest::MAX_MANIFEST_BYTES`. A rewritten hash, an unknown id, a key that differs from its id
   or a `filename` such as `/etc/passwd` or `../x.onnx` stops the daemon, `soos-enroll` and
   `soos-gui` before any model read (password fallback).
3. **Clean cargo environment** (#621): `check_cargo_config_ancestors` in the setup preflight;
   `as_build_user` strips `CARGO_*`/`RUST*` in the user flow and pins both rustc wrappers empty in
   both flows; `--locked` unchanged.
4. **Secret scan** (#506): six state-file names, a VAPID private-key field and Tailscale auth keys
   in `scripts/secret_scan.sh`; the same names in `.gitignore`; `remote.toml` deliberately not a
   name rule (tracked fixtures).

Docs: `Docs/INFERENCE_ORT_CRATE.md` (invariant 3c, module tree), `Docs/CI_CD_AND_SECURITY.md` §7,
`Docs/PACKAGING_AND_PROVISIONING.md` (build step row).

## 4. Test Evidence

Resource-limited local gate (owner instruction: only the changed crates, two jobs, niced):

- `cargo test --locked -p soos-inference-ort`: all suites green (RH3–RH5 included).
- `cargo test --locked -p soos-daemon --test model_deployment_tests`: 4 passed (unchanged tests:
  missing and tampered models still fail with `ModelNotFound` / `ChecksumMismatch`).
- `cargo test --locked -p soos-remote --test config_tests`: 32 passed.
- `cargo test --locked -p soos-invariants`: 1022 passed, 0 failed (after the review fixes).
- `scripts/secret_scan.sh --history HEAD`: exit 0 with the new patterns.
- `cargo clippy --locked -- -D warnings` on `soos-inference-ort`, `soos-invariants`, `soos-remote`
  (all targets) and `soos-daemon`, `soos-enrollment-cli`, `soos-gui` (lib/bin): clean.
- `cargo fmt --all -- --check`, `bash -n` on the changed scripts, `sync_issue.py --check`: clean.
  `shellcheck` is not installed on this host; CI runs it.

## 5. Residuals and Deferred Items

- A parent directory writable by another account (for example `/tmp`) could receive a cargo
  configuration after the preflight; the wrapper pins still hold. Refusing such parents would
  refuse every checkout below `/tmp`.
- A `build.target` in the build user's own `~/.cargo/config.toml` can still leave an older
  `target/release` to install (self-inflicted, INFO).
- #555 stays open: `ReadOnlyPaths=/var/lib/soos/models`, the owner/mode check of the models
  directory and narrower `ReadWritePaths` are not in this delivery.
- Deferred to the owner: #504 (server-side required checks), #582 (signed tags); unchanged: #619,
  #554.
- Closes #617, #621, #506.
