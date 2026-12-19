# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `chore/dependabot-pins`
- **Base (merge-base)**: `b2947705`
- **Reviewed-Diff-Fingerprint**: `9b67983f10c73a29dd36074a10f71f4e7e8a667c58fcca9f454c022f1b74478d`
- **Audited Files**: `.github/dependabot.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/460_dependabot_safe_action_pins.md`, `Docs/CI_CD_AND_SECURITY.md`,
  `tests/invariants/src/action_pin.rs` (new), `tests/invariants/src/arch_faillock_ci_contract.rs`,
  `tests/invariants/src/ci_wall_time_contract.rs`, `tests/invariants/src/distro_matrix.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_user_phase_contract.rs`,
  `tests/invariants/src/systemd_unit_acceptance_contract.rs`

## 1. Executive Summary
Test-only and configuration change. Nine hard-coded action pin literals in six CI contract files are
replaced by `crate::action_pin::action_pin(<action>)`, which scans every `.github/workflows/*.y{a,}ml`,
requires every non-comment use of the action to be exactly `uses: <action>@<40 lowercase hex> # vX.Y.Z`
and requires all uses to be the same line, then returns that line. Every call site keeps its
position, count and step checks. `.github/dependabot.yml` drops `groups:` and `include: scope`, so
titles become `ci: bump <action> from X to Y` / `test: bump @playwright/test from X to Y in
/tests/browser`. No production code, no PAM path, no workflow file is touched. The only freedom
gained by the migration is the SHA value, which the owner ruling of 2026-12-19 explicitly accepts.
No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
- Removed-assertion grep: no `assert`/`#[test]` line removed (the only hit is the ADR paragraph in
  `AI/DECISIONS.md`, an appended amendment, not test code).
- Escape-hatch grep (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance): none.
- Inline `mod tests`: none.
- Removed literals (each replaced in place, same assertion):
  - `arch_faillock_ci_contract.rs` `CACHE_RESTORE` / `CACHE_SAVE` (AFC4): still `job.find(..)` with the
    restore-before-build ordering and the save lookup; only the needle source changed.
  - `ci_wall_time_contract.rs` `CACHE_RESTORE_PIN` / `CACHE_SAVE_PIN` (CIW3): same restore/save step
    needle loops.
  - `ci_wall_time_contract.rs` buildx `at(job, "- uses: ...")` and build-push needle (CIW5): `at()`
    position kept with the same `- ` prefix; build-push needle still in the same step loop.
  - `ci_wall_time_contract.rs` `NEXTEST_INSTALLER` (CIW4): `test_job_at` position, `ci.matches(..).count() >= 2`
    and the non-comment installer-step lookup all kept.
  - `distro_matrix.rs` (2), `setup_user_phase_contract.rs` SET-U24, `systemd_unit_acceptance_contract.rs`:
    `job.contains(checkout pin)` kept.
- Justification: owner ruling 2026-12-19 (CI-text invariants may migrate when each migrated
  assertion is at least as strict; "any full 40-hex SHA pin with an exact version comment"
  accepted). Strictness check: old needle = one exact line; new needle = an exact line that must be
  a full lowercase 40-hex SHA plus `vX.Y.Z`, and additionally identical across all workflows (new
  rule the old literals lacked). The returned needle is the trimmed line in the same form as the old
  literal (`uses: ...`), so `contains`/`find`/`matches` semantics are unchanged.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Predicate `is_pinned_uses_line` (action_pin.rs:46-60): tried `@v2`, `@v2.90.12`, bare SHA, `# v2`,
  `# v2.90`, `# 2.90.12`, `# v2.90.12-rc1`, 39 and 41 hex, uppercase SHA, trailing text after the
  version (`split_once(" # ")` leaves `"v2.90.12 trailing"`, the third part is not all digits),
  `# v1.2.3 # x` (same), prefixed path `other/<action>` (prefix match fails), quoted value
  (`uses: "..."` fails the prefix) → all refused. PASS.
- `action_pin` scan (action_pin.rs:77-101): a non-pinned or divergent use anywhere in any workflow
  panics, so a partial Dependabot bump fails closed; zero uses panic. A line containing the needle
  under another owner (`x/actions/checkout@`) panics rather than being skipped: fail-closed. PASS.
- Dependabot titles: with `prefix: "ci"` and no `include: scope`, Dependabot emits `ci: bump <repo>
  from X to Y` (root directory adds no suffix); the version comes from the `# vX.Y.Z` comment, which
  the pin rule now enforces on every use. Longest repo today `docker/setup-buildx-action` (26) →
  41 + 26 = 67 <= 72 even with `999.999.999` versions; the test computes this for every workflow
  action. npm: 67 chars for 1.64.0 -> 1.65.2. `ci` and `test` are Conventional types. PASS.
### PAM Concurrency & Deadlines
Not touched (no `crates/` change). PASS.
### Panic Safety & Fail-Closed
Panics only in `#[cfg(test)]` contract code, with the module-level clippy allow matching the other
contract modules. PASS.
### Test Integrity & Anti-Weakening
See section 2. The new tests can fail: a tag, short SHA or second pin in any workflow fails
`test_every_hard_pinned_ci_action_has_one_full_sha_pin` and every migrated contract; reintroducing
`groups:` or `include: scope` fails the title test. PASS.
### Memory, Bounds & Secrets
No production I/O; reads repository files in tests only. PASS.
### Supply Chain & Automation
No workflow change; all `uses:` in `.github/workflows` remain full-SHA pins (verified: cache
restore/save, checkout, setup-java, upload-artifact, build-push, setup-buildx, rust-cache,
install-action). Dependabot keeps the 7-day cooldown on both ecosystems; no bot exemption from the
candid review. No other hard-coded 40-hex action SHA remains in `tests/` or `scripts/`. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `tests/invariants/src/action_pin.rs:212-213` — the npm title check is a constant string
  whose length is asserted; it does not read the `@playwright/test` version from
  `tests/browser/package.json`, so a future 2.x or longer version scheme would not be caught by it.
  Harmless today (the PR Title CI check still catches an over-long title); optional follow-up.
- **[SUGGESTION]** `tests/invariants/src/action_pin.rs:33-42` — `is_exact_version_comment` accepts
  leading zeros (`v01.2.3`); Dependabot never emits them, so no practical impact.
- **[SUGGESTION]** `tests/invariants/src/action_pin.rs:136-148` — the one-pin rule covers only the six
  actions the contracts used to hard-code; extending the list to `actions/setup-java`,
  `actions/upload-artifact` and `Swatinem/rust-cache` would make the "one pin per action" rule
  repository-wide. Not a regression: those were never hard-coded.

## 5. Final Verdict
**VERDICT: APPROVED**
