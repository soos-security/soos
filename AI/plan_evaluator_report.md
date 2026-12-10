# Plan Evaluation Report
- **Date**: 2026-12-10
- **Issue**: GitHub #737 — feat(ring): replace the siren with a PASS-style two-alarm tone (GitHub-only, no backlog number)
- **Branch**: `feat/ring-pass-tone`
- **Base commit**: `b5d31fa`
- **Plan**: `AI/architect_spec_ring_pass_tone.md`

## 1. Coverage Matrix
| Acceptance line / test | Spec element | Status |
|---|---|---|
| RNG6 deterministic | `test_rng_tone_is_deterministic` kept | OK |
| RNG6 bounded peak | peak test kept; normalisation over one period (section 3) | OK (see F4) |
| RNG6 fade-in | migrated `test_rng_tone_fade_in_scales_the_steady_pattern` | OK, see F1 (matrix row) |
| RNG-F1 periodic | migrated `..._periodic_with_the_pattern_period` + `TONE_PERIOD_MS` | OK |
| Band / sweep (no RNG id) | migrated `..._energy_in_the_pass_band` | OK |
| Two alarms alternate (owner request) | new `test_rng_tone_alternates_two_alarms` | OK, see F2 |
| Chunking independence | kept; generator is sequential | OK |

## 2. Facts Verified Against Code
| Fact | Where | Actual | Match |
|---|---|---|---|
| Constants 48 000 / 1 / 100 / 1 000 / 0.89 | `crates/ring/src/tone.rs` | same | yes |
| `Tone::new()`, `next_chunk(&mut self, &mut [i16])`, `Debug+Clone+Default` | tone.rs | same | yes |
| Callers untouched | supervisor.rs (`Tone::new()`), tools.rs, sink.rs, pipewire.rs, pulse.rs, mock.rs, system.rs | only `Tone::new`, `next_chunk`, `TONE_CHUNK_MS`, `TONE_SAMPLE_RATE_HZ` | yes |
| Sample counts (Python `int(d*48000)`) | recomputed | 21600/5760/2400/20160/9120 = 59 040; 16320/8640/18720/9120/9600/4320 = 66 720; edges 192/288/96/960/480; tau 2880 | yes |
| Period 3x59 040 + 5x66 720 = 510 720 = 10 640 ms | recomputed | correct | yes |
| Variant P (SCALE 1.2, build(3,5)) tables, partials, jitter (40 / 25, 0.995, 0.005*14), pulse, gains (0.35/0.8, 0.8/0.64/0.35, 0.8, exp) | `pass_scba_v3.py` | all transcribed correctly | yes |
| Other users of the old siren | grep crates/ tests/ Docs/ AI/ (no walkthroughs) | no other test, invariant or fixture pins it; only prose in tone.rs docs, `Docs/RING_CRATE.md:19`, `Docs/REMOTE_COMPANION.md:1787`, `AI/architect_spec_remote_ring.md:276,664`, matrix RNG6 row | yes |
| Next walkthrough number | `AI/walkthroughs` | last is 310, so 311 | yes |

I re-implemented the spec in Python (SplitMix64, per-voice state, reset at period start) and measured one period: peak 1.90 (chord); alarm 1 peaks at 0.58 of the global peak; the existing peak test window (first 4.5 s, after 1 s) reaches 0.967 of the peak, above the 0.75 floor; voiced 10 ms windows (RMS > 2 000, 961 windows) have zero-crossing estimates 3 250..4 350 Hz (inside 2 500..5 000, span 1 100 Hz > 700); silence gaps are exact zeros.

## 3. Pillar Analysis
- Pillars 1-5 (architecture, PAM deadline, panic safety, dependencies, confidentiality): PASS. The change is confined to a leaf crate with no I/O, no new dependency, no logging, unchanged public signatures. Failure scenario considered: `Tone::new()` now runs a 510 720-sample peak pass (about 4 M `sin`); it is `OnceLock`-cached, runs on the supervisor thread, and is far below real time in release (see F5 for debug).
- Pillar 6 (test integrity): the three migrations pin the old siren (2 s period, 0.5-3.5 kHz crossings, chunk-peak monotonic), are justified, and the owner authorization is stated (section 1 item 3, 2026-12-10). Each migrated test fails against the old siren (period 2 s vs 10.64 s, 700-1500 Hz is outside 2 500..5 000, s[k+period] differs). Caveat in F3.

