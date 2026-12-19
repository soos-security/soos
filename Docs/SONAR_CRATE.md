# `soos-sonar` Crate — Experimental Ultrasonic Sonar Presence DSP

## 1. Purpose

`soos-sonar` (`crates/sonar`) holds the pure signal processing of the **experimental**, opt-in ultrasonic sonar
presence sensing (GitHub #819, ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", matrix SON1 to
SON21).

The absence lock of #811 keeps the camera on for the whole unlocked session. The sonar is meant to let the camera
sleep between events: the speaker plays a short near-ultrasonic chirp, the microphone records it, and the echo
profile tells whether something is in front of the screen and whether it moves closer or away.

The sonar **never unlocks**. It senses *something*, never *someone*: it cannot lock on its own either, and it never
replaces face verification. Its verdicts only decide when the camera wakes (`SonarHint`, section 6).
Any doubt is `Unknown`, which means the camera-only behaviour of today.

It is a leaf business crate: `#![forbid(unsafe_code)]`, `std` only (no dependency), no audio, file or network I/O,
no clock, no thread, no logging. It reads the frames it is given and keeps no audio sample. Its only dependent is
the user-level audio helper `soos-sonar-helper` (PR 2, `Docs/SONAR_HELPER_CRATE.md`; `sonar_crate_contract`,
SON17); `pam_soos.so` never depends on it.

## 2. Delivery status

