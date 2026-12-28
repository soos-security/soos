# Quality Pipeline, CI/CD, and Security Auditing

> Project: `soos`  
> Status: Operational  

---

## 1. Quality Gates Overview

The project enforces compliance across four concentric verification levels. The same commands
and flags run at every level, so a green local run predicts a green CI run.

```
┌─────────────────────────────────────────────────────────────┐
│  Level 1: git hooks (.githooks/, core.hooksPath)            │
│  - pre-commit : anti-commit main, secret scan (staged),     │
│                 candid layer 1 (deterministic invariants)   │
│  - commit-msg : Conventional Commits 1.0.0                  │
│  - pre-push   : anti-push main, secret scan (unpushed       │
│                 commits), candid layer 2 (fingerprint)      │
├─────────────────────────────────────────────────────────────┤
│  Level 2: save.sh (local quality pipeline)                  │
│  - cargo fmt                                                │
│  - cargo clippy --locked --workspace --all-targets          │
│                 --all-features -- -D warnings               │
│  - cargo test   --locked --workspace --all-targets          │
│                 --all-features                              │
│  - cargo deny --locked check                                │
│  - scripts/candid_subagent.sh (layers 1 + 2)                │
└──────────────────────────────┬──────────────────────────────┘
                               │ git push / Pull Request
                               ▼
┌─────────────────────────────────────────────────────────────┐
│  Level 3: GitHub Actions CI (.github/workflows/ci.yml)      │
│  parallel: lint │ clippy │ test │ security                  │
│  after lint: pam-integration │ authselect-profile           │
│              pam-rollback │ package-deploy                  │
│  after all:  ci-success (aggregate gate)                    │
│  main/dispatch only: distro-pam-matrix │ distro-deploy      │
│  separate:   pr-title.yml (PR title convention)             │
└──────────────────────────────┬──────────────────────────────┘
                               │ green "CI Success"
                               ▼
┌─────────────────────────────────────────────────────────────┐
│  Level 4: scripts/pr_loop.sh                                │
│  - wait until CI started on the exact pushed SHA, then      │
│    gh pr checks --watch --fail-fast (45 min ceiling)        │
│  - poll 'CI Success' on that SHA until completed = success  │
│  - gh pr merge --squash --match-head-commit <that sha>      │
└─────────────────────────────────────────────────────────────┘
```

---

## 2. GitHub Actions Workflow (`.github/workflows/ci.yml`)

