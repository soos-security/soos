# Walkthrough 305 — Thin-LTO Release Profile and the Developer Build Tooling

- **Date**: 2026-12-02
- **Issue**: GitHub #669. No backlog id.
- **Branch**: `chore/build-perf` (from `origin/main` `c43fa80`, rebased on `0e0c2c6`)
- **Spec**: `AI/architect_spec_build_perf.md`
- **Matrix criteria**: BP1–BP8 (contracts green on the rebased tree; full gate pending)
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
- **Auditor**: `panic = "unwind"`, `overflow-checks = true` and `strip = "symbols"` unchanged and
  pinned exactly once; `release-fast` overrides no security flag (BP2) and no build path selects
  it (BP8); no Rust source, script or packaging change.
- **Developer**: the profiles in `Cargo.toml`; `.config/nextest.toml`; the guidelines table; the
  loop in `AGENTS.md` (nextest, `release-fast`, sccache and mold as environment variables, the
  real `install.sh --build` boundary, the exact scope of the full gate);
  `Docs/DEVELOPMENT_WORKFLOW.md` section 11; `project-facts.md`; the ADR and the matrix rows.

## 3. Measurements (owner's laptop, i7-13620H, 16 threads, 16 GB; on `c43fa80`, before the rebase on `0e0c2c6`)

| | Before (`lto = true`, `codegen-units = 1`) | After (`lto = "thin"`, `codegen-units = 16`) |
|---|---|---|
| Clean `cargo build --release --locked --workspace` | 2 min 55 s | 2 min 05 s |
| Release rebuild after touching `soos-daemon` | 44 s | 15 s |
| `pam_soos.so` | 393,112 bytes | 393,800 bytes (+0.2 %) |
| `soos-daemon` | 27,252,504 bytes | 28,771,432 bytes (+5.6 %) |
| `soos-gui` | 35,311,728 bytes | 38,196,608 bytes (+8.2 %) |
| `soos-remote` | 4,815,840 bytes | 6,418,280 bytes (+33.3 %) |

## 4. Verification

Done on the rebased tree (`0e0c2c6` + this branch), in a 2-core container:
`cargo test --locked -q -p soos-invariants --lib build_perf` (BP1–BP8), `... build_loop`
(BL1–BL6) and the PAM-01 release-profile contract
`test_release_profile_unwinds_so_pam_catch_unwind_is_effective`, plus `cargo fmt --all -- --check`
and `cargo clippy --locked -q -p soos-invariants --all-targets --all-features -- -D warnings`.
The WIP commit on `c43fa80` reports `cargo nextest run --locked --workspace --all-targets
--all-features` against `cargo test` with the same test count, all passing; not repeated on the
rebased tree.

Pending, run by the owner on the laptop before the PR: the full gate of `./save.sh` on the rebased
tree and the CI PAM integration job (T1–T15, T10 on the release-built artifact).

## 5. Follow-ups

The split of `remote` and `daemon` (GitHub #671).
