# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/lights-onboard-restore`
- **Base (merge-base)**: `da863917`
- **Reviewed-Diff-Fingerprint**: `cefc5c9355f81f1429c3832ea566cdd7c436e41b9bc95865182ac866a47b0b10`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_3b.md`,
  `AI/walkthroughs/411_lights_clean_strobe_and_unreadable_devices.md`, `Docs/INTRUDER_CRATE.md`,
  `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/lights/src/{after,base,cli,driver,lib,lifecycle,overrides,probe,record}.rs`,
  `crates/lights/tests/{after_tests,base_copy_tests,base_tests,cli_tests,developer_tests,driver_tests,host_capture_tests,lifecycle_tests,overrides_tests,probe_tests,review_tests}.rs`,
  `crates/lights/tests/common/{fake_server,fixtures,mod}.rs`,
  `crates/lights/tests/fixtures/openrgb-1.0rc3/controller-{0,1,2,3}-v4.bin`, `nix/module.nix`

## 1. Executive Summary

This is a re-review of Part 3b of the intruder-alarm lights. The first review (fingerprint
`8954a61f…`) was APPROVED with three MINOR findings and one SUGGESTION. Two commits followed it:

- `c97057ce` fixes the four findings;
- `71236e0e` merges `origin/main`.

**The merge adds nothing to the Part 3b diff.** Against the new merge-base `da863917`, the list
of changed files equals the list for `3e826dbd..c97057ce`. The only file missing from the new
list is `AI/plan_evaluator_report.md`, which the fingerprint script excludes. The
`crates`/`nix`/`Docs` patch is identical except for one hunk offset in
`Docs/REMOTE_COMPANION.md` (line 2003 became 2004, because upstream lines were added above it).

Everything the first review checked still holds:

- a base-off is sent only after the runtime record and a synced base copy are written;
- nothing returns early after the first base-off packet;
- the C3b-8/9/10 file rules hold;
- every new log line is a fixed text plus a device index.

Checks run for this re-review:

| Check | Result |
|---|---|
| `cargo test --locked -p soos-lights --all-features` | green, including the two new `review_tests` |
| `cargo clippy --locked -p soos-lights --all-targets --all-features -- -D warnings` | clean |
| `cargo test --locked -p soos-invariants -- lights intruder ia1b forbid matrix walkthrough decision` | 147 passed, 0 failed |

## 2. Test Changes

`git diff f3af4540 HEAD -- crates/lights/tests` adds one new file,
`crates/lights/tests/review_tests.rs` (200 lines). No existing test, fixture or fake-server
behaviour changed. C3b-23 allows tests to be added, never removed.

The new file holds two tests:

| Test | Finding | What it checks |
|---|---|---|
| `test_ita54_probe_flash_matches_the_copy_on_the_full_listing` | 1 | Two twin devices share `id_stable` and the copy holds only twin B. Flashing A keeps B's entry verbatim, never writes B, and gives A its own base-off. |
| `test_ita54_copy_replay_backs_off_and_warns_once` | 2 | The server is down or the device is absent. The replay backs off and the WARN is logged once. The test runs about 11 s. |

The fix commit states that both tests failed against the previous code. Each would also fail
against a plausible wrong implementation: matching on the scoped list for the first, a fixed 5 s
retry for the second.

Earlier changes are unchanged since the first review: the owner-authorized §3b.8 migrations, and
the two tester deviations the auditor accepted.

No escape hatch was added: no `#[ignore]`, `should_panic`, `tolerance` or `epsilon`.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Finding 1 (match on the full listing): PASS.**
  - `activate_with` keeps `all_listed`, the listing before the scope filter.
  - The carry and `write_copy` both run `match_record` on `all_listed`. The carry then keeps only
    the driven devices (`found.iter().position(..)`).
  - In `write_copy`, the `replaced` closure compares the device index of a pair with
    `usable[k].0`. Both are server device indexes, so the comparison is consistent.
  - Twin case: B is present but outside the scope. B now counts in `in_current`, so the
    `id_stable` fallback is no longer unique and B's entry stays unmatched and verbatim.
- **Finding 2 (bounded replay): PASS.**
  - `copy_delay_ms` starts at `RESTORE_RETRY_MS` (5 s) and doubles on each idle replay, capped at
    `COPY_RETRY_MAX_MS` (300 s), with `saturating_mul`. It resets to 5 s after a deactivation.
  - `owner_ok_quiet` logs the WARN once per change of the refusal. The `owner_ok` used by
    activations is unchanged.
  - The first idle replay comes 10 s after the startup replay. This is never more often than
    `RESTORE_RETRY_MS`, as C3b-14 requires.
- **Finding 3 (photosensitivity text): PASS.** `nix/module.nix`, `Docs/LIGHTS_CRATE.md` and
  `Docs/NIXOS.md` now describe three 150 ms flashes 150 ms apart, the third ending at 750 ms,
  then 750 ms dark, a 1.5 s period. This matches `LIGHTS_STROBE_STEPS`.
- **Suggestion 4 (comment): PASS.** The `DRIVER_START_LEAD_MS` comment now says "very likely
  (not guaranteed)" and explains that a late driver joins at the current step.
- **Unchanged, re-checked: PASS.** The C3b-1 order, no copy no base-off (C3b-2), no early exit
  (C3b-3), the stale index (C3b-5), the settle (C3b-6), `base_off` and `after_state`, carry and
  replay.

### PAM Concurrency & Deadlines

**PASS.** `crates/pam` is not touched.

### Panic Safety & Fail-Closed

**PASS.** The new code has no `unwrap`, `expect` or indexing, its arithmetic saturates, and
clippy is clean.

### Test Integrity & Anti-Weakening

**PASS.** Tests were only added (section 2).

### Memory, Bounds & Secrets

**PASS.** The fix adds no file I/O. `owner_warning` returns the same fixed texts, and no path or
identifier is logged.

### Supply Chain & Automation

**PASS.** No change to `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/`.

### English-Only Policy

**PASS.** All added text is in English.

## 4. Detailed Findings & Action Items

None. The four findings of the first review are resolved:

| Finding | Fix | Test |
|---|---|---|
| 1 | `lifecycle.rs` matches the copy on `all_listed` | `review_tests.rs` |
| 2 | `COPY_RETRY_MAX_MS` back-off and `owner_ok_quiet` | `review_tests.rs` |
| 3 | Photosensitivity text corrected | text only |
| 4 | Lead-time comment softened | comment only |

## 5. Final Verdict

**VERDICT: APPROVED**
