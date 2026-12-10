# Walkthrough 341 — Make `soos-gui` non-dumpable

- **Date**: 2026-12-10
- **Issue**: GitHub #552 (security review finding GUI-07, INFO; no backlog id) — **Branch**: `fix/gui-zeroize-face-frames`
- **Matrix criteria**: GND1–GND3

## 1. Context

The GUI worker keeps camera pixels in `Zeroizing` buffers, but every rendered preview frame and
every 112x112 aligned crop is copied by `egui::ColorImage::from_rgb` into an ordinary
`Vec<Color32>` and uploaded as a GPU texture. Those copies cannot be wiped. PR #722 documented the
residual (`Docs/GUI_APPLICATION.md` §2, invariant DRF4) and left the code part of #552 open: the
finding recommends `RLIMIT_CORE=0` and `prctl(PR_SET_DUMPABLE, 0)` at GUI start-up so a crash
cannot hand recent face frames to systemd-coredump, with a start-up test that the process is not
dumpable.

## 2. Change

- `crates/gui/src/process_guard.rs` (new, `#![forbid(unsafe_code)]`): `CoreDumpProtection` and
  `disable_core_dumps()`, the same shape as `soos_daemon::mlock` (#520) and
  `soos_remote::process_guard` (#593). It lowers the soft and hard `RLIMIT_CORE` to zero and
  clears the dumpable flag through the safe `nix` wrappers; it never fails the start.
- `crates/gui/src/main.rs`: the guard is the first statement of `main`, before the logger, the
  argument parser, the store, the camera and the window. An incomplete outcome is logged once at
  `warn` level after the logger is installed.
- `crates/gui/Cargo.toml`: `nix` gains the `process` and `resource` features (already enabled
  for the daemon, so `Cargo.lock` is unchanged).
- Docs: `Docs/GUI_APPLICATION.md` §3a (new) and the §2 residual sentence, which now limits the
  residual to swap; `Docs/MEMORY_PROTECTION_AND_SWAP.md` lists the GUI next to the daemon and the
  companion.

No ADR: this follows the finding's own recommendation and the existing pattern of the two other
processes that hold frames.

## 3. Audit notes

- No `unwrap`/`expect`, no `unsafe`, nothing logged but a fixed line.
- The zero hard `RLIMIT_CORE` is inherited by `pkexec` and `soos-enroll import`, which is wanted:
  `soos-enroll` holds the master key and templates too.
- A non-dumpable process keeps access to its own `/proc/self` entries (same thread group), so the
  `/proc/self/fd/<n>` reopening of `soos-camera-v4l` and `soos-enrollment-cli` is unaffected.
  Other processes of the same user can no longer read `/proc/<pid>` of the GUI or `ptrace` it under
  Yama scope 1. The one portal call of the GUI (the reduced-motion read, `Docs/UI_MOTION.md` §8)
  is a `Settings.ReadOne` (or `Read`) call and already falls back to `PortalPreference::Unavailable` on any error.
- Residuals: swap pages and hibernation images (as for the daemon); root can still read the
  process.

## 4. Tests

`crates/gui/tests/process_guard_tests.rs`:

- GND1: after `disable_core_dumps()`, `getrlimit(RLIMIT_CORE)` is `(0, 0)` and
  `prctl::get_dumpable()` is false; a second call is still complete.
- GND2: `is_complete()` is false when either layer failed.
- GND3: `main` calls the guard as its first statement, before `logging::init`, `GuiArgs::parse`,
  `resolve_gui_store` and `eframe::run_native`, and logs an incomplete outcome with
  `tracing::warn!`; the guard and `lib.rs` stay `#![forbid(unsafe_code)]` with no `libc` call.
