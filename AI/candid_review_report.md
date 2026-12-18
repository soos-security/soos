# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-presence-dsp`
- **Base (merge-base)**: `91ab2a90` (equals `origin/main`)
- **Reviewed-Diff-Fingerprint**: `a5a85bf672ad7899d6419ad9609b4b336e134e1c06515078c749a1717c778516`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/447_sonar_presence_dsp.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/README.md`, `Docs/SONAR_CRATE.md`, `crates/sonar/Cargo.toml`, `crates/sonar/src/{calibration,chirp,config,estimator,hint,lib,profile}.rs`,
  `crates/sonar/tests/it/{calibration_tests,chirp_tests,config_tests,estimator_tests,hint_tests,main,profile_tests,sim}.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/sonar_crate_contract.rs`

## 1. Executive Summary

New leaf crate `soos-sonar` (std only, `#![forbid(unsafe_code)]`, no dependent) with the DSP of the experimental
ultrasonic presence sensing, plus ADR, docs, matrix SON1–SON21 and invariant contract SON16–SON20. The DSP is
sound: the matched filter finds planted echoes at the right bin, alignment on the direct path holds, buffers are
bounded by constants, no panic path was found, `Debug` shows sizes only, and the restrict-only mapping is encoded
and pinned. Local gates pass (`cargo test -p soos-sonar` 24/24, clippy `-D warnings` clean, invariants
`sonar`/`business_crates` 7/7).

