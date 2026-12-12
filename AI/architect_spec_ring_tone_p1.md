# Architect Spec — Ring Tone P1 (two-part "pi, biiiiu" call)

- **Date**: 2026-12-12
- **Branch**: `feat/ring-tone-p1` (refs GitHub #743 and #737)
- **Amends**: ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate" and
  its 2026-12-10 amendments for #737 (PASS-style tone "P") and #741 (default volume 60 %);
  `AI/architect_spec_ring_pass_tone.md`; matrix RNG6 / RNG-F1.
- **Scope**: `crates/ring/src/tone.rs` (the generator), `crates/ring/tests/tone_tests.rs` (migrated
  contract), docs. No other crate, route, wire field, dependency or UI text changes. `Tone::new()` /
  `Tone::next_chunk(&mut self, &mut [i16])` keep their signatures; every caller is untouched. The
  intruder alarm and the find-my-PC ring share the tone, so both change.

## 1. Owner decision (2026-12-12)

The tone "P" (#737) was synthesized from measurements of a public recording of an SCBA PASS alarm and
stays recognisable as that specific device; soos is a public repository, so the owner replaces it.
After listening to several original candidates on his laptop speakers, the owner chose **P1**: a
short steady tone ("pi") followed by a longer falling tone ("biiiiu"), repeated without a pause. It is
a generic two-tone figure with frequencies chosen for soos; it does not reproduce a product's sound.
Its register is lower than P (about 1.6–2.3 kHz instead of 3.3–4.3 kHz): laptop speakers render it
somewhat quieter at the same volume, which the owner accepts. The owner's choice authorizes the
migration of the tone tests that pin P (section 4). The owner also asked for **no grain**: no random
frequency jitter and no subharmonic (P1 never had either).

## 2. Public API

Unchanged: `TONE_SAMPLE_RATE_HZ` 48 000, `TONE_CHANNELS` 1, `TONE_CHUNK_MS` 100, `TONE_FADE_IN_MS`
1 000, `TONE_PEAK` 0.89, `Tone` (`Debug + Clone + Default`, deterministic, infinite).
Changed: `TONE_PERIOD_MS` 10 640 -> **460** (the P1 cycle).

## 3. Waveform

One voice; its phase is reset at each cycle start and advances only while a tone sounds (it is frozen during the two gaps, as in the reference generator); partials `(multiple, weight)`:
`(1.0, 1.0) (2.0, 0.22) (3.0, 0.14) (4.0, 0.06)` (an electronic call timbre, no subharmonic, no
jitter). Each 460 ms cycle (22 080 samples):

| # | Duration | Content |
|---|---|---|
| 1 | 70 ms | "pi": steady 1600 Hz |
| 2 | 25 ms | silence |
| 3 | 320 ms | "biiiiu": falling from 2300 Hz to 1750 Hz, `f = 2300 + (1750 - 2300) * x^0.6`, `x` in [0, 1) across the segment |
| 4 | 45 ms | silence |

Envelope per tone segment: 4 ms linear attack, 4 ms linear release (no click at segment edges or at
the period boundary). The phase is reset at the start of every cycle (the cycle starts after 45 ms of
silence, so the reset is click-free), so the stream is exactly periodic after the fade-in and no
accumulator outlives one cycle. Normalisation: `scale = TONE_PEAK * i16::MAX / peak`, `peak` = the
largest absolute raw value of one cycle, computed once per process (`OnceLock`), floored at
`f64::EPSILON`; output `round(raw * scale * fade)` saturated to `i16`, `fade = min(1, index / 48 000)`.
No sample exceeds `TONE_PEAK * i16::MAX`. Reference generator (owner preview `P1_pibiu_mid`):
`pibiu_variants.py`, cycle `c1`.

## 4. Test contract (`crates/ring/tests/tone_tests.rs`)

Unchanged: `test_rng_tone_format_constants`, `test_rng_tone_peak_bounded_and_never_clips`,
`test_rng_tone_is_not_silent_after_the_fade_in`, `test_rng_tone_is_deterministic`,
`test_rng_tone_chunking_does_not_change_the_samples`. The Tester verifies each still holds for P1 and
reports any that would need a change (none expected).

Migrated (owner authorization 2026-12-12, they pin P):

| Old test | Why it pins P | New test |
|---|---|---|
| `test_rng_tone_is_periodic_with_the_pattern_period` | `TONE_PERIOD_MS == 10_640` | same name: `TONE_PERIOD_MS == 460`; after the fade-in sample `k` equals sample `k + period` over at least 20 periods |
| `test_rng_tone_has_energy_in_the_pass_band` | voiced windows in 2.5–5 kHz, span > 700 Hz | `test_rng_tone_has_energy_in_the_call_band`: every 10 ms window of one period that lies entirely inside a tone (its first and last 2 ms both have RMS > 1 000) has a zero-crossing estimate in 1 400..=2 600 Hz; at least 30 such windows exist (38 on the owner's preview) and the estimates span more than 400 Hz (a window straddling a silence edge reads low, about 900 Hz on the owner's preview, so it is excluded by that rule) |
| `test_rng_tone_alternates_two_alarms` | P's two-alarm structure (3.69 s / 1.39 s offsets) | `test_rng_tone_is_a_pi_then_a_falling_biiiiu`: in a steady period (from `n`, §4.1), the 20 ms estimate at +20 ms is within 1450..=1750 Hz ("pi"), the 10 ms window at +80 ms has RMS < 50 (gap), the estimate at +110 ms exceeds the one at +380 ms by at least 300 Hz (falling "biiiiu"), the 10 ms window at +425 ms has RMS < 50 (gap) |
| `test_rng_tone_fade_in_scales_the_steady_pattern` | compares `s[k]` with `s[k + period]`, which with a 460 ms period is itself still fading for `k < 25 920` (plan evaluation: 21 582 of 48 000 samples would fail) | same name: compares `s[k]` with `s[k + n] * k / 48 000` (±1) where `n = RATE.div_ceil(period) * period` = 66 240, the first steady period boundary after the fade-in; first 8 samples below 2 000 kept |
| `test_rng_tone_each_alarm_reaches_the_full_peak` | P's per-alarm normalisation | `test_rng_tone_reaches_the_full_peak_every_period`: over 10 consecutive periods after the fade-in, each period's peak is within 97..=100 % of `TONE_PEAK * i16::MAX` (+1) |

## 5. Invariants and security

No I/O, no allocation per sample, no panic path (`unwrap`/`expect`/indexing avoided), `#![forbid(unsafe_code)]`
unchanged, no new dependency, no logging. Avoid patterns newer clippy rejects (CI pins rustc 1.98.1).
The removed P code (segment tables, PRNG, grain, per-alarm scales) is deleted, not left dead.

## 6. Docs

ADR amendment (2026-12-12) under the 2026-12-03 entry: P replaced by P1, why (P recognisable as a
specific PASS device; public repository), lower register accepted; `AI/architect_spec_ring_pass_tone.md`
note that P is superseded; `Docs/RING_CRATE.md` tone row; `Docs/REMOTE_COMPANION.md` ring and intruder
sections where the tone is described; matrix RNG6 (and RNG-F1 note); walkthrough (next free number).

### 4.1 Test helpers and comments (plan evaluation findings 2–3)

- Every new or migrated test reads a **steady** period starting at `n = RATE.div_ceil(period) * period`
  (66 240 samples, after the 1 s fade-in); the old `at()` helper comment "second period has no
  fade-in" is corrected accordingly (the helper starts at `n`).
- The file header comment and the `CYCLE_CHUNKS` comment no longer mention 10.64 s or PASS; they
  describe the P1 call (460 ms period).

### 4.2 Docs additions (plan evaluation finding 4)

`AI/architect_spec_remote_ring.md`: the RNG-F1 row at line 664 and the section 3.6 note at line 276
(which still describe PASS and 10 640 ms) get an amendment note pointing to this spec.
