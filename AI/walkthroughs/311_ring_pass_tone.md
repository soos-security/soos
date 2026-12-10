# Walkthrough 311 — PASS-style two-alarm ring tone

- **Date**: 2026-12-10
- **Issue**: GitHub #737 (no backlog id; follows #678) — **Branch**: `feat/ring-pass-tone`
- **Matrix criteria**: RNG6 (and spec row RNG-F1); amendment of ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"

## 1. Context

The find-my-PC ring played a two-second sine siren sweeping 700 to 1,500 Hz. It is loud but hard to locate by ear. The
owner wanted the sound of a firefighter PASS alarm, designed to find a person who stopped moving.

## 2. Owner tuning (2026-12-10)

Previews were rendered in Python and played on the owner's headset. The spectrogram of a public SCBA PASS alarm video
gave the structure: a buzzy saw sweep (about 2.75 to 3.6 kHz with a subharmonic, 1.23 s cycle) and a 40 Hz pulsed 3.22 kHz
tone broken by two lower chords (1.39 s cycle). The owner then asked for it higher (x 1.2), less buzzy (jitter 120 -> 40 Hz,
subharmonic 0.30 -> 0.08), keeping the cuts of the reference (a "smooth" version without cuts was rejected), and two fewer
cycles of each alarm (3 + 5 instead of 5 + 7). Variant "P" was chosen over a x 1.35 variant because laptop speakers and
hearing at a distance favour 3 to 4.5 kHz.

## 3. Change

- `crates/ring/src/tone.rs`: const segment tables for both alarms, three phase-continuous voices with per-voice
  SplitMix64 jitter, all state reset at the start of each 510,720-sample period (`TONE_PERIOD_MS` 10,640, bound to the
  tables by a compile-time assertion), peak computed once per process (`OnceLock`) for the `TONE_PEAK` 0.89 scale. Public
  API unchanged plus `TONE_PERIOD_MS`; no caller changed.
- Docs: ADR amendment, spec 3.6 note and RNG-F1 row, `Docs/RING_CRATE.md`, `Docs/REMOTE_COMPANION.md` section 2m, matrix RNG6.

## 4. Tests

Owner-authorized migration of three tests that pinned the old siren: periodicity over `TONE_PERIOD_MS`, every voiced
10 ms window in 2.5–5 kHz with a sweep span over 700 Hz, and a fade-in that equals the steady pattern times k / 48,000
sample by sample (stricter than the chunk-peak check). New `test_rng_tone_alternates_two_alarms` checks the sweeps, the
two gaps at their own offsets and the steady alarm 2 tone. The five other tone tests are unchanged. A Rust render of the
implementation was checked against the chosen preview by spectrogram.

## 5. Process

Spec `AI/architect_spec_ring_pass_tone.md`; plan evaluation REVISION_REQUIRED (unsound "monotonic" alternation test) then
APPROVED; audit `AI/auditor_constraints_ring_pass_tone.md` CLEARED; red contract 0e09285, implementation 5356872.
