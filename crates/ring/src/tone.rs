//! Generated alarm tone (spec `AI/architect_spec_ring_pass_tone.md`, amending section 3.6 of
//! `AI/architect_spec_remote_ring.md`; GitHub #737): an SCBA PASS-style pattern of two alarms
//! that alternate, mono `s16le` at 48 kHz, one second of fade-in.
//!
//! Alarm 1 is a saw sweep with a light grain (three cycles), alarm 2 a pulsed high tone broken by
//! two lower chords (five cycles); the whole pattern lasts [`TONE_PERIOD_MS`] and then repeats
//! exactly, because every piece of generator state is reset at the start of each period. The
//! generator is sequential and deterministic (fixed-seed PRNG for the grain), so the stream does
//! not depend on the chunk size and no accumulator outlives one period.

use std::f64::consts::TAU;
use std::sync::OnceLock;

pub const TONE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const TONE_CHANNELS: u16 = 1;
pub const TONE_CHUNK_MS: u32 = 100;
pub const TONE_FADE_IN_MS: u32 = 1_000;
pub const TONE_PEAK: f32 = 0.89;
/// Length of one full pattern (3 x alarm 1 + 5 x alarm 2), after which the stream repeats exactly.
pub const TONE_PERIOD_MS: u32 = 10_640;

/// Samples per millisecond.
const SAMPLES_PER_MS: u64 = (TONE_SAMPLE_RATE_HZ / 1000) as u64;
/// Samples of one full pattern.
const PERIOD_SAMPLES: u64 = TONE_PERIOD_MS as u64 * SAMPLES_PER_MS;
/// Samples of the fade-in ramp.
const FADE_SAMPLES: u64 = TONE_FADE_IN_MS as u64 * SAMPLES_PER_MS;
/// Sample rate as a float.
const RATE: f64 = TONE_SAMPLE_RATE_HZ as f64;
/// Pitch factor applied to every nominal frequency (owner choice "P": 1.2 x the reference).
const PITCH: f64 = 1.2;
/// Cycles of alarm 1, then of alarm 2, in one period.
const ALARM1_CYCLES: u64 = 3;
const ALARM2_CYCLES: u64 = 5;
/// Time constant of the decaying chord at the end of an alarm 2 cycle, in samples (60 ms).
const TAIL_DECAY_SAMPLES: f64 = 2_880.0;
/// Pulse rate and depth of the alarm 2 high tone.
const PULSE_HZ: f64 = 40.0;
const PULSE_DEPTH: f64 = 0.55;
/// Low-pass coefficient and range of the frequency jitter.
const JITTER_KEEP: f64 = 0.995;
const JITTER_RANGE: f64 = 14.0;

/// Timbre of a part: its partials (multiple of the frequency, weight) and its jitter in Hz.
#[derive(Debug, Clone, Copy)]
struct Timbre {
    partials: &'static [(f64, f64)],
    jitter_hz: f64,
}

