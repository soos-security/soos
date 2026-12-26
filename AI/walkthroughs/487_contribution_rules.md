# 487: Contribution rules for external contributors

## What changed

- `CONTRIBUTING.md`: rules for external contributors (assignment before a pull request, one open pull
  request at a time for a newcomer, prior agreement for security-sensitive areas), a section on AI use,
  when to write `Fixes` or `Refs`, and how the candid review works for a contribution from a fork.
- `.github/CODEOWNERS`: owners of a selection of sensitive paths (CI, hooks, scripts, packaging,
  dependencies, PAM, daemon, IPC and part of the cryptography).
- `.github/PULL_REQUEST_TEMPLATE.md` and `.github/ISSUE_TEMPLATE/`: a short pull request template, a bug
  form and a feature form. Blank issues are disabled and the chooser links to private vulnerability
  reporting.
- `Docs/CI_CD_AND_SECURITY.md`: the maintainer's steps for a pull request from a fork, the live state of
  the rulesets and security settings enabled on 2026-12-26, and what CODEOWNERS does and does not enforce.
- `scripts/pr_checks_gate.sh`: only the header comment, which said that `main` has no branch protection.
- `SECURITY.md`: how to ask for a private contact now that blank issues are disabled.
- `README.md`: links to `CONTRIBUTING.md` instead of saying that it does not exist.

No production code, test, hook, workflow or script logic changed.

## Why

On 2026-12-26 the owner closed pull request #999: branch `pr-ai/...`, "Prepared with PR-AI for review", no
local test run, and `Fixes #978` for one finding of nine. `CONTRIBUTING.md` covered the branch name, the
title and the tests, but said nothing about AI use. The maintainers use AI agents themselves, so the rule targets pull requests
without a responsible person, not AI assistance.

Writing it down showed two traps in the documented path. The CI lint job needs a candid review report that
a contributor was never told about, and the `pre-push` hook that `CONTRIBUTING.md` asks them to install
blocks their push for the same reason. The gate is unchanged: a maintainer runs the review and pushes the
report, and the contributor is told what to expect and how to push.

## Limits

- CODEOWNERS takes effect once it is on `main`. It requests reviews; it makes them mandatory only if the
  ruleset requires a review from code owners, which is a repository setting left to the owner.
- Assignment, the one-pull-request limit and AI disclosure are applied by the maintainers, not by CI.

## Verification

- Read-only `gh api` calls for the statements about the rulesets and repository settings.
- Every CODEOWNERS pattern matches a tracked path, and the three owners have write access.
- The issue forms parse as YAML; the repository invariants (`soos-invariants`) read the changed documents.
