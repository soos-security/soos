# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/presence-core-switch-lost-mode`
- **Base (merge-base)**: `fc0a87de`
- **Reviewed-Diff-Fingerprint**: `e2b1ded06085cf2c2912a67d1e44540fb3f5b33319f83f97c50eabbfb754c960`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/384_presence_core_switch_lost_mode.md`, `Docs/DAEMON.md`,
  `Docs/PRESENCE_CORE_CRATE.md`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/error.rs`,
  `crates/daemon/src/lib.rs`, `crates/daemon/src/presence/mod.rs`, `crates/daemon/tests/it/main.rs`,
  `crates/presence-core/src/lib.rs`, `crates/daemon/src/lost_mode.rs` → `crates/presence-core/src/lost_mode.rs`,
  `crates/daemon/src/presence/switch.rs` → `crates/presence-core/src/switch.rs`,
  `crates/presence-core/tests/it/main.rs`,
  `crates/daemon/tests/it/presence_display_tests.rs` → `crates/presence-core/tests/it/presence_display_tests.rs`,
  `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/face_service_scope_contract.rs`,
  `tests/invariants/src/presence_unlock_contract.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

Pure relocation (GitHub #671, follow-up of PR 10): the presence kill switch and the lost-mode latch
move into `soos-presence-core`, the daemon re-exports both at their former paths, and
`LostMode::arm` now returns `PresenceError::Io` (same `I/O error: {0}` message) mapped back to
`DaemonError::Io`. The latch's open flags, mode, error classification and the dead-man rule are
unchanged. The one sensitive test change, the C8/PAU29 "presence never writes" scan, is not a
weakening: on `origin/main` the latch lived at `crates/daemon/src/lost_mode.rs`, outside
`PRESENCE_FAMILY_SRC_DIRS` (`crates/daemon/src/presence`, `crates/presence-core/src`), so it was
never scanned; it is now scanned with every forbidden pattern except its two exact arm lines, which
are pinned by an `assert_eq!`. Net effect is stricter coverage. This is the second pass: the two
record MINORs of the first pass are resolved by `docs: fix the lost-mode move records`; one MINOR
stays open as a known limitation, plus one SUGGESTION.

## 2. Test Changes (mechanical listing, with justification)

- `crates/daemon/src/lost_mode.rs` inline `#[cfg(test)]` module (10 tests incl. one proptest):
  listed as removed by the patch, reappears verbatim in `crates/presence-core/src/lost_mode.rs`
  (rename; only `use`/doc lines changed in the production part; test module unchanged). Justified: move.
- `presence_display_tests.rs` (13 `#[test]`): moved; diff is only the three `use` lines
  (`soos_daemon::presence` → `soos_presence_core`). Assertions unchanged. Justified: move.
- `crate_split_contract.rs` SPL17: `switch` moves from the "stays" list to `PRESENCE_CORE_MODULES`;
  the "lost_mode stays in the daemon until a follow-up" assertion is replaced by the inverse
  (must be in the core, daemon must re-export, no `pub mod lost_mode;` in the daemon); the `Io`
  variant and mapping are added to the variant/mapping checks. The old assertion encoded a
  temporary state that this issue ends; the replacement is at least as strict. Justified by #671.
- `face_service_scope_contract.rs`, `setup_contract.rs`: path re-pointing only; same probes, same
  needles. Justified: move.
- `presence_unlock_contract.rs`: see Test Integrity below. No assertion removed; checks added.
- No new `#[ignore]`, `should_panic`, tolerance or `cfg(any())` escape hatches.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `LostMode::arm`: `OpenOptions::new().write(true).create_new(true).mode(LOST_MODE_FLAG_MODE)`,
  `AlreadyExists` → `AlreadyArmed`, other → error: identical to `origin/main`. `create_new`
  (O_CREAT|O_EXCL) still refuses to follow a symlink at the final component. PASS.
- `is_engaged` fail-closed probe and `PresenceSwitch` unchanged apart from `use` lines
  (`super::{GLOBAL_DISABLE_FLAG, PRESENCE_DISABLE_FLAG}` → `crate::{…}`, same constants). PASS.
- Dead-man rule (`crates/daemon/src/dead_man.rs:174`) untouched; on error it still returns `true`
  (fail closed); `warn!(error = %err)` displays `I/O error: …` exactly as `DaemonError::Io` did. PASS.
