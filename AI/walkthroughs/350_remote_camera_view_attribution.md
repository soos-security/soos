# Walkthrough 350 — Attributed camera view audit lines

- **Date**: 2026-12-11
- **Issue**: GitHub #591 (review finding RCAM-01, severity LOW, tracking #477, batch 4 #481; no backlog id) — **Branch**: `fix/remote-camera-led-presence`
- **Owner decisions** (2026-12-10): Q1 a (make the small audit change now, close #591 and open a separate feature
  issue for the on-screen indicator), Q2 a (the indicator is enabled by default, in that separate issue: #763),
  Q3 a (no Web Push at view start), Q4 a (add the passkey fingerprint and the path class to the `camera view
  started` / `ended` lines)
- **ADR**: 2026-12-11 "Attributed Camera View Audit Lines and an On-Screen Indicator Follow-Up" — **Matrix criteria**: RCAT1–RCAT4

## 1. Context

The live camera view of `soos-remote` named the camera LED and the journal as its awareness signals. The LED carries
no information while presence auto-unlock keeps the camera awake at a locked, lit screen; the documentation says so
since #660. The journal lines `camera view started` and `camera view ended` were fixed text: the owner could not
tell later which passkey, over which path, watched the PC. Only the separate `camera view authorized` line, written
when the start assertion is accepted, carried that, and a token reserved by it is not always redeemed.

## 2. Change

- `crates/remote/src/camera_slot.rs`: new `ViewAttribution { class, credential_hash }` with a redacted `Debug`.
  `ViewSlot::reserve` takes it and keeps it in the `Pending` state; `ViewSlot::begin` copies it into the returned
  `ViewTicket`. It is never compared when a stream request redeems the token (`ViewOwner` still decides that).
- `crates/remote/src/server.rs`: `camera_start` builds the attribution from the request's path class and the
  verified `CameraView` assertion (`Verified::credential_hash`) and reserves the slot with it. The stream handler
  hands the ticket to `ViewGuard::new`.
- `crates/remote/src/camera.rs`: `ViewGuard` keeps the attribution. `set_shown` now writes the `camera view started`
  line itself (once), and `Drop` writes `camera view ended` with the same fields, so every exit path (stop, maximum
  duration, client close, write failure, session expiry, unlock, kill switch, shutdown, panic) is attributed.
- `crates/remote/src/audit.rs`: `camera_view_started(path, credential_hash)` and `camera_view_ended(path,
  credential_hash)` use the existing attributed field set (`message`, `path`, `credential`) and `emit_attributed`,
  which prints only the 8-hex prefix of SHA-256(credential id), the value `soos-remote passkeys list` shows.
  `camera view refused` stays field-less.
- Docs: `Docs/REMOTE_COMPANION.md` audit table (two new rows, the "stays field-less" remark removed), section 2f
  "Awareness" (what the lines carry, the indicator follow-up #763) and the known-limits list. ADR added; matrix rows
  RCAT1–RCAT4.

A journal line now reads, for example: `INFO soos_remote::audit: camera view started path="funnel"
credential="3f9a0c11"`.

## 3. Tests

- `camera_server_tests::test_rlc_camera_audit_lines` (amended, RCAT1): the started and ended lines end with exactly
  the tailnet path and the owner's fingerprint; the refused line still carries no field.
- `camera_server_tests::test_rcat_funnel_view_lines_are_attributed` (new, RCAT2): a Funnel view's lines carry
  `path="funnel"` and the fingerprint and no session cookie, token, credential id or client address.
- `camera_slot_tests::test_rcat_ticket_carries_the_reservation_attribution` (new, RCAT4); the other slot tests pass
  an attribution to `reserve` (setup only, no assertion changed).
- `remote_reach_contract::test_rcat_camera_view_lines_are_attributed` (new invariant, RCAT3): function signatures,
  no bare call site, the documented table rows.

All four failed before the change (compile error or the attribution assertion) and pass after it.

## 4. Security notes

- Logged: the path class word and a 32-bit prefix of a hash of the credential id, the same values the other
  attributed lines already carry. Never logged: the credential id, the web-session hash, the view token, the stream
  path, the client address, pixels.
- The attribution does not take part in authorization: matching a stream request to its reservation is unchanged.
- No Web Push was added (owner decision Q3, ADR 2026-10-07 item (8)).

## 5. Follow-up

- GitHub #763: on-screen "remote view active" indicator on the lock widget, `soos-lockstatus` and `soos-gui`,
  enabled by default (owner decision Q2 a). It also covers the awareness gap left by #595.
