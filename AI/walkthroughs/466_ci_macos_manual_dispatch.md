# Walkthrough 466 — macOS Portable Job on Manual Dispatch

## Context
The non-required job "Portable crates (macOS, non-required)" (`portable-macos`) ran on every pull
request and push. macOS runners are scarce, so the check often sat queued long after `CI Success`;
it was never a merge dependency and nobody read it while the macOS port is on hold (GitHub #873).

## Owner decision (2026-12-22)
Run the job on manual dispatch only, keep it otherwise identical, and restore the old trigger when
the port resumes.

## Change
- `.github/workflows/ci.yml`: `if: github.event_name != 'schedule'` becomes
  `if: github.event_name == 'workflow_dispatch'`; header and job comments say why.
- `tests/invariants/src/portable_crates_contract.rs` (MAC5, owner-authorized migration): the old
  needle is replaced by the dispatch-only condition, plus two new assertions: exactly one
  `if: github.event_name` line in the job, and no `pull_request` in it. Every other MAC5 assertion
  (name, image, timeout, pins, no secret, no permissions block, no `continue-on-error`, not a
  `CI Success` dependency, advisory gate) is unchanged.
- Docs: `Docs/CI_CD_AND_SECURITY.md` job table, `Docs/MACOS_PORT.md` §5.2, ADR 2026-12-01
  "macOS Port in This Repository" amendment, matrix MAC5 note.

## Running it
`gh workflow run ci.yml --ref <branch>` runs the job (with the other dispatch jobs) on any branch.

## Verification
`cargo nextest run --locked -p soos-invariants -E 'test(/portable_crates_contract/)'`.
