# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `feat/ring-pass-tone` (GitHub #737, PR #738)
- **Base (merge-base)**: `7a538df` (origin/main merged in d416cff; the reviewed patch is line-identical to the one approved on base `b5d31fa`)
- **Reviewed-Diff-Fingerprint**: `d3de8765e2b104d781845ac72605c19b068bc718fcedf56bf54cde8a772fc36b`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_ring.md`,
  `AI/architect_spec_ring_pass_tone.md`, `AI/auditor_constraints_ring_pass_tone.md`,
  `AI/walkthroughs/311_ring_pass_tone.md`, `Docs/REMOTE_COMPANION.md`, `Docs/RING_CRATE.md`,
  `crates/ring/src/tone.rs`, `crates/ring/tests/tone_tests.rs`

## 1. Executive Summary

Fresh review of the whole branch (seven commits, 0e09285..ab14644; ab14644 is documentation only and resolves the MINOR finding below) after the two per-alarm
normalisation commits made the previous report stale. The change replaces the two-second sine siren
of `soos-ring` with a PASS-style pattern of two alternating alarms (3 x 1.23 s + 5 x 1.39 s =
`TONE_PERIOD_MS` 10 640 ms), generated sequentially by three phase-continuous voices with per-voice
SplitMix64 jitter, all state reset at sample 0 of each period. Since f1e1892 each alarm is scaled
on its own peak (`OnceLock<(f64, f64)>`). The public API is unchanged except the new
`TONE_PERIOD_MS`; the only callers (`supervisor.rs` lines 641 and 778, `Tone::new()`) are untouched.
Three tone tests were migrated under the owner's recorded authorization and two new tests were
added. Local evidence: `cargo test -p soos-ring --all-features` green (tone_tests 10/10),
`cargo clippy -p soos-ring --all-targets --all-features -D warnings` clean, `cargo fmt --check` clean,
`soos-invariants` 1050 passed / 85 failed, all 85 failures being installer/setup script contracts
that need `/bin/bash` (pre-existing on this NixOS host, none touch this diff).
No CRITICAL or MAJOR finding; one MINOR documentation staleness (resolved in ab14644) and one SUGGESTION.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/ring/tests/tone_tests.rs` only. No inline `mod tests` changed; no new
  `#[ignore]`, `should_panic`, tolerance or epsilon escape hatch.
- Removed/changed assertions (patch lines 847, 862, 867, 876, 902-904), all in three tests that pinned
  the old siren and are migrated with the owner authorization recorded in the ADR amendment
  (`AI/DECISIONS.md`, 2026-12-10) and in spec section 4:
  - `test_rng_tone_fade_in_is_monotonic_over_the_first_second` -> `test_rng_tone_fade_in_scales_the_steady_pattern`:
    chunk-peak monotonicity is impossible with a gapped pattern; the replacement pins all 48 000
    fade-in samples to `round(steady * k / 48 000)` within 1 LSB (stricter); the "first 8 samples
    < 2000" no-click check is kept verbatim.
  - `test_rng_tone_is_periodic_with_the_two_second_cycle` -> `test_rng_tone_is_periodic_with_the_pattern_period`:
    exact sample equality one period later over more than one full period, plus `TONE_PERIOD_MS == 10_640`.
  - `test_rng_tone_has_energy_in_the_siren_band` -> `test_rng_tone_has_energy_in_the_pass_band`:
    every voiced 10 ms window in 2.5-5 kHz, at least 500 voiced windows, sweep span over 700 Hz.
- New: `test_rng_tone_alternates_two_alarms`, `test_rng_tone_each_alarm_reaches_the_full_peak`.
- The implementation commit f1e1892 touched `tone_tests.rs` only for a rustfmt reflow of
  `test_rng_tone_each_alarm_reaches_the_full_peak` (same closure, same `value * 100 >= limit * 97`
  assertion); no semantic change to the red contract of df272ee.
