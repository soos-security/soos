# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `feat/gui-brand-reveal`
- **Base (merge-base)**: `5c56aeb`
- **Reviewed-Diff-Fingerprint**: `1348cd0c2192a5a17fa79d18a3f25f7e2e62f247e9bfbc7aeacf07510c0f55d4`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_brand_reveal.md`,
  `AI/auditor_constraints_brand_reveal.md`, `AI/tester_contract_brand_reveal.md`,
  `AI/walkthroughs/294_gui_brand_reveal.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`,
  `Docs/GUI_APPLICATION.md`, `Docs/README.md`, `Docs/UI_MOTION.md`, `crates/brand-reveal/Cargo.toml`,
  `crates/brand-reveal/src/{geometry,lib,star,timeline}.rs`, `crates/brand-reveal/tests/{common/mod,geometry_tests,timeline_tests}.rs`,
  `crates/gui/Cargo.toml`, `crates/gui/src/{app,app/capture,header,lib,motion,onboarding_view,reveal,widgets}.rs`,
  `crates/gui/tests/reveal_tests.rs`, `tests/invariants/src/brand_reveal_crate_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

PR 2 of #709 adds the pure `soos-brand-reveal` crate (std only, `#![forbid(unsafe_code)]`, no dependency) and the
`soos-gui` driver `crates/gui/src/reveal.rs` that plays the V17 start-up reveal as an `Order::Tooltip` overlay. The app
is built unchanged underneath every frame; the only app-side changes are step 12 shape-range recording (inert outside
`Running`), the daemon-switch reveal knob, and `MotionControl::apply` returning `(prefs, pending)`. No GUI-unrelated
crate is touched; no PAM, daemon, IPC or secret-handling code is in the diff. No CRITICAL or MAJOR finding.

Re-review after merging `origin/main` 5c56aeb (serde/serde_core/serde_derive 1.0.229 -> 1.0.230 in `Cargo.lock`) as
`cb65557`: the frozen patch minus `Cargo.lock` is byte-identical to the previously reviewed diff (base `29de7cc`,
fingerprint `86c7d13f…`), and the branch's `Cargo.lock` delta against `5c56aeb` is still exactly the two hunks it was
before (the `soos-brand-reveal` 0.1.0 path package entry and the `soos-brand-reveal` dependency of `soos-gui`); only the
hunk context shifted. `Cargo.lock` keeps serde/serde_core/serde_derive 1.0.230 from main. Re-run: `cargo metadata
--locked` OK; `cargo test --locked -p soos-brand-reveal --all-features` 42/42; mechanical test-change listing unchanged
(no removed assertion, no new escape hatch).

Verified locally (nix toolchain 1.95; CI authoritative): `cargo test -p soos-brand-reveal --all-features` 42/42;
`cargo test -p soos-gui --no-default-features --features system-onnxruntime,readme-capture --test reveal_tests --test
readme_snapshots` 23/23 + 9/9 with the worktree clean afterwards (no screenshot regenerated);
`cargo test -p soos-invariants --lib brand_reveal` 10/10; clippy `-D warnings` on both crates clean.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Test files touched: `crates/brand-reveal/tests/{common/mod,geometry_tests,timeline_tests}.rs` (new),
  `crates/gui/tests/reveal_tests.rs` (new), `tests/invariants/src/brand_reveal_crate_contract.rs` (new),
  `tests/invariants/src/lib.rs` (additive: `"brand-reveal"` appended to `business_crates`, new `mod` declaration).
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` added/removed: **none**.
Every change is additive; no existing contract was modified or weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- State machine (`timeline.rs` `Reveal`): `start` only from `Waiting`, `cancel` only `Waiting -> Finished`, `skip`
  only `Running -> Finished`, `advance` clamps NaN/negative/inf and finishes at `REVEAL_TOTAL_S`; never replayed. PASS.
- Skip in `Waiting` routes to `cancel`, in `Running` to `skip`; both reach `finish()` (masks/contours/buffers freed). PASS.
- Hard cap (`reveal.rs:326-330`): accrues the unclamped `stable_dt` (egui 0.35 sets `stable_dt = unstable_dt` when an
  immediate repaint was requested, which the driver always does while running), so a slow renderer cannot stretch the
  12 s cap; pauses while `visible() == Some(false)`. `Waiting` is bounded by the motion portal deadline. PASS.
- Truth first: the daemon switch `toggle_switch(.., reveal_knob)` (`widgets.rs:1054-1069`) draws track only at k = 0
  (no knob, neutral `LINE` track) and otherwise moves the knob only from the track middle toward the *real* side, so it is
  never drawn on the side opposite to `position`; `position == None` keeps the indeterminate drawing; NaN/inf sanitised;
  `widget_info` reports the real position; `switch_knob()` is `None` once finished. A daemon state change mid-reveal is
  picked up the same frame (`x_real` follows `on`). PASS.
- Step 12 (`app.rs` `reveal_mark`/`reveal_block`/`apply_reveal_blocks`): recorded only while `Running`; ranges validated
  against `next_idx()` inside the same `graphics_mut` and the transform validated (finite, scale in
  `[depth_scale(0), 1]`) before `transform_range`. PASS.
- Splash is light only; `soos-gui` forces `ThemePreference::Light` (`theme.rs:313`), consistent with 12.1. PASS.

### PAM Concurrency & Deadlines
- Not touched (GUI only; no `crates/pam` change). N/A, PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect/panic!/unreachable!`; slice access through `.get(..n).unwrap_or(&[])`; `count_f32`, `mask_side`,
  `unit_byte` guard every cast with documented `#[allow(.., reason)]`. `transform_block` cannot index out of range.
  Mask side clamped to `[8, min(2048, max_texture_side)]`. No fail-open path exists (no authorization logic in scope). PASS.

