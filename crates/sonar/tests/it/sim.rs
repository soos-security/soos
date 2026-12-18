//! Deterministic room simulator: the direct path, reflectors at known echo bins, Gaussian noise.

use soos_sonar::{
    Baseline, Calibrator, EchoAnalyzer, SonarConfig, MIN_CALIBRATION_PINGS,
    MIN_CALIBRATION_SILENCES,
};

/// Direct speaker-to-microphone lag of the simulated laptop, in samples.
pub const DIRECT_LAG: f32 = 40.0;
/// Direct-path amplitude at the microphone.
pub const DIRECT_AMP: f32 = 0.3;
/// Default noise standard deviation.
pub const NOISE: f32 = 0.002;
/// Static reflectors of the empty room: (echo bin, amplitude).
pub const ROOM: [(f32, f32); 2] = [(60.0, 0.03), (300.0, 0.015)];

/// xorshift64* generator with a Gaussian draw (sum of 12 uniforms).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn gaussian(&mut self) -> f32 {
        (0..12).map(|_| self.uniform()).sum::<f32>() - 6.0
    }
}

/// One simulated capture.
#[derive(Clone)]
pub struct Scene {
    pub direct_lag: f32,
    /// Direct-path amplitude; zero when the output is muted.
    pub direct_amp: f32,
    /// Reflectors as (echo bin, amplitude); a bin is a lag after the direct path and the guard.
    pub reflectors: Vec<(f32, f32)>,
    pub noise: f32,
    /// Multiplies every emitted path (a system volume change).
    pub gain: f32,
}

impl Scene {
    pub fn empty_room() -> Self {
        Self {
            direct_lag: DIRECT_LAG,
            direct_amp: DIRECT_AMP,
            reflectors: ROOM.to_vec(),
            noise: NOISE,
            gain: 1.0,
        }
    }

    pub fn with_person(bin: f32, amp: f32) -> Self {
        let mut scene = Self::empty_room();
        scene.reflectors.push((bin, amp));
        scene
    }

    /// Renders the frame for `analyzer`.
    pub fn render(&self, analyzer: &EchoAnalyzer, rng: &mut Rng) -> Vec<f32> {
        let chirp = analyzer.chirp();
        let unit = chirp.config().amplitude();
        let guard = analyzer.guard_lags() as f32;
        let mut paths = vec![(self.direct_lag, self.direct_amp)];
        for &(bin, amp) in &self.reflectors {
            paths.push((self.direct_lag + guard + bin, amp));
        }
        (0..analyzer.frame_len())
            .map(|n| {
                let t = n as f32;
                let echoes: f32 = paths
                    .iter()
                    .map(|&(lag, amp)| amp * chirp.waveform_at(t - lag) / unit)
                    .sum();
                self.gain * echoes + self.noise * rng.gaussian()
            })
            .collect()
    }

    /// The same room with nothing emitted (noise only).
    pub fn silence(&self, analyzer: &EchoAnalyzer, rng: &mut Rng) -> Vec<f32> {
        (0..analyzer.frame_len())
            .map(|_| self.noise * rng.gaussian())
            .collect()
    }
}

/// Calibrates the default analyser on `scene` with the minimum frame counts.
pub fn calibrate(scene: &Scene, rng: &mut Rng) -> Baseline {
    let analyzer = EchoAnalyzer::new(&SonarConfig::default());
    let mut calibrator = Calibrator::new(analyzer.clone());
    for _ in 0..MIN_CALIBRATION_PINGS {
        calibrator.push_ping(&scene.render(&analyzer, rng)).unwrap();
    }
    for _ in 0..MIN_CALIBRATION_SILENCES {
        calibrator
            .push_silence(&scene.silence(&analyzer, rng))
            .unwrap();
    }
    calibrator.finish().unwrap()
}
