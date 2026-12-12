# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/presence-absence-lock`
- **Base (merge-base)**: `be2b0c4a`
- **Reviewed-Diff-Fingerprint**: `fbba3c45be8209dc899015a4646ed2d9b38b765ed1d7a1c173d25102f081ca18`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_presence_absence_lock.md`,
  `AI/walkthroughs/408_presence_absence_lock.md`, `Cargo.lock`, `Docs/DAEMON.md`,
  `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`,
  `crates/admin-cli/src/presence_mode.rs`, `crates/admin-cli/tests/status_tests.rs`,
  `crates/daemon/src/config.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/presence/logind.rs`,
  `crates/daemon/src/presence/mod.rs`, `crates/daemon/src/presence/worker.rs`,
  `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/daemon/tests/common/mod.rs`,
  `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/presence_absence_lock_tests.rs`,
  `crates/presence-core/src/absence_lock.rs`, `crates/presence-core/src/lib.rs`,
  `crates/presence-core/tests/it/absence_lock_tests.rs`, `crates/presence-core/tests/it/main.rs`,
  `tests/invariants/src/absence_lock_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

This is the second review of GitHub #811, the opt-in maximum security mode (`[presence] absence_lock`).
The branch was rebased onto `be2b0c4a` (#816).

The first review (fingerprint `df3e362c…`) raised one MAJOR and two MINOR findings. All three are fixed:
- **MAJOR, per-user presence opt-in ignored.** `absence_sample` now returns `Err((PresenceNotEnabled, false))` before the template read and before any lid, camera or inference access.
- **MINOR, typo guard.** The key-typo guard is now ASCII case-insensitive and also catches keys containing `absen`. It walks every table, allows only `presence.absence_lock` and `presence.absence_lock_delay_s`, and runs before the typed parse. The daemon and `soos-admin` apply the same rule.
- **MINOR, lock log.** The outcome log distinguishes three cases: nothing to lock, all sessions asked, and partial failure (the failed count is now logged).

The rest of the design is unchanged from the first review and still holds:
- **No unlock path:** the watch never unlocks.
- **No authentication side effects:** no rate-limit attempt, no back-off record, no lock-screen publication.
- **Bounded locking:** the lock action is bounded and goes through the single `LockSession` literal.
- **Off is unchanged:** with the mode off, the tick is the pre-#811 skip.

Tests run (through the build lock, shared target):

| Suite | Filter | Result |
| --- | --- | --- |
| `soos-daemon --test it` | `absence` | 31 passed |
| `soos-daemon --test it` | `config` | 108 passed |
| `soos-invariants` | `abl` | 85 passed |
| `soos-admin-cli --test status_tests` | — | 6 passed |
| `soos-presence-core` | — | 10 + 96 passed |

## 2. Test Changes

The mechanical listing from `target/candid_diff.patch` finds:
- no removed or changed `assert`, `#[test]` or `#[tokio::test]` line;
- no `#[ignore]`, `should_panic`, tolerance or epsilon;
- no inline `mod tests` change.

**Test files touched, compared with `main`:**
- `crates/admin-cli/tests/status_tests.rs`: ABL7 tests appended. The invalid-settings list now also holds four refusal cases:
  - a mixed-case key;
  - a key containing `absen`;
  - the key at the root;
  - the key in `[pipeline]`.
- `crates/daemon/tests/common/mod.rs`: fixture only. `MockPresenceLogind` gains `request_lock` and lock counters. No assertion changed.
- `crates/daemon/tests/it/main.rs`, `crates/presence-core/tests/it/main.rs`: module registration only.
- `tests/invariants/src/lib.rs`: the `absence_lock_contract` module was registered. The rebase reordered it next to `remote_locate_contract` (#816), and that module's text is unchanged.
- New suites:
  - `crates/daemon/tests/it/presence_absence_lock_tests.rs`, which adds `test_abl2_typo_guard_is_case_insensitive_and_table_aware` and `test_abl6_owner_without_presence_opt_in_is_not_watched`;
  - `crates/presence-core/tests/it/absence_lock_tests.rs`;
  - `tests/invariants/src/absence_lock_contract.rs`.

**The ABL8 mirror assertion edit** is in the branch's own new contract file, so it does not appear as a removal against `main`. The old check was `admin.contains("key.starts_with(\"abs\")")`. The new checks are stricter:
- the `ABSENCE_LOCK_KEY_STEM` constant exists;
- `to_ascii_lowercase()` appears in both the daemon and the admin copies;
- the admin copy contains the full `starts_with("abs") || contains("absen")` rule.

No pre-existing assertion was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Opt-in placement. PASS.** I followed the call path in `crates/daemon/src/presence/worker/absence_lock.rs`:
1. `absence_watch` touches no camera, store or D-Bus before calling `absence_sample`. It only does `watch_target` (on the snapshot already read), a clock read, `follow` and `sample_due`.
2. The first statement of `absence_sample` is the `presence_enabled(uid)` check.
3. Only after that check come the template `get`, the lid read, the inference-demand check, the camera trust check and the camera wake.

The not-opted-in result carries `keep = false`, so the period is forgotten and the owner is never sampled. The new test runs 8 ticks over 24 s on the mock clock and asserts:
- every tick returns `Skipped(PresenceNotEnabled)`;
- zero camera wakes, captures and inferences;
- zero lid reads and zero lock calls;
- no unlock.

This test would fail against the pre-fix code, which went on to the template read and the camera. The opt-in is read on each tick, but it is a cheap store read and it is the same per-tick cost as `select()` on the scan path.

**Table walk cannot reject legitimate configuration. PASS.**
- `DaemonConfigFile` has no free-form map tables: every table has fixed fields, and `[camera]` is a `toml::Table` read for the fixed `ir_emitter` subtable.
- In `KNOWN_DAEMON_KEYS`, only `absence_lock` and `absence_lock_delay_s` start with `abs` or contain `absen`.
- No packaging, setup or script file writes such a key.
- Allowed paths are matched on the full dotted path, so `presence.absence_lock` is accepted only in `[presence]`.
- A TOML parse failure in the guard returns `Ok(())` and leaves the error to the typed parse, so the guard cannot mask a syntax error.
- Arrays of tables are not walked. `daemon.toml` has no array-of-tables section, so a key hidden there would reach only the generic unknown-key warning. This is negligible.
- A future key named `abs…` or `…absen…` anywhere would be refused. That is a deliberate constraint, and the ADR documents the rule.

**Moving the guard before the typed parse. PASS.**
- `[proximity]` uses `deny_unknown_fields`, and its error includes the source line, value included.
- Running the guard first removes that value echo. The test asserts that `"on"` is absent from the message for `[proximity] absence_lock = "on"`.
- The error names only the sanitized key path.

**Lock-outcome log. PASS.**
- `Ok((0, 0))`: logged at `info` as "already locked or gone, nothing to lock", and `fired` stays set.
- `Ok((asked, 0))`: logged at `warn` as before.
- `Ok((asked > 0, failed > 0))`: logged at `warn` with both counts and "not retried".
- Otherwise: `LockFailed`.
- No arm turns a failure into an unlock. Partial failure still counts as fired, consistent with "never retried for this absence".

**Rest of the design.** Unchanged and re-checked: the off branch is byte-identical (ABL3), the re-arm and hysteresis are correct, the period resets on any tick that does not reach the watch, and two UIDs at once means no watch. The walk-away lock (#814) interplay has no deadlock and no storm.

### PAM Concurrency & Deadlines

**PASS.** `crates/pam` is untouched.
- Samples run at background priority, with the interactive-demand check and preemption by PAM.
- Each sample is bounded by the decision budget and runs at most once per `scan_interval`.
- `post_scan_hold` is zero for `Watched`, because no attempt is recorded.
- The camera stays held for the whole unlocked session. This is documented as a cost in `Docs/DAEMON.md` §6.6 and ADR item (10); it does not change ADR 2026-12-11 (#565).

### Panic Safety & Fail-Closed

**PASS.**
- No new `unwrap`, `expect` or indexing in production code.
- The opt-in skip means no watch (privacy first). A user who wants the mode opts in through `soos-enroll presence on`, as the ADR and §6.6 now state.
- Every sample failure still counts as absence.
- The watch has no unlock call (ABL8). There is still exactly one `"LockSession"` literal.

### Test Integrity & Anti-Weakening

**PASS.** See §2. The new tests cover the three fixes and fail against the previous code:
- the opt-in test fails because the old code woke the camera;
- the typo-guard test fails because the old guard missed `Absence_Lock` and keys outside `[presence]`;
- the admin cases fail for the same reasons.

### Memory, Bounds & Secrets

**PASS.**
- The guard's recursion depth is bounded by the TOML nesting of a file already bounded by the config reader.
- The key path is sanitized before display, and values are never echoed.
- Logs carry the UID, the cause enum and counts only.
- The lock action is bounded at 3 s, each D-Bus call is bounded, and the session list is bounded.

### Supply Chain & Automation

**PASS.** The only dependency added is `toml` for `soos-admin-cli`, from the workspace and already in the lockfile.

### English-Only Policy

**PASS.**

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/config.rs` `refuse_absence_lock_keys_in`: the walk does not descend into arrays of tables.
  - `daemon.toml` has none today, so nothing is affected now.
  - If one is ever added, walk `Value::Array` entries that are tables too.
- **[SUGGESTION]** `crates/daemon/tests/it/presence_absence_lock_tests.rs` `test_abl2_typo_guard_...`: the integer cases pass `"\"on\""` as the "value must not be echoed" probe, but those TOML texts contain `8`.
  - The check is vacuous for those cases.
  - A probe of `"= 8"` would make it meaningful.
  - This does not block approval.

No CRITICAL, MAJOR or MINOR findings remain.

## 5. Final Verdict

**VERDICT: APPROVED**
