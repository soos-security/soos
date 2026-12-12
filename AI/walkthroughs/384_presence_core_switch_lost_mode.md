# Walkthrough 384 — Kill Switch and Lost-Mode Latch Join `soos-presence-core` (Follow-up of PR 10)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), follow-up of PR 10 (merged as #784) — **Branch**:
  `chore/presence-core-switch-lost-mode-slice`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4 and 6 (PR 10 row: `switch` and `lost_mode` belong
  to the presence core)
- **ADRs**: 2026-12-12 "Extraction of `soos-presence-core` From `soos-daemon`" (item (1) deferred this move) and
  2026-12-12 "Kill Switch and Lost-Mode Latch Join `soos-presence-core`" (the decisions of this change)
- **Matrix criteria**: SPL17 extended; PAU4, PAU9 and PPHY-02 evidence unchanged (same test names, new crate)

## 1. Context

PR 10 moved the presence state into `soos-presence-core` but kept the kill switch and the lost-mode latch in the
daemon: `LostMode::arm` returned `DaemonError`, which `dispatcher.rs` stores as is, and an open pull request (#782)
changed that file. #782 has merged, so the two modules and the suite that imports `PresenceSwitch` move now, with the
one-line error conversion in the dispatcher.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/daemon/src/presence/switch.rs` | `crates/presence-core/src/switch.rs` | the two `use` lines (`super::` → `crate::`) and a module-doc paragraph |
| `crates/daemon/src/lost_mode.rs` | `crates/presence-core/src/lost_mode.rs` | `DaemonError` → `PresenceError` (`arm`), two doc links, a module-doc paragraph |
| `crates/daemon/tests/it/presence_display_tests.rs` | `crates/presence-core/tests/it/presence_display_tests.rs` | the `use` lines only (`soos_daemon::presence` → `soos_presence_core`) |

In the core, `lib.rs` declares `pub mod lost_mode;` and `pub mod switch;` and `PresenceError` gains
`Io(#[from] std::io::Error)` with the message `I/O error: {0}` of `DaemonError::Io`. In the daemon, `presence/mod.rs`
re-exports `switch` with the other moved modules, `lib.rs` re-exports `soos_presence_core::lost_mode`, `error.rs` maps
`PresenceError::Io` to `DaemonError::Io`, and `dispatcher.rs` stores the arm error with `Some(err.into())`. The
dead-man rule, `main.rs`, the worker and the shared test helpers compile unchanged through the re-exports. No
dependency table changes.

## 3. Invariants

- `crate_split_contract::test_spl17_presence_core_has_no_bus_or_runtime`: `switch` joins `PRESENCE_CORE_MODULES`
  (moved, declared by the core, re-exported by the daemon); `lost_mode.rs` must live in the core and be re-exported by
  `crates/daemon/src/lib.rs`; `presence_display_tests` joins `PRESENCE_CORE_MOVED_SUITES`; the `Io` variant, its
  message and its mapping arm are required; the dispatcher must store the arm error with `.into()`.
- Path migrations, same property on the new file: `face_service_scope_contract` (the PAM-02 fail-closed flag probes
  of `PresenceSwitch::is_engaged` and `LostMode::is_engaged`, the PPHY-02 "no `/etc/soos`" check) and the known
  readers of `presence.disable` in `setup_contract`.
- `presence_unlock_contract`: the latch is now inside the presence family. `test_pau_presence_code_never_writes`
  pins its write surface (exactly `.write(true)` and `.create_new(true)`, the create-new open of `LostMode::arm`, and
  none of the other forbidden writes), and `test_pau_new_modules_never_unwrap_or_expect` reads its production part only
  (its unit tests stay in its `#[cfg(test)]` module). Every other presence file is scanned exactly as before.
- `AI/VERIFICATION_MATRIX.md` FSS7 cites the latch's unit tests at `crates/presence-core/src/lost_mode.rs`.

## 4. Test counts (SPL6)

`cargo test --locked -p soos-daemon -p soos-presence-core --all-features -- --list`, before (`origin/main`
`fc0a87de`) and after:

| Binary | Before | After |
|---|---:|---:|
| `soos-daemon` lib unit tests | 14 | 4 |
| `soos-daemon` `tests/it` | 859 | 846 |
| `soos-presence-core` lib unit tests | 0 | 10 |
| `soos-presence-core` `tests/it` | 73 | 86 |
| total of both packages | 1,028 | 1,028 |

The same test names before and after. The daemon still has 20 integration test binaries (`tests/it` plus the 19 of
the allow-list).

## 5. TDD

Red: the extended SPL17 check and the migrated paths read `crates/presence-core/src/{switch,lost_mode}.rs` and the new
`Io` mapping, and fail on `origin/main`. Green after the move, the re-exports and the `.into()`:
`cargo test --locked -p soos-presence-core -p soos-daemon --all-features`, `cargo test --locked -p soos-invariants
--all-features`, `cargo fmt --all -- --check` and `cargo clippy` of the three packages with `-D warnings`. The full
workspace gate runs in CI (owner decision: speed mode).

## 6. Remaining

PR 9 of spec section 6 (`soos-password-alerts`, open as #787) and the owner-laptop timings (SPL10). GitHub #671 stays
open.
