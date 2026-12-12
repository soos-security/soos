//! Generated alarm tone (spec `AI/architect_spec_ring_tone_p1.md`, amending section 3.6 of
//! `AI/architect_spec_remote_ring.md`; GitHub #743): the P1 call, mono `s16le` at 48 kHz, one
//! second of fade-in.
//!
//! Each [`TONE_PERIOD_MS`] cycle is a short steady "pi" (1600 Hz), a gap, a longer "biiiiu" falling
//! from 2300 Hz to 1750 Hz, and a second gap; then it repeats. One voice with four harmonic
//! partials sounds both tones: its phase is reset at the start of every cycle and frozen during the
//! gaps, so the stream is exactly periodic after the fade-in and no accumulator outlives one cycle.
//! The generator is sequential and deterministic, so the stream does not depend on the chunk size.

use std::f64::consts::TAU;
use std::sync::OnceLock;

pub const TONE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const TONE_CHANNELS: u16 = 1;
pub const TONE_CHUNK_MS: u32 = 100;
pub const TONE_FADE_IN_MS: u32 = 1_000;
pub const TONE_PEAK: f32 = 0.89;
/// Length of one P1 cycle ("pi", gap, "biiiiu", gap), after which the stream repeats exactly.
pub const TONE_PERIOD_MS: u32 = 460;

/// Samples per millisecond.
const SAMPLES_PER_MS: u64 = (TONE_SAMPLE_RATE_HZ / 1000) as u64;
/// Samples of one cycle.
const PERIOD_SAMPLES: u64 = TONE_PERIOD_MS as u64 * SAMPLES_PER_MS;
/// Samples of the fade-in ramp.
const FADE_SAMPLES: u64 = TONE_FADE_IN_MS as u64 * SAMPLES_PER_MS;
/// Sample rate as a float.
const RATE: f64 = TONE_SAMPLE_RATE_HZ as f64;
/// Linear attack and release of every tone segment, in samples (4 ms).
const EDGE_SAMPLES: f64 = 192.0;
/// Partials of the voice: (multiple of the frequency, weight). No subharmonic, no jitter.
const PARTIALS: [(f64, f64); 4] = [(1.0, 1.0), (2.0, 0.22), (3.0, 0.14), (4.0, 0.06)];
/// Exponent of the "biiiiu" glide: `f = from + (to - from) * x^GLIDE_EXPONENT`.
const GLIDE_EXPONENT: f64 = 0.6;

/// What sounds during a segment of the cycle.
#[derive(Debug, Clone, Copy)]
enum Sound {
    /// Silence; the phase is frozen.
    Gap,
    /// A steady tone at the given frequency.
    Steady(f64),
    /// A glide from the first to the second frequency, shaped by [`GLIDE_EXPONENT`].
    Glide(f64, f64),
}

/// A stretch of the cycle: its length in milliseconds and what sounds during it.
#[derive(Debug, Clone, Copy)]
struct Segment {
    ms: u64,
    sound: Sound,
}

/// One P1 cycle: "pi", gap, "biiiiu", gap.
const CYCLE: [Segment; 4] = [
    Segment {
        ms: 70,
        sound: Sound::Steady(1_600.0),
    },
    Segment {
        ms: 25,
        sound: Sound::Gap,
    },
    Segment {
        ms: 320,
        sound: Sound::Glide(2_300.0, 1_750.0),
    },
    Segment {
        ms: 45,
        sound: Sound::Gap,
    },
];

/// Samples in `ms` milliseconds.
const fn ms_samples(ms: u64) -> u64 {
    ms.saturating_mul(SAMPLES_PER_MS)
}

/// Samples of one cycle of `segments`.
const fn cycle_samples(segments: &[Segment]) -> u64 {
    match segments.split_first() {
        Some((first, rest)) => ms_samples(first.ms).saturating_add(cycle_samples(rest)),
        None => 0,
    }
}

