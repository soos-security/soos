# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `feat/ring-pass-tone` (GitHub #737)
- **Base (merge-base)**: `b5d31fa`
- **Reviewed-Diff-Fingerprint**: `c5e7f11ee199dfba56a5fb15681c5e1ec51c548a24b43f59f06b9bab3d92fcf6`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_ring.md`,
  `AI/architect_spec_ring_pass_tone.md`, `AI/auditor_constraints_ring_pass_tone.md`,
  `AI/walkthroughs/311_ring_pass_tone.md`, `Docs/REMOTE_COMPANION.md`, `Docs/RING_CRATE.md`,
  `crates/ring/src/tone.rs`, `crates/ring/tests/tone_tests.rs`

## 1. Executive Summary

The diff replaces the generated two-second 700–1,500 Hz siren of `soos-ring` with a generated SCBA
PASS-style pattern (3 x alarm 1 + 5 x alarm 2, 10,640 ms period). The production change is confined to
`crates/ring/src/tone.rs`; the public API (`Tone::new`, `Tone::next_chunk`, `Default`, `Clone`, `Debug`)
is unchanged and one constant (`TONE_PERIOD_MS`) is added. No new dependency, no I/O, no unsafe, no
logging, no PAM/daemon/IPC surface touched. Three tone tests were migrated with a recorded owner
authorization (ADR amendment of 2026-12-10) and one test was added; every migrated test is at least as
strict as the one it replaces. `cargo test -p soos-ring --all-features` (all suites, 9/9 tone tests),
`cargo clippy -p soos-ring --all-targets --all-features -D warnings` and `cargo fmt --check` pass. The
`soos-invariants` suite (rebuilt for this checkout) passes every ring, matrix, ADR and walkthrough
contract; its 85 failures are all environmental on this NixOS host (`bash available` / `/bin/bash`
absent, installer harness detection) and touch no file of this diff.

## 2. Test Changes (mechanical listing, step 3)

- Test files touched: `crates/ring/tests/tone_tests.rs` only. No inline `mod tests` changes.
- The working-tree change versus `HEAD` in `tone_tests.rs` is `rustfmt` line wrapping only; the test
  contract is byte-identical between the red commit `0e09285` and `HEAD` (`git diff 0e09285 HEAD -- tone_tests.rs` empty).
- Removed/changed checks:
  - `test_rng_tone_fade_in_is_monotonic_over_the_first_second` -> `test_rng_tone_fade_in_scales_the_steady_pattern`.
    Old: chunk peaks non-decreasing over 10 chunks, first chunk peak x4 < tenth, first 8 samples < 2000.
    New: for every one of the 48,000 fade-in samples, `|s[k] - round(s[k+P] * k/48000)| <= 1`, plus the
    same first-8-samples check. Strictly stronger (pins every sample, implies the 4x ratio). Justified:
    a gapped pattern cannot have monotonic chunk peaks; owner authorization recorded in `AI/DECISIONS.md`.
  - `test_rng_tone_is_periodic_with_the_two_second_cycle` -> `test_rng_tone_is_periodic_with_the_pattern_period`.
    Old: 15 chunks equal 20 chunks later. New: `TONE_PERIOD_MS == 10_640` and sample-exact equality over
    more than one full period after the fade-in. Stronger. Justified by the new period.
  - `test_rng_tone_has_energy_in_the_siren_band` -> `test_rng_tone_has_energy_in_the_pass_band`.
    Old: 100..700 crossings per 100 ms chunk, `max > min`. New: every voiced 10 ms window of a full
    period in 2.5–5 kHz, more than 500 voiced windows, span > 700 Hz. The band moved by design (the
    acceptance line RNG6 / RNG-F1 is amended in the matrix and spec); the check is per 10 ms window over a
    whole period instead of per chunk over one second, so it is not weaker.
- New: `test_rng_tone_alternates_two_alarms` (sweep direction of alarm 1, both gaps at their own offsets,
  steady alarm 2 tone, alarm 1 gap offset voiced in alarm 2). It fails against plausible wrong
  implementations (no sweep, swapped order, shared gap, missing gap).
- Escape hatches added: none (`#[ignore]`, `should_panic`, tolerance/epsilon: none new; the `<= 1`
  rounding tolerance is the inherent double-rounding of an `i16` stream).
