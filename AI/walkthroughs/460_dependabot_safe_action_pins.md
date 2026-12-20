# Walkthrough 460: Dependabot-Safe Action Pins and Short Dependabot Titles

## 1. Goal
Two Dependabot PRs could not merge (#843 `taiki-e/install-action` 2.90.12 → 2.90.16, #844
`@playwright/test` 1.64.0 → 1.65.2):
- their grouped titles were 82 and 98 characters, over the 72-character `PR Title` limit;
- `ci_wall_time_contract` hard-coded the commit SHA of `taiki-e/install-action`, so the correct
  bump failed CIW4; five other contracts hard-coded the SHAs of `actions/checkout`,
  `actions/cache/{restore,save}` and the two Docker actions the same way;
- #844 also needs the Playwright image digest of the new release in
  `scripts/remote_browser_tests.sh` (RPW-S1 ties the image tag to the package version; that rule is
  correct and unchanged, the bump itself has to carry the digest).

Owner ruling of 2026-12-19: migrate the assertions that read `ci.yml` only to rules at least as
strict, keep the candid review for Dependabot.

## 2. What changed
- `tests/invariants/src/action_pin.rs` (new, test-only): `action_pin(action)` scans every
  `.github/workflows/*.yml`; each non-comment use of the action must be exactly
  `uses: <action>@<40 lowercase hex> # vX.Y.Z` and all uses must be the same line. It returns that
  line. Three tests: the predicate on 2 good and 12 bad lines, every hard-pinned CI action has one
  pin, and the Dependabot title rule below.
- The migrated assertions (same position, count and step checks, only the SHA literal replaced):

| File / test | Old | New |
|---|---|---|
| `ci_wall_time_contract` CIW4 | `NEXTEST_INSTALLER` = literal `taiki-e/install-action@43dc658… # v2.90.12`; in the test job, ≥ 2 times in ci.yml, installer step found by it | `nextest_installer()` = `action_pin("taiki-e/install-action")`; same three uses |
| `ci_wall_time_contract` CIW3 | `CACHE_RESTORE_PIN` / `CACHE_SAVE_PIN` literals in the restore / save steps | `action_pin("actions/cache/restore")` / `("actions/cache/save")` in the same steps |
| `ci_wall_time_contract` CIW5 | `- uses: docker/setup-buildx-action@f87e599… # v4.4.1` position, `build-push-action@c3c9e26… # v7.4.0` in the build step | `- ` + `action_pin("docker/setup-buildx-action")` at the same position, `action_pin("docker/build-push-action")` in the same step |
| `arch_faillock_ci_contract` AFC4 | `CACHE_RESTORE` / `CACHE_SAVE` literals found in each job, restore before the build | the two `action_pin` lines, same order checks |
| `distro_matrix` (package-deploy, distro-deploy) | job contains `actions/checkout@3d3c42e… # v7.0.1` | job contains `action_pin("actions/checkout")` |
| `systemd_unit_acceptance_contract`, `setup_user_phase_contract` SET-U24 | needle `actions/checkout@3d3c42e… # v7.0.1` | needle `action_pin("actions/checkout")` |

  Why not weaker: each old assertion accepted one exact SHA with one exact version comment at one
  place. The new one still requires a full 40-hex commit SHA (no tag, branch, short or uppercase
  SHA) and an exact `vX.Y.Z` comment at that same place, and adds a rule the old ones lacked: every
  use of the action in every workflow carries the same pin, so a partial or divergent bump fails.
  The only freedom gained is the SHA value itself, which is what a correct Dependabot bump changes
  (owner-approved form).
- `.github/dependabot.yml`: no `groups:` and no `include: scope`. Titles become
  `ci: bump taiki-e/install-action from 2.90.12 to 2.90.16` (55) and
  `test: bump @playwright/test from 1.64.0 to 1.65.2 in /tests/browser` (67).
  `test_dependabot_titles_fit_the_pr_title_limit` keeps it so: no group, no scope, both prefixes and
  cooldowns, and the worst-case title of every workflow action (`999.999.999` versions) and of a 1.x
  Playwright bump within 72 characters. `package.json` has one dependency (RPW-S1), so the npm group
  never grouped anything.
- `Docs/CI_CD_AND_SECURITY.md`, ADR "CI Wall Time" amendment, matrix row CIW6.

## 3. Evidence
- `cargo test -p soos-invariants --lib -- action_pin ciw test_ci_caches_and_retries_the_onnxruntime_download test_ci_runs_ test_set_u24_root_preview_docker_job_wired_into_ci rpw`:
  every migrated test and the three new ones pass. Three CIW3/CIW5 harness tests fail on the NixOS
  development host only (their fake `docker` shims use `#!/bin/bash`, absent there); they do not
  touch the migrated code and pass on the CI runner.

## 4. Dependabot follow-up
After merge: #843 and #844 are retitled to the ungrouped form (or recreated by Dependabot), #844
gets the `mcr.microsoft.com/playwright:v1.65.2-noble@sha256:…` digest on its branch, each gets a
fingerprint-bound candid report, then merges when CI is green.