- Unchanged: format constants, peak bounded / never clips, not silent, deterministic, chunking invariance.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scale selection vs. peak pass: `next_chunk` picks the scale from `pattern.position < ALARM1_SPAN`
  *before* `next_raw` advances the position, and `alarm_peaks` classifies with the same predicate on
  the same pre-advance position. Tried an off-by-one at the 3.69 s boundary: both sides agree, so no
  alarm-1 sample is ever scaled with the alarm-2 factor or vice versa -> PASS.
- Clipping with two scales: each raw peak is the max over its whole span of one exactly periodic
  period (voices reset at position 0), so `|raw * scale| <= TONE_PEAK * i16::MAX` for every sample of
  every period; fade only reduces it; `saturating_i16` backs it up -> PASS.
- Boundary clicks from the scale jump (about 1.7x): alarm 1 ends with a 10 ms release to near zero
  and alarm 2 starts with a 4 ms attack from zero; the period wraps after a 90 ms gap -> PASS.
- Const assert binds `3 * ALARM1 + 5 * ALARM2` samples to `PERIOD_SAMPLES`; the `locate` fallback is
  unreachable and returns silence, not a panic -> PASS.
- Phase stays finite: frequency is always positive (min about 3 120 Hz minus at most 14 x 40 Hz of
  jitter), phase taken `% TAU`; edges divide by `attack`/`release` of at least 2 ms; `n.max(1.0)`
  guards a zero-length segment -> PASS.
- Scope: production change confined to `tone.rs`; no caller, wire field, dependency or UI change -> PASS.

### PAM Concurrency & Deadlines
- Not applicable: `crates/pam` untouched. In `soos-ring` the first `Tone::new()` per process runs a
  one-period peak pass (510 720 samples) synchronously on the supervisor path after `force_level`;
  it is bounded, allocation-free and runs once (`OnceLock`) -> PASS (see SUGGESTION).

### Panic Safety & Fail-Closed
- `tone.rs` has no `unwrap`/`expect`/`panic!`/`unreachable!`; the only slicing is the full-range
  `&ALARM1[..]`/`&ALARM2[..]`; arithmetic on counts is `saturating_*`, modulo by non-zero consts,
  `wrapping_*` only in the PRNG. No authentication decision is affected -> PASS.

### Test Integrity & Anti-Weakening
- Would a plausible wrong implementation fail? A single shared scale (the 5356872 behaviour) fails
  `each_alarm_reaches_the_full_peak` (alarm 1 at about 0.58 of the limit); a missing period reset
  fails the exact periodicity test; a chunk-dependent generator fails chunking invariance; a
  missing fade or wrong fade length fails the sample-exact fade test; swapping alarm order or gaps
  fails `alternates_two_alarms` -> PASS. Migrations are authorized and at least as strict -> PASS.

### Memory, Bounds & Secrets
- No allocation per sample or chunk, `const`/`static` tables, no I/O, no logging, no secret or
  biometric data involved; `#![forbid(unsafe_code)]` unchanged -> PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change; `std::sync::OnceLock` only -> PASS.

### English-Only Policy
- Code, comments, docs, walkthrough and commit messages are English -> PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in ab14644]** `AI/architect_spec_ring_pass_tone.md:122-125` — the paragraph that
  said alarm 1 "peaks at 0.58 of the period peak" now states that each alarm reaches the full peak on its
  own scale and that 0.58 applied to the shared-scale owner previews. Verified; no code change in ab14644.
- **[SUGGESTION]** `crates/ring/src/tone.rs` `alarm_peaks` / `crates/ring/src/supervisor.rs:641` — the
  first ring of a process pays the one-period peak pass between `force_level` and `start_playback`
  (tens of ms in release). Acceptable and documented in the spec; it could be precomputed as
  constants guarded by a test if start latency ever matters.

## 5. Final Verdict

**VERDICT: APPROVED**
