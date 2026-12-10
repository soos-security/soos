//! Generated alarm tone (spec section 3.6 as amended by `AI/architect_spec_ring_pass_tone.md`,
//! GitHub #737; matrix RNG6, RNG-F1). The periodic, band and fade-in tests were migrated from the
//! two-second siren to the PASS-style pattern with the owner's authorization of 2026-12-10.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_ring::{
    Tone, TONE_CHANNELS, TONE_CHUNK_MS, TONE_FADE_IN_MS, TONE_PEAK, TONE_PERIOD_MS,
    TONE_SAMPLE_RATE_HZ,
};

const CHUNK: usize = (TONE_SAMPLE_RATE_HZ / 1000 * TONE_CHUNK_MS) as usize;
/// The pattern period is 10.64 s; the unchanged tests below read about one second past the
/// fade-in, which the old siren called one cycle.
const CYCLE_CHUNKS: usize = 20;
/// Samples per second.
const RATE: usize = TONE_SAMPLE_RATE_HZ as usize;

fn chunks(n: usize) -> Vec<Vec<i16>> {
    let mut tone = Tone::new();
    (0..n)
        .map(|_| {
            let mut c = vec![0_i16; CHUNK];
            tone.next_chunk(&mut c);
            c
        })
        .collect()
}

fn peak(chunk: &[i16]) -> i32 {
    chunk.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0)
}

/// The first `n` samples of a fresh tone, generated in one call.
fn samples(n: usize) -> Vec<i16> {
    let mut tone = Tone::new();
    let mut out = vec![0_i16; n];
    tone.next_chunk(&mut out);
    out
}

/// Samples of one pattern period.
fn period() -> usize {
    TONE_PERIOD_MS as usize * RATE / 1000
}

/// Sample index of `seconds` inside the second period (no fade-in there).
fn at(seconds: f64) -> usize {
    period() + (seconds * RATE as f64).round() as usize
}

/// Zero-crossing frequency estimate over 20 ms starting at `start`.
fn freq_at(s: &[i16], start: usize) -> f64 {
    let w = &s[start..start + RATE / 50];
    let crossings = w.windows(2).filter(|p| (p[0] < 0) != (p[1] < 0)).count();
    crossings as f64 * 25.0
}

/// RMS over 10 ms starting at `start`.
fn rms_at(s: &[i16], start: usize) -> f64 {
    rms(&s[start..start + RATE / 100])
}

fn rms(chunk: &[i16]) -> f64 {
    let sum: f64 = chunk.iter().map(|s| f64::from(*s).powi(2)).sum();
    (sum / chunk.len() as f64).sqrt()
}

#[test]
fn test_rng_tone_format_constants() {
    assert_eq!(TONE_SAMPLE_RATE_HZ, 48_000);
    assert_eq!(TONE_CHANNELS, 1);
    assert_eq!(TONE_CHUNK_MS, 100);
    assert_eq!(TONE_FADE_IN_MS, 1_000);
    assert!((TONE_PEAK - 0.89).abs() < f32::EPSILON);
}

#[test]
fn test_rng_tone_peak_bounded_and_never_clips() {
    let limit = (f64::from(TONE_PEAK) * f64::from(i16::MAX)).ceil() as i32 + 1;
    let all = chunks(2 * CYCLE_CHUNKS + 5);
    let max = all.iter().map(|c| peak(c)).max().unwrap();
    assert!(max <= limit, "peak {max} exceeds {limit}");
    assert!(max < i32::from(i16::MAX), "the tone must never clip");
    // And it actually uses the headroom: a quiet tone would defeat the purpose.
    assert!(
        max > limit * 3 / 4,
        "peak {max} is far below the specified {limit}"
    );
}

#[test]
fn test_rng_tone_is_not_silent_after_the_fade_in() {
    let all = chunks(CYCLE_CHUNKS);
    for (i, c) in all.iter().enumerate().skip(10) {
        assert!(
            rms(c) > 1000.0,
            "chunk {i} is nearly silent: rms {}",
            rms(c)
        );
    }
}

#[test]
fn test_rng_tone_fade_in_scales_the_steady_pattern() {
    // Migrated (owner authorization 2026-12-10): the pattern has gaps, so chunk peaks cannot be
    // monotonic; instead every fade-in sample is the steady sample one period later times k / 48 000.
    let p = period();
    let s = samples(p + RATE);
    for k in 0..RATE {
        let expected = (f64::from(s[k + p]) * k as f64 / RATE as f64).round() as i32;
        let got = i32::from(s[k]);
        assert!(
            (got - expected).abs() <= 1,
            "sample {k}: {got} is not the steady pattern {} scaled by the fade-in",
            s[k + p]
        );
    }
    // The very first samples start near zero (no click).
    assert!(s[..8].iter().all(|v| i32::from(*v).abs() < 2000));
}

