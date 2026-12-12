# Architect Spec — Issue #789: chore(ci): cut CI wall time

Branch `chore/ci-wall-time` (from `origin/main` at `8059c564`). Phase 1 deliverable. It feeds the
plan-evaluator, tester-agent, auditor-agent and developer-agent. This spec writes no test and no
implementation. It changes no Rust type: the blast radius is `.github/workflows/ci.yml`, two or
three Docker/distro harness scripts, the documentation and the invariant contracts that pin them.
The auth path (PAM → daemon → camera → vision) is not touched, so there is no latency budget
section.

**Owner decisions (2026-12-12):**

- **Q1**: keep the job name "System ONNX Runtime (Arch, offline, advisory on PRs)".
- **Q2** (nextest in CI) and **Q3** (extra caches) are **deferred**. **C3, C4 and C5 are out of
  scope for now** and are recorded as Deferred in the ADR "CI Wall Time".
- In scope: **PR 1 = C1** (this branch) and **PR 2 = C2** (branch `chore/ci-fedora-single-build`).

---

## 0. Measured Baseline (2026-12-12)

All figures come from `gh run view <id> --json createdAt,jobs` and from the job logs. Times are in
minutes from the run's `createdAt`.

| Run | Event | → `CI Success` | → last job | ubuntu package-deploy | test |
|---|---|---|---|---|---|
| 48959178632 | PR | 10.8 | 15.7 | 8.5 | 6.8 |
| 48955708438 | PR | 13.6 | 15.7 | 11.8 | 6.8 |
| 48957605303 | PR | 8.0 | 15.8 | 7.0 | 6.6 |
| 48954246553 | PR | 7.4 | 14.5 | 5.7 | 7.2 |
| 48953126300 | PR | 10.3 | 13.8 | 9.5 | 7.6 |
| 48960668954 | push | 8.6 | **31.0** | 7.8 | 6.8 |
| 48959120885 | push | 9.5 | 25.3 | 8.8 | 7.9 |
| 48954439480 | push | 10.5 | 26.3 | 8.5 | 7.8 |

A PR run has 17 executed jobs and a push run has 22. GitHub-hosted Linux runners of this public
repository have 4 vCPUs. The repository's Actions cache already holds **10.68 GB in 66 entries**
(`gh api repos/soos-security/soos/actions/cache/usage`), which is at the 10 GB budget. Every main
push saves `v0-rust-test` (~494 MB), `v0-rust-clippy` (~317 MB) and `v0-rust-portable-macos`
(~195 MB) entries, plus `pam-sandbox` BuildKit blobs (~460 MB). **Cache budget is a binding
constraint for every proposal below.**

### 0.1 Step-level anatomy of the long jobs (run 48960668954, push)

| Job | Step breakdown (min) |
|---|---|
| Package deployment (fedora) **30.3** | image 1.5 · prefetch 0.3 · host `cargo build --release --workspace` **5.8** · `rpmbuild` `%build` (a second cold build, from the source tarball in a fresh `/tmp/soos_rpmbuild.*` tree) **7.9** · `%install`/debuginfo **3.3** · RPM tests 0.1 · then `test_packages.sh`: no-op host build 0.1 · `build_rpm.sh` again: `rpmbuild` (a **third** cold build) **7.9** + debuginfo **3.3** · checks 0.1 |
| System ONNX Runtime **15.3** | image 1.5 · fetch 1.6 · offline release build 4.5 · tests 1.2 · toolchain 0.1 · release dry run 5.6 (tarballs ~1, offline release build from tarballs 4.7) |
| Package deployment (ubuntu) **7.8** | image 1.4 (apt 0.6, rustup 0.6) · prefetch 0.25 · cold release build **4.7** (dependencies done after 2.2, workspace-crate tail 2.5) · deb install and checks ~0.4 · `test_packages.sh` 0.8 (its `cargo build` is a 3 s no-op on the same volume) |
| Package deployment (arch) **7.8** | image 1.5 · cold release build 4.4 · checks 1.4 |
| systemd unit acceptance **4.1** | two images ~1.5 · `cargo build --release -p soos-daemon -p soos-admin-cli` 1.7 · tests ~0.9 |
| push sender system unit **2.2** | two images ~1.0 · `cargo build --release -p soos-push-sender` 0.55 · tests ~0.6 |
| Test **6.8** | rust-cache restore 0.1 · `cargo test --no-run` 1.6 (warm cache) · `cargo test` **4.5** (453 binaries run one after another; `soos_invariants` alone 105 s, the `soos-remote` and `soos-daemon` `tests/it` binaries 31 s and 24 s, `enroll_camera_busy_tests` 23 s) · latency step 0.1 |
| Clippy **1.8–2.1** | warm cache |

---

## 1. Current Critical Path, Job by Job

### 1.1 Pull request run (example 48959178632, `CI Success` at 10.8, end at 15.7)

```
t=0.0  lint (0.5) ────────────────┐
t=0.0  test (6.9, no needs) ──────┼───────────────────────────────┐
t=0.0  clippy, security, portable-macos (≤2.7)                    │
t≈0.6–2.0 (after lint; queueing visible: start spread 0.7–2.0)    │
       package-deploy ubuntu (8.6) ──────────────────────────────►│ CI Success at ~10.2–10.8
       systemd-unit (4.8), push-sender-unit (2.1), setup-* (≤2.1),│
       pam-integration (1.4), pam-rollback, authselect, polkit,   │
       desktop-metadata (≤1.3)                                    │
       system-onnxruntime (13.5, advisory) ─────────────────────────────────► run ends ~15.7
```

1. `lint` (0.5) gates every Docker job (`needs: lint`).
2. **`package-deploy` (ubuntu)**, 5.7–11.8 min, is the longest required job: a cold
   `cargo build --release --workspace` inside a fresh container with no Cargo cache (4.7 of its
   7.8–8.6 min), plus 1.4 min of image build.
3. **`test`**, 6.6–7.6 min, is the second longest required job. It runs no Docker and needs
   nothing, so it ends at ~7.
4. `CI Success` = `lint` + `package-deploy` + queueing ≈ 7.4–13.6 min.
5. **`system-onnxruntime`** (advisory on PRs, 13.5–15.3 min) keeps the run pending for
   3–5 min after `CI Success`. `scripts/pr_loop.sh` waits for it: `gh pr checks --watch
   --fail-fast` returns only when every check has finished. **The PR loop therefore waits ~15–16
   min, not ~10.**

### 1.2 Push-to-main run (48960668954, `CI Success` at 8.6, end at 31.0)

1. The PR-path jobs finish by 8.6.
2. `system-onnxruntime` ends at 15.9 (`ci-success-main` then completes).
3. **`distro-deploy` (fedora), 30.3 min**, ends the run, through three cold release builds
   (§0.1). `distro-deploy` (arch) 7.8 and `distro-pam-matrix` ≤2.5 are not critical.