### Test Integrity & Anti-Weakening
- See section 2. New tests are discriminating: e.g. `test_brv5_skip_press_hold_is_bounded` counts leaked events and
  clicks across four end conditions; `test_brv2_gui_toggle_switch_reveal_knob_is_sanitised` covers NaN/inf; BRV6 covers
  repaint after finish and stalled clocks. PASS.

### Memory, Bounds & Secrets
- Input that can never get stuck: while not finished, Key/Text/PointerButton/Paste/Copy/Cut/Ime are stripped and the
  overlay `Area` holds the pointer; after the skip only the skipping button is held, ended by release, `PointerGone`,
  `WindowFocused(false)`, button no longer down, or 1 s of input time (`reveal.rs:349-381`); keys are never held. PASS.
- Idle repaint budget: `paint()` returns before any `request_repaint*` once `Finished` (including the finishing pass);
  minimised = `request_repaint_after(100 ms)`. PASS.
- Per-frame allocation: contours flattened once at start; ring/trail/glint samples in fixed boxed buffers; the remaining
  per-frame `Vec`s (`reveal.rs:881`, `:932`, `:1153`) are the egui `Shape::line` / `closed_line` point vectors that C18
  explicitly allows, bounded by the constant contour/ring sizes and independent of elapsed time; no `format!` per pass. PASS.
- README capture determinism: `capture_app` uses `MotionControl::fixed(REDUCED)` with `pending = false`, so the first
  `begin_frame` cancels before any paint, Area, texture or range; `readme_snapshots` green, no asset changed. PASS.
- No logging of frames/embeddings; the only log is a fixed `tracing::debug!` string. PASS.

### Supply Chain & Automation
- `Cargo.toml`/`Cargo.lock`: one new path crate with zero dependencies; no external crate added; no CI/script/hook
  change. After the main merge the branch does not touch any serde line (1.0.230 kept); `cargo metadata --locked`
  resolves without rewriting the lockfile. PASS.

### English-Only Policy
- Code, comments, docs and walkthrough in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/gui/src/reveal.rs:306-326` — a reduced-motion preference that changes to reduced *after*
  the reveal started does not cancel it (the preference is only read in `Waiting`). Section 12.1 only requires that the
  start waits for a resolved preference, so this is compliant; cancelling on a mid-run switch to reduced would be a
  cheap extra courtesy.
- **[SUGGESTION]** `crates/gui/src/reveal.rs:232` — `Event::Zoom` (Ctrl+wheel) is not in the stripped set; C7 keeps
  `MouseWheel` on purpose, and a zoom only changes the scale of the app under the overlay (no state, no action), so this
  is cosmetic only.

## 5. Final Verdict

**VERDICT: APPROVED**