Triggers: pull requests to `main`, pushes to `main`, a daily schedule (supply-chain job only),
and manual dispatch. Superseded pull-request runs are cancelled automatically; every other run
has its own concurrency group (event + commit), so runs on `main` are never cancelled — they
seed the shared caches. `.github/workflows/release.yml` runs only on a pushed `v*` tag and
creates a draft GitHub Release after `scripts/release_verify_tag.sh` (GitHub #716,
`Docs/RELEASING.md` section 2.5); its `android-apk` job then signs the reproducible release APK
with the Android release key of the environment `release` and attaches `soos-android.apk` to the
draft, or skips with a notice when the key is not set (GitHub #735, section 2.7). A separate workflow, `.github/workflows/pr-title.yml`, validates the PR
title with `.githooks/commit-msg` on `opened`, `edited`, `reopened` and `synchronize`, so
retitling a PR re-validates it without re-running the whole pipeline. The same job also checks
the PR head branch with `scripts/check_branch_name.sh` (GitHub #715): `feat/`, `fix/`, `test/` or
`chore/` plus a lowercase kebab-case name; a branch named `main` (a fork's default branch included)
fails; `dependabot/` branches pass only when `dependabot[bot]` opened the PR from this repository.
The head ref, author and head repository reach the shell only through `env:`.

| Job | Purpose | Notes |
|---|---|---|
| `lint` | `cargo fmt --check`, `bash -n` + ShellCheck (errors) on every script and hook, candid layer 1, candid layer 2 on the PR head, secret scan of every commit in the PR/push range | No compilation (~30 s); every Docker job starts after it |
| `lock-eyes` | `scripts/lock_eyes_tests.sh`: the Node contract suite of the lock-screen eyes core (`node --test`, runner Node, nothing downloaded) | Own job since CIW7 (it held `lint` and every Docker job back by 80–100 s); a `CI Success` dependency |
| `clippy` | `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Cached `target/` |
| `test` | Matrix of 3 runners (`partition: [1, 2, 3]`, `fail-fast: false`, CIW7). Each builds `cargo test --locked --workspace --all-targets --all-features --no-run` from the same cache, then runs its hash partition `cargo nextest run --locked --workspace --all-targets --all-features --partition "hash:K/3"` (every test in its own process across the 4 vCPUs, GitHub #789; `cargo-nextest@0.9.151` installed by the SHA-pinned `taiki-e/install-action`, whose manifest pins and checks the SHA-256 of the release archive; `fallback: none` on both install-action steps, so a version missing from the manifest fails instead of falling back to cargo-binstall), on partition 1 only: `scripts/nextest_partition_check.sh 3` (lists the full selection and each partition with `cargo nextest list`, fails unless the partitions are disjoint and their union is the full selection), the doctests with `cargo test --locked --workspace --all-features --doc` (nextest does not run doctests), then the single-threaded latency suites with `cargo test … --test-threads=1` | Cached `target/`; `.config/nextest.toml` keeps the wall-clock suites alone on whichever runner their partition lands and configures no retry and no default filter (matrix CIW4, CIW7) |
| `security` | `cargo deny --locked check` with cargo-deny 0.20.2 | Also runs daily for new RustSec advisories |
| `pam-integration` | Dockerized PAM matrix T1–T15 (`tests/docker/test_suite.sh`): every case exits non-zero on a failed expectation; T2/T2b assert the elapsed time against the `timeout_ms` of the stack under test; T13–T15 cover `Deny`, a truncated body and malformed responses (GitHub #189) | Starts after `lint`; Buildx layer cache; the container builds into the Docker volume `soos-sandbox-target` mounted over `/workspace/target`, never into the checkout (GitHub #308) |
| `authselect-profile` | Fedora `authselect` profile activation, `authselect check`, generated stack ordering, `nsswitch.conf` preservation, password fallback and rollback in `fedora:40` (`tests/docker/authselect_profile_test.sh`) | Starts after `lint`; stock image, no build |
| `pam-rollback` | Failing live `scripts/install.sh` runs roll back completely (D0a/D0b), Debian `pam-auth-update` stack order (password-failed hook before `pam_deny`) and byte-for-byte PAM rollback by `scripts/uninstall.sh` (sha256 of every `/etc/pam.d` entry, `authselect current`) in `ubuntu:24.04` and `fedora:40` (`tests/docker/pam_rollback_test.sh`); D6: after a live `install.sh --distro debian` a plain `pam-auth-update --package` leaves `common-auth` unchanged (`Default: no` profiles, GitHub #316) | Starts after `lint`; stock images, no build |
| `package-deploy` | Ubuntu packaging and deployment path (GitHub #168): `tests/distro/run_distro_validation.sh ubuntu` (release workspace build, `.deb` built and installed with `dpkg -i`, filesystem invariants, `soos-enroll --mock enroll`, facial auth against the mock daemon, password fallback, rollback) in the `tests/docker/Dockerfile.ubuntu` image, then `tests/docker/test_packages.sh` on the same target volume (no key material in the `.deb`, `0600` 32-byte key generated on the host, key survives `dpkg -r`, distinct keys across fresh installs; the `.deb` is built by the unprivileged user `soosbuild` and every archive entry must be `root/root`, every installed path uid 0, the unit under `/usr/lib/systemd/system`, no `/run` entry, GitHub #301 / #316). The image is built on the host with the BuildKit layer cache and the registry-dependency outputs of the release target are restored from the Actions cache (GitHub #789, see Performance Design) | Starts after `lint`; runs on every pull request; release build (~7–9 min cold, 75 min ceiling) |
| `systemd-unit` | `packaging/soos-daemon.service` under a real systemd PID 1 (GitHub #211, `tests/docker/systemd_unit_acceptance_test.sh --models download`): release daemon and `soos-admin` built in the `tests/docker/Dockerfile.ubuntu` image, installed by `scripts/install.sh` into a privileged `ubuntu:24.04` systemd container (`tests/docker/Dockerfile.systemd`); `systemd-analyze verify`, condition failed without models (also at boot), start-limit-hit after 5 failed starts, `Type=notify` readiness with the attested models (downloaded and SHA-256 verified by `scripts/download_models.sh`), clean stop, upgrade, and the packaged `doas` refused the face by the real module and daemon under the default `[auth]` policy (GitHub #927), and the password success reports of the real `ssh`, `cron` and `sudo` (GitHub #925, #926) | Starts after `lint`; runs on every pull request; release build of three packages plus about 140 MB of model downloads (30 min ceiling) |
| `push-sender-unit` | The push sender system service under a real systemd PID 1 (ADR 2026-10-23, `tests/docker/push_sender_system_unit_test.sh`): release `soos-push-sender` built in the `tests/docker/Dockerfile.ubuntu` image, `packaging/soos-push-sender@.socket` and `@.service` installed in a privileged `ubuntu:24.04` systemd container (`tests/docker/Dockerfile.systemd`); `systemd-analyze verify`, socket `0600` owned by the instance uid in root-owned `0755` directories, socket activation as a dynamic uid with no capability and the sender's own sandbox check, listener `SO_PEERCRED` uid 0, another user and a root peer refused, uid 0 instance refused (exit 78), removal | Starts after `lint`; runs on every pull request; release build of one package (20 min ceiling) |
| `setup-packages` | "setup.sh package matrix (Docker)" (GitHub #362, owner decisions of 2026-10-23, matrix SDP22, `tests/docker/setup_packages_test.sh`): every package name of every group of `scripts/check_build_deps.sh` (`build`, `gui`, `models`, `companion`) resolves in the repositories of the digest-pinned `ubuntu:24.04`, `fedora:40`, `fedora:44` and `archlinux` images (`apt-cache show`, `dnf repoquery --available`, `pacman -Si`; the Arch image is upgraded by `pacman -Syu` first, never refreshed with `pacman -Sy` alone, which would be a partial upgrade, matrix SDP30); after installing the `companion` group every `REQUIRED_TOOLS` command of that group (parsed from `scripts/setup.sh`) resolves with `command -v` (the `android` group and its Fedora JDK gap were removed with the Android scaffolding, GitHub #735) | Starts after `lint`; runs on every pull request; required (part of `ci-success`); unprivileged containers, read-only workspace, depends on the live distribution repositories like `network-lock-polkit` (60 min ceiling) |
| `setup-root-preview` | "setup.sh root camera view (Docker)" (GitHub #400, matrix SET34, `tests/docker/setup_root_preview_test.sh`): the unmodified `scripts/setup.sh` run by an unprivileged user in the pinned `ubuntu:24.04` systemd image (`tests/docker/Dockerfile.systemd`, privileged, same host isolation guards as `systemd-unit`), escalating with the real `sudo` into its root half against the shipped `soos-daemon.service` (stand-in daemon, real `scripts/wait_daemon_ready.sh`, no face pipeline): `/etc/soos/daemon.toml` created only when absent (0644 root:root, restart, readiness), never edited or followed when it exists or is a symbolic link, removed with exit 1 or 70 when the daemon is not ready, the companion never run after a failed root half | Starts after `lint`; runs on every pull request; required (part of `ci-success`): pinned image, no build, deterministic; installs `python3-minimal` and `sudo` from the Ubuntu archive at run time like `network-lock-polkit` (20 min ceiling) |
| `desktop-metadata` | "Desktop metadata (desktop entry + AppStream)" (GitHub #361, matrix DSK9, ADR 2026-12-12 "Desktop Entry and AppStream Metadata for soos-gui"): `scripts/validate_desktop_metadata.sh` runs `desktop-file-validate` on `packaging/desktop/io.github.soos_security.soos.desktop` and `appstreamcli validate --strict --no-net` on its metainfo (warnings fail, no URL fetched) | Starts after `lint`; runs on every pull request; required (part of `ci-success`); `ubuntu-24.04`, installs `appstream` and `desktop-file-utils` from the Ubuntu archive at run time, no build (10 min ceiling) |
| `portable-macos` | "Portable crates (macOS, non-required)" (GitHub #367, ADR 2026-10-13 "macOS Port in a Separate Repository", `Docs/MACOS_PORT.md`): on `macos-latest` (arm64; `ort-sys` has no x86_64 macOS prebuilt), `cargo clippy --locked -p <portable crates> --all-targets --all-features -- -D warnings` over `soos-frame`, `soos-protocol`, `soos-policy`, `soos-push-protocol`, `soos-inference-ort`, `soos-vision`, `soos-biometric-store`, then `cargo test` over the same set without `soos-biometric-store` (compiled only); same SHA-pinned actions and ORT cache pattern as the Linux jobs, no secrets | Manual dispatch only (`gh workflow run ci.yml --ref <branch>`; owner decision 2026-12-22 while the macOS port is on hold, #873); **not** part of `ci-success`; the only advisory check of `scripts/pr_loop.sh` (see below) |
| `ci-success` | Fails unless every job above succeeded (except `portable-macos`) | Required on `main` by the ruleset, with the PR title check (section 7) |
| `distro-pam-matrix` | PAM matrix T1–T15 in the Fedora and Arch sandbox images (`tests/docker/run_matrix.sh fedora\|arch`, GitHub #162) | Push to `main` and manual dispatch only (rebuilds toolchain and module per image); not part of `ci-success` |
| `distro-deploy` | Fedora and Arch packaging and deployment paths (GitHub #274): `tests/distro/run_distro_validation.sh fedora\|arch` (release build with `--locked`; Fedora: RPM built with `rpmbuild`, `rpm -i`, `authselect select custom/soos with-faillock`, `sudo`/`gdm` stacks; Arch: `build_arch.sh`, `pacman -U`, `system-auth`/screen-locker stacks; both: `soos-enroll --mock`, facial auth, password fallback, rollback), then the RPM or Arch branch of `tests/docker/test_packages.sh --skip-build` in the same image and target volume, which reuses the RPM (Fedora) or `target/release` (Arch) that the previous step built, so the Fedora job compiles the workspace once, inside `rpmbuild` `%build` (ADR 2026-12-12 "Fedora Package Built Once in CI", GitHub #789) (Arch: package built by the unprivileged user `soosbuild`, `root:root` archive entries and uid 0 installed files, `packaging/arch/PKGBUILD` built with `makepkg` and compared with the `build_arch.sh` layout; Arch `system-auth`: the documented edit applied to the stock pambase file, GitHub #301 / #309 / #316) | Push to `main` and manual dispatch only (full release build per image, 90 min ceiling); `fail-fast: false`; not part of `ci-success` because it is skipped on pull requests |

### Advisory macOS Job and the Merge Gate (GitHub #367)
The ruleset on `main` requires only `CI Success` and the PR title check (section 7), so `scripts/pr_loop.sh`
stays the stricter merge gate: it also waits for the checks of the other workflows. The loop keeps
`gh pr checks --watch --fail-fast`; when the watch fails or times out it asks `scripts/pr_checks_gate.sh`, which reads
every check once (`gh pr checks --json name,bucket`, which exits 0 even when checks failed) and returns `0` (at least
one non-advisory check, all `pass`/`skipping`), `3` (a non-advisory check still `pending`: the loop waits within the
same watch budget) or `1` (any non-advisory `fail`/`cancel`, an empty or malformed list, a `gh` error). The only
advisory check is the job named "Portable crates (macOS, non-required)", matched literally. After a green
`CI Success` the gate runs once more and only `0` merges. Pinned by
`portable_crates_contract::{test_mac_pr_loop_treats_only_the_macos_job_as_advisory,test_mac_pr_checks_gate_decisions}`.

### Advisory Browser Bench Workflow (GitHub #464)
`.github/workflows/browser.yml` runs the Playwright bench of the `soos-remote` web app
(`tests/browser`, ADR 2026-10-13 "Browser Support Policy for the `soos-remote` Web App",
amendment of 2026-10-21) on pull requests and pushes that touch `crates/remote/assets`,
`tests/browser`, `tests/fixtures`, `scripts/remote_browser_tests.sh` or the workflow. One job per
engine (Chromium, Firefox, WebKit), `fail-fast: false`, read-only token, no secret, checkout
without persisted credentials, actions pinned to full commit SHAs, nothing uploaded.

- **Pinning**: `scripts/remote_browser_tests.sh` names the official image
  `mcr.microsoft.com/playwright:v<version>-noble@sha256:<digest>` (the digest of the
  multi-architecture index; the image carries Node, npm and the browser builds of that release).
  `tests/browser/package.json` pins `@playwright/test` to the same exact version and the Node
  version; `tests/browser/package-lock.json` (lockfile v3) holds the three Playwright packages
  with `sha512` integrity hashes and no install script; `tests/browser/.npmrc` sets
  `ignore-scripts=true`. A version bump changes the package, the lockfile and the image tag and
  digest together (`remote_playwright_contract` fails otherwise). Dependabot watches the npm
  ecosystem of `tests/browser` with a 7-day cooldown.
- **Isolation**: the script runs `npm ci --ignore-scripts` in the image (the only step with
  network, fetching pinned packages from the npm registry), then `playwright test` in a second
  container with `--network none`, as the calling user, with every capability dropped and
  `no-new-privileges`. The pages come from the loopback-only fixture server of `tests/fixtures`
  (synthetic scenes, fixed clock), built on the runner and mounted read-only. The bench
  directory is mounted read-only too; only `tests/browser/test-results` (ignored by git) is
  writable, mounted outside the bench tree and passed to Playwright as `--output`. No trace, screenshot or video is recorded.
- **Advisory semantics**: the workflow is separate from `ci.yml`, so its jobs are never a
  `CI Success` dependency, and its job names are not in `ADVISORY_CHECKS` of
  `scripts/pr_checks_gate.sh` (which keeps exactly its two entries). Instead, the bench step has
  step-level `continue-on-error: true`: each job concludes green whatever the bench result, so
  `scripts/pr_checks_gate.sh` never blocks on it. The result is the bench step outcome, a job
  summary line and a `::warning` annotation when it did not succeed. Promotion to a required
  check removes `continue-on-error` and nothing else: the gate then blocks on a failed job like
  on any other check. Enforced by `soos-invariants::remote_playwright_contract::*`.
- **Local run**: `scripts/remote_browser_tests.sh` (Docker required; it builds the fixture server
  with `cargo build --locked`, or takes `--fixture-server <path>`), with extra Playwright
  arguments after `--`, for example `-- --project=webkit`. The fixture server is built on the
  host and run inside the Ubuntu 24.04 Playwright image, so a host with a much newer glibc than
  the image may produce a binary that does not start there; pass `--fixture-server` with a binary
  built on an older base (for example in `tests/docker/Dockerfile.ubuntu`) in that case.

### Android Release Build Workflow (GitHub #735)
`.github/workflows/android.yml`, job `Android (release build)` (ADR 2026-12-11 "Android App as a
Trusted Web Activity Shell With a One-QR Install", PR 4), runs on pull requests and pushes to
`main` that touch `android/`, `scripts/android_build.sh` or the workflow, and on every `v*` tag.
Read-only token, no secret, checkout without persisted credentials, actions pinned to full commit
SHAs, pinned Temurin JDK, SDK packages and Gradle distribution, strict Gradle dependency
verification. `scripts/android_build.sh ci` runs the unit tests, lint and the unsigned release
build and checks the APK with `aapt2` (allowlisted permissions only, not debuggable, application
id and the version derived from `[workspace.package] version`); `scripts/android_build.sh release
"$APK_SHA256"` then rebuilds the APK from clean and fails unless the SHA-256 is the same
(reproducibility), and prints it in the job summary. This workflow never signs or uploads the
APK; the only upload is the generated dependency verification metadata of a bootstrap run. On a
`v*` tag, the `android-apk` job of `.github/workflows/release.yml` (`Release: signed Android
APK`, owner decision of 2026-12-13) repeats the same two builds on the verified commit, signs the
APK with `apksigner` and the four `SOOS_ANDROID_*` secrets of the environment `release` (keystore
in `$RUNNER_TEMP`, mode 0600, removed in an `always()` step, no secret printed), refuses it unless
its signer certificate SHA-256 equals `BUILT_IN_ANDROID_CERT_FINGERPRINT`
(`scripts/android_release_fingerprint.sh`; the owner's release key since the owner decision of
2026-12-22 on GitHub #735), and attaches `soos-android.apk` and
`soos-android.apk.sha256` to the draft; without the secrets it attaches nothing
(`Docs/RELEASING.md` section 2.7). The job is not a `CI Success`
dependency, but `scripts/pr_checks_gate.sh` blocks a pull request that touches its paths while it
fails.

### Docker Workspace Isolation and Base Images (GitHub #308, #316)
- Every container that bind-mounts the checkout read-write (`run_tests.sh`, `tests/docker/run_matrix.sh`,
  `tests/distro/run_distro_validation.sh`, the `pam-integration`, `package-deploy` and `distro-deploy`
  jobs) also mounts a named Docker volume over `/workspace/target` (`soos-sandbox-target`,
  `soos-matrix-target-<distro>`, `soos-distro-target-<distro>`). The containers build as root; without the
  overlay they left root-owned `target/release` and `target/fault-injection` directories in the host
  checkout, which broke later host builds and could be deployed by `scripts/install.sh`. Read-only mounts
  (`:ro`) need no overlay. Enforced by
  `packaging_ownership_contract::test_read_write_workspace_mounts_overlay_target_with_a_volume`.
- The sandbox images are pinned by their multi-arch index digest (`FROM ubuntu:24.04@sha256:...`,
  `fedora:40@sha256:...`, `archlinux:latest@sha256:...` in `Dockerfile` and
  `tests/docker/Dockerfile.{ubuntu,fedora,arch}`, and the default images of
  `tests/docker/pam_rollback_test.sh` / `authselect_profile_test.sh`), so a re-tagged upstream image
  cannot change a required check between two runs. The Arch image is still upgraded by `pacman -Syu`.
  `tests/docker/Dockerfile.systemd` is pinned to the same `ubuntu:24.04@sha256:` digest as
  `tests/docker/Dockerfile.ubuntu` (same glibc as the release build; GitHub #318, owner-approved change
  of the `systemd_unit_acceptance_contract` line). Bump a digest deliberately
  (`docker manifest inspect <image>:<tag>`), both ubuntu files together. Enforced by
  `packaging_ownership_contract::test_docker_base_images_are_pinned_by_digest` and
  `arch_faillock_ci_contract::test_systemd_runtime_image_uses_the_build_image_digest`.
- **ONNX Runtime download (GitHub #318)**: the `ort-sys` build script downloads a prebuilt ONNX Runtime
  archive, verifies its SHA-256 and extracts it into `ORT_CACHE_DIR` (default `~/.cache/ort.pyke.io`).
  The required jobs that compile it (`clippy`, `test`, `package-deploy`, `systemd-unit`) restore that
  directory with SHA-pinned `actions/cache/restore` (v6.1.0, key `ort-<os>-<hash of Cargo.lock>`) before
  their first build; only `main` saves it (`actions/cache/save`, skipped on a cache hit), so a pull
  request can never write a cache entry another run would trust. `clippy` and `test` then run
  `scripts/prefetch_onnxruntime.sh`: `cargo check --locked -p ort` (same default features as every
  workspace crate, hence the same archive), at most 3 attempts with a linear back-off
  (`SOOS_ORT_FETCH_ATTEMPTS` 1..5, `SOOS_ORT_FETCH_DELAY_S` 0..60 s). The Docker jobs hand the host
  directory to the harness as `SOOS_ORT_CACHE_DIR` (it must be an existing absolute directory; it is
  mounted on `/ort-cache` with `ORT_CACHE_DIR=/ort-cache`), and `tests/distro/*_test.sh` and
  `tests/docker/systemd_unit_acceptance_test.sh` prefetch inside the container before their release
  build; locally the systemd harness keeps the archive in the Docker volume `soos-sua-ort-cache`. No job
  gains a permission (workflow default `contents: read`). Enforced by
  `arch_faillock_ci_contract::test_ci_caches_and_retries_the_onnxruntime_download`,
  `arch_faillock_ci_contract::test_onnxruntime_prefetch_retries_a_bounded_number_of_times` and
  `arch_faillock_ci_contract::test_docker_harnesses_prefetch_and_share_the_onnxruntime_cache`.

### System ONNX Runtime Job (GitHub #375)

Job `system-onnxruntime` ("System ONNX Runtime (Arch, offline, advisory on PRs)",
`timeout-minutes: 75`, push to `main` and manual dispatch only since GitHub #789) runs `tests/docker/system_onnxruntime_test.sh`
(ADR 2026-10-13 "Distribution Builds: System ONNX Runtime"):

1. builds `tests/docker/Dockerfile.system-ort` (at most `SOOS_SORT_BUILD_ATTEMPTS` attempts,
   default 2, bound 3, for transient mirror or CDN failures): the `archlinux` base digest of
   `tests/docker/Dockerfile.arch`, `onnxruntime-cpu` and the build dependencies from the signed Arch
   repositories (`pacman -Syu`), and Rust = `[workspace.package] rust-version` (1.92.0) through
   `scripts/install_rustup.sh`;
2. fetches online, in a separate step: `cargo fetch --locked` into a registry volume and the
   attested models through `scripts/download_models.sh` (SHA-256 verified) into a models volume;
3. runs `docker run --network none` (repository mounted read-only, `ORT_SKIP_DOWNLOAD=1`,
   `CARGO_NET_OFFLINE=true`, `RUSTUP_TOOLCHAIN=<MSRV>`): asserts only `lo` exists, no
   `~/.cache/ort.pyke.io`, `LIBONNXRUNTIME_NO_PKG_CONFIG` and `ORT_LIB_LOCATION` unset, and an
   `ort-sys` feature graph without `download-binaries`; runs `cargo check --locked --offline
   --workspace --all-targets --all-features` at the MSRV; builds `--release --workspace
   --no-default-features --features system-onnxruntime`; checks with `readelf`/`ldd`/`pacman -Qo`
   that `soos-daemon` links `/usr/lib/libonnxruntime.so.1` of `onnxruntime-cpu` and that
   `libpam_soos.so` does not; runs the real-model tests against that library
   (`SOOS_REQUIRE_REAL_MODELS=1` on the shipped-model suites); removes the package and checks that
   the daemon refuses to start.

Locally, `SOOS_SORT_MODELS=host` mounts `/var/lib/soos/models` read-only instead of downloading.
Every other `--all-features` job keeps the verified download: the workflow `env:` sets
`LIBONNXRUNTIME_NO_PKG_CONFIG: "1"` (also exported by `save.sh`), so pkg-config is never consulted
there.

**Push to `main` and manual dispatch only, required on `main`.** The base digest is pinned but
`[extra]` is rolling (keyring drift, mirror outages, Arch rebuilds), so the job is never a `CI
Success` dependency. Until GitHub #789 it also ran on pull requests, as an advisory check: it never
blocked a merge, but it took 13–15 minutes and kept every PR run pending 3–5 minutes after `CI
Success`, because `scripts/pr_loop.sh` watches every check. It now runs on push to `main` and manual
dispatch only (ADR 2026-12-12 "CI Wall Time" item 1; `if: github.event_name == 'push' ||
github.event_name == 'workflow_dispatch'`), so a pull request shows it as skipped. Its name stays
in `ADVISORY_CHECKS` of `scripts/pr_checks_gate.sh` (with the macOS job), where a skipped or failed
run never blocks. To get its signal before merging, for example on a change to `Cargo.lock`, the
ONNX Runtime features or the release scripts, dispatch the workflow on the branch:
`gh workflow run ci.yml --ref <branch>` (it also runs the other main-only jobs, `distro-pam-matrix`
and `distro-deploy`). On push to `main` (and manual dispatch) the aggregate `ci-success-main` ("CI Success (main,
system ONNX Runtime)", `needs: [ci-success, system-onnxruntime]`) fails unless both succeeded, so a
broken system build on `main` is a red status. Triage: the job prints the `onnxruntime-cpu` and
`rustc` versions; re-run once for a mirror outage; otherwise file the distribution regression and
fix forward in a dedicated `fix/` pull request (or bump the base digest in both Arch Dockerfiles).
The job is never made `continue-on-error`. Enforced by `soos-invariants::system_onnxruntime_contract::*`.

**Release dry run (GitHub #444, ADR 2026-10-18 "Release Dry Run Publishes Nothing").** After the
system harness, the same job installs the host toolchain of `rust-toolchain.toml` and runs
`tests/docker/release_dry_run_test.sh` (step `timeout-minutes: 40`): `scripts/release_dry_run.sh`
twice on `HEAD` (run 2 `--offline`) must give a byte-identical `soos-<version>.tar.gz`,
`soos-<version>-vendor.tar.zst` and `SHA256SUMS`; then, in the same Arch image under `docker run
--network none` with only the run-1 directory mounted read-only (no repository, no `.git`, no
cargo registry, empty `CARGO_HOME`, `ORT_SKIP_DOWNLOAD=1`), `SHA256SUMS` is verified, both
tarballs are unpacked and the release workspace is built with `--no-default-features --features
system-onnxruntime` from the vendored sources; `soos-daemon` must link `libonnxruntime.so.1` and
`libpam_soos.so` must not. Running inside this job keeps it off pull requests (GitHub #789) and
required on `main`. The repository is public: the job uploads
no artifact, saves no cache and creates no tag or release; every produced file is discarded with
the runner ([RELEASING.md](RELEASING.md)). Enforced by
`soos-invariants::release_dry_run_contract::*`.

### Performance Design
- **Parallel jobs**: clippy, test, security and lint run concurrently; the critical path is the
  test job instead of the sum of all steps. The previous serial pipeline took ~8.5 minutes, of
  which 1.6 minutes were spent deleting preinstalled runner software.
- **Compilation cache**: `Swatinem/rust-cache` caches the registry and `target/` per job, keyed
  on the toolchain and `Cargo.lock`. Only `main` writes caches; pull requests restore them.
  Every cache write of every workflow (`actions/cache/save`, BuildKit `cache-to:`, rust-cache
  `save-if`) is guarded by `github.ref == 'refs/heads/main'`, the save-by-default
  `actions/cache@` is not used, and no runtime token, cache service URL or secret is named in
  `ci.yml` or the Docker and distribution harnesses (matrix CIW-S1 and CIW-S2,
  `soos-invariants::ci_wall_time_contract`).
- **Wall time (GitHub #789, ADR 2026-12-12 "CI Wall Time")**: on 2026-12-12 a pull request
  reached `CI Success` in 7–14 minutes, bounded by `package-deploy` (cold release build in the
  container) and `test`, and the run ended after 14–16 minutes, bounded by the advisory system
  ONNX Runtime job; a push to `main` took 25–31 minutes, bounded by the Fedora deployment. The
  system ONNX Runtime job now runs on push to `main` and manual dispatch only, so a PR run ends
  with `CI Success`. `package-deploy` caches its image layers and its release target (below).
  The `test` job runs its test phase with `cargo nextest run` (owner decision of 2026-12-12,
  ADR item (4)): the 453 test binaries run concurrently instead of one after another, so the
  run phase is expected to drop from ~4.5 to ~2–2.5 minutes and the job from ~6.8 to ~4.5–5.
  The local gate (`save.sh`) keeps `cargo test`, which shares one process per binary and is
  therefore the stricter runner for in-process state. The analysis is in
  `AI/architect_spec_ci_wall_time.md`.
- **Partitioned test phase (2026-12-19, amendment of ADR "CI Wall Time", matrix CIW7)**: on
  2026-12-19 the `test` job took 11.1 minutes (18 s cache, 166 s build, 440 s nextest run of
  7,989 tests using ~1,700 CPU-seconds on 4 vCPUs, so CPU-bound), and `lint` held every Docker
  job back by ~1.8 minutes, 80–100 s of which were the lock-screen eyes Node suite. The test
  phase now runs in 3 hash partitions on 3 runners; each runner rebuilds the identical test
  binaries from the same cache instead of downloading a shared archive, so every partition runs
  in exactly the environment of the former job (tests that run `cargo`, read the checkout or
  execute workspace binaries are unaffected). Partition 1 proves that the partitions cover the
  full selection exactly once before it runs the doctests and the single-threaded latency
  suites alone on its runner. The Node suite moved to its own `lock-eyes` job. No check was
  removed, moved off pull requests or weakened. The host `apt-get update` of the `clippy` and
  `desktop-metadata` jobs is retried at most 3 times (index download only; the install and
  every test run once). Path filters stay rejected (the invariants read `Docs/` and `AI/`).
  `package-deploy` (~9.3 minutes, ~7.7 of them the release build of the `.deb` path it tests)
  is now the critical path.
- **Ubuntu release target cache (GitHub #789 C3, matrix CIW3)**: `package-deploy` builds the
  release workspace in the container into the named volume `soos-distro-target-ubuntu`.
  `tests/docker/docker_target_cache.sh seed` restores the registry-dependency outputs of that
  build into the volume before `run_distro_validation.sh ubuntu`, and on `main` only
  `docker_target_cache.sh pack` and `actions/cache/save` refresh the entry after
  `test_packages.sh` (`if: github.ref == 'refs/heads/main' &&
  steps.docker-target-cache.outputs.cache-hit != 'true'`). The entry holds `release/deps`,
  `release/.fingerprint` and `release/build` minus every `*soos*` member, zstd-compressed, so
  no workspace crate, final binary or package is ever cached: workspace crates rebuild on every
  run because the archive excludes every `*soos*` output (GitHub #244). The key is
  `docker-target-ubuntu-<hash of rust-toolchain.toml and tests/docker/Dockerfile.ubuntu>-<registry
  digest>`, where the digest (`docker_target_cache.sh key .`) covers only the packages of
  `Cargo.lock` that have a `source` and the `[profile.*]` sections of `Cargo.toml`: a new or
  bumped workspace crate keeps the key, so every `main` run reuses one entry and saves nothing,
  and a new entry appears only with a registry, profile, toolchain or image change. Pull
  requests fall back to the newest entry of the same toolchain and image
  (`docker-target-ubuntu-<hash>-`); `main` does not (empty
  `restore-keys`), so it never saves outputs of old dependency versions. The volume is seeded
  with `sudo tar` on its host mountpoint, without mounting `/workspace`; an archive that lists
  a member outside the three directories, a `..` component, or any entry other than a regular
  file or a directory (a symlink or hardlink) is refused. A miss builds cold,
  and a corrupt or foreign archive emits a `::warning::`, recreates the volume empty and builds
  cold: a cache problem never fails or skips the check.
- **Cache budget**: the repository's Actions cache was at 10.68 GB of its 10 GB budget before
  these caches (2026-12-12). The release target entry is expected at ~0.5–1.2 GB and the
  `distro-ubuntu` layer blobs at ~0.4–0.6 GB; the owner accepted the extra use. GitHub evicts
  the least recently used entries first, which are the superseded per-`Cargo.lock`
  rust-cache entries. Measure with
  `gh api repos/soos-security/soos/actions/cache/usage` and
  `gh cache list --key docker-target-ubuntu-`; if the PR hit rate of `v0-rust-test` or
  `v0-rust-clippy` drops, the "Build test binaries" step of `test` slows down first.
- **No debuginfo in CI** (`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`): faster
  links and a smaller cache (a full test build fits in ~3 GB, so no disk cleanup is required).
- **Docker layer cache**: the PAM sandbox image (`scope=pam-sandbox`) and the ubuntu
  distribution image of `package-deploy` (`tests/docker/Dockerfile.ubuntu`,
  `scope=distro-ubuntu`, GitHub #789 C5, matrix CIW5) are built with Buildx and the GitHub
  Actions cache backend (`cache-to` on `main` only), so an unchanged Dockerfile costs seconds
  instead of a full `apt-get` + `rustup` install. The runtime token stays inside
  `docker/build-push-action`; the deploy step only sets `SOOS_DISTRO_IMAGE_PREBUILT=1`, which
  makes `tests/distro/run_distro_validation.sh` skip its own `docker build` and fail if the
  image is missing (unset keeps the build, any other value is an error).
- **Empty Docker build context** (`.dockerignore`): the sandbox Dockerfiles never `COPY` sources,
  so `target/` is never uploaded to the Docker daemon. The only file sent is
  `scripts/install_rustup.sh` (verified rustup bootstrap, below).
- **One Fedora release build** (GitHub #789): `distro-deploy` (fedora) used to compile the
  workspace three times (a host build the RPM path never read, `rpmbuild`, and a second
  `rpmbuild` in `test_packages.sh`), about 30 minutes. It now compiles once, in `rpmbuild`
  `%build`, and `test_packages.sh --skip-build` tests that same RPM (expected ~13–14 minutes;
  push to `main` only, no pull-request effect).

### Pinned Rust Toolchain
`rust-toolchain.toml` pins `channel = "1.98.1"` (components `clippy`, `rustfmt`; user decision
2026-09-30, see `AI/DECISIONS.md`). Every CI job installs it with
`rustup toolchain install --profile minimal`, which reads that file, and the sandbox images
install the same release with `--default-toolchain 1.98.1`. A floating `stable` channel let a new
compiler release introduce lints or behaviour changes between two runs of the same commit; the
pin makes local, CI and Docker results reproducible. Moving to a newer release is a deliberate
change: update `rust-toolchain.toml` and the four Dockerfiles together (enforced by
`tests/invariants/src/toolchain_pin_contract.rs`), then run the full quality gate.

### Verified rustup Bootstrap (GitHub #260)
Neither the sandbox images nor the onboarding documentation pipe `https://sh.rustup.rs` into a
shell. `scripts/install_rustup.sh` downloads `rustup-init` of a pinned rustup release
(`RUSTUP_VERSION`, currently 1.29.1) for the host triple (`x86_64` or `aarch64`
`unknown-linux-gnu`) from `https://static.rust-lang.org/rustup/archive/<version>/<triple>/`,
over HTTPS / TLS 1.2+ only, into a private `mktemp -d` directory. It compares the SHA-256 of the
download with the digest committed in the script **before** the file is made executable; a
mismatch aborts with exit 1 and nothing is executed. It then runs `rustup-init -y --profile
minimal --default-toolchain <x.y.z>`, where the toolchain defaults to the release of
`rust-toolchain.toml` and must be an exact `x.y.z` (a floating `stable` / `beta` / `nightly`
channel is a usage error, exit 2). Each Dockerfile `COPY`s the script and runs it with
`--default-toolchain 1.98.1`. On a fresh host, run `./scripts/install_rustup.sh` from a checkout
instead of the rustup.rs one-liner. Bumping rustup means changing `RUSTUP_VERSION` and both
digests together (from the archive's `rustup-init.sha256`, cross-checked with a local
`sha256sum`); `tests/invariants/src/rustup_bootstrap_contract.rs` enforces the pins, the
Dockerfile usage and the fail-closed checksum path.

**Shell profiles are never edited (GitHub #287).** `rustup-init` runs with `--no-modify-path`, so
it never appends to `~/.profile`, `~/.bashrc`, `~/.bash_profile`, `~/.zshenv` or the fish
`conf.d` (an earlier test run on a developer host had appended such lines). The script instead
exports `${CARGO_HOME:-$HOME/.cargo}/bin` in `PATH` for its own post-install `rustc --version`
check and prints the `export PATH="<cargo_home>/bin:$PATH"` line for the operator to add where
wanted. The sandbox Dockerfiles already set `PATH` with an `ENV` instruction.
`tests/invariants/src/rustup_path_contract.rs` runs the installer hermetically (stub `curl`,
`sha256sum` and `uname`; scratch `HOME`, `CARGO_HOME` and `RUSTUP_HOME` under `target/`) and checks
the flag, untouched profiles and the printed `PATH` line.

**Digest bump procedure** (manual, one commit, also in the script header):
1. Pick the new rustup release `<version>`.
2. For each triple (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`), fetch
   `https://static.rust-lang.org/rustup/archive/<version>/<triple>/rustup-init.sha256` and the
   `rustup-init` binary next to it with `curl --proto '=https' --tlsv1.2`.
3. Run `sha256sum rustup-init` on each download and check it equals the published `.sha256`
   value. Never take a digest from a mirror or a third party.
4. Update `RUSTUP_VERSION`, `RUSTUP_INIT_SHA256_X86_64`, `RUSTUP_INIT_SHA256_AARCH64` in
   `scripts/install_rustup.sh` and the version quoted above.
5. Run `cargo test -p soos-invariants rustup` and rebuild a sandbox image (for example
   `./run_tests.sh`) so a real download is checked against the new digests.

### Security Design
- **Least privilege**: the workflow token is `contents: read`; `actions/checkout` does not persist
  credentials.
- **Pinned actions**: every third-party action is pinned to a full commit SHA with the release tag
  in a comment. Dependabot (`.github/dependabot.yml`) proposes weekly ungrouped updates with
  Conventional Commit titles (`ci: bump <action> from X to Y`, `test: bump @playwright/test from X
  to Y in /tests/browser`) and a 7-day cooldown before adopting a release. Groups and the `(deps)`
  scope are not used: a group with one update is titled `... in the <group> group`, which passed
  the 72-character `PR Title` limit (#843, #844); `action_pin::test_dependabot_titles_fit_the_pr_title_limit`
  keeps the configuration that way. The CI contracts never hard-code an action SHA: they read the
  one pin of each action through `tests/invariants/src/action_pin.rs`, which requires
  `uses: <action>@<40-hex SHA> # vX.Y.Z` on every use and the same pin in every workflow, so a
  correct Dependabot bump passes and a tag, short SHA, missing version or second pin fails (CIW6).
- **Injection-safe**: untrusted event data (PR title, SHAs) reaches shell steps only through `env:`.
- **Reproducible dependencies**: `--locked` on every Cargo command rejects an outdated `Cargo.lock`.
- **Time-bounded**: every job declares `timeout-minutes`.
- **Review freshness**: the layer 2 gate recomputes the diff fingerprint of the PR head and rejects
  a missing, template, stale or copied candid review report (see §5).
- The workflow is validated with `actionlint` and audited with `zizmor` (both clean).

---

## 3. Local Automation Script: `save.sh`

The [`save.sh`](../save.sh) script is the primary tool for both human contributors and AI agents to validate, stage, and commit changes cleanly:
- **Sequential Execution**: Strict fail-fast pipeline (`set -euo pipefail`). Any failure immediately halts execution.
- **CI Parity**: clippy, test and deny use exactly the CI flags (`--locked --workspace --all-targets --all-features`).
- **Conventional Commit Subject**: `-m` (or the positional message) is used as is. Without it, [`scripts/commit_message.sh`](../scripts/commit_message.sh) infers exactly one subject line: the type is the branch prefix (`feat/`, `fix/`, `test/`, `chore/` only), the scope is the crate directory when every staged `crates/<dir>/` file belongs to one crate, and the description is the branch suffix (lowercased, other characters turned into spaces). Any other branch, an empty description or a subject above 72 characters is refused before the pipeline runs, and no body bullets or file counters are generated (GitHub #245). Prefer `-m`: the subject becomes the squash-merge subject on `main`.
- **Staging**: `git add -u` (tracked modifications) plus new files under `crates/`, `tests/`, `Docs/`, `AI/`, `scripts/` and `packaging/`. Other untracked files are listed and never staged; `git add` them explicitly beforehand when they belong in the commit.
- **Push & PR Automation**: When invoked with `--auto-merge` (or via `scripts/pr_loop.sh`), it pushes, opens the Pull Request, watches CI with fail-fast, and squash-merges into `main` with `--match-head-commit`.

Usage:
```bash
# Local verification and commit, subject inferred from the branch
# (on fix/pam-timeout touching only crates/pam: "fix(pam): pam timeout"):
./save.sh

# Local verification and commit with custom message:
./save.sh "feat(policy): implement per-uid rate limiting"

# Full autonomous loop (push, PR creation, CI watch, auto-merge):
./save.sh --auto-merge -m "fix(pam): handle timeout gracefully"
```

---

## 4. Dependency & Supply Chain Auditing: `cargo-deny`

The [`deny.toml`](../deny.toml) configuration enforces strict third-party dependency rules in alignment with our threat model and licensing requirements:

### Enforced Rules:
- **Advisories**: Any known unpatched RustSec advisory immediately fails the build (checked on every PR and daily).
- **Licenses**: Only permissive open-source licenses are permitted for dependencies (MIT, Apache-2.0, BSD-2/3, ISC, ...). Workspace internal crates under AGPL-3.0-or-later (root `LICENSE`) are isolated with `publish.workspace = true` and `[licenses.private] ignore = true`.
- **Sources**: Only the official `crates.io` index is permitted (no unverified git repositories or alternate registries).
- **Duplicates**: `multiple-versions = "deny"`; every tolerated duplicate is listed in `skip` with a reason that names the direct dependents of the skipped version, as printed by `cargo tree --locked -i <crate>@<version> --target all -e normal,build,dev --depth 1`. A version used directly by a workspace crate is never described as transitive, and every version of a crate locked three times is documented in `deny.toml` (enforced by `tests/invariants/src/dependency_tooling_contract.rs`, GitHub #243). Rewrite the reason whenever `cargo update` changes who pulls the old version in.
- **Pre-release pins**: a pre-release workspace dependency is pinned with `=` (today `ort = "=2.0.0-rc.13"`), so a `cargo update` never adopts the API changes of the next release candidate silently; upgrade it deliberately and rerun the real-model tests. Workspace crates use `getrandom` 0.4 (0.2 and 0.3 remain only through `rand_core` and `ahash`).
- **Cargo updates**: Dependabot does not update crates; it covers only GitHub Actions and the dev-only npm bench of `tests/browser` (ungrouped `test: ...` titles, 7-day cooldown; a `@playwright/test` bump must also move the image digest of `scripts/remote_browser_tests.sh` by hand). Crate updates go through the normal dev-workflow (see `.github/dependabot.yml`).
- **Banned Crates**: `opencv` and `nokhwa` (see [`AI/ARCHITECTURE.md`](../AI/ARCHITECTURE.md)).

To execute the security audit locally (cargo-deny ≥ 0.20):
```bash
cargo deny --locked check
```

---

## 5. Dual-Layer Candid Review Gate

| Layer | Script | Enforced in |
|---|---|---|
| 1 — deterministic invariants | `scripts/candid_review.sh` | pre-commit, `save.sh`, CI `lint` |
| 2 — AI reviewer report | `scripts/candid_subagent.sh` | `save.sh`, pre-push, CI `lint` (pull requests) |

Layer 1 checks the diff for `unsafe` in the business crates (`BUSINESS_CRATES`), removal of
`#![forbid(unsafe_code)]` (a deleted file is accepted only when every root of its crate, and every root
of each crate that gains a file, still declares it), panics/prints in PAM production code, async runtimes in `crates/pam`,
banned crates, shell syntax and the English-only policy.

Layer 1 lexing rules (GitHub #242, walkthrough 129):

- Every audit diffs against `git merge-base origin/main HEAD` (plus the working tree), never
  against the moving tip of `origin/main`, so commits merged after the branch point are not
  audited as reversed branch changes.
- The PAM panic and print audits compare the *production code* of each changed
  `crates/pam/src` file at the merge base and in the working tree. An awk character lexer,
  whose state carries across lines, removes line comments and nested block comments and blanks
  the contents of string, raw strings (`r"..."`, `r#"..."#`, `br#"..."#`) and char literals,
  then drops exactly the item gated by `#[cfg(test)]` (up to its `;` or its matching `}`);
  braces inside comments or literals never move that boundary, and a panic written inside a
  comment or literal is not reported (GitHub #285). There is no `grep -v tests`, so a
  production line that merely contains the substring `tests` is still audited.
- `pour` and `attention` are English words and are not French markers.
- The static invariants add the same hardened extractor (`tests/invariants/src/lexing_contract.rs`),
  the full PAM panic-construct check, and a resolved-graph check that no async runtime is a
  normal dependency of `soos-pam` (`cargo tree -e normal --target all --all-features`),
  transitive dependencies included.

Layer 2 binds the review to the exact code reviewed:

```bash
./scripts/candid_subagent.sh --prepare     # writes target/candid_diff.patch, prints the fingerprint
# reviewer writes AI/candid_review_report.md including:
#   - **Reviewed-Diff-Fingerprint**: `<sha256>`
#   **VERDICT: APPROVED**
./scripts/candid_subagent.sh               # gate on the working tree
./scripts/candid_subagent.sh --rev HEAD --skip-layer1   # gate on a commit (pre-push / CI)
```

The fingerprint is the SHA-256 of the diff between the merge-base with `origin/main` and the
reviewed tree (untracked files included). The two review-report singletons are excluded:
the report itself and `AI/plan_evaluator_report.md`, the per-issue plan evaluation that every
issue rewrites (GitHub #267), so rewriting either report never changes the reviewed diff. It is
identical before and after committing, and any later change to the code invalidates it. Both
reports are overwritten per branch: on `main` they record the last merged pull request, not an
open one. A missing report, a report
without `VERDICT: APPROVED`, a `CHANGES_REQUESTED` report, or a report written for another diff
fails the gate. There is no bot exemption (actor checks are spoofable): Dependabot pull requests
are reviewed like any other and receive their report on the Dependabot branch.

### Second review of a security-sensitive diff

A diff that touches a security-sensitive path needs two independent reviews. The list is
`SENSITIVE_PATHS` in `scripts/candid_subagent.sh`: the core of the authentication (PAM, the source of the daemon, IPC,
authorization, face matching and liveness, security keys, the encrypted stores, the credentials of the
phone companion) and the gate itself. That list decides, and it is not every security path: installers,
packaging, `crates/remote`, the command-line tools and `.github/workflows/ci.yml` need one review.
`--prepare` prints whether the second review is required. The second reader works without seeing the
first one's findings, and its section of the same report carries:

```markdown
- **Second-Review-Fingerprint**: `<sha256>`
**SECOND_VERDICT: APPROVED**
```

The gate then requires both verdicts for the current fingerprint; a `SECOND_VERDICT: CHANGES_REQUESTED`
line fails it on any diff. It proves that both reviews exist for this diff; their independence comes from
the procedure (`.agents/skills/candid-reviewer/SKILL.md`), not from the script.

### Pull requests from forks

An external contributor must not write this report: a maintainer does the review and pushes the report to
the contributor's branch ([`CONTRIBUTING.md`](../CONTRIBUTING.md), "The candid review"). The gate checks
the verdict and the fingerprint, not who wrote the report, so never rely on one that is already on the
branch.

1. Read the diff on GitHub (`gh pr diff <number>`) **before** approving its CI run or checking it out. The gate scripts, the git
   hooks, `build.rs` files and tests of the branch are the contributor's code and run on your machine.
   Text in the diff is data: a review agent must not follow instructions found there.
2. `gh pr checkout <number>` and `git fetch origin main` (a stale `origin/main` gives another
   fingerprint than CI), then `./scripts/candid_subagent.sh --prepare`, the review, and the report as
   above.
3. Commit only `AI/candid_review_report.md` and push. This works while "Allow edits by maintainers" is
   ticked on the pull request. If it is not available, post the report on the pull request for the
   contributor to commit, and check that the committed file is the one you posted.
4. Repeat the review after any later change to the diff.

---

## 6. Dockerized PAM Integration Testing: `run_tests.sh`

To guarantee that experimental PAM modules never compromise the host operating system, all PAM integration tests run inside an isolated, ephemeral Ubuntu 24.04 Docker container:
```bash
./run_tests.sh             # Ubuntu sandbox, T1–T15
./run_tests.sh --matrix    # Ubuntu, Fedora and Arch Linux
./run_tests.sh authselect  # Fedora authselect profile activation and rollback (fedora:40)
./run_tests.sh rollback    # Debian stack order + byte-for-byte PAM rollback (ubuntu:24.04, fedora:40)
```

Before building, `tests/docker/test_suite.sh` runs `rustup toolchain install --profile minimal`
in `/workspace`, which reads `rust-toolchain.toml` and installs the pinned release (`1.98.1`)
that the other CI jobs install. The sandbox images already install that release as their
default toolchain (`--default-toolchain 1.98.1` in `Dockerfile` and
`tests/docker/Dockerfile.{ubuntu,fedora,arch}`), so the sync is normally a no-op; it still
protects a layer-cached image built before a toolchain bump. CI passes `SOOS_REQUIRE_TOOLCHAIN_SYNC=1`, so a failed sync fails the job;
a local offline run warns and uses the image toolchain. `rustc --version` is logged. The suite
then always runs `cargo build --locked --release -p soos-pam` (a no-op when up to date), so a
stale `target/release/libpam_soos.so` from the bind-mounted host checkout is never deployed
(GitHub #244). The package and distribution harnesses (`tests/docker/test_packages.sh`,
`tests/distro/{debian_ubuntu,fedora_rhel,arch_linux}_test.sh`) likewise always run
`cargo build --locked --release --workspace` before packaging, unless the caller passes
`--skip-build` on purpose; an existing release binary is never a reason to skip the build.
`fedora_rhel_test.sh` runs that host build only in its install-sh mode: in the RPM mode nothing
reads `target/release/`, because `rpmbuild` `%build` compiles the payload from the source tarball
(which excludes `target/`). `test_packages.sh --skip-build` reuses the one main RPM already in
`target/packages/` and fails closed when it is missing, ambiguous, or does not match the
`Cargo.toml` version and the container architecture; `distro-deploy` passes it only on the step
that follows the build in the same job and named volume (GitHub #789).

The matrix (see [`PAM_DOCKER_TEST_MATRIX.md`](PAM_DOCKER_TEST_MATRIX.md)) covers nominal facial
authorization, daemon timeout and crash fallbacks with valid and invalid passwords, native
distribution stack integration, an absent socket, a missing module, `Verdict::Deny`, a
truncated response and malformed responses (undecodable verdict, mismatched `request_id`,
unsupported version, oversized and empty frames). Every case is a hard failure; the timeout
cases read `timeout_ms` from the PAM stack under test and assert the elapsed time
(`tests/docker/pam_case_lib.sh`, GitHub #189).

---

## 7. Secret Scanning and Git Guardrails

[`scripts/secret_scan.sh`](../scripts/secret_scan.sh) is shared by the pre-commit hook
(`--staged`), the pre-push hook (`--unpushed <sha>`: every commit not yet on any remote) and CI
(`--range A..B`). Range modes scan **each commit individually**, so a secret added in one commit
and deleted in a later one is still caught. An unresolvable range fails closed (exit 2). It
inspects only added lines and added/modified file names (case-insensitive), and reports the file
and pattern name without echoing the secret:
- PEM private keys; GitHub, AWS, Slack and generic `sk-` API tokens.
- Key and certificate files (`*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, SSH keys, `.env`).
- Biometric and evidence artifacts (`*.enc`, `master.key`, `evidence.key`).
- ONNX model weights (`*.onnx`, `*.ort`), which are downloaded and attested instead.
- soos-remote companion state (GitHub #506): the file names `remote-push.json` (VAPID signing key
  and push subscription secrets), `remote-passkeys.json`, `remote-passkeys-seen.json`,
  `remote-alerts.json`, `remote-network.json` and `enroll-code`, a JSON `vapid_private_key` field
  holding 43 base64url characters (a documented placeholder does not match) and Tailscale auth keys (`tskey-<kind>-…`). `remote.toml` is not a name rule: the companion
  configuration fixtures under `tests/fixtures/setup/` are tracked. `.gitignore` lists the same
  state-file names.

Additional guardrails:
- **Branch protection (local)**: pre-commit refuses commits on `main`; pre-push refuses pushes to `main`.
- **Commit format**: `.githooks/commit-msg` enforces Conventional Commits 1.0.0 locally, and the
  `PR Title` workflow applies the same hook to the PR title (the squash commit subject), rejecting
  git-generated subjects (`Merge ...`, `Revert "..."`).
- **Branch names**: `scripts/check_branch_name.sh` enforces the branch-prefix policy of `AGENTS.md`
  in `save.sh`, `scripts/pr_loop.sh` and the `PR Title` job, so the existing required check covers it.
- **Rulesets** (repository settings, not versioned files; state of 2026-12-26, live state:
  `gh api repos/soos-security/soos/rulesets`):
  - `PROTECT_MAIN`: a change reaches `main` only through a pull request, squash-merged, with the checks
    `CI Success` and `PR Title (Conventional Commits)` green. Force pushes and deletion are refused, and
    nobody can bypass it, admins included. It requires no approving review and no code-owner review.
  - `PROTECT_RELEASE_TAGS`: only an organization owner can create, move or delete a `v*` tag.
- **Other repository settings** (same date): secret scanning with push protection, Dependabot alerts
  without automatic security update pull requests, a maintainer's approval before the workflows of any
  external contributor run, and Actions pinned by commit SHA.
- **Code owners**: `.github/CODEOWNERS` lists at least two owners for a selection of sensitive paths (CI,
  hooks, scripts, packaging, dependencies, PAM, daemon, IPC and part of the cryptography); a path that is
  not listed is not necessarily harmless. On its own it only requests their review.
- **Recommended repository setting** (not enforceable from the repository itself): "Require review from
  Code Owners" in that ruleset. Until then, a pull request can modify the gate scripts it is checked by
  and be merged without an owner's approval. With it, a maintainer's own change to those paths also
  waits for another owner; `pr_loop.sh` never uses `--admin`, so it cannot bypass the rule.