| PR | Content | Status |
|---|---|---|
| 1 | The ADR and this crate: chirp, matched filter, calibration gate, estimator, hints, synthetic-signal tests | Delivered (walkthrough 447) |
| 2 | User-level audio helper in the owner's session (PipeWire / PulseAudio tools, internal-speaker rule, self-test, buffer wiping, sandboxed user unit): `soos-sonar-helper`, `Docs/SONAR_HELPER_CRATE.md` | Delivered (walkthrough 448) |
| 3 | Presence integration (#819 PR 3): verdict report on the daemon socket (`Docs/IPC_PROTOCOL.md` §16), pure hybrid scheduler with the #811 watch in `soos-presence-core` (`sonar` module), bounded camera-off time (`sonar_max_unconfirmed_s`), mock sonar tests; the daemon does not depend on this crate | Delivered (walkthrough 449) |
| 4 | Setup Advanced-mode question, `soos-admin sonar`, status line, GUI row (off by default) | **Pending** |
| 5 | Hardware validation on real laptops (band response, false detections, power cost) | **Pending** |

## 3. Signal

| Constant | Value | Meaning |
|---|---|---|
| `BAND_FLOOR_HZ` | 18 000 Hz | Floor of the band; with the spectral margin, the leakage under it is bounded (below) |
| `BAND_CEILING_HZ` | 22 000 Hz | Top of the band; also at least `NYQUIST_GUARD_HZ` (1 kHz) under the Nyquist frequency |
| `MIN_BANDWIDTH_HZ` | 1 000 Hz | Smallest sweep |
| `MAX_AMPLITUDE` | 0.1 (-20 dBFS) | Hard cap of every emitted sample; default `DEFAULT_AMPLITUDE` 0.05 |
| `MIN_FADE_MS` | 1 ms | Raised-cosine fade at each end of the chirp; at most a quarter of the chirp |
| `SPECTRAL_MARGIN_HZ_MS` | 1 500 | The sweep starts `spectral_margin_hz(fade_ms) = ceil(1500 / fade_ms)` Hz above the floor and ends as far under the top limit (1 500 Hz at 1 ms, 750 Hz at 2 ms, 500 Hz at 3 ms) |
| `MIN_OUT_OF_BAND_REJECTION_DB` | 40 dB | Guaranteed rejection under the floor (below) |
| Chirp | 5 to 20 ms, default 10 ms with 2 ms fades, default sweep 18.75 to 20.75 kHz | 44.1 and 48 kHz devices only |

`SonarConfig::new` validates every bound and never clamps silently. `Chirp::generate` produces the samples to play
(first and last exactly zero, so pings never click) and the matched-filter templates.

**Spectral bound.** For every accepted configuration, the DFT magnitude of the emitted chirp at every frequency from
100 Hz up to `BAND_FLOOR_HZ` (sampled every 50 Hz) stays at least `MIN_OUT_OF_BAND_REJECTION_DB` (40 dB) under its
largest in-band magnitude. The fades spread energy over about `1 / fade` around the ends of the sweep, which is why the
margin scales with `1 / fade_ms`; without it a sweep starting at 18 kHz with a 1 ms fade leaked about -10 dB just
under the floor (candid review of 2026-12-19). The worst case measured over every chirp length, fade and rate with
the margin is -43.0 dB (48 kHz, 19 ms, 4 ms fade, 18 375 to 21 625 Hz). Test SON4 checks the bound by property test
over all valid configurations at 44.1 and 48 kHz, plus explicit cases.

The adapter of PR 2 never raises the sink volume: the cap bounds the emitted level at whatever volume the owner set.

## 4. Echo profile

`EchoAnalyzer::analyze` takes exactly `frame_len()` samples (at most `MAX_FRAME_SAMPLES`, 2 304) recorded from the
emission of one ping:

1. The frame is refused (`FrameFault`) when it has the wrong length, a non-finite sample, a sample at or above
   `CLIP_LEVEL` (0.99), or an RMS under `SILENCE_RMS` (digital silence: a muted microphone).
2. The direct speaker-to-microphone peak is the strongest correlation in the first `DIRECT_SEARCH_LAGS` (512) lags.
   On a laptop it dominates every echo; if a reflector ever won, the calibration latency jitter gate and the 6 dB
   direct-level tolerance of the estimator catch it, and PR 5 checks the assumption on hardware.
3. The `guard_lags()` after it (`3 * rate / bandwidth`, at most `MAX_GUARD_LAGS` 144) are skipped.
4. The complex correlation of the next `echo_lags()` lags (the round trip of `range_cm`, 30 to 200 cm, at most
   `MAX_ECHO_LAGS` 576) is the `EchoProfile`.

The template is Hann-tapered (a mismatched filter) so the range sidelobes of the strong direct path stay low. The
profile is aligned on the direct path, so a constant playback-to-capture latency does not move the echoes. The
first bins still hold a static tail of the direct path (about -25 dB in the simulation), which the baseline absorbs;
`EchoProfile::change_magnitude` gives the complex change of a bin against a reference profile.

## 5. Calibration and estimator

`Calibrator` takes 16 to 64 ping frames and 4 to 16 emission-free frames of the **empty room**. `finish` refuses
(`CalibrationError`), and the mode must stay off, when:

| Error | Gate |
|---|---|
| `NotEnoughFrames`, `TooManyFrames` | Frame counts |
| `BadFrame`, `Clipped`, `MicrophoneSilent` | Any faulty frame (sticky) |
| `BandNotPassed` | Direct-path peak under `MIN_DIRECT_SNR_DB` (30 dB) over the matched-filter noise |
| `EchoTooWeak` | Mean echo power under `MIN_ECHO_SNR_DB` (10 dB) over the noise |
| `RoomNotStill` | Empty-room profile variation above `MAX_BASELINE_VARIATION` (0.3) |
| `UnstableLatency` | Direct-path lag spread above `MAX_DIRECT_JITTER_LAGS` (2) |

`PresenceEstimator::observe` returns one `Verdict` per frame:

- `Present` / `Absent`: the relative change of the echo magnitudes against the baseline, with hysteresis
  (`EstimatorConfig`: enter at 0.25 for 3 frames, exit at 0.10 for 10 frames; exit strictly below enter).
- `Approaching` / `Leaving`: a coarse indicator from the least-squares range trend of the moving echo over
  `TREND_FRAMES` (8) motion frames. A frame counts as motion at `MOTION_NOISE_RATIO` (3) times the frame-to-frame
  change of noise; the tracked echo must stand `TREND_MIN_NOISE_MULTIPLE` (8) noise magnitudes above the baseline,
  the line must fit with R squared at least `MIN_TREND_FIT` (0.8), and the slope must reach
  `MIN_TREND_LAGS_PER_FRAME` (0.75). The range trend replaces a phase Doppler, which aliases above about 11 cm/s at
  25 pings per second.
- `Unknown(cause)`: `Settling` (not enough evidence yet), a frame fault, or `OutputChanged` when the direct-path
  level moved by more than `DIRECT_TOLERANCE_DB` (6 dB) from the baseline (volume changed, output muted, headphones
  or another sink). Every `Unknown` clears the evidence.

`change_permille` is the only scalar of a frame that leaves the crate (`0..=10_000`). `Debug` of `Chirp`,
`EchoProfile` and `Baseline` shows sizes only.

GitHub #819 PR 4 (owner decision of 2026-12-19: the calibrated baseline is kept between starts of the helper):
`Baseline::direct_magnitude`, `noise_power` and `magnitudes` are public, and `Baseline::restore(analyzer, direct,
noise, magnitudes)` rebuilds a baseline from them, applying again the gates the stored values allow (window length,
finite non-negative values, noise floor, direct-path SNR, echo SNR); the room-stillness and latency gates belong to the
calibration that produced them. These are echo magnitudes, one per lag of the echo window, never audio samples; the
crate still does no I/O (the record codec and the file live in `soos-sonar-helper`, `Docs/SONAR_HELPER_CRATE.md`
§5.1).

## 6. Restrict-only hints

`hint_for(verdict)` is the only mapping a consumer may use:

| Verdict | `SonarHint` | Effect (PR 3) |
|---|---|---|
| `Present` | `CameraMayStayOff` | The camera may sleep, but it still confirms the owner at least every `sonar_max_unconfirmed_s` |
| `Absent`, `Leaving` | `ConfirmAbsenceWithCamera` | The camera wakes; the session locks only if the camera also sees no owner (#811) |
| `Approaching` | `WakeCameraForArrival` | The camera wakes; the unchanged face consensus decides any unlock |
| `Unknown` | `CameraOnly` | The camera-only behaviour of today |

No hint unlocks or locks; the crate names no such call (SON18).

## 7. Limits

- Many laptop speakers and microphones cut off above about 16 to 18 kHz, or their DSP removes the band: the
  calibration then refuses with `BandNotPassed` or `EchoTooWeak`.
- Some young people and most pets (dogs, cats) hear 18 to 20 kHz tones. The level is capped and the mode is off by
  default, enabled only with the owner's consent.
- Pets, fans and someone passing behind the user can change the echo: this is why every lock needs a camera
  confirmation.
- The sonar shares the audio devices with music and calls; mixing is validated in PR 5.
- The thresholds come from simulations; PR 5 measures them on real laptops.

## 8. Build cost

Leaf crate with no dependency; its only dependent, `soos-sonar-helper`, is itself a leaf: the `cargo build --timings`
critical path of the workspace is unchanged.
