# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `chore/remote-extract-config-audit`
- **Base (merge-base)**: `0a4a5126` (rebased; `git range-diff`: 27c31a02 = 3a1872bb, unchanged; follow-up commit d358da98 reviewed)
- **Reviewed-Diff-Fingerprint**: `6d979a3f06bd10ee0b03ea8035854080cbfefea72c86a03ad11da3b66ff0b821`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_extract_companion_audit.md`, `AI/architect_spec_split_remote_daemon.md`, `AI/walkthroughs/457_locate_types_and_companion_audit.md`, `Cargo.lock`, `Cargo.toml`, `Docs/COMPANION_AUDIT_CRATE.md`, `Docs/COMPANION_IDENTITY_CRATE.md`, `Docs/LOCATE_CRATE.md`, `Docs/LOCATE_TYPES_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `crates/companion-audit/{Cargo.toml,src/audit.rs,src/lib.rs}`, `crates/locate-types/{Cargo.toml,src/lib.rs}`, `crates/locate/{Cargo.toml,src/lib.rs}`, `crates/remote/{Cargo.toml,src/audit.rs,src/lib.rs}`, `tests/invariants/src/{crate_split_contract,intruder_alarm_contract,lib,remote_alerts_contract,remote_battery_contract,remote_camera_contract,remote_companion_contract,remote_locate_contract,remote_offline_contract,remote_push_contract,remote_reach_contract,remote_ring_contract}.rs`

## 1. Executive Summary