// The segments must describe exactly one period.
const _: () = assert!(cycle_samples(&CYCLE) == PERIOD_SAMPLES);

/// Unscaled, unfaded cycle generator: position in the cycle and the voice phase.
#[derive(Debug, Clone)]
struct Pattern {
    position: u64,
    /// Fundamental phase in radians, in `[0, TAU)`.
    phase: f64,
}

impl Pattern {
    const fn new() -> Self {
        Self {
            position: 0,
            phase: 0.0,
        }
    }

    /// The segment that plays at `position` and the sample index inside it.
    fn locate(position: u64) -> (Segment, u64) {
        let mut offset = position % PERIOD_SAMPLES;
        for segment in CYCLE {
            let len = ms_samples(segment.ms);
            if offset < len {
                return (segment, offset);
            }
            offset = offset.saturating_sub(len);
        }
        (
            Segment {
                ms: 0,
                sound: Sound::Gap,
            },
            0,
        )
    }

    fn next_raw(&mut self) -> f64 {
        if self.position == 0 {
            self.phase = 0.0;
        }
        let (segment, i) = Self::locate(self.position);
        self.position = self.position.saturating_add(1) % PERIOD_SAMPLES;
        #[allow(
            clippy::cast_precision_loss,
            reason = "sample counts are below 2^20, exact in an f64"
        )]
        let (i, n) = (i as f64, ms_samples(segment.ms) as f64);
        let x = i / n.max(1.0);
        let freq = match segment.sound {
            Sound::Gap => return 0.0,
            Sound::Steady(hz) => hz,
            Sound::Glide(from, to) => from + (to - from) * x.powf(GLIDE_EXPONENT),
        };
        self.phase = (self.phase + TAU * freq / RATE) % TAU;
        let edge = (i / EDGE_SAMPLES).min((n - i) / EDGE_SAMPLES).min(1.0);
        let wave: f64 = PARTIALS
            .iter()
            .map(|&(multiple, weight)| weight * (self.phase * multiple).sin())
            .sum();
        edge * wave
    }
}

/// Largest absolute raw value of one cycle, computed once per process, floored at `f64::EPSILON`.
fn cycle_peak() -> f64 {
    static PEAK: OnceLock<f64> = OnceLock::new();
    *PEAK.get_or_init(|| {
        let mut pattern = Pattern::new();
        (0..PERIOD_SAMPLES)
            .map(|_| pattern.next_raw().abs())
            .fold(0.0_f64, f64::max)
            .max(f64::EPSILON)
    })
}

#[derive(Debug, Clone)]
pub struct Tone {
    /// Index of the next sample, saturating (a 120 s ring is far below the bound).
    index: u64,
    /// Scale from the raw cycle to the `i16` range, including [`TONE_PEAK`].
    scale: f64,
    pattern: Pattern,
}

impl Default for Tone {
    fn default() -> Self {
        Self::new()
    }
}

impl Tone {
    #[must_use]
    pub fn new() -> Self {
        Self {
            index: 0,
            scale: f64::from(TONE_PEAK) * f64::from(i16::MAX) / cycle_peak(),
            pattern: Pattern::new(),
        }
    }

    /// Fills `out` with the next samples. Deterministic and infinite.
    pub fn next_chunk(&mut self, out: &mut [i16]) {
        for slot in out.iter_mut() {
            #[allow(
                clippy::cast_precision_loss,
                reason = "the index is below FADE_SAMPLES (48 000) in this branch"
            )]
            let gain = if self.index >= FADE_SAMPLES {
                1.0
            } else {
                (self.index as f64) / (FADE_SAMPLES as f64)
            };
            *slot = saturating_i16(self.pattern.next_raw() * self.scale * gain);
            self.index = self.index.saturating_add(1);
        }
    }
}

/// Rounds and saturates to the `i16` range.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the value is clamped to the i16 range before the cast"
)]
fn saturating_i16(value: f64) -> i16 {
    value
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}
