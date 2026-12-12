# Walkthrough 389: Ubuntu Release Target and Image Caches in CI

GitHub #789 (CI wall time), changes C3 and C5 of the plan in `AI/architect_spec_ci_wall_time.md`
(PR 3 and PR 5 of that plan, delivered together). Branch `chore/ci-ubuntu-caches`. Items (3) and
(5) of ADR 2026-12-12 "CI Wall Time", now Accepted. Matrix rows CIW3 and CIW5.

## Context

`Package deployment (ubuntu, Docker)` is the slowest required job of a pull request (5.7–11.8 min
on 2026-12-12), so it bounds `CI Success`. Every run rebuilt the `tests/docker/Dockerfile.ubuntu`
image (~1.4 min of `apt-get` and `rustup`) and compiled the whole release workspace cold in the
container (~4.7 min), because the named volume `soos-distro-target-ubuntu` is fresh on every
hosted runner. The owner approved C3 and C5 on 2026-12-12 and accepted the extra Actions cache
use, although the cache was already over its budget (10.68 GB of 10 GB).

## Change

- **C5, image layer cache.** `package-deploy` builds `soos-distro-val-ubuntu` on the host with the
  existing `docker/setup-buildx-action` and `docker/build-push-action` pins: `load: true`,
  `push: false`, `cache-from: type=gha,scope=distro-ubuntu`, and a `cache-to` written by `main`
  only (the `pam-sandbox` pattern). The deploy step sets `SOOS_DISTRO_IMAGE_PREBUILT: "1"`.
  `tests/distro/run_distro_validation.sh` then skips its own `docker build`, and exits 1 when
  `docker image inspect` cannot find the image. Unset keeps the build. Any other value is
  refused before Docker is touched. The runtime token stays inside `build-push-action`.
- **C3, release target cache.** The new helper `tests/docker/docker_target_cache.sh` has three
  subcommands:
  - `key <dir>` prints the SHA-256 of the registry entries of `Cargo.lock` (name, version,
    source and checksum of each package with a `source`) and of the `[profile.*]` sections of
    `Cargo.toml`, with comments ignored.
  - `seed <volume> <archive>` creates the volume. It lists the archive and accepts only regular files
    and directories (no symlink or hardlink) under `release/deps`, `release/.fingerprint` or
    `release/build` with no `..` component, then
    extracts it with `sudo tar` on the volume's host mountpoint. On a miss it builds cold. On a
    corrupt or foreign archive it emits a `::warning::`, recreates the volume empty and builds
    cold. It deletes the archive afterwards to free the runner disk.
  - `pack <volume> <archive>` writes a zstd tar of those three directories, without any `*soos*`
    member, and hands it to the runner user. A volume without a release build is an error.
- **`ci.yml`, job `package-deploy`.** The job now runs the key step, then
  `actions/cache/restore` (path `~/.cache/soos-docker-target`), then `seed`, before the deploy
  step. After `test_packages.sh`, only `main` runs `pack` and `actions/cache/save`, under
  `if: github.ref == 'refs/heads/main' && steps.docker-target-cache.outputs.cache-hit != 'true'`.
  `restore-keys` is `docker-target-ubuntu-<toolchain and Dockerfile hash>-` on pull requests
  (never an entry of another toolchain or image) and empty on `main`.

## Why the Key Is Not `hashFiles('Cargo.lock')`

The spec keyed the entry on `Cargo.lock`, but that file also lists the 34 workspace members. 14 of
the 47 commits of 2026-12-10 to 2026-12-12 changed it, and only one of them changed a registry
dependency (checked by recomputing the registry digest on each commit). With a lock-file key,
almost every `main` run would have been cold and saved a new ~1 GB entry. With the registry
digest, every `main` run reuses the one entry and saves nothing. A new entry appears only when a
registry dependency, a profile, the toolchain or the image changes. The superseded entry is then
the least recently used, so GitHub evicts it first.

## Why `sudo tar` Rather Than a Helper Container

No contract or workflow rule forbids `sudo` in `ci.yml`: the `clippy` and `desktop-metadata` jobs
already run `sudo apt-get`. The image has no `zstd`, and a helper container would add a
`docker run` for no gain. The helper reads `docker volume inspect -f '{{ .Mountpoint }}'` and
never mounts `/workspace`, so POA3 holds.

## Freshness and Trust

- The archive excludes every workspace output (`*soos*`; no third-party crate name contains it).
  Workspace crates therefore always rebuild, and no packaged binary can
  come from the cache (GitHub #244).
- Only `main` writes the entry (CIW-S1), so the build-script executables it carries have the
  trust of `main`.
- No `continue-on-error` and no `|| true`. A bad archive is handled by an explicit fallback to a
  cold build. This replaces the spec's fail-closed `tar`: the owner required that the job still
  passes.

## Contracts (`tests/invariants/src/ci_wall_time_contract.rs`)

- CIW3: the step order and exact guards of `package-deploy`; the key ignores workspace changes and
  tracks registry and profile changes; `pack` keeps only the registry outputs; `seed` restores a
  valid archive and builds cold on a miss, a corrupt or truncated archive, or a foreign member.
  The `pack` and `seed` checks run the real helper against `sudo` and `docker` shims.
- CIW5: `run_distro_validation.sh` under `SOOS_DISTRO_IMAGE_PREBUILT` (set to 1 with the image
  present, set to 1 with the image missing, unset, and invalid values), run against a `docker`
  shim; the Buildx step pins, the main-only `cache-to`, the deploy step's variable; and the docs
  and ADR needles.
- No existing assertion changed. AFC4 (the ORT path and key still appear exactly twice, the ORT
  restore precedes the deploy line, there is no `: write`), the `package-deploy` contract of
  `distro_matrix.rs` (no `${{ github.event`, which is why `restore-keys` uses `github.ref`),
  POA3, CIW-S1, CIW-S2, QFX1 and SUA2/SUA6 hold as they are.

## Expected Effect and Budget

The `package-deploy` job is expected to drop from 7–9 min to about 5–5.5 min on a warm run: the
image takes ~0.4–0.6 min instead of 1.4, and only the workspace tail of the release build runs.
PR `CI Success` is expected to reach about 6–6.5 min once `test` is no longer the bound. The
release target entry is expected at ~0.5–1.2 GB and the layer blobs at ~0.4–0.6 GB. Measure the
entries with `gh cache list --key docker-target-ubuntu-` and `gh cache list --key buildkit-blob`
after the first `main` run.

## What Only CI Can Verify

The caches are written by `main` only, so this branch's first PR run is cold for both caches. The
following can only be checked in CI:

- the real archive size;
- the warm timings, on three PR runs after the first `main` run (spec section 5.2);
- that `sudo tar` works on the hosted runner's volume mountpoint;
- that the `type=gha` export loads the image into the daemon.
