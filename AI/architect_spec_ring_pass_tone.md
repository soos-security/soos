# Architect Spec — PASS-Style Two-Alarm Ring Tone (GitHub #737)

- **Date**: 2026-12-10
- **Branch**: `feat/ring-pass-tone` (GitHub-only issue, not registered in `BRANCH_TO_ISSUE`; commit carries `Closes #737`)
- **Amends**: ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate" and
  `AI/architect_spec_remote_ring.md` section 3.6. Matrix row RNG6.
- **Scope**: `crates/ring/src/tone.rs` only (plus its tests and docs). No other crate, route, wire field,
  dependency, installer or UI text changes. `Tone::new()` / `Tone::next_chunk(&mut self, &mut [i16])` keep
  their signatures; every caller (`supervisor.rs`, `pipewire.rs`, `pulse.rs`, `tools.rs`, `mock.rs`,
  `system.rs`, `sink.rs`) is untouched.

> **Superseded 2026-12-12 (GitHub #743, `AI/architect_spec_ring_tone_p1.md`)**: the tone "P" specified
> here is replaced by the P1 "pi, biiiiu" call, because P stays recognisable as a specific PASS device
> and soos is a public repository. This spec is kept for history.

## 1. Owner decisions (2026-12-10, chat with the owner)

1. The ring sound becomes an SCBA PASS-style pattern of **two alarms that alternate**: owner preview "P"
   (3 cycles of alarm 1, then 5 cycles of alarm 2, looped), pitch 1.2 times the measured reference.
2. It stays **generated in code**: no sound file, no embedded recording, no new dependency. The parameters
   were measured on the spectrogram of a public SCBA PASS alarm video; no sample of it is embedded.
3. Owner-authorized **migration of three tone tests (RNG6 / RNG-F1)** that pin the old siren (see section 4).
4. Out of scope: a user-provided sound file, ringing the phone (both discussed and deferred).

## 2. Public API

Unchanged constants: `TONE_SAMPLE_RATE_HZ` 48 000, `TONE_CHANNELS` 1, `TONE_CHUNK_MS` 100,
`TONE_FADE_IN_MS` 1 000, `TONE_PEAK` 0.89. One new constant:

```rust
/// Length of one full pattern (3 x alarm 1 + 5 x alarm 2), after which the stream repeats exactly.
pub const TONE_PERIOD_MS: u32 = 10_640;
```

`Tone` stays `Debug + Clone + Default`, deterministic and infinite.

## 3. Waveform (all durations are exact multiples of 1/48 000 s)

`SCALE = 1.2` multiplies every nominal frequency below. Each voice is phase-continuous; its base phase
advances at **half** the instantaneous frequency so a subharmonic partial is available. Partials are
`(multiple of the frequency, weight)`:

- `GRAINY` (alarm 1): `(0.5, 0.08) (1.0, 1.0) (1.5, 0.03) (2.0, 0.12)`
- `CLEAN` (alarm 2): `(1.0, 1.0) (2.0, 0.18)`

Frequency jitter per voice: `j <- 0.995 j + 0.005 * 14 * u`, `u` uniform in `[-1, 1)` from a per-voice
SplitMix64 PRNG with a fixed seed; instantaneous frequency `SCALE * f_nominal(t) + J * j` with
`J = 40 Hz` (alarm 1) or `25 Hz` (alarm 2). Segment envelope `edge(a, r)` = `min(1, i/A, (n - i)/R)`
(`A`, `R` in samples).

**Alarm 1 cycle** (59 040 samples, 1.23 s), voice V, `GRAINY`, `J = 40`:

| # | Duration | Frequency (nominal) | Gain | Edge (a / r ms) |
|---|---|---|---|---|
| 1 | 0.45 s | linear 3600 -> 2750 Hz | 1.0 | 4 / 6 |
| 2 | 0.12 s | 2750 Hz | 0.35 | 2 / 20 |
| 3 | 0.05 s | silence (no voice advances) | 0 | — |
| 4 | 0.42 s | linear 2750 -> 3600 Hz | 1.0 | 4 / 6 |
| 5 | 0.19 s | 3600 Hz | 0.8 | 2 / 10 |

**Alarm 2 cycle** (66 720 samples, 1.39 s), voices V (high), W, X (chord), `CLEAN`, `J = 25`. The high
tone is pulsed: gain `1 - 0.55 + 0.55 * 0.5 * (1 + cos(2 pi 40 t))`, `t` from the segment start.

| # | Duration | Content | Edge |
|---|---|---|---|
| 1 | 0.34 s | V 3220 Hz pulsed | 4 / 6 |
| 2 | 0.18 s | W 2950 Hz x 0.8 + X 2700 Hz x 0.64 + V 3220 Hz pulsed x 0.35 | 4 / 6 each |
| 3 | 0.39 s | V 3220 Hz pulsed | 4 / 6 |
| 4 | 0.19 s | W 2950 Hz x 1.0 + X 2600 Hz x 0.8 | 4 / 6 each |
| 5 | 0.20 s | W 2950 Hz x 1.0 + X 2600 Hz x 0.8, times `exp(-i / 2880)` | 4 / 6 each |
| 6 | 0.09 s | silence | — |

**Period** = 3 x 59 040 + 5 x 66 720 = 510 720 samples = `TONE_PERIOD_MS` 10 640 ms. At sample 0 of every
period all voice state (phase, jitter, PRNG) is reset to its initial value, so the stream is exactly
periodic after the fade-in and precision never degrades (no accumulator outlives a period). The period
ends with 0.09 s of silence and starts with a 4 ms attack, so the reset is click-free.

**Normalisation** (amended 2026-12-10 after a loudness measurement, owner decision "alarm 1"): each alarm
has its own scale, `scale = TONE_PEAK * i16::MAX / peak`, where `peak` is the largest absolute raw value
of that alarm's span (alarm 1: the first 3.69 s, alarm 2: the rest) over one period. With one shared scale
the chords of alarm 2 held alarm 1 at -5.7 dBFS peak (-10.5 dBFS RMS against -2.9 for the old siren);
with its own scale alarm 1 reaches the full peak (+4.7 dB); alarm 2 is unchanged. The two peaks are computed once per process (`std::sync::OnceLock<(f64, f64)>`, each floored at `f64::EPSILON`). Every
output sample is `round(raw * scale * fade)`, saturated to `i16`, `fade = min(1, index / 48 000)`.
Because each peak covers its whole span and the pattern repeats exactly, no sample exceeds
`TONE_PEAK * i16::MAX`.

**Cost**: generation is sequential (sample by sample), so the stream does not depend on the chunk size.
About 8 `sin` calls per sample at most: far below real time. The one-off peak pass is one period of
generation (510 720 samples), once per process.

## 4. Test contract (`crates/ring/tests/tone_tests.rs`, RNG6 / RNG-F1)

Unchanged: `test_rng_tone_format_constants`, `test_rng_tone_peak_bounded_and_never_clips`,
`test_rng_tone_is_not_silent_after_the_fade_in`, `test_rng_tone_is_deterministic`,
`test_rng_tone_chunking_does_not_change_the_samples`.

Migrated (owner authorization of 2026-12-10, recorded in the ADR amendment and the PR):

| Old test | Why it pins the old siren | New test |
|---|---|---|
| `test_rng_tone_is_periodic_with_the_two_second_cycle` | 20-chunk period | `test_rng_tone_is_periodic_with_the_pattern_period`: `TONE_PERIOD_MS == 10_640`; after the fade-in, sample `k` equals sample `k + period` over more than one full period |
| `test_rng_tone_has_energy_in_the_siren_band` | 100..700 crossings per 100 ms (0.5–3.5 kHz) | `test_rng_tone_has_energy_in_the_pass_band`: every voiced 10 ms window (RMS > 2 000) of one period has a zero-crossing frequency estimate in 2 500..=5 000 Hz; the estimates span more than 700 Hz (it sweeps) |
| `test_rng_tone_fade_in_is_monotonic_over_the_first_second` | chunk peaks non-decreasing, impossible with a gapped pattern | `test_rng_tone_fade_in_scales_the_steady_pattern`: for every `k < 48 000`, `|s[k] - round(s[k + period] * k / 48 000)| <= 1`; first 8 samples below 2 000 (no click) |

New: `test_rng_tone_each_alarm_reaches_the_full_peak`: in the second period, the peak of alarm 1
and the peak of alarm 2 are each within 97..=100 % of `TONE_PEAK * i16::MAX` (+1).

New: `test_rng_tone_alternates_two_alarms` (plan evaluator finding 1). Offsets are inside the
second period (`P` = `TONE_PERIOD_MS` in samples, no fade-in), frequency estimates are zero-crossing
counts over **20 ms** windows (resolution 25 Hz), RMS over 10 ms windows:

- Alarm 1 sweeps: for each cycle `c` in 0..3 (start `c * 1.23 s`), the estimate at `+0.05 s` exceeds the
  one at `+0.38 s` by at least 300 Hz (falling sweep, expected about 800 Hz), and the one at `+0.97 s`
  exceeds the one at `+0.66 s` by at least 300 Hz (rising sweep). Two points 0.3 s apart, so the 25 Hz
  quantisation and the 40 Hz jitter cannot flip the result.
- Alarm 1 gap: the 10 ms window at `c * 1.23 s + 0.585 s` has RMS < 50 (exact zeros expected).
- Alarm 2 steady tone: for each cycle `k` in 0..5 (start `3.69 s + k * 1.39 s`), the estimates at
  `+0.05 s` and `+0.25 s` differ by less than 150 Hz.
- Alarm 2 gap: the 10 ms window at `3.69 s + k * 1.39 s + 1.33 s` has RMS < 50.
- The gaps are distinct: the window at `3.69 s + k * 1.39 s + 0.585 s` (where alarm 1 has its gap) is
  voiced in alarm 2 (RMS > 2 000).

Red phase: `TONE_PERIOD_MS` is added to `tone.rs` with the test commit (constant only), so the migrated
tests compile and fail on their assertions against the old siren (finding 3).

Dependency of an unchanged test (finding 4): `test_rng_tone_peak_bounded_and_never_clips` reads 45
chunks (4.5 s); it passes because the first alarm 2 cycle (3.69 to 5.08 s) holds chords at 0.967 of the
period peak (measured by the plan evaluator). Since the per-alarm normalisation (section 3), each alarm
reaches the full peak on its own scale, so the window also holds alarm 1 at the full peak; the owner
previews used one shared scale, where alarm 1 peaked at 0.58 of the chords.

Loudness (finding 4): the owner previews were rendered at peak 0.2 to 0.3 for headphone safety; the ring
keeps `TONE_PEAK` 0.89 on purpose (the ring volume is set by the phone's slider).

Faithfulness (finding 5): the reference uses one shared `random.Random(1)` stream and never resets its
voices; the implementation uses one SplitMix64 stream per voice, reset each period. The jitter is
statistically the same, not bit-identical. Per voice and sample the order is: jitter update, then
frequency `PITCH * f + J * j`, then phase `+= TAU * (f / 2) / 48 000` (modulo `TAU`), then
`sum(weight * sin(2 * multiple * phase))`. The one-off peak pass is one period, at most about 4 M `sin`
calls: tens of milliseconds in release, well under a second in a debug test build, once per process.

## 5. Invariants and security

No I/O, no allocation per sample, no panic path (`unwrap`/`expect`/indexing avoided in production code),
`#![forbid(unsafe_code)]` unchanged, no new dependency, no logging. Bounds: segment tables are `const`
arrays; the period index is `u64` modulo a `const`; the sample index saturates. The 1 s fade-in safety
measure is kept unchanged.

## 6. Docs

ADR amendment in `AI/DECISIONS.md` (under the 2026-12-03 entry); `AI/architect_spec_remote_ring.md`
section 3.6 amendment note and its other siren mentions (around lines 276 and 664); `tone.rs` module and
constant docs; `Docs/RING_CRATE.md` (tone row); `Docs/REMOTE_COMPANION.md` section 2m "Find my PC"
(the heading at line 1781, not the "Lost mode" 2m); matrix RNG6 row (tests and text) and RNG-F1 if
present; walkthrough 311.
