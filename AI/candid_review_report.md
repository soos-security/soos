# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-presence-dsp`
- **Base (merge-base)**: `91ab2a90` (equals `origin/main`; reviewed HEAD `1cc1b95d`)
- **Reviewed-Diff-Fingerprint**: `f2d5a8742bba6afed14d0bdfaf533800d47a11aba259a2422f8dab4ed6587933`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/447_sonar_presence_dsp.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/README.md`, `Docs/SONAR_CRATE.md`, `crates/sonar/Cargo.toml`, `crates/sonar/src/{calibration,chirp,config,estimator,hint,lib,profile}.rs`,
  `crates/sonar/tests/it/{calibration_tests,chirp_tests,config_tests,estimator_tests,hint_tests,main,profile_tests,sim}.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/sonar_crate_contract.rs`

## 1. Executive Summary

Re-review of the full diff after fix commit `1cc1b95d` (on top of the first report `a4f7781f`, which requested
changes for one MAJOR: chirps starting at the 18 kHz floor with a 1 ms fade leaked -10 to -12 dB just under the floor
and about -37 dB in 100 Hz–17 kHz). The first review of `67ea889c` (DSP correctness, panic safety, bounds, Debug,
restrict-only mapping, #811 weakening bound in the ADR, registration, English) stands unchanged; this report covers
the delta and re-states the whole verdict.

The MAJOR is resolved: `SonarConfig::new` now refuses any sweep closer than `ceil(1500 / fade_ms)` Hz to the floor
or to the top limit (`ConfigError::SpectralMargin`), the default moved to 18.75–20.75 kHz, and the guarantee is
stated as a measured bound (`MIN_OUT_OF_BAND_REJECTION_DB` = 40 dB over 100 Hz..18 kHz) in code, docs, ADR and matrix.
Local gates pass: `cargo test -p soos-sonar` 27/27, clippy `-D warnings` clean, invariants `sonar`/`business_crates` 7/7.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch` (full diff vs `origin/main`): no removed/changed assertion of any
merged test, no `#[ignore]`/`#[cfg(any())]`/`should_panic`; the only `tolerance` hits are prose in the ADR and
walkthrough. All sonar tests are new in this unmerged PR. Delta against the first reviewed revision:
- SON1: default literals updated to the new default (18 750–20 750); the 44.1 kHz accepted top moved from 21 050 to
  20 300 because of the new margin, with a new `SpectralMargin` refusal at 20 301. New
  `test_son1_spectral_margin_is_enforced` pins the margin values and refuses the three reviewed configurations, with
  off-by-one checks on both sides (19 499 vs 19 500 at 1 ms, 18 749 and 21 251 vs 21 250 at 2 ms). Justified.
- SON3: the proptest now draws from all valid configs (both rates, fades 1..=5) instead of 48 kHz / 1 ms fade. Wider.
- SON4: the band checked now runs 100 Hz up to 18 kHz (was 17 kHz) at a 50 Hz step (was 100 Hz), with four fixed
  boundary cases, a refusal check on the reviewed configs, and a proptest over every valid config. Stronger.
- SON5: the raw-peak loop dropped bin 60 (it now starts at bin 150) and the 21 cm echo is located instead through
  `EchoProfile::change_magnitude` against a noise-free direct-path-only reference. Judged **not a weakening of the
  PR's claim**: with the new band the static tail of the direct path dominates the raw profile near bin 60, and the
  estimator never uses the raw peak, it compares against the baseline; the new check still fails on a wrong guard
  offset, wrong alignment or wrong conjugation (peak must be within 1 bin of 60), and the matrix row SON5 states the
  method explicitly. Residual: the reference and the near frame are both noise-free (SUGGESTION below).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Margin check order: it runs after the fade check, so `fade_ms >= 1`; `spectral_margin_hz(0)` is still defined
  (1 500 Hz) and `div_ceil` on a non-zero `u32` cannot panic; `saturating_add/sub` on the bounds. PASS.
- Independent numeric sweep (exact chirp formula re-implemented): every rate, every fade 1..=5, every chirp length
  5..=20 ms with fade <= length/4, widths 1/2/3 kHz, start exactly at `18 000 + margin`. Worst case -43.04 dB
  (48 kHz, 18 375–21 375 Hz, 18 ms, 4 ms fade), identical at a 10 Hz step; matches the claimed -43.0 dB. PASS.
- Would the new tests fail at the old configs? Yes: the three reviewed configs are asserted `Err(SpectralMargin)`,
  and the SON4 proptest draws starts from 18 000 Hz with 1 ms fades, where the unvalidated chirp measures about
  -10 dB, so removing the margin would fail it on most draws. The proptest is random (64 cases) and does not hit each
  exact boundary, but the fixed SON4 cases sit exactly on the boundary for fades 1, 2 (44.1 kHz) and 4, and my sweep
  covers fades 3 and 5. PASS.
- 44.1 kHz with a 1 ms fade now admits no band (start >= 19 500, end <= 19 550 < 1 kHz sweep): an explicit,
  documented consequence, refused rather than clamped. PASS.
- Direct-path argmax: now documented in code and ADR item (8) with its reliance on the latency jitter gate and the
  6 dB tolerance; hardware check in PR 5. Accepted.
- Restrict-only mapping, #811 weakening and its `sonar_max_unconfirmed_s` bound: unchanged from the first review. PASS.

### PAM Concurrency & Deadlines
- Not applicable: no PAM change, no dependent (SON17). PASS.

### Panic Safety & Fail-Closed
- New code: `change_magnitude` uses `get`; `spectral_margin_hz` is a total `const fn`. No new indexing, cast or
  division. PASS.

### Test Integrity & Anti-Weakening
- See §2. No merged test touched; the in-PR SON5 change is justified and documented. PASS.

### Memory, Bounds & Secrets
- No new allocation in production code; `change_magnitude` returns a scalar. PASS.

### Supply Chain & Automation
- No dependency, CI or script change in the delta. PASS.

### English-Only Policy
- Delta is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/sonar/tests/it/profile_tests.rs` (SON5 near-echo block) — the near-echo check renders
  both frames with `noise = 0.0`; adding the default noise to the `near` frame would make the bin-60 localisation
  also exercise noise robustness.
- **[SUGGESTION]** `crates/sonar/tests/it/chirp_tests.rs` — the fixed SON4 boundary cases cover fades 1, 2 and 4;
  adding fades 3 and 5 at `18 000 + spectral_margin_hz(fade)` would pin every fade's boundary deterministically.
- The MAJOR of the first report (`config.rs` validation, audibility guarantee) is **resolved**.

## 5. Final Verdict

**VERDICT: APPROVED**
