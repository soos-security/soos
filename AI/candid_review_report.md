# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/yanked-pin-project-lite`
- **Base (merge-base)**: `5db968c`
- **Reviewed-Diff-Fingerprint**: `5fdd8aa37aebe3fc90a78d17363a67511a078b8b5293a778dea7ac56de0d8b3c`
- **Audited Files**: `Cargo.lock`

## 1. Executive Summary

One lockfile entry moves: `pin-project-lite` `0.2.17` → `0.2.19`. No `Cargo.toml`, no source
file, no test, no script, no workflow, no packaging file. No other package in the lockfile
changes (`cargo update -p pin-project-lite` reported "Locking 1 package", and a re-run on the
committed tree reports "Locking 0 packages").

The daily scheduled RustSec/cargo-deny scan on `main` failed this morning (run
`47038607141`, 04:53 UTC) with:

```
error[yanked]: detected yanked crate (try `cargo update -p pin-project-lite`)
```

`0.2.17` was yanked upstream. Because `cargo deny check` runs on every pull request, that
failure is inherited by **every open PR** regardless of content — #674 and #675 both show it
while their Lint, Clippy and Test jobs pass. This change unblocks them at the source. No
CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch`:

- Test files touched: **none**.
- Removed or changed assertions: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): **none**.
- Inline `mod tests` added or removed: **none**.

## 3. Deep Reasoning Audit

### Logic & Architecture

`pin-project-lite` is a proc-macro-free crate providing the `pin_project!` macro, pulled in
transitively (Tokio and the HTTP stack). It is not referenced by name in any workspace
`Cargo.toml`, so no version requirement is being relaxed: the move stays inside the existing
`0.2` semver-compatible range, which is why only the lockfile changes.

A yank is not a vulnerability advisory. It signals that the publisher withdrew that exact
version; `cargo deny`'s `yanked` check treats it as an error because building from a yanked
version means depending on an artefact upstream has disowned. The remedy is the mechanical one
cargo itself prints.

### PAM Concurrency & Deadlines

No change in `crates/pam`. Not applicable.

### Panic Safety & Fail-Closed

No Rust source is touched. Layer 1 re-verified the mechanical invariants: zero `unsafe`,
`unwrap`, `expect` or `panic!` additions in PAM pathways, no async runtime in `crates/pam`, no
prohibited camera or OpenCV dependency, no stdout/stderr print in PAM production code.

### Test Integrity & Anti-Weakening

Nothing weakened; see §2.

### Memory, Bounds & Secrets

No secret, token, permission or configuration value is touched.

### Supply Chain & Automation

This is the substance of the change. The new version is resolved by cargo from the crates.io
index and recorded with its checksum in `Cargo.lock`, so the artefact is pinned exactly as
before — only the pin moves. `0.2.19` is the current release of the `0.2` line and is not
yanked, which is what the `yanked` check verifies.

Worth recording for the owner: a yank upstream turns the whole repository red without any
local change, and it does so through the *daily scheduled* scan first, then through every PR.
That is the intended behaviour of the gate, but it means an unrelated PR author sees a red
`Security` job they did not cause. Noted in §4 as INFO, no action proposed.

### English-Only Policy

All additions are English.

## 4. Detailed Findings & Action Items

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | INFO | `pin-project-lite 0.2.17` was yanked upstream, failing `cargo deny check` on `main` and on every open PR. | **Fixed** by this diff: `0.2.19`, same semver range, lockfile-only. |
| 2 | INFO | Only one lockfile entry changes; a re-run of `cargo update -p pin-project-lite` on the committed tree reports "Locking 0 packages", confirming no collateral movement. | Verified, no action. |
| 3 | INFO | `cargo deny` is not installed on the development host, so the fix is verified by reasoning plus the upstream index, and confirmed authoritatively by CI. | Stated plainly rather than claimed as a local pass. |

No action item blocks this branch.

## 5. Final Verdict

A single lockfile pin moves off a yanked version, inside the same semver range, with no
collateral change and no source, test or workflow impact. It restores the `Security`
(cargo-deny) gate for the whole repository.

**VERDICT: APPROVED**
