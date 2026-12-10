# Walkthrough 314 — Default ring volume 60 %

- **Date**: 2026-12-10
- **Issue**: GitHub #741 (no backlog id; follows #678, #737) — **Branch**: `feat/ring-default-volume`
- **Matrix criteria**: RNG19 (new); amendment of ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"

## 1. Context

After the PASS-style tone (#737) shipped, the owner rang the PC and found it too loud: the ring forces the output to
the phone slider value, and the slider defaulted to 100 %.

## 2. Change

`crates/ring/src/request.rs` `DEFAULT_VOLUME_PERCENT` 100 -> 60 (used by `RingRequest::default_request`, by
`soos-remote` for an absent `volume_percent` and in `GET /api/ring`); `crates/remote/assets/index.html` slider and
label start at 60. The range (1 to 100 %) and the tone are unchanged. The intruder alarm planned next rings at 100 %
on its own setting.

## 3. Tests

Owner-authorized migration of five assertions that pinned 100 (bound constants, default request, absent-field table,
route status document, web-app slider invariant); new invariant `test_rng_slider_starts_at_the_default_volume` reads
the constant and checks the slider and its label. A first grep missed three of the pinned assertions; the red run
surfaced them and they were migrated in a second test commit.