## 4. Findings
1. **[MINOR]** Authorization wording: only `test_rng_tone_fade_in_is_monotonic_over_the_first_second` is named in the matrix RNG6 row; the periodic and siren-band tests belong to RNG-F1 / unlisted. Section 1 item 3 says "three RNG6 tests". Say "three tone tests (RNG6 / RNG-F1)" and update the RNG6 row to list the new test names, plus the RNG-F1 line at `architect_spec_remote_ring.md:664`.
2. **[MAJOR]** `test_rng_tone_alternates_two_alarms` says estimates "change monotonically over at least 300 ms". Measured estimates are quantised to 50 Hz and noisy (for example 3300, 3250, 3300 inside a sweep), so a strict per-window monotonic check fails on correct code and would tempt a later weakening. Define it exactly: compare estimates at least 100 ms apart (or fit a slope) with a tolerance of 100 Hz. Also define "5 windows of 10 ms at each expected offset" (suggest offsets `3.69 s + 1.39 s*k + 1.30 s`, k = 1..5, one 10 ms window fully inside the 90 ms gap) and assert that the 0.05 s gap of alarm 1 is not at the same offsets (power against an all-alarm-1 stream).
3. **[MINOR]** Red phase: the new tests reference `TONE_PERIOD_MS`, so they fail to compile (red by compile error). The tester should add a stub constant, or accept compile-red, so the assertion failures against the old siren are actually observed once.
4. **[MINOR]** The unchanged peak test requires peak > 0.75 x limit inside the first 4.5 s. It passes in my simulation (0.967) only thanks to the 0.18 s chord at about 4.03 s; alarm 1 alone reaches 0.58. Note this dependency in the spec, or the developer will see a failure when the PRNG seed or gains change. Owner's P file normalised at 0.3 full scale; the ring keeps `TONE_PEAK` 0.89 (a loudness change vs the preview), state this as deliberate.
5. **[MINOR]** Faithfulness notes to record in the spec: the reference shares one `random.Random(1)` stream and never resets voices, the spec uses three SplitMix64 streams reset every period (statistically equal, not bit-identical, acceptable); order of operations should be explicit (jitter update, then `f`, then phase advance, then partial sum `sin(2*m*ph)`); the debug-build cost of the one-off peak pass (about 4 M `sin`) should be bounded (for example tests share the `OnceLock`).
6. **[MINOR]** Doc list is incomplete: also amend the `tone.rs` module/const docs, `AI/architect_spec_remote_ring.md` lines 276 and 664, and the RNG6 matrix row text; `Docs/REMOTE_COMPANION.md` has two "2m" headings, name the one at line 1781.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

Re-evaluation (revised spec): the revised alternation test was checked against the Python re-implementation (second period, 20 ms estimate windows, 10 ms RMS windows, peak-0.89 i16 scale). Alarm 1, c=0..2: estimates +0.05 / +0.38 / +0.66 / +0.97 s = 4175-4200 / 3425 / 3425 / 4175 Hz (differences 750 Hz vs the 300 Hz margin); gap window at c*1.23+0.585 s RMS 0.0. Alarm 2, k=0..4: estimates at +0.05 / +0.25 s differ by at most 25 Hz (margin 150); gap window at 3.69+k*1.39+1.33 s RMS 0.0; window at 3.69+k*1.39+0.585 s RMS 8850-8890 (> 2 000). Finding 2 (MAJOR) is resolved; findings 1, 3-6 are addressed in the spec text. No open finding.

Previous verdict reason (resolved): finding 2 (unsound new test definition) is MAJOR; the segment tables, arithmetic and migration plan are otherwise faithful to variant P. Fixing finding 2 and noting findings 1, 3-6 in the spec is enough for APPROVED.
