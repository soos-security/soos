# Walkthrough 461: Partitioned CI Test Phase and a Separate Lock-Eyes Job

## 1. Goal
Shorten pull-request CI without weakening it (owner rulings of 2026-12-19: no check removed or
moved off pull requests, no test skipped or demoted, no timeout shortened). Baseline, PR run
50524841823: `CI Success` after ~11.5 minutes. Two parallel critical paths:
- `test` 11.1 min = cache 18 s + `--no-run` build 166 s + `cargo nextest run` 440 s (7,989 tests,
  ~1,700 CPU-s on 4 vCPUs: CPU-bound) + doctests 5 s + latency 17 s;
- `lint` 1.8 min (the lock-eyes Node suite 78 s of it) → `package-deploy` 9.3 min.

## 2. What changed
- `.github/workflows/ci.yml`
  - `test`: matrix `partition: [1, 2, 3]`, `fail-fast: false`. Each runner does the same setup and
    build as before, then `cargo nextest run ... --partition "hash:${PARTITION}/3"`. Partition 1 then
    runs `./scripts/nextest_partition_check.sh 3`, the doctests and the latency suites, alone on
    its runner, as before.
  - `lock-eyes`: new job holding `./scripts/lock_eyes_tests.sh`, removed from `lint`; added to
    `CI Success` `needs` (appended, so the `needs: [lint, clippy` prefix other contracts read stays).
  - `clippy` (i686 step) and `desktop-metadata`: `apt-get update` retried at most 3 times, 15 s
    apart; the install line is unchanged and runs once.
  - Header comment updated.
- `scripts/nextest_partition_check.sh` (new): lists the full selection and each `hash:K/N` with
  `cargo nextest list --locked --workspace --all-targets --all-features --message-format json`,
  keeps `filter-match.status == "matches"`, and fails unless the partitions are pairwise disjoint
  and their union is exactly the full selection. `--compare` mode works on prepared lists for the
  invariant test. The JSON schema was checked with cargo-nextest 0.9.136 on `soos-intent`
  (32 tests = 14 + 18 for `hash:1/2` and `hash:2/2`).
- Invariants: CIW4 migrated (below), CIW7 added (script fixture cases, lock-eyes job), LEY16
  migrated (below).
- Docs: `Docs/CI_CD_AND_SECURITY.md` (job table, wall-time paragraph), ADR "CI Wall Time"
  amendment "Partitioned Test Phase", matrix CIW7 and LEY16 wording.

## 3. Migrated assertions (owner authorisation of 2026-12-19, ci.yml-text tests only)
| Test | Old | New | Why not weaker |
|---|---|---|---|
| CIW4 `NEXTEST_RUN` | the single run line is exactly `cargo nextest run --locked --workspace --all-targets --all-features` | exactly that line plus ` --partition "hash:${PARTITION}/3"`; still the only `cargo nextest run` in the job | same selection flags; new CIW4 checks: matrix exactly `[1, 2, 3]`, `fail-fast: false`, `PARTITION` only from the matrix, the run step has no `if:`, the partition check step runs between the run and the doctests, no `continue-on-error`; CIW7 proves the check script refuses a dropped, doubled or foreign test |
| CIW4 order | run < doctests < latency | run < partition check < doctests < latency, each once-only step `if: matrix.partition == 1` | doctests and latency lines still appear exactly once and still run (partition 1 always exists, asserted) |
| LEY16 | the `lint` job contains `scripts/lock_eyes_tests.sh`, `timeout-minutes: 10`, no `npm ` | the `lock-eyes` job contains them; no `setup-node` anywhere (unchanged) | same checks on the job that runs the suite; CIW7 adds that `lock-eyes` is a `CI Success` dependency with no `needs:` and is absent from `lint` |

Every other test is untouched. BP4 still derives the serial group from the two unchanged
`--test-threads=1` lines.

## 4. Expected effect (estimates; to be replaced by the PR run)
- `test` per runner: ~0.3 + 2.8 (build) + ~2.5 (440 s / 3 plus process start) ≈ 5.6 min;
  partition 1 adds list check (~0.5 min), doctests and latency (~0.4 min) ≈ 6.5 min.
- `lint` ≈ 0.5 min, so `package-deploy` ends ≈ 0.5 + 9.3 ≈ 9.8 min: the new critical path.
- PR `CI Success`: ~11.5 → ~10 min. The 5–6 min target needs `package-deploy` faster, which only
  a larger runner or caching workspace release outputs (forbidden by GitHub #244) would give:
  owner decision.

## 5. Not done
- `cargo nextest archive` hand-off: invariant tests run `cargo` and read the checkout, so each
  runner needs the toolchain and the checkout anyway; rebuilding from the warm cache keeps the
  environment identical and avoids a multi-GB artifact.
- Shared release build for `package-deploy`, `systemd-unit`, `push-sender-unit`: each harness
  tests its own build path; only `package-deploy` is on the critical path.
- Docker-internal `apt-get` retries: they would change `Dockerfile.ubuntu` (cold target cache once)
  and no recent failed run showed an apt error; left for a separate change.
- Path filters: still unsafe (the invariants read `Docs/` and `AI/`).