- Unchanged tests still rely on `CYCLE_CHUNKS = 20`; its comment was updated. `test_rng_tone_peak_bounded_and_never_clips`
  (45 chunks) still demands the peak above 3/4 of the limit, which holds because alarm 2 chords occur by 4.5 s (spec section 4, finding 4).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Segment arithmetic: alarm 1 = 450+120+50+420+190 = 1,230 ms = 59,040 samples; alarm 2 =
  340+180+390+190+200+90 = 1,390 ms = 66,720 samples; 3 x 59,040 + 5 x 66,720 = 510,720 = 10,640 ms x 48.
  The `const _: () = assert!(...)` binds the tables to `TONE_PERIOD_MS` at compile time. PASS.
- `locate`: `position < ALARM1_SPAN` picks alarm 1, modulo by non-zero `const` cycle lengths; the loop
  always finds a segment for an in-range offset; the fallback `seg(0, &[])` is unreachable and harmless
  (`n.max(1.0)` avoids a divide by zero; empty parts give silence). PASS.
- Periodicity: all voice state reset at `position == 0`; position wraps modulo `PERIOD_SAMPLES`; the
  `pattern_peak` pass uses a fresh `Pattern` that starts at the same position 0, so the normalisation peak
  is exactly the peak of the streamed periods. PASS.
- Test offsets checked by hand: alarm 1 gap 570–620 ms (window 585–595), alarm 2 gap 1,300–1,390 ms
  (window 1,330–1,340), alarm 2 at 585 ms is inside segment 3 (520–910 ms, voiced). PASS.
- Frequencies documented (3.3–4.32 kHz sweep, 3.864 kHz pulsed, chords 3.12–3.54 kHz) match `PITCH` 1.2 x
  the nominal tables. Docs consistent with code. PASS.
- Callers: `Tone::new()` is used only in `supervisor.rs` (setup and playback restart) on the supervisor
  worker thread, not on a Tokio thread; the one-off peak pass (`OnceLock`) runs there on the first ring.
  Whole tone test binary (debug) runs in 0.25 s, so the cost is negligible. PASS (see SUGGESTION 2).

### PAM Concurrency & Deadlines
- No change to `crates/pam`, the daemon or any IPC path. The tone runs on the ring supervisor/pump thread,
  bounded by the existing supervisor deadline. Not applicable / PASS.

### Panic Safety & Fail-Closed
- `tone.rs`: no `unwrap`/`expect`/`panic!`/`unreachable!`; only full-range slicing `&ALARM1[..]`; integer
  arithmetic is `saturating_*`, `wrapping_*` (PRNG) or modulo by non-zero consts; float division guarded
  (`n.max(1.0)`, peak floored at `f64::EPSILON`, attack/release lengths are non-zero consts); output
  rounded and clamped before the cast. A NaN cannot arise (finite inputs, `% TAU`). No path toward any
  authorization decision. PASS.

### Test Integrity & Anti-Weakening
- See section 2. Migrations are owner-authorized, recorded in the ADR amendment, the spec, the matrix row
  RNG6 and the walkthrough, and each replacement is stricter. Red phase verified by history (contract
  commit `0e09285` precedes the implementation `5356872` and declares only the constant). PASS.

### Memory, Bounds & Secrets
- No allocation per sample or chunk (const tables, partial slices `'static`); `Tone` grows by one small
  `Pattern` value. No logging, no frames/embeddings/credentials. Output magnitude <= `TONE_PEAK * i16::MAX`
  by construction (whole-period peak, exact periodicity, fade <= 1). The 1 s fade-in headphone safety
  measure is unchanged. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. `scripts/sync_issue.py --check` OK. PASS.

### English-Only Policy
- All code, comments, docs, commit messages in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `.agents/skills/dev-workflow/references/project-facts.md:30` (outside the diff) still
  describes `soos-ring` as owning a "generated siren tone"; update it to "generated PASS-style alarm tone"
  in this PR or a follow-up so agent context matches the code.
- **[SUGGESTION]** `crates/ring/src/tone.rs` `ALARM2` segments 4 and 5 (`SECOND_CHORD`, then its decaying
  tail) each apply their own 6 ms release / 4 ms attack, so the chord dips to zero for about 10 ms at the
  190 ms mark. This follows the spec table ("4 / 6 each") and the owner's chosen preview; confirm it is
  intended (a continuous chord would use `release_ms = 0`-equivalent edges at that boundary).
- **[SUGGESTION]** `crates/ring/src/supervisor.rs:641` — the first `Tone::new()` of a process computes the
  normalisation peak (one period, ~4 M `sin`) after `force_level`; warming the `OnceLock` when the
  supervisor thread spawns would remove that one-off delay between the volume override and the sound.
- **[SUGGESTION]** The spec says the commit carries `Closes #737`; the commits say `Refs #737`. Make sure the
  PR body closes #737.

## 5. Final Verdict

**VERDICT: APPROVED**