- Dispatcher (`crates/daemon/src/dispatcher.rs:2084`): `Some(err.into())` yields
  `DaemonError::Io(e)`, the same variant as before; response stays `Unavailable/InternalError`. PASS.
- `From<PresenceError> for DaemonError` is exhaustive (no wildcard), so a future variant forces a
  mapping decision. PASS.
- Re-exports keep `soos_daemon::lost_mode` and `soos_daemon::presence::switch`; external consumers
  (`face_service_scope_tests`, `dead_man_rule_tests`) compile unchanged. PASS.
- `soos-presence-core` gains no dependency (thiserror/tempfile/proptest already present). PASS.

### PAM Concurrency & Deadlines
- `crates/pam` not touched. PASS (N/A).

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in production; no error path converted to Allow. The
  dispatcher's `Verdict::Allow` for a successful arm is pre-existing and unchanged. PASS.

### Test Integrity & Anti-Weakening
- Question: was the latch scanned by C8/PAU29 on `origin/main`? There,
  `test_pau_presence_code_never_writes` iterates `presence_family_rust_files()` =
  `PRESENCE_FAMILY_SRC_DIRS` = `crates/daemon/src/presence` + `crates/presence-core/src`. The latch
  was at `crates/daemon/src/lost_mode.rs`: not scanned. Same for the PAU "no unwrap" scan
  (`presence_and_consensus_sources` = family + `consensus.rs`). The exemption removes no previous
  coverage.
- Narrowness: the skip applies only when `rel == "crates/presence-core/src/lost_mode.rs"` and the
  line contains `.write(true)` or `.create_new(true)`; the collected trimmed lines must equal
  exactly `[".write(true)", ".create_new(true)"]`. Tried: (a) another presence file adding
  `.write(true)` → still fails (rel differs); (b) a second `.create_new(true)` in the latch → third
  entry, `assert_eq!` fails; (c) `.write(true).truncate(true)` on one line in the latch → trimmed
  line differs, fails; (d) `remove_file(`, `fs::write(`, `set_permissions(` etc. in the latch →
  still forbidden. Every other file goes through `presence_production_part` unchanged (identity),
  so its scan is identical to `origin/main`.
- The alternative (exclude lost_mode.rs from the family and keep a dedicated latch check) would
  give no more coverage than main had (none); the chosen design is stricter.
- Residual gap: open MINOR finding 1 (first-`#[cfg(test)]` cut).
- Test counts: not executed by this reviewer (a build holds the lock); a static count agrees with
  the walkthrough table: 10 latch unit tests and 13 display tests move from `soos-daemon` to
  `soos-presence-core`, total 1,028 before and after. The coordinator reports `soos-invariants`
  green (1,302) on this HEAD.

### Memory, Bounds & Secrets
- No allocation, logging or secret-handling change; latch file mode constant unchanged. PASS.

### Supply Chain & Automation
- No `Cargo.toml`, `Cargo.lock`, `deny.toml`, workflow or script change. PASS (N/A).

### English-Only Policy
- All code, comments and records in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — open, known limitation]** `tests/invariants/src/presence_unlock_contract.rs:293` —
  `presence_production_part` cuts the latch at the **first** `\n#[cfg(test)]`, whereas
  `production_part` (line 68) only treats a **trailing** `#[cfg(test)] mod` as test code (auditor
  T5). A non-trailing `#[cfg(test)]` item placed after `LostMode::arm` would hide later production
  writes/unwraps in the latch from both scans. Plain reuse of `production_part` does not work here:
  the latch's test module has an `#[allow(...)]` attribute between `#[cfg(test)]` and `mod tests`,
  so it is not recognised (an attempt failed two invariants and was reverted). A follow-up fix must
  skip attributes before the `mod` keyword. Not a weakening relative to `origin/main` (latch never
  scanned there), hence MINOR.
- **[RESOLVED]** `AI/DECISIONS.md:263`, walkthrough 384 — the records no longer claim SPL17 checks
  the dispatcher's `.into()` (now stated as compiler-enforced), and both name the actual branch
  `chore/presence-core-switch-lost-mode`.
- **[SUGGESTION]** The exemption pins the two lines anywhere in the latch's production part, not
  specifically inside `LostMode::arm`; scoping it with an `item_body`-style extraction would make
  "in LostMode::arm" mechanically true.

## 5. Final Verdict

**VERDICT: APPROVED**
