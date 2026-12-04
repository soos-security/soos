# Walkthrough 290 — Setup Turns Funnel On Only Behind a Verified `tailscaled`

- **Date**: 2026-12-04
- **Issue**: GitHub #628 `SETB-04` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/setup-funnel-version-gate`
- **ADR**: "[2026-12-04] Setup Turns Funnel On Only Behind a Verified `tailscaled`" (owner
  decision of 2026-12-04)

## 1. Context & Objectives

The Tailscale 1.102.4 floor was only a warning printed at the end of setup, after
`allow_funnel = true` was written and `soos-remote` started. Behind an older (or silent)
`tailscaled`, a forged `Tailscale-User-Login` header might reach the companion from the
Internet.

## 2. Changes

- `scripts/setup.sh`: `tailscale_recent_enough` moves next to the feature resolution, and
  `tailscale_below_floor` (an installed daemon older than the floor or with no readable version;
  not installed and the early option check are not gated) makes `resolve_features` resolve
  `allow_funnel` to `false` with a plan note, unless `--funnel on` is given or the file already
  holds `allow_funnel = true`. `camera_view_funnel` follows through its existing prerequisite.
- `AI/DECISIONS.md`: the ADR with the owner's three choices; `Docs/REMOTE_COMPANION.md`.

## 3. Tests

`tests/invariants/src/setup_user_phase_contract.rs` (appended): an old daemon writes Funnel off
and says why, `--funnel on` forces it on; an existing Funnel is kept when the daemon later
reports an old version. The first failed before the change; every other setup contract passes.
