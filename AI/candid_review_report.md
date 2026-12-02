# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `feat/nixos-support`
- **Base (merge-base)**: `3f7fbf5`
- **Reviewed-Diff-Fingerprint**: `0442f34834e9f4f00264dd619444b5fe96c3610c94f0d4d1e0edb5579a01f3af`
- **Audited Files**: `.gitignore`, `AI/DECISIONS.md`, `Docs/NIXOS.md`, `Docs/README.md`,
  `flake.lock`, `flake.nix`, `nix/models.nix`, `nix/module.nix`, `nix/package.nix`

## 1. Executive Summary

The change adds NixOS support as a flake plus three Nix expressions and a documentation
record; it touches no Rust source, no test, no script, no workflow and no packaging file. The
review therefore concentrated on the invariants this surface can break: PAM stack generation
(fail-open risk), the fidelity of the ported daemon sandbox, model attestation (digest
divergence), secret or identity leakage into a world-readable store, and documentation-drift
contracts. One finding of the review (the multi-user behaviour of the companion user unit was
undocumented) was fixed during the review by documenting the behaviour and its rationale in
the option description and in `Docs/NIXOS.md` §5.6; the fingerprint above covers the fixed
tree. No CRITICAL or MAJOR finding remains.

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch`:

- Test files touched: **none** (`grep -E '^diff --git' | grep -E 'tests?[/_.]|/tests/|fixtures'`
  returns nothing).
- Removed or changed assertions: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): **none**.
- Inline `mod tests` added or removed: **none**.
- Rust files in the diff: **none**.

No contract migration is involved. The invariant suite itself was exercised: base `3f7fbf5`
and the branch both fail the identical 71-test set on a NixOS host (FHS-dependent harnesses,
recorded in `Docs/NIXOS.md` §10) and pass the same 853; the differential is empty.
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

- *Scenario: the module builds a PAM stack for a service with no `pam_unix` rule.* The order
  of both inserted rules is computed from `rules.auth.unix.order`; a service without a `unix`
  rule would fail evaluation with an attribute error — fail-closed at build time, not a wrong
  stack at runtime. Checked against the generated host configuration: every candidate service
  (`sudo`, `su`, `login`, `polkit-1`) carries `unix`. PASS.
- *Scenario: order collision with a neighbouring rule.* NixOS `autoOrderRules` spaces rules
  by 100; the inserted orders are `unix ± 10` (observed live: `soos` 11690, `unix` 11700,
  `soos-event` 11710, nearest neighbours 11600/11800). The generated `/etc/pam.d/sudo` was
  read back: `auth sufficient pam_soos.so` directly precedes `pam_unix`, the
  `event=password-failed timeout_ms=20` rule directly follows it, matching line 2 of
  `packaging/pam/*/system-auth.snippet`. PASS.
- *Scenario: version drift.* `version` is read from `[workspace.package]` and the models
  derivation name from `[manifest] version`; no second copy exists to drift. Evaluated:
  `0.1.0` and `soos-models-2.0.0`. PASS.
- *Scenario: the fileset allow-list silently drops a build input.* Attempted: a build without
  `packaging/` fails loudly with the exact missing path
  (`crates/admin-cli/src/network_lock.rs:33`, `include_str!` of the polkit rule); the final
  list builds green. The failure mode is a named error, never a silent omission. PASS
  (recorded in `Docs/NIXOS.md` §2.8).

### PAM Concurrency & Deadlines

No change to `crates/pam` or to any Rust code. The module inserts the same module arguments as
the shipped snippets (`event=password-failed timeout_ms=20`); it introduces no new PAM
pathway. PASS.

### Panic Safety & Fail-Closed

- *Scenario: a module option error produces a permissive stack.* The only failure modes of the
  module are Nix evaluation errors (missing `unix` rule, bad types), which abort the rebuild;
  no evaluation error can emit a stack with `pam_soos.so` as `required`/`requisite` or drop
  `pam_unix`. The inserted rule is `sufficient`, and `pam_soos.so` answers `PAM_IGNORE` on any
  error, so the password path is preserved by the module *and* by the binary. PASS.
- *Scenario: `prepareState` fails mid-way.* `set -eu`; a failed model copy or key provisioning
  aborts `ExecStartPre` and the daemon does not start — fail-closed, and the unit's bounded
  restart policy (5 × within 320 s) is ported unchanged. PASS.

### Test Integrity & Anti-Weakening

No test touched (section 2). The documentation added to `Docs/NIXOS.md` §10 explicitly warns
against treating the NixOS-local invariant failures as a baseline to weaken: it names the
three FHS-dependent harnesses and prescribes the differential method instead of any
modification to the tests. PASS.

### Memory, Bounds & Secrets

- *Scenario: a per-user secret lands in the store.* `remote.toml` (Tailscale login) is
  deliberately not module-managed; the rejected alternative is recorded in the ADR. The
  grep sweep over the diff for tokens, personal logins, tailnet names and `/home/<user>`
  paths returns nothing. PASS.
- *Scenario: the daemon sandbox lost a directive in the port.* Field-by-field comparison of
  `systemd.services.soos-daemon.serviceConfig` against `packaging/soos-daemon.service`: every
  directive is present with the same value; `ProtectProc`/`ProcSubset`/`PrivateDevices` stay
  unset with the same rationale as the shipped unit (peer cgroup reads, `/dev` camera). The
  companion unit carries the same sandbox lines as `packaging/soos-remote.service`, including
  `RestartPreventExitStatus=78`. PASS.
- *Scenario: model digest divergence.* The three `fetchurl` URLs and SHA-256 digests are
  byte-identical to `models/manifest.toml` (`source_url`, `sha256`), and the deployed file
  names equal the manifest `filename` values, so the daemon's own attestation check still
  passes over the deployed tree. PASS.

### Supply Chain & Automation

- No workflow, hook or script is touched; no action pinning or `permissions:` surface changes.
- `flake.lock` pins `nixpkgs` by `narHash` and rev; the models are fixed-output derivations,
  so a content change at the pinned URLs fails the hash check rather than shipping different
  bytes.
- `devShells.android` confines `allowUnfree` and the SDK licence acceptance to its own
  nixpkgs instance; the default shell and the package build remain free of both. The Android
  shell has not produced an APK yet; `Docs/NIXOS.md` §7 records that as unverified rather
  than claiming it works. PASS.
- `Security (cargo-deny)` fails on this PR's CI run with RUSTSEC-2026-0592 (`url` crate,
  reached through `soos-gui`). Reproduced locally on the pristine base `3f7fbf5`: the failure
  pre-exists this change, which does not touch `Cargo.toml`, `Cargo.lock` or `deny.toml`. Out
  of scope here; it needs its own dependency-upgrade PR like #652. NOT A FINDING OF THIS DIFF.

### English-Only Policy

Every added line in the diff is English (automated sweep for French words and accented
characters over the `+` lines: no hit). Commit subjects and the PR title pass
`.githooks/commit-msg`. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — fixed during review]** `nix/module.nix` (option `services.soos.remote.enable`) —
  the unit is `wantedBy = [ "default.target" ]`, so every user of a shared host gets a unit
  that exits 78 until they write a `remote.toml`; this was undocumented. Fixed: the behaviour,
  its fail-visible rationale (a `ConditionPathExists` guard would silently skip users with a
  non-default `XDG_CONFIG_HOME`) and the home-manager alternative are now stated in the option
  description and in `Docs/NIXOS.md` §5.6. The reviewed fingerprint covers the fix.
- **[SUGGESTION]** `flake.nix` — no `checks` output exists, so nothing automatically proves
  the module evaluates or the package builds; a `nixosTest` VM check would close the gap. The
  gap is recorded in `Docs/NIXOS.md` §11 and in the ADR; acceptable for the first PR.
- **[SUGGESTION]** `nix/module.nix` — the push-sender system units are not ported, so
  `push_notifications = true` has no sender on NixOS. Recorded in §11; needs its own PR with
  the `DynamicUser` socket pair of ADR 2026-10-23.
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
