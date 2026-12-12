# Candid Review Report

- **Date**: 2026-12-12 (re-review after the rebase onto `02c4a747`, #772 desktop entry and AppStream metainfo)
- **Target Branch**: `chore/extract-remote-crates-2`
- **Base (merge-base)**: `02c4a747`
- **Reviewed-Diff-Fingerprint**: `7b163bdf03b3573c4383159075c8eff7b15de7cd1eb8c952ff4206e2be6addf6`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/364_extract_preview_jpeg.md`,
  `AI/walkthroughs/365_extract_companion_http.md`, `AI/walkthroughs/366_extract_power_supply.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/COMPANION_HTTP_CRATE.md`, `Docs/POWER_SUPPLY_CRATE.md`, `Docs/PREVIEW_JPEG_CRATE.md`,
  `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`,
  `crates/companion-http/{Cargo.toml,src/http.rs,src/lib.rs,tests/http_tests.rs}`,
  `crates/power-supply/{Cargo.toml,src/battery.rs,src/fake_sysfs.rs,src/lib.rs,tests/battery_tests.rs}`,
  `crates/preview-jpeg/{Cargo.toml,src/camera_jpeg.rs,src/lib.rs,tests/camera_jpeg_tests.rs}`,
  `crates/remote/{Cargo.toml,src/battery.rs,src/camera_jpeg.rs,src/config.rs,src/http.rs,src/lib.rs,tests/battery_tests.rs,tests/camera_jpeg_tests.rs,tests/common/battery.rs,tests/http_tests.rs}`,
  `tests/fixtures/tests/readme_fixture_tests.rs`, `tests/invariants/src/{crate_split_contract,lib,remote_android_contract,remote_battery_contract,remote_camera_contract,remote_companion_contract,remote_cross_browser_contract,remote_motion_contract,remote_security_hardening_contract}.rs`

## 0. Rebase Re-Review

The previous review (fingerprint `9b183e9e…`, base `cb73832e`) was APPROVED. The branch was then
rebased onto `02c4a747` (#772). The set of added and removed lines of `git diff cb73832e 0d204b34` is
identical to that of `git diff origin/main HEAD` (compared line by line, context excluded), so the
rebase changed no line of this change set. #772's own edit to `tests/invariants/src/lib.rs` (the
`desktop_metadata_contract` module) is present on main and untouched here. Its contract does not
read the moved paths. There are no new duplicate ADR headings: the one duplicated heading
(2026-12-03 Face Back-off) is pre-existing. There are no duplicate matrix IDs. The analysis below
therefore still applies unchanged.

## 1. Executive Summary

PRs 2–4 of the GitHub #671 split of `soos-remote` (spec `AI/architect_spec_split_remote_daemon.md`
section 6): `soos-preview-jpeg`, `soos-companion-http` and `soos-power-supply` are extracted, plus a
documentation refresh of the business crate count. The review checked that this is a pure move with
no behaviour change, that every migrated contract asserts the same property on its new owner, and
that registration is complete. No CRITICAL or MAJOR finding; two MINOR and one SUGGESTION.

## 2. Test Changes (mechanical listing, with justification)

The frozen patch shows the moved files as delete + add, so the `^-.*assert` grep lists every
assertion of the moved test files. Each was compared against its original with
`diff <(git show <base>:old) <(git show HEAD:new)`:

- `crates/{remote → companion-http}/tests/http_tests.rs`: only `use soos_remote::…` → `use soos_companion_http::…`
  (one `use` reflowed by rustfmt). No test body changed.
- `crates/{remote → preview-jpeg}/tests/camera_jpeg_tests.rs`: only `use` lines.
- `crates/{remote → power-supply}/tests/battery_tests.rs`: `#[path = "common/battery.rs"] mod battery;`
  → `use soos_power_supply::fake_sysfs as battery;`, plus two `use` paths. No test body changed.
- `crates/remote/tests/common/battery.rs` → `crates/power-supply/src/fake_sysfs.rs`: identical except
  the module doc, the clippy `allow` list and `use crate::battery`. It has no `#[test]`. The old file
  re-exports it.
- Moved production files `http.rs` and `battery.rs` are byte-identical. `camera_jpeg.rs` changes one
  import, `crate::config::CameraWidth` → `crate::CameraWidth`.
- The three `const _: () = assert!(…)` relations among the power-supply constants alone moved to
  `crates/power-supply/src/lib.rs`. The two that involve companion constants stay in `crates/remote/src/lib.rs`.
- `tests/fixtures/tests/readme_fixture_tests.rs`: the `BatteryView` path is re-pointed (path migration only).
- Invariant migrations (Planned Contract Migration), each checked to assert the same property on the new owner:
  - **RBS-S1, S3, S6, S7**: the owner declares the module and forbids unsafe. The `"/sys` single-source scan runs over the
    whole family. The dependency set is still an exact equality. The constants are checked for "defined once" in the owner.
  - **RMC manifest, RMC-S4**: `httparse` is pinned on companion-http, and `crates/remote` must not regain it. The extracted
    manifests are held to the same forbidden list as the parent.
  - **LC-2/RLC-S1**: `jpeg-encoder` is pinned exactly on preview-jpeg and must not return to remote. The `cargo tree` and
    feature-set checks are extended to `-p soos-preview-jpeg`.
  - **RLC-S3..S10**: paths are re-pointed. The family scans cover the four extracted `src/` dirs.
  - **SPL4/7/12/14, `remote_battery_contract`**: extended, not relaxed. SPL12's test-only exception is the daemon
    `[dev-dependencies]` jpeg-encoder line, which predates this branch.
- No `#[ignore]`, `should_panic`, tolerance or `cfg(any())` was added.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: a moved constant changes value or is defined twice. Values move verbatim. SPL7 enforces a single definition
  and the re-export. → PASS
- Scenario: a public `soos_remote` path disappears. The modules, `config::CameraWidth` and every constant are
  re-exported. → PASS
- Scenario: a cycle or wrong edge. No new crate depends on soos-remote or soos-daemon. The only soos edge is
  `preview-jpeg → protocol`. → PASS
- Scenario: Tokio or zbus enters a pure crate. preview-jpeg has no Tokio. The workspace Tokio pin has no `process`
  feature. There is no zbus. → PASS
- Registration: workspace, Docs pages and index, the AGENTS and ARCHITECTURE trees, and forbid(unsafe_code) are in place.
  The business list has 25 unique entries; project-facts says 25. → PASS

### PAM Concurrency & Deadlines
`crates/pam` is untouched. → PASS

### Panic Safety & Fail-Closed
No production logic changed. `fake_sysfs` is compiled only under `fake-sysfs`, which is enabled only from
`[dev-dependencies]` (SPL14, resolver 2). → PASS

### Test Integrity & Anti-Weakening
See section 2. → PASS

### Memory, Bounds & Secrets
The bounds are unchanged. No logging was added. → PASS

### Supply Chain & Automation
`deny.toml` is unchanged. The IJG exception stays scoped to `jpeg-encoder` (SPL12). There are no new external crates. → PASS

### English-Only Policy
All added text is English. → PASS

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/crate_split_contract.rs:545-556`: the SPL4 planted-pattern fixture does not plant a
  file in `companion-http`. That crate is still covered, because it is in `REMOTE_FAMILY_SRC_DIRS`, which the same test
  asserts.
- **[MINOR]** `AI/DECISIONS.md`, the three new ADRs: they name the per-PR branches (`chore/extract-preview-jpeg`, …),
  but the work lands from `chore/extract-remote-crates-2`.
- **[SUGGESTION]** `tests/invariants/src/lib.rs` business list: the running-count comments are inconsistent
  ("20 -> 21" against "18 -> 19").

## 5. Final Verdict

**VERDICT: APPROVED**
