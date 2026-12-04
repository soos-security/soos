# Walkthrough 289 — Setup Checks the Running `tailscaled` Version

- **Date**: 2026-12-03
- **Issue**: GitHub #630 `SETBC-01` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/setup-tailscale-daemon-version`

## 1. Context & Objectives

The Tailscale 1.102.4 floor (the release verified to strip client-supplied
`Tailscale-User-Login` and `Tailscale-Funnel-Request` headers) was compared with
`tailscale version`, the CLI client. The headers are stripped by the running `tailscaled`, which
keeps its old version after a package upgrade until it is restarted, so setup could report a
recent version while an old daemon was serving the companion.

## 2. Changes

- `scripts/setup.sh` `tailscale_version`: runs `tailscale version --daemon` (still a read-only
  `tailscale version` call) and returns the `Daemon:` line; `unknown` when the daemon does not
  answer (the companion guide then warns); a bare version line (a client without the
  Client/Daemon split) is kept as before.
- `scripts/install_remote.sh` and `Docs/REMOTE_COMPANION.md`: check the `Daemon:` line of
  `tailscale version --daemon`.

## 3. Tests

`tests/invariants/src/setup_tailscale_daemon_contract.rs` runs the function from setup.sh with a
stub `tailscale`: an old daemon behind a new client is detected, an unanswered daemon is
`unknown`, a bare version line is kept. The setup user-phase contracts (only `tailscale
version` ever runs) still pass.

## 4. Not in this change

Gating `allow_funnel` on the floor (GitHub #628 `SETB-04`) changes the setup plan and needs its
own change.
