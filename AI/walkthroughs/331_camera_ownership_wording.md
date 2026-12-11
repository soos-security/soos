# Walkthrough 331 — The daemon holds the camera exclusively only while it streams

- **Date**: 2026-12-11
- **Issue**: GitHub #565 (review finding PLOC-02, severity LOW, tracking #477; no backlog id) — **Branch**: `fix/camera-ownership-wording`
- **Owner decisions (2026-12-10)**: Q1 a (documentation only, no udev rule), Q2 a (reword the `AGENTS.md` "Camera" line with an ADR), Q3 not applicable, Q4 a (journal warning on an `EBUSY` resume, no `/proc` scan), Q5 a (invariant: no sole-ownership claim)
- **Matrix criteria**: COW1–COW8

## 1. Context

`AGENTS.md` and `AI/ARCHITECTURE.md` said the root daemon is the exclusive / sole owner of `/dev/video*`. Nothing
enforces that outside the daemon's own cgroup: soos ships no udev rule for video nodes, so the distribution defaults
(`root:video 0660` plus the systemd `uaccess` ACL of the active seat user) apply, V4L2 descriptors survive a seat ACL
move, and the daemon releases the device on auto-standby. Another seat user or a `video` group member can therefore
stream the camera while the daemon is idle, or keep it busy so face authentication, presence unlock, evidence capture
and the remote camera view fail closed. Password authentication is unaffected; nothing is ever granted.

## 2. Change

- Wording (`AGENTS.md`, `AI/ARCHITECTURE.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`):
  among soos components the daemon is the only one that opens the camera while it runs, and it holds it exclusively
  only while it streams; other seat users and `video` members can still open it.
- `Docs/DAEMON.md` §6.3 "Camera Ownership and Foreign Holders": guarantees, residual, consequence, journal warning,
  mitigation and why no udev rule ships.
- `crates/camera-v4l/src/v4l_impl.rs`: `StandbyResume` marks a wake from auto-standby until the device streams again;
  `device_busy_warning` builds the `EBUSY` log line. A busy resume names the auto-standby resume, the possible foreign
  holders and the fail-closed effect; any other `EBUSY` logs a plain line that no longer claims the daemon must be the
  only owner. Journal only: no `/proc` scan, no GUI, `soos-admin status` or companion report.
- ADR 2026-12-11 "The Daemon Holds the Camera Exclusively Only While It Streams" in `AI/DECISIONS.md`.

## 3. Tests

- `crates/camera-v4l/src/v4l_impl.rs` unit tests COW5–COW7 (message content, plain line outside a resume, lifetime of
  the resume context). Red phase: `device_busy_warning` and `StandbyResume` did not exist.
- `tests/invariants/src/camera_ownership_contract.rs` COW1–COW4 and COW8 (no sole-ownership claim in the living
  documents, scoped wording, ADR, daemon documentation, supervisor helper). Red phase: all five failed on `origin/main`.

## 4. Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked -p soos-camera-v4l -p soos-invariants --all-targets --all-features -- -D warnings`
- `cargo test --locked -p soos-camera-v4l --all-features`
- `cargo test --locked -p soos-invariants --all-features`

The full workspace test gate runs in CI.
