# Walkthrough 301 — Root daemon library denies `unsafe` with one named exception

- **Date**: 2026-12-10
- **Issue**: GitHub #647 (review finding XUNS-01, tracking #477; no backlog id) — **Branch**: `fix/daemon-unsafe-guard`
- **Matrix criteria**: DUS1, DUS2, DUS3

## 1. Context

`AI/ARCHITECTURE.md` said `unsafe` lives only in the adapter crates `pam` and `camera-v4l`, but the root daemon
library (`soos_daemon`: dispatcher, peer credentials, session policy, presence unlock) was neither guarded at its root
nor in `test_business_crates_forbid_unsafe_code`; `mlock.rs` held four `unsafe` libc calls. Sound today, but a future
`unsafe` in a root-parsing path would have passed CI.

## 2. Design

The issue's first option (`nix` everywhere, then `forbid`) does not work completely: in `nix` 0.29 `mlockall` and
`munlockall` are safe, but `mlock`/`munlock` of a slice stay `unsafe`. The tested primitives `mlock_slice`,
`munlock_slice` and `LockedBuffer` (`crates/daemon/tests/hardening_tests.rs`) are kept, so the issue's second option
applies:

- `crates/daemon/src/lib.rs`: `#![deny(unsafe_code)]` plus the existing `deny(clippy::undocumented_unsafe_blocks)`;
  one `#[allow(unsafe_code, reason = ...)]` on `pub mod mlock;`. `main.rs` keeps `forbid(unsafe_code)`.
- `crates/daemon/src/mlock.rs`: `mlockall`/`munlockall` through `nix::sys::mman` (feature `mman`); two `unsafe`
  blocks remain, both documented.
- `AI/ARCHITECTURE.md` names the exception and its guard.

## 3. Tests

`tests/invariants/src/daemon_unsafe_contract.rs` (new): DUS1 checks the root attributes and that exactly one
module-level allow exists, on `mod mlock`; DUS2 scans every daemon source file and fails on `unsafe` code anywhere but
`mlock.rs`, which may hold exactly two documented blocks and must use `nix` for `mlockall`; DUS3 checks the
architecture text. DUS1 and DUS2 fail on the previous `main`.

Candid review round 1 (APPROVED, two MINOR on the scan) led to a stricter DUS2: any whole-word `unsafe` outside
`mlock.rs` (including `unsafe extern`, `unsafe trait`, `#[unsafe(...)]`, `unsafe{`) and any `allow`/`expect` of
`unsafe_code` outside `lib.rs` fail; module-level `forbid(unsafe_code)` stays allowed; `build.rs` is scanned if it
appears; a self-test pins the word scan.

## 4. Verification

- `cargo test -p soos-invariants -- daemon_unsafe forbid_unsafe`: 8 passed.
- `cargo clippy -p soos-daemon --no-default-features --features system-onnxruntime --lib --bins -- -D warnings`: clean.
- `cargo test -p soos-daemon ... --test hardening_tests --test swap_protection_tests`: 11 passed.
- Note: on this NixOS host `cargo clippy --all-targets` reports `arithmetic_side_effects` in the untouched
  `crates/daemon/tests/status_memory_locked_tests.rs:69`; it is pre-existing and outside this diff.
