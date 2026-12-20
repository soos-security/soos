# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `chore/ci-test-partitions`
- **Base (merge-base)**: `36471323`
- **Reviewed-Diff-Fingerprint**: `5ebed8b70135a685dcc2acfd0a02cfef726a39fac2ba33c4652e5d3d1bd5ee65`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/461_ci_test_partitions.md`, `Docs/CI_CD_AND_SECURITY.md`,
  `scripts/nextest_partition_check.sh`, `tests/invariants/src/ci_wall_time_contract.rs`,
  `tests/invariants/src/lock_eyes_contract.rs`

## 1. Executive Summary

The change splits the CI `test` job into a 3-runner nextest hash-partition matrix, adds a
coverage proof (`scripts/nextest_partition_check.sh`) on partition 1, keeps the doctests and the
single-threaded latency suites on partition 1 only (exactly once per run), moves the lock-eyes
Node suite out of `lint` into its own `lock-eyes` job that is a `CI Success` dependency, and adds
a bounded (3 attempts) retry to two host `apt-get update` calls. No check is removed, skipped,
demoted or moved off pull requests; no timeout is shortened (`test` stays 40 min, `lock-eyes`
keeps the 10 min budget lint gave it, `lint` stays 10 min). The migrated ci.yml-text assertions
(CIW4, LEY16) are at least as strict as before, and new CIW7 tests add negative fixtures for the
coverage script. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/ci_wall_time_contract.rs`,
  `tests/invariants/src/lock_eyes_contract.rs`. No new `#[ignore]`, `should_panic`, tolerance or
  inline `mod tests` change.
- Removed/changed assertions:
  - `lock_eyes_contract.rs` (`test_ley16_ci_runs_node_suite`): the job slice now starts at
    `  lock-eyes:` instead of `  lint:`; the three checks (`scripts/lock_eyes_tests.sh` present,
    `timeout-minutes: 10`, no `npm `) and the global `!ci.contains("setup-node")` are unchanged
    and applied to the job that now runs the suite. Owner-authorised ci.yml-text migration
    (2026-12-19). Not weaker: CIW7 (`test_ciw7_lock_eyes_job_is_separate_and_required`) adds that
    the suite is absent from `lint`, the job has `if: github.event_name != 'schedule'`,
    `persist-credentials: false`, no `needs:`, and is an exact entry of the `CI Success` `needs`
    list, which closes the only new escape (a job outside the gate).
  - `ci_wall_time_contract.rs` `NEXTEST_RUN`: the exact-line equality on the single
    `cargo nextest run` line is kept (`assert_eq!(run_line.trim(), NEXTEST_RUN)`, count == 1);
    the constant gains only `--partition "hash:${PARTITION}/3"`, with every selection flag
    unchanged. Added: matrix exactly `partition: [1, 2, 3]`, `fail-fast: false`, `PARTITION`
    only from the matrix (exactly 2 `${{ matrix.partition }}` occurrences), run step has no
    `if:`, order run < coverage check < doctests < latency, each once-only step carries
    `if: matrix.partition == 1`, no `continue-on-error` in the job. Strictly stronger.
- New tests: `test_ciw7_partition_check_refuses_any_dropped_or_doubled_test` (exact cover passes;
  missing, doubled, foreign and empty-full fixtures exit 1; `N=1` exits 2; script text pins the
  list command, the per-K loop, the jq `filter-match` selector, and forbids `nextest run`,
  `|| true`, `--no-tests`), `test_ciw7_lock_eyes_job_is_separate_and_required`. Both can fail
  against plausible wrong implementations (e.g. a compare that only checks counts, or a job
  dropped from `CI Success`).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: can the partitioning silently drop a test? nextest hash partitioning is a
  deterministic function of binary id and test name; all runners build the same commit with the
  same flags and the same pinned nextest (0.9.151). `scripts/nextest_partition_check.sh` lists the
  full selection (same flags as the run line) and each `hash:K/N`, keeps only
  `filter-match.status == "matches"` (so ignored tests are excluded on both sides, matching the
  run), and fails unless the parts are pairwise disjoint (`uniq -d`), have no line outside the
  full set (`comm -13`), miss none (`comm -23`), and the line counts agree. A schema change that
  yields no matches empties the full list, which is refused (exit 1): fail-closed. PASS.
