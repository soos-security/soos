# Walkthrough 298 — Release notes script and CHANGELOG.md

- **Date**: 2026-12-09
- **Issue**: GitHub #716, PR 2 of 3 (slice 2 of epic #361, no backlog id) — **Branch**: `chore/release-notes`
- **Matrix criteria**: RLW2, RLW3, RLW4 (RLW5–RLW8 pending: PR 3 and owner steps)

PR 2 says `Refs #716`. The branch is not registered in `BRANCH_TO_ISSUE`.

## 1. Context & Objectives

ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag Workflow" (PR 1, #718)
items (1) and (2): the next version follows from the Conventional Commit squash subjects, and a root
`CHANGELOG.md` is generated from them by `scripts/release_notes.sh`, kept equal to `[workspace.package] version`.

## 2. Design

- `scripts/release_notes.sh [--version X.Y.Z] [--date YYYY-MM-DD|Unreleased] FROM-REF TO-REF` and
  `--suggest FROM-REF TO-REF`. `FROM-REF` is the previous tag or `ROOT` (first release). Bash and git only,
  `LC_ALL=C`, `TZ=UTC`, `git log --first-parent --no-merges`: the same range gives the same bytes.
- Grouping: breaking (`!` or a `BREAKING CHANGE:` / `BREAKING-CHANGE:` footer, found with `git log --grep`),
  `feat`, `fix`, everything else (reverts, Dependabot and non-conventional subjects included). Features and
  fixes print `**scope**: text`; breaking and other entries keep `type(scope)`. A trailing ` (#NNN)` becomes a
  pull request link. Empty groups are left out.
- Next version from the previous tag (or the `[workspace.package]` version of `FROM-REF` when the tag is not
  `v<semver>`): 0.x breaking or `feat` → minor, else patch; from 1.0 breaking → major, `feat` → minor, else
  patch. `ROOT` suggests the workspace version of `TO-REF`.
- Default date: the committer date of `TO-REF` in UTC, never the clock. `--date Unreleased` writes the
  placeholder of an untagged section.
- `CHANGELOG.md`: header plus `## [0.1.0] - Unreleased`, generated with
  `scripts/release_notes.sh --date Unreleased ROOT HEAD` on `0690a32`. The 0.1.0 release pull request regenerates
  it with its date.

## 3. Tests (written first, red before the script existed)

`tests/invariants/src/release_notes_contract.rs` builds scratch repositories under `target/` with fixed author,
committer and dates (`GIT_CONFIG_GLOBAL=/dev/null`): exact expected output for a mixed history, SemVer
suggestions for 0.x and 1.x, error exit codes, a static scan that the script never runs network or publishing
commands, the `CHANGELOG.md` heading format and the agreement of the four version fields.

## 4. Verification

- Candid review round 1 (APPROVED, 3 MINOR) led to: a clean exit 1 when `TO-REF` has no workspace version
  (and no manifest read when `--version` is given), a breaking footer counted on a non-Conventional subject, and
  tests for hostile subjects (backticks, `$()`, quotes, `%s`), capitalised types and a commit as `FROM-REF`. The
  script header states the bash >= 4.4 requirement.
- Candid review round 2 (APPROVED) found French subjects of the early history copied into `CHANGELOG.md`:
  `scripts/release_notes_subjects.tsv` now maps the six affected SHAs to English subjects (the script reads it,
  or `RELEASE_NOTES_SUBJECTS` in tests, and refuses a malformed line), and a test pins that `CHANGELOG.md` has
  none of them. A lone `fix!:` on 0.x is now tested on its own; the header documents that the footer match is
  line-based.
- `cargo test --locked -p soos-invariants --all-features release_notes`: 9 passed; `release_`, `matrix_citations`,
  `walkthrough` green.
- `shellcheck scripts/release_notes.sh` clean.
