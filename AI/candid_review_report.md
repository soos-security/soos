# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `chore/maintainer-autonomy-refs`
- **Base (merge-base)**: `03e0d7c8` (merge of `origin/main` at `aadbf9dd` staged, not committed)
- **Reviewed-Diff-Fingerprint**: `f2e1a4266f20dac3a5866a6a50465456dcf808b0eada0ec6cd6dba4a5911ca59`
- **Audited Files**: `.agents/skills/dev-workflow/SKILL.md`, `.agents/skills/traceability-agent/SKILL.md`, `AGENTS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/491_maintainer_agents_and_issue_reference.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `save.sh`, `scripts/pr_loop.sh`, `scripts/sync_issue.py`, `tests/invariants/src/sync_issue_contract.rs`
- **In the patch but identical to `origin/main`**: `AI/DECISIONS.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/483_setup_slats_and_padlock.md`, `AI/walkthroughs/493_install_rollback_dir_modes.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `scripts/install.sh`, `scripts/setup_logo.awk` (deleted), `scripts/setup_slats.awk`, `setup.sh`, `tests/invariants/src/lockscreen_installer_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

Third review. The change limits the autonomous merge loop to maintainers' agents and replaces an unconditional `Closes #N` in two release scripts with a reference computed by `scripts/sync_issue.py`. Both findings of the second review (fingerprint `0d797e59…`) are fixed. The merge of `origin/main` adds nothing unrelated and drops nothing. No open finding.

**Scope.** While the merge is not committed, the frozen patch also contains pull requests #998 and #1006, which are already on `main`. Those files were compared with `origin/main` and are identical; their content was not reviewed again here. The change relative to `origin/main` (10 files) was read in full.

**This fingerprint expires when the merge is committed.** The merge-base then becomes `aadbf9dd` and the patch shrinks to the 10 files. Its expected SHA-256 is `c8f5c99abde2d12e8a288f05bc0e83e5a06fce5b6efd95ea253d216a34281e37`. The report must be bound again to the committed state before the push.

Not done by the reviewer: the full `soos-invariants` suite, clippy, `cargo fmt --check` and `cargo deny` on the merged tree; `shellcheck` (not installed). Only the `sync_issue` test filter was run: 15 passed. `save.sh` and `scripts/pr_loop.sh` were never run for real.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- This change: `tests/invariants/src/sync_issue_contract.rs`, 82 lines added, none removed (one helper, two tests).
- From `main`, unchanged by this branch: `lockscreen_installer_contract.rs`, `setup_contract.rs`, `setup_screen_contract.rs`, `setup_user_phase_contract.rs`. All 12 removed check lines in the patch come from `setup_screen_contract.rs`, which equals `origin/main`.
- New escape hatches in this change: none. Inline test modules: none.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Merge: of the files `main` changed since `03e0d7c8`, only `AI/VERIFICATION_MATRIX.md` and this report differ from `origin/main`. The matrix differs by the added SIT6 row alone; no line of `main` is missing: PASS.
- Merge: of the files this branch had changed, only the matrix, `scripts/sync_issue.py` and `sync_issue_contract.rs` differ from the branch commit. The last two differ by the docstring and the keyword list: PASS.
- No conflict marker, unmerged entry, file mode change or unexpected file: PASS.
- Real backlog after the merge, 55 registered branches: 52 `Closes`, 3 without a GitHub issue, 0 `Refs`: PASS.
- Docstring and matrix row SIT6 now name the supported form, a `-`, `*` or `+` bullet checkbox. An open box in each of the three gives `Refs`; a numbered-list box still gives `Closes`, which the text no longer denies: PASS (second-review finding 1 fixed).

### PAM Concurrency & Deadlines

- No file under `crates/` changes: PASS.

### Panic Safety & Fail-Closed

- No production Rust changes. A failed lookup gives an empty reference and a visible warning: PASS.

### Test Integrity & Anti-Weakening

- The keyword list now holds all nine GitHub closing keywords, and both scripts pass it: PASS (second-review suggestion 2 fixed).
- The rule and its fixtures are unchanged since the second review, where five wrong versions of the rule each broke an assertion: PASS.

### Memory, Bounds & Secrets

- The new mode reads one local file and makes no network call: PASS.

### Supply Chain & Automation

- `save.sh` and `scripts/pr_loop.sh` have the same blob ids as in the first review, whose fragment runs with a fake `gh` still apply (reference printed, empty, failing script, missing script). `bash -n` on both: PASS.
- No workflow, dependency or permission change: PASS.

### English-Only Policy

- All text added by this change is English: PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**
