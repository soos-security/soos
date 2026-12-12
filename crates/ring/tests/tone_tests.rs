//! Generated alarm tone (spec section 3.6 as amended by `AI/architect_spec_ring_tone_p1.md`,
//! GitHub #743; matrix RNG6, RNG-F1): the P1 call, a steady "pi" then a falling "biiiiu", repeated
//! every 460 ms. The periodic, band, structure, fade-in and peak tests were migrated to P1 with the
//! owner's authorization of 2026-12-12.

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
/// Two seconds of chunks: the unchanged tests below read about one second past the one-second
/// fade-in, which spans more than two 460 ms P1 calls.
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

/// First sample of the first steady period: the first period boundary at or after the end of the
/// one-second fade-in (`RATE.div_ceil(period) * period`, 66 240 samples for P1).
fn steady() -> usize {
    RATE.div_ceil(period()) * period()
}

/// Sample index of `seconds` inside the first steady period (no fade-in there).
fn at(seconds: f64) -> usize {
    steady() + (seconds * RATE as f64).round() as usize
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
    // Migrated (owner authorization 2026-12-12): the call has gaps, so chunk peaks cannot be
    // monotonic; instead every fade-in sample is the same phase of the first steady period (a whole
    // number of periods later, past the fade-in) times k / 48 000.
    let n = steady();
    assert!(n >= RATE, "the steady period must start after the fade-in");
    let s = samples(n + RATE);
    for k in 0..RATE {
        let expected = (f64::from(s[k + n]) * k as f64 / RATE as f64).round() as i32;
        let got = i32::from(s[k]);
        assert!(
            (got - expected).abs() <= 1,
            "sample {k}: {got} is not the steady pattern {} scaled by the fade-in",
            s[k + n]
        );
    }
    // The very first samples start near zero (no click).
    assert!(s[..8].iter().all(|v| i32::from(*v).abs() < 2000));
}

#[test]
fn test_rng_tone_is_periodic_with_the_pattern_period() {
    // Migrated (owner authorization 2026-12-12): "pi" 70 ms, gap 25 ms, "biiiiu" 320 ms, gap 45 ms.
    assert_eq!(TONE_PERIOD_MS, 460);
    let p = period();
    let n = steady();
    let s = samples(n + 21 * p);
    for k in n..(n + 20 * p) {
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
fn test_rng_tone_has_energy_in_the_call_band() {
    // Migrated (owner authorization 2026-12-12): every 10 ms window of one steady period that lies
    // entirely inside a tone (its first and last 2 ms both voiced) sits in the 1.4 to 2.6 kHz call
    // band. A window straddling a silence edge reads low and is excluded by that rule.
    let p = period();
    let n = steady();
    let s = samples(n + p);
    let step = RATE / 100;
    let edge = RATE / 500;
    let mut estimates = Vec::new();
    let mut start = n;
    while start + step <= n + p {
        let w = &s[start..start + step];
        if rms(&w[..edge]) > 1000.0 && rms(&w[step - edge..]) > 1000.0 {
            let crossings = w.windows(2).filter(|q| (q[0] < 0) != (q[1] < 0)).count();
            let hz = crossings as f64 * 50.0;
            assert!(
                (1_400.0..=2_600.0).contains(&hz),
                "window at sample {start} is at about {hz} Hz"
            );
            estimates.push(hz);
        }
        start += step;
    }
    assert!(
        estimates.len() >= 30,
        "too few windows inside a tone: {}",
        estimates.len()
    );
    let min = estimates.iter().copied().fold(f64::MAX, f64::min);
    let max = estimates.iter().copied().fold(0.0, f64::max);
    assert!(
        max - min > 400.0,
        "the call must change pitch: {min}..{max} Hz"
    );
}

#[test]
fn test_rng_tone_is_a_pi_then_a_falling_biiiiu() {
    // Migrated (owner authorization 2026-12-12): a steady "pi", a gap, a falling "biiiiu", a gap.
    let s = samples(steady() + period());
    let pi = freq_at(&s, at(0.020));
    assert!(
        (1_450.0..=1_750.0).contains(&pi),
        "the pi must be a steady tone near 1600 Hz: {pi} Hz"
    );
    let gap = rms_at(&s, at(0.080));
    assert!(gap < 50.0, "the pi must be followed by a gap: rms {gap}");
    let (hi, lo) = (freq_at(&s, at(0.110)), freq_at(&s, at(0.380)));
    assert!(hi - lo >= 300.0, "the biiiiu must fall: {hi} -> {lo} Hz");
    let gap = rms_at(&s, at(0.425));
    assert!(gap < 50.0, "the biiiiu must end with a gap: rms {gap}");
}

#[test]
fn test_rng_tone_reaches_the_full_peak_every_period() {
    // Migrated (owner authorization 2026-12-12): one call is normalised on its own peak, so every
    // steady period reaches the full peak.
    let limit = (f64::from(TONE_PEAK) * f64::from(i16::MAX)).ceil() as i32 + 1;
    let p = period();
    let n = steady();
    let s = samples(n + 10 * p);
    for c in 0..10 {
        let start = n + c * p;
        let value = s[start..start + p]
            .iter()
            .map(|v| i32::from(*v).abs())
            .max()
            .unwrap();
        assert!(value <= limit, "period {c} peak {value} exceeds {limit}");
        assert!(
            value * 100 >= limit * 97,
            "period {c} peak {value} is below the full peak {limit}"
        );
    }
}