---

## 2. Ranked Changes

The savings are estimates from the step timings in §0.1. Each PR must report measured numbers
(§5). The changes are ranked by (saving on the PR loop or main) ÷ (risk + contract churn).

### C1 (rank 1). Run `system-onnxruntime` on push to `main` and on manual dispatch only

- **Change**: in job `system-onnxruntime`, `if: github.event_name != 'schedule'` becomes
  `if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'` (the same
  condition as `distro-deploy`, with no `${{`, because SORT-S5 forbids it in this job). It still
  runs the release dry run. `ci-success-main` is unchanged, so the job stays **required on main**.
  On PRs it shows as `skipping`. Its name stays in `ADVISORY_CHECKS` of
  `scripts/pr_checks_gate.sh`, which is harmless and keeps MAC5 unchanged. A contributor who wants
  the signal before merging runs `gh workflow run ci.yml --ref <branch>`, which runs the full
  main-only set on that branch (fedora, arch, system ONNX Runtime and the dry run).
- **Saving**: PR loop −3 to −5 min (the run then ends with `CI Success`; the only other
  non-required check, `portable-macos`, ends at ≤2.7). One fewer job per PR run and 13–15
  runner-minutes freed per PR run, which eases the concurrent-job limit. Main: none.
- **Risk**: low. A regression of the system ONNX Runtime build or of the release dry run (live
  Arch `[extra]` state, MSRV, offline vendoring) surfaces on `main` (`ci-success-main` red)
  instead of on the PR. That is the same signal it gives today, since it is advisory on PRs and
  never blocked a merge. Mitigations: the dispatch command, and `Cargo.lock` / feature-graph
  regressions are still caught on PRs by SORT-S1..S4/S6 (invariants in `test`) and by clippy's
  `--all-features`.
- **Files and jobs**: `.github/workflows/ci.yml` (job `system-onnxruntime`: its `if:`; its
  banner comment lines 457–474; the header comment lines 26–34); `scripts/pr_checks_gate.sh`
  (comment only, the list is unchanged); `scripts/pr_loop.sh` (comment lines 178–182 only);
  `Docs/CI_CD_AND_SECURITY.md` §"System ONNX Runtime Job (GitHub #375)" and §"Advisory macOS Job
  and the Merge Gate"; `AI/DECISIONS.md` (new ADR §6); `AI/VERIFICATION_MATRIX.md` (row CIW1);
  `tests/invariants/src/system_onnxruntime_contract.rs`.
- **Invariants touched**: **SORT-S5** `test_sort_s5_ci_job_runs_offline_arch_harness` pins the
  `if: github.event_name != 'schedule'` needle. This is a Planned Contract Migration: replace the
  needle with the push/dispatch condition and add `!job.contains("pull_request")`. Every other
  assertion stays as it is: `needs: lint`, `timeout-minutes: 75`, the run line, the name, no
  `continue-on-error`, no `${{`, SHA pins, ci-success excludes it, ADVISORY_CHECKS lists it, and
  the exact `ci-success-main` needs/if/RESULTS. RDR-S1 and RDR-S7 (dry run inside this job) are
  untouched, and MAC5 is untouched. The ADR amends item (6) "CI" of ADR 2026-10-13 "Distribution
  Builds: System ONNX Runtime" ("runs on pull requests and pushes") and item (4) "CI placement" of
  ADR 2026-10-18 "Release Dry Run Publishes Nothing", which only inherits the trigger.