- Scenario: `set -euo pipefail` pitfalls. `list_selected > file` is a plain command, so a
  `cargo nextest list` or `jq` failure propagates through `pipefail` and `errexit`. `compare` is a
  subshell function; its `return 1` becomes the command status and `errexit` exits the script.
  `sed -n 1,5p` reads its full input, so no SIGPIPE on the `uniq`/`comm` pipelines. A part file
  without a trailing newline would under-count or merge lines, which fails (never passes). Test
  names cannot contain spaces or newlines. PASS.
- Scenario: a partition runner that fails or is cancelled. `fail-fast: false`; the aggregated
  `needs.test.result` is `success` only when all three matrix legs succeed, and `CI Success`
  rejects any non-`success` result (`ci.yml:901` and its loop). PASS.
- Scenario: doctests/latency suites lost. They run on partition 1 only, which always exists
  (matrix pinned by CIW4); the commands are unchanged and still appear exactly once. PASS.
- Scenario: serial overrides. `.config/nextest.toml` is unchanged; `threads-required =
  "num-test-threads"` is evaluated per nextest process, so `bench_tests`, `shutdown_tests` and
  `denial_timing_oracle_tests` still run alone on whichever runner their partition lands; other
  partitions are on separate machines and cannot load them. PASS.
- Scenario: job renamed breaks a gate. The `test` display name now includes `K/3`; no script or
  contract references the old name (`grep` finds only `ci.yml`), and the merge gate is
  `CI Success`. PASS.
- Scenario: apt retry masks a failure. The loop exits 1 after the third failed attempt; `&& break`
  in a list is not subject to `errexit`; the install line runs once. Timeouts unchanged. PASS.

### PAM Concurrency & Deadlines
- No change to `crates/pam` or any runtime code. N/A — PASS.

### Panic Safety & Fail-Closed
- No production Rust changed. The coverage script fails closed on every error path (missing jq
  exit 2, cargo/jq failure, empty selection, mismatch). PASS.

### Test Integrity & Anti-Weakening
- See section 2: both migrated tests keep every prior assertion on the job that now carries the
  behaviour, and each gains stricter companions. No test deleted, ignored or loosened. PASS.

### Memory, Bounds & Secrets
- Script uses a `mktemp -d` scratch directory removed by an `EXIT` trap; `N` bounded to 2..16;
  no secret, token or credential handled. PASS.

### Supply Chain & Automation
- Scenario: workflow injection. The matrix value is a static integer reaching the shell only via
  `env: PARTITION` (asserted: exactly 2 occurrences, job name and env). No `github.event.*` in
  `run:`. PASS.
- Pins: the new job reuses the full-SHA `actions/checkout` pin with `persist-credentials: false`;
  no new action, no new permission, workflow token unchanged. `jq` is a runner tool, no download.
  Cache writes remain guarded by `refs/heads/main` (rust-cache `save-if`, `actions/cache/save`).
  PASS.

### English-Only Policy
- Code, comments, docs, ADR, matrix and walkthrough are in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `.github/workflows/ci.yml:262` — on `main`, the three matrix legs compute the
  same `Swatinem/rust-cache` key and race to save it; only the first succeeds and the others log a
  harmless "unable to reserve cache" warning. No correctness impact; consider noting it in the
  walkthrough if the warning appears.
- **[SUGGESTION]** `.github/workflows/ci.yml:333` — the coverage proof is skipped when partition
  1's own run step fails (implicit `success()`); the job is red in that case anyway, so nothing is
  masked, but the proof is only observable on green runs.
- **[SUGGESTION]** `.github/workflows/ci.yml:262` — the matrix and the new `lock-eyes` job add
  three concurrent job slots per PR run against the account's concurrent-job limit (concern
  recorded in ADR "CI Wall Time" item (1)); worth measuring on the first PR runs.

## 5. Final Verdict

**VERDICT: APPROVED**
