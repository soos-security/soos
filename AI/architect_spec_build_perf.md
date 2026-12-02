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
- Docs: `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` §2, `AGENTS.md` loop, `Docs/DEVELOPMENT_WORKFLOW.md`
  §11, `project-facts.md` §5, ADR, matrix BP1–BP7, walkthrough 305.

## Security Invariants Kept
- `panic = "unwind"` (PAM-01 / #148), `overflow-checks = true`, `strip = "symbols"`: unchanged,
  pinned exactly once by BP1 next to the new values.
- One release profile for every packaging, install and CI path: the existing PAM-01 packaging
  contract refuses any `--profile` there, so `release-fast` can never ship; Docker T10 keeps
  testing the shipped artifact.
- The build that root installs never goes through the developer accelerators: they are
  environment variables, stripped by `scripts/setup.sh` (#621); the docs forbid
  `~/.cargo/config.toml` for them and state what `install.sh --build` keeps.

## Acceptance
Rows BP1–BP7; before/after clean release build time and binary sizes in the ADR; full CI including
the PAM integration job (T1–T15, T10 on the release-built artifact).

## Out of scope
The split of `remote` and `daemon` (GitHub #671).
