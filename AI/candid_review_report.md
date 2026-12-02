# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `ci/actions-bump`
- **Base (merge-base)**: `efdac07`
- **Reviewed-Diff-Fingerprint**: `fd6505c5b5622b1c610113ccbdcc158e4337ca6a92a33ee549485f15bc3b65a4`
- **Audited Files**: `.github/workflows/android.yml`, `.github/workflows/ci.yml`

## 1. Executive Summary

The change bumps five pinned GitHub Actions references and nothing else: no Rust source, no
test, no script, no packaging file, no documentation. It supersedes the stale dependabot PR
#648, which has been red since 2026-11-17 and cannot go green on its own (see §4, finding 3).

For a workflow-pin change the only question that matters is supply chain: does each new
40-character SHA really belong to the tag written next to it, in the repository named by
`uses:`? A pin whose comment says `v2.9.3` while the SHA points at an arbitrary commit would
pass every other check in this repository and silently run attacker-chosen code with the
workflow's token. Each of the five pins was therefore resolved from the upstream tag through
the GitHub API and compared with the committed SHA before the commit was written. All five
match. No CRITICAL or MAJOR finding.

**Merge of `main` (#653, NixOS support).** `main` advanced to `efdac07` and conflicted on this
file only — `AI/candid_review_report.md` is a rolling, single-branch file and `main` carried
the `feat/nixos-support` report. Resolved in favour of this branch's report. The merge moved
the merge-base from `cb409b7` to `efdac07`, but **the fingerprint is unchanged**
(`fd6505c5…`): `main` touched none of the five action pins, so the review diff is byte-identical.

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch`:

- Test files touched: **none**.
- Removed or changed assertions: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): **none**.
- Inline `mod tests` added or removed: **none**.

## 3. Deep Reasoning Audit

### Logic & Architecture

Five `uses:` lines change; no job, step, trigger, permission, concurrency group or secret
reference changes. The repository policy of pinning actions to full commit SHAs with the tag
in a trailing comment is preserved: every edited line keeps that exact shape.

| Action | Before | After | Tag → SHA verified |
|---|---|---|---|
| `actions/setup-java` (android.yml:50) | `b843ebf9…` v6.1.0 | `d1374f8a…` v6.3.0 | yes |
| `Swatinem/rust-cache` (ci.yml:165) | `6323deb1…` v2.9.2 | `d1527c8f…` v2.9.3 | yes |
| `Swatinem/rust-cache` (ci.yml:225) | `6323deb1…` v2.9.2 | `d1527c8f…` v2.9.3 | yes |
| `Swatinem/rust-cache` (ci.yml:684) | `6323deb1…` v2.9.2 | `d1527c8f…` v2.9.3 | yes |
| `taiki-e/install-action` (ci.yml:286) | `1168f681…` v2.87.28 | `43dc658e…` v2.90.12 | yes |

Verification method: `repos/<owner>/<repo>/git/ref/tags/<tag>`, dereferencing annotated tag
objects through `repos/<owner>/<repo>/git/tags/<sha>` to the commit they point at, then an
exact string comparison with the pin. All three `rust-cache` call sites moved together, so no
job is left on the previous version.

No old SHA remains anywhere under `.github/` (`grep` for the three previous pins returns
nothing), so there is no half-applied bump.

### PAM Concurrency & Deadlines

No change in `crates/pam`. Not applicable.

### Panic Safety & Fail-Closed

No Rust code is touched. Layer 1 re-verified the mechanical invariants: zero `unsafe`,
`unwrap`, `expect` or `panic!` additions in PAM pathways, no async runtime in `crates/pam`, no
prohibited camera or OpenCV dependency, no stdout/stderr print in PAM production code.

### Test Integrity & Anti-Weakening

Nothing weakened; see §2. The changed actions are build-time infrastructure (a JDK installer,
a cargo cache, a tool installer); none of them gates, skips or relaxes an assertion.

### Memory, Bounds & Secrets

No secret, token or permission is touched. The bumped actions receive the same inputs as
before. `rust-cache` writes only to the runner cache; a cache-key or restore-behaviour change
between v2.9.2 and v2.9.3 can at worst cause a cache miss and a slower job, never a changed
test outcome, because the suite is run from source on every job.

### Supply Chain & Automation

This is the whole substance of the change, covered above: five pins, five verified tag→SHA
resolutions, policy shape preserved. Moving to the current `install-action` tag rather than
the v2.90.5 of the dependabot PR removes an immediate follow-up bump, since that project
releases several times a week.

Worth recording for the owner: the layer-2 gate structurally blocks every dependabot PR, and
the failure mode is silent decay rather than a visible refusal — the PR simply stays red until
someone notices. That interacts with finding `CISC-01` (#504, "merge gate is client-side
only") and is raised as a SUGGESTION in §4, not acted upon here, because changing the gate's
policy is an owner decision.

### English-Only Policy

All additions are English.

## 4. Detailed Findings & Action Items

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | INFO | Every new pin was verified tag→SHA against the upstream repository before commit; all five match. | Verified, no action. |
| 2 | INFO | `taiki-e/install-action` was taken to v2.90.12 (current) rather than the v2.90.5 of PR #648. | Deliberate; recorded in the commit message. |
| 3 | SUGGESTION | The fingerprint-bound layer-2 candid review gate cannot be satisfied by dependabot, so every dependency PR it opens is permanently red and must be rewritten by a human or an agent, as this branch does. PR #475 has been red for the same reason since October. | **Owner decision.** Options: exempt `dependabot[bot]` from layer 2 when the diff touches only lockfiles and pinned `uses:` lines, or keep the gate and adopt the rewrite-by-hand workflow explicitly. Not changed here: relaxing a security gate is not a reviewer's call. |
| 4 | SUGGESTION | An untracked `result` symlink from `nix build` sits in the working tree on `main` and is picked up by the review diff, shifting the fingerprint. PR #653 adds `/result` to `.gitignore` but is not merged yet. | No action on this branch; resolved when #653 merges. |

No action item blocks this branch.

## 5. Final Verdict

The change is confined to five pinned action references, each verified against its upstream
tag, with the repository's pinning policy intact and no old SHA left behind. It weakens no
test and no architectural invariant.

**VERDICT: APPROVED**
