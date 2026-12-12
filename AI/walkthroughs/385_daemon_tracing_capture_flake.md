# Walkthrough 385: Stable Log Captures in the Daemon `it` Test Binary

## Context

`preview_remote_view_tests::test_rlc_remote_first_frame_logged_once_per_connection` failed once on `main` (CI run 48957211860). It saw 0 first-frame events where it expects exactly 1. The test was moved into the consolidated `crates/daemon/tests/it` binary by #780 (GitHub #671, PR 6), so it now shares one process with about 845 other tests.

## Root Cause

`tracing` stores one interest per callsite for the whole process. The `it` binary set no global subscriber, so a callsite first reached by a concurrent test, on a thread without a scoped subscriber, could be cached as `Interest::never`. That could happen while another test was installing its own thread-local capture. The capture then never received the event. The five log-capturing suites of the binary (`preview_remote_view_tests`, `graceful_shutdown_tests`, `log_flood_tests`, `log_throttle_tests`, `root_invoker_cap_tests`) and `common::capture_logs` were all exposed to this race.

## Change

- `crates/daemon/tests/common/mod.rs` adds `scoped_subscriber`. On its first call, it installs a global `InterestedSink`, which returns `Interest::sometimes()` for every callsite and records nothing. It then sets the scoped subscriber and calls `tracing::callsite::rebuild_interest_cache()`.
- `common::capture_logs` and the five direct `tracing::subscriber::set_default` calls use the helper.
- `Docs/DAEMON.md` (section "Integration test binaries") states the rule for new log-capturing suites.

The change touches test setup only. No assertion changed.

## Verification

- `cargo test -p soos-daemon --all-features --test it`: the whole binary ran 10 times in a row, 845 passed every time.
- `cargo clippy -p soos-daemon --all-targets --all-features -- -D warnings` and `cargo fmt --check` are clean.
