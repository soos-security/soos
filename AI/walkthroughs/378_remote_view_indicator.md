# Walkthrough 378 — On-screen "remote camera view" indicator on the lock screen (first slice)

- **Date**: 2026-12-12
- **Issue**: GitHub #763 (follow-up of #591 `RCAM-01` and #595 `RCAMC-01`) — **Branch**: `feat/remote-view-indicator-slice`
- **Owner decisions**: 2026-12-10, #591 Q2 a (indicator on by default, separate issue), Q3 a (no push at view start),
  #595 Q1 a / Q4 a (no daemon-side lock rule; the indicator covers the unlocked case)
- **ADR**: 2026-12-12 "On-Screen Remote View Indicator" (amends ADR 2026-10-13 "Read-Only Lock-Screen State Channel")
- **Matrix criteria**: RVI1–RVI7 (new); LKS2 and LKS14 annotated

## 1. Context

The camera LED is not a reliable sign of a `soos-remote` live camera view: presence auto-unlock keeps the camera on at
a locked, lit screen, and some infrared sensors have no LED. The owner chose an on-screen indicator, on by default, in a
separate issue. This first slice carries the flag from the daemon to the two lock-screen adapters the owner's machines
use (swaylock-plugin widget, hyprlock labels).

## 2. What changed

- **Protocol** (`crates/protocol/src/types.rs`): `LockStateResponse` gains `remote_view: bool`, one raw byte after
  `sequence`; `LOCK_STATE_RESPONSE_MAX_PAYLOAD` becomes 13. The strict codec refuses any byte other than `0`/`1` and the
  former three-field payload.
- **Daemon** (`crates/daemon/src/lock_state.rs`, `dispatcher.rs`): the shared `LockStateBoard` holds one device-wide
  monotonic stamp. The preview path stamps it for an admitted `RemoteCompanion` request with a camera pipeline, before
  any pixel is read. `LockState` answers `remote_view_active(now)` (true up to `REMOTE_VIEW_HOLD_MS` = 5 s after the
  last stamp) beside the snapshot of a UID with a local seat session; every neutral answer carries `false`.
- **`soos-lockstatus`**: `LockView::remote_view`; the v1 cache record gets an optional trailing `remote_view` field;
  `--once` appends `◉  Remote camera view` (label), `◉` (glyph) or the words (text, alone while idle).
- **`soos-lock-widget`**: a second, motionless line "Remote camera view" in amber (`palette::REMOTE_VIEW`) below the
  scan label; glyphs `R`, `m`, `v`, `w` added to the bitmap font; `Layout::remote_top` and a taller widget box.
- **Docs**: `Docs/IPC_PROTOCOL.md` (field, bound), `Docs/DAEMON.md` §7 (flag, constant), `Docs/LOCKSCREEN_WIDGET.md`
  §2.1 and §7 (rendering, cache record), `Docs/REMOTE_COMPANION.md` section 2f "Awareness" and the known limits.

## 3. Decisions taken under the owner's standing instruction

1. **Device-wide flag**: one camera, so every local user's lock screen shows any view; per-UID scoping would hide
   another user's view from the person at the screen. The flag carries no UID, path or passkey.
2. **Stamp on admission, before the frame**: the flag is set before the first frame is captured, so an adapter shows
   it within one of its poll intervals of the view start (wording corrected by walkthrough 382); refused requests never
   stamp.
3. **Hold 5 s**: five frame intervals at the slowest companion rate (1 fps), half the default 10 s camera idle timeout.
4. **Same protocol version**: the three binaries ship together; a mismatch fails closed (unavailable renders Idle).
5. **`--watch` JSON unchanged for now**: the GNOME Shell extension accepts exactly three keys, and its change set may not
   touch `crates/lockstatus/` (`test_lkg7_…`). The key is added after the extension accepts it.

## 4. Test changes to existing tests

- `soos-protocol::lock_state_tests::test_lks_response_payload_is_bounded`: the bound assertion `12` became `13` and the
  tight-bound literal sets `remote_view: true` (the issue requires the flag in the lock-state snapshot).
- `soos-invariants::lock_state_contract::test_lks_lock_state_response_has_only_coarse_fields`: the pinned field list
  gains `remote_view` (same reason); the forbidden-word check is unchanged and still applies to it.
- Setup only, assertions unchanged: every `LockStateResponse`, `LockView` and `FrameSpec` struct literal in existing
  tests gained the new field (`false` / `""`), and the lockstatus mock daemon gained an `AnswerRemoteView` behaviour.

## 5. Remaining work on #763

- GNOME Shell extension: accept and render an optional `remote_view` key (extension-only change set).
- `soos-lockstatus --watch`: then emit `"remote_view":true`.
- Unlocked session: an indicator in `soos-gui` or a desktop notification while a view runs with
  `camera_view_unlocked = true`.

## 6. Verification

`cargo fmt --all -- --check`; `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` limited by
the speed-mode rule to the touched crates; `cargo test --locked --all-features` for `soos-protocol`, `soos-daemon`,
`soos-lockstatus`, `soos-lock-widget` and `soos-invariants`.
