# Walkthrough 447 — Experimental ultrasonic sonar presence: ADR and pure DSP crate (GitHub #819 PR 1)

- **Date**: 2026-12-19
- **Issue**: GitHub #819 (PR 1 of 5) — **Branch**: `feat/sonar-presence-dsp`
- **ADR**: 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing"
- **Matrix criteria**: SON1–SON20 verified, SON21 (hardware) pending
- **Behaviour**: unchanged. A new leaf crate `soos-sonar` that nothing depends on; no audio is
  played or recorded by any soos program yet

## 1. Context

The absence lock of #811 keeps the camera on for the whole unlocked session. The owner asked for
an opt-in sonar: the speaker plays an inaudible chirp, the microphone records the echo, and the
camera sleeps between events. This first PR fixes the design in an ADR and delivers the signal
processing as a pure crate, tested on synthetic signals only.

## 2. Decisions (ADR items)

1. **Restrict-only.** The sonar never unlocks and never locks on its own. Its verdicts map to
   four camera decisions (`SonarHint`): stay off, wake to confirm an absence (the lock still
   needs the camera, #811), wake for an arrival (the face consensus decides), camera-only. Because
   "stay off" relaxes the #811 watch, PR 3 bounds it with a periodic camera confirmation
   (`sonar_max_unconfirmed_s`, default 60 s).
2. **Audibility.** Band floor 18 kHz with a spectral margin of `ceil(1500 / fade_ms)` Hz above it
   (and under the top limit), so every accepted chirp keeps 100 Hz to 18 kHz at least 40 dB under
   its in-band peak; -20 dBFS sample cap, raised-cosine fades, emission only on the internal
   speaker, the sink volume never raised. Off by default, experimental, Advanced
   mode only, owner consent.
3. **Process split.** A sandboxed user-level helper in the owner's session owns the audio (PR 2);
   the root daemon only receives the verdict enum over its socket, checked with `SO_PEERCRED`
   (PR 3).
4. **Privacy.** No audio is stored, logged or sent; only the verdict and one bounded scalar
   leave the DSP.
5. **Calibration gate.** The mode refuses to enable when the band does not pass, the echo SNR is
   under 10 dB, the room moves, the latency jitters, or a frame is faulty.
6. **Range trend instead of phase Doppler.** The echo phase aliases above about 11 cm/s at 25
   pings per second; the least-squares trend of the moving echo's range does not.

## 3. The crate

`crates/sonar` (`soos-sonar`), `std` only, `#![forbid(unsafe_code)]`, workspace lints (no
`unwrap`, `expect`, panic, unchecked indexing or unchecked integer arithmetic outside tests):

| Module | Content |
|---|---|
| `config` | `SonarConfig` (validated band, amplitude, chirp, fade, range) and every bound constant |
| `chirp` | `Chirp`: emitted samples and Hann-tapered I/Q templates, `waveform_at` for simulations |
| `profile` | `EchoAnalyzer`, `EchoProfile`, `FrameFault`: frame checks, direct-path search, aligned echo window |
| `calibration` | `Calibrator`, `Baseline`, `CalibrationError`: the empty-room reference and its gates |
| `estimator` | `PresenceEstimator`, `EstimatorConfig`, `Verdict`, `UnknownCause`: hysteresis and trend |
| `hint` | `SonarHint`, `hint_for`: the only actions a verdict may ask for |

Two findings while turning the tests green: with a plain matched filter, the range sidelobes of
the direct path (0.3 at the microphone) hid echoes of 0.03, so the templates carry a Hann taper
and the guard after the direct path is `3 * rate / bandwidth`; and noise at twice the calibrated
level formed spurious trends, so a trend now needs a tracked echo at least 8 noise magnitudes
above the baseline and a line fit of R squared at least 0.8.

## 3a. Candid review follow-up

The first candid review (CHANGES_REQUESTED) measured that a sweep starting exactly at 18 kHz with
the minimum 1 ms fade leaked -8 to -12 dB just under the floor and about -37 dB in 100 Hz to
17 kHz, while SON4 only tested the default up to 17 kHz. A fade of length `F` spreads the chirp's
energy over about `1 / F` around its ends, so validation now requires a margin of
`ceil(1500 / fade_ms)` Hz between the floor and the sweep, and under the top limit
(`ConfigError::SpectralMargin`). A measurement over every chirp length, fade and both rates with
that margin gives a worst case of -43.0 dB from 100 Hz to 18 kHz, so the stated bound is 40 dB
(`MIN_OUT_OF_BAND_REJECTION_DB`). The default moved from 18.5–20.5 kHz to 18.75–20.75 kHz to keep
its 2 ms fade valid. SON4 now checks the bound up to the floor by property test over all valid
configurations at 44.1 and 48 kHz, plus explicit cases; SON1 shows the three reviewed
configurations refused. The direct-path search stays a plain maximum, documented as relying on
the calibration jitter gate and the 6 dB direct-level tolerance. Moving the band changed the
interference between the direct-path tail and an echo at bin 60, so SON5 now locates that near
echo against a direct-path-only reference with the new `EchoProfile::change_magnitude`, as the
estimator does, and checks the raw peak from bin 150 on.

## 4. Tests

- `crates/sonar/tests/it` (one binary, SON1–SON15): a deterministic room simulator (direct path,
  static reflectors, a person at a known delay, Gaussian noise, gain) drives the configuration,
  chirp spectrum, profile, calibration, estimator and hint suites, with proptest for the bounds,
  the amplitude cap and arbitrary frames.
- `soos-invariants::sonar_crate_contract` (SON16–SON20): crate rules, no I/O, no dependent, no
  unlock or lock name in the code, the exact hint set, the ADR, docs, trees and project facts.

## 5. Checks

`cargo test -p soos-sonar`, the `sonar_crate_contract` and `matrix_citations` invariant filters,
the whole invariants library once, `cargo fmt --all -- --check`, workspace clippy with
`-D warnings`, and the i686 check of `soos-sonar`. No dependency was added (proptest is already
in the lock file), so `cargo deny` was not rerun. Build cost: a leaf crate with no dependent; the
`cargo build --timings` critical path is unchanged.

## 6. Next

PR 2 audio helper, PR 3 presence integration with the hybrid tests, PR 4 setup, admin and GUI
switch, PR 5 hardware validation (ADR item (9)).