/// Alarm 1: weak subharmonic and upper partials, the grain of a piezo element.
const GRAINY: Timbre = Timbre {
    partials: &[(0.5, 0.08), (1.0, 1.0), (1.5, 0.03), (2.0, 0.12)],
    jitter_hz: 40.0,
};
/// Alarm 2: a clean tone with a second harmonic.
const CLEAN: Timbre = Timbre {
    partials: &[(1.0, 1.0), (2.0, 0.18)],
    jitter_hz: 25.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceId {
    High,
    ChordTop,
    ChordLow,
}

/// One sounding element of a segment.
#[derive(Debug, Clone, Copy)]
struct Part {
    voice: VoiceId,
    /// Nominal frequency at the start and at the end of the segment (linear in between).
    from_hz: f64,
    to_hz: f64,
    gain: f64,
    pulsed: bool,
    timbre: Timbre,
    attack_ms: u64,
    release_ms: u64,
}

/// A stretch of the pattern: its length and what sounds during it (nothing for a gap).
#[derive(Debug, Clone, Copy)]
struct Segment {
    ms: u64,
    parts: &'static [Part],
    decays: bool,
}

const fn part(voice: VoiceId, from_hz: f64, to_hz: f64, gain: f64, timbre: Timbre) -> Part {
    Part {
        voice,
        from_hz,
        to_hz,
        gain,
        pulsed: false,
        timbre,
        attack_ms: 4,
        release_ms: 6,
    }
}

const fn high(gain: f64) -> Part {
    Part {
        pulsed: true,
        ..part(VoiceId::High, 3_220.0, 3_220.0, gain, CLEAN)
    }
}

const fn with_edges(p: Part, attack_ms: u64, release_ms: u64) -> Part {
    Part {
        attack_ms,
        release_ms,
        ..p
    }
}

const fn seg(ms: u64, parts: &'static [Part]) -> Segment {
    Segment {
        ms,
        parts,
        decays: false,
    }
}

/// Alarm 1 cycle (1.23 s): sweep down, quiet hold, gap, sweep up, hold at the top.
const ALARM1: [Segment; 5] = [
    seg(450, &[part(VoiceId::High, 3_600.0, 2_750.0, 1.0, GRAINY)]),
    seg(
        120,
        &[with_edges(
            part(VoiceId::High, 2_750.0, 2_750.0, 0.35, GRAINY),
            2,
            20,
        )],
    ),
    seg(50, &[]),
    seg(420, &[part(VoiceId::High, 2_750.0, 3_600.0, 1.0, GRAINY)]),
    seg(
        190,
        &[with_edges(
            part(VoiceId::High, 3_600.0, 3_600.0, 0.8, GRAINY),
            2,
            10,
        )],
    ),
];

/// Alarm 2 cycle (1.39 s): pulsed high tone, first chord, high tone, second chord, its decaying
/// tail, gap.
const ALARM2: [Segment; 6] = [
    seg(340, &[high(1.0)]),
    seg(
        180,
        &[
            part(VoiceId::ChordTop, 2_950.0, 2_950.0, 0.8, CLEAN),
            part(VoiceId::ChordLow, 2_700.0, 2_700.0, 0.64, CLEAN),
            high(0.35),
        ],
    ),
    seg(390, &[high(1.0)]),
    seg(190, &SECOND_CHORD),
    Segment {
        ms: 200,
        parts: &SECOND_CHORD,
        decays: true,
    },
    seg(90, &[]),
];

const SECOND_CHORD: [Part; 2] = [
    part(VoiceId::ChordTop, 2_950.0, 2_950.0, 1.0, CLEAN),
    part(VoiceId::ChordLow, 2_600.0, 2_600.0, 0.8, CLEAN),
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

const ALARM1_SAMPLES: u64 = cycle_samples(&ALARM1);
const ALARM2_SAMPLES: u64 = cycle_samples(&ALARM2);
const ALARM1_SPAN: u64 = ALARM1_CYCLES * ALARM1_SAMPLES;

// The constants above must describe exactly one period.
const _: () = assert!(ALARM1_SPAN + ALARM2_CYCLES * ALARM2_SAMPLES == PERIOD_SAMPLES);

/// A phase-continuous oscillator with its own frequency jitter and PRNG.
#[derive(Debug, Clone)]
struct Voice {
    /// Base phase in radians; it advances at half the frequency (room for a subharmonic).
    phase: f64,
    jitter: f64,
    rng: u64,
    seed: u64,
}

impl Voice {
    const fn new(seed: u64) -> Self {
        Self {
            phase: 0.0,
            jitter: 0.0,
            rng: seed,
            seed,
        }
    }

    fn reset(&mut self) {
        *self = Self::new(self.seed);
    }

    /// SplitMix64, mapped to `[-1, 1)`.
    #[allow(
        clippy::cast_precision_loss,
        reason = "53 random bits fit an f64 mantissa exactly"
    )]
    fn uniform(&mut self) -> f64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 11) as f64) * (2.0 / 9_007_199_254_740_992.0) - 1.0
    }

    /// Advances one sample at `nominal_hz` and returns the unscaled waveform.
    fn step(&mut self, nominal_hz: f64, timbre: Timbre) -> f64 {
        self.jitter =
            JITTER_KEEP * self.jitter + (1.0 - JITTER_KEEP) * JITTER_RANGE * self.uniform();
        let freq = PITCH * nominal_hz + timbre.jitter_hz * self.jitter;
        self.phase = (self.phase + TAU * (freq / 2.0) / RATE) % TAU;
        timbre
            .partials
            .iter()
            .map(|&(multiple, weight)| weight * (self.phase * (multiple * 2.0)).sin())
            .sum()
    }
}

