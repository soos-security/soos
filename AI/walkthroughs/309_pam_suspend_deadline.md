# Walkthrough 309 — PAM verdicts refused after a suspend

- **Date**: 2026-12-10
- **Issue**: GitHub #561 (review finding PAM-04, tracking #477; no backlog id) — **Branch**: `fix/pam-suspend-deadline`
- **Matrix criteria**: PSD1, PSD2, PSD3

## 1. Context

The PAM budget (`Instant`) and the response freshness (CLOCK_MONOTONIC) both stop during suspend. If the daemon wrote
`Allow` and the system froze before the locker's PAM worker read it, the read on resume passed both checks and
unlocked the session for whoever opened the lid. The presence path already measured CLOCK_BOOTTIME for this reason.

## 2. Change

- `crates/pam/src/ipc.rs`: `ExchangeDeadline` records `start_boot_ns` (CLOCK_BOOTTIME, injectable through
  `start_with_boottime`); `verify_not_suspended_at` refuses when more boot time than the budget elapsed, or the clock is
  unreadable or backwards. The exchange calls it right after `deadline.remaining()`, before `check_freshness`.
  `boottime_nanos` mirrors `monotonic_nanos` (documented `unsafe`, `try_from` for 32-bit targets).
- `Docs/PAM_MODULE.md` documents the rule.

## 3. Tests

`crates/pam/tests/suspend_deadline_tests.rs` (new): within-budget, suspended, unreadable and backwards clocks, and the
call order in the exchange.

## 4. Verification

- `cargo test -p soos-pam --all-features --no-fail-fast`: all green; clippy clean.
- `cargo test -p soos-invariants -- pam`: 106 passed.
