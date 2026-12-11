# Walkthrough 321 — Thin-LTO Release Profile and the Developer Build Tooling

- **Date**: 2026-12-02
- **Issue**: GitHub #669. No backlog id.
- **Branch**: `chore/build-perf` (from `origin/main` `c43fa80`, rebased on `8d8a666`)
- **Spec**: `AI/architect_spec_build_perf.md`
- **Matrix criteria**: BP1–BP8 (contracts and full gate green on the rebased tree; CI PAM job pending)
- **ADR**: "[2026-12-02] Release Profile: Thin LTO and Parallel Codegen"

## 1. Context

The release build that `scripts/setup.sh` and `scripts/install.sh --build` run ended in a long
single-core phase: `lto = true` with `codegen-units = 1` optimized the whole program in one unit.
The guidelines justified both settings as security hardening, but neither is: no CFI scheme is
enabled, and parallel codegen units produce behaviourally identical code. The owner asked for the
fastest installed build that keeps every security property, and for the developer tooling of the
fast build and test loop introduced by walkthrough 275.

## 2. Phases

- **Architect**: change only the two optimization keys of `[profile.release]`; keep one release
  profile for every packaging, install and CI path; add `release-fast` for local iteration;
  developer accelerators as environment variables only, because `scripts/setup.sh` accepts the
  build user's own `~/.cargo/config.toml` (#621).
- **Tester**: `tests/invariants/src/build_perf_contract.rs` (BP1–BP7), red before any change
  (7 failures). The existing PAM-01 contracts (`panic = "unwind"`, `--release` and no
  `--profile` on the lines that start with `cargo build` in the packaging scripts and manifests)
  keep guarding the packaged artifact.
- **Candid review (2026-12-10, CHANGES_REQUESTED)**: the claim that `release-fast` can never ship
  was wider than PAM-01, which neither lists `scripts/setup.sh`, `scripts/install.sh`,
  `scripts/install_remote.sh`, the Docker scripts nor `nix/package.nix`, nor sees a `cargo build`
  that does not start its line; and BP2 did not forbid a `strip` override. BP2 now also forbids
  `debug` (which covers `debug-assertions`) and `strip`; the new BP8 scans every install,
  packaging, release, Docker, Nix and CI build path (see the spec). Each was seen red on a
  temporary mutation before the docs were changed: `strip = "none"` and `debug = true` in
  `[profile.release-fast]` (BP2), `--profile release-fast` in the `bash -lc` build of
  `scripts/install.sh`, `--profile dev` in the subshell build of `scripts/install_remote.sh`,
  `CARGO_PROFILE_RELEASE_LTO=false` in `tests/docker/release_dry_run_test.sh` and
  `buildType = "debug"` in `nix/package.nix` (BP8).
- **Second candid review (2026-12-10, APPROVED with three MINOR findings and one suggestion)**,
  all fixed on this branch: BP2 did not see per-package overrides (`package."*".overflow-checks`
  inside `[profile.release-fast]`, `[profile.release.package.<crate>]` sub-tables) nor a
  repository `.cargo/config`; BP8 missed `--config profile.release.*` on a build command, a
  `--profile` on a continued line, `RUSTFLAGS` with `-C panic=abort`, and accepted
  `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS` through a prefix match; BP8 did not scan the root
  `Dockerfile` (Docker PAM matrix image) nor `tests/distro/*.sh`; BP4 only searched the nextest
  file for text and hard-coded the two suites. BP2 now refuses `package` keys in `release-fast`,
  the security flags in every release sub-table and any `.cargo/config`; BP8 joins shell
  continuation lines, refuses `--config` profile overrides, security flags in `RUSTFLAGS` and any
  `CARGO_PROFILE_RELEASE_*` other than exactly `DEBUG`, and scans both new paths; BP4 reads every
  `--test-threads=1` suite from `ci.yml` and requires it in a `[[profile.default.overrides]]`
  block of group `serial`. Each new check was seen red on a temporary mutation (11 mutations,
  one per loophole) and green on the restored tree.
