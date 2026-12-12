# Auditor Constraints — Ring Tone P1

- **Date**: 2026-12-12
- **Inputs**: `AI/architect_spec_ring_tone_p1.md` (plan evaluation APPROVED), red contract f218fc89
  (`crates/ring/tests/tone_tests.rs` only; 3 red, 7 green on P, all 10 confirmed green against a Python
  simulation of P1), current `crates/ring/src/tone.rs` (P).
- **Clearance: CLEARED**. The change is a pure, deterministic sample generator on the supervisor's playback
  thread: no input, no I/O, no configuration, no logging. The five migrated tests follow the owner's
  decision (P is recognisable as a specific device) and are at least as strict for P1 as the old ones were
  for P; `fade_in` and `full_peak_every_period` stay green on P because their properties hold for any
  periodic tone, and become checks of P1 once `TONE_PERIOD_MS` is 460.

## Developer constraints

1. Replace P completely: delete the P segment tables, the SplitMix64 jitter, the subharmonic, the per-alarm
   scales and their compile-time assertion; no dead code left.
2. No `unwrap`, `expect`, `panic!`, slice indexing or unchecked integer arithmetic in `tone.rs`; saturating
   or modulo arithmetic with non-zero `const` divisors; `#![forbid(unsafe_code)]` unchanged.
3. Exactly the waveform of spec §3: 70 ms 1600 Hz, 25 ms gap, 320 ms `2300 + (1750 - 2300) * x^0.6`, 45 ms
   gap; partials 1/0.22/0.14/0.06; 4 ms linear attack and release per tone segment; phase reset at each
   cycle start and frozen during gaps; `TONE_PERIOD_MS` 460 bound to the segment lengths by a
   compile-time assertion.
4. Normalisation from the peak of one cycle computed once per process (`OnceLock`), floored at
   `f64::EPSILON`; never exceed `TONE_PEAK * i16::MAX`; the 1 s fade-in unchanged.
5. No allocation per sample or per chunk; at most 4 `sin` calls per sample.
6. Avoid patterns the CI's newer clippy (rustc 1.98.1) rejects (e.g. `chunks_exact` with a constant size,
   manual `div_ceil`, needless range loops); the local toolchain is 1.95.
7. Change no test; docs per spec §6 and §4.2.
