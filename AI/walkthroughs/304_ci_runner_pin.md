# Walkthrough 304 — Pin the Clippy job runner image

- **Date**: 2026-12-10
- **Issue**: GitHub #725 (no backlog id) — **Branch**: `fix/ci-i686-runner`
- **Matrix criteria**: CIR1

## 1. Context

`ubuntu-latest` is rolling over to Ubuntu 26.04, which no longer ships `gcc-multilib`. The 32-bit type check of the
`Clippy (-D warnings)` job (GitHub #291) installs it for the i686 libc headers that `v4l2-sys-mit`'s bindgen needs, so
pull requests failed or passed depending on the image they received (run 48517939335 on #724).

## 2. Change

- `.github/workflows/ci.yml`: the `clippy` job runs on `ubuntu-24.04`, like `android.yml` and `browser.yml`.
- `tests/invariants/src/ci_runner_contract.rs` (CIR1): while the job installs `gcc-multilib`, it must stay pinned.
- Moving it to 26.04 later needs another source of the 32-bit libc headers, checked on that image (#725).

## 3. Verification

- `cargo test -p soos-invariants -- ci_runner android_native`: 16 passed; clippy clean.
