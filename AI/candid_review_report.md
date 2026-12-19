# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-audio-helper`
- **Base (merge-base)**: `c8841510`
- **Reviewed-Diff-Fingerprint**: `05f3bf569fb095fd151761b7adf42d7cc7b2d1648a3aaeedfa26baabb1f4db51`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/448_sonar_audio_helper.md`, `Cargo.lock`, `Cargo.toml`, `Docs/NIXOS.md`, `Docs/README.md`, `Docs/SONAR_CRATE.md`, `Docs/SONAR_HELPER_CRATE.md`, `crates/sonar-helper/Cargo.toml`, `crates/sonar-helper/src/audio.rs`, `crates/sonar-helper/src/buffer.rs`, `crates/sonar-helper/src/cli.rs`, `crates/sonar-helper/src/error.rs`, `crates/sonar-helper/src/flow.rs`, `crates/sonar-helper/src/lib.rs`, `crates/sonar-helper/src/main.rs`, `crates/sonar-helper/src/message.rs`, `crates/sonar-helper/src/mock.rs`, `crates/sonar-helper/src/route.rs`, `crates/sonar-helper/src/sync.rs`, `crates/sonar-helper/src/tools.rs`, `crates/sonar-helper/tests/it/cli_tests.rs`, `crates/sonar-helper/tests/it/flow_tests.rs`, `crates/sonar-helper/tests/it/main.rs`, `crates/sonar-helper/tests/it/message_tests.rs`, `crates/sonar-helper/tests/it/route_tests.rs`, `crates/sonar-helper/tests/it/sync_tests.rs`, `crates/sonar-helper/tests/it/tools_tests.rs`, `nix/module.nix`, `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/debian/rules`, `packaging/rpm/soos.spec`, `packaging/soos-sonar-helper.service`, `scripts/install.sh`, `scripts/uninstall.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/sonar_crate_contract.rs`, `tests/invariants/src/sonar_helper_contract.rs`

## 1. Executive Summary

Second pass over GitHub #819 PR 2 (the user-level audio helper `soos-sonar-helper`, its
disabled-by-default user unit, the PR 2 amendment of ADR 2026-12-19, walkthrough 448, matrix
SAH1–SAH20, the SON17 migration). The first pass (report commit `c6529264`, at `de4f8658`)
approved with three MINOR findings and two SUGGESTIONS; fix commit `b061466a` addresses all five.
This report covers the full diff against `origin/main` (fingerprint above) with a focused
re-read of the delta `c6529264..b061466a`. No CRITICAL, MAJOR or MINOR finding remains.

Delta reviewed:
- `audio.rs`: `STREAM_PROPERTIES` = `node.dont-reconnect` + `node.dont-fallback` on every
  `pw-cat` stream; the `pacat` stream path and `Tool::Pacat` are removed, so without `pw-cat`
  `resolve` fails with `NotFound` before any spawn (a PulseAudio-only system plays nothing, ADR
  item (j)). `pactl` stays the only query tool.
- `route.rs`: any read key (`Name:`, `Active Port:`, `device.bus`, `device.form_factor`,
  `device.profile.name`, `device.class`) seen twice sets `duplicated` → `Unknown`; an active
  port listed twice → `duplicated`; an active port missing from `Ports:` leaves
  `active_port_listed = false` → never `Internal`. Checked first in `classify`, so no later rule
  can turn it Internal. New refusal `Changed` (`route-changed`).
- `flow.rs`: `calibrate` re-reads the route right before the ping run and requires the same
  `InternalRoute` (a query error propagates as an audio error, a refusal as `Route`, another
  device as `Changed`), then re-checks every `ROUTE_CHECK_FRAMES` during the ping run; the
  monitor's in-run check now also requires the same sink and source as at the run start (a
  different internal device is no longer accepted silently). The capture, and with it the
  playback, is dropped on every early return.
- Docs: `Docs/NIXOS.md`, `Docs/SONAR_HELPER_CRATE.md` and the walkthrough tell the owner that
  `--monitor` calibrates at start and to restart the unit after leaving the desk; PipeWire is
  required.

Verification run (shared target `soos-wf/target`, under the build lock, no audio played or
recorded): `cargo fmt -p soos-sonar-helper -- --check` clean; `cargo test --locked -p
soos-sonar-helper` 39 passed (was 36; three new tests); `cargo clippy --locked -p
soos-sonar-helper --all-targets --all-features -- -D warnings` clean; after touching
`tests/invariants/src/lib.rs`, `cargo test --locked -p soos-invariants --lib -- sonar
business_crates` 12 passed (every `sonar` contract SON16–SON20 and SAH15–SAH19 plus the
business-crate list); `bash -n` on `scripts/install.sh` and `scripts/uninstall.sh` clean.

## 2. Test Changes

Full diff (`target/candid_diff.patch`): new files under `crates/sonar-helper/tests/it/`, new
`tests/invariants/src/sonar_helper_contract.rs`, one entry in
`test_business_crates_forbid_unsafe_code`, and the SON17 amendment of
`tests/invariants/src/sonar_crate_contract.rs`. No `^-` assertion line against `origin/main`;
no `#[ignore]`, `should_panic` or tolerance added; no inline test module changed.

