# Walkthrough 387: Fedora Package Built Once in CI

GitHub #789 (CI wall time), change C2, PR 2 of the plan in `AI/architect_spec_ci_wall_time.md`.
Branch `chore/ci-fedora-single-build`. ADR 2026-12-12 "Fedora Package Built Once in CI", which
implements item (2) of ADR "CI Wall Time" (PR 1). Matrix rows CIF1–CIF5.

## Context

On push to `main`, `Package deployment (fedora, Docker)` took about 30 minutes and ended the run.
It compiled the same tree three times:

1. a host `cargo build --locked --release --workspace` in `tests/distro/fedora_rhel_test.sh`
   (5.8 min), which the RPM path never reads;
2. `rpmbuild` `%build` from the source tarball (7.9 min, plus 3.3 min for debuginfo);
3. `tests/docker/test_packages.sh`, which ran `scripts/build_rpm.sh` again (another 7.9 + 3.3 min).

## Change

- `tests/distro/fedora_rhel_test.sh` resolves the install mode (rpm when `rpmbuild` and `rpm` exist,
  otherwise install-sh) before Step 1. The host workspace build runs only in the install-sh mode
  without `--skip-build`. The ONNX Runtime prefetch still runs in both modes, because it warms the
  download that `%build` uses. Step 2 installs the RPM for the resolved mode.
- `tests/docker/test_packages.sh` parses its arguments first. It accepts only `--skip-build`, and any
  other argument exits 2. With `--skip-build`:
  - its own `cargo build` is skipped;
  - the RPM branch calls `reuse_built_rpm target/packages "$(soos_pkg_version)" "$(uname -m)"`
    instead of `build_rpm.sh`. That function requires exactly one `soos-[0-9]*.rpm`, and its header
    must read `soos <version> <arch>`. Otherwise the harness fails with exit 1.
  The Debian and Arch branches are unchanged. The harness still has a single `exit 0`.
- `.github/workflows/ci.yml`, job `distro-deploy`: the package step runs
  `test_packages.sh --skip-build` on the same image and named volume as the build step before it.
  The job banner says why. `package-deploy` (ubuntu) keeps the plain call.
- Docs: `Docs/CI_CD_AND_SECURITY.md` (the `distro-deploy` row, the build-freshness paragraph, a
  Performance Design bullet) and `Docs/PAM_DOCKER_TEST_MATRIX.md`. The QFX1 matrix wording notes
  the Fedora install-sh-only build.

## Contracts (TDD)

`tests/invariants/src/ci_fedora_single_build_contract.rs` was written first. Nine of its ten tests
failed before the change. The tenth, `test_cif2_debian_and_arch_branches_are_unchanged`, guards
behaviour that already existed.

- CIF1: runs the real harness with `--bogus`, `--rpm`, `-h`, `--skip-build --bogus` and
  `--skip-build extra`. Each must exit 2 before a `cargo` shim is reached. Also pins the parser and
  the build guard.
- CIF2: the shape of the RPM branch. It also runs the extracted `reuse_built_rpm` against an `rpm`
  shim: a single matching package is accepted, and the function prints only its path. These are
  refused: no package, debuginfo only, two packages, another version, another architecture, and an
  unreadable header.
- CIF3: the order of the Fedora mode probe, the prefetch and the build, and the guards around them.
- CIF4: the `ci.yml` step order, volume and image, and that `--skip-build` is passed once.
- CIF5: the ADR, the docs and the banner.

No existing assertion was changed. QFX1, `test_package_harness_fails_closed`,
`test_ci_runs_fedora_and_arch_deployment`, `test_docker_harnesses_prefetch_and_share_the_onnxruntime_cache`,
the UPG and QFU3 needles, and POA3 all pass unchanged.

## Verification

- Local: `cargo test --locked -p soos-invariants -p soos-test-fixtures --all-features`,
  `cargo clippy -p soos-invariants --all-targets --all-features -- -D warnings`,
  `cargo fmt --all -- --check`, and `bash -n` on both harnesses. Shellcheck is not installed on
  this machine, so the CI `lint` job runs it.
- Not verifiable without Docker: the real Fedora and Arch containers. Only a `main` run (or a
  `workflow_dispatch` of the branch) proves that `rpm -qp --queryformat` reads
  `soos <version> x86_64` from the package that `fedora_rhel_test.sh` built, and measures the
  time. Expected: Fedora ~30 → ~13–14 min, and `main` run end ~31 → ~16 min, bounded by
  `system-onnxruntime`. CIF5 stays Pending until three `main` runs are measured
  (spec section 5.2).
