# Auditor Constraints — PASS-Style Two-Alarm Ring Tone (GitHub #737)

- **Date**: 2026-12-10
- **Inputs**: `AI/architect_spec_ring_pass_tone.md`, `AI/plan_evaluator_report.md` (APPROVED),
  contract `crates/ring/tests/tone_tests.rs` (commit 0e09285), current `crates/ring/src/tone.rs`.
- **Clearance: CLEARED** (the contract is deterministic, bounded and free of timing dependencies;
  the migrated tests are at least as strict as those they replace: the fade-in test now pins every
  sample instead of 10 chunk peaks).

## Surface

`tone.rs` is pure computation on the supervisor's playback thread: no I/O, no network input, no
configuration, no logging. The only inputs are the caller's buffer length and the sample index. The
worst outcome of a defect is a wrong or silent alarm, or a panic on the playback thread (the
supervisor already restarts playback up to `PLAYBACK_RESTARTS` times and always restores the volume).

## Developer constraints

1. No `unwrap`, `expect`, `panic!`, `unreachable!`, slice indexing or unchecked integer arithmetic in
   `tone.rs`; use iterators, `get`, `saturating_*`, `wrapping_*` (PRNG only) and modulo by non-zero
   `const` divisors. `#![forbid(unsafe_code)]` stays.
2. No allocation per sample or per chunk; the pattern tables are `const`/`static`. The one-off peak pass
   allocates nothing and runs once per process (`OnceLock`).
3. Every accumulator (phase, jitter, PRNG, position) is reset at the start of each period, so a 120 s
   ring (or any length) never drifts and the stream is exactly periodic.
4. The output never exceeds `TONE_PEAK * i16::MAX` in magnitude and is saturated to `i16`; a zero or
   non-finite peak cannot produce NaN or infinity (`peak` floored at `f64::EPSILON`, phases taken modulo
   `TAU`).
5. The 1 s fade-in is kept unchanged and not configurable (headphone safety measure of the ADR).
6. A compile-time assertion binds the segment tables to `TONE_PERIOD_MS`.
7. No new dependency, no feature flag, no change outside `tone.rs` in production code; the public
   signatures `Tone::new`, `Tone::next_chunk`, `Default`, `Clone`, `Debug` stay.
8. Generation cost per sample stays bounded (at most 3 parts x 4 partials `sin` calls) so 100 ms chunks
   are produced well under real time in a release build.
