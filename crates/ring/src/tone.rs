//! Generated alarm tone (spec section 3.6): a two-second siren cycle (sweep 700 to 1500 Hz and
//! back) with a third harmonic, mono `s16le` at 48 kHz, one second of fade-in.
//!
//! The generator is a pure function of the sample index: the phase is the closed-form integral
//! of the triangular frequency sweep inside one cycle, so nothing accumulates and a 120 s ring
//! cannot lose precision.

pub const TONE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const TONE_CHANNELS: u16 = 1;
pub const TONE_CHUNK_MS: u32 = 100;
pub const TONE_FADE_IN_MS: u32 = 1_000;
pub const TONE_PEAK: f32 = 0.89;
/// Length of one full pattern (3 x alarm 1 + 5 x alarm 2), after which the stream repeats exactly.
pub const TONE_PERIOD_MS: u32 = 10_640;

/// Samples of one siren cycle (two seconds).
const CYCLE_SAMPLES: u64 = 2 * TONE_SAMPLE_RATE_HZ as u64;
/// Samples of one sweep direction (one second).
const HALF_SAMPLES: u64 = TONE_SAMPLE_RATE_HZ as u64;
/// Samples of the fade-in ramp.
const FADE_SAMPLES: u64 = (TONE_SAMPLE_RATE_HZ / 1000 * TONE_FADE_IN_MS) as u64;
/// Weight of the third harmonic (presence in the low-mid band of small speakers).
const HARMONIC_WEIGHT: f64 = 0.3;
/// Resolution of the one-off peak search used to normalise the waveform.
const NORMALISE_STEPS: u32 = 4096;

/// The waveform at phase `cycles` (in cycles, not radians), before normalisation.
fn shape(cycles: f64) -> f64 {
    let phase = std::f64::consts::TAU * cycles;
    phase.sin() + HARMONIC_WEIGHT * (3.0 * phase).sin()
}

/// Peak of [`shape`] over one period, found on a fine grid.
fn shape_peak() -> f64 {
    (0..NORMALISE_STEPS)
        .map(|i| shape(f64::from(i) / f64::from(NORMALISE_STEPS)).abs())
        .fold(0.0_f64, f64::max)
}

/// Phase of the sweep, in cycles, at sample `k` of the cycle (`k < CYCLE_SAMPLES`).
fn sweep_cycles(k: u64) -> f64 {
    let rate = f64::from(TONE_SAMPLE_RATE_HZ);
    if k < HALF_SAMPLES {
        let u = (k as f64) / rate;
        700.0 * u + 400.0 * u * u
    } else {
        let u = (k.saturating_sub(HALF_SAMPLES) as f64) / rate;
        1100.0 + 1500.0 * u - 400.0 * u * u
    }
}

#[derive(Debug, Clone)]
pub struct Tone {
    /// Index of the next sample, saturating (a 120 s ring is far below the bound).
    index: u64,
    /// Scale from [`shape`] to the `i16` range, including [`TONE_PEAK`].
    scale: f64,
}

impl Default for Tone {
    fn default() -> Self {
        Self::new()
    }
}

impl Tone {
    #[must_use]
    pub fn new() -> Self {
        let peak = shape_peak().max(f64::EPSILON);
        Self {
            index: 0,
            scale: f64::from(TONE_PEAK) * f64::from(i16::MAX) / peak,
        }
    }

    /// Fills `out` with the next samples. Deterministic and infinite.
    pub fn next_chunk(&mut self, out: &mut [i16]) {
        for slot in out.iter_mut() {
            let k = self.index % CYCLE_SAMPLES;
            let gain = if self.index >= FADE_SAMPLES {
                1.0
            } else {
                (self.index as f64) / (FADE_SAMPLES as f64)
            };
            let value = shape(sweep_cycles(k)) * self.scale * gain;
            *slot = saturating_i16(value);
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
