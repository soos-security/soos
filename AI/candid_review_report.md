# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/daemon-tracing-capture-flake`
- **Base (merge-base)**: `8059c564`
- **Reviewed-Diff-Fingerprint**: `83b134a5f8c384d71fa9c9b92d057025ad65cc1163d18e117917877019cc3645`
- **Audited Files**:
  - `AI/walkthroughs/385_daemon_tracing_capture_flake.md`
  - `Docs/DAEMON.md`
  - `crates/daemon/tests/common/mod.rs`
  - `crates/daemon/tests/it/graceful_shutdown_tests.rs`
  - `crates/daemon/tests/it/log_flood_tests.rs`
  - `crates/daemon/tests/it/log_throttle_tests.rs`
  - `crates/daemon/tests/it/preview_remote_view_tests.rs`
  - `crates/daemon/tests/it/root_invoker_cap_tests.rs`

## 1. Executive Summary

Test-setup-only change. `common::scoped_subscriber` installs, once per process, a global
`InterestedSink` (interest `sometimes` for every callsite, `enabled` = false, records nothing),
then sets the caller's scoped subscriber and rebuilds the callsite interest cache. The shared
`common::capture_logs` and the five direct `tracing::subscriber::set_default` calls of the
consolidated `crates/daemon/tests/it` binary now go through it. No production code, no
assertion, no dependency changed.

The root cause was verified against the vendored `tracing-core` 0.1.36 (`src/callsite.rs`):
when at most one dispatcher is registered, `Dispatchers::register_dispatch` sets
`has_just_one = true`, and a later first-time callsite registration on another thread uses
`Rebuilder::JustOne`, which asks only that thread's `get_default` (here `NoSubscriber`), so the
callsite is cached `Interest::never` and no rebuild follows until the next `Dispatch::new`. A
concurrent capture then misses the event. With the sink installed via `set_global_default`, its
registrar is a leaked `Arc` that always upgrades: every later scoped dispatch makes the list
length at least 2 (`has_just_one = false`), every rebuild iterates the sink, and
`Interest::and` with the sink's `sometimes` can never yield `never`. The sink's missing
`max_level_hint` also pins `LevelFilter::current()` to `TRACE`, removing the parallel
max-level race. Installing the sink itself runs a full `Write` rebuild, which clears any
`never` cached before the first helper call. The fix is correct.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/daemon/tests/common/mod.rs` and five `crates/daemon/tests/it/*`
  suites. Each `it/*` hunk is a one-line replacement of
  `tracing::subscriber::set_default(subscriber)` by `crate::common::scoped_subscriber(subscriber)`
  (setup only). `common/mod.rs` changes `capture_logs` the same way and adds the helper and sink.
- Removed or changed `assert`/`#[test]`/`#[tokio::test]`/`proptest!`/`#[should_panic]` lines: **none**.
- New `#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance or epsilon: **none**.
- Inline `mod tests` changes: **none**.

No contract migration is needed: assertions are byte-identical.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: callsite first hit on a thread with no capture while exactly one scoped capture
  is registered (the `JustOne` path). After the fix, the sink plus the capture make the list
  length >= 2, so the `Read` rebuilder iterates both: `sometimes`. PASS.
- Scenario: callsite cached `never` before the first `scoped_subscriber` call (e.g. while only
  `sd_notify_stamp_tests`' `with_default` was alive). Registering the sink performs a `Write`
  rebuild of every registered callsite, and the helper rebuilds again: stale `never` cleared.
  PASS.
- Scenario: a global subscriber already set (daemon `logging::init_logging` uses `try_init`).
  No test in `tests/it` calls `init_logging` (only a source-text check in
  `daemon_review_minor_tests.rs`), and `try_init` returns `Err` rather than panicking anyway;
  the helper ignores its own `set_global_default` error. PASS.
- Scenario: the sink alters what a capture records. Events use `get_default`, which prefers the
  thread-local scoped dispatcher, so the sink only sees threads without a capture and drops
  everything (`enabled` false, so no span is created on it either). With `sometimes` instead of
  `always`/`never`, the capture's own `enabled` decides: the fmt subscribers' `LevelFilter` and
  `EventRecorder::enabled` (always `true`) produce the same accepted set as their
  `register_callsite` did. Captures record exactly what they did before. PASS.
- `Arc<EventRecorder>` meets the helper's `Subscriber + Send + Sync + 'static` bound, the same
  bound as `set_default`. PASS.
- Remaining direct scoped installs in the `it` binary: `grep` finds no `set_default` outside
  the helper. `it/sd_notify_stamp_tests.rs:126` still calls `tracing::subscriber::with_default`
  directly (see MINOR 1). Its two callsites are local to `render()` and first registered on the
  thread that owns the capture, so they are cached `always`/`sometimes`, never `never`; once
  any helper call has run, the sink protects it too. Not a correctness defect.

### PAM Concurrency & Deadlines
- No change under `crates/pam` or any production crate. N/A, PASS.

### Panic Safety & Fail-Closed
- Test code only. No new `unwrap`/`expect`; `set_global_default` error ignored by design.
  No path to `Allow`/`PAM_SUCCESS` touched. PASS.

### Test Integrity & Anti-Weakening
- Step 3 output empty for removed or weakened checks. The change cannot make an assertion
  pass vacuously: the sink records nothing and never competes with a thread's capture, and the
  `it` tests that count events (`log_flood`, `log_throttle`, `root_invoker_cap`,
  `preview_remote_view`, `graceful_shutdown`, `backoff_store` via `capture_logs`) still read
  only their own buffers. PASS.

### Memory, Bounds & Secrets
- The sink is a zero-sized leaked global (intentional, once per process). No logging of
  frames, embeddings or credentials added. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. N/A, PASS.

### English-Only Policy
- Code comments, `Docs/DAEMON.md` paragraph and walkthrough 385 are English. Walkthrough
  number 385 follows 384. The cited section ("Integration Test Binaries", §9) exists. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `Docs/DAEMON.md:946` and `crates/daemon/tests/it/sd_notify_stamp_tests.rs:126` —
  the new rule forbids direct `tracing::subscriber::set_default` but not the equivalent
  `tracing::subscriber::with_default`, which `sd_notify_stamp_tests` still uses in the `it`
  binary. It is safe today (callsites local to the capturing thread, see §3), but the rule as
  written leaves a loophole. Optional follow-up: mention `with_default` in the rule, or add a
  closure form of the helper.
- **[SUGGESTION]** `AI/walkthroughs/385_daemon_tracing_capture_flake.md` "Root Cause" — the
  description is correct in effect. It could name the exact `tracing-core` mechanism: with at
  most one registered dispatcher, a first-time callsite registration asks only the registering
  thread's default (`has_just_one` / `Rebuilder::JustOne`).

No CRITICAL or MAJOR finding.

## 5. Final Verdict

**VERDICT: APPROVED**
