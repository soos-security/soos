//! Generated alarm tone (spec section 3.6, matrix RNG6, RNG-F1).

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
    Tone, TONE_CHANNELS, TONE_CHUNK_MS, TONE_FADE_IN_MS, TONE_PEAK, TONE_SAMPLE_RATE_HZ,
};

const CHUNK: usize = (TONE_SAMPLE_RATE_HZ / 1000 * TONE_CHUNK_MS) as usize;
/// One siren cycle is two seconds (spec 3.6).
const CYCLE_CHUNKS: usize = 20;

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
fn test_rng_tone_fade_in_is_monotonic_over_the_first_second() {
    let all = chunks(12);
    let peaks: Vec<i32> = all.iter().map(|c| peak(c)).collect();
    for w in peaks[..10].windows(2) {
        assert!(w[0] <= w[1], "fade-in must not decrease: {peaks:?}");
    }
    assert!(
        peaks[0] * 4 < peaks[9],
        "the first chunk must be far quieter than the tenth: {peaks:?}"
    );
    // The very first samples start near zero (no click).
    assert!(all[0][..8].iter().all(|s| i32::from(*s).abs() < 2000));
}

#[test]
fn test_rng_tone_is_periodic_with_the_two_second_cycle() {
    let all = chunks(2 * CYCLE_CHUNKS + 5);
    // After the fade-in, chunk i and chunk i + 20 are identical (one cycle apart).
    for i in 10..(CYCLE_CHUNKS + 5) {
        assert_eq!(
            all[i],
            all[i + CYCLE_CHUNKS],
            "chunk {i} differs one cycle later"
        );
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
fn test_rng_tone_has_energy_in_the_siren_band() {
    // The sweep covers 700..1500 Hz: count zero crossings of a steady chunk, about 2 * f * 0.1 s.
    let all = chunks(CYCLE_CHUNKS);
    let crossings = |c: &[i16]| c.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
    let counts: Vec<usize> = all.iter().skip(10).map(|c| crossings(c)).collect();
    let min = *counts.iter().min().unwrap();
    let max = *counts.iter().max().unwrap();
    assert!(min >= 100, "lowest chunk has too few crossings: {min}");
    assert!(max <= 700, "highest chunk has too many crossings: {max}");
    assert!(max > min, "the siren must sweep, not hold one pitch");
}
