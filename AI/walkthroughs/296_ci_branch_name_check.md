# Walkthrough 296 — Branch-prefix policy enforced in CI

- **Date**: 2026-12-09
- **Issue**: GitHub #715 (GitHub-only chore issue, no backlog id) — **Branch**: `chore/ci-branch-name-check`
- **Matrix criteria**: BRN1, BRN2, BRN3, BRN4, BRN5

The branch is not registered in `BRANCH_TO_ISSUE` of `scripts/sync_issue.py` (no backlog id); the commit says
`Closes #715`.

## 1. Context & Objectives

`AGENTS.md` allows only `feat/`, `fix/`, `test/` and `chore/` topic branches, but nothing checked the head branch
of a pull request: `scripts/sync_issue.py --check` validates only its own `BRANCH_TO_ISSUE` map, `save.sh` only
blocks commits on `main`, and `pr-title.yml` checks only the title. An audit of all 246 pull requests found two
new violations that were merged: #673 from `ci/actions-bump` and #687 from a fork's `main`. Dependabot branches
(`dependabot/...`) had no written exemption.

## 2. Design (condensed phases 1 to 4, CI-only change)

- `scripts/check_branch_name.sh BRANCH [--author LOGIN] [--cross-repo true|false]` holds the rule. Exit 0
  allowed, 1 rejected (with the allowed prefixes and a rename hint), 2 usage error. The name is printed with
  `printf %q`, so a crafted name cannot forge terminal output.
- Allowed: an allowed prefix plus `^[a-z0-9][a-z0-9._-]*$`, at most 100 characters in total. Checked against all
  246 historical head branches: only the 5 frozen legacy branches, `ci/actions-bump` and `main` fail.
- Dependabot exemption: `dependabot/` passes only when the pull request author is `dependabot[bot]` and the head
  repository is this repository. It is decided from the pull request author, not from the run actor.
- The check is a new step of the existing `PR Title (Conventional Commits)` job, so the required check name does
  not change and no repository setting is needed. The head ref, author and head repository reach the shell only
  through `env:`. The sparse checkout switches to non-cone mode to add the single script file.
- `save.sh` (after the `main` guard) and `scripts/pr_loop.sh` run the same script, so the local and CI rules
  cannot drift. BRN4 keeps the prefix list equal to `ALLOWED_BRANCH_PREFIXES` of `scripts/sync_issue.py`.

## 3. Audit Notes

- Injection: no `${{ }}` expression inside a `run:` block (BRN5 scans the workflow); the regex refuses shell
  metacharacters, spaces, newlines and `/` after the prefix.
- A deleted fork leaves `head.repo` empty: it is treated as a fork, so the Dependabot exemption cannot apply.
- Merged history is not rewritten; #673 and #687 stay as they are.

## 4. Verification

- `cargo test --locked -p soos-invariants --all-features branch_name`: 5 passed.
- `shellcheck scripts/check_branch_name.sh` clean; `--severity=error` clean on `save.sh` and `scripts/pr_loop.sh`.