/// Unscaled, unfaded pattern generator: position in the period plus the three voices.
#[derive(Debug, Clone)]
struct Pattern {
    position: u64,
    high: Voice,
    chord_top: Voice,
    chord_low: Voice,
}

impl Pattern {
    const fn new() -> Self {
        Self {
            position: 0,
            high: Voice::new(0x5005_0001),
            chord_top: Voice::new(0x5005_0002),
            chord_low: Voice::new(0x5005_0003),
        }
    }

    /// The segment that plays at `position` and the sample index inside it.
    fn locate(position: u64) -> (Segment, u64) {
        let (cycle, mut offset) = if position < ALARM1_SPAN {
            (&ALARM1[..], position % ALARM1_SAMPLES)
        } else {
            (
                &ALARM2[..],
                position.saturating_sub(ALARM1_SPAN) % ALARM2_SAMPLES,
            )
        };
        for segment in cycle {
            let len = ms_samples(segment.ms);
            if offset < len {
                return (*segment, offset);
            }
            offset = offset.saturating_sub(len);
        }
        (seg(0, &[]), 0)
    }

    fn next_raw(&mut self) -> f64 {
        if self.position == 0 {
            self.high.reset();
            self.chord_top.reset();
            self.chord_low.reset();
        }
        let (segment, i) = Self::locate(self.position);
        let len = ms_samples(segment.ms);
        #[allow(
            clippy::cast_precision_loss,
            reason = "sample counts are below 2^20, exact in an f64"
        )]
        let (i, n) = (i as f64, len as f64);
        let mut value = 0.0;
        for p in segment.parts {
            let nominal = p.from_hz + (p.to_hz - p.from_hz) * (i / n.max(1.0)).min(1.0);
            let voice = match p.voice {
                VoiceId::High => &mut self.high,
                VoiceId::ChordTop => &mut self.chord_top,
                VoiceId::ChordLow => &mut self.chord_low,
            };
            let wave = voice.step(nominal, p.timbre);
            #[allow(
                clippy::cast_precision_loss,
                reason = "edge lengths are a few hundred samples"
            )]
            let (attack, release) = (
                ms_samples(p.attack_ms) as f64,
                ms_samples(p.release_ms) as f64,
            );
            let edge = (i / attack).min((n - i) / release).min(1.0);
            let pulse = if p.pulsed {
                1.0 - PULSE_DEPTH + PULSE_DEPTH * 0.5 * (1.0 + (TAU * PULSE_HZ * i / RATE).cos())
            } else {
                1.0
            };
            value += wave * p.gain * edge * pulse;
        }
        if segment.decays {
            value *= (-i / TAIL_DECAY_SAMPLES).exp();
        }
        self.position = self.position.saturating_add(1) % PERIOD_SAMPLES;
        value
    }
}

/// Largest absolute raw value of alarm 1 and of alarm 2 over one period, computed once per
/// process. Each alarm is normalised on its own peak, so the chords of alarm 2 do not hold the
/// sweeps of alarm 1 below the full level.
fn alarm_peaks() -> (f64, f64) {
    static PEAKS: OnceLock<(f64, f64)> = OnceLock::new();
    *PEAKS.get_or_init(|| {
        let mut pattern = Pattern::new();
        let (mut alarm1, mut alarm2) = (0.0_f64, 0.0_f64);
        for position in 0..PERIOD_SAMPLES {
            let value = pattern.next_raw().abs();
            if position < ALARM1_SPAN {
                alarm1 = alarm1.max(value);
            } else {
                alarm2 = alarm2.max(value);
            }
        }
        (alarm1.max(f64::EPSILON), alarm2.max(f64::EPSILON))
    })
}

#[derive(Debug, Clone)]
pub struct Tone {
    /// Index of the next sample, saturating (a 120 s ring is far below the bound).
    index: u64,
    /// Scales from the raw pattern to the `i16` range, including [`TONE_PEAK`], for alarm 1 and
    /// for alarm 2.
    scales: (f64, f64),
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
        let full = f64::from(TONE_PEAK) * f64::from(i16::MAX);
        let (alarm1, alarm2) = alarm_peaks();
        Self {
            index: 0,
            scales: (full / alarm1, full / alarm2),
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
            let scale = if self.pattern.position < ALARM1_SPAN {
                self.scales.0
            } else {
                self.scales.1
            };
            *slot = saturating_i16(self.pattern.next_raw() * scale * gain);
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
