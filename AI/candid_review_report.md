# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/ci-fedora-single-build`
- **Base (merge-base)**: `37b48b54` (origin/main after #791)
- **Reviewed-Diff-Fingerprint**: `487fae4d56b67cb8fa3e5a81d1c3893f0ca508072f1ddeacf76b26d3b317565a`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/387_ci_fedora_single_build.md`, `Docs/CI_CD_AND_SECURITY.md`,
  `Docs/PAM_DOCKER_TEST_MATRIX.md`, `tests/distro/fedora_rhel_test.sh`,
  `tests/docker/test_packages.sh`, `tests/invariants/src/ci_fedora_single_build_contract.rs`,
  `tests/invariants/src/lib.rs`

## 1. Executive Summary

The diff removes two of the three release builds of the Fedora `distro-deploy` job (GitHub #789
C2). `fedora_rhel_test.sh` resolves its install mode before Step 1 and runs the host
`cargo build --locked --release --workspace` only in the install-sh mode, since the RPM mode never
reads `target/release/` (`build_rpm.sh` archives the tree without `target/`, and `%build` compiles
in a fresh `/tmp` tree; no `CARGO_TARGET_DIR` is set in `Dockerfile.fedora`). `test_packages.sh`
gains a single optional `--skip-build`, parsed before any work; under it the RPM branch reuses the
one main RPM in `target/packages/` after checking its header (`soos <Cargo.toml version> <uname -m>`)
and fails closed otherwise. `ci.yml` passes `--skip-build` only in `distro-deploy`, on the step that
follows the build in the same job, image and named volume.

No production (PAM, daemon, crate) code changes. No existing assertion is modified. The new
contracts CIF1–CIF5 run the real harness and the extracted `reuse_built_rpm` against shims and are
not vacuous. One minor robustness note and three suggestions, no CRITICAL or MAJOR finding.

**Re-review after the rebase onto #791 (CI Wall Time PR 1).** The diff stat is unchanged (10 files,
+830/-35) and the `ci.yml`, harness and contract hunks are identical to the previous review. Rebase
damage check: `AI/DECISIONS.md` holds one ADR "CI Wall Time" (line 265) followed by one ADR "Fedora
Package Built Once in CI" (line 266), no duplicate; `AI/VERIFICATION_MATRIX.md` has one
`ci-wall-time` component (CIW1, CIW-S1, CIW-S2) and one `ci-fedora-single-build` component with
CIF1–CIF5 each exactly once; the `ci.yml` header job list and the Job 1–10 banners are intact, and
the diff only touches the Job 9 banner and the `distro-deploy` package step; walkthrough 386 is
`386_ci_wall_time_system_onnxruntime_off_prs.md` and 387 is the next free number. The contract run
recorded in section 2 predates the rebase; the coordinator re-runs the invariants on the rebased
tree.

## 2. Test Changes

Mechanical listing from the frozen patch:

- Test files touched: `tests/invariants/src/ci_fedora_single_build_contract.rs` (new),
  `tests/invariants/src/lib.rs` (one new `mod` line, `#[cfg(all(test, unix))]`),
  `tests/docker/test_packages.sh`, `tests/distro/fedora_rhel_test.sh` (harnesses, not Rust tests).
- Removed or changed `assert` / `#[test]` / `proptest!` / `should_panic` lines: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- `mod tests` changes: none.
- `AI/VERIFICATION_MATRIX.md` QFX1 row: wording extended to record the Fedora install-sh-only host
  build; its evidence tests (`artifact_freshness_contract`) are unchanged and still pass. This is a
  scoped amendment recorded by the new ADR (amends item (1) of ADR 2026-09-30 for the RPM mode only),
  not a weakening: `test_release_harnesses_always_run_the_locked_workspace_build` still requires the
  exact build line in all four harnesses, and the existence-guard check still applies.

Run: `cargo test --locked -p soos-invariants --all-features -- ci_fedora artifact_freshness
packaging_ownership distro_matrix arch_faillock_ci upgrade_procedure installer_templates
quality_followups pam_response_expiry` → 97 passed, 0 failed (sources touched first, shared
target under the build lock).

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Reused RPM provenance.** Scenarios tried:
  - Fresh GitHub-hosted runner: the Docker daemon and the `soos-distro-target-fedora` volume are
    new per job (each matrix leg is its own VM), so `target/packages/` is empty before step 1. Step 1
    (`run_distro_validation.sh fedora`, never passed `--skip-build`, enforced by CIF4) builds,
    installs and rolls back the RPM; step 2 only runs if step 1 succeeded. The single main RPM in the
    volume is therefore the one this job built. PASS.
  - Step 1 fell back to install-sh (no `rpmbuild`): step 2 fails on its own `rpmbuild` check, and
    there would be no main RPM anyway (count 0 → exit 1). PASS.
  - Persistent volume with a previous version's RPM (self-hosted/local re-run after a version bump):
    two `soos-[0-9]*.rpm` → exit 1. PASS (fail closed).
  - Foreign package with a matching file name but a different header name, version or arch: the
    header check rejects it. PASS.
  - Same-NVR RPM left from an older source tree, with step 1 not re-run (local manual use of
    `--skip-build` only): accepted. In CI step 1 always rebuilds and `build_rpm.sh` `cp`s over the
    same file name, so it cannot occur there. See MINOR-1.
  - `soos_pkg_version` failure inside the argument substitution: the version becomes empty, the
    header comparison fails, exit 1. PASS.
  - debuginfo/debugsource packages: excluded by the `soos-[0-9]*` glob. PASS.
- **Same package content as before.** Before, step 2 built a second RPM from the identical
  checkout with the identical image and spec; now it tests the exact RPM step 1 installed. Every
  check of the RPM branch (no key material, distro templates, root-owned archive, unit/run layout,
  `rpm -i`, upgrade, removal, fresh-host reinstall, `%ghost` legacy upgrade) still runs after the
  guard on both paths (CIF2 pins the order). The legacy-upgrade helper builds its own stub spec and
  never reads `target/release/`. PASS.
- **Debian and Arch.** The `ubuntu|debian` and `arch` case branches are byte-identical and
  `package-deploy` (ubuntu) keeps the plain call. The only Arch effect is in CI: `distro-deploy`
  (arch) now skips the harness's `cargo build` before `build_arch.sh --skip-build`. That build was a
  no-op: step 1 (`arch_linux_test.sh`, no `--skip-build`) built `target/release` in the same image,
  volume and environment (the step-2 container gets no extra env; `SOOS_BINDIR` is unset in both),
  and step 1 failing stops the job. Documented in ADR item (3). See SUGGESTION-2.
- **Fedora harness reorder.** Mode resolution moved after the dry-run exit, with the identical probe
  and fallback; the dry-run plan is unaffected. No remaining code line of `fedora_rhel_test.sh`
  reads `target/release`. The prefetch still runs in both modes. PASS.

### PAM Concurrency & Deadlines

No change under `crates/pam` or any runtime code. N/A — PASS.

### Panic Safety & Fail-Closed

No production Rust code. Shell paths fail closed: unknown argument → exit 2 before any build;
unusable RPM → `return 1` → `|| { error; exit 1; }`. PASS.

### Test Integrity & Anti-Weakening

- No existing assertion changed (section 2 listing). QFX1, the distro matrix, packaging ownership,
  Arch faillock CI, upgrade and installer contracts pass unchanged.
- Vacuity check of the new contracts:
  - CIF1 runs the real script with a failing `cargo` shim; a harness that ignored its arguments or
    accepted `-h` would reach `cargo` (or exit differently) and fail the exit-2 assertion.
  - CIF2 runs the extracted `reuse_built_rpm`: removing the count check, the header comparison, or
    the `rpm -qp` error check would each let one of the six fail-closed cases through; the positive
    case pins that a debuginfo file is never printed. The shape test requires a single
    `build_rpm.sh` call, on the non-skip path, and the package checks after the guard.
  - CIF3/CIF4 locate exact guard lines and step order; a missing or reordered line panics.
  - CIF4's `matches("test_packages.sh --skip-build").count() == 1` does not match the banner text
    (`test_packages.sh with --skip-build`), so it counts only the real call.
  PASS.

### Memory, Bounds & Secrets

No secrets, keys or frames involved; the scratch dirs live under `target/` and are removed. PASS.

### Supply Chain & Automation

- `ci.yml`: only the `run:` argument and the banner change; no new action, no permission change, no
  `${{ github.event.* }}` interpolation (`DISTRO` still flows through `env:`).
- Shell under `set -euo pipefail`: `nullglob` is enabled only around the array glob and reset; all
  expansions are quoted; `found="$(rpm -qp ...)"` is checked with `if !`; the success log goes to
  stderr so the command substitution captures only the path; `readonly SKIP_BUILD` after parsing.
  The relative `scripts/` and `target/` paths rely on `WORKDIR /workspace`, as the existing calls
  already did. `shellcheck --severity=error` runs in CI lint (not installed locally; a `source=`
  directive is present). PASS.

### English-Only Policy

Code, comments, logs, ADR, docs, matrix rows and walkthrough 387 are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/docker/test_packages.sh` (`reuse_built_rpm`) — provenance is proven by
  uniqueness plus `NAME VERSION ARCH`, not by build identity. A same-version RPM left in a reused
  volume from an older tree would be accepted when a human runs `--skip-build` without re-running
  the deployment step. Not reachable in CI (ephemeral volume, step 1 always rebuilds and overwrites
  the same file name, step 2 runs only after step 1 succeeds). Optional hardening: have
  `fedora_rhel_test.sh` record the SHA-256 of the RPM it installed next to it and verify it in
  `reuse_built_rpm`, or compare `%{BUILDTIME}` against a marker written by step 1.
- **[SUGGESTION]** `.github/workflows/ci.yml` `distro-deploy` — for Arch, `--skip-build` now also
  removes the (no-op) rebuild; equivalent today because both steps share the image, volume and
  environment. If a future change passes build-affecting env (for example `SOOS_BINDIR` or feature
  flags) to only one of the two steps, the Arch package step would silently reuse the step-1
  binaries; keep the two `docker run` environments aligned.
- **[SUGGESTION]** `AI/DECISIONS.md` ADR "CI Wall Time" item (2) says the Fedora pull request
  "appends its item here", while this branch records a separate ADR "Fedora Package Built Once in
  CI" that cites item (2), and its status still says "once both are merged" although PR 1 is now on
  `main`. Not rebase damage and not a contract failure (CIF5 needles hold); a later docs touch can
  point item (2) at the new ADR.
- **[SUGGESTION]** CIF5 timing stays Pending until three `main` runs are measured, as recorded.

## 5. Final Verdict

**VERDICT: APPROVED**
