# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/ring-tone-p1`
- **Base (merge-base)**: `e773f5d8`
- **Reviewed-Diff-Fingerprint**: `69e65bb8ea3defa2d7efd919e4a1d23197fae0955e2aa524c9d9155e93b363fe`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_ring.md`,
  `AI/architect_spec_ring_pass_tone.md`, `AI/architect_spec_ring_tone_p1.md`,
  `AI/auditor_constraints_ring_tone_p1.md`, `AI/walkthroughs/412_ring_tone_p1.md`,
  `Docs/REMOTE_COMPANION.md`, `Docs/RING_CRATE.md`, `crates/ring/src/tone.rs`,
  `crates/ring/tests/tone_tests.rs`

## 1. Executive Summary

The diff replaces the PASS-style ring tone "P" (#737) with the owner-chosen two-part call "P1"
(GitHub #743): `crates/ring/src/tone.rs` is rewritten as a four-segment cycle (70 ms 1600 Hz,
25 ms gap, 320 ms glide 2300 -> 1750 Hz with `x^0.6`, 45 ms gap), `TONE_PERIOD_MS` goes from
10 640 to 460, and five tone tests that pinned P are migrated under the owner's authorization of
2026-12-12. The generator matches spec section 3 and auditor constraints 1-7. All P code (segment
tables, SplitMix64 jitter, subharmonic, per-alarm scales) is gone. The public API is otherwise
unchanged and no other crate references `TONE_PERIOD_MS`. The manufacturer of the original device
is not named anywhere in the diff ("SCBA PASS" is a generic device class). `cargo test --locked -p
soos-ring --all-features` is green, and `scripts/candid_review.sh` passes. No CRITICAL or MAJOR
finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `crates/ring/tests/tone_tests.rs` only. No inline `mod tests` changed.
- No new `#[ignore]`, `should_panic`, `cfg(any())`, tolerance or epsilon escape hatch.
- Removed or changed checks (10 lines), all in the five migrated tests that spec section 4
  authorizes:
  - `test_rng_tone_is_periodic_with_the_pattern_period`: `10_640` -> `460`. The window grows from
    about one P period to 20 P1 periods, starting at the first steady boundary `n` (66 240). It is
    stricter: exact equality over 441 600 samples.
  - `test_rng_tone_has_energy_in_the_pass_band` -> `test_rng_tone_has_energy_in_the_call_band`:
    the band becomes 1.4-2.6 kHz, at least 30 windows, spread > 400 Hz. It selects only windows
    fully inside a tone (first and last 2 ms RMS > 1 000), as the spec requires. A wrong-band
    implementation or a steady single tone fails it.
  - `test_rng_tone_alternates_two_alarms` -> `test_rng_tone_is_a_pi_then_a_falling_biiiiu`: these
    are the exact spec offsets (+20 ms "pi" in 1450..=1750, +80 ms and +425 ms gaps with RMS < 50,
    +110 vs +380 ms falling by >= 300 Hz). A rising glide, missing gaps or a wrong "pi" frequency
    fails it.
  - `test_rng_tone_fade_in_scales_the_steady_pattern`: the comparison moves from `s[k + p]` to
    `s[k + n]`. This fixes the plan-evaluation finding: `k + p` is still inside the fade-in for a
    460 ms period. It adds `assert!(n >= RATE)`, keeps ±1, and keeps the first-8-samples check.
  - `test_rng_tone_each_alarm_reaches_the_full_peak` ->
    `test_rng_tone_reaches_the_full_peak_every_period`: each of 10 steady periods stays within
    97..=100 % of the limit. That is the same bound as before, applied to 10 windows instead of 2.
- The five unchanged tests (format constants, peak bounded, not silent, deterministic, chunking) are
  untouched. Every migration is justified by the owner decision and is at least as strict for P1 as
  spec section 4 requires. **No test weakening.**

## 3. Deep Reasoning Audit

