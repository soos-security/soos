# Walkthrough 305 — Thin-LTO Release Profile and the Developer Build Tooling

- **Date**: 2026-12-02
- **Issue**: GitHub #669. No backlog id.
- **Branch**: `chore/build-perf` (from `origin/main` `c43fa80`, rebased on `0e0c2c6`)
- **Spec**: `AI/architect_spec_build_perf.md`
- **Matrix criteria**: BP1–BP7 verified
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
  (7 failures). The existing PAM-01 contracts (`panic = "unwind"`, no `--profile` in packaging
  build paths) keep guarding the shipped artifact.
- **Auditor**: `panic = "unwind"`, `overflow-checks = true` and `strip = "symbols"` unchanged and
  pinned exactly once; `release-fast` overrides no security flag and cannot reach a packaging
  path; no Rust source, script or packaging change.
- **Developer**: the profiles in `Cargo.toml`; `.config/nextest.toml`; the guidelines table; the
  loop in `AGENTS.md` (nextest, `release-fast`, sccache and mold as environment variables, the
  real `install.sh --build` boundary, the exact scope of the full gate);
  `Docs/DEVELOPMENT_WORKFLOW.md` section 11; `project-facts.md`; the ADR and the matrix rows.

## 3. Measurements (owner's laptop, i7-13620H, 16 threads, 16 GB)

| | Before (`lto = true`, `codegen-units = 1`) | After (`lto = "thin"`, `codegen-units = 16`) |
|---|---|---|
| Clean `cargo build --release --locked --workspace` | 2 min 55 s | 2 min 05 s |
| Release rebuild after touching `soos-daemon` | 44 s | 15 s |
| `pam_soos.so` | 393,112 bytes | 393,800 bytes (+0.2 %) |
| `soos-daemon` | 27,252,504 bytes | 28,771,432 bytes (+5.6 %) |
| `soos-gui` | 35,311,728 bytes | 38,196,608 bytes (+8.2 %) |
| `soos-remote` | 4,815,840 bytes | 6,418,280 bytes (+33.3 %) |

## 4. Verification

`cargo test --locked -p soos-invariants --lib` (BP1–BP7, BL1–BL6, PAM-01 release-profile
contracts), `cargo nextest run --locked --workspace --all-targets --all-features` compared with
`cargo test` (same test count, all passing), then the full gate of `./save.sh` and the CI PAM
integration job (T1–T15, T10 on the release-built artifact).

## 5. Follow-ups

The split of `remote` and `daemon` (GitHub #671).
