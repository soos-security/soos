# Plan Evaluation Report (re-evaluation of the revised spec)
- **Date**: 2026-12-12
- **Issue**: Ring tone P1 (two-part "pi, biiiiu" call) replacing tone "P" (GitHub #743, #737; matrix RNG6, spec RNG-F1)
- **Branch**: `feat/ring-tone-p1`
- **Base commit**: `bc7ba45d` (origin/main)
- **Spec**: `AI/architect_spec_ring_tone_p1.md` (uncommitted, revised after the first evaluation)

Method: the spec's generator (section 3: phase reset at each cycle start and frozen during the gaps,
4 ms linear edges, one-cycle peak normalisation, `round`, saturation, `fade = min(1, j / 48 000)`) was
re-implemented in plain Python. Every unchanged and migrated test of the revised contract was run
against it, reading the steady period at `n = RATE.div_ceil(period) * period` = 66 240 (section 4.1).
The script is `eval/sim.py` in the session scratchpad and is not committed.

## 1. Coverage Matrix
| Acceptance line / TDD test | Spec element | Simulated result |
|---|---|---|
| RNG6 deterministic, chunk-independent | unchanged tests | OK |
| RNG6 bounded peak, never clips | `test_rng_tone_peak_bounded_and_never_clips` (unchanged) | peak 29 163 <= 29 164, > 3/4 of the limit |
| Not silent after the fade-in | unchanged, chunks 10..19 | min chunk RMS 14 570 |
| RNG6 fade-in | migrated: `s[k]` vs `s[k + 66 240] * k / 48 000` (+-1) | 0 of 48 000 fail (unchanged version: 21 582 fail); first 8 samples 0 |
| RNG6 exact period | migrated: 460 ms, >= 20 periods | exact over 19 periods from `n` |
| RNG6 band | `test_rng_tone_has_energy_in_the_call_band`, >= 30 windows | 38 windows, all in 1 400..=2 600 Hz, span 650 Hz (> 400) |
| RNG6 structure | `test_rng_tone_is_a_pi_then_a_falling_biiiiu` | pi 1 600 Hz; gap RMS 0 at +80 ms and +425 ms; fall 400 Hz (>= 300) |
| RNG6 full peak | `test_rng_tone_reaches_the_full_peak_every_period` | every period 29 163 (>= 97 % = 28 289) |
| RNG-F1 / section 3.6 note | section 4.2 (`architect_spec_remote_ring.md` lines 276 and 664) | covered |

## 2. Facts Verified Against Code
| Fact | Location | Actual | Match |
|---|---|---|---|
| `TONE_PERIOD_MS` today 10 640; only consumers `tone.rs`, `tone_tests.rs` | grep `crates/` `tests/` | yes | yes |
| Callers use only `Tone::new` / `next_chunk` | `crates/ring/src/tools.rs:384`, `supervisor.rs:693,830` | yes | yes |
| 22 080 samples per cycle | 460 ms x 48 | 22 080 | yes |
| `n` = smallest multiple of the period >= 48 000 | 3 x 22 080 | 66 240 | yes |
| Gap behaviour matches the reference generator | `pibiu_variants.py` `render` | phase frozen during gaps | yes |
| Doc invariants on tone wording | `remote_ring_contract::test_rng_f6_docs_state_limits` | no tone words | no conflict |

## 3. Pillar Analysis
- **Architecture**: only `tone.rs`, its tests and docs change; there is no wire, route or restore impact. PASS.
- **PAM deadline**: not touched. PASS.
- **Panic safety**: peak floored at `f64::EPSILON`, saturating cast, no indexing. PASS.
- **Dependencies**: none added; the PRNG is removed. PASS.
- **Confidentiality**: no I/O, no logging. PASS.
- **Test integrity**: each migration is listed with its reason, and assertion strength is kept. The
  periodic, call-band and pi/biiiiu tests fail against P. The full-peak test would also pass against
  P; that is acceptable because it guards normalisation, not the tone shape. PASS.

## 4. Findings
1. **[MINOR]** The pi/biiiiu row of the migration table still says "in the second period", but
   section 4.1 requires every new test to read the steady period at `n`. Section 4.1 governs. The
   Tester should use `n`, and the architect may align the row's wording. The second period would
   also pass, because frequencies and silent gaps do not depend on gain.
2. **[MINOR]** Sections 4.1 and 4.2 come after section 6, which is cosmetic. The `freq at +110 ms`
   minus `freq at +380 ms` margin is 400 Hz against a 300 Hz threshold, so it is adequate but not
   wide.
3. **[RESOLVED]** All findings from the first evaluation are resolved: the fade-in migration,
   the phase wording, the steady-period helper, the minimum window count, and the RNG-F1 and
   section 3.6 notes.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