### Logic & Architecture
- Periodicity: `position` wraps modulo `PERIOD_SAMPLES`, and `phase` is reset when `position == 0`.
  So the raw stream depends only on the position in the cycle, and the stream is exactly periodic
  after the fade-in. The phase also does not drift across cycles. PASS.
- Segment table vs. period: `const _: () = assert!(cycle_samples(&CYCLE) == PERIOD_SAMPLES)`
  (70+25+320+45 = 460). A wrong table fails the build. PASS.
- Gaps: `Sound::Gap` returns 0.0 before the phase update, so the phase is frozen as specified.
  PASS.
- Glide: `x = i / n` is in [0, 1), so `f` goes from 2300 Hz to just above 1750 Hz with `x^0.6`. PASS.
- Envelope: `min(i/192, (n-i)/192, 1)` gives a 4 ms linear attack from 0 and a 4 ms release. The
  last voiced sample has gain 1/192, a step of at most about 0.5 % of the peak into the gap, which
  is inaudible. See SUGGESTION 1.
- Normalisation: the peak of one cycle is computed once per process (`OnceLock`) and floored at
  `f64::EPSILON`. The output is `round(raw * scale * fade)`, clamped to `i16`, so it never exceeds
  `TONE_PEAK * i16::MAX` (±0.5 rounding, covered by the `+1` limit). PASS.
- Fade-in: `gain = index / 48 000` below `FADE_SAMPLES`, which is unchanged. PASS.
- Scope: no caller, route, wire field or dependency changed. `grep TONE_PERIOD_MS` finds no
  consumer outside `crates/ring`. The intruder alarm and the find-my ring share the tone, and both
  are documented. PASS.

### PAM Concurrency & Deadlines
- Not applicable: the diff does not touch `crates/pam`. The generator runs on the ring supervisor's
  playback thread and is bounded per chunk. PASS.

### Panic Safety & Fail-Closed
- `tone.rs` has no `unwrap`, `expect`, `panic!` or slice indexing. `%` uses a non-zero `const`
  divisor, `ms_samples` and `cycle_samples` saturate, and the index increment saturates. The
  unreachable `locate` fallback returns a silent zero-length segment, and `n.max(1.0)` prevents a
  division by zero. `#![forbid(unsafe_code)]` is unchanged. Nothing in the diff touches
  authorization. PASS.

### Test Integrity & Anti-Weakening
- I tried plausible wrong implementations. Each one fails at least one test:
  - phase not reset per cycle: the periodic test fails;
  - gaps not silent: the structure test fails;
  - rising glide: the structure test fails;
  - a single steady tone: the call-band spread test fails;
  - band shifted to P's 3-4 kHz: the call-band test fails;
  - fade-in skipped or wrong: the fade-in test fails;
  - normalisation off: the full-peak test fails.
- All 10 tone tests pass locally. PASS.

### Memory, Bounds & Secrets
- There is no allocation per sample or per chunk: `PARTIALS.iter().map().sum()` does not allocate,
  and there are exactly 4 `sin` calls per sample. There is no I/O and no logging, and no secret,
  frame or embedding is involved. PASS.

### Supply Chain & Automation
- No change to `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/`. PASS.

### English-Only Policy
- All code, comments, docs and the walkthrough are in English. "pi" and "biiiiu" are onomatopoeia
  that the spec defines. `scripts/candid_review.sh` Audit 7 passes. The manufacturer is not named.
  Walkthrough number 412 is free (409-411 are taken by parallel branches). PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/ring/src/tone.rs` (`next_raw`, `edge` computation): the release ends at
  gain 1/192 rather than exactly 0 on the last voiced sample, a step of at most about 0.5 % of the
  peak into the gap. It is inaudible and within spec section 3 ("4 ms linear release"). Using
  `(n - 1 - i)` would land exactly on 0. This is optional and needs no action.

## 5. Final Verdict

**VERDICT: APPROVED**

> Rebound after merging origin/main (e773f5d8, #824): the reviewed diff, report excluded, is byte-identical to the one reviewed at bc7ba45d.
