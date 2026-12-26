# 491: Maintainers' agents only, and an honest issue reference

## What changed

- `AGENTS.md`: the autonomous loop to merge applies only to an agent that works for a person with write
  access, at that person's request. Any other agent follows `CONTRIBUTING.md` and stops at the local commit.
  A second rule says when to write `Closes #N` and when `Refs #N`.
- `scripts/sync_issue.py --print-issue-reference`: prints `Closes #N` when every checkbox of the branch's
  backlog section is checked, otherwise `Refs #N`, and nothing for a branch without a GitHub issue.
- `save.sh` and `scripts/pr_loop.sh`: use that command. Each had its own copy of a Python snippet that
  always wrote `Closes #N`.
- `Docs/DEVELOPMENT_WORKFLOW.md` and two agent skills: same rules.

## Why

`AGENTS.md` told every agent to open and merge pull requests alone, which contradicted the rules for
external contributors added by pull request #1004. The two release scripts could also close an issue that
was only partly delivered, one of the reasons why pull request #999 was closed.

## Verification

- `sync_issue_contract::test_issue_reference_closes_only_a_fully_delivered_issue` and
  `test_release_scripts_take_the_issue_reference_from_sync_issue` (matrix row SIT6) failed before the change
  and pass after it.
- An issue whose backlog section lists no sub-issue gets `Refs`: nothing proves that it is delivered.

## Limit

The check reads the backlog of the working tree. A closing keyword typed by hand in a commit message is not
checked.
