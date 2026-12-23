# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `chore/ci-macos-manual`
- **Base (merge-base)**: `99f0eb33`
- **Reviewed-Diff-Fingerprint**: `6a90b8d6c3ff0f1c85bba99031ef9efe060bb0b13faf73f765675307c40c0339`
- **Re-review 2026-12-23**: after the rebase onto `99f0eb33` (#905), the added/removed lines are unchanged; the `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md` hunks still replace only the ADR 2026-12-01 "macOS Port in This Repository" entry and the MAC5 row, clear of the #905 entries.
- **Audited Files**: `.github/workflows/ci.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/466_ci_macos_manual_dispatch.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/MACOS_PORT.md`,
  `tests/invariants/src/portable_crates_contract.rs`

Fingerprint note: a plain `--prepare` in the main checkout also picked up four untracked agent worktrees under
`.claude/worktrees/` as gitlinks (not part of the commit, not in `.gitignore`). The fingerprint above is the one of
the committed tree (the seven files of `git diff --stat <merge-base> HEAD`), computed with `.claude/worktrees/`
excluded; it is the value `--rev HEAD` in the pre-push hook and in CI recomputes.

## 1. Executive Summary
The non-required job `portable-macos` changes its condition from `github.event_name != 'schedule'` to
`github.event_name == 'workflow_dispatch'`, so it no longer runs on pull requests or pushes. No other job,
script or test depends on it running on a pull request: it is not in the `ci-success` `needs:` list, no job
`needs:` it, and `scripts/pr_checks_gate.sh` lists it in `ADVISORY_CHECKS`, where a `skipping` (or missing)
advisory check never blocks. MAC5 is migrated (owner-authorized 2026-12-22) and is not weaker on any other
property. Documentation, ADR amendment, matrix note and walkthrough agree with the YAML. No CRITICAL or MAJOR
finding.

## 2. Test Changes
Mechanical listing (step 3 of the procedure on the frozen patch):
- Test files touched: `tests/invariants/src/portable_crates_contract.rs` only.
- Removed/changed checks: one, `assert!(job.contains("if: github.event_name != 'schedule'"))` in
  `test_mac_macos_job_is_pinned_secret_free_and_non_required` (MAC5).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. Inline `mod tests` changes: none.

Justification: the removed needle pinned the old trigger, which the owner decision of 2026-12-22 (ADR
2026-12-01 amendment, matrix MAC5 note) explicitly replaces. It is replaced by the new condition plus two
added assertions (exactly one `if: github.event_name` line in the job; no `pull_request` anywhere in the job),
so the test still fails on a plausible regression (restoring the old trigger, adding a second job-level
condition, or adding `|| github.event_name == 'pull_request'`). Every other MAC5 assertion (name, image,
timeout, no secrets, no permissions block, no `continue-on-error`, pins, packages, not a `CI Success`
dependency) is untouched. Checked by hand against `ci_job()` (body up to the next `# ----` banner): the job
body contains exactly one `if: github.event_name` (the cache-save step uses `if: github.ref == ...`) and no
`pull_request`, so the migrated test passes on the committed YAML.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Scenario: a pull request run. The job is skipped; GitHub reports it as `skipping`; `pr_checks_gate.sh`
  matches the name literally in `ADVISORY_CHECKS` and only warns. `ci-success` `needs:` (ci.yml line ~904) does
  not include `portable-macos`. PASS.
- Scenario: another invariant pins `if: github.event_name != 'schedule'` on this job. Grep of
  `tests/invariants/src` finds that needle only on `lock-eyes` (CIW7), `systemd-unit` (SUA6) and the distro
  matrix job, never on `portable-macos`. PASS.
- Scenario: the scheduled RustSec run. `workflow_dispatch` excludes `schedule`, as before. PASS.
- Scenario: header comment item 10 and job comment vs YAML. Consistent. PASS.
### PAM Concurrency & Deadlines
No PAM code touched. PASS (not applicable).
### Panic Safety & Fail-Closed
No production code touched. The merge gate stays fail-closed (no change to `pr_checks_gate.sh`). PASS.
### Test Integrity & Anti-Weakening
See section 2. The one removed assertion is an owner-authorized migration with a stronger replacement. PASS.
### Memory, Bounds & Secrets
Not applicable; the job keeps no secrets and the workflow-default read-only token. PASS.
### Supply Chain & Automation
Action pins unchanged; no new `${{ github.event.* }}` interpolation in `run:`; permissions unchanged.
`workflow_dispatch` already exists in `on:`, so `gh workflow run ci.yml --ref <branch>` reaches the job as the
docs say. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** (process, not in the diff) untracked `.claude/worktrees/` in the main checkout is not ignored, so
  `./scripts/candid_subagent.sh` / `--prepare` run on the working tree include the agent worktrees as gitlinks and
  compute a fingerprint that differs from the committed tree. Run the working-tree gate with those worktrees
  removed or locally excluded (e.g. `.git/info/exclude`), or rely on `--rev`, before pushing.
- **[SUGGESTION]** `tests/invariants/src/portable_crates_contract.rs:548` — the new needle is a substring check;
  `if: github.event_name == 'workflow_dispatch' || github.event_name == 'push'` would still pass (the
  `pull_request` assertion only catches the PR variant). An exact-line comparison would close it.
- **[SUGGESTION]** `Docs/CI_CD_AND_SECURITY.md:88` and `:100` still call the macOS job "the only advisory check",
  while `pr_checks_gate.sh` also lists the system ONNX Runtime job (pre-existing wording, not introduced here).

## 5. Final Verdict
**VERDICT: APPROVED**
