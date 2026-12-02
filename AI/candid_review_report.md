# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `chore/repo-hygiene`
- **Base (merge-base)**: `5ee31f3`
- **Reviewed-Diff-Fingerprint**: `c934b036b54f4a56aa7c426cc13f39f00bbd4c9ed5a04f24002f804368c0b8da`
- **Audited Files**: `.gitignore`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_repo_hygiene.md`, `AI/walkthroughs/274_repo_hygiene.md`, `Cargo.toml`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/INFERENCE_ORT_CRATE.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `crates/daemon/src/pipeline.rs`, `crates/enrollment-cli/src/service.rs`, `crates/gui/src/main.rs`, `crates/inference-ort/src/error.rs`, `crates/inference-ort/src/lib.rs`, `crates/inference-ort/src/manifest.rs`, `crates/inference-ort/src/pinned.rs`, `crates/inference-ort/src/registry.rs`, `crates/inference-ort/tests/pinned_manifest_tests.rs`, `crates/remote/assets/index.html`, `crates/remote/tests/config_tests.rs`, `packaging/arch/PKGBUILD`, `packaging/debian/control`, `packaging/rpm/soos.spec`, `packaging/soos-daemon.service`, `packaging/soos-push-sender.service`, `packaging/soos-push-sender@.service`, `packaging/soos-push-sender@.socket`, `packaging/soos-remote.service`, `save.sh`, `scripts/build_arch.sh`, `scripts/pr_loop.sh`, `scripts/secret_scan.sh`, `scripts/setup.sh`, `scripts/sync_issue.py`, `tests/invariants/src/lib.rs`, `tests/invariants/src/push_sender_system_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`, `tests/invariants/src/remote_cross_browser_contract.rs`, `tests/invariants/src/remote_push_contract.rs`, `tests/invariants/src/repo_hygiene_contract.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

Fresh, independent review of the full frozen patch (1621 lines) for GitHub #493 (security review
batch 16, owner-limited scope): (1) stale repository URLs, (2) compiled model-hash allow-list in
`soos-inference-ort`, (3) clean cargo environment for the setup build, (4) secret-scan coverage of
the soos-remote state. All four items are implemented as specified in
`AI/architect_spec_repo_hygiene.md` and rows RH1–RH10. No PAM, IPC, camera or `unsafe` change.
Every new failure path is fail-closed (an unpinned manifest stops the daemon, `soos-enroll` and
`soos-gui` before any model read; the setup preflight refuses before any package, toolchain or
build step). No CRITICAL or MAJOR finding; two MINOR and two SUGGESTION items below.

Independently verified on this tree:
- `./scripts/secret_scan.sh --history HEAD` (branch script) → exit 0; `--staged` → exit 0.
- `git remote -v` → `soos-security/soos`; `git grep` for `github.com/<owner>/soos` outside `AI/`
  and `Cargo.lock` → only `soos-security`.
- `cargo test -p soos-inference-ort --test pinned_manifest_tests` → 3 passed.
- `cargo test -p soos-invariants` filters `repo_hygiene` (5), `test_rh8`, `test_rh9`,
  `test_rmc_s8` (2), `test_rxb_s8`, `test_rmc_s34`, `push_sender_system` (10), `sort_s4` (3) → all
  passed.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `crates/inference-ort/tests/pinned_manifest_tests.rs` (new),
`crates/remote/tests/config_tests.rs`, `tests/invariants/src/{lib.rs, push_sender_system_contract.rs,
remote_companion_contract.rs, remote_cross_browser_contract.rs, remote_push_contract.rs,
repo_hygiene_contract.rs (new), setup_contract.rs}`.

Removed/changed checks (`^-` with assert/test markers): one line,
`remote_cross_browser_contract.rs` `assert!(index.contains("href=\"https://github.com/Mysticaly622/soos\""))`
→ same exact-string assertion on `soos-security/soos`. The other URL edits (`SOCKET_LINES`,
`SERVICE_LINES`, `SENDER_UNIT_LINES`, `test_rmc_s8` needles, `config_tests.rs` accepted
`vapid_subject` sample) are data inside unchanged assertions. Justification: spec item (1)
contract migration; each assertion still fails on any other URL, so nothing is weakened.
`setup_contract.rs` and `lib.rs` contain no removed lines (additions only: RH8/RH9 tests, module
registration). No new `#[ignore]`, `should_panic`, tolerance or `mod tests` change.
RH3–RH10 tests are new on this branch (not on `origin/main`).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: deployed manifest with a rewritten hash, unknown id, key ≠ id, filenames `/etc/passwd`,
  `../x.onnx`, `sub/x.onnx`, `.`, `..`, `""`, `./x` → all `ManifestNotPinned`
  (`is_single_normal_component` rejects leading `CurDir` and any `/`). Uppercase hash accepted,
  consistent with the case-insensitive comparison of `read_verified_model`. → PASS.
