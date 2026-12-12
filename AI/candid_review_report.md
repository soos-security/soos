# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/ci-nextest`
- **Base (merge-base)**: `95b6cbcc` (origin/main after #793)
- **Reviewed-Diff-Fingerprint**: `4e79e5b9fc8c3d2e1f2a682c53623eb9d6e9c67af3384aa7cbf88b7523c45d47`
- **Audited Files**: `.config/nextest.toml`, `.github/workflows/ci.yml`, `AGENTS.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/388_ci_nextest_test_phase.md`,
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/DEVELOPMENT_WORKFLOW.md`,
  `tests/invariants/src/build_perf_contract.rs`, `tests/invariants/src/ci_wall_time_contract.rs`

## 1. Executive Summary

The diff replaces the serial `cargo test` run step of the CI `test` job with
`cargo nextest run --locked --workspace --all-targets --all-features`. nextest is installed through
the SHA-pinned `taiki-e/install-action` (v2.90.12) at `cargo-nextest@0.9.151`, with
`fallback: none`. The `--no-run` build step and the single-threaded latency step stay, and a
`cargo test --doc` step is added. Both install-action steps (nextest and cargo-deny) set
`fallback: none`. The diff also repairs the denial-timing override of `.config/nextest.toml`, adds
contract CIW4, and updates the ADRs, docs, `AGENTS.md`, the matrix and walkthrough 388.

This is the third review. The branch was rebased onto `95b6cbcc` (#793: ubuntu caches, CIW3 and
CIW5) with a union conflict resolution. The first review's findings were resolved by the fixup,
which this rebase keeps (now `65513b84`). I checked the rebase for damage and found none
(section 3, Rebase Integrity). No open finding remains.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `.config/nextest.toml` (runner configuration), `tests/invariants/src/build_perf_contract.rs`,
  `tests/invariants/src/ci_wall_time_contract.rs`, the walkthrough (path match only).
- Removed lines in `ci_wall_time_contract.rs`: none (pure addition). Removed or changed assertion
  lines elsewhere: none in Rust code; only ADR prose lines in `AI/DECISIONS.md` are amended.
- New escape hatches (`#[ignore]`, `should_panic`, `tolerance`, `epsilon`): none. Inline
  `mod tests` changes: none.
- One changed expectation value: BP4's `alone` string goes from
  `package(soos-daemon) and binary(denial_timing_oracle_tests)` to
  `package(soos-daemon) and binary(it) and test(/^denial_timing_oracle_tests::/)`.
  #780 moved the suite into the consolidated `tests/it` binary, so the old `binary()` matched
  nothing and nextest rejected the whole file. The new filter matches exactly the one test of that
  suite (`soos-daemon::it` / `denial_timing_oracle_tests::test_vpad01_spoof_and_non_match_denials_are_latency_indistinguishable`),
  still with `threads-required = "num-test-threads"`. It is the minimal change, and it weakens nothing.
- New tests: `test_ciw4_ci_test_phase_runs_pinned_nextest_without_losing_a_test` (including the
  `fallback: none` check on every install-action step of `ci.yml`) and
  `test_ciw4_nextest_version_pin_is_exact`.

## 3. Deep Reasoning Audit

### Rebase Integrity
- **No lost or duplicated test**: the `#[test]` functions of `ci_wall_time_contract.rs` are the
  11 of `origin/main` (CIW1, CIW3, CIW5, CIW-S1, CIW-S2 and their helpers' tests) plus exactly the
  two CIW4 tests, 13 in total, with no duplicate name. The helper `at` of #793 is kept unchanged and
  still used by CIW3/CIW5; the CIW4 helper is `test_job_at`, so the names do not collide.
- **Full invariants crate on the rebased head**: `cargo test --locked -p soos-invariants --all-features`
  gives 1,328 passed, 0 failed. This covers CIW1, CIW3, CIW4, CIW5, CIW-S1, CIW-S2, BP4, AFC4 and
  every other contract that reads `ci.yml` or the docs.
- **Single ADR**: `AI/DECISIONS.md` has exactly one `[2026-12-12] CI Wall Time` entry. Its header
  lists matrix CIW1, CIW3, CIW4, CIW5, CIW-S1, CIW-S2 and walkthroughs 386, 388 and 389, and item
  (4) is Accepted with the nextest text. ADR 2026-12-02 item (4) points at the amendment.
- **No duplicate matrix ID**: CIW1, CIW3, CIW4, CIW5, CIW-S1 and CIW-S2 each appear once.
- **`ci.yml`**: both `taiki-e/install-action@43dc658e…` steps (cargo-nextest and cargo-deny) set
  `fallback: none`. The only `ci.yml` hunks of this branch are the header lines, the `test` job steps
  and the cargo-deny `fallback` line; the #793 `package-deploy` cache steps are untouched.
- **Docs**: the `Docs/CI_CD_AND_SECURITY.md` union keeps the #793 sentence about caching the
  `package-deploy` image layers and release target. It drops the stale "nextest in `test` is
  deferred", and adds the nextest paragraph.
- Walkthroughs 386–389 are numbered once each.

### Logic & Architecture
- **Every test still runs**: verified on the pre-rebase head, where `cargo nextest list` and
  `cargo test -- --list` both listed 6,351 tests with identical name sets. The rebase brings in
  #793, which adds only invariant tests in an existing binary, and nextest and `cargo test` select
  the same tests in a binary. → PASS.
- Doctests are added (`--all-targets` never ran them). The latency suites are unchanged and still
  gated by `SOOS_LATENCY_BENCH=1`. The build step and the AFC4 order are kept. No `harness = false`
  target exists. → PASS.
- **CI Success**: the `ci-success` `needs:` list is not touched by this branch; `test` stays a
  dependency, and CIW4 asserts it. → PASS.

### PAM Concurrency & Deadlines
Not touched (CI and docs only). → PASS.

### Panic Safety & Fail-Closed
No production code. CI still fails closed: there are no retries and no `default-filter`, the run
line is pinned exactly by CIW4, and nextest fails the step on any failing test. → PASS.

### Test Integrity & Anti-Weakening
The serial group still covers `bench_tests` and `shutdown_tests` with
`threads-required = "num-test-threads"`, and the denial-timing override matches its suite. CIW4
fails on a retry flag, a profile, a filter, an inexact version, a `curl | sh`, a missing doctest
step, a wrong step order, or an install-action step without `fallback: none`. → PASS.

### Memory, Bounds & Secrets
No runtime code. No token or secret is added (CIW-S2 holds). With `fallback: none`, the action
no longer passes `github.token` to its environment, which it only does for a `cargo-binstall`
fallback. → PASS.

### Supply Chain & Automation
Full-SHA pin. At that commit, the manifest lists `cargo-nextest` `0.9.151` with a SHA-256 for
`x86_64_linux_gnu`. The action's `checksum` input defaults to `true`, and `action.yml` accepts
`fallback: none`. No unpinned download. Permissions and cache writes are unchanged (CIW-S1 holds). → PASS.

### English-Only Policy
Every added line is English. → PASS.

## 4. Detailed Findings & Action Items

Findings of the first review remain resolved after the rebase:

- **[MINOR, RESOLVED]** Walkthrough 388 now states that the denial-timing filter of
  `.config/nextest.toml` changes too.
- **[MINOR, RESOLVED]** Walkthrough 388's process-per-test risk is stated the right way round.
- **[SUGGESTION, RESOLVED]** `fallback: none` is on both install-action steps and pinned by CIW4.

No new finding, and no rebase damage.

## 5. Final Verdict

**VERDICT: APPROVED**
