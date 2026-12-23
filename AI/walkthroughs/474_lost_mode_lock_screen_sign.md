# Walkthrough 474 — Lost mode: a steady sign on the lock screen, discreet by default

- **Date**: 2026-12-23
- **Issue**: GitHub #908 (PR 2 of 2; PR 1 was #910) — **Branch**: `feat/lost-mode-lock-screen-sign`
- **Spec**: `AI/architect_spec_lost_mode_v2.md` §8 — **Plan gate**: `AI/plan_evaluator_report.md`
- **ADR**: 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote Unlock", amendment "Lock-screen sign"
- **Matrix criteria**: LMS1–LMS10

## 1. Problem

Owner decision 4 of 2026-12-23: the lock screen may show that the PC is in lost mode, but only when
the owner turns the sign on. When on: a steady red frame, the line "Lost mode: password only" and an
optional contact line; never a strobe, never the lights, never the ring.

## 2. Design

- **Setting** in the root-owned `/etc/soos/daemon.toml`: `[lost_mode] lock_screen_sign` (default
  `false`) and `lock_screen_contact` (validated by `soos_protocol::types::lost_mode_contact_is_valid`).
- **Wire**: `RequestKind::LostModeSign = 9`, answered with `LostModeSignResponse { version,
  request_id, marker = 0x4C4D, show, contact }`. The marker keeps it disjoint from `Response`.
- **Daemon**: `handle_lost_mode_sign` after `SO_PEERCRED`, under the lock-screen quota;
  `LostModeSign::answer` (pure, `soos-presence-core`) shows only when armed and on. Read-only.
- **`soos-lockstatus --lost-mode`**: one bounded exchange, prints the sign or nothing, exit 0, quiet.
- **`soos-lock-widget`**: a sign poller thread every 2 s; a change forces a full repaint; the frame
  and the text stay above the alarm vignette. New glyphs: `L s p y : + 0-9`.
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §16 with the quickshell snippet for the owner's `mono-lock`
  and a hyprlock label; `Docs/IPC_PROTOCOL.md` §20; `Docs/DAEMON.md` keys and §3 row.

## 3. Tests

`crates/protocol/tests/lost_mode_sign_tests.rs` (LMS1–LMS2), `crates/lockstatus/tests/lockstatus_lost_mode_tests.rs`
(LMS3–LMS5), `crates/daemon/tests/it/lost_mode_sign_tests.rs` (LMS6–LMS7),
`crates/lock-widget/tests/lock_widget_lost_sign_tests.rs` (LMS8), `tests/invariants/src/lost_mode_sign_contract.rs`
(LMS9–LMS10). No existing test edited.

## 4. What the owner adds

Set `lock_screen_sign = true` (and optionally `lock_screen_contact`) in the NixOS daemon settings,
paste parts A and B of `Docs/LOCKSCREEN_WIDGET.md` §16.3 into `mono-lock`, rebuild, restart
`mono-lock.service`. Still open on #908: the dead-man rule on by default; persisting its countdown.
