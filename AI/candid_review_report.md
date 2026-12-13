# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `feat/intruder-lock-widget-vignette`
- **Base (merge-base)**: `336bd88a`
- **Reviewed-Diff-Fingerprint**: `61e5648f16614f7a7ca0fd465e650f108ea2207bff1b033711e62a220bf565d5`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/auditor_constraints_intruder_alarm_4b.md`, `AI/walkthroughs/416_intruder_lock_widget_vignette.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `crates/lock-widget/src/lib.rs`, `crates/lock-widget/src/raster.rs`,
  `crates/lock-widget/src/render.rs`, `crates/lock-widget/src/vignette.rs`,
  `crates/lock-widget/src/wayland.rs`, `crates/lock-widget/tests/lock_widget_vignette_tests.rs`,
  `tests/invariants/src/intruder_alarm_contract.rs`

## 1. Executive Summary

PR 4b of GitHub #743: `soos-lock-widget` draws the intruder alarm red edge vignette under its
widget, strobed from `StrobeCursor` on absolute deadlines (1 Hz under reduced motion), from a
per-size colour cache bounded by `MAX_VIGNETTE_CACHE_BYTES`. The production code satisfies the
auditor constraints C1–C17 that can be checked by review; no CRITICAL or MAJOR defect was found.
`cargo test --locked -p soos-lock-widget --all-features` (via `nix develop`) passes: 7 + 5 + 18 +
19 + 9 tests green (58, re-run after `68232699`). Nothing that plays sound or launches the widget was run.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/lock-widget/tests/lock_widget_vignette_tests.rs` (new, 9 tests) and
  `tests/invariants/src/intruder_alarm_contract.rs` (test 28 of `ia4`), both from the red contract
  `fc22418b`.
- `git diff fc22418b -- crates/lock-widget/tests tests/invariants`: empty. No test changed after
  the red contract.
- Removed or changed assertions (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): none.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Mirror mapping of the right-hand corners and band (`write_segment`, `Source::Reverse`): pixels
  `x0..x1` read `table[w-x1 .. w-x0]` reversed, so pixel `x` gets depth `w-1-x`. Checked by hand at
  both ends. PASS.
- Corner overlap when `w < 2·band`: impossible, `vignette_band_px` clamps to `min/2`, so the left,
  middle and right segments never overlap. PASS.
- Cache size mismatch (1920×1081 cache on 1920×1080): guarded on width and height (C6). PASS.
- Per-buffer state (C10): a busy buffer keeps its own `vignette_painted`; a buffer that changes
  state repaints and damages the four band rects plus the widget box; first paint uses
  `paint_full_over`. Caches are dropped next to `buffers.clear()` on reconfigure, so a buffer
  holding `Some(true)` without a cache cannot exist. PASS.
- Memory budget across outputs (C9): `others` is summed fresh, saturating, including caches built
  earlier in the same loop; the new cache size is computed with checked maths before
  `try_reserve_exact`. A refused surface is flagged and not retried until it is resized. PASS.
- Render order (C8): background, vignette (only for `Some((_, true))`), widget; `paint_full` and
  `paint_widget` delegate with `None` and stay byte-identical (test 30 green). PASS.

### PAM Concurrency & Deadlines

Not applicable: no change in `crates/pam`. The widget's only new I/O is the bounded `alarm_live`
read on the main thread every 500 ms (accepted residual R2). PASS.

### Panic Safety & Fail-Closed

- No `unwrap`/`expect`/`panic!`/indexing in the new code; every size term uses `checked_*`,
  `saturating_*` or `try_from`; `strobe_deadline` uses `Instant::checked_add` and filters the
  `u64::MAX` saturation of the cursor. PASS.
- Busy loop attempt: the strobe timer fires at `started + edge_ms`, `now_ms()` truncates down so it
  reads at least `edge_ms`, and the cursor's next edge is strictly later; at saturation or when not
  live it draws once and returns `Drop`. No `ToInstant(now)` path. PASS.
- Stale signal: live → not live clears the cursor and requests a draw (bands repainted off); the
  remaining strobe timer fires at most once more, draws the off state and drops itself. A new burst
  removes any armed strobe timer before inserting the new one (at most one). PASS.
- Fail-off: a failed alarm or strobe timer insertion only writes the one fixed stderr line; the
  widget keeps running. PASS.

### Re-review of `68232699` (CI clippy fix)

The two `chunks_exact_mut(4)` loops of `write_segment` became `as_chunks_mut::<4>().0` with
whole-array assignment (`*dst = px`, `*dst = *px`). Equivalence: both yield the same full 4-byte
chunks in the same order and both drop the remainder silently, so the bytes written are identical.
Remainder: `row` comes from `Canvas::row_span_mut`, whose length is exactly `4 * count`, so the
remainder is always empty; if it were not, the trailing bytes would be left untouched (no partial
pixel write), as before. Panic: `as_chunks_mut` panics only for `N == 0`, and `N` is the constant 4;
no indexing is introduced. `as_chunks_mut` is stable since Rust 1.88, below the workspace MSRV 1.92
and the pinned toolchain 1.98.1. No test changed (`git diff fc22418b -- crates/lock-widget/tests
tests/invariants` still empty). PASS.

### Test Integrity & Anti-Weakening

Section 2: zero test changes after the red contract. The 9 vignette tests compare whole buffers
against the per-pixel reference rule, so a wrong mirror, wrong alpha expression or a write outside
the bands fails them. PASS.

### Memory, Bounds & Secrets

- Cache is exactly `4·(B + B²)` bytes, `try_reserve_exact`, ≤ 9,000,000 B over all surfaces. PASS.
- `paint_vignette` does row copies and fills only, no float work and no allocation (C7); the cache
  is built once per size. PASS.
- `Canvas::row_span_mut` is bounds-checked (`checked_add`/`checked_sub`, `get_mut`), `data` stays
  private, crate keeps `#![forbid(unsafe_code)]`. PASS.
- stderr: one fixed line per run, no signal contents, no timestamps, no state transitions (C14).
  PASS.

### Photosensitivity

The rhythm comes only from `StrobeCursor` / `strobe_steps` (60 ms on ×3 with 60 ms gaps, then
460 ms off; reduced motion 1 Hz) with `VignetteState::new(config.prefs.reduced)`; one `now` per
`draw_all` for every output; no local durations and no faster rate. `Docs/LOCKSCREEN_WIDGET.md`
§13.2 carries the warning naming WCAG 2.3.1, `SOOS_REDUCE_MOTION=1` and `--reduce-motion`.
Figures checked: 6 edges per 760 ms ≈ 7.9/s, 8.3 Hz inside a burst, 151,320 B at 1920×1080. PASS.

### Supply Chain & Automation

No `Cargo.toml`, `Cargo.lock`, `deny.toml`, workflow or script change. PASS.

### English-Only Policy

All code, comments, docs, ADR, matrix and walkthrough text are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/lock-widget/src/wayland.rs:597` — if inserting the strobe timer fails
  at a burst start, the vignette keeps whatever phase was last drawn (on at the burst start) until
  the next unrelated redraw or the live → not-live read. This is a fail-safe outcome (a steady
  band, no flashing) and is reported once on stderr; optionally document it next to the fail-off
  sentence of §13.2.
- **[SUGGESTION]** `crates/lock-widget/src/wayland.rs:503` — `ensure_vignette_caches` is O(n²) in
  the number of surfaces; harmless with `MAX_OUTPUTS`, noted only for future growth.

## 5. Final Verdict

**VERDICT: APPROVED**