SON17 (against `origin/main`): planned migration announced by PR 1; only the root workspace
table and `crates/sonar-helper/Cargo.toml` are exempted, every other manifest (PAM included) is
still scanned; the test is renamed `test_son17_only_the_helper_depends_on_it` in `b061466a` with
the assertion unchanged (verified in the delta: only the `fn` line changed), and the matrix row
names the new function. Not a weakening.

Changes inside this branch between the two reviews (tests written in `de4f8658`), each checked:
- `test_sah5_stream_arguments_change_nothing`: the `pacat` branch is gone because the production
  path is gone; `f32 || float32le` became `f32` (stricter); new checks that `--target` is followed
  by the endpoint, `--properties` by `STREAM_PROPERTIES`, and that it holds both pinning keys.
  Strengthened.
- `test_sah4_candidates_are_fixed_absolute_paths` and SAH17 (`9 → 6` paths): follow the removal
  of `Tool::Pacat`; every remaining path check is unchanged. Justified by ADR item (j).
- `test_sah10_output_change_stops_the_emission` and `test_sah10_route_check_during_a_run`: one
  more `Ok(internal_route())` in the scripted route answers, consumed by the new pre-ping check of
  the calibration that precedes the monitor; assertions unchanged (verified in the delta). Setup
  only.
- New: `test_sah8_route_change_before_the_ping_run_emits_nothing` (refusal and query timeout
  before the ping run: only the silent run started, `runs == [false]`),
  `test_sah8_route_change_during_the_ping_run_stops_it` (64-ping plan, refusal at the in-run
  check: `Changed`, three route checks), `test_sah1_duplicated_or_unlisted_keys_are_refused` (eight
  sink injections and one source injection → Unknown, plus the clean block still listed and not
  duplicated). Each fails against the pre-fix code (first-wins parser, no pre-ping check).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Unverified emission: a stream needs an `InternalRoute` from `classify_route`; calibration now
  checks before the silent run, before the ping run and every 2 s in it; the monitor before every
  run and every 2 s, with `Unknown(OutputChanged)` ending a run at once. PASS.
- Default-device fallback: `--target <name>` with `node.dont-fallback` and
  `node.dont-reconnect`; no `pacat` path remains (`git grep` finds only two comments). An older
  PipeWire ignoring the key leaves the first-pass residual window, documented as unverified until
  PR 5 (SAH20). PASS.
- Parser injection: duplicated keys, duplicated or unlisted active port → Unknown; legitimate
  `pactl` output has each key once (the clean fixtures still classify Internal). PASS.
- Same-route requirement: `InternalRoute` equality compares sink and source names; a switch to a
  different internal device ends the run instead of continuing on a stale target. PASS.

### PAM Concurrency & Deadlines
- No PAM change; PAM still cannot depend on `soos-sonar` (SON17). Helper bounds unchanged
  (queries 1.5 s, chunks 2 s, run sample budgets). PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in `src/`; clippy with workspace lints clean. Every new
  branch fails closed (`Unknown`, `Route(Changed)`, `NotFound`). PASS.

### Test Integrity & Anti-Weakening
- Section 2: no weakened assertion; the setup-only additions are consumed by the new check. PASS.

### Memory, Bounds & Secrets
- Unchanged from the first pass: bounded query output and parser, fixed-length zeroized buffers,
  stderr null, classes-only output, no file write. The new `Changed` class prints no device name.
  PASS.

### Supply Chain & Automation
- No dependency, packaging or script change in the delta; the unit stays installed disabled on
  every path (install.sh, PKGBUILD, RPM, Debian `--no-enable`, Nix default `false`). PASS.

### English-Only Policy
- Code, comments, ADR items (j)–(l), docs and walkthrough in English. PASS.

## 4. Detailed Findings & Action Items

First-pass findings, all resolved in `b061466a`:
- MINOR-1 (no `node.dont-fallback`): resolved, `pacat` path removed.
- MINOR-2 (first-wins keys): resolved, duplicates and unlisted active port → Unknown.
- MINOR-3 (no pre-ping route check in calibration): resolved, plus the in-run check.
- SUGGESTION (SON17 test name): resolved, assertion unchanged.
- SUGGESTION (calibration at login): resolved in the docs.

New findings: none.

## 5. Final Verdict

**VERDICT: APPROVED**