- **nextest on the full workspace**: same counts as `cargo test` (5,544 tests in 556 binaries,
  6 skipped), but `soos-daemon::denial_timing_oracle_tests` failed once (`median(spoof) = 250 ms`,
  `median(non_match) = 338.5 ms`, tolerance 40 ms) under the load of a fully parallel run and
  passed three times out of three alone. `.config/nextest.toml` now runs that binary with
  `threads-required = "num-test-threads"` (nothing else runs beside it), pinned by BP4; the test
  itself is unchanged and `cargo test`, which runs one binary at a time, needs no override.
- **Third candid review (2026-12-10, APPROVED with three MINOR findings and three suggestions)**,
  all fixed on this branch: BP8 now normalizes `_` to `-` in `RUSTFLAGS` (rustc accepts
  `-C overflow_checks`), refuses a `--config` that sets `profile` or `rustflags` on a build
  command, checks Nix `cargoBuildFlags` lists, checks each command segment of a line (split on
  `&&`, `||`, `;`, `|`) so another command's `--profile` is not mistaken for a build profile, and
  requires `--release` on every `cargo build` of the three install scripts; BP2 unquotes TOML keys
  (`"overflow-checks" = false`); the CI single-threaded suites also run with
  `threads-required = "num-test-threads"` (pinned by BP4), since a `max-threads = 1` group only
  serializes its own members; the base of this branch is `cb1eac2` everywhere.
- **Auditor**: `panic = "unwind"`, `overflow-checks = true` and `strip = "symbols"` unchanged and
  pinned exactly once; `release-fast` overrides no security flag (BP2) and no build path selects
  it (BP8); no Rust source, script or packaging change.
- **Developer**: the profiles in `Cargo.toml`; `.config/nextest.toml`; the guidelines table; the
  loop in `AGENTS.md` (nextest, `release-fast`, sccache and mold as environment variables, the
  real `install.sh --build` boundary, the exact scope of the full gate);
  `Docs/DEVELOPMENT_WORKFLOW.md` section 11; `project-facts.md`; the ADR and the matrix rows.

## 3. Measurements (owner's laptop, i7-13620H, 16 threads, 16 GB; on `c43fa80`, before the rebases on `0e0c2c6`, `cf6281c`, `8d8a666`, `cfddd8b`, `42cb8d8` and `cb1eac2`)

| | Before (`lto = true`, `codegen-units = 1`) | After (`lto = "thin"`, `codegen-units = 16`) |
|---|---|---|
| Clean `cargo build --release --locked --workspace` | 2 min 55 s | 2 min 05 s |
| Release rebuild after touching `soos-daemon` | 44 s | 15 s |
| `pam_soos.so` | 393,112 bytes | 393,800 bytes (+0.2 %) |
| `soos-daemon` | 27,252,504 bytes | 28,771,432 bytes (+5.6 %) |
| `soos-gui` | 35,311,728 bytes | 38,196,608 bytes (+8.2 %) |
| `soos-remote` | 4,815,840 bytes | 6,418,280 bytes (+33.3 %) |

## 4. Verification

Done on the rebased tree (`cf6281c` + this branch) on the owner's laptop: `cargo fmt --all --
--check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`,
`cargo test --locked --workspace --all-targets --all-features` (5,544 passed, 0 failed,
6 ignored, 556 binaries) and `cargo deny --locked check`, plus `cargo nextest run --locked
--workspace --all-targets --all-features` with the same counts (see the nextest note above); then,
after the second-review fixes, BP1–BP8 and the PAM-01 release-profile contract, and the full gate
again (results in the PR description).

After the rebase on `cb1eac2` (walkthrough renumbered from 319 to 321, since 319 is taken on
`main` and 320 by an open pull request): `cargo fmt --all -- --check` and `cargo test --locked -p soos-invariants --all-features`
pass locally; the full workspace gate runs in the PR CI before the merge.

Pending: the CI PAM integration job (T1–T15, T10 on the release-built artifact), which is the
only real proof for the thin-LTO `pam_soos.so`.

## 5. Follow-ups

The split of `remote` and `daemon` (GitHub #671).
