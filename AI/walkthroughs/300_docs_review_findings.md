# Walkthrough 300 — Six documentation findings of the security review

- **Date**: 2026-12-10
- **Issues**: GitHub #495, #497, #546, #552, #586, #604 — **Branch**: `chore/docs-review-findings`
- **Matrix criteria**: DRF1 to DRF6

## 1. Context

The 2026-11-10 security review (tracking issue #477) left six INFO/LOW findings that are pure documentation
corrections. No behaviour changes; the only code touched is help text and printed guidance.

## 2. Changes

- **#495**: `Docs/NETWORK_LOCK.md` §6 adds the cheapest ways to take the companion offline (stop the user units,
  passwordless logind power-off) and the `49-polkit-pkla-compat.rules` ordering before `49-soos-network-lock.rules`.
- **#497**: README and the `test-pam` help say it is a real authentication attempt (camera, rate limits).
- **#546**: caveat in `Docs/DISTRIBUTION_DEPLOYMENT.md` and `packaging/pam/fedora/soos/README`: no secret reaches
  systemd-homed, ecryptfs or gnome-keyring on a face login.
- **#552**: `Docs/GUI_APPLICATION.md` states that `ColorImage` buffers and GPU textures cannot be zeroized.
- **#586**: `Docs/REMOTE_COMPANION.md` §8 and the Serve/Funnel guide of `scripts/setup.sh` require a dedicated
  Tailscale node name (the existing SRD7 wording is kept; a new line is added).
- **#604**: `Docs/REMOTE_COMPANION.md` §2d no longer promises summed counts and records the accepted residual (W-11).

## 3. Verification

`tests/invariants/src/docs_review_findings_contract.rs` (DRF1 to DRF6), `cargo fmt`, clippy on `soos-invariants`,
the `matrix_citations` and `walkthrough` invariants, `soos-admin-cli` tests.