- Tried: the opt-in PAD member deployed via `download_models.sh` → covered by
  `PINNED_OPT_IN_MODELS`, equal to `models/optional_models.toml` (RH3). `retired_models.toml` ids
  are correctly not pinned. → PASS.
- Tried: existing daemon tests that call `initialize_pipeline` with a synthetic manifest
  (`model_deployment_tests` tampered/missing model) → their manifest carries the shipped
  `scrfd_500m_kps` id and hash, so the pin check passes and the expected `ChecksumMismatch` /
  `ModelNotFound` are still reached. → PASS.
- Tried: Docker/packaging builds missing `models/` for `include_str!` → images bind-mount the
  workspace (`.dockerignore` excludes everything), packages build from the full tree. → PASS.
- `ModelManifest::from_file`: `take(MAX+1)` then length check; non-UTF-8 → `InvalidData`. → PASS.
- Setup ancestor walk: physical path, loop terminates at `/` (checks `/.cargo`), exemption only
  for the build user's physical `~/.cargo` with owner/mode check of both dir and file (two `find`
  lines), symlinked config refused. `check_cargo_config_ancestors` runs after `resolve_build_user`
  and before toolchain/build. Callers pass `CARGO_TARGET_DIR` as an `env` assignment, so the
  stripping does not lose it. → PASS (residual TOCTOU on world-writable ancestors is recorded in the ADR).
- Secret scan: VAPID key is stored as unpadded base64url of a 32-byte scalar (43 chars,
  `crates/remote/src/push.rs`) under `"vapid_private_key"`, matching the pattern; name rule
  matches on the lowercased basename. → PASS.

### PAM Concurrency & Deadlines
No change in `crates/pam`. → PASS (not applicable).

### Panic Safety & Fail-Closed
No `unwrap/expect/panic!`/indexing in new production code (`pinned.rs` uses `let-else`, `?`,
`map_err`). Malformed embedded manifest → `ManifestNotPinned` (fail closed). → PASS.

### Test Integrity & Anti-Weakening
See section 2. New tests fail against plausible wrong implementations (e.g. RH4 would fail if
the filename check or id check were dropped; RH6 asserts named findings and exit codes; RH2
asserts ordering before `verify_integrity`). → PASS.

### Memory, Bounds & Secrets
Manifest read bounded at 64 KiB; error detail echoes only id and a fixed reason; RH6 test
assembles secret-shaped strings at run time so the committed file does not trip the scan. → PASS.

### Supply Chain & Automation
No new dependency, no workflow change. `scripts/sync_issue.py`, `pr_loop.sh`, `save.sh` only
change the repository slug. → PASS.

### English-Only Policy
No non-English text in the patch. → PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/setup.sh:3466` — the non-root flow now removes every inherited `RUST*`/`CARGO_*`
  variable, including `RUSTUP_HOME` and `CARGO_HOME`. A user whose rustup lives in a non-default
  location (e.g. XDG paths) will see the build fail (fail-closed, and identical to the existing
  root-flow `env -i` behaviour). Consider documenting this in `Docs/PACKAGING_AND_PROVISIONING.md`
  or mentioning it in the failure message.
- **[MINOR]** `crates/inference-ort/src/registry.rs:139` — the pin check is an opt-in call
  (`verify_pinned`) rather than part of `ModelRegistry::new`; a future production caller could
  omit it. RH2 guards only the three current callers by path. Acceptable per the spec's SORT-S4
  reasoning; a future widening of RH2 (any non-test `ModelRegistry::new` in `crates/*/src`) would
  close the gap.
- **[SUGGESTION]** `scripts/setup.sh:3466` — build-influencing variables outside `CARGO_*`/`RUST*`
  (`ORT_*` for the `ort` build script, `CC`/`CFLAGS`, `PKG_CONFIG_*`) still reach the non-root
  build. Out of the #621 scope and the user owns that environment; noted for a later batch.
- **[SUGGESTION]** `crates/inference-ort/src/pinned.rs:104` — `check_manifest_pinned` re-parses
  the embedded TOML on each call; harmless (once per process start).

## 5. Final Verdict

**VERDICT: APPROVED**
