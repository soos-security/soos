# Architect Spec — GitHub #669: Fast Build and Test Loop, Tooling and Profiles

## Scope & Blast Radius
No Rust source, script or packaging change. Build profiles, one tool configuration, docs and one
invariant module.
- `Cargo.toml`: `[profile.release]` `lto = "thin"`, `codegen-units = 16` (was `true`, `1`);
  `[profile.dev]` / `[profile.test]` `debug = "line-tables-only"` (was `1`); new
  `[profile.release-fast]` (inherits `release`, `lto = false`, `codegen-units = 16`,
  `incremental = true`).
- New: `.config/nextest.toml` (serial group mirroring the CI `--test-threads=1` suites),
  `tests/invariants/src/build_perf_contract.rs`.
- `Cargo.toml`: the `[profile.release-fast]` comment names BP2 and BP8.
- Docs: `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` §2, `AGENTS.md` loop, `Docs/DEVELOPMENT_WORKFLOW.md`
  §11, `project-facts.md` §5, ADR, matrix BP1–BP8, walkthrough 320.

## Security Invariants Kept
- `panic = "unwind"` (PAM-01 / #148), `overflow-checks = true`, `strip = "symbols"`: unchanged,
  pinned exactly once by BP1 next to the new values.
- `release-fast` overrides none of `panic`, `overflow-checks`, `debug`, `debug-assertions` or
  `strip`, nor any dotted `package.*` key; no per-package or build-override sub-table of either
  release profile sets `panic`, `overflow-checks`, `debug-assertions` or `strip`; the repository
  carries no `.cargo/config` (BP2).
- One release profile for every packaging, install and CI path (BP8). The contract scans
  `scripts/setup.sh`, `scripts/install.sh`, `scripts/install_remote.sh`, `scripts/build_{deb,rpm,
  arch,packages}.sh`, `scripts/release_dry_run.sh`, `packaging/debian/rules`,
  `packaging/rpm/soos.spec`, `packaging/arch/PKGBUILD`, `save.sh`, `run_tests.sh`, `flake.nix`,
  the root `Dockerfile` (Docker PAM matrix image) and, by directory listing, every
  `tests/docker/*.sh`, `tests/docker/Dockerfile*`, `tests/distro/*.sh`, `nix/*.nix` and
  `.github/workflows/*.y{a,}ml`, with shell continuation lines joined. It refuses `--profile` and
  a `--config` profile override on any command that *contains* `cargo build` (so
  `bash -lc '… cargo build …'` and `(cd … && cargo build …)` are covered), any `release-fast`,
  any `RUSTFLAGS` setting `panic`, `overflow-checks` or `debug-assertions`, any
  `CARGO_PROFILE_RELEASE_*` other than exactly `CARGO_PROFILE_RELEASE_DEBUG` (set to
  `0` by `tests/docker/release_dry_run_test.sh`, harmless: the release profile has no debug info)
  and any Nix `buildType` other than `release` (`nix/package.nix` sets none, so
  `buildRustPackage` builds `release`). `setup.sh`, `install.sh` and `install_remote.sh` must keep
  a `cargo build --release` line so the scan is not vacuous. The PAM-01 packaging contract still
  requires `--release` in the packaging build commands. Docker T10 keeps testing the shipped
  artifact.
- The build that root installs never goes through the developer accelerators: they are
  environment variables, stripped by `scripts/setup.sh` (#621); the docs forbid
  `~/.cargo/config.toml` for them and state what `install.sh --build` keeps.

## Acceptance
Rows BP1–BP8; before/after clean release build time and binary sizes in the ADR; full CI including
the PAM integration job (T1–T15, T10 on the release-built artifact).

## Out of scope
The split of `remote` and `daemon` (GitHub #671).
