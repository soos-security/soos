# Walkthrough 386: CI Wall Time, Part 1: System ONNX Runtime Job Off Pull Requests

## Context

GitHub #789 measured CI on 2026-12-12:

- A pull request reached `CI Success` in 7.4–13.6 min.
- The PR's run ended only after 13.8–15.8 min, because the advisory `system-onnxruntime` job takes 13.5–15.3 min.
- `scripts/pr_loop.sh` watches every check with `gh pr checks --watch --fail-fast`, so every PR loop waited for that advisory job, although the job never blocked a merge.
- A push to `main` took 25–31 min, bounded by the Fedora deployment, which compiles the release workspace three times.

The architect spec `AI/architect_spec_ci_wall_time.md` holds the following:

- the job-by-job critical path;
- the ranked candidate changes, and the candidates rejected with their reasons;
- the PR split;
- the security constraints;
- the measurement commands;
- the list of every invariant that parses `ci.yml`.

The owner decided as follows (2026-12-12):

- keep the job name (Q1);
- defer nextest in CI (Q2);
- defer the extra caches (Q3).

## Change

- `.github/workflows/ci.yml`: the `system-onnxruntime` job now has `if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'`. The job, and the release dry run it carries, now run on push to `main` and on manual dispatch only.
- `ci-success-main` is unchanged, so the job stays required on `main`.
- Its name stays in `ADVISORY_CHECKS` of `scripts/pr_checks_gate.sh`, where a skipped check never blocks. `pr_checks_gate.sh` and `pr_loop.sh` are unchanged.
- The `ci.yml` header and the job banners describe the new trigger and the dispatch command `gh workflow run ci.yml --ref <branch>`.
- `Docs/CI_CD_AND_SECURITY.md` is updated in two places:
  - "System ONNX Runtime Job": the trigger, the reason, and how to get the signal before merging.
  - "Performance Design": the cache-write rule and the wall-time note.
- `AI/DECISIONS.md` gains the ADR "CI Wall Time":
  - Item 1 is accepted. It amends item 6 of "Distribution Builds: System ONNX Runtime" and item 4 of "Release Dry Run Publishes Nothing".
  - Item 2 is left to the Fedora single-build PR.
  - Items 3–5 are deferred.
  - It also lists the rejected candidates.
- `AI/VERIFICATION_MATRIX.md`: the SORT-S5 row is updated, and a new component `ci-wall-time` holds rows CIW1, CIW-S1 and CIW-S2.

## Contracts

- **SORT-S5** (`system_onnxruntime_contract::test_sort_s5_ci_job_runs_offline_arch_harness`) is a Planned Contract Migration recorded in the ADR. The trigger needle `if: github.event_name != 'schedule'` becomes `if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'`, and a new assertion requires that the job body never mention `pull_request`. Every other assertion is unchanged.
- The new module `tests/invariants/src/ci_wall_time_contract.rs` holds three contracts:
  - **CIW1** checks the trigger, that the release dry run stays in the job, the `ci-success-main` dependency, the absence from `CI Success`, and the header, documentation and ADR statements.
  - **CIW-S1** checks every workflow. Every `actions/cache/save` step needs a main-only `if:`. Every `cache-to:` must be `${{ github.ref == 'refs/heads/main' && '…' || '' }}`. Every `Swatinem/rust-cache` step needs `save-if: ${{ github.ref == 'refs/heads/main' }}`. `actions/cache@` must not appear. A self-test checks that the step scanner never borrows a guard from a neighbouring step.
  - **CIW-S2** checks that no runtime token, cache or results URL, OIDC request variable, `GITHUB_TOKEN`, `GH_TOKEN`, `github.token`, `secrets.` or `SCCACHE_GHA` appears in `ci.yml` or in the Docker and distribution harnesses.

The TDD order was: contracts first (red: SORT-S5 and CIW1 failed, while CIW-S1 and CIW-S2 already held on `main`), then the workflow, the documentation and the ADR (green).

## Expected Effect

A PR run now ends with `CI Success`, which cuts 3–5 min from every PR loop. Each PR run has one fewer job and frees 13–15 runner-minutes, which eases the concurrent-job limit. `main` keeps the same coverage. Before/after numbers on three runs each are measured with the commands of spec section 5.2, after the merge.
