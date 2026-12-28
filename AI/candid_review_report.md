# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/soos-cli-setup-style`
- **Base (merge-base)**: `565c788d` (the merge of `origin/main` `0f5cf1a7` is prepared, not committed)
- **Reviewed-Diff-Fingerprint**: `2ec8476e76aeecb4619e33b75aee4452790687320876a3a24007eb5228f1e317`
- **Fingerprint of the same tree once the merge is committed** (base `0f5cf1a7`): `2ec8476e76aeecb4619e33b75aee4452790687320876a3a24007eb5228f1e317`
- **Audited Files**: own files of the branch: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_soos_cli_setup_style.md`, `AI/walkthroughs/511_soos_cli_setup_style.md`, `Docs/SOOS_CLI_CRATE.md`, `crates/cli/src/{elevate,input,lib,menu,padlock,privilege,report,slats,style,terminal,ui}.rs`, `crates/cli/tests/it/{elevate,input,menu,report,screen,terminal}_tests.rs`, `crates/cli/tests/it/main.rs`, `tests/invariants/src/soos_cli_contract.rs`; the files that come from `origin/main` were compared with it, not reviewed again

## 1. Executive Summary

Fourth review, of the merge of `origin/main` and the corrections of the last two minor findings. No finding is open.

- **No production code changed**: `crates/cli/src` is identical to commit `eb829f1e`, whose code was approved in the third review
  (fingerprint `d8bac5b5…`). Since that commit, the branch itself changes only `terminal_tests.rs`, `Docs/SOOS_CLI_CRATE.md`,
  the two registers, and the number of the walkthrough.
- **Nothing of `origin/main` is lost**: of the 68 files that its two commits (#923, #1050) change, 65 are identical to it. The other three are
  the two registers and this report. In the registers, every line of `origin/main` is present, except the rows SCL4, SCL11 and SCL15, which
  this branch rewrites on purpose. The lines of the branch that are missing are rows that #923 rewrote, and rows with the new walkthrough number.
- No conflict marker is left, and walkthrough 510 is the one of `origin/main`.

Run by the reviewer on this tree: `cargo test --locked -p soos-cli` (66 passed, three times), all of `soos-invariants` (1849 passed),
clippy with `-D warnings` on `soos-cli`, `cargo fmt --all -- --check`. Not run: the full workspace gate, the real `sudo` and a real
enrolment (SCM12, pending for the owner).

## 2. Test Changes

- `crates/cli/tests/it/terminal_tests.rs`: two new tests, `test_scm11_a_signal_during_a_run_ends_both` and
  `test_scm11_a_closed_terminal_ends_the_menu` (exit 129 on the menu and during a run, where a panic would give 101). In
  `test_scm11_a_signal_at_the_result_ends_the_menu` the `kill` moved to a helper with the same assertion; nothing is weaker.
- `tests/invariants/src/soos_cli_contract.rs`, SCL11: unchanged since the first review; relaxed by item (3) of ADR 2026-12-28 (owner decision),
  every other ban still applies.
- `AI/VERIFICATION_MATRIX.md`: SCL4 and SCL15 as reviewed before; SCM11 names the two new cases.
- The removed and changed assertions of the frozen patch in `crates/remote`, `tests/browser` and the `remote_*` contracts are those of `origin/main`,
  byte for byte, and were merged there.

## 3. Deep Reasoning Audit

### Logic & Architecture

PASS. Production code unchanged since the third review.

### PAM Concurrency & Deadlines

No PAM code is touched by the branch. PASS.

### Panic Safety & Fail-Closed

PASS. The hang-up without a panic is now a test.

### Test Integrity & Anti-Weakening

PASS. The two last minor findings are corrected: the limit of Ctrl-Z during the setup wizard is in `Docs/SOOS_CLI_CRATE.md` section 3.1,
and SIGTERM during a run and a closed terminal have a test. Ctrl-Z has none, which is accepted.

### Memory, Bounds & Secrets

PASS. Unchanged.

### Supply Chain & Automation

The branch changes no dependency, workflow or script. PASS.

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

None. Two notes for the commit, not defects of the change:

- `AI/VERIFICATION_MATRIX.md`, `Docs/SOOS_CLI_CRATE.md` and `terminal_tests.rs` have changes that are not staged. They belong to the reviewed tree
  and must be in the commit.
- Committing the merge moves the merge-base to `0f5cf1a7`, so the gate will then expect the second fingerprint of the header for this same
  tree. The reviewer computed it with the options of `scripts/candid_subagent.sh` and reviewed that diff too: it is the branch
  against `origin/main`.

## 5. Final Verdict

**VERDICT: APPROVED**