One MAJOR defect: the audibility guarantee ("nothing is ever emitted below 18 kHz", SON4 "at least 40 dB under
the in-band peak from 100 Hz to 17 kHz") holds only for the default configuration. `SonarConfig::new` accepts
configurations that violate it (start at 18 000 Hz with the 1 ms minimum fade), and SON4 tests only the default.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Removed/changed assertions (`^-` lines with `assert`, `#[test]`, `proptest!`, `should_panic`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`): **none**.
- Inline `mod tests` changes: **none**.
- Test files touched: all new (`crates/sonar/tests/it/*`, `tests/invariants/src/sonar_crate_contract.rs`) plus one
  added entry `"sonar"` in `test_business_crates_forbid_unsafe_code` and one `mod` line in `tests/invariants/src/lib.rs`
  (additive). No existing test weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Config validation: every bound returns an error, nothing out of range is clamped (start floor, Nyquist-guarded
  ceiling, bandwidth incl. reversed band, NaN/inf/zero/negative amplitude, chirp length, fade, range). The
  `.clamp(0, MAX_AMPLITUDE)` in `Chirp::generate` and the per-sample `clamp_amplitude` are defence-in-depth on an
  already validated value, applied after the fade multiplication. PASS.
- Worst-case derived lengths: chirp 960 + guard 144 + echo 560 (200 cm at 48 kHz) + search 512 - 1 = 2175 <=
  `MAX_FRAME_SAMPLES` 2304, so `frame_len` is never truncated and every echo-bin correlation window
  (`direct_lag <= 511`, `+ guard + echo_lags - 1 + chirp_len - 1`) lies inside the frame. PASS.
- Matched filter: correlation `sum x[lag+i] * conj(c[i])` with Hann-tapered I/Q templates scaled to unit gain;
  SON5 plants echoes at bins 60, 150 and 290.5 and asserts the peak within 1 bin and the magnitude within 0.01 of
  0.03; the alignment test moves the direct lag 0..500 and asserts the echo bin stays 120. A broken alignment,
  wrong conjugate or wrong guard offset would fail these. PASS.
- Audibility guarantee under arbitrary valid configs: **FINDING (MAJOR, see §4)**. Reproduced the exact chirp
  formula (window, phase, fade) numerically: default (18.5–20.5 kHz, 10 ms, 2 ms fade) gives -63.6 dB in
  100 Hz–17 kHz and -38.5 dB in 17–18 kHz, fine. But the valid configs 48 kHz 18 000–19 000 Hz 5 ms fade 1 ms,
  48 kHz 18 000–20 000 Hz 10 ms fade 1 ms and 44.1 kHz 18 000–19 050 Hz 5 ms fade 1 ms give -36.7 / -37.4 / -36.6 dB
  in 100 Hz–17 kHz (fails the SON4 -40 dB criterion) and -10 to -12 dB in 17–18 kHz, i.e. substantial energy below
  `BAND_FLOOR_HZ`, contradicting "Nothing is ever emitted below it" (`config.rs:7-9`, `Docs/SONAR_CRATE.md:35`,
  ADR item (2)). Cause: a 1 ms raised-cosine fade spreads about +/-1 kHz around the start frequency, and the start
  frequency may equal the floor. Aliasing is not an issue (top >= 1 kHz under Nyquist).
- Estimator: hysteresis counters reset correctly, any fault clears the evidence, a direct path moved > 6 dB
  (incl. a zero direct magnitude, `decibels` returns -inf) is `Unknown(OutputChanged)`. The trend verdict overrides
  the state (an `Approaching` may appear while `Undecided`): harmless, it only wakes the camera. PASS.
- Restrict-only: `hint_for` maps `Present -> CameraMayStayOff`, `Absent|Leaving -> ConfirmAbsenceWithCamera`,
  `Approaching -> WakeCameraForArrival`, `Unknown(_) -> CameraOnly`; no variant grants or locks, SON15 pins the
  table and SON18 pins the absence of unlock/lock calls. `WakeCameraForArrival` is documented as waking the camera
  for the unchanged face consensus. The #811 weakening of `CameraMayStayOff` is stated explicitly in the ADR
  (impostor case) with the `sonar_max_unconfirmed_s` bound (60 s, 10..=300 s) deferred to PR 3 and named as an open
  owner question. PASS for PR 1 (the bound itself is not code yet; PR 3 must implement and test it).
- Direct-path detection uses a plain argmax over 512 lags: a near reflection stronger than the direct path would
  be taken as the direct path. Mitigated by the calibration jitter gate and the 6 dB direct tolerance. SUGGESTION.

### PAM Concurrency & Deadlines
- Not applicable: no change to `crates/pam`, no dependent, SON17 pins that no crate depends on `soos-sonar`. PASS.

### Panic Safety & Fail-Closed
- Searched non-test code for indexing, `unwrap`/`expect`, division by zero, float->int casts: all accesses use
  `get`/iterators/`zip`; divisors are `max(1)`, a validated positive baseline energy/noise/direct magnitude, or
  guarded by `is_finite`; the one float->int cast (`change_permille`) is NaN- and range-checked first; `ms_to_samples`
  and lag maths use saturating u64 arithmetic. Proptests feed NaN/inf/out-of-range lengths without panic. Clippy
  with workspace lints is clean. PASS.
- Non-finite `change` maps to 0.0 (counts towards `Absent`), which only wakes the camera; unreachable with checked
  frames anyway. PASS.

### Test Integrity & Anti-Weakening
- No test modified or removed. The estimator tests would fail a broken estimator (fixed bins, trend sign, noise
  false positives over 3 seeds, fault clearing, volume change both directions). SON4 is the weak spot: it only
  checks the default configuration and stops at 17 kHz, so it cannot catch the defect above. FINDING (part of the
  MAJOR item).

### Memory, Bounds & Secrets
- All allocations sized by validated config lengths bounded by constants; wrong-length frames refused before work
  (`huge` frame test). Calibration counts capped at 64/16. No sample retained beyond the profile bins; `Chirp`,
  `EchoProfile`, `Baseline` have size-only `Debug` (asserted). No logging, no I/O. PASS.

### Supply Chain & Automation
- No normal dependency; `proptest = "1"` dev-dependency already in the workspace lock. No CI or script change. PASS.

### English-Only Policy
- Code, comments, docs, ADR, walkthrough and matrix rows are in English. PASS.
- Registration: workspace member, `Docs/SONAR_CRATE.md`, `Docs/README.md`, `AGENTS.md` and `AI/ARCHITECTURE.md`
  trees, project facts (40 -> 41), forbid-unsafe list entry; matrix IDs SON1–SON21 unique (no duplicate row IDs);
  walkthrough 447 unique. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `crates/sonar/src/config.rs:150-165` (validation in `SonarConfig::new`), `crates/sonar/src/config.rs:7-9`,
  `Docs/SONAR_CRATE.md:35`, `AI/DECISIONS.md` ADR item (2) — the audibility guarantee does not hold for every
  accepted configuration. `start_hz = BAND_FLOOR_HZ` combined with the 1 ms minimum fade (e.g.
  `SonarConfig::new(Hz48000, 18_000, 19_000, 5, 1, 0.1, 120)`) leaks energy at about -10 dB in 17–18 kHz and
  about -36.7 dB in 100 Hz–17 kHz, failing the SON4 -40 dB criterion and the documented "nothing is ever emitted
  below 18 kHz". Required correction: make validation enforce the spectral guarantee for every accepted config,
  for example require a spectral margin between `start_hz` and `BAND_FLOOR_HZ` derived from the fade
  (`start_hz >= BAND_FLOOR_HZ + k / fade_s`) and/or raise `MIN_FADE_MS`, or state precisely what is guaranteed
  (instantaneous frequency vs spectrum) and bound the leakage below the floor. Add a property test (additive,
  SON4) over valid configurations, both rates, checking 100 Hz up to `BAND_FLOOR_HZ` against the in-band peak.
- **[SUGGESTION]** `crates/sonar/src/profile.rs:224-236` — direct path is the argmax of the first 512 lags; a
  stronger early reflection would be taken as the direct path. Consider the first peak within N dB of the maximum,
  or document the reliance on the calibration jitter gate.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
