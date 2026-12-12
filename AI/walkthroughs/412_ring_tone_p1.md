# Walkthrough 412 — Ring tone P1: a "pi, biiiiu" call replaces the PASS-style tone

- **Date**: 2026-12-12
- **Issue**: GitHub #743 (follows #737) — **Branch**: `feat/ring-tone-p1`
- **Decision**: owner decision of 2026-12-12, recorded as an amendment of ADR 2026-12-03
  "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"
- **Spec**: `AI/architect_spec_ring_tone_p1.md` (supersedes `AI/architect_spec_ring_pass_tone.md`)
- **Matrix criteria**: RNG6, RNG-F1
- **Number**: 409, 410 and 411 were claimed by parallel branches (411: lights part 3b), so this walkthrough is 412.

## 1. Context

The tone "P" chosen for #737 was synthesized from measurements of a public recording of an SCBA
PASS alarm and stays recognisable as that specific device. soos is a public repository, so the
owner replaced it. He listened to several original candidates on his laptop speakers and chose
P1: a short steady tone ("pi") followed by a longer falling tone ("biiiiu"), repeated without a
pause, with no grain (no jitter, no subharmonic). Its register is lower than P (about 1.6 to
2.3 kHz instead of 3.3 to 4.3 kHz), so laptop speakers render it somewhat quieter at the same
volume; the owner accepts this. The find-my ring and the intruder alarm share the tone, so both
change.

## 2. Change

- `crates/ring/src/tone.rs` is rewritten. One cycle of `TONE_PERIOD_MS` 460 ms (22 080 samples):
  70 ms steady 1600 Hz, 25 ms gap, 320 ms glide `2300 + (1750 - 2300) * x^0.6`, 45 ms gap. One
  voice with partials 1 / 0.22 / 0.14 / 0.06 (four `sin` calls per sample), 4 ms linear attack
  and release per tone. The phase is reset at each cycle start (after 45 ms of silence, so the
  reset is click-free) and frozen during the gaps; a compile-time assertion binds the segment
  lengths to `TONE_PERIOD_MS`.
- Normalisation: `scale = TONE_PEAK * i16::MAX / peak`, the peak of one raw cycle computed once
  per process (`OnceLock`) and floored at `f64::EPSILON`; the 1 s fade-in is unchanged.
- The P code is deleted: segment tables, SplitMix64 jitter, subharmonic, per-alarm scales and
  their assertion. The public API is unchanged except `TONE_PERIOD_MS` (10 640 -> 460); no caller
  changes.
- Docs: ADR amendment (2026-12-12), superseded note in the PASS-tone spec, amendment notes in
  `AI/architect_spec_remote_ring.md` (section 3.6 and RNG-F1), `Docs/RING_CRATE.md` tone row,
  `Docs/REMOTE_COMPANION.md` find-my and intruder sections, matrix RNG6.

## 3. Tests

The red contract (commit f218fc89, `crates/ring/tests/tone_tests.rs`) migrated five tests that
pinned P with the owner's authorization: the period (460 ms, exact over 20 periods after the
fade-in), the call band (every 10 ms window inside a tone reads 1.4 to 2.6 kHz, at least 30 such
windows, spread above 400 Hz), the structure ("pi" near 1.6 kHz, gap, "biiiiu" falling at least
300 Hz, gap), the fade-in compared with the first steady period (66 240 samples), and the full peak
reached in every period. The five other tone tests are unchanged. No test was modified in the
green phase.

## 4. Verification

- `cargo test --locked -p soos-ring --all-features`: all green.
- `cargo clippy --locked -p soos-ring --all-targets --all-features -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- Invariants filtered on `ring matrix walkthrough decision`: green.
- The owner preview `P1_rust.wav` was rendered from `Tone::next_chunk` itself (22 s at preview
  level), so what the owner hears is the shipped generator.
