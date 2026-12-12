# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/ci-ubuntu-caches`
- **Base (merge-base)**: `c42948a7`
- **Reviewed-Diff-Fingerprint**: `71a10fc1814301cfd35666d16e00bd4a44bf255368a693ac2730363f64791386`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/389_ci_ubuntu_target_and_image_caches.md`, `Docs/CI_CD_AND_SECURITY.md`,
  `tests/distro/run_distro_validation.sh`, `tests/docker/docker_target_cache.sh`,
  `tests/invariants/src/ci_wall_time_contract.rs`

## 1. Executive Summary

The diff adds two caches to the `package-deploy` job. The first restores the registry-dependency
outputs of the ubuntu Docker release target (`release/{deps,.fingerprint,build}` minus `*soos*`)
into the named volume through a new helper. The second is a BuildKit `type=gha` layer cache for
`tests/docker/Dockerfile.ubuntu`, with an opt-in `SOOS_DISTRO_IMAGE_PREBUILT=1` in the distro
runner.

Every cache write is main-only. The restored archive is checked by member name and member type
before root extracts it, every failure path builds cold, and workspace outputs are never cached,
so the packaged binaries are always rebuilt from the tree (QFX1 holds).

This is the second review. The first review (fingerprint `dbc12bf3…`) raised two MINOR findings
and one SUGGESTION, and fixup `57a01f1d` resolves all three (see section 4). No existing
assertion is weakened, and there is no open finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- **Test files touched:**
  - `tests/invariants/src/ci_wall_time_contract.rs`: new CIW3/CIW5 tests and helpers.
  - `tests/distro/run_distro_validation.sh` and `tests/docker/docker_target_cache.sh`: harness
    scripts, not test assertions.
- **Removed or changed assertions against `origin/main`:** none. The only removed line is the
  ADR status line of `AI/DECISIONS.md`, which was rewritten and carries no assertion.
- **Changes inside the branch (fixup `57a01f1d`):** both strengthen the contract.
  - The `TARGET_RESTORE_KEYS` needle now requires the hash-scoped fallback, which is narrower.
  - The seed test adds a symlink case and a hardlink case. Each case asserts that its fixture
    really holds an `l` or `h` member, so neither case can pass vacuously.
- **New escape hatches (`#[ignore]`, `should_panic`, tolerance):** none.
- **Reviewer run:** `cargo test --locked -p soos-invariants --all-features ci_wall_time` (the
  result is in the commit that adds this report).

## 3. Deep Reasoning Audit

### Logic & Architecture

**The cache key** is `docker-target-ubuntu-<hashFiles(rust-toolchain.toml, Dockerfile.ubuntu)>-<registry digest>`.
The registry digest covers:
- name, version, source and checksum of every Cargo.lock package that has a `source`;
- the non-comment lines of every `[profile*]` section of Cargo.toml.

Scenarios tried:
- A workspace version bump does not change the key, as intended.
- A `[profile.release.package.x]` section and a git dependency both change the key.
- Flags that are not in the key are in cargo's own fingerprint, so a mismatch rebuilds rather
  than reuses. That costs build time, not correctness.

**Restore and save:**
- Pull requests fall back only to entries with the same toolchain and Dockerfile hash
  (`format('docker-target-ubuntu-{0}-', hashFiles(...))`); `hashFiles` is valid in `with:`.
- `main` has no fallback.
- Pack and save run only when `main` misses the cache, after `test_packages.sh`.

**`SOOS_DISTRO_IMAGE_PREBUILT`** must be unset, empty or `1`. The runner checks it before it
touches Docker. If it is `1` and the image is missing, the runner exits 1. PASS.

### PAM Concurrency & Deadlines

Not touched: the diff changes only CI and test harnesses. PASS (N/A).

### Panic Safety & Fail-Closed

**Cold builds.** Each of these cases gives a cold build:
- a missing archive;
- corrupt bytes or a truncated zstd stream;
- a member outside the three cached directories;
- a symlink or hardlink member;
- a partial extraction.

In every case the volume is recreated empty, a `::warning::` is printed and the step exits 0.

**Freshness (QFX1).**
- The pack step's `--exclude='*soos*'` matches every workspace package, bin and lib name. The
  only exceptions are the `crates/protocol/fuzz` targets, which are not workspace members.
- Final binaries and packages are never archived, so workspace crates always rebuild. PASS.

### Test Integrity & Anti-Weakening

The tests are behavioral: they run the real scripts against `sudo` and `docker` shims, with
real `tar --zstd`.
- The pack test checks which members the archive holds.
- The seed tests check the restore, the archive removal, the warning and the empty volume, for
  every bad-archive case listed above.
- The key test checks both the inputs that change the key and the inputs it ignores.
- The CIW5 tests cover both `image inspect` exit codes and the invalid values.

A wrong implementation would fail these tests. PASS.

### Memory, Bounds & Secrets

**`archive_is_ours`** now reads both `tar -tf` and `tar -tvf` of the archive and requires:
- the two listings to have the same number of lines;
- every name to be under `release/(deps|.fingerprint|build)` with no `..` component;
- every entry type to be `-` (regular file) or `d` (directory).

Verified locally with GNU tar: an archive holding a hardlink (`h`), a symlink (`l`) or a FIFO
(`p`) is refused, and a plain `release/deps` archive is accepted. Escaped names keep the
listings one line per member.

**Extraction** runs as root with `--no-same-owner --no-same-permissions`, and every argument is
quoted. The volume name, the archive path and the mountpoint are all validated first.

**Secrets.** No token reaches a container, and the cache helper never starts one. PASS.

### Supply Chain & Automation

- **Main-only writes.** `actions/cache/save` and the BuildKit `cache-to` both require
  `github.ref == 'refs/heads/main'`. Restore never writes, and pull-request cache entries are
  not visible to `main`.
- **Pinning.** All actions are pinned by full SHA, identical to the existing pins in `ci.yml`.
- **No event-payload interpolation.** `${{ github.event.* }}` appears in no `run:` step.
- **Permissions** are unchanged.

PASS.

### English-Only Policy

All code, comments, docs, ADR text, the matrix and walkthrough 389 are in English. PASS.

## 4. Detailed Findings & Action Items

The first review's findings, as fixed by `57a01f1d`:
- **MINOR 1, now resolved:** the member allow-list checked names only. It now also checks entry
  types, the extraction adds `--no-same-permissions`, and the seed test has symlink and hardlink
  cases.
- **MINOR 2, now resolved:** the pull-request `restore-keys` fallback could cross toolchain and
  Dockerfile changes. It is now scoped to their hash, and the CIW3 needle pins that scope.
- **SUGGESTION, now resolved:** the job comment and the docs now say that workspace crates
  rebuild because the archive excludes every `*soos*` output.

No new findings.

## 5. Final Verdict

**VERDICT: APPROVED**
