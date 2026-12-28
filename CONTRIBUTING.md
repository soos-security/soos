# Contributing to soos

Thank you for helping. soos is a PAM module, a root daemon and a phone companion that can unlock a
desktop session, so changes are held to a high bar for correctness and security.

By taking part you agree to be respectful and constructive. Harassment, personal attacks and
discrimination are not tolerated; maintainers may remove comments, issues and contributions that
break this rule.

## Ways to contribute

- Report a bug or request a feature through a [GitHub issue](https://github.com/soos-security/soos/issues).
- Improve the documentation in `Docs/`.
- Pick an issue labelled `good first issue` or `help wanted`.
- Test on your distribution and desktop and report what you find.

Ask before starting a large change: open an issue first so the design can be agreed before you
write code.

## Rules for external contributors

These rules apply to anyone without write access to the repository.

- **Ask to be assigned first.** Comment on the issue, or open one, and wait until a maintainer assigns
  you before you open a pull request.
- **One open pull request at a time** until your first pull request is merged.
- **Security-sensitive areas need prior agreement.** Before you change a path listed in
  [`.github/CODEOWNERS`](.github/CODEOWNERS), or authentication, cryptography or `unsafe` code
  anywhere else, describe the change in the issue and wait for a maintainer to agree.

Maintainers may close, without a full review, a pull request that ignores these rules or the AI rules
below.

## Use of AI

AI assistance is welcome, and the maintainers use it too. What we ask for is a person behind every
pull request:

- **Disclose it.** Name the tool and what it did in the pull request template.
- **A human understands, builds and tests the change** before the pull request is opened. "CI will
  check it" is not a test run.
- **A human answers the review personally.** Do not relay review comments to a tool and paste back its
  reply.
- **Pull requests opened by autonomous agents are closed**, whatever their quality: that means an
  account or a tool that opens pull requests without a person who reviewed that change first.
  The only exceptions are Dependabot and the maintainers' own agents, for which a maintainer answers.

## Security vulnerabilities

**Do not open a public issue or pull request for a vulnerability.** Follow [`SECURITY.md`](SECURITY.md)
and use GitHub private vulnerability reporting.

## Reporting a bug

Search existing issues first, then include:

- soos version or commit, distribution, desktop and lock screen.
- What you expected and what happened.
- Steps to reproduce.
- Relevant log lines (`journalctl -u soos-daemon`).

Never attach passwords, passkeys, session cookies, face images, templates or keys.

## Requesting a feature

Describe the problem first, then the change you propose and the alternatives you considered. Features
with their own domain become their own crate (see "Crate Granularity" in [`AGENTS.md`](AGENTS.md)).

## Development setup

```bash
./scripts/check_build_deps.sh      # read-only preflight
./scripts/install_rustup.sh        # pinned Rust toolchain
export PATH="$HOME/.cargo/bin:$PATH"
git config core.hooksPath .githooks
```

Hardware-free simulation is described in [`AI/MOCK_STRATEGY.md`](AI/MOCK_STRATEGY.md); a webcam is
not required to develop or test.

## Workflow

1. Fork the repository and create a topic branch from `main`. Never commit to `main`.
   Allowed prefixes: `feat/`, `fix/`, `test/`, `chore/` (for example `fix/pam-timeout`), followed
   by a lowercase kebab-case name. CI checks the branch of your pull request with
   `scripts/check_branch_name.sh`: a pull request from your fork's `main` fails, so create the
   topic branch before you open it. Only Dependabot uses `dependabot/` branches.
2. Write the tests first (TDD). Tests are contracts: never weaken, delete or bypass a test to make
   it pass; fix the production code instead. Every PAM pathway needs a test asserting `PAM_IGNORE`
   on failure.
3. Implement the minimal change that makes the tests pass.
4. Update the documentation in `Docs/` for any behavior change.
5. Run the checks (see below), then open a pull request against `main`.

The full lifecycle is in [`Docs/DEVELOPMENT_WORKFLOW.md`](Docs/DEVELOPMENT_WORKFLOW.md).

## Build and test

While iterating, build only the crates you touch:

```bash
cargo check --locked -p <package>
cargo test --locked -p <package> --all-features
```

Before the commit, run the full gate that CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets --all-features
cargo deny --locked check
```

Run one heavy build at a time and do not wrap builds in a short `timeout`.

`./save.sh` is the maintainers' wrapper around these commands. It also requires the candid review
report described in "The candid review", so it stops at that step on an external contribution.

## Project rules that reviewers enforce

- **English only**: code, comments, docs, commits, branches and PR text.
- No `unwrap()` or `expect()` in PAM production code; `catch_unwind` at every FFI boundary,
  returning `PAM_IGNORE`.
- Never convert an error into `PAM_SUCCESS`.
- No Tokio in the PAM `.so`; blocking I/O with explicit deadlines only.
- `#![forbid(unsafe_code)]` in business crates; `unsafe` only in adapter crates, with documented
  safety invariants.
- Never log or transmit frames, embeddings, passwords or other credentials.
- No OpenCV. The camera is owned exclusively by the root daemon.

The complete list is in [`AGENTS.md`](AGENTS.md) and [`Docs/SECURITY_AND_QUALITY_GUIDELINES.md`](Docs/SECURITY_AND_QUALITY_GUIDELINES.md).

## Commit messages

[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/), enforced by
`.githooks/commit-msg`; see [`Docs/COMMIT_CONVENTION.md`](Docs/COMMIT_CONVENTION.md).

```text
fix(pam): return PAM_IGNORE on socket failure
```

Imperative mood, lowercase subject of at most 72 characters, no trailing period.

## Pull requests

- Keep a PR focused on one change; split unrelated work.
- Link the issue it addresses. Write `Fixes #123` or `Closes #123` only when the pull request resolves
  the whole issue, because GitHub closes the issue on merge; otherwise write `Refs #123`.
- Title in Conventional Commits format, at most 72 characters.
- Fill in the pull request template: what changed, why, the commands you ran and their result, any
  security invariant affected, and AI use.
- All CI checks (Quality, Security, PAM Docker) must be green before the merge. One of them needs a
  maintainer: see "The candid review" below.
- Respond to review comments; push follow-up commits rather than force-pushing over a review.
- PRs are squash-merged into `main`.

### The candid review

The CI job `Lint (fmt + scripts + candid + secrets)` requires a review report,
`AI/candid_review_report.md`, that is bound to the exact diff of your pull request. **A maintainer runs
that review and pushes the report to your branch; you do not write it.**

- Until then this job fails, the Docker jobs that depend on it are skipped and `CI Success` is red.
  That is expected. `Clippy`, the tests and the `Security` job run without it and must be green. A
  maintainer has to approve the CI run of an external contribution before anything starts.
- The local `pre-push` hook makes the same check and blocks your push. Run the secret scan it would
  have run, then push without the hook:

  ```bash
  ./scripts/secret_scan.sh --unpushed HEAD && git push --no-verify -u origin HEAD
  ```

- Keep **Allow edits by maintainers** ticked on the pull request (GitHub may show it as "Allow edits and
  access to secrets by maintainers"). It is not offered for a fork owned by an organization: use a fork
  under your personal account.
- Any later change to the diff invalidates the report. Once it is pushed, pull it before you work on
  the branch again, and tell the maintainer when you push a change, so that the review is run again.

## License

soos is licensed under the GNU Affero General Public License v3.0 (see [`LICENSE`](LICENSE)). By
submitting a contribution you agree that it is licensed under the same terms.