#[test]
fn test_rng_tone_is_periodic_with_the_pattern_period() {
    // Migrated (owner authorization 2026-12-10): 3 x alarm 1 (1.23 s) + 5 x alarm 2 (1.39 s).
    assert_eq!(TONE_PERIOD_MS, 10_640);
    let p = period();
    let s = samples(RATE + 2 * p + RATE);
    for k in RATE..(RATE + p + RATE) {
        assert_eq!(s[k], s[k + p], "sample {k} differs one period later");
    }
}

#[test]
fn test_rng_tone_is_deterministic() {
    assert_eq!(chunks(25), chunks(25));
}

#[test]
fn test_rng_tone_chunking_does_not_change_the_samples() {
    let mut a = Tone::new();
    let mut whole = vec![0_i16; CHUNK * 4];
    a.next_chunk(&mut whole);
    let mut b = Tone::new();
    let mut parts = Vec::new();
    for _ in 0..4 {
        let mut c = vec![0_i16; CHUNK];
        b.next_chunk(&mut c);
        parts.extend(c);
    }
    assert_eq!(whole, parts, "the stream must not depend on the chunk size");
}

#[test]
fn test_rng_tone_has_energy_in_the_pass_band() {
    // Migrated (owner authorization 2026-12-10): every voiced 10 ms window of one period sits in the
    // 2.5 to 5 kHz band where hearing is most sensitive and small speakers are efficient.
    let p = period();
    let s = samples(2 * p + RATE);
    let step = RATE / 100;
    let mut estimates = Vec::new();
    let mut start = p;
    while start + RATE / 50 <= 2 * p {
        if rms_at(&s, start) > 2000.0 {
            let w = &s[start..start + step];
            let crossings = w.windows(2).filter(|q| (q[0] < 0) != (q[1] < 0)).count();
            let hz = crossings as f64 * 50.0;
            assert!(
                (2_500.0..=5_000.0).contains(&hz),
                "window at sample {start} is at about {hz} Hz"
            );
            estimates.push(hz);
        }
        start += step;
    }
    assert!(
        estimates.len() > 500,
        "too few voiced windows: {}",
        estimates.len()
    );
    let min = estimates.iter().copied().fold(f64::MAX, f64::min);
    let max = estimates.iter().copied().fold(0.0, f64::max);
    assert!(max - min > 700.0, "the pattern must sweep: {min}..{max} Hz");
}

#[test]
fn test_rng_tone_alternates_two_alarms() {
    let s = samples(2 * period() + RATE);
    for c in 0..3 {
        let base = f64::from(c) * 1.23;
        let (hi, lo) = (freq_at(&s, at(base + 0.05)), freq_at(&s, at(base + 0.38)));
        assert!(
            hi - lo >= 300.0,
            "alarm 1 cycle {c} must sweep down: {hi} -> {lo} Hz"
        );
        let (lo, hi) = (freq_at(&s, at(base + 0.66)), freq_at(&s, at(base + 0.97)));
        assert!(
            hi - lo >= 300.0,
            "alarm 1 cycle {c} must sweep up: {lo} -> {hi} Hz"
        );
        let gap = rms_at(&s, at(base + 0.585));
        assert!(gap < 50.0, "alarm 1 cycle {c} must have its gap: rms {gap}");
    }
    for k in 0..5 {
        let base = 3.69 + f64::from(k) * 1.39;
        let (a, b) = (freq_at(&s, at(base + 0.05)), freq_at(&s, at(base + 0.25)));
        assert!(
            (a - b).abs() < 150.0,
            "alarm 2 cycle {k} must hold its tone: {a} vs {b} Hz"
        );
        let gap = rms_at(&s, at(base + 1.33));
        assert!(
            gap < 50.0,
            "alarm 2 cycle {k} must end with its gap: rms {gap}"
        );
        let voiced = rms_at(&s, at(base + 0.585));
        assert!(
            voiced > 2000.0,
            "alarm 2 cycle {k} must not reuse alarm 1's gap: rms {voiced}"
        );
    }
}

#[test]
fn test_rng_tone_each_alarm_reaches_the_full_peak() {
    // Owner decision of 2026-12-10 (after a loudness measurement): each alarm is normalised on its
    // own peak, so the sweeps of alarm 1 are not held 4.7 dB down by the chords of alarm 2.
    let limit = (f64::from(TONE_PEAK) * f64::from(i16::MAX)).ceil() as i32 + 1;
    let p = period();
    let s = samples(2 * p);
    let alarm1_end = at(3.69);
    let peak_of =
        |range: std::ops::Range<usize>| s[range].iter().map(|v| i32::from(*v).abs()).max().unwrap();
    let (a1, a2) = (peak_of(p..alarm1_end), peak_of(alarm1_end..2 * p));
    for (name, value) in [("alarm 1", a1), ("alarm 2", a2)] {
        assert!(value <= limit, "{name} peak {value} exceeds {limit}");
        assert!(
            value * 100 >= limit * 97,
            "{name} peak {value} is below the full peak {limit}"
        );
    }
}