Pure code move (GitHub #671). `LocateMode`, `LocateError` and `LocateOutcome` moved from
`soos-locate` to the new `soos-locate-types` (only `thiserror`), re-exported at their former
paths. `crates/remote/src/audit.rs` moved to the new `soos-companion-audit`
(`git diff -M`: only the two `use` lines and the `locate_request` parameter path changed),
re-exported as `soos_remote::audit`. All callsites keep the literal target
`"soos_remote::audit"`; only the `module_path`/`file` metadata change, which the service's fmt
subscriber does not print and the fixed `info` `EnvFilter` does not match on. The enum bodies
are byte-identical except `LocateOutcome::of`, now `of<T>(&Result<T, LocateError>)` with the
same match arms. Invariant migrations are path or allow-list updates that keep their property;
LOC-S11 and SPL24 are new and strict. No blocking finding.

## 1b. Re-review After Rebase (2026-12-19)

The branch was rebased onto `0a4a5126` (#883). `git range-diff cf47be97..27c31a02
0a4a5126..3a1872bb` reports `1: 27c31a02 = 1: 3a1872bb`, so the reviewed commit is unchanged.
Follow-up commit `d358da98` addresses finding 1 of the first review:
- LOC-S5 now uses `names_soos_locate`, a match on `soos_locate` with identifier boundaries
  on both sides. Every real reference counts: a path, `use soos_locate;`, `use soos_locate as x;`
  and `extern crate soos_locate;`. Only `soos_locate_types` and unrelated longer identifiers
  are excluded. That is at least as strict as the pre-branch substring `soos_locate` for
  every reference to the crate, and stricter than the first review's `soos_locate::`.
- The new `test_loc_s5_identifier_match_is_word_bounded` pins six planted positives and four
  negatives. It would fail against both the `soos_locate::` matcher (on `use soos_locate;`)
  and a bare substring matcher (on `soos_locate_types`).
- The docs (ADR, both specs, matrix row, walkthrough 457) record the owner decision that
  `config.rs` stays in `soos-remote` and that the Android release pin is not moved. They are in
  English and no ADR title is duplicated.
- `cargo test -p soos-invariants --lib -- loc`: 217 passed (216 + the new test).

## 2. Test Changes

Mechanical listing of the frozen patch: one removed assertion line
(`assert!(audit.contains("pub fn locate_request(outcome: soos_locate::LocateOutcome)"))`,
replaced by the same assertion on `soos_locate_types::LocateOutcome` in the moved file). No
`#[ignore]`, `should_panic`, tolerance or new escape hatch. No inline test module removed.

Old -> new per migration:
- LOC-S1: consumer scan `line.starts_with("soos-locate")` -> exact key `== "soos-locate"` (both
  `[dependencies]` and `[dev-dependencies]`); expected `soos-locate` deps gain
  `soos-locate-types`. Still exactly `["remote"]` consumers; push crates still forbid any
  `soos-locate` substring. The exact key does not open a path to the adapter: LOC-S11 pins
  `soos-locate-types` to `["thiserror"]` with no feature/dev/build tables, so it cannot reach
  `soos-locate`.
- LOC-S3: the data-free enum check reads `crates/locate-types/src/lib.rs` instead of
  `crates/locate/src/lib.rs`; LOC-S11 asserts `soos-locate` defines none of them again. Same property.
- LOC-S5: naming scan `contains("soos_locate")` -> `contains("soos_locate::")` plus a new exact
  list for `soos_locate_types` (`["crates/companion-audit/src/audit.rs"]`); audit path updated.
  Slightly narrower (see finding 1), compensated by LOC-S1 manifest gate.
- SPL22/SPL23: `soos-companion-audit` added to the exempt consumers of
  `soos-companion-credentials` / `soos-companion-identity` (needed for `PasskeySetChange`,
  `PathClass`). Required by the move.
- IA1b: `crates/companion-audit/Cargo.toml` added to the `soos-intruder` consumer list
  (`ArmSource`, `ThresholdSource`). Required.
- RBS-S6, RMC-S4, SPL4 (EXTRACTED, REMOTE_SOOS_DEPS, family dirs, planted-file probe): the new
  crate added to each allow-list/family; RMC-S4 extracted-manifest forbidden-dep loop now also
  covers it (stronger).
- RCAT, ROA-S3, RMC-S25, RNG-S11, RLC-S3, RMC-S37: audit file path updated only; every
  message/function assertion kept.
- New: LOC-S11 (types crate I/O-free, three enums only, re-export, no redefinition) and SPL24
  (move complete, re-export, single callsite source, every callsite keeps target
  `soos_remote::audit`, no I/O, exact deps, only `soos-remote` consumes it).

## 3. Deep Reasoning Audit

### Logic & Architecture
- `LocateOutcome::of` arms compared one by one against `cf47be97`: identical; the sole
  production caller (`locate_handlers.rs:232`) and `crates/locate/tests/locate_tests.rs` infer
  `T = Fix`. PASS.
- `impl From<GateRefusal> for LocateOutcome` stays in `soos-locate` (local trait target via
  local `GateRefusal`, orphan rule OK). PASS.
- Audit log target: 30+ `Metadata::new` callsites, each with `"soos_remote::audit"` (SPL24
  counts equality); service filter is `EnvFilter::new("info")`, no `module_path` use in the
  companion. `log_filter_tests` passes. PASS.
- Dependency direction: `remote -> companion-audit -> {identity, credentials, intruder,
  locate-types}`; `locate -> locate-types`; no cycle (cargo builds). Visibility unchanged (no
  `pub(crate)` in the moved module; same `pub` items at the same path). PASS.
- Size figures re-measured with `wc -l`: remote 17,415 / 71,453, companion-audit 1,033,
  daemon 17,387 / 60,865, gui 17,037 / 33,198, admin-cli 14,075 / 28,567, invariants 111,229;
  margin 2,585. Match AGENTS.md. PASS.
- Duplicate ADR titles: none. Matrix IDs: no duplicates. PASS.

### PAM Concurrency & Deadlines
No PAM code touched. PASS.

### Panic Safety & Fail-Closed
No new production logic; no `unwrap`/`expect` introduced. PASS.

### Test Integrity & Anti-Weakening
Every changed assertion listed in section 2; each is a path/allow-list migration required by
the move, or strictly stronger. Only LOC-S5's substring narrowing is a minor relaxation
(finding 1).

### Memory, Bounds & Secrets
Audit line fields unchanged (fixed vocabulary, credential hash prefix as before); locate audit
still logs only the outcome word. PASS.

### Supply Chain & Automation
No new external dependency; `Cargo.lock` only adds the two workspace packages. PASS.

### English-Only Policy
No non-ASCII French text in changed files; docs and comments in English. PASS.

Verification run (shared target, under the build lock): `soos-locate-types`, `soos-locate`,
`soos-companion-audit` tests; `soos-remote --test it -- audit locate` (23 passed);
`--test log_filter_tests` (1 passed); invariants `loc` 216, `spl` 29, `rmc` 71, `rcat` 1,
`roa` 5, `rng` 28, `rlc` 12, `ia1` 20, `rbs` 7, `forbid_unsafe` 7, `workspace_tree` 3,
`crate` 117: all green.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in d358da98]** `tests/invariants/src/remote_locate_contract.rs` — LOC-S5
  matched `soos_locate::` only. It is now word-bounded (`names_soos_locate`) and pinned by
  planted fixtures.
- **[SUGGESTION]** `crates/locate-types/src/lib.rs:130` — `LocateOutcome::of<T>` maps any `Ok`
  to `Answered`; harmless (only the audit word) and documented, but a future caller could pass
  a non-fix result. Acceptable as is.

## 5. Final Verdict

**VERDICT: APPROVED**