- **Owner question Q1**: keep the check name "System ONNX Runtime (Arch, offline, advisory on
  PRs)" (zero churn; recommended for this PR) or rename it to "…, main only". A rename touches
  `SORT_JOB_NAME`, `SYSTEM_ORT_JOB_NAME` (MAC5's exact list), `pr_checks_gate.sh` and the docs.

### C2 (rank 2). Fedora deployment: one release build instead of three (main only)

- **Change**:
  1. `tests/distro/fedora_rhel_test.sh`: decide the install mode (rpm when `rpmbuild` and `rpm`
     exist, otherwise install-sh) **before** Step 1. Run the host
     `cargo build --locked --release --workspace` only when the mode is `install-sh` and
     `--skip-build` is not given. `rpmbuild`'s `%build` compiles the RPM payload itself, and
     nothing in the RPM path reads the host `target/release/` (checked: the harness reads only
     `target/packages/soos-[0-9]*.rpm`). Keep `bash scripts/prefetch_onnxruntime.sh` in both modes:
     it warms the ort-sys download that `%build` uses.
  2. `tests/docker/test_packages.sh`: add an optional `--skip-build` (the only accepted argument;
     any other argument is an error with exit 2). With it, the script skips its
     `cargo build --locked --release --workspace`, and the RPM branch **reuses**
     `target/packages/soos-[0-9]*.rpm` instead of running `scripts/build_rpm.sh --skip-build`. If
     no such package exists, it fails closed (error, exit 1) and never rebuilds or skips the checks
     silently. The deb and Arch branches are unchanged: they still repackage from
     `target/release/` with `--skip-build`, as today.
  3. `ci.yml` job `distro-deploy`, step "Package content…": `bash
     /workspace/tests/docker/test_packages.sh --skip-build`. The preceding step of the same job
     built every artifact into the same named volume `soos-distro-target-${DISTRO}`: the RPM for
     fedora, `target/release` for arch. Job `package-deploy` (ubuntu) keeps calling it without the
     flag, because its build is a 3 s no-op.
- **Saving**: fedora 30.3 → ~13–14 min (−5.8 host build, −11.2 second `rpmbuild` and debuginfo).
  Main run end 31 → **~16 min**, now bounded by `system-onnxruntime` (15.3). About 17
  runner-minutes freed per main push. PR: none.
- **Risk**: low to medium. It changes harness behaviour. With `--skip-build`, the RPM tested by
  `test_packages.sh` is the one `fedora_rhel_test.sh` already installed and rolled back, which
  is the right artifact (byte-identical to rebuilding from the same tree, minus the build
  timestamp). Locally, `--skip-build` stays opt-in, so a stale RPM in a reused volume is only used
  when a developer asks for it, the same contract `--skip-build` already has for the deb and arch
  harnesses (QFX1 wording "unless the caller explicitly passes `--skip-build`").
- **Files and jobs**: `tests/distro/fedora_rhel_test.sh`, `tests/docker/test_packages.sh` (usage
  header plus the argument parser), `ci.yml` job `distro-deploy` and its banner (lines 621–632),
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/PACKAGING_AND_PROVISIONING.md` (if it documents the harness
  usage), ADR item, matrix row CIW2.
- **Invariants touched**, all of which must stay green unmodified:
  - QFX1 (`artifact_freshness_contract.rs`): the `cargo build --locked --release --workspace`
    line must stay in both scripts, and no `if [[ ! -f …release/… ]]` existence guard may wrap a
    build.
  - `test_package_harness_fails_closed` (`distro_matrix.rs`): **exactly one** `exit 0` in
    `test_packages.sh`, so the argument parser must not add an `exit 0`; use usage → exit 2.
  - `test_ci_runs_fedora_and_arch_deployment`: the substrings `tests/docker/test_packages.sh`,
    `"soos-distro-target-${DISTRO}":/workspace/target` and `"soos-distro-val-${DISTRO}"` stay.
  - `test_docker_package_test_covers_rpm_upgrade_from_ghost_owned_key` (`quality_followups.rs`):
    the RPM branch keeps `verify_rpm_upgrade_keeps_ghost_owned_key`.
  - UPG branch needles (`upgrade_procedure_contract.rs`).
  - POA3 (named volume on `/workspace/target`).
  - BP8 (no `--profile`).
  - `distro_matrix` #163 runner checks.

  The new contract CIW2 adds: the RPM branch with `--skip-build` never calls `build_rpm.sh`; it
  fails closed when no package exists; `fedora_rhel_test.sh` builds on the host only in
  install-sh mode; and `distro-deploy` passes `--skip-build` only on the step that follows the
  build in the same job and volume.

### C3 (rank 3, Deferred by owner Q3). Persistent Cargo target for the ubuntu `package-deploy` build

- **Change** (`ci.yml` only; no harness change, the named volume is kept):
  1. Before the deploy step: `mkdir -p ~/.cache/soos-docker-target`, then
     `actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0` (the existing pin,
     `id: docker-target-cache`, `path: ~/.cache/soos-docker-target`), with:

     ```
     key: docker-target-ubuntu-${{ hashFiles('Cargo.lock', 'rust-toolchain.toml', 'tests/docker/Dockerfile.ubuntu') }}
     restore-keys: ${{ github.event_name == 'pull_request' && 'docker-target-ubuntu-' || '' }}
     ```

     The prefix fallback applies **on pull requests only**. A main run with a new key builds cold,
     so the saved target never accumulates outputs of old dependency versions. Then seed the volume
     without mounting `/workspace`:

     ```
     docker volume create soos-distro-target-ubuntu
     if [[ -f ~/.cache/soos-docker-target/target.tar ]]; then
       sudo tar -C "$(docker volume inspect -f '{{ .Mountpoint }}' soos-distro-target-ubuntu)" \
         -xf ~/.cache/soos-docker-target/target.tar
     fi
     ```

  2. `run_distro_validation.sh ubuntu` runs unchanged. It mounts the pre-seeded named volume, and
     cargo reuses every registry-dependency artifact, whose fingerprints are hash-based. It
     rebuilds every workspace crate, because the fresh checkout gives new source mtimes, which also
     keeps GitHub #244 freshness.
  3. After the `test_packages.sh` step, **main only** (`if: github.ref == 'refs/heads/main' &&
     steps.docker-target-cache.outputs.cache-hit != 'true'`), `sudo tar` the volume's mountpoint
     into `~/.cache/soos-docker-target/target.tar` with `--exclude='*soos*'` (every workspace-crate
     output under `release/` and the `release-dry-run` scratch, if any; no third-party crate name
     contains `soos`) and `--exclude=./packages`, `chown` the archive to the runner user, then
     `actions/cache/save@55cc8345…` with the same `path` and `key`.
- **Saving**: package-deploy 7.8–8.6 → ~6.0–6.5 min (cold 4.7 + 0.25 prefetch → warm ~2.5–3
  workspace tail + ~0.5 restore and seed). PR `CI Success` −1.5 to −2.5 min. It stays the critical
  job until C5.
- **Risk**: low to medium.
  1. Cache budget: the entry is estimated at 0.5–1.2 GB compressed (the developer measures it;
     acceptance ≤ 1.5 GB). It is written only when `Cargo.lock`, the toolchain or the Dockerfile
     change, so far less often than the per-commit rust-cache entries, but it adds eviction
     pressure on a cache that is already full. If the measured hit rate of `v0-rust-test` /
     `v0-rust-clippy` on PRs drops, `test` and `clippy` slow down: watch the "Build test binaries"
     step.
  2. Poisoning: the archive contains build-script executables that later run as root inside the
     disposable container. Only main writes the archive (§4), so it carries the trust of `main`.
  3. A corrupt archive makes `tar` fail and the step fail. It fails closed: the developer must not
     add `|| true`.
- **Files and jobs**: `ci.yml` job `package-deploy` (new steps before "Deploy the .deb…" and after
  "Package content…") and its banner (lines 541–548); `Docs/CI_CD_AND_SECURITY.md` §"Performance
  Design"; ADR item; matrix row CIW3.
- **Invariants touched**:
  - **AFC4** `test_ci_caches_and_retries_the_onnxruntime_download`: in `package-deploy`, the ORT
    restore must come before `run: ./tests/distro/run_distro_validation.sh ubuntu`, and
    `path: ~/.cache/ort.pyke.io` and the ORT key must each appear **exactly twice**, so the new
    cache uses a different path and key. The text `: write` must not appear anywhere in
    `ci.yml`, comments included. No job-level `permissions:`.
  - `test_ci_runs_ubuntu_package_deployment_on_pull_requests`: keep `needs: lint`, no
    `${{ github.event` (the new `restore-keys` uses `github.event_name`, which is not
    `github.event.`; keep it that way), the run lines and `test_packages.sh`.
  - **POA3**: the seed and pack commands mount no `/workspace`. The deploy and test_packages
    commands keep the named volume.
  - RDR-S7: no `upload-artifact`.

### C4 (rank 4, Deferred by owner Q2). `cargo nextest run` in the `test` job

- **Change**: install `cargo-nextest` with
  `taiki-e/install-action@43dc658ea8a4fa76c68a84c0acd17c34169b6e2a # v2.90.12` (the pin already
  used for cargo-deny) with an exact `tool: cargo-nextest@<x.y.z>` version. Keep "Build test
  binaries" (`run: cargo test --locked --workspace --all-targets --all-features --no-run`), which
  AFC4 needs as `run: cargo test` and which builds the same `test`-profile artifacts nextest
  reuses. Replace the `cargo test` step with `cargo nextest run --locked --workspace
  --all-targets --all-features` (no `--profile` on any line, see BP8). Keep the single-threaded
  latency step on `cargo test … --test-threads=1` unchanged, because BP4 derives its suite list
  from those lines. `.config/nextest.toml` already isolates the wall-clock suites
  (`[test-groups.serial]`, `denial_timing_oracle_tests` alone). `--all-targets` runs no doctests
  today, so nothing is lost.
- **Saving**: the run phase 4.5 → ~2–2.5 min (binaries run concurrently instead of one after
  another; `soos_invariants`' 1,305 tests spread over all cores alongside the rest). `test` 6.8 →
  ~4.5–5. PR `CI Success` is then bounded by package-deploy (C3/C5), not by `test`.
- **Risk**: medium.
  1. It amends item (4) of ADR 2026-12-02 "Release Profile: Thin LTO and Parallel Codegen" ("CI
     keeps `cargo test` as the reference command").
  2. CI and `save.sh` diverge: `save.sh` keeps `cargo test`, which is stricter about shared
     in-process state, so a test that only passes under nextest's process-per-test fails locally,
     not silently.
  3. Timing-sensitive tests run under more load. A new flaky test must get a serial-group
     override in `.config/nextest.toml`, never a weakened assertion (Test Integrity Invariant).
  4. Acceptance requires test-count parity: the nextest summary count ≥ the sum of `cargo test`
     "passed + ignored" on the same commit, minus doctests (zero today).
- **Files and jobs**: `ci.yml` job `test` and the header line 12; `.config/nextest.toml` header
  comment ("Developer loop only: CI keeps `cargo test`…"); `AGENTS.md` "Fast Build and Test Loop"
  (state that CI runs the run phase with nextest and that `cargo test` stays the local gate; keep
  every BL2 needle, including `cargo test --locked --workspace --all-targets --all-features`);
  `Docs/DEVELOPMENT_WORKFLOW.md` line ~316; `Docs/CI_CD_AND_SECURITY.md` §1/§2; ADR item; matrix
  row CIW4.
- **Invariants touched**:
  - AFC4 (`run: cargo test` must remain after the ORT restore; the `--no-run` step keeps it).
  - BP4 (≥2 `--test-threads=1` lines that map to serial overrides).
  - BP8 (no `--profile` / `--config profile|rustflags` in build segments).
  - BL2 (AGENTS.md needles).
  - CDF4 (the `clippy` job key is immediately followed by `\n  test:\n`; do not insert a job
    between them).

### C5 (rank 5, Deferred by owner Q3). BuildKit layer cache for `tests/docker/Dockerfile.ubuntu` in `package-deploy`

- **Change**:
  1. `tests/distro/run_distro_validation.sh` honours `SOOS_DISTRO_IMAGE_PREBUILT`: unset means
     today's `docker build`. `1` means skip `docker build` and require
     `docker image inspect soos-distro-val-<distro>` to succeed, else fail with exit 1. Any other
     value is an error. The new mode is documented in the usage block.
  2. `ci.yml` job `package-deploy`: add
     `docker/setup-buildx-action@f87e5991a6d7451dcb8d9637bfbc97413f497069 # v4.4.1` and
     `docker/build-push-action@c3c9e263c25d99ce0380d002d59b67737d91b0dc # v7.4.0` (the existing
     pins), with `context: .`, `file: tests/docker/Dockerfile.ubuntu`, `tags:
     soos-distro-val-ubuntu`, `load: true`, `push: false`, `cache-from:
     type=gha,scope=distro-ubuntu` and `cache-to: ${{ github.ref == 'refs/heads/main' &&
     'type=gha,mode=max,scope=distro-ubuntu' || '' }}` (the `pam-sandbox` pattern). The deploy
     step sets `SOOS_DISTRO_IMAGE_PREBUILT: "1"` in its `env:`.
- **Saving**: package-deploy −0.8 to −1.0 min (image 1.4 → ~0.4–0.6). With C3: ~5–5.5 min,
  `CI Success` ≈ 6–6.5.
- **Risk**: low to medium. It adds ~0.4–0.6 GB of BuildKit blobs to the full cache. The apt and
  rustup layers are frozen until `Dockerfile.ubuntu` changes. That is deterministic, matches
  `pam-sandbox`, and the base image is digest-pinned. The runtime token stays inside
  `build-push-action` and is never handed to a container or a `run:` step.
- **Files and jobs**: `tests/distro/run_distro_validation.sh`, `ci.yml` job `package-deploy`,
  docs, ADR item, matrix row CIW5.
- **Invariants touched**:
  - `distro_matrix` #163 (explicit script mapping; `--dry-run all` must still succeed).
  - POA3.
  - AFC4: the ORT steps stay before the deploy step.
  - `test_ci_runs_ubuntu_package_deployment_on_pull_requests`: `cache-to` interpolates
    `github.ref`, not `github.event`.
  - MAC4 (the macOS job's pins must already be used by Linux jobs; unaffected).

### Candidates Rejected or Deferred (with reasons)

| # | Candidate | Verdict | Why |
|---|---|---|---|
| R1 | Build the ubuntu release artifacts once (`release-build` job) and hand them to `package-deploy`, `systemd-unit`, `push-sender-unit` with `upload-artifact`/`download-artifact` and `--skip-build` | **Rejected** | (a) It does not shorten the critical path: `release-build` (warm ~3 + upload) → `package-deploy` (download + image + ~2.6 tests) ≈ 7 min, against ≈ 6 for C3 + C5, because it adds a serial hop. (b) It adds a job, which worsens the concurrency limit. (c) It breaks five contracts: **RDR-S7** bans `upload-artifact` in the whole `ci.yml` (ADR "Release Dry Run Publishes Nothing" item 3); **SUA2** forbids any `skip-build` in `systemd_unit_acceptance_test.sh` and requires its own locked `-p soos-daemon -p soos-admin-cli` build; **AFC4** requires the ORT restore/save around the builds of `package-deploy` and `systemd-unit`; **SUA6** and `test_ci_runs_ubuntu_package_deployment_on_pull_requests` pin `needs: lint`. (d) Fidelity: `ubuntu-latest` may already be a 26.04 image (GitHub #725), whose glibc-linked binaries would not run in `ubuntu:24.04`, so the build would have to run in the container anyway. (e) `run_distro_validation.sh --skip-build` reuses the named volume, not a host directory, and `test_packages.sh` rebuilds unconditionally, so the artifact handoff needs harness changes on top. Revisit only if concurrency, not wall time, becomes the binding constraint. |
| R2 | Persistent Cargo caches for the Fedora, Arch and system-ORT Docker builds | **Rejected** | Those jobs are main-only or off PRs after C1, so they never affect the PR loop. Fedora's cost is redundant builds (fixed by C2); its remaining build runs inside `rpmbuild` in a fresh `/tmp` tree, which a target cache cannot reach without changing `packaging/rpm/soos.spec`. Each cache would cost ~0.5–1 GB of a budget that is already full. The system-ORT build is deliberately `--network none` with a fresh registry volume. |
| R3 | sccache on the GHA backend inside the containers; BuildKit cache mounts | **Rejected** | sccache's GHA backend needs `ACTIONS_RUNTIME_TOKEN`/`ACTIONS_RESULTS_URL` inside the container, which violates §4 (no runtime token in containers). Cache mounts apply only to Dockerfile `RUN` steps, but these builds run in `docker run`, and `type=gha` does not export cache mounts. |
| R4 | Shard `test` with `cargo nextest archive` + `--partition count:k/N` | **Deferred** | C4 alone should bring the run phase to ~2–2.5 min. Sharding adds an archive upload and download per shard (453 test binaries, each linking the static ONNX Runtime, so the archive is expected to be several GB; measure `du -sh target/debug/deps` before reconsidering), plus N jobs on the concurrency limit, plus `upload-artifact` (banned by RDR-S7). Revisit only if `test` stays above `package-deploy` after C4. |
| R5 | Path filters (`changes` job) for docs-only changes | **Rejected** | The invariants in `test` read `Docs/`, `AI/`, `README.md` and `AGENTS.md` (SORT-S7, RDR-S8, BL2, DSK9, readme contracts…), so no docs change may skip `test` or `lint`, and `test` (~5–7 min) is about as long as `CI Success` anyway: no wall-time gain. Skipping only the Docker jobs would need `CI Success` to accept `skipped`, which weakens the gate and fails open on a misclassified path such as `scripts/` or `packaging/`. It would also rewrite the `if: github.event_name != 'schedule'` needle that SORT-S5, SUA6, `test_ci_runs_ubuntu_package_deployment_on_pull_requests`, MAC4 and others pin, and add a third-party action. |
| R6 | Merge the small jobs (authselect-profile 0.6, network-lock-polkit 0.5, pam-rollback 0.9–1.3, desktop-metadata 0.4, setup-root-preview 1.5, setup-packages 2.0) | **Deferred** | It does not change wall time: a serial merge of ~6 min nears the critical path. Per-check signal is lost, and the job keys and `CI Success` needs membership are pinned by NLK (`network-lock-polkit:`), SDP22 (`setup-packages`), SET34 (`setup-root-preview`), DSK9 (`desktop-metadata`), SUA6 and lib.rs. After C1 a PR runs 16 jobs. Measure queueing first (§5, `queue` metric); if two PRs plus a main run still queue, merge only `authselect-profile` + `pam-rollback` + `network-lock-polkit` (no build, stock images) in a separate PR with an ADR. |
| R7 | Default `SOOS_SORT_JOBS` / `SOOS_RDR_JOBS` / `CARGO_BUILD_JOBS` to `nproc` | **Rejected** | The runners have 4 vCPUs and these defaults are already 4. cargo inside the other containers already uses `nproc`. No gain. |
| R8 | Split the release dry run into its own main-only job | **Deferred** | After C2, main is bounded by `system-onnxruntime` 15.3 against fedora ~13–14, so the split saves only ~1.5 min on main. It costs a job and amends RDR-S7 (the dry run inside `system-onnxruntime`, after its toolchain step) and SORT-S5 (`needs: [ci-success, system-onnxruntime]`). |
| R9 | Drop `needs: lint` from the Docker jobs | **Rejected** | It saves 0.5–1 min but is pinned in ≥7 contracts, and `lint` is the cheap fail-fast gate that spares runners on broken PRs. |
| R10 | Make `pr_loop.sh` stop waiting once `CI Success` is green | **Rejected (superseded by C1)** | After C1 the only non-required check is `portable-macos` (≤2.7 min, never last). MAC5 pins `--watch --fail-fast` and the watch → gate → poll order. |

### Projected Result

| Metric | Today | After C1 | After C1–C3 | After C1–C5 |
|---|---|---|---|---|
| PR: created → `CI Success` | 7.4–13.6 | same | ~6.5–9 | **~6–7** |
| PR: created → run end (what `pr_loop` waits for) | 13.8–15.8 | = `CI Success` | ~6.5–9 | **~6–7** |
| Main: created → run end | 25.3–31.0 | same | **~16** | ~16 |
| Jobs per PR run | 17 | 16 | 16 | 16 |

The remaining PR path is `lint` (0.5) → `package-deploy` (~5–5.5), with `test` (~4.5–5) and
`systemd-unit` (~4.5) close behind. Main stays bounded by `system-onnxruntime` (~15); R8 is the
lever if the owner wants ~14.

---

## 3. PR Split (each independently safe and revertible)

| PR | Branch | Scope | Depends on | Expected effect |
|---|---|---|---|---|
| **PR 1** | `chore/ci-wall-time` (this branch) | C1, plus the ADR "CI Wall Time" with item (1), matrix CIW1, the SORT-S5 migration, docs and header comments. Also commits this spec. | — | PR loop −3 to −5 min, −1 job per PR, lowest risk (one `if:` line) |
| PR 2 | `chore/ci-fedora-single-build` | C2 (two harness scripts, one `ci.yml` step), ADR item (2), CIW2 | — | main 31 → ~16 min |
| PR 3 | `chore/ci-docker-target-cache` | C3 (`ci.yml` `package-deploy` only), ADR item (3), CIW3 | — | PR `CI Success` −1.5 to −2.5 |
| PR 4 | `chore/ci-nextest` | C4, ADR item (4) amending ADR 2026-12-02 item (4), CIW4, AGENTS.md/docs | — | `test` −2 min |
| PR 5 | `chore/ci-distro-image-cache` | C5, ADR item (5), CIW5 | after PR 3 (same job; avoids a merge conflict) | package-deploy −1 min |

PR 1 is first: biggest win on the loop that blocks the agents, smallest diff, no harness or cache
change. Every PR measures before/after on three runs (§5) and states the numbers in its
description. Each PR carries its own walkthrough (`AI/walkthroughs/NN_*.md`). PRs 2–4 do not touch
the same job, so they can land in any order.

---

## 4. Security Constraints (apply to every PR)

1. **Pins**: every `uses:` is pinned by a 40-hex commit SHA with its `# vX.Y.Z` comment. Reuse the
   existing pins (`actions/checkout@3d3c42e5…`, `actions/cache/{restore,save}@55cc8345…`,
   `docker/setup-buildx-action@f87e5991…`, `docker/build-push-action@c3c9e263…`,
   `taiki-e/install-action@43dc658e…`). No new third-party action (rejected
   `dorny/paths-filter` in R5). Tools installed through `taiki-e/install-action` carry an exact
   version (`cargo-nextest@x.y.z`), as `cargo-deny@0.20.2` does.
2. **Least privilege**: the workflow keeps `permissions: contents: read`. No job-level
   `permissions:` block, no `: write` anywhere in `ci.yml` (AFC4), `persist-credentials: false` on
   every checkout, no `secrets.` in any job.
3. **No cache poisoning from PRs**: every `actions/cache/save` step and every `cache-to` is guarded
   by `github.ref == 'refs/heads/main'` (plus `cache-hit != 'true'` for exact-key caches). PR runs
   only restore. The new Docker-target cache restores a prefix fallback on PRs only, never on
   main. New contract CIW-S1: a workflow-wide scan asserts that every `actions/cache/save` and
   `cache-to` line in `ci.yml` sits under a main-only guard.
4. **No secrets or runtime tokens in containers**: no `-e ACTIONS_*`, `GITHUB_TOKEN`,
   `ACTIONS_RUNTIME_TOKEN`, `ACTIONS_CACHE_URL`, `ACTIONS_RESULTS_URL` or `SCCACHE_GHA_*` in any
   `docker run` or harness environment. The GHA cache backend is used only inside
   `build-push-action` and `actions/cache`. New contract CIW-S2 scans `ci.yml`,
   `tests/docker/*.sh` and `tests/distro/*.sh` for these names.
5. **Artifacts between jobs**: none. The recommended plan passes nothing between jobs, so
   `upload-artifact` stays absent (RDR-S7 unchanged). Everything a job uses is produced in that
   job: the RPM reused in C2 lives in the same job's ephemeral named volume. The cache archive of
   C3 is not an artifact: it is written only by main and restored as build input.
6. **Untrusted event data**: no `${{ github.event.* }}` interpolated into `run:` (existing rule;
   the new expressions use only `github.event_name`, `github.ref` and `hashFiles`).
7. **Fail closed**: a cache restore miss degrades to a cold build, never to a skipped check. A
   corrupt archive, a missing pre-built image or a missing RPM is an error. No `continue-on-error`
   and no `|| true` on the new steps.
8. **Coverage is never dropped**: every check required today stays required. `CI Success`'s
   `needs` list is unchanged by C1–C5 (it must keep starting with `[lint, clippy`, which NLK,
   SDP22 and SET34 rely on). The one check that leaves PRs (C1) is listed with its reason in the
   ADR.

---

## 5. Acceptance Criteria and Measurement

### 5.1 Criteria (from #789, made measurable)

1. Median over three PR runs of created → `CI Success`: **≤ 8 min** after PR 3, with a target of
   ≤ 7 after PR 5. Median created → run end: **≤ CI Success + 1 min** after PR 1.
2. Median over three main runs of created → run end: **≤ 17 min** after PR 2.
3. No required check disappears. `CI Success`'s `needs` list is byte-identical except where an ADR
   says otherwise (none planned). `ci-success-main` is unchanged.
4. All pins stay full SHA, the permissions stay read-only, and every cache write is main-only
   (CIW-S1). No runtime token reaches a container (CIW-S2).
5. The cache budget stays at or under the 10 GB limit. Measure
   `gh api repos/soos-security/soos/actions/cache/usage` before and after PRs 3 and 5, and report
   the size of the new entries (`gh cache list --key docker-target-ubuntu-`, `--key
   buildkit-blob`). The PR's "Build test binaries" step must not regress (a rust-cache restore hit
   on PRs).
6. PR 4: test-count parity (nextest summary against `cargo test` totals on the same commit).
7. The docs and header comments are updated: `Docs/CI_CD_AND_SECURITY.md` (§2 job list, §"System
   ONNX Runtime Job", §"Performance Design"), the `ci.yml` header (lines 1–56) and each touched
   job banner.

### 5.2 How to measure (same command before and after)

```bash
# Per run: created → CI Success, created → end, slowest job, queueing.
for r in <run ids>; do
  gh run view "$r" --json createdAt,event,jobs --jq '
    def t: sub("\\.[0-9]+";"") | fromdateiso8601;
    (.createdAt|t) as $c
    | [.jobs[] | select(.completedAt != null and .conclusion != "skipped")] as $j
    | ($j | map(select(.name=="CI Success"))[0].completedAt | t) as $cs
    | ($j | map(.completedAt|t) | max) as $end
    | ($j | map((.startedAt|t) - $c) | max) as $queue
    | ($j | max_by((.completedAt|t)-(.startedAt|t))) as $slow
    | "\(.event) ciSuccess=\((($cs-$c)/60*10|floor)/10) end=\((($end-$c)/60*10|floor)/10) queue=\(($queue/60*10|floor)/10) jobs=\($j|length) slowest=\($slow.name)"'
done
# Per job durations (the critical path):
gh run view <id> --json jobs --jq '.jobs[] | select(.conclusion!="skipped") | [.name, .startedAt, .completedAt] | @tsv'
# Step timings of one job (build vs test split):
gh run view <id> --json jobs --jq '.jobs[] | select(.name=="Package deployment (ubuntu, Docker)") | .steps[] | [.name, .startedAt, .completedAt] | @tsv'
```

"Before" is the table in §0 (runs 48959178632, 48955708438, 48957605303 for PRs; 48960668954,
48959120885, 48954439480 for main). "After" means three runs of the PR's own branch and three
main runs after the merge. For PR 2, also `workflow_dispatch` the branch to time fedora before the
merge. The numbers go in each PR description.

---

## 6. Invariant Contracts That Parse `.github/workflows/ci.yml`

Any change must keep these green or amend them in the same PR as a Planned Contract Migration
recorded in the ADR. No assertion may be weakened: a migration replaces a pinned literal with the
new pinned literal and keeps the property.

General rule from the shared helper `ci_job()` (defined in 5 files): a job body runs from
`\n  <key>:` to the next `\n  # ----` banner. **Every new or moved job needs its banner**, or the
previous job's body swallows it (for example, SORT-S5's "no `${{`" would then see the next job's
expressions).

| Contract (file → test) | What it pins in `ci.yml` | Touched by |
|---|---|---|
| `system_onnxruntime_contract.rs` → `test_sort_s5_ci_job_runs_offline_arch_harness` (SORT-S5) | `system-onnxruntime`: `if: github.event_name != 'schedule'`, `needs: lint`, `timeout-minutes: 75`, `persist-credentials: false`, run line, exact name, no `continue-on-error`, **no `${{` in the job**, SHA pins; workflow `env:` has `LIBONNXRUNTIME_NO_PKG_CONFIG: "1"` (and `save.sh` exports it before clippy); `ci-success` needs exclude it; `ADVISORY_CHECKS` lists it; `ci-success-main` exact `if`/`needs: [ci-success, system-onnxruntime]`/RESULTS loop; both names unique across workflows | **C1 (migration of the `if:` needle)** |
| `system_onnxruntime_contract.rs` → `test_sort_s7_adr_and_docs` | `Docs/CI_CD_AND_SECURITY.md` mentions `system-onnxruntime` and the harness | C1 docs (keep) |
| `release_dry_run_contract.rs` → RDR-S1 `test_rdr_s1_script_and_harness_never_publish_sign_or_upload` | no publish/sign/upload tokens in the `system-onnxruntime` job | keep |
| `release_dry_run_contract.rs` → RDR-S7 `test_rdr_s7_ci_runs_dry_run_in_advisory_system_job_without_upload` | dry run in `system-onnxruntime` after the system harness and `rustup toolchain install` steps, step `timeout-minutes: 40`; **`ci.yml` contains no `upload-artifact`, `gh release`, `softprops/`**; that job saves no cache, has no `permissions:`; workflow `permissions: contents: read`; harness referenced exactly once | keep (reason R1/R4 are rejected) |
| `systemd_unit_acceptance_contract.rs` → SUA6 `test_ci_runs_systemd_acceptance_and_gates_on_it` | `systemd-unit`: `if: != 'schedule'`, `needs: lint`, timeout, checkout pin, `persist-credentials: false`, exact run line `…systemd_unit_acceptance_test.sh --models download`, no `${{ github.event`; in `ci-success` needs | keep |
| `systemd_unit_acceptance_contract.rs` → SUA2 (harness) | harness always runs `cargo build --locked --release -p soos-daemon -p soos-admin-cli`, never offers `skip-build` | keep (blocks R1) |
| `arch_faillock_ci_contract.rs` → AFC4 `test_ci_caches_and_retries_the_onnxruntime_download` | `clippy`, `test`, `package-deploy`, `systemd-unit`: ORT `actions/cache/restore@55cc8345…` before the first build line, save guarded by `github.ref == 'refs/heads/main'` and `cache-hit != 'true'`, `path: ~/.cache/ort.pyke.io` and the ORT key **exactly twice** each, `id: ort-cache`, prefetch (host) or `SOOS_ORT_CACHE_DIR` (Docker), no job `permissions:`, workflow read-only, **no `: write` anywhere** | C3, C4, C5 (stay compatible) |
| `distro_matrix.rs` → `test_ci_runs_fedora_and_arch_pam_matrix` | `distro-pam-matrix`: `distro: [fedora, arch]`, run line | keep |
| `distro_matrix.rs` → `test_ci_runs_ubuntu_package_deployment_on_pull_requests` | `package-deploy`: `if: != 'schedule'`, `needs: lint`, timeout, checkout pin, persist-credentials, `run_distro_validation.sh ubuntu`, `test_packages.sh`, no `${{ github.event`; in `ci-success` needs | C3, C5 (stay compatible) |
| `distro_matrix.rs` → `test_ci_runs_fedora_and_arch_deployment` | `distro-deploy`: push/dispatch `if:`, `needs: lint`, timeout, matrix, `fail-fast: false`, checkout pin, persist-credentials, `DISTRO: ${{ matrix.distro }}`, run line, `test_packages.sh` with `"soos-distro-target-${DISTRO}":/workspace/target` and `"soos-distro-val-${DISTRO}"`, no `${{ github.event` | C2 (stay compatible) |
| `portable_crates_contract.rs` → MAC4 `test_mac_macos_job_is_pinned_secret_free_and_non_required` | `portable-macos`: name, `macos-latest`, timeout, `if: != 'schedule'`, no secrets/permissions/`continue-on-error`, persist-credentials, every pin is SHA+`# v` **and already used by a Linux job**, exact crate lists; not in `ci-success` needs; header lists `portable-macos` | keep |
| `portable_crates_contract.rs` → MAC5 `test_mac_pr_loop_treats_only_the_macos_job_as_advisory` | `ADVISORY_CHECKS` = exactly the macOS and system-ORT names; `pr_loop.sh` order `--watch --fail-fast` → gate → `CI%20Success` poll → gate → merge; `ci.yml` contains the macOS name | keep (C1 keeps the list; R10 rejected) |
| `network_lock_contract.rs` → NLK (`test_…` near line 355) | key `  network-lock-polkit:`, its run line; the line starting `needs: [lint, clippy` contains it | keep (R6) |
| `setup_deps_contract.rs` → SDP22 (near line 2080) | `setup-packages`: `needs: lint`, timeout, persist-credentials, run line; in the `needs: [lint, clippy` line | keep (R6) |
| `setup_user_phase_contract.rs` → SET34 (near line 1927) | `setup-root-preview`: `needs: lint`, timeout, persist-credentials, checkout pin, run line, no job permissions; in `needs: [lint, clippy`; absent from `pr_checks_gate.sh` | keep (R6) |
| `desktop_metadata_contract.rs` → DSK9 (near line 694) | `desktop-metadata`: `runs-on: ubuntu-24.04`, apt line, run line; in `ci-success` needs | keep (R6) |
| `ci_runner_contract.rs` → CIR1 `test_cir1_multilib_job_is_pinned_to_an_image_that_ships_it` | `clippy` job: `gcc-multilib`, `runs-on: ubuntu-24.04`, never `ubuntu-latest` | keep |
| `config_open_diagnostics_contract.rs` → CDF4 `test_cdf_ci_type_checks_a_32_bit_target` | the text between `\n  clippy:\n` and `\n  test:\n` (so **`test` must directly follow `clippy`**) has the i686 target, the `cargo check … --target i686-unknown-linux-gnu` line, the gcc-multilib apt line, `ORT_SKIP_DOWNLOAD: "1"` | C4 (keep job order) |
| `dependency_tooling_contract.rs` → `test_ci_pam_integration_requires_toolchain_sync` | `pam-integration` runs with `-e SOOS_REQUIRE_TOOLCHAIN_SYNC=1` | keep |
| `build_perf_contract.rs` → BP4 `test_bp4_nextest_runs_the_ci_single_threaded_suites_in_a_serial_group` | every `cargo test … --test-threads=1` line (≥2) has `-p`/`--test` mapped to a nextest serial override | C4 (keep the latency step) |
| `build_perf_contract.rs` → BP8 `test_bp8_no_build_path_selects_another_profile_or_overrides_the_release_profile` | no `--profile`, `--config …profile/rustflags`, `release-fast`, `CARGO_PROFILE_RELEASE_*` (except `DEBUG`), or RUSTFLAGS panic/overflow/debug-assertions in any build segment of `ci.yml` | C4 (no `--profile`) |
| `lib.rs` → authselect test (near line 3334), pam-rollback test (near line 4039) | `ci.yml` contains `authselect_profile_test.sh` and `pam_rollback_test.sh` | keep |
| `lib.rs` → fault-injection never enabled (near line 2749) | `ci.yml` never enables `fault-injection` | keep |
| `packaging_ownership_contract.rs` → POA3 `test_read_write_workspace_mounts_overlay_target_with_a_volume` | every read-write `:/workspace` mount (in `ci.yml` too) also mounts a **named** volume (not `/…` or `$…`) on `/workspace/target` | C3 (seed outside `/workspace`) |
| `maintainer_hygiene_contract.rs` → `test_pam_matrix_range_claims_match_the_suite` | `ci.yml` quotes `T1–T15` | keep (header edits) |
| `remote_playwright_contract.rs` (near line 448) | `ci.yml` never mentions `remote_browser_tests`, `Playwright`, `tests/browser`, `remote-browsers` | keep (header edits) |
| `readme_contract.rs`, `readme_assets_contract.rs` | the README badge points at `actions/workflows/ci.yml` | keep the file name |
| `build_loop_contract.rs` → BL2 (AGENTS.md, not `ci.yml`) | AGENTS.md keeps `cargo test --locked --workspace --all-targets --all-features` | C4 docs |
| `artifact_freshness_contract.rs` → QFX1 (harnesses, not `ci.yml`) | `test_packages.sh` and the distro scripts keep the locked workspace build line; no existence-guarded build | C2 |

---

## 7. Test Hooks for the Tester (new contracts, `tests/invariants`, grouped in a new module `ci_wall_time_contract.rs`)

- **CIW1** (PR 1): the `system-onnxruntime` `if:` equals the push/dispatch condition. The job body
  never contains `pull_request`. `ci-success-main` still needs it. It remains in
  `ADVISORY_CHECKS`. The header and banner state "push to main and manual dispatch". The ADR
  records the check that left PRs and why.
- **CIW2** (PR 2): `test_packages.sh` accepts only `--skip-build` (shim run: an unknown argument
  exits 2). In the RPM branch, `build_rpm.sh` is called only on the non-skip path, and the
  skip path errors when `ls target/packages/soos-[0-9]*.rpm` finds nothing. Static checks:
  `fedora_rhel_test.sh` runs the workspace build only under the install-sh mode; `distro-deploy`'s
  `test_packages.sh` line carries `--skip-build`; `package-deploy`'s does not.
- **CIW3** (PR 3): in `package-deploy`, the restore (key prefix `docker-target-ubuntu-`, hashing
  `Cargo.lock`, `rust-toolchain.toml`, `tests/docker/Dockerfile.ubuntu`) comes before the deploy
  run line, and the save comes after the `test_packages.sh` step under the main-only +
  `cache-hit` guard. `restore-keys` is conditional on `pull_request`. The pack command excludes
  `*soos*` and `./packages`. No new `:/workspace` mount.
- **CIW4** (PR 4): the `test` job installs `cargo-nextest@<exact>` with the existing
  `taiki-e/install-action` pin, keeps `run: cargo test --locked --workspace --all-targets
  --all-features --no-run` before `cargo nextest run --locked --workspace --all-targets
  --all-features`, and keeps the two `--test-threads=1` lines.
- **CIW5** (PR 5): `run_distro_validation.sh` with `SOOS_DISTRO_IMAGE_PREBUILT=1` and a `docker`
  shim never calls `docker build` and fails when `docker image inspect` fails; any other non-empty
  value exits non-zero. `package-deploy` builds `soos-distro-val-ubuntu` with `build-push-action`
  (`load: true`, `cache-to` main-only) before the deploy step, which sets
  `SOOS_DISTRO_IMAGE_PREBUILT: "1"`.
- **CIW-S1** (PR 1, workflow-wide, strengthens): every `actions/cache/save` step and every
  `cache-to:` in `ci.yml` is guarded by `github.ref == 'refs/heads/main'`.
- **CIW-S2** (PR 1): no `ACTIONS_RUNTIME_TOKEN`, `ACTIONS_CACHE_URL`, `ACTIONS_RESULTS_URL`,
  `GITHUB_TOKEN`, `SCCACHE_GHA` or `secrets.` in `ci.yml`, `tests/docker/*.sh` or
  `tests/distro/*.sh`.

---

## 8. Documentation Drift and ADR

- **New ADR** `[2026-12-12] CI Wall Time (GitHub #789; branch chore/ci-wall-time; spec
  AI/architect_spec_ci_wall_time.md; matrix CIW1–CIW5, CIW-S1, CIW-S2)`, with one item per PR:
  1. `system-onnxruntime` (and with it the release dry run) leaves PRs. It amends item (6) of
     ADR 2026-10-13 "Distribution Builds: System ONNX Runtime" and item (4) of ADR 2026-10-18
     "Release Dry Run Publishes Nothing". It stays required on main through `ci-success-main`.
     The reason is that it was advisory on PRs, held the PR loop for 3–5 min and used a
     15-min slot.
  2. The fedora deployment builds the RPM once, through `test_packages.sh --skip-build` in the
     same job and volume.
  3. The ubuntu Docker target is cached and written by main only.
  4. CI runs the test phase with nextest. This amends item (4) of ADR 2026-12-02 "Release Profile:
     Thin LTO and Parallel Codegen"; `save.sh` keeps `cargo test`.
  5. The ubuntu distro image uses the BuildKit layer cache.

  Each later PR appends its item and marks it Accepted when merged.
- **Docs**: `Docs/CI_CD_AND_SECURITY.md` §2 (job list, triggers), §"System ONNX Runtime Job",
  §"Performance Design" (caches and budget), §"Security Design" (cache-write rule). The `ci.yml`
  header lines 8–55 and each touched job banner. `Docs/DEVELOPMENT_WORKFLOW.md` (manual dispatch
  for the main-only set; nextest in CI after PR 4). `AGENTS.md` (PR 4 only).
- **Drift found while reading**:
  1. The `ci.yml` header (line 46) and the `portable-macos` banner still say "separate
     soos-macos repository", which ADR 2026-12-01 "macOS Port in This Repository" superseded. Fix
     it in PR 1's header edit only if MAC4's header needle (`portable-macos` before `jobs:`) still
     holds; otherwise leave it.
  2. `pr_loop.sh` line 173 says "45 min ceiling, above the longest job timeout of 40 min", but
     several jobs have `timeout-minutes: 75`/`90`. That is a comment-only inaccuracy; leave it,
     or fix it in PR 1 without touching MAC5's pinned strings.
  3. The ADR 2026-12-02 "Fast Build and Test Loop" assumes `cargo test` in CI. PR 4 amends it
     (above).

### Owner questions (answered 2026-12-12)

The answers are: Q1, keep the name; Q2, deferred; Q3, deferred. The original wording follows.

- **Q1** (PR 1): keep the check name "System ONNX Runtime (Arch, offline, advisory on PRs)", which
  is recommended (no churn), or rename it now?
- **Q2** (PR 4): accept nextest for the CI test phase (amends ADR 2026-12-02 item 4), or keep
  `cargo test` and accept `test` ≈ 6.8 min as the floor of `CI Success`?
- **Q3** (PRs 3 and 5): accept ~1–2 GB of extra cache entries in a cache that is already full
  (risk of rust-cache eviction on PRs), or first shrink the rust-cache footprint, for example with
  a `shared-key` for `clippy` and `test`, which is out of scope here?
