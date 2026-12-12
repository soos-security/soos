# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/ci-wall-time`
- **Base (merge-base)**: `585a0430`
- **Reviewed-Diff-Fingerprint**: `3caa8d7c8a805bbc7ffc91a32fb5646bd11f00b17aa77a5855510bdfe40b3437`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_ci_wall_time.md`, `AI/walkthroughs/386_ci_wall_time_system_onnxruntime_off_prs.md`,
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/RELEASING.md`, `tests/invariants/src/ci_wall_time_contract.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`

## 1. Executive Summary

This is a re-review after fixup `7aec894e`. The previous review (fingerprint `50fc3095…`) approved
the change with three MINOR findings and one SUGGESTION. This review covers the delta in full and
re-checks the rest of the diff against it.

The core change is unchanged. The `system-onnxruntime` job (and the release dry run it carries)
runs on push to `main` and on `workflow_dispatch` only. `CI Success` never depended on it.
`ci-success-main` (`if: always() && (push || workflow_dispatch)`, `needs: [ci-success,
system-onnxruntime]`, fails on any result other than `success`) runs on the same events as the
job, so `main` stays gated and no required check disappears.

All four earlier findings are fixed, and none of the fixes introduces a new problem.

## 2. Test Changes

- Test files touched: `tests/invariants/src/ci_wall_time_contract.rs` (new; the fixup tightens
  it further), `tests/invariants/src/lib.rs` (module registration), and
  `tests/invariants/src/system_onnxruntime_contract.rs`.
- Removed or changed checks:
  - SORT-S5's text check for `"if: github.event_name != 'schedule'"` is replaced by the exact
    push/dispatch condition, plus a new check that the job never mentions `pull_request`. This is
    the Planned Contract Migration recorded in the ADR "CI Wall Time" item 1 (GitHub #789). It is
    stricter than before, and every other SORT-S5 check is byte-identical.
  - Inside the new module, the fixup replaces the CIW-S1 save-step guard, which was a plain
    `contains`, with `is_main_only_condition`. The new guard is strictly narrower.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. Inline `mod tests` changes:
  none.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Earlier finding 1 (`Docs/RELEASING.md`)**: fixed. The page now says push to `main` and manual
  dispatch only (GitHub #789), required on `main`, and gives the `gh workflow run ci.yml --ref
  <branch>` command. CIW1 now requires those three phrases and refuses "advisory on pull
  requests", both on one line and split across two. → PASS
- **Earlier finding 2 (header note)**: fixed. The note now sits after item 10, so the numbered
  job list is contiguous again. → PASS
- **Earlier finding 3 (CIW-S1 guard)**: fixed. The `if:` value, with any `${{ }}` stripped, must
  contain no `||` and no `always()`, and one of its `&&` terms must equal the main guard exactly.
  The new self-test rejects the widening forms (`always() || …`, `… || pull_request`), negation,
  a near-miss ref (`main-old`), a guardless condition, and a guard that appears in a `run:` line.
  The full CIW-S1 scan still passes on today's workflows, with the floor of at least 5 writers
  intact. Rejecting `always() && guard` and parenthesised terms makes the check stricter, never
  looser. → PASS
- **Earlier finding 4 (long banner line)**: fixed. The `ci-success-main` banner is rewrapped, and
  the change is comment-only. → PASS
- **Gate scripts**: unchanged. The job name is still in `ADVISORY_CHECKS`, so a skipped or absent
  check never blocks `pr_checks_gate.sh` or `pr_loop.sh`. → PASS

### PAM Concurrency & Deadlines
No PAM or runtime code is touched. → N/A, PASS

### Panic Safety & Fail-Closed
There is no production code. The aggregates still fail closed. → PASS

### Test Integrity & Anti-Weakening
All tests still pass under `cargo test --locked -p soos-invariants --all-features`:

| Filter | Tests passed |
|---|---|
| `ci_wall_time` | 5 |
| `system_onnxruntime_contract` | 15 |
| `release_dry_run_contract` | 12 |

→ PASS

### Memory, Bounds & Secrets
No secrets or tokens are added, and CIW-S2 is unchanged. → PASS

### Supply Chain & Automation
- No new action, no pin change, and the `permissions` block is unchanged.
- One trade-off remains: a break of the system build or the release dry run now shows up only on
  `main`. The ADR and the Docs document it, along with the dispatch path. → PASS

### English-Only Policy
All added text is in English. → PASS

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `Docs/RELEASING.md:53`: the reflowed paragraph leaves one line longer than the
  surrounding wrap width. The file already has other long lines, so this is cosmetic only.

No CRITICAL, MAJOR or MINOR findings.

## 5. Final Verdict

**VERDICT: APPROVED**
